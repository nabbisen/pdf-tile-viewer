#!/usr/bin/env bash
# Install the pinned cargo-about (ci/cargo-about.version) from its release asset, checksum-verified (RFC 046).
# A build-time tool for THIRD-PARTY-LICENSES.txt only; not part of the product. No `cargo install`.
#
# Usage: ci/install-cargo-about.sh [<install-dir>]   (default: $HOME/.cargo/bin, which `cargo about` finds)
# Linux x86-64 only (the one asset Embark publishes for the runner this runs on); other platforms:
# the file is generated centrally on Linux for every release target (docs/src/contributors/dev.md).
# TOOL_CHECKSUMS_FILE overrides the checksum file (self-tests).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
VERSION="$(tr -d '[:space:]' < "${SCRIPT_DIR}/cargo-about.version")"
DEST="${1:-${HOME}/.cargo/bin}"
CHECKSUMS="${TOOL_CHECKSUMS_FILE:-${SCRIPT_DIR}/tool-checksums.txt}"
ASSET="cargo-about-${VERSION}-x86_64-unknown-linux-musl.tar.gz"

EXPECTED="$(awk -v tool="cargo-about" -v ver="${VERSION}" -v asset="${ASSET}" \
    '$1 !~ /^#/ && $2 == tool && $3 == ver && $4 == asset { print $1; exit }' "${CHECKSUMS}")"
if [[ -z "${EXPECTED}" ]]; then
    echo "install-cargo-about: no checksum for cargo-about ${VERSION} (${ASSET}) in ${CHECKSUMS}" >&2
    exit 1
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/cargo-about.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT
curl -fsSL --retry 3 -o "${WORK}/${ASSET}" \
    "https://github.com/EmbarkStudios/cargo-about/releases/download/${VERSION}/${ASSET}"
echo "${EXPECTED}  ${WORK}/${ASSET}" | sha256sum --check -
tar -xzf "${WORK}/${ASSET}" -C "${WORK}" --strip-components=1 "${ASSET%.tar.gz}/cargo-about"
mkdir -p "${DEST}"
install -m 0755 "${WORK}/cargo-about" "${DEST}/cargo-about"
echo "install-cargo-about: cargo-about ${VERSION} installed in ${DEST}"
