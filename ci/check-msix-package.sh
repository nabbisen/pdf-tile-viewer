#!/usr/bin/env bash
# Static pre-submission check of an MSIX package root (RFC 047 § 3.1). Deterministic, needs no Windows
# SDK, and BLOCKS: it runs on dist/msix-root before packing (msix-store.yml) and, report-only, on the
# unpacked finished package.
#
# Usage: ci/check-msix-package.sh <package-root> [<msix-version.txt>] [--unpacked]
#
# Checks (every failure names the file and the rule; all are reported, then exit 1):
#   - AppxManifest.xml exists and parses (a manifest that cannot be read FAILS the check);
#   - Identity has a non-empty Name and Publisher and ProcessorArchitecture x64; Version is X.Y.Z.0, and equals the given version file;
#   - each Application's Executable exists in the root;
#   - every image the manifest references (all attributes named *Logo, and Properties/Logo) exists, is a PNG,
#     and has the pixel size its name declares (SquareNNxNNLogo, WideNNNxNNLogo); Properties/Logo is 50x50
#     (Microsoft: "StoreLogo | 50 px | 50 px", learn.microsoft.com/en-us/windows/apps/design/style/iconography/app-icon-construction);
#   - declared capabilities are exactly `runFullTrust` and nothing else;
#   - no manifest path with `..` or an absolute path; no file reachable outside the root (a symlink out);
#   - no *.pdb, no debug runtime DLL, no *.msix, and no *.exe other than the application executable.
# --unpacked (a package unpacked by `makeappx unpack`): additionally AppxBlockMap.xml must exist (the staged
# root does not have it and is not required to). [Content_Types].xml is allowed but not required: makeappx
# unpack does not write it.

set -euo pipefail

ROOT=""
VERSION_FILE=""
UNPACKED=0
for arg in "$@"; do
    case "${arg}" in
        --unpacked) UNPACKED=1 ;;
        *)
            if [[ -z "${ROOT}" ]]; then ROOT="${arg}"
            elif [[ -z "${VERSION_FILE}" ]]; then VERSION_FILE="${arg}"
            else echo "check-msix-package: unexpected argument '${arg}'" >&2; exit 2
            fi
            ;;
    esac
done
[[ -n "${ROOT}" ]] || { echo "usage: check-msix-package.sh <package-root> [<msix-version.txt>] [--unpacked]" >&2; exit 2; }
[[ -d "${ROOT}" ]] || { echo "check-msix-package: ${ROOT}: not a directory" >&2; exit 1; }

if command -v python3 >/dev/null 2>&1; then PY=python3
elif command -v python >/dev/null 2>&1; then PY=python
else echo "check-msix-package: python3 (or python) is required" >&2; exit 1
fi

"${PY}" -I - "${ROOT}" "${VERSION_FILE}" "${UNPACKED}" <<'PY'
import os
import re
import struct
import sys
import xml.etree.ElementTree as ET

root, version_file, unpacked = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
errors = []


def fail(path, rule):
    errors.append("check-msix-package: %s: %s" % (path, rule))


def local(tag):
    return tag.rsplit("}", 1)[-1]


def png_size(path):
    with open(path, "rb") as fh:
        head = fh.read(24)
    if len(head) < 24 or head[:8] != b"\x89PNG\r\n\x1a\n" or head[12:16] != b"IHDR":
        return None
    return struct.unpack(">II", head[16:24])


def rel_ok(ref):
    """A manifest path must stay inside the root: not absolute, no `..` component."""
    norm = ref.replace("\\", "/")
    return bool(norm) and not norm.startswith("/") and not re.match(r"^[A-Za-z]:", norm) and ".." not in norm.split("/")


manifest_path = os.path.join(root, "AppxManifest.xml")
tree = None
if not os.path.isfile(manifest_path):
    fail("AppxManifest.xml", "the manifest is missing")
else:
    try:
        tree = ET.parse(manifest_path).getroot()
    except ET.ParseError as err:
        fail("AppxManifest.xml", "the manifest cannot be parsed (%s)" % err)

