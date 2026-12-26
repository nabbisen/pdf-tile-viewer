#!/usr/bin/env bash
# Install the pinned Microsoft Store Developer CLI (ci/msstore-cli.version) from its release asset,
# checksum-verified before anything is unpacked (RFC 052 § 3.5, R7). The CLI receives the Store credentials, so
# it is pinned like every other tool of the release pipeline; it is not part of the product.
#
# Usage: ci/install-msstore.sh <install-dir>        (adds <install-dir> to $GITHUB_PATH when that is set)
# Windows x64 asset only: the Store jobs run on windows-latest.
# Overrides, for the self-tests only (the structure check refuses them in any workflow): TOOL_CHECKSUMS_FILE (the
# checksum file), MSSTORE_DOWNLOAD_BASE (the address the asset is fetched from; https only), MSSTORE_ARCHIVE_FILE
# (a local file used instead of a download; its checksum is verified all the same).
#
# Fails closed: on a missing pin, a download error, or a checksum mismatch nothing is unpacked and the
# download is deleted.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="${1:?usage: install-msstore.sh <install-dir>}"
if command -v cygpath >/dev/null 2>&1; then DEST="$(cygpath -u "${DEST}")"; fi
VERSION="$(tr -d '[:space:]' < "${SCRIPT_DIR}/msstore-cli.version")"
CHECKSUMS="${TOOL_CHECKSUMS_FILE:-${SCRIPT_DIR}/tool-checksums.txt}"
ASSET="MSStoreCLI-win-x64.zip"
BASE="${MSSTORE_DOWNLOAD_BASE:-https://github.com/microsoft/msstore-cli/releases/download/v${VERSION}}"

case "${BASE}" in
    https://*) ;;
    *) echo "install-msstore: the download address must be https; nothing was downloaded." >&2; exit 1 ;;
esac

EXPECTED="$(awk -v tool="msstore-cli" -v ver="${VERSION}" -v asset="${ASSET}" \
    '$1 !~ /^#/ && $2 == tool && $3 == ver && $4 == asset { print $1; exit }' "${CHECKSUMS}")"
if [[ -z "${EXPECTED}" ]]; then
    echo "install-msstore: no checksum for msstore-cli ${VERSION} (${ASSET}) in ${CHECKSUMS}; nothing was downloaded." >&2
    exit 1
fi
if [[ ! "${EXPECTED}" =~ ^[0-9a-f]{64}$ ]]; then
    echo "install-msstore: the pinned checksum for msstore-cli ${VERSION} is malformed; nothing was downloaded." >&2
    exit 1
fi

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
if command -v cygpath >/dev/null 2>&1; then TMP_PARENT="$(cygpath -u "${TMP_PARENT}")"; fi
WORK="$(mktemp -d "${TMP_PARENT%/}/msstore.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

if [[ -n "${MSSTORE_ARCHIVE_FILE:-}" ]]; then
    cp "${MSSTORE_ARCHIVE_FILE}" "${WORK}/${ASSET}"
else
    curl_status=0
    curl --proto '=https' --tlsv1.2 -fsSL --retry 3 --connect-timeout 20 -o "${WORK}/${ASSET}" "${BASE}/${ASSET}" || curl_status=$?
    if [[ "${curl_status}" -ne 0 ]]; then
        echo "install-msstore: the download failed (curl exit ${curl_status}); nothing was unpacked." >&2
        exit 1
    fi
fi

if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${WORK}/${ASSET}" | awk '{print $1}')"
else
    ACTUAL="$(shasum -a 256 "${WORK}/${ASSET}" | awk '{print $1}')"
fi
if [[ "${ACTUAL}" != "${EXPECTED}" ]]; then
    rm -f "${WORK}/${ASSET}"
    echo "install-msstore: MISMATCH for ${ASSET} ${VERSION}: the download does not match the pinned SHA-256; it was deleted and nothing was unpacked." >&2
    exit 1
fi

# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"
store_pick_python
mkdir -p "${DEST}"
"${STORE_PY}" "${SCRIPT_DIR}/store_tool.py" unzip "${WORK}/${ASSET}" "${DEST}"
if [[ ! -f "${DEST}/msstore.exe" ]]; then
    echo "install-msstore: the archive did not contain msstore.exe; the install folder was left as it is." >&2
    exit 1
fi
if [[ -n "${GITHUB_PATH:-}" ]]; then
    if command -v cygpath >/dev/null 2>&1; then cygpath -w "${DEST}" >> "${GITHUB_PATH}"; else echo "${DEST}" >> "${GITHUB_PATH}"; fi
fi
echo "install-msstore: msstore ${VERSION} (SHA-256 ${ACTUAL}) installed in ${DEST}"
