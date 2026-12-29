#!/usr/bin/env bash
# Self-test of ci/check-release-permissions.py (RFC 054 § 5, § 9a.3): the unbroken files pass, and every rule is
# proved by a MUTATION: a copy of the files is broken in exactly one way and the check must go red and name the rule.
# A mutation that does not change the copy (the text it breaks has moved) fails the test itself.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"
store_pick_python

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
WORK="$(mktemp -d "${TMP_PARENT%/}/release-perm-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

fresh_copy() {
    rm -rf "${WORK:?}/tree"
    mkdir -p "${WORK}/tree"
    cp -R "${REPO}/.github" "${WORK}/tree/.github"
}

CHECK=("${STORE_PY}" "${SCRIPT_DIR}/check-release-permissions.py" --root "${WORK}/tree")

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
CI=.github/workflows/ci.yml

# P1: nobody else may have the scopes
mutation "another job (source) gets id-token: write" 1 "${R}" $'    name: source archive\n' $'    name: source archive\n    permissions:\n      id-token: write\n'
mutation "another job (build) gets attestations: write" 1 "${R}" $'    name: build ${{ matrix.name }}\n' $'    name: build ${{ matrix.name }}\n    permissions:\n      attestations: write\n'
mutation "the release job gets id-token: write" 1 "${R}" $'      contents: write # create the Release' $'      id-token: write\n      contents: write # create the Release'
mutation "the MSIX build gets id-token: write" 1 "${MB}" $'permissions:\n  contents: read\n' $'permissions:\n  contents: read\n  id-token: write\n'
mutation "ci.yml gets attestations: write" 1 "${CI}" $'permissions:\n  contents: read\n' $'permissions:\n  contents: read\n  attestations: write\n'
mutation "the whole release workflow gets id-token: write" 1 "${R}" $'permissions:\n  contents: read\n\nenv:' $'permissions:\n  contents: read\n  id-token: write\n\nenv:'
# P2: attest's own permissions
mutation "attest gets contents: write" 2 "${R}" $'    permissions:\n      contents: read\n      id-token: write\n      attestations: write\n' $'    permissions:\n      contents: write\n      id-token: write\n      attestations: write\n'
mutation "attest gets another scope (packages: write)" 2 "${R}" $'      contents: read\n      id-token: write\n      attestations: write\n' $'      contents: read\n      id-token: write\n      attestations: write\n      packages: write\n'
mutation "attest loses attestations: write" 2 "${R}" $'      contents: read\n      id-token: write\n      attestations: write\n' $'      contents: read\n      id-token: write\n'
# P3: when and after what
mutation "attest no longer needs the source archive" 3 "${R}" 'needs: [verify-tag, build, source, msix]' 'needs: [verify-tag, build, msix]'
mutation "attest no longer needs the MSIX job" 3 "${R}" 'needs: [verify-tag, build, source, msix]' 'needs: [verify-tag, build, source]'
mutation "attest runs on every manual run" 3 "${R}" "if: \${{ github.event_name == 'push' || (github.event_name == 'workflow_dispatch' && inputs.rehearse_attestation) }}" "if: \${{ github.event_name == 'push' || github.event_name == 'workflow_dispatch' }}"
mutation "attest runs always" 3 "${R}" "if: \${{ github.event_name == 'push' || (github.event_name == 'workflow_dispatch' && inputs.rehearse_attestation) }}" "if: \${{ always() && (github.event_name == 'push' || inputs.rehearse_attestation) }}"
mutation "attest names an environment" 3 "${R}" $'    name: provenance (attest the five files)\n' $'    name: provenance (attest the five files)\n    environment: microsoft-store\n'
# P4: what attest runs
mutation "the attest action is not pinned to a commit" 4 "${R}" 'uses: actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6 # v4.2.2' 'uses: actions/attest@v4'
mutation "attest uses the old wrapper action" 4 "${R}" 'uses: actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6 # v4.2.2' 'uses: actions/attest-build-provenance@e8998f949152b193b063cb0ec769d69d929409f2 # v4'
mutation "attest attests something else than the five files" 4 "${R}" 'subject-path: release-files/*' 'subject-path: artifacts/**'
mutation "attest skips the asset gate" 4 "${R}" $'      # The same gate as the release job: exactly the five expected, correctly versioned files are attested.\n      - name: Verify release assets\n        run: |\n          set -euo pipefail\n          version="$(grep \'^version\' Cargo.toml | head -1 | sed \'s/.*= *"//;s/".*//\')"\n          bash ci/verify-release-assets.sh release-files "${version}"\n\n      - name: Attest' $'      - name: Attest'
mutation "attest runs another third-party action" 4 "${R}" $'      - name: Attest the five files (build provenance)\n' $'      - uses: someone/else@0123456789abcdef0123456789abcdef01234567\n      - name: Attest the five files (build provenance)\n'
# P4 (follow-up): the verify step inside attest
mutation "the verify step is removed from attest" 4 "${R}" $'      # RFC 054 § 5 (follow-up): the same check the release job makes, here right after the attestation. It runs in\n      # the manual rehearsal too (the release job does not), so the command is proven before the first real tag, and\n      # a real tag fails here, early. A read-only use of the job\'s own token; no scope is added for it.\n      - name: Verify the files against their provenance\n        env:\n          GH_TOKEN: ${{ github.token }}\n        run: |\n          set -euo pipefail\n          for file in release-files/*; do\n            gh attestation verify "${file}" --repo "${GITHUB_REPOSITORY}" --signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"\n          done\n\n  # ── Publish' $'  # ── Publish'
mutation "the verify step of attest comes before the attest action" 4 "${R}" $'      - name: Attest the five files (build provenance)\n' $'      - name: Verify the files against their provenance (early)\n        run: gh attestation verify release-files/x --repo "${GITHUB_REPOSITORY}" --signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"\n      - name: Attest the five files (build provenance)\n'
mutation "the verify step of attest no longer names the signer workflow" 4 "${R}" $' --signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"\n          done\n\n  # ── Publish' $'\n          done\n\n  # ── Publish'
# P5: the release job
mutation "release stops needing attest" 5 "${R}" 'needs: [verify-tag, build, source, msix, attest, store-check]' 'needs: [verify-tag, build, source, msix, store-check]'
mutation "release no longer requires the success of attest" 5 "${R}" " && needs.attest.result == 'success'" ""
mutation "release gets another permission" 5 "${R}" $'      contents: write # create the Release' $'      contents: write\n      attestations: read # create the Release'
mutation "the verify step is removed from release" 5 "${R}" $'      # RFC 054 § 5: what is about to be uploaded is provably what the `attest` job attested (a read-only use of the\n      # job\'s own token; the check is made against the public attestation of this repository\'s release workflow).\n      - name: Verify the files against their provenance\n        env:\n          GH_TOKEN: ${{ github.token }}\n        run: |\n          set -euo pipefail\n          for file in release-files/*; do\n            gh attestation verify "${file}" --repo "${GITHUB_REPOSITORY}" --signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"\n          done\n\n' $'      # RFC 054 § 5: what is about to be uploaded is provably what the `attest` job attested (a read-only use of the\n      # job\'s own token; the check is made against the public attestation of this repository\'s release workflow).\n'
# shellcheck disable=SC2016 # workflow text, matched literally
mutation "the verify step of release no longer names the signer workflow" 5 "${R}" $' --signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"\n          done\n\n      - name: Determine pre-release status' $'\n          done\n\n      - name: Determine pre-release status'
mutation "the verify step comes after the release is created" 5 "${R}" $'      # RFC 054 § 5: what is about to be uploaded is provably what the `attest` job attested (a read-only use of the\n' $'      - name: Create GitHub Release (early)\n        uses: softprops/action-gh-release@efb35369e0ad2afab669f228072c1b0d510eae64 # v3.0.3\n        with:\n          files: release-files/*\n      # RFC 054 § 5: what is about to be uploaded is provably what the `attest` job attested (a read-only use of the\n'
# P6: the workflow level and the input
mutation "the rehearsal input is on by default" 6 "${R}" $'        type: boolean\n        default: false\n' $'        type: boolean\n        default: true\n'
mutation "the rehearsal input is gone" 6 "${R}" $'      rehearse_attestation:\n' $'      rehearse_other:\n'
mutation "the workflow-level permissions grow" 6 "${R}" $'permissions:\n  contents: read\n\nenv:' $'permissions:\n  contents: read\n  packages: read\n\nenv:'

echo "check-release-permissions self-test passed (${CASES} mutations caught)"
