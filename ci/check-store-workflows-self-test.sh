#!/usr/bin/env bash
# Self-test of ci/check-store-workflows.py (RFC 052 § 3.7): the unbroken files pass, and every rule is proved by a
# MUTATION: a copy of the files is broken in exactly one way and the check must go red and name that rule.
# A mutation that does not change the copy (the text it breaks has moved) fails the test itself.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"
store_pick_python

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
WORK="$(mktemp -d "${TMP_PARENT%/}/store-wf-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

fresh_copy() {
    rm -rf "${WORK:?}/tree"
    mkdir -p "${WORK}/tree/ci"
    cp -R "${REPO}/.github" "${WORK}/tree/.github"
    cp "${REPO}"/ci/store-*.sh "${WORK}/tree/ci/"
}

CHECK=("${STORE_PY}" "${SCRIPT_DIR}/check-store-workflows.py" --root "${WORK}/tree")

# edit <file under the copy> <old text> <new text>  (the old text must occur exactly once)
edit() {
    "${STORE_PY}" - "${WORK}/tree/$1" "$2" "$3" <<'PYEOF'
import sys
path, old, new = sys.argv[1:4]
text = open(path, encoding="utf-8").read()
if text.count(old) != 1:
    sys.stderr.write(f"the mutation does not apply: {old!r} occurs {text.count(old)} times in {path}\n")
    sys.exit(3)
open(path, "w", encoding="utf-8", newline="\n").write(text.replace(old, new))
PYEOF
}

CASES=0
# mutation <label> <expected rule number> <file> <old> <new>
mutation() {
    local label="$1" rule="$2"
    fresh_copy
    edit "$3" "$4" "$5"
    local out status=0
    out="$("${CHECK[@]}" 2>&1)" || status=$?
    if [[ "${status}" -eq 0 ]]; then
        echo "ERROR: the mutation '${label}' was NOT caught" >&2; exit 1
    fi
    if ! grep -q "^RULE ${rule}:" <<< "${out}"; then
        echo "ERROR: the mutation '${label}' was caught, but not by RULE ${rule}:" >&2; echo "${out}" >&2; exit 1
    fi
    CASES=$((CASES + 1))
    echo "caught (rule ${rule}): ${label}"
}

fresh_copy
if ! out="$("${CHECK[@]}" 2>&1)"; then echo "ERROR: the unbroken files do not pass:" >&2; echo "${out}" >&2; exit 1; fi
echo "ok: the unbroken files pass"

R=.github/workflows/release.yml
MB=.github/workflows/msix-build.yml
MS=.github/workflows/msix-store.yml

