#!/usr/bin/env bash
# Self-test of ci/check-licence-lists.sh (RFC 046): it passes on equal sets, in any order, and fails on
# every kind of difference, naming the licence.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="${SCRIPT_DIR}/check-licence-lists.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/licence-lists-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

write_about() { printf 'accepted = [%s]\n' "$1" > "${WORK}/about.toml"; }
write_deny() { printf '[licenses]\nallow = [%s]\n' "$1" > "${WORK}/deny.toml"; }

expect_ok() {
    bash "${CHECK}" "${WORK}/about.toml" "${WORK}/deny.toml" > /dev/null 2>&1 || { echo "FAIL (expected pass): $1" >&2; exit 1; }
}
expect_fail() { # <label> <text the message must contain>
    local out
    if out="$(bash "${CHECK}" "${WORK}/about.toml" "${WORK}/deny.toml" 2>&1)"; then
        echo "FAIL (expected failure): $1" >&2; exit 1
    fi
    [[ "${out}" == *"$2"* ]] || { echo "FAIL ($1): message lacks '$2': ${out}" >&2; exit 1; }
}

write_about '"MIT", "Apache-2.0"'; write_deny '"MIT", "Apache-2.0"'; expect_ok "equal"
write_about '"Apache-2.0", "MIT"'; write_deny '"MIT", "Apache-2.0"'; expect_ok "same set, other order"
write_about '"MIT", "Apache-2.0", "ISC"'; write_deny '"MIT", "Apache-2.0"'
expect_fail "extra in about.toml" "only in about.toml \`accepted\`: ISC"
write_about '"MIT"'; write_deny '"MIT", "Zlib"'
expect_fail "extra in deny.toml" "only in deny.toml \`[licenses].allow\`: Zlib"
write_about '"MIT", "MPL-2.0"'; write_deny '"MIT", "Zlib"'
expect_fail "one each way" "MPL-2.0"
write_about '"MIT", "MIT"'; write_deny '"MIT"'; expect_fail "duplicate" "duplicate"
printf 'targets = []\n' > "${WORK}/about.toml"; write_deny '"MIT"'; expect_fail "no accepted list" "no \`accepted\` list"

# The real files agree right now.
bash "${CHECK}" > /dev/null

echo "check-licence-lists self-test passed"
