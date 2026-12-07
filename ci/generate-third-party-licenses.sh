#!/usr/bin/env bash
# Generate THIRD-PARTY-LICENSES.txt for one release target (RFC 046).
#
# Usage:
#   ci/generate-third-party-licenses.sh <release-name> <output-file> [--extra-dir DIR] [--pdfium-archive FILE]
#
#   release-name   linux-x64 | windows-x64 | windows-msix | macos-arm64 | macos-x64
#                  (windows-msix is the Microsoft Store package: the Windows crate set, and the notice
#                  for the Visual C++ runtime files that package contains)
#   --extra-dir    a directory of additional *.txt sections appended last, in name order (the hook of
#                  RFC 045: the Linux archive's xdotool/libxdo licence)
#   --pdfium-archive  use this local PDFium archive instead of downloading the pinned one; it is
#                  verified against ci/pdfium-checksums.txt either way
#
# The file consists of: (1) the Rust crates of THIS target, from Cargo.lock through cargo-about with
# --target, with their licence texts; (2) the crates without a readable licence file (they must be
# recorded in ci/third-party-no-licence-file.txt, or this script fails); (3) PDFium's licence and its
# third-party licence files, copied in full from the pinned, checksum-verified archive; (4) the
# Visual C++ runtime notice for the two Windows outputs; (5) the extra sections.
#
# Environment: CARGO_ABOUT (command, default "cargo about"), ABOUT_OFFLINE=1 (no network for cargo),
# PDFIUM_RELEASE_TAG (default: the tag pinned in ci/fetch-pdfium.sh), NO_LICENCE_FILE_LIST (default:
# ci/third-party-no-licence-file.txt; self-tests).
# cargo-about is a build-time tool and not part of the product; its version is pinned in
# ci/cargo-about.version and installed by ci/install-cargo-about.sh.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

usage() {
    sed -n '2,/^$/p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2
    exit 2
}

NAME="${1:-}"
OUT="${2:-}"
[[ -n "${NAME}" && -n "${OUT}" ]] || usage
shift 2
EXTRA_DIR=""
PDFIUM_ARCHIVE=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --extra-dir) EXTRA_DIR="${2:?--extra-dir needs a directory}"; shift 2 ;;
        --pdfium-archive) PDFIUM_ARCHIVE="${2:?--pdfium-archive needs a file}"; shift 2 ;;
        *) echo "generate-third-party-licenses: unknown argument '$1'" >&2; usage ;;
    esac
done

# release name -> Rust target triple, PDFium asset target, Windows notice variant
case "${NAME}" in
    linux-x64)    TRIPLE="x86_64-unknown-linux-gnu"; PDFIUM_TARGET="linux-x64"; VC_NOTICE="" ;;
    windows-x64)  TRIPLE="x86_64-pc-windows-msvc";   PDFIUM_TARGET="win-x64";   VC_NOTICE="vc-runtime-archive.txt" ;;
    windows-msix) TRIPLE="x86_64-pc-windows-msvc";   PDFIUM_TARGET="win-x64";   VC_NOTICE="vc-runtime-msix.txt" ;;
    macos-arm64)  TRIPLE="aarch64-apple-darwin";     PDFIUM_TARGET="mac-arm64"; VC_NOTICE="" ;;
    macos-x64)    TRIPLE="x86_64-apple-darwin";      PDFIUM_TARGET="mac-x64";   VC_NOTICE="" ;;
    *) echo "generate-third-party-licenses: unknown release name '${NAME}'" >&2; usage ;;
esac

PDFIUM_RELEASE_TAG="${PDFIUM_RELEASE_TAG:-$(grep '^PDFIUM_RELEASE_TAG=' "${SCRIPT_DIR}/fetch-pdfium.sh" | head -1 | cut -d'"' -f2)}"
[[ -n "${PDFIUM_RELEASE_TAG}" ]] || { echo "generate-third-party-licenses: no PDFium release tag" >&2; exit 1; }
PDFIUM_ASSET="pdfium-${PDFIUM_TARGET}.tgz"

CARGO_ABOUT="${CARGO_ABOUT:-cargo about}"
NO_LICENCE_FILE_LIST="${NO_LICENCE_FILE_LIST:-${SCRIPT_DIR}/third-party-no-licence-file.txt}"
PIN="$(tr -d '[:space:]' < "${SCRIPT_DIR}/cargo-about.version")"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/third-party-licenses.XXXXXX")"
trap 'rm -rf "${TMP_DIR}"' EXIT

# ── The pinned tool, exactly ─────────────────────────────────────────────────
# shellcheck disable=SC2086 # CARGO_ABOUT is a command line ("cargo about")
INSTALLED="$(${CARGO_ABOUT} --version 2>&1 | head -1 || true)"
if [[ "${INSTALLED}" != *" ${PIN}" ]]; then
    echo "generate-third-party-licenses: cargo-about ${PIN} is required (ci/cargo-about.version), found: '${INSTALLED}'" >&2
    echo "  install it with ci/install-cargo-about.sh" >&2
    exit 1
fi

ABOUT_ARGS=(generate --locked --target "${TRIPLE}" -c "${REPO_ROOT}/about.toml")
[[ "${ABOUT_OFFLINE:-}" == "1" ]] && ABOUT_ARGS+=(--offline)
cd "${REPO_ROOT}"

