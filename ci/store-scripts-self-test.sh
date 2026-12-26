#!/usr/bin/env bash
# Self-test of the Store scripts (RFC 052 § 3.6): ci/store-check.sh, ci/store-publish.sh, ci/install-msstore.sh
# and ci/store_tool.py, against the FAKE Store CLI ci/fake-msstore.sh. It runs in the release-tooling job (Linux)
# and in every manual run of release.yml on windows-latest (the Windows path: Git Bash, native paths, CRLF).
# It reaches no Store: the only network call is one request to an address that cannot answer (.invalid), which
# must fail at the connection.
#
# Every case also checks that nothing secret or Store-made is printed: no credential value, no Store id, no
# seller id, no upload address, no listing text (the single allowed exception is the `::add-mask::` line that
# tells the runner to hide an upload address).

set -euo pipefail
# This test must never touch the run's own path list or summary.
unset GITHUB_PATH GITHUB_STEP_SUMMARY
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"
store_pick_python

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
if command -v cygpath >/dev/null 2>&1; then TMP_PARENT="$(cygpath -u "${TMP_PARENT}")"; fi
WORK="$(mktemp -d "${TMP_PARENT%/}/store-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

# The fake, as an executable wrapper (a bare .sh path is not always directly executable on Windows).
FAKE_DIR="${WORK}/fake-state"
mkdir -p "${FAKE_DIR}"
cat > "${WORK}/msstore" <<EOF
#!/usr/bin/env bash
exec bash "${SCRIPT_DIR}/fake-msstore.sh" "\$@"
EOF
chmod +x "${WORK}/msstore"
export MSSTORE="${WORK}/msstore"
export FAKE_MSSTORE_DIR="${FAKE_DIR}"
# The folder in which the (fake and the real) Store CLI keeps telemetrySettings.json: a scratch folder here.
export STORE_CLI_SETTINGS_DIR="${WORK}/cli-settings"

# Fake credentials (not real, and chosen so that a leak is easy to grep for).
export AZURE_AD_TENANT_ID="11111111-2222-3333-4444-555555555555"
export AZURE_AD_APPLICATION_CLIENT_ID="66666666-7777-8888-9999-000000000000"
export AZURE_AD_APPLICATION_SECRET="CLIENT-SECRET-FAKE-XYZ"
export SELLER_ID="SELLER-FAKE-777"
export STORE_PRODUCT_ID="9FAKESTOREID123"
FORBIDDEN=("${AZURE_AD_TENANT_ID}" "${AZURE_AD_APPLICATION_CLIENT_ID}" "${AZURE_AD_APPLICATION_SECRET}" "${SELLER_ID}" "${STORE_PRODUCT_ID}" "FAKE-SAS-VALUE-7f3a" "fakestore.invalid" "Fake listing text")

VERSION="9.8.7"
PKG="${WORK}/pdf-tile-viewer-${VERSION}.0.msix"
printf 'not a real package' > "${PKG}"

OUT="${WORK}/out.txt"
CASES=0

reset_fake() { rm -rf "${FAKE_DIR}" "${STORE_CLI_SETTINGS_DIR}"; mkdir -p "${FAKE_DIR}"; }

# case_run <label> <expect ok|fail> <fragment or -> <mode> <command...>
# Runs with FAKE_MSSTORE_MODE=<mode>; captures stdout+stderr; checks the exit status, the fragment, and the leaks.
case_run() {
    local label="$1" expect="$2" fragment="$3" mode="$4"
    shift 4
    reset_fake
    local status=0
    FAKE_MSSTORE_MODE="${mode}" "$@" > "${OUT}" 2>&1 < /dev/null || status=$?
    if [[ "${expect}" == "ok" && "${status}" -ne 0 ]]; then
        echo "ERROR: '${label}' was expected to succeed (exit ${status}):" >&2; cat "${OUT}" >&2; exit 1
    fi
    if [[ "${expect}" == "fail" && "${status}" -eq 0 ]]; then
        echo "ERROR: '${label}' was expected to fail" >&2; cat "${OUT}" >&2; exit 1
    fi
    if [[ "${fragment}" != "-" ]] && ! grep -q -F -- "${fragment}" "${OUT}"; then
        echo "ERROR: '${label}': the output lacks '${fragment}':" >&2; cat "${OUT}" >&2; exit 1
    fi
    local word
    for word in "${FORBIDDEN[@]}"; do
        if grep -v '^::add-mask::' "${OUT}" | grep -q -F -- "${word}"; then
            echo "ERROR: '${label}': the output holds '${word}' (a secret, an id, an address or listing text):" >&2; cat "${OUT}" >&2; exit 1
        fi
    done
    CASES=$((CASES + 1))
    echo "ok: ${label}"
}

