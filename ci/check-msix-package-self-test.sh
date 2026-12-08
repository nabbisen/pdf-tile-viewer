#!/usr/bin/env bash
# Self-test of ci/check-msix-package.sh (RFC 047). The good case is the REAL manifest and assets of
# packaging/windows, staged by ci/stage-msix.sh with a dummy executable; every other case is a copy with
# exactly one defect and must fail, naming the rule. Runs on Linux (and anywhere with bash and python).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="${SCRIPT_DIR}/check-msix-package.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/check-msix-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

if command -v python3 >/dev/null 2>&1; then PY=python3; else PY=python; fi
fail() { echo "FAIL: $*" >&2; exit 1; }

# ── the real staged root ──────────────────────────────────────────────────────
echo dummy > "${WORK}/pdf-tile-viewer.exe"
echo dummy > "${WORK}/pdfium.dll"
{
    echo "third-party licences: Rust crates"
    echo "PDFium chromium/7920"
    head -c 250000 /dev/zero | tr '\0' 'x'
} > "${WORK}/licences.txt"
bash "${SCRIPT_DIR}/stage-msix.sh" "${WORK}/pdf-tile-viewer.exe" "${WORK}/pdfium.dll" "${WORK}/base/root" "${WORK}/licences.txt" > /dev/null
BASE="${WORK}/base/root"
VERSION_FILE="${WORK}/base/msix-version.txt"
# the bundled runtime DLLs of the real package are fine
touch "${BASE}/vcruntime140.dll" "${BASE}/vcruntime140_1.dll" "${BASE}/msvcp140.dll"

bash "${CHECK}" "${BASE}" "${VERSION_FILE}" > /dev/null || fail "the real staged root must pass"
echo "good case passed"

fresh() { rm -rf "${WORK}/case"; cp -a "${BASE}" "${WORK}/case"; }
expect_fail() { # <label> <message part> [extra args...]
    local label="$1" part="$2"
    shift 2
    if bash "${CHECK}" "${WORK}/case" "${VERSION_FILE}" "$@" > "${WORK}/out.log" 2>&1; then
        cat "${WORK}/out.log" >&2; fail "${label}: expected failure"
    fi
    grep -q -F -- "${part}" "${WORK}/out.log" || { cat "${WORK}/out.log" >&2; fail "${label}: message lacks '${part}'"; }
    echo "expected failure passed: ${label}"
}
edit_manifest() { # <python expression on string s>
    "${PY}" -I - "${WORK}/case/AppxManifest.xml" "$1" <<'PYEOF'
import re, sys
p, expr = sys.argv[1], sys.argv[2]
s = open(p, encoding="utf-8").read()
t = eval(expr)
assert t != s, "the edit changed nothing"
open(p, "w", encoding="utf-8").write(t)
PYEOF
}
make_png() { # <file> <width> <height>
    "${PY}" -I - "$1" "$2" "$3" <<'PYEOF'
import struct, sys, zlib
path, w, h = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
def chunk(t, d):
    c = struct.pack(">I", len(d)) + t + d
    return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
raw = b"".join(b"\x00" + b"\x00\x00\x00\xff" * w for _ in range(h))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
open(path, "wb").write(png)
PYEOF
}

