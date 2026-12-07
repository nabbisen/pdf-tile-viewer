#!/usr/bin/env bash
# Build the Linux release binary with its RUNPATH (RFC 045 § 4.2). One mechanism for release.yml and
# ci/package-linux.sh.
#
# Usage: ci/build-linux-release-binary.sh [rust-target]     (default: the host's default target)
#
# The final binary is linked with `RUNPATH = $ORIGIN/../lib` (new dtags), so that it finds the
# libxdo.so.3 bundled in the archive's lib/ next to bin/ on any distribution. Only the final link of
# `pdf-tile-viewer` gets the flags (`cargo rustc … -- <flags>`): dependencies are not rebuilt with them,
# and development and test builds are untouched (no .cargo/config.toml, no build.rs, no RUSTFLAGS).
#
# `$ORIGIN` must reach the linker literally: it is single-quoted below and the result is checked with
# readelf; the build fails if the recorded RUNPATH is not exactly `$ORIGIN/../lib`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
TARGET="${1:-}"

cd "${REPO_ROOT}"

ARGS=(rustc --release -p app --bin pdf-tile-viewer)
if [[ -n "${TARGET}" ]]; then
    ARGS+=(--target "${TARGET}")
fi
# shellcheck disable=SC2016 # '$ORIGIN' is for the dynamic linker, not for the shell
cargo "${ARGS[@]}" -- -C link-arg=-Wl,--enable-new-dtags -C 'link-arg=-Wl,-rpath,$ORIGIN/../lib'

if [[ -n "${TARGET}" ]]; then
    BIN="target/${TARGET}/release/pdf-tile-viewer"
else
    BIN="target/release/pdf-tile-viewer"
fi
[[ -f "${BIN}" ]] || { echo "build-linux-release-binary: ${BIN} was not produced" >&2; exit 1; }

RUNPATH_LINE="$(readelf -d "${BIN}" | grep -E '\((RUNPATH|RPATH)\)' || true)"
echo "build-linux-release-binary: ${RUNPATH_LINE:-<no RUNPATH entry>}"
# shellcheck disable=SC2016
if [[ "${RUNPATH_LINE}" != *'(RUNPATH)'*'[$ORIGIN/../lib]' ]]; then
    echo "build-linux-release-binary: ${BIN} does not record RUNPATH \$ORIGIN/../lib" >&2
    exit 1
fi
