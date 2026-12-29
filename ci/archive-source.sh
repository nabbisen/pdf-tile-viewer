#!/usr/bin/env bash
# Build the source archive of a commit (RFC 054 § 4).
#
# Usage:
#   ci/archive-source.sh [output_dir] [commit]
#
#   output_dir  default: <repo>/dist
#   commit      default: HEAD (the commit the checkout is on; a tag run: the tagged commit)
#
# Produces:
#   <output_dir>/pdf-tile-viewer-vX.Y.Z.tar.gz        (X.Y.Z = `version` of the Cargo.toml AT THAT COMMIT)
#
# The archive is `git archive` of the commit: exactly the files git tracks there, minus the paths a
# `.gitattributes` marks `export-ignore` (none today), under the top directory pdf-tile-viewer-vX.Y.Z/.
# It does not depend on the working tree (untracked or ignored files, target/, dist/, .git-exclude/ never
# get in), on the user, or on the umask; every file carries the commit's time. The same commit gives the
# same uncompressed tar stream; the .gz bytes also depend on the gzip version, so the check compares the
# tar stream. Binaries are not made reproducible by this.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
OUTPUT_DIR="${1:-${REPO_ROOT}/dist}"
COMMIT_ARG="${2:-HEAD}"

fail() { echo "archive-source: $*" >&2; exit 1; }

COMMIT="$(git -C "${REPO_ROOT}" rev-parse --verify --quiet "${COMMIT_ARG}^{commit}")" \
    || fail "not a commit: ${COMMIT_ARG}"

APP_VERSION="$(git -C "${REPO_ROOT}" show "${COMMIT}:Cargo.toml" | grep '^version' | head -1 | sed 's/.*= *"//;s/".*//')"
[[ "${APP_VERSION}" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.-]+)?$ ]] \
    || fail "no usable version in Cargo.toml at ${COMMIT_ARG} (got '${APP_VERSION}')"
ARCHIVE_ROOT="pdf-tile-viewer-v${APP_VERSION}"
ARCHIVE_FILE="${ARCHIVE_ROOT}.tar.gz"

mkdir -p "${OUTPUT_DIR}"
OUTPUT_ABS="$(cd "${OUTPUT_DIR}" && pwd)"
TMP_ARCHIVE="$(mktemp "${OUTPUT_ABS}/${ARCHIVE_FILE}.tmp.XXXXXX")"
trap 'rm -f "${TMP_ARCHIVE}"' EXIT

# tar.umask is fixed (0022: files 0644, executables 0755) so that the modes do not depend on the machine.
if ! git -C "${REPO_ROOT}" -c tar.umask=0022 archive --format=tar --prefix="${ARCHIVE_ROOT}/" "${COMMIT}" \
    | gzip -n > "${TMP_ARCHIVE}"; then
    fail "git archive failed"
fi

mv "${TMP_ARCHIVE}" "${OUTPUT_ABS}/${ARCHIVE_FILE}"
trap - EXIT

echo "Source archive: ${OUTPUT_ABS}/${ARCHIVE_FILE} (commit ${COMMIT})"
ls -lh "${OUTPUT_ABS}/${ARCHIVE_FILE}"
echo ""
echo "Verify layout:"
tar -tzf "${OUTPUT_ABS}/${ARCHIVE_FILE}" | awk 'NR <= 12 { print }'
