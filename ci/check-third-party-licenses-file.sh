#!/usr/bin/env bash
# Sanity check of a generated THIRD-PARTY-LICENSES.txt (RFC 046 § 3.6): it exists, is not smaller than a
# floor, and has the fixed sections. The floor guards against an empty or truncated result, not against a
# wrong one; it is deliberately far below the real size (see the value's note), so a normal dependency
# change never trips it.
#
# Usage: ci/check-third-party-licenses-file.sh <file>
# THIRD_PARTY_LICENSES_MIN_BYTES overrides the floor (self-tests only).

set -euo pipefail

FILE="${1:?usage: check-third-party-licenses-file.sh <THIRD-PARTY-LICENSES.txt>}"

# Real size (2.0.2 dependency set): about 0.5 MB for Linux (the Rust crates 0.4 MB, PDFium's files 0.1 MB) and
# less for Windows. The PDFium part alone is about 0.1 MB, so a file without the crates
# cannot reach this floor.
MIN_BYTES="${THIRD_PARTY_LICENSES_MIN_BYTES:-200000}"

if [[ ! -f "${FILE}" ]]; then
    echo "third-party licences: file is missing: ${FILE}" >&2
    exit 1
fi
SIZE="$(wc -c < "${FILE}" | tr -d ' ')"
if (( SIZE < MIN_BYTES )); then
    echo "third-party licences: ${FILE} is only ${SIZE} bytes (floor ${MIN_BYTES}); the generated file is incomplete" >&2
    exit 1
fi
for marker in "third-party licences: Rust crates" "PDFium "; do
    if ! grep -q -F -- "${marker}" "${FILE}"; then
        echo "third-party licences: ${FILE} lacks the section '${marker}'" >&2
        exit 1
    fi
done
# The file is shown to people and read by the packaged-artifact smoke as text: it must be valid UTF-8.
if ! iconv -f UTF-8 -t UTF-8 "${FILE}" > /dev/null 2>&1; then
    echo "third-party licences: ${FILE} is not valid UTF-8 (a source text with another encoding must be converted when it is copied in)" >&2
    exit 1
fi
echo "third-party licences: ${FILE} ok (${SIZE} bytes)"
