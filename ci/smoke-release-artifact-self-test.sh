#!/usr/bin/env bash
# Negative self-tests for ci/smoke-release-artifact.sh.
#
# These tests do not need a real PDFium library. They assert that malformed
# final archives fail before any successful production bind can occur.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

cd "${REPO_ROOT}"

if [[ -z "${PACKAGE_ARTIFACT_SMOKE_BIN:-}" ]]; then
    cargo build --release -p app_services --bin package_artifact_smoke
    PACKAGE_ARTIFACT_SMOKE_BIN="target/release/package_artifact_smoke"
    if [[ "${OS:-}" == "Windows_NT" ]]; then
        PACKAGE_ARTIFACT_SMOKE_BIN="${PACKAGE_ARTIFACT_SMOKE_BIN}.exe"
    fi
    export PACKAGE_ARTIFACT_SMOKE_BIN
fi

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-${REPO_ROOT}/target/tmp}}"
mkdir -p "${TMP_PARENT}"
TMP_DIR="$(mktemp -d "${TMP_PARENT%/}/pdf-tile-viewer-artifact-smoke-self-test.XXXXXX")"
cleanup() {
    rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

make_docs() {
    local root="$1"
    cp LICENSE "${root}/"
    cp NOTICE "${root}/"
    cp README.md "${root}/"
    cp CHANGELOG.md "${root}/"
    make_third_party "${root}"
}

# A file of the expected shape (headings and size above the floor), not a real one: these tests need no
# generated licence texts.
make_third_party() {
    local root="$1"
    {
        echo "PDF Tile Viewer — third-party licences: Rust crates"
        echo "PDFium chromium/7920 (bundled PDF rendering library)"
        head -c 250000 /dev/zero | tr '\0' 'x'
    } > "${root}/THIRD-PARTY-LICENSES.txt"
}

make_archive() {
    local source_dir="$1"
    local archive="$2"
    (
        cd "${source_dir}"
        tar -czf "${archive}" .
    )
}

assert_fails() {
    local name="$1"
    local archive="$2"
    local expected_message="${3:-}"

    if bash ci/smoke-release-artifact.sh "${archive}" >"${TMP_DIR}/${name}.out" 2>"${TMP_DIR}/${name}.err"; then
        echo "ERROR: expected ${name} to fail" >&2
        cat "${TMP_DIR}/${name}.out" >&2
        cat "${TMP_DIR}/${name}.err" >&2
        exit 1
    fi

    if [[ -n "${expected_message}" ]] && ! grep -q -F -- "${expected_message}" "${TMP_DIR}/${name}.err"; then
        echo "ERROR: ${name} failed, but not for the expected reason '${expected_message}':" >&2
        cat "${TMP_DIR}/${name}.err" >&2
        exit 1
    fi

    echo "expected failure passed: ${name}"
}

# A complete layout (bin, resources, docs) without a real PDFium library; callers change one thing.
make_layout() {
    local root="$1"
    mkdir -p "${root}/bin" "${root}/resources/pdfium/linux-x86_64"
    touch "${root}/bin/pdf-tile-viewer" "${root}/resources/pdfium/linux-x86_64/libpdfium.so"
    make_docs "${root}"
}

old_parent="${TMP_DIR}/old-parent"
mkdir -p "${old_parent}/pdf-tile-viewer/bin" \
         "${old_parent}/pdf-tile-viewer/resources/pdfium/linux-x86_64"
touch "${old_parent}/pdf-tile-viewer/bin/pdf-tile-viewer"
touch "${old_parent}/pdf-tile-viewer/resources/pdfium/linux-x86_64/libpdfium.so"
make_docs "${old_parent}/pdf-tile-viewer"
make_archive "${old_parent}" "${TMP_DIR}/old-parent.tar.gz"
assert_fails "old-parent-root" "${TMP_DIR}/old-parent.tar.gz"

missing_bin="${TMP_DIR}/missing-bin"
mkdir -p "${missing_bin}/resources/pdfium/linux-x86_64"
touch "${missing_bin}/resources/pdfium/linux-x86_64/libpdfium.so"
make_docs "${missing_bin}"
make_archive "${missing_bin}" "${TMP_DIR}/missing-bin.tar.gz"
assert_fails "missing-bin" "${TMP_DIR}/missing-bin.tar.gz"

wrong_resources="${TMP_DIR}/wrong-resources"
mkdir -p "${wrong_resources}/bin" \
         "${wrong_resources}/share/resources/pdfium/linux-x86_64"
touch "${wrong_resources}/bin/pdf-tile-viewer"
touch "${wrong_resources}/share/resources/pdfium/linux-x86_64/libpdfium.so"
make_docs "${wrong_resources}"
make_archive "${wrong_resources}" "${TMP_DIR}/wrong-resources.tar.gz"
assert_fails "wrong-resources-root" "${TMP_DIR}/wrong-resources.tar.gz"

missing_pdfium="${TMP_DIR}/missing-pdfium"
mkdir -p "${missing_pdfium}/bin" \
         "${missing_pdfium}/resources/pdfium/linux-x86_64" \
         "${TMP_DIR}/dev-pdfium"
touch "${missing_pdfium}/bin/pdf-tile-viewer"
touch "${TMP_DIR}/dev-pdfium/libpdfium.so"
make_docs "${missing_pdfium}"
make_archive "${missing_pdfium}" "${TMP_DIR}/missing-pdfium.tar.gz"
PDF_TILE_VIEWER_PDFIUM_DIR="${TMP_DIR}/dev-pdfium" \
    assert_fails "production-ignores-dev-fallback" "${TMP_DIR}/missing-pdfium.tar.gz"

# THIRD-PARTY-LICENSES.txt (RFC 046): missing and too small fail for exactly that reason ...
no_third_party="${TMP_DIR}/no-third-party"
make_layout "${no_third_party}"
rm "${no_third_party}/THIRD-PARTY-LICENSES.txt"
make_archive "${no_third_party}" "${TMP_DIR}/no-third-party.tar.gz"
assert_fails "missing-third-party-licences" "${TMP_DIR}/no-third-party.tar.gz" "THIRD-PARTY-LICENSES.txt"

small_third_party="${TMP_DIR}/small-third-party"
make_layout "${small_third_party}"
echo "third-party licences: Rust crates PDFium " > "${small_third_party}/THIRD-PARTY-LICENSES.txt"
make_archive "${small_third_party}" "${TMP_DIR}/small-third-party.tar.gz"
assert_fails "small-third-party-licences" "${TMP_DIR}/small-third-party.tar.gz" "incomplete"

# ... and with the file in place the same layout gets past that check (it then fails, as it must, at
# the fake PDFium library, which is a different reason).
with_third_party="${TMP_DIR}/with-third-party"
make_layout "${with_third_party}"
make_archive "${with_third_party}" "${TMP_DIR}/with-third-party.tar.gz"
assert_fails "third-party-licences-present-fails-later" "${TMP_DIR}/with-third-party.tar.gz"
if grep -q "THIRD-PARTY" "${TMP_DIR}/third-party-licences-present-fails-later.err"; then
    echo "ERROR: a complete THIRD-PARTY-LICENSES.txt was rejected" >&2
    cat "${TMP_DIR}/third-party-licences-present-fails-later.err" >&2
    exit 1
fi

echo "smoke release artifact self-test passed"
