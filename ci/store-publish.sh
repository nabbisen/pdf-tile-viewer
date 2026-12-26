#!/usr/bin/env bash
# `publish` (RFC 052 § 3.4, R2, R4): uploads THIS run's MSIX into a Store draft that is NOT committed, reads the
# draft back, and says what the owner does next. The commit is the owner's, in Partner Center (RFC 052 § 9a R2).
#
# Usage: ci/store-publish.sh <msix-file> <version>      (version = X.Y.Z, the tag)
# Environment: as ci/store-check.sh; MSSTORE (the CLI).
#
# The Store CLI's `publish` DELETES a pending draft (verified in the CLI's source, v0.4.5), so the pending state
# is checked again here, immediately before it. Every message says which side of the upload a failure is on.
# Nothing the Store answers is printed; an upload address is a credential and is masked.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"

MSIX="${1:?usage: store-publish.sh <msix-file> <version>}"
VERSION="${2:?usage: store-publish.sh <msix-file> <version>}"
if [[ ! "${VERSION}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    store_fail "The version '${VERSION}' is not a stable X.Y.Z. Nothing was uploaded."
fi
EXPECTED_NAME="pdf-tile-viewer-${VERSION}.0.msix"
if [[ ! -f "${MSIX}" ]]; then
    store_fail "The package ${MSIX} does not exist. Nothing was uploaded."
fi
if [[ "$(basename "${MSIX}")" != "${EXPECTED_NAME}" ]]; then
    store_fail "The package is named $(basename "${MSIX}"), not ${EXPECTED_NAME}. Nothing was uploaded."
fi

store_require_env
store_pick_python
store_work_dir
trap 'rm -rf "${STORE_WORK}"' EXIT

store_sign_in
store_apps_get "${STORE_WORK}/apps-before.json"
store_app_state "${STORE_WORK}/apps-before.json"
store_refuse_pending

# The CLI keeps its own files below TMP/TEMP; a fresh folder keeps this run's upload apart.
mkdir "${STORE_WORK}/cli-tmp"
CLI_TMP="$(store_native_path "${STORE_WORK}/cli-tmp")"
publish_status=0
TMP="${CLI_TMP}" TEMP="${CLI_TMP}" store_run_quiet "${STORE_WORK}/publish.txt" \
    store_cli publish "$(store_native_path "${MSIX}")" -id "${STORE_PRODUCT_ID}" --noCommit || publish_status=$?
if [[ "${publish_status}" -ne 0 ]]; then
    echo "The Store CLI's last lines (addresses removed):" >&2
    tail -n 25 "${STORE_WORK}/publish.txt" | store_redact >&2 || true
    store_fail "The upload to the Store draft failed (the CLI's exit code was ${publish_status}). Nothing was committed. Nothing was submitted. A half-made draft may exist in Partner Center: look there before rerunning this job (the next run refuses while a draft is pending)."
fi

# Read the draft back (the answers go to files, never to the log).
sub_status=0
store_cli submission get "${STORE_PRODUCT_ID}" < /dev/null > "${STORE_WORK}/draft.json" 2> "${STORE_WORK}/draft-stderr.txt" || sub_status=$?
if [[ "${sub_status}" -ne 0 ]]; then
    store_fail "The package was uploaded, but the draft could not be read back (the CLI's exit code was ${sub_status}). Nothing was committed by this job. Look at the draft in Partner Center before doing anything else."
fi
store_apps_get "${STORE_WORK}/apps-after.json" "The package was uploaded, but the Store did not answer for the app afterwards. Nothing was committed by this job. Look at the draft in Partner Center before doing anything else."
"${STORE_PY}" "${SCRIPT_DIR}/store_tool.py" draft-check "${STORE_WORK}/draft.json" "${STORE_WORK}/apps-after.json" "${EXPECTED_NAME}" "${STORE_WORK}/draft-result.txt" || \
    store_fail "The draft could not be read back (the Store's answer holds no JSON object). The package may be uploaded. Nothing was committed by this job. Look at the draft in Partner Center before doing anything else."
DRAFT_ID_WORD="$(sed -n 's/^id=//p' "${STORE_WORK}/draft-result.txt")"
DRAFT_STATUS="$(sed -n 's/^status=//p' "${STORE_WORK}/draft-result.txt")"
DRAFT_PACKAGE="$(sed -n 's/^package=//p' "${STORE_WORK}/draft-result.txt")"
DRAFT_PENDING="$(sed -n 's/^pending=//p' "${STORE_WORK}/draft-result.txt")"

if [[ "${DRAFT_STATUS}" != "PendingCommit" ]]; then
    store_fail "The draft's status is '${DRAFT_STATUS}', not 'PendingCommit': it may have been committed although --noCommit was given. Do NOT rerun this job. Look in Partner Center first; this job did not commit anything on purpose."
fi
if [[ "${DRAFT_ID_WORD}" != "yes" || "${DRAFT_PENDING}" != "same" ]]; then
    store_fail "The draft read back is not the app's pending submission. Nothing was committed by this job. Look at the drafts in Partner Center before doing anything else."
fi
if [[ "${DRAFT_PACKAGE}" != "yes" ]]; then
    store_fail "The draft does not list ${EXPECTED_NAME}. Nothing was committed by this job. Look at the draft in Partner Center; delete it there if it is wrong, then rerun this job."
fi

store_summary "Store: the draft for ${VERSION} is ready and NOT submitted (it holds ${EXPECTED_NAME}). Next, in Partner Center: open the app's pending submission, write \"What's new\" for ${VERSION} in each listing language, check the rest, and submit it. Until then the Store shows the previous version."
