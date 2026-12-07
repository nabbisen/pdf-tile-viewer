#!/usr/bin/env bash
# Stage the one runtime library the Linux archive bundles: libxdo.so.3 (RFC 045 § 4).
#
# Usage:
#   ci/stage-linux-runtime-libs.sh <built-binary> <stage-dir> <provenance-file> <licence-section-file>
#
# Resolves libxdo.so.3 from the built binary itself (`ldd`), the file the linker and loader found on this
# machine, and copies that FILE (never a symlink) to <stage-dir>/lib/libxdo.so.3. Fails when: the binary
# has no libxdo.so.3 line or it is "not found"; the file's SONAME is not exactly libxdo.so.3; the file is
# empty; the owning Debian package cannot be found; the package's copyright file is missing or empty.
#
# Also writes
#   <stage-dir>/lib/LICENSE-xdotool     the package's own copyright file, copied (never retyped)
#   <provenance-file>                   package, version and SHA-256 of the copy (for notes.txt); also printed
#   <licence-section-file>              a section for THIRD-PARTY-LICENSES.txt (ci/generate-third-party-licenses.sh
#                                       --extra-dir): heading, provenance, the copyright text
#
# Debian/Ubuntu only (the release runner and the machines that run ci/package-linux.sh). Environment, for the
# self-test only: LDD, DPKG, DPKG_QUERY (commands), DOC_ROOT (default /usr/share/doc).

set -euo pipefail

BINARY="${1:?usage: stage-linux-runtime-libs.sh <built-binary> <stage-dir> <provenance-file> <licence-section-file>}"
STAGE="${2:?missing stage dir}"
PROVENANCE="${3:?missing provenance file}"
SECTION="${4:?missing licence section file}"

LDD="${LDD:-ldd}"
DPKG="${DPKG:-dpkg}"
DPKG_QUERY="${DPKG_QUERY:-dpkg-query}"
DOC_ROOT="${DOC_ROOT:-/usr/share/doc}"
SONAME="libxdo.so.3"

fail() { echo "stage-linux-runtime-libs: $*" >&2; exit 1; }

[[ -f "${BINARY}" ]] || fail "binary not found: ${BINARY}"

# 1. The file the binary resolves libxdo.so.3 to on this machine.
LDD_OUT="$("${LDD}" "${BINARY}")" || fail "ldd failed on ${BINARY}"
LINE="$(printf '%s\n' "${LDD_OUT}" | awk -v lib="${SONAME}" '$1 == lib && $2 == "=>" { print; exit }')"
[[ -n "${LINE}" ]] || fail "ldd shows no ${SONAME} for ${BINARY} (does the binary still link libxdo?)"
RESOLVED="$(printf '%s\n' "${LINE}" | awk '{ print $3 }')"
[[ -n "${RESOLVED}" && "${RESOLVED}" != "not" ]] || fail "${SONAME} is 'not found' for ${BINARY} (install libxdo-dev)"
REAL="$(readlink -f "${RESOLVED}")"
[[ -f "${REAL}" ]] || fail "${SONAME} resolves to ${RESOLVED}, which is not a file"
[[ -s "${REAL}" ]] || fail "${REAL} is empty"

# 2. Its SONAME must be exactly libxdo.so.3.
ACTUAL_SONAME="$(readelf -d "${REAL}" | sed -n 's/.*(SONAME).*\[\(.*\)\].*/\1/p' | head -1)"
[[ "${ACTUAL_SONAME}" == "${SONAME}" ]] || fail "${REAL} has SONAME '${ACTUAL_SONAME}', expected '${SONAME}'"

# 3. Provenance: the owning package, its version, the hash of what is copied.
OWNER_LINE="$("${DPKG}" -S "${REAL}" 2>/dev/null | head -1 || true)"
[[ -n "${OWNER_LINE}" ]] || OWNER_LINE="$("${DPKG}" -S "${RESOLVED}" 2>/dev/null | head -1 || true)"
[[ -n "${OWNER_LINE}" ]] || fail "no Debian package owns ${REAL} (dpkg -S found nothing)"
PACKAGE_ARCH="${OWNER_LINE%%: *}"           # libxdo3:amd64  (or libxdo3)
PACKAGE="${PACKAGE_ARCH%%:*}"               # libxdo3
# shellcheck disable=SC2016 # ${Package} and ${Version} are dpkg-query fields, not shell variables
PKG_VERSION_LINE="$("${DPKG_QUERY}" -W -f='${Package} ${Version}\n' "${PACKAGE_ARCH}")" \
    || fail "dpkg-query cannot read ${PACKAGE_ARCH}"
[[ "${PKG_VERSION_LINE}" == "${PACKAGE} "?* ]] || fail "unexpected dpkg-query output: '${PKG_VERSION_LINE}'"
VERSION="${PKG_VERSION_LINE#"${PACKAGE} "}"
SHA256="$(sha256sum "${REAL}" | awk '{ print $1 }')"

# 4. The package's own copyright file.
COPYRIGHT="${DOC_ROOT}/${PACKAGE}/copyright"
[[ -s "${COPYRIGHT}" ]] || fail "the package's copyright file is missing or empty: ${COPYRIGHT}"

# 5. Copy: a regular file, not a symlink.
mkdir -p "${STAGE}/lib" "$(dirname "${SECTION}")" "$(dirname "${PROVENANCE}")"
cp "${REAL}" "${STAGE}/lib/${SONAME}"
cp "${COPYRIGHT}" "${STAGE}/lib/LICENSE-xdotool"
[[ -f "${STAGE}/lib/${SONAME}" && ! -L "${STAGE}/lib/${SONAME}" && -s "${STAGE}/lib/${SONAME}" ]] \
    || fail "the copy ${STAGE}/lib/${SONAME} is not a non-empty regular file"
COPIED_SHA="$(sha256sum "${STAGE}/lib/${SONAME}" | awk '{ print $1 }')"
[[ "${COPIED_SHA}" == "${SHA256}" ]] || fail "the copy differs from the original"

PROVENANCE_TEXT="Bundled lib/${SONAME} (xdotool's libxdo, BSD-3-Clause): package ${PACKAGE} ${VERSION}, SHA-256 ${SHA256}"
printf '%s\n' "${PROVENANCE_TEXT}" > "${PROVENANCE}"
echo "stage-linux-runtime-libs: ${PROVENANCE_TEXT}"

{
    echo "================================================================================"
    echo "xdotool / libxdo (bundled shared library, Linux archive)"
    echo "================================================================================"
    echo
    echo "The Linux archive contains lib/${SONAME}, the libxdo library of the xdotool project (BSD-3-Clause),"
    echo "unmodified, taken from the ${PACKAGE} package ${VERSION} of the build machine (SHA-256 ${SHA256})."
    echo "It is also in the archive as lib/LICENSE-xdotool. The package's own copyright file follows, copied"
    echo "in full."
    echo
    echo "--------------------------------------------------------------------------------"
    echo "/usr/share/doc/${PACKAGE}/copyright"
    echo "--------------------------------------------------------------------------------"
    echo
    cat "${COPYRIGHT}"
} > "${SECTION}"