exe_names = set()
if tree is not None:
    # Identity
    identity = next((e for e in tree.iter() if local(e.tag) == "Identity"), None)
    if identity is None:
        fail("AppxManifest.xml", "no Identity element")
    else:
        for attr in ("Name", "Publisher"):
            if not identity.get(attr, "").strip():
                fail("AppxManifest.xml", "Identity has no %s" % attr)
        # Every binary of the package is x64-only: a "neutral" (absent) architecture is what the Windows App
        # Certification Kit failed in the 2.1.0 dry run (RFC 047 section 7).
        arch = identity.get("ProcessorArchitecture", "")
        if arch != "x64":
            fail("AppxManifest.xml", "Identity ProcessorArchitecture is '%s', expected 'x64' (the binaries are x64-only)" % (arch or "absent"))
        version = identity.get("Version", "")
        if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+\.0", version):
            fail("AppxManifest.xml", "Identity Version '%s' is not X.Y.Z.0 (the Store reserves the 4th segment)" % version)
        elif version_file:
            with open(version_file, encoding="utf-8") as fh:
                expected = fh.read().strip()
            if version != expected:
                fail("AppxManifest.xml", "Identity Version '%s' differs from %s ('%s')" % (version, version_file, expected))

    # Executables
    apps = [e for e in tree.iter() if local(e.tag) == "Application"]
    if not apps:
        fail("AppxManifest.xml", "no Application element")
    for app in apps:
        exe = app.get("Executable", "")
        if not exe.strip():
            fail("AppxManifest.xml", "an Application has no Executable")
        elif not rel_ok(exe):
            fail("AppxManifest.xml", "Executable '%s' leaves the package root" % exe)
        else:
            exe_names.add(exe.replace("\\", "/").lower())
            if not os.path.isfile(os.path.join(root, *exe.replace("\\", "/").split("/"))):
                fail(exe, "the application executable named by the manifest is missing from the package root")

    # Images: everything the manifest names as a *Logo, with the size its name declares
    images = []  # (reference, expected (w, h), where)
    for elem in tree.iter():
        for attr, value in elem.attrib.items():
            name = local(attr)
            if name.endswith("Logo"):
                m = re.search(r"(\d+)x(\d+)Logo$", name)
                if m:
                    images.append((value, (int(m.group(1)), int(m.group(2))), name))
                else:
                    fail("AppxManifest.xml", "attribute %s names an image but its name declares no size" % name)
        if local(elem.tag) == "Logo" and (elem.text or "").strip():
            images.append((elem.text.strip(), (50, 50), "Properties/Logo"))
    if not any(w == "Properties/Logo" for _, _, w in images):
        fail("AppxManifest.xml", "no Properties/Logo (the Store logo)")
    for ref, (w, h), where in images:
        if not rel_ok(ref):
            fail(ref, "%s: image path leaves the package root" % where)
            continue
        path = os.path.join(root, *ref.replace("\\", "/").split("/"))
        if not os.path.isfile(path):
            fail(ref, "%s: the image is missing" % where)
            continue
        size = png_size(path)
        if size is None:
            fail(ref, "%s: not a PNG file" % where)
        elif size != (w, h):
            fail(ref, "%s: is %dx%d, must be %dx%d" % (where, size[0], size[1], w, h))

    # Capabilities
    for caps in (e for e in tree.iter() if local(e.tag) == "Capabilities"):
        for cap in caps:
            name = cap.get("Name", "")
            if local(cap.tag) != "Capability" or name != "runFullTrust":
                fail("AppxManifest.xml", "capability %s '%s' is not allowed (only runFullTrust)" % (local(cap.tag), name))

# The files
real_root = os.path.realpath(root)
debug_dlls = {"vcruntime140d.dll", "msvcp140d.dll", "ucrtbased.dll", "vcruntime140_1d.dll"}
for dirpath, dirnames, filenames in os.walk(root):
    for fn in filenames + [d for d in dirnames if os.path.islink(os.path.join(dirpath, d))]:
        full = os.path.join(dirpath, fn)
        rel = os.path.relpath(full, root).replace(os.sep, "/")
        low = rel.lower()
        base = os.path.basename(low)
        if ".." in rel.split("/") or rel.startswith("/"):
            fail(rel, "path escapes the package root")
        if not os.path.realpath(full).startswith(real_root + os.sep):
            fail(rel, "resolves outside the package root")
        if base.endswith(".pdb"):
            fail(rel, "debug symbols (*.pdb) must not be in the package")
        if base in debug_dlls:
            fail(rel, "debug runtime DLL must not be in the package")
        if base.endswith(".msix"):
            fail(rel, "a package inside the package")
        if base.endswith(".exe") and low not in exe_names:
            fail(rel, "an executable other than the application executable named by the manifest")

if unpacked:
    # `makeappx unpack` writes AppxBlockMap.xml but not [Content_Types].xml (the package zip has it; the dry run
    # of 2.1.0-rc.3 showed that), so only the block map is required.
    for needed in ("AppxBlockMap.xml",):
        if not os.path.isfile(os.path.join(root, needed)):
            fail(needed, "an unpacked package must contain it")

if errors:
    sys.stderr.write("\n".join(errors) + "\n")
    sys.exit(1)
print("check-msix-package: %s ok" % root)
PY
