#!/usr/bin/env bash
# Self-test of ci/generate-third-party-licenses.sh (RFC 046). Needs the pinned cargo-about
# (ci/install-cargo-about.sh) and network access (the pinned PDFium archive is downloaded and verified).
#
# Proves, with the real Linux dependency set:
#   - the file is generated, has the fixed sections, and is not under the size floor;
#   - the extra-sections hook (RFC 045's slot for xdotool/libxdo) appends *.txt files last, in name order,
#     and ignores other files;
#   - a crate without a licence file that is not recorded fails the generation (not a silent omission);
#   - an unknown release name and a missing extra directory fail.
# Usage: ci/generate-third-party-licenses-self-test.sh   (ABOUT_OFFLINE=1 for a warm local cargo cache)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GEN="${SCRIPT_DIR}/generate-third-party-licenses.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/generate-licences-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

mkdir -p "${WORK}/extra"
printf 'EXTRA-B-SECTION\n' > "${WORK}/extra/20-b.txt"
printf 'EXTRA-A-SECTION\n' > "${WORK}/extra/10-a.txt"
printf 'NOT-A-SECTION\n' > "${WORK}/extra/readme.md"
# A source text that is not UTF-8 (Latin-1 "©", as in PDFium's FreeType licence): converted, never copied raw.
printf 'LATIN1-SECTION copyright \251 <year>\n' > "${WORK}/extra/30-latin1.txt"

bash "${GEN}" linux-x64 "${WORK}/out/THIRD-PARTY-LICENSES.txt" --extra-dir "${WORK}/extra"
OUT="${WORK}/out/THIRD-PARTY-LICENSES.txt"

grep -q -F "third-party licences: Rust crates" "${OUT}" || fail "no crates section"
grep -q -F "Crates without a licence file of their own" "${OUT}" || fail "no gaps section"
grep -q -F "PDFium chromium/" "${OUT}" || fail "no PDFium section"
grep -q -F "licenses/freetype.txt" "${OUT}" || fail "PDFium's licenses/ files are not copied in"
grep -q -F "EXTRA-A-SECTION" "${OUT}" || fail "extra section A missing"
iconv -f UTF-8 -t UTF-8 "${OUT}" > /dev/null 2>&1 || fail "the generated file is not valid UTF-8"
grep -q -F "LATIN1-SECTION copyright ©" "${OUT}" || fail "the Latin-1 source was not converted to UTF-8 (© missing)"
# The checker itself rejects a file that is not UTF-8.
{ echo "third-party licences: Rust crates"; echo "PDFium x"; printf 'bad \251\n'; } > "${WORK}/not-utf8.txt"
if THIRD_PARTY_LICENSES_MIN_BYTES=1 bash "${SCRIPT_DIR}/check-third-party-licenses-file.sh" "${WORK}/not-utf8.txt" > /dev/null 2>&1; then
    fail "the checker accepted a file that is not valid UTF-8"
fi
grep -q -F "NOT-A-SECTION" "${OUT}" && fail "a non-.txt file was appended"
a="$(grep -n -F EXTRA-A-SECTION "${OUT}" | cut -d: -f1)"
b="$(grep -n -F EXTRA-B-SECTION "${OUT}" | cut -d: -f1)"
p="$(grep -n -F "PDFium chromium/" "${OUT}" | head -1 | cut -d: -f1)"
(( p < a && a < b )) || fail "extra sections are not last and in name order (pdfium ${p}, a ${a}, b ${b})"
grep -q -i "GNU Lesser General Public" "${OUT}" && fail "an LGPL text is in the file"

# A crate without a licence file that is not recorded must fail the generation.
: > "${WORK}/empty-list.txt"
if NO_LICENCE_FILE_LIST="${WORK}/empty-list.txt" bash "${GEN}" linux-x64 "${WORK}/bad.txt" > "${WORK}/bad.log" 2>&1; then
    fail "generation passed with unrecorded crates without a licence file"
fi
grep -q "not recorded" "${WORK}/bad.log" || fail "the failure does not say why"
[[ ! -e "${WORK}/bad.txt" ]] || fail "a file was written although the generation failed"

if bash "${GEN}" plan9 "${WORK}/x.txt" > /dev/null 2>&1; then fail "an unknown release name passed"; fi
if bash "${GEN}" linux-x64 "${WORK}/x.txt" --extra-dir "${WORK}/nope" > /dev/null 2>&1; then fail "a missing extra dir passed"; fi

echo "generate-third-party-licenses self-test passed"