calls() { cat "${FAKE_DIR}/calls.txt" 2>/dev/null || true; }
expect_calls_contain() {
    if ! calls | grep -q -F -- "$1"; then echo "ERROR: the fake CLI was not called with '$1'; calls were:" >&2; calls >&2; exit 1; fi
}
expect_calls_lack() {
    if calls | grep -q -F -- "$1"; then echo "ERROR: the fake CLI was called with '$1'; calls were:" >&2; calls >&2; exit 1; fi
}

CHECK=(bash "${SCRIPT_DIR}/store-check.sh")
PUBLISH=(bash "${SCRIPT_DIR}/store-publish.sh" "${PKG}" "${VERSION}")

# ── store-check ─────────────────────────────────────────────────────────────────────────────────────────
case_run "check: ok" ok "no draft pending" ok "${CHECK[@]}"
expect_calls_contain "reconfigure --tenantId --sellerId --clientId --clientSecret telemetry=off"
# the order the real CLI needs: configure first (settings before it fails with "SellerId is not set"), then the
# CLI's own telemetry switch
if [[ "$(calls | sed -n 1p | cut -d' ' -f1)" != "reconfigure" || "$(calls | sed -n 2p | cut -d' ' -f1)" != "settings" ]]; then
    echo "ERROR: the CLI must be called with reconfigure first and settings second; calls were:" >&2; calls >&2; exit 1
fi
# the telemetry file is there BEFORE the first call (also the reconfigure call ran with it), and no call saw it missing
expect_calls_lack "telemetry=on"
if grep -q "own telemetry command" "${OUT}"; then echo "ERROR: the telemetry switch failed in the plain case (wrong order?)" >&2; cat "${OUT}" >&2; exit 1; fi
if [[ "$(tr -d '\r\n' < "${STORE_CLI_SETTINGS_DIR}/telemetrySettings.json")" != '{"TelemetryEnabled":false}' ]]; then
    echo "ERROR: the telemetry settings file is not the expected one" >&2; exit 1