# ── manifest defects ──────────────────────────────────────────────────────────
fresh; edit_manifest 're.sub(r"(Version=\")[^\"]*(\")", r"\g<1>7.7.7.1\g<2>", s, count=1)'
expect_fail "version not X.Y.Z.0" "is not X.Y.Z.0"
fresh; edit_manifest 're.sub(r"(Version=\")[^\"]*(\")", r"\g<1>7.7.7.0\g<2>", s, count=1)'
expect_fail "version differs from the version file" "differs from"
fresh; edit_manifest 're.sub(r"\s+ProcessorArchitecture=\"[^\"]*\"", "", s, count=1)'
expect_fail "architecture absent (neutral)" "ProcessorArchitecture is 'absent'"
fresh; edit_manifest 're.sub(r"ProcessorArchitecture=\"x64\"", "ProcessorArchitecture=\"arm64\"", s, count=1)'
expect_fail "architecture not x64" "expected 'x64'"
fresh; edit_manifest 're.sub(r"Publisher=\"[^\"]*\"", "Publisher=\"\"", s, count=1)'
expect_fail "empty Publisher" "Identity has no Publisher"
fresh; edit_manifest 're.sub(r"(<Identity[^>]*?\sName=)\"[^\"]*\"", lambda m: m.group(1) + chr(34) * 2, s, count=1)'
expect_fail "empty Identity Name" "Identity has no Name"
fresh; edit_manifest 's.replace("<rescap:Capability Name=\"runFullTrust\"/>", "<rescap:Capability Name=\"runFullTrust\"/><Capability Name=\"internetClient\"/>")'
expect_fail "extra capability" "internetClient"
fresh; edit_manifest 's.replace("<rescap:Capability Name=\"runFullTrust\"/>", "<rescap:Capability Name=\"broadFileSystemAccess\"/>")'
expect_fail "wrong capability" "broadFileSystemAccess"
fresh; edit_manifest 's.replace("Executable=\"pdf-tile-viewer.exe\"", "Executable=\"..\\\\evil.exe\"")'
expect_fail "executable path escapes the root" "leaves the package root"
fresh; edit_manifest 's.replace("Assets\\StoreLogo.png", "..\\Assets\\StoreLogo.png")'
expect_fail "image path escapes the root" "leaves the package root"
fresh; printf 'this is not xml <<<' > "${WORK}/case/AppxManifest.xml"
expect_fail "unreadable manifest" "cannot be parsed"
fresh; rm "${WORK}/case/AppxManifest.xml"
expect_fail "missing manifest" "the manifest is missing"
fresh; edit_manifest 's.replace("<Identity ", "<Idnetity ")'
expect_fail "no Identity" "no Identity element"

# ── files ─────────────────────────────────────────────────────────────────────
fresh; rm "${WORK}/case/pdf-tile-viewer.exe"
expect_fail "missing executable" "missing from the package root"
fresh; rm "${WORK}/case/Assets/Square44x44Logo.png"
expect_fail "missing logo" "the image is missing"
fresh; make_png "${WORK}/case/Assets/Square150x150Logo.png" 151 150
expect_fail "wrong-size logo" "is 151x150, must be 150x150"
fresh; make_png "${WORK}/case/Assets/StoreLogo.png" 44 44
expect_fail "wrong-size store logo" "is 44x44, must be 50x50"
fresh; echo "not a png" > "${WORK}/case/Assets/Wide310x150Logo.png"
expect_fail "logo is not a PNG" "not a PNG"
fresh; touch "${WORK}/case/vcruntime140d.dll"
expect_fail "debug runtime DLL" "debug runtime DLL"
fresh; touch "${WORK}/case/resources/MSVCP140D.DLL"
expect_fail "debug runtime DLL, other case" "debug runtime DLL"
fresh; touch "${WORK}/case/pdf-tile-viewer.pdb"
expect_fail "pdb" "debug symbols"
fresh; touch "${WORK}/case/helper.exe"
expect_fail "other executable" "an executable other than"
fresh; touch "${WORK}/case/old.msix"
expect_fail "package inside the package" "a package inside the package"
fresh; ln -s /etc "${WORK}/case/escape"
expect_fail "symlink out of the root" "outside the package root"
fresh
expect_fail "unpacked package without its own files" "must contain it" --unpacked

# the unpacked layout as makeappx writes it: the block map is required; [Content_Types].xml is allowed, not required
fresh; echo "<BlockMap/>" > "${WORK}/case/AppxBlockMap.xml"
bash "${CHECK}" "${WORK}/case" "${VERSION_FILE}" --unpacked > /dev/null || fail "an unpacked root with only the block map must pass with --unpacked"
fresh; echo "<Types/>" > "${WORK}/case/[Content_Types].xml"; echo "<BlockMap/>" > "${WORK}/case/AppxBlockMap.xml"
bash "${CHECK}" "${WORK}/case" "${VERSION_FILE}" --unpacked > /dev/null || fail "an unpacked root with both files must pass with --unpacked"
echo "unpacked layout passed"

echo "check-msix-package self-test passed"