# ── Crates: JSON first (the gap check), then the plain-text template ─────────
# shellcheck disable=SC2086
${CARGO_ABOUT} "${ABOUT_ARGS[@]}" --format json -o "${TMP_DIR}/crates.json"
python3 -I "${SCRIPT_DIR}/licence-file-gaps.py" "${TMP_DIR}/crates.json" "${NO_LICENCE_FILE_LIST}"
# shellcheck disable=SC2086
${CARGO_ABOUT} "${ABOUT_ARGS[@]}" -o "${TMP_DIR}/crates.txt" "${SCRIPT_DIR}/third-party-licenses.hbs"
python3 -I "${SCRIPT_DIR}/licence-file-gaps.py" "${TMP_DIR}/crates.json" "${NO_LICENCE_FILE_LIST}" --section \
    > "${TMP_DIR}/gaps.txt"

# Copy a text file into the output as UTF-8. A source that is already valid UTF-8 is copied byte for byte.
# One that is not (PDFium's FreeType licence has a Latin-1 "©", byte 0xA9) is converted from ISO-8859-1, which
# maps every byte to the character of the same number, so nothing is dropped or guessed; the log names the file.
emit_text() {
    local file="$1"
    if iconv -f UTF-8 -t UTF-8 "${file}" > /dev/null 2>&1; then
        cat "${file}"
    else
        echo "generate-third-party-licenses: ${file#"${TMP_DIR}"/}: not valid UTF-8, converted from ISO-8859-1" >&2
        iconv -f ISO-8859-1 -t UTF-8 "${file}"
    fi
}

# ── PDFium: from the pinned archive, verified before anything is extracted ───
if [[ -z "${PDFIUM_ARCHIVE}" ]]; then
    PDFIUM_ARCHIVE="${TMP_DIR}/${PDFIUM_ASSET}"
    curl -fsSL --retry 3 -o "${PDFIUM_ARCHIVE}" \
        "https://github.com/bblanchon/pdfium-binaries/releases/download/${PDFIUM_RELEASE_TAG}/${PDFIUM_ASSET}"
fi
bash "${SCRIPT_DIR}/verify-sha256.sh" "${PDFIUM_ARCHIVE}" "${PDFIUM_RELEASE_TAG}" "${PDFIUM_ASSET}"
mkdir -p "${TMP_DIR}/pdfium"
tar -xzf "${PDFIUM_ARCHIVE}" -C "${TMP_DIR}/pdfium" LICENSE licenses
{
    echo "================================================================================"
    echo "PDFium ${PDFIUM_RELEASE_TAG} (bundled PDF rendering library)"
    echo "================================================================================"
    echo
    echo "The PDFium library in this build comes from ${PDFIUM_ASSET} of"
    echo "https://github.com/bblanchon/pdfium-binaries (release ${PDFIUM_RELEASE_TAG}). The licence files of"
    echo "that archive follow, copied in full: first its own LICENSE, then the licence files of PDFium and"
    echo "of the components built into it (licenses/)."
    echo
    echo "--------------------------------------------------------------------------------"
    echo "LICENSE (pdfium-binaries)"
    echo "--------------------------------------------------------------------------------"
    echo
    emit_text "${TMP_DIR}/pdfium/LICENSE"
    echo
    for f in "${TMP_DIR}"/pdfium/licenses/*; do
        echo "--------------------------------------------------------------------------------"
        echo "licenses/$(basename "${f}")"
        echo "--------------------------------------------------------------------------------"
        echo
        emit_text "${f}"
        echo
    done
} > "${TMP_DIR}/pdfium.txt"

# ── Assemble ─────────────────────────────────────────────────────────────────
mkdir -p "$(dirname "${OUT}")"
{
    cat "${TMP_DIR}/crates.txt"
    echo
    cat "${TMP_DIR}/gaps.txt"
    echo
    cat "${TMP_DIR}/pdfium.txt"
    if [[ -n "${VC_NOTICE}" ]]; then
        echo
        emit_text "${SCRIPT_DIR}/third-party/${VC_NOTICE}"
    fi
    if [[ -n "${EXTRA_DIR}" ]]; then
        [[ -d "${EXTRA_DIR}" ]] || { echo "generate-third-party-licenses: --extra-dir is not a directory: ${EXTRA_DIR}" >&2; exit 1; }
        # Name order (C locale); an empty directory is allowed, a file that is not *.txt is ignored.
        while IFS= read -r extra; do
            echo
            emit_text "${extra}"
        done < <(find "${EXTRA_DIR}" -maxdepth 1 -type f -name '*.txt' | LC_ALL=C sort)
    fi
} > "${TMP_DIR}/THIRD-PARTY-LICENSES.txt"

bash "${SCRIPT_DIR}/check-third-party-licenses-file.sh" "${TMP_DIR}/THIRD-PARTY-LICENSES.txt"
mv "${TMP_DIR}/THIRD-PARTY-LICENSES.txt" "${OUT}"
echo "generate-third-party-licenses: ${NAME} (${TRIPLE}) -> ${OUT} ($(wc -c < "${OUT}" | tr -d ' ') bytes)"