fi
expect_calls_contain "apps get"
expect_calls_lack "publish"
expect_calls_lack "submission"
FAKE_MSSTORE_EOL=crlf case_run "check: CRLF answers" ok "no draft pending" ok "${CHECK[@]}"
FAKE_MSSTORE_BANNER=1 case_run "check: banner lines before the JSON" ok "no draft pending" ok "${CHECK[@]}"
FAKE_MSSTORE_EOL=crlf FAKE_MSSTORE_BANNER=1 case_run "check: CRLF and a banner" ok "no draft pending" ok "${CHECK[@]}"
case_run "check: the CLI's own telemetry command fails (a warning only; the file already says off)" ok "own telemetry command" telemetry-fail "${CHECK[@]}"
expect_calls_lack "telemetry=on"
# the telemetry file cannot be written: the run stops before any call to the CLI (a path below a plain file)
saved_dir="${STORE_CLI_SETTINGS_DIR}"
: > "${WORK}/not-a-folder"
export STORE_CLI_SETTINGS_DIR="${WORK}/not-a-folder/inner"
case_run "check: the telemetry file cannot be written" fail "telemetry settings file could not be written" ok "${CHECK[@]}"
if [[ -e "${FAKE_DIR}/calls.txt" ]]; then echo "ERROR: the CLI was called although its telemetry could not be switched off" >&2; exit 1; fi
export STORE_CLI_SETTINGS_DIR="${saved_dir}"
case_run "check: a draft is pending" fail "A Store draft is still pending. Submit it or delete it in Partner Center, then rerun this job. Nothing was published." pending "${CHECK[@]}"
case_run "check: a pending value of an unknown form" fail "does not understand" pending-odd "${CHECK[@]}"
case_run "check: the Store refuses the sign-in" fail "Signing in to the Store failed" signin-fail "${CHECK[@]}"
case_run "check: apps get fails" fail "did not answer for the app" apps-fail "${CHECK[@]}"
case_run "check: apps get is not JSON" fail "could not be read" apps-bad-json "${CHECK[@]}"
case_run "check: the app has another id" fail "does not name the app" apps-other-id "${CHECK[@]}"
for name in AZURE_AD_TENANT_ID AZURE_AD_APPLICATION_CLIENT_ID AZURE_AD_APPLICATION_SECRET SELLER_ID STORE_PRODUCT_ID; do
    saved="${!name}"
    export "${name}="
    case_run "check: empty ${name}" fail "Not set on the environment 'microsoft-store': ${name}." ok "${CHECK[@]}"
    if [[ -e "${FAKE_DIR}/calls.txt" ]]; then echo "ERROR: the CLI was called although ${name} was empty" >&2; exit 1; fi
    export "${name}=${saved}"
done
saved="${AZURE_AD_TENANT_ID}"
export AZURE_AD_TENANT_ID="not-a-guid"
case_run "check: the tenant id is not a GUID" fail "AZURE_AD_TENANT_ID is not a GUID" ok "${CHECK[@]}"
if [[ -e "${FAKE_DIR}/calls.txt" ]]; then echo "ERROR: the CLI was called with a malformed tenant id" >&2; exit 1; fi
export AZURE_AD_TENANT_ID="${saved}"

# ── store-publish ───────────────────────────────────────────────────────────────────────────────────────
case_run "publish: ok, not committed" ok "NOT submitted" ok "${PUBLISH[@]}"
expect_calls_contain "publish -id --noCommit package=pdf-tile-viewer-${VERSION}.0.msix tmp_is_set=yes"
expect_calls_contain "submission get"
expect_calls_lack "telemetry=on"
if [[ -e "${FAKE_DIR}/committed" ]]; then echo "ERROR: the fake draft was committed" >&2; exit 1; fi
masks="$(grep -c '^::add-mask::https://fakestore.invalid/blob/upload?sig=FAKE-SAS-VALUE-7f3a$' "${OUT}" || true)"
if [[ "${masks}" != "1" ]]; then echo "ERROR: expected exactly one clean ::add-mask:: line for the upload address, found ${masks}" >&2; cat "${OUT}" >&2; exit 1; fi
FAKE_MSSTORE_EOL=crlf FAKE_MSSTORE_BANNER=1 case_run "publish: CRLF and a banner" ok "NOT submitted" ok "${PUBLISH[@]}"
if grep -q $'\r' "${OUT}"; then echo "ERROR: a carriage return reached the output (the mask line would not match the address)" >&2; exit 1; fi
masks="$(grep -c '^::add-mask::https://fakestore.invalid/blob/upload?sig=FAKE-SAS-VALUE-7f3a$' "${OUT}" || true)"
if [[ "${masks}" != "1" ]]; then echo "ERROR: with CRLF answers the ::add-mask:: line is not clean" >&2; exit 1; fi
case_run "publish: a draft is pending (the CLI would delete it)" fail "A Store draft is still pending" pending "${PUBLISH[@]}"
expect_calls_lack "publish"
case_run "publish: the Store refuses the sign-in" fail "Signing in to the Store failed" signin-fail "${PUBLISH[@]}"
expect_calls_lack "publish"
case_run "publish: the upload fails (addresses removed from what is shown)" fail "Nothing was committed. Nothing was submitted." publish-fail "${PUBLISH[@]}"
grep -q -F "<address removed>" "${OUT}" || { echo "ERROR: the CLI's last lines were not shown with the address removed" >&2; cat "${OUT}" >&2; exit 1; }
case_run "publish: committed although --noCommit" fail "Do NOT rerun this job" ignore-nocommit "${PUBLISH[@]}"
case_run "publish: an unknown status" fail "not 'PendingCommit'" unknown-status "${PUBLISH[@]}"
case_run "publish: the draft lacks the package" fail "does not list pdf-tile-viewer-${VERSION}.0.msix" no-package "${PUBLISH[@]}"
case_run "publish: the draft is not the pending submission" fail "not the app's pending submission" draft-other "${PUBLISH[@]}"
case_run "publish: the draft cannot be read back" fail "could not be read back" sub-fail "${PUBLISH[@]}"
case_run "publish: the draft read-back is not JSON" fail "could not be read back" sub-bad-json "${PUBLISH[@]}"
for name in AZURE_AD_TENANT_ID AZURE_AD_APPLICATION_CLIENT_ID AZURE_AD_APPLICATION_SECRET SELLER_ID STORE_PRODUCT_ID; do
    saved="${!name}"
    export "${name}="
    case_run "publish: empty ${name}" fail "Not set on the environment 'microsoft-store': ${name}." ok "${PUBLISH[@]}"
    if [[ -e "${FAKE_DIR}/calls.txt" ]]; then echo "ERROR: the CLI was called although ${name} was empty" >&2; exit 1; fi
    export "${name}=${saved}"
