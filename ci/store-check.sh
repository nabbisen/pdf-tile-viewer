#!/usr/bin/env bash
# `store-check` (RFC 052 § 3.3, R1, R2, R4): read-only proof, before the GitHub Release exists, that the Store
# will take this tag's draft: the five values are present, the sign-in works, the app answers to the Store ID,
# and NO submission is pending. It publishes, commits and deletes nothing: it runs `reconfigure`, `settings`
# and `apps get` of the Store CLI and nothing else.
#
# Environment: AZURE_AD_TENANT_ID, AZURE_AD_APPLICATION_CLIENT_ID, AZURE_AD_APPLICATION_SECRET, SELLER_ID,
# STORE_PRODUCT_ID (the environment `microsoft-store`'s secrets, passed in by the workflow); MSSTORE (the CLI).
# Output: no Store answer, no id, no address; one plain summary line.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"

store_require_env
store_pick_python
store_work_dir
trap 'rm -rf "${STORE_WORK}"' EXIT

store_sign_in
store_apps_get "${STORE_WORK}/apps.json"
store_app_state "${STORE_WORK}/apps.json"
store_refuse_pending

store_summary "Store: on for this tag; signed in, the app answers to the Store ID, no draft pending. Nothing has been published."
