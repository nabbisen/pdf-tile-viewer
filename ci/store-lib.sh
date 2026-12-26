#!/usr/bin/env bash
# Shared parts of the Store scripts (RFC 052): sourced by ci/store-check.sh, ci/store-publish.sh and
# ci/install-msstore.sh, never executed. Nothing here prints a value that came from the Store or a secret.
#
# Every message says first what did and did not happen, and what to do (RFC 052 R4).

# The Store CLI. The self-tests and the rehearsal point this at ci/fake-msstore.sh.
MSSTORE="${MSSTORE:-msstore}"
STORE_LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# store_cli <args...>: the Store CLI, with the Git Bash path conversion of arguments switched off for it (a
# credential or an id that happens to start with a slash must reach the CLI unchanged).
store_cli() {
    MSYS2_ARG_CONV_EXCL='*' "${MSSTORE}" "$@"
}

# store_pick_python: sets STORE_PY to a Python 3 that runs (python3, or python on Windows runners).
store_pick_python() {
    local candidate
    for candidate in python3 python; do
        if command -v "${candidate}" >/dev/null 2>&1 && "${candidate}" -c 'import sys; sys.exit(0 if sys.version_info[0] == 3 else 1)' >/dev/null 2>&1; then
            STORE_PY="${candidate}"
            return 0
        fi
    done
    echo "::error::No working Python 3 was found on this runner. Nothing was published." >&2
    return 1
}

# store_fail <message...>: one error line (a GitHub annotation) and a non-zero exit of the caller's shell.
store_fail() {
    echo "::error::$*" >&2
    exit 1
}

# store_summary <line>: one plain line in the run's summary (when there is one) and in the log.
store_summary() {
    echo "$1"
    if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then echo "$1" >> "${GITHUB_STEP_SUMMARY}"; fi
}

# store_native_path <path>: the form a native Windows program needs (Git Bash: cygpath -w); unchanged elsewhere.
store_native_path() {
    if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else echo "$1"; fi
}

# store_work_dir: a fresh scratch folder below the runner's temp folder; its path in STORE_WORK.
store_work_dir() {
    local parent="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
    if command -v cygpath >/dev/null 2>&1; then parent="$(cygpath -u "${parent}")"; fi
    STORE_WORK="$(mktemp -d "${parent%/}/store.XXXXXX")"
}

# store_redact: stdin to stdout with every web address replaced (an upload address is a credential).
store_redact() {
    sed -E 's#https?://[^[:space:]"<>]+#<address removed>#g'
}

# store_require_env: refuse an empty credential BY NAME before any command sees it (an empty value would be
# swallowed by the next flag), and refuse a tenant or client id that is not a GUID.
store_require_env() {
    local name missing=()
    for name in AZURE_AD_TENANT_ID AZURE_AD_APPLICATION_CLIENT_ID AZURE_AD_APPLICATION_SECRET SELLER_ID STORE_PRODUCT_ID; do
        if [[ -z "${!name:-}" ]]; then missing+=("${name}"); fi
    done
    if [[ ${#missing[@]} -ne 0 ]]; then
        store_fail "Not set on the environment 'microsoft-store': ${missing[*]}. Nothing was published. Set them in the repository's environment settings (the names only are listed here), then rerun this job."
    fi
    local guid='^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$'
    for name in AZURE_AD_TENANT_ID AZURE_AD_APPLICATION_CLIENT_ID; do
        if [[ ! "${!name}" =~ ${guid} ]]; then
            store_fail "${name} is not a GUID. Nothing was published. Check the value of that secret on the environment 'microsoft-store' (it is not shown here), then rerun this job."
        fi
    done
}

# store_run_quiet <outfile> <command...>: runs the command with stdin closed; stdout and stderr go to the
# file, never to the log. Returns the command's exit status.
store_run_quiet() {
    local out="$1"
    shift
    "$@" < /dev/null > "${out}" 2>&1
}

# store_sign_in: sign in, then switch the CLI's own telemetry off (a warning only if that fails). The ORDER is
# the CLI's: every command but `reconfigure` stops with "SellerId is not set" until it is configured, which the
# rehearsal on windows-latest showed for `settings` (run 51961444880); so the one `reconfigure` call runs with the
# CLI's default telemetry, and the calls after it with telemetry off.
store_sign_in() {
    local log="${STORE_WORK}/signin.txt" status=0
    store_run_quiet "${log}" store_cli reconfigure \
        --tenantId "${AZURE_AD_TENANT_ID}" --sellerId "${SELLER_ID}" \
        --clientId "${AZURE_AD_APPLICATION_CLIENT_ID}" --clientSecret "${AZURE_AD_APPLICATION_SECRET}" || status=$?
    if [[ "${status}" -ne 0 ]]; then
        store_fail "Signing in to the Store failed (the CLI's exit code was ${status}): the Store refused the credentials or could not be reached. Nothing was published. The CLI's answer is not shown. Check the application key's expiry in Partner Center, then rerun this job."
    fi
    if ! store_run_quiet "${STORE_WORK}/telemetry.txt" store_cli settings --enableTelemetry false; then
        echo "::warning::The Store CLI's telemetry could not be switched off; continuing (nothing secret is in its telemetry; see the CLI's privacy page)."
    fi
}

# store_apps_get <outfile> [<failure message>]: the app's record into the file (never into the log); the
# CLI's progress text on its stderr is dropped.
store_apps_get() {
    local out="$1" status=0
    local default_message="The Store did not answer for the app. Nothing was published. The CLI's answer is not shown. Check STORE_PRODUCT_ID and the application's role in Partner Center, then rerun this job."
    local message="${2:-${default_message}}"
    store_cli apps get "${STORE_PRODUCT_ID}" < /dev/null > "${out}" 2> "${STORE_WORK}/apps-get-stderr.txt" || status=$?
    if [[ "${status}" -ne 0 ]]; then
        store_fail "${message} (The CLI's exit code was ${status}.)"
    fi
}

# store_app_state <apps-get-file>: sets STORE_ID_WORD (same|different|missing) and STORE_PENDING_WORD (yes|no|none|unknown),
# or stops when the answer is not usable.
store_app_state() {
    local file="$1" result="${STORE_WORK}/app-state.txt" status=0
    "${STORE_PY}" "${STORE_LIB_DIR}/store_tool.py" app-state "${file}" "${STORE_PRODUCT_ID}" "${result}" || status=$?
    if [[ "${status}" -ne 0 ]]; then
        store_fail "The Store's answer for the app could not be read (it holds no JSON object). Nothing was published. The answer is not shown. Rerun this job; if it repeats, the Store CLI's output may have changed."
    fi
    STORE_ID_WORD="$(sed -n 's/^id=//p' "${result}")"
    STORE_PENDING_WORD="$(sed -n 's/^pending=//p' "${result}")"
    if [[ "${STORE_ID_WORD}" != "same" ]]; then
        store_fail "The Store's answer does not name the app that STORE_PRODUCT_ID names (${STORE_ID_WORD}). Nothing was published. Check STORE_PRODUCT_ID on the environment 'microsoft-store'."
    fi
}

# store_refuse_pending: the pending-draft refusal (the CLI's publish would delete a pending draft).
store_refuse_pending() {
    case "${STORE_PENDING_WORD}" in
        no | none) ;;
        yes) store_fail "A Store draft is still pending. Submit it or delete it in Partner Center, then rerun this job. Nothing was published." ;;
        *) store_fail "The Store reports a pending submission in a form this job does not understand. Nothing was published. Look in Partner Center, then rerun this job." ;;
    esac
}