done
case_run "publish: the package has another version in its name" fail "not pdf-tile-viewer-9.8.8.0.msix" ok bash "${SCRIPT_DIR}/store-publish.sh" "${PKG}" 9.8.8
case_run "publish: a pre-release version" fail "is not a stable X.Y.Z" ok bash "${SCRIPT_DIR}/store-publish.sh" "${PKG}" 9.8.7-beta.1
case_run "publish: the package does not exist" fail "does not exist" ok bash "${SCRIPT_DIR}/store-publish.sh" "${WORK}/missing.msix" "${VERSION}"
if grep -n -E 'submission[[:space:]]+(publish|commit|delete|update)' "${SCRIPT_DIR}/store-check.sh" "${SCRIPT_DIR}/store-publish.sh" "${SCRIPT_DIR}/store-lib.sh"; then
    echo "ERROR: a Store script runs a CLI command that commits, publishes, deletes or updates a submission" >&2; exit 1
fi

# ── store_tool.py ───────────────────────────────────────────────────────────────────────────────────────
TOOL=("${STORE_PY}" "${SCRIPT_DIR}/store_tool.py")
"${TOOL[@]}" 2>/dev/null && { echo "ERROR: store_tool.py without a subcommand must fail" >&2; exit 1; }
CASES=$((CASES + 1))

# ── install-msstore.sh ──────────────────────────────────────────────────────────────────────────────────
# A small archive standing for the CLI's: msstore.exe, a dll, and a .pdb that must not be unpacked.
ARCHIVE="${WORK}/MSStoreCLI-win-x64.zip"
"${STORE_PY}" - "${ARCHIVE}" <<'PYEOF'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("msstore.exe", "MZ fake")
    z.writestr("libSkiaSharp.dll", "dll")
    z.writestr("msstore.pdb", "symbols that must not be unpacked")
PYEOF
if command -v sha256sum >/dev/null 2>&1; then GOOD="$(sha256sum "${ARCHIVE}" | awk '{print $1}')"; else GOOD="$(shasum -a 256 "${ARCHIVE}" | awk '{print $1}')"; fi
VERSION_PIN="$(tr -d '[:space:]' < "${SCRIPT_DIR}/msstore-cli.version")"
printf '%s  msstore-cli  %s  MSStoreCLI-win-x64.zip\n' "${GOOD}" "${VERSION_PIN}" > "${WORK}/good-checksums.txt"
printf '%s  msstore-cli  %s  MSStoreCLI-win-x64.zip\n' "0000000000000000000000000000000000000000000000000000000000000000" "${VERSION_PIN}" > "${WORK}/bad-checksums.txt"
printf '# no entry\n' > "${WORK}/empty-checksums.txt"
INSTALL=(bash "${SCRIPT_DIR}/install-msstore.sh")

