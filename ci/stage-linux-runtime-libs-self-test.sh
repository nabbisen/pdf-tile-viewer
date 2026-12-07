#!/usr/bin/env bash
# Self-test of ci/stage-linux-runtime-libs.sh (RFC 045). Real ELF fixtures built with `cc`, real ldd and
# readelf; only the Debian package database is stubbed (dpkg, dpkg-query, the copyright file), so it runs
# on any Linux with a C compiler. The real package database is exercised by the release build itself.

set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]] || ! command -v cc >/dev/null 2>&1; then
    echo "skipped: stage-linux-runtime-libs self-test needs Linux and a C compiler"
    exit 0
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STAGE_SCRIPT="${SCRIPT_DIR}/stage-linux-runtime-libs.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/stage-libs-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# ── fixtures ──────────────────────────────────────────────────────────────────
mkdir -p "${WORK}/src" "${WORK}/libs" "${WORK}/doc/libxdo3" "${WORK}/stubs"
echo 'int xdo_new(void) { return 0; }' > "${WORK}/src/xdo.c"
echo 'int xdo_new(void); int main(void) { return xdo_new(); }' > "${WORK}/src/main.c"
cc -shared -fPIC -Wl,-soname,libxdo.so.3 -o "${WORK}/libs/libxdo.so.3" "${WORK}/src/xdo.c"
cc "${WORK}/src/main.c" -o "${WORK}/pdf-tile-viewer" -Wl,--no-as-needed -L"${WORK}/libs" -l:libxdo.so.3 \
    -Wl,-rpath,"${WORK}/libs"
printf 'Files: *\nCopyright: Jordan Sissel\nLicense: BSD-3-clause (fixture text)\n' > "${WORK}/doc/libxdo3/copyright"

# A stub package database: owns the fixture library as libxdo3:amd64 1:3.20160805.1-5build1.
cat > "${WORK}/stubs/dpkg" <<'STUB'
#!/usr/bin/env bash
# dpkg -S <path>
[[ "${1:-}" == "-S" ]] || exit 2
if [[ -n "${STUB_NO_OWNER:-}" ]]; then echo "dpkg-query: no path found matching pattern $2" >&2; exit 1; fi
echo "libxdo3:amd64: $2"
STUB
cat > "${WORK}/stubs/dpkg-query" <<'STUB'
#!/usr/bin/env bash
printf 'libxdo3 1:3.20160805.1-5build1\n'
STUB
chmod +x "${WORK}/stubs/dpkg" "${WORK}/stubs/dpkg-query"
export DPKG="${WORK}/stubs/dpkg" DPKG_QUERY="${WORK}/stubs/dpkg-query" DOC_ROOT="${WORK}/doc"

run_ok() { # <label>
    rm -rf "${WORK}/stage" "${WORK}/prov.txt" "${WORK}/section.txt"
    bash "${STAGE_SCRIPT}" "${WORK}/pdf-tile-viewer" "${WORK}/stage" "${WORK}/prov.txt" "${WORK}/section.txt" \
        > "${WORK}/out.log" 2>&1 || { cat "${WORK}/out.log" >&2; fail "$1: expected success"; }
}
run_fails() { # <label> <message part>
    rm -rf "${WORK}/stage" "${WORK}/prov.txt" "${WORK}/section.txt"
    if bash "${STAGE_SCRIPT}" "${WORK}/pdf-tile-viewer" "${WORK}/stage" "${WORK}/prov.txt" "${WORK}/section.txt" \
        > "${WORK}/out.log" 2>&1; then
        fail "$1: expected failure"
    fi
    grep -q -F -- "$2" "${WORK}/out.log" || { cat "${WORK}/out.log" >&2; fail "$1: message lacks '$2'"; }
    echo "expected failure passed: $1"
}