mutation "a pull_request trigger is added to release.yml" 1 "${R}" $'  # Build-only run (see above).' $'  pull_request:\n  # Build-only run (see above).'
mutation "a branch push trigger is added to release.yml" 1 "${R}" $'  push:\n    tags:' $'  push:\n    branches: [main]\n    tags:'
mutation "the manual run gets a second input" 1 "${R}" $'      rehearse_attestation:\n' $'      other:\n        type: boolean\n      rehearse_attestation:\n'
mutation "the rehearsal input is on by default" 1 "${R}" $'        type: boolean\n        default: false\n' $'        type: boolean\n        default: true\n'
mutation "msix-store.yml gets the release trigger back" 2 "${MS}" $'on:\n  workflow_dispatch:' $'on:\n  release:\n    types: [published]\n  workflow_dispatch:'
mutation "msix-build.yml gets a push trigger" 2 "${MB}" $'on:\n  workflow_call:' $'on:\n  push:\n  workflow_call:'
mutation "the QA package can run without a manual start" 2 "${MB}" "github.event_name == 'workflow_dispatch' && inputs.qa_package" "inputs.qa_package"
mutation "the rehearsal job names the Store environment" 3 "${R}" $'    name: Store scripts rehearsal (manual run)\n' $'    name: Store scripts rehearsal (manual run)\n    environment: microsoft-store\n'
mutation "the build job names another environment" 3 "${R}" $'    name: build ${{ matrix.name }}\n' $'    name: build ${{ matrix.name }}\n    environment: staging\n'
mutation "a Store secret is used by the release job" 4 "${R}" $'    name: publish release\n' $'    name: publish release\n    env:\n      X: ${{ secrets.STORE_PRODUCT_ID }}\n'
mutation "secrets are inherited by the MSIX job" 4 "${R}" $'    secrets:\n      MSIX_CERT_BASE64: ${{ secrets.MSIX_CERT_BASE64 }}\n      MSIX_CERT_PASSWORD: ${{ secrets.MSIX_CERT_PASSWORD }}\n\n  # ── Read-only' $'    secrets: inherit\n\n  # ── Read-only'
mutation "the switch is read outside verify-tag" 4 "${R}" $'    name: source archive\n' $'    name: source archive\n    env:\n      S: ${{ vars.STORE_PUBLISH }}\n'
# shellcheck disable=SC2016 # the texts are workflow text, to be matched literally
mutation "the gate no longer refuses a manual run" 5 "${R}" '[[ "${EVENT}" != "push" || "${REF_TYPE}" != "tag" ]]' '[[ "${REF_TYPE}" != "tag" ]]'
mutation "the gate lets a pre-release through" 5 "${R}" '^[0-9]+\.[0-9]+\.[0-9]+$' '^[0-9]+\.[0-9]+\.[0-9]+'
mutation "the gate ignores the owner's switch" 5 "${R}" $'          elif [[ "${STORE_PUBLISH}" != "true" ]]; then' $'          elif false; then'
# shellcheck disable=SC2016 # workflow text, matched literally
mutation "the gate no longer reads the variable" 5 "${R}" 'STORE_PUBLISH: ${{ vars.STORE_PUBLISH }}' 'STORE_PUBLISH: "true"'
mutation "store-check can run when the Store is off" 6 "${R}" $'    needs: verify-tag\n    if: ${{ needs.verify-tag.outputs.store == \'true\' }}\n    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 15' $'    needs: verify-tag\n    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 15'
mutation "publish can run when the Store is off" 6 "${R}" $'    if: ${{ needs.verify-tag.outputs.store == \'true\' }}\n    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 45' $'    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 45'
mutation "publish stops needing the release" 6 "${R}" 'needs: [verify-tag, msix, store-check, release]' 'needs: [verify-tag, msix, store-check]'
mutation "publish stops needing the store check" 6 "${R}" 'needs: [verify-tag, msix, store-check, release]' 'needs: [verify-tag, msix, release]'
mutation "release stops needing the store check" 6 "${R}" 'needs: [verify-tag, build, source, msix, attest, store-check]' 'needs: [verify-tag, build, source, msix, attest]'
mutation "release stops needing the MSIX job" 6 "${R}" 'needs: [verify-tag, build, source, msix, attest, store-check]' 'needs: [verify-tag, build, source, attest, store-check]'
mutation "release stops needing the provenance job" 6 "${R}" 'needs: [verify-tag, build, source, msix, attest, store-check]' 'needs: [verify-tag, build, source, msix, store-check]'
mutation "release no longer checks the provenance result" 7 "${R}" " && needs.attest.result == 'success'" ""
mutation "an always() on a gate" 7 "${R}" $'    if: ${{ needs.verify-tag.outputs.store == \'true\' }}\n    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 45' $'    if: ${{ always() && needs.verify-tag.outputs.store == \'true\' }}\n    runs-on: windows-latest\n    environment: microsoft-store\n    timeout-minutes: 45'
mutation "release no longer checks the MSIX result" 7 "${R}" " && needs.msix.result == 'success'" ""
mutation "release no longer requires a passing store check" 7 "${R}" " || needs.store-check.result == 'success')" " || true)"
mutation "release can run on a manual start" 7 "${R}" "!cancelled() && github.event_name == 'push' && " "!cancelled() && "
mutation "the rehearsal can run on a tag run" 8 "${R}" $'    needs: verify-tag\n    if: ${{ github.event_name == \'workflow_dispatch\' }}\n    runs-on: windows-latest' $'    needs: verify-tag\n    if: ${{ github.event_name != \'pull_request\' }}\n    runs-on: windows-latest'
mutation "write permission at the top level" 9 "${R}" $'permissions:\n  contents: read\n\nenv:' $'permissions:\n  contents: write\n\nenv:'
mutation "the publish job asks for write permission" 9 "${R}" $'    name: Store draft (not submitted)\n' $'    name: Store draft (not submitted)\n    permissions:\n      contents: write\n'
mutation "id-token in the MSIX build" 9 "${MB}" $'permissions:\n  contents: read\n' $'permissions:\n  contents: read\n  id-token: write\n'
mutation "the publish script drops --noCommit" 10 ci/store-publish.sh ' --noCommit || publish_status=$?' ' || publish_status=$?'
mutation "the check script commits a submission" 10 ci/store-check.sh $'store_refuse_pending\n' $'store_refuse_pending\nstore_cli submission publish "${STORE_PRODUCT_ID}"\n'
mutation "the check script publishes" 10 ci/store-check.sh $'store_refuse_pending\n' $'store_refuse_pending\nstore_cli publish x\n'
mutation "a test seam is set in the workflow" 11 "${R}" $'env:\n  CARGO_TERM_COLOR: always' $'env:\n  MSSTORE_ARCHIVE_FILE: x\n  CARGO_TERM_COLOR: always'
mutation "an action is not pinned to a commit" 12 "${R}" $'      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n          persist-credentials: false\n      - name: Install the Store CLI (pinned, checksum-verified)\n        shell: bash\n        run: bash ci/install-msstore.sh "${RUNNER_TEMP}/msstore"\n      - name: "Sign in' $'      - uses: actions/checkout@v7\n        with:\n          persist-credentials: false\n      - name: Install the Store CLI (pinned, checksum-verified)\n        shell: bash\n        run: bash ci/install-msstore.sh "${RUNNER_TEMP}/msstore"\n      - name: "Sign in'
mutation "the Store CLI is installed by winget" 13 "${R}" $'      - name: Upload into a draft that is not committed, read it back' $'      - run: winget install msstore\n      - name: Upload into a draft that is not committed, read it back'
mutation "publish takes an artifact of another run" 14 "${R}" $'          name: pdf-tile-viewer-msix\n          path: msix' $'          name: pdf-tile-viewer-msix\n          run-id: 123\n          path: msix'

echo "check-store-workflows self-test passed (${CASES} mutations caught)"