case_run "install: a good archive" ok "installed in" ok env TOOL_CHECKSUMS_FILE="${WORK}/good-checksums.txt" MSSTORE_ARCHIVE_FILE="${ARCHIVE}" "${INSTALL[@]}" "${WORK}/bin-good"
[[ -f "${WORK}/bin-good/msstore.exe" && -f "${WORK}/bin-good/libSkiaSharp.dll" ]] || { echo "ERROR: the CLI was not unpacked" >&2; exit 1; }
[[ ! -e "${WORK}/bin-good/msstore.pdb" ]] || { echo "ERROR: a .pdb file was unpacked" >&2; exit 1; }

case_run "install: the pinned checksum does not match" fail "MISMATCH" ok env TOOL_CHECKSUMS_FILE="${WORK}/bad-checksums.txt" MSSTORE_ARCHIVE_FILE="${ARCHIVE}" "${INSTALL[@]}" "${WORK}/bin-bad"
[[ ! -e "${WORK}/bin-bad" ]] || { echo "ERROR: something was unpacked after a checksum mismatch" >&2; exit 1; }
case_run "install: no pin for this version" fail "no checksum for msstore-cli" ok env TOOL_CHECKSUMS_FILE="${WORK}/empty-checksums.txt" MSSTORE_ARCHIVE_FILE="${ARCHIVE}" "${INSTALL[@]}" "${WORK}/bin-nopin"
case_run "install: an address that is not https" fail "must be https" ok env MSSTORE_DOWNLOAD_BASE="http://example.invalid/x" "${INSTALL[@]}" "${WORK}/bin-http"

# An archive with a member that would leave the destination: refused, nothing kept.
EVIL="${WORK}/evil.zip"
"${STORE_PY}" - "${EVIL}" <<'PYEOF'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("msstore.exe", "MZ")
    z.writestr("../escaped.txt", "x")
PYEOF
if command -v sha256sum >/dev/null 2>&1; then EVIL_SUM="$(sha256sum "${EVIL}" | awk '{print $1}')"; else EVIL_SUM="$(shasum -a 256 "${EVIL}" | awk '{print $1}')"; fi
printf '%s  msstore-cli  %s  MSStoreCLI-win-x64.zip\n' "${EVIL_SUM}" "${VERSION_PIN}" > "${WORK}/evil-checksums.txt"
case_run "install: a member that leaves the destination" fail "would leave the destination" ok env TOOL_CHECKSUMS_FILE="${WORK}/evil-checksums.txt" MSSTORE_ARCHIVE_FILE="${EVIL}" "${INSTALL[@]}" "${WORK}/bin-evil"
[[ ! -e "${WORK}/escaped.txt" && ! -e "${WORK}/bin-evil/msstore.exe" ]] || { echo "ERROR: a hostile archive left files behind" >&2; exit 1; }

# The one real call, to an address that cannot answer: it must fail AT THE CONNECTION (curl exit 6 or 7, the name
# or the host cannot be reached), not on an option, a protocol or a certificate.
status=0
env MSSTORE_DOWNLOAD_BASE="https://store-rehearsal.invalid/none" "${INSTALL[@]}" "${WORK}/bin-net" > "${OUT}" 2>&1 || status=$?
if [[ "${status}" -eq 0 ]]; then echo "ERROR: the download from an address that cannot answer succeeded" >&2; exit 1; fi
if ! grep -q -E 'the download failed \(curl exit (6|7)\); nothing was unpacked' "${OUT}"; then
    echo "ERROR: the call to an address that cannot answer did not fail at the connection:" >&2; cat "${OUT}" >&2; exit 1
fi
CASES=$((CASES + 1))
echo "ok: install: one real call to an address that cannot answer fails at the connection"

echo "store scripts self-test passed (${CASES} cases)"