# ── the good case ─────────────────────────────────────────────────────────────
run_ok "good case"
[[ -f "${WORK}/stage/lib/libxdo.so.3" && ! -L "${WORK}/stage/lib/libxdo.so.3" ]] || fail "lib/libxdo.so.3 is not a regular file"
cmp -s "${WORK}/libs/libxdo.so.3" "${WORK}/stage/lib/libxdo.so.3" || fail "the copy differs from the library"
cmp -s "${WORK}/doc/libxdo3/copyright" "${WORK}/stage/lib/LICENSE-xdotool" || fail "LICENSE-xdotool is not the package's copyright file"
SHA="$(sha256sum "${WORK}/libs/libxdo.so.3" | awk '{print $1}')"
grep -q -F "package libxdo3 1:3.20160805.1-5build1, SHA-256 ${SHA}" "${WORK}/prov.txt" || fail "provenance line is wrong: $(cat "${WORK}/prov.txt")"
grep -q -F "${SHA}" "${WORK}/out.log" || fail "the hash is not printed in the log"
grep -q -F "License: BSD-3-clause (fixture text)" "${WORK}/section.txt" || fail "the section lacks the copyright text"
grep -q -F "xdotool / libxdo" "${WORK}/section.txt" || fail "the section lacks its heading"
echo "good case passed"

# A symlink chain resolves to the file that is copied (never a symlink in the archive).
mkdir -p "${WORK}/chain"
cp "${WORK}/libs/libxdo.so.3" "${WORK}/chain/libxdo.so.3.0.0"
ln -sf libxdo.so.3.0.0 "${WORK}/chain/libxdo.so.3"
cc "${WORK}/src/main.c" -o "${WORK}/chain-bin" -Wl,--no-as-needed -L"${WORK}/chain" -l:libxdo.so.3 -Wl,-rpath,"${WORK}/chain"
rm -rf "${WORK}/stage"
bash "${STAGE_SCRIPT}" "${WORK}/chain-bin" "${WORK}/stage" "${WORK}/prov.txt" "${WORK}/section.txt" > /dev/null
[[ -f "${WORK}/stage/lib/libxdo.so.3" && ! -L "${WORK}/stage/lib/libxdo.so.3" ]] || fail "symlink chain: the copy is a symlink"
echo "symlink chain passed"

# ── the failures ──────────────────────────────────────────────────────────────
# 1. wrong SONAME under the right file name
cp "${WORK}/libs/libxdo.so.3" "${WORK}/libs/libxdo.so.3.saved"
cc -shared -fPIC -Wl,-soname,libxdo.so.4 -o "${WORK}/libs/libxdo.so.3" "${WORK}/src/xdo.c"
run_fails "wrong SONAME" "has SONAME 'libxdo.so.4', expected 'libxdo.so.3'"
# 2. empty file
: > "${WORK}/libs/libxdo.so.3"
run_fails "empty library (the loader rejects it)" "ldd failed"
mv "${WORK}/libs/libxdo.so.3.saved" "${WORK}/libs/libxdo.so.3"
# 3. library not found by the loader
mv "${WORK}/libs/libxdo.so.3" "${WORK}/libs/gone"
run_fails "libxdo not found" "not found"
mv "${WORK}/libs/gone" "${WORK}/libs/libxdo.so.3"
# 4. a binary that does not need libxdo at all
echo 'int main(void) { return 0; }' > "${WORK}/src/plain.c"
cc "${WORK}/src/plain.c" -o "${WORK}/plain-bin"
if bash "${STAGE_SCRIPT}" "${WORK}/plain-bin" "${WORK}/stage2" "${WORK}/p2" "${WORK}/s2" > "${WORK}/out.log" 2>&1; then fail "binary without libxdo: expected failure"; fi
grep -q "shows no libxdo.so.3" "${WORK}/out.log" || fail "binary without libxdo: wrong message"
echo "expected failure passed: binary without libxdo"
# 5. no owning package
STUB_NO_OWNER=1 run_fails "no owning package" "no Debian package owns"
# 6. copyright file missing / empty
mv "${WORK}/doc/libxdo3/copyright" "${WORK}/doc/libxdo3/copyright.saved"
run_fails "copyright missing" "copyright file is missing or empty"
: > "${WORK}/doc/libxdo3/copyright"
run_fails "copyright empty" "copyright file is missing or empty"
mv "${WORK}/doc/libxdo3/copyright.saved" "${WORK}/doc/libxdo3/copyright"
# 7. no binary
if bash "${STAGE_SCRIPT}" "${WORK}/nope" "${WORK}/s" "${WORK}/p" "${WORK}/q" > /dev/null 2>&1; then fail "missing binary: expected failure"; fi
run_ok "good case again after the failures"

echo "stage-linux-runtime-libs self-test passed"
