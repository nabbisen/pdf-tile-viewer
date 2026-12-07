#!/usr/bin/env bash
# The two licence allow-lists must be the same set (RFC 046 § 3.4): `accepted` in about.toml (what the
# third-party licences file may be generated under) and `[licenses].allow` in deny.toml (what cargo-deny
# lets into the build). A difference means a licence is allowed in one place and not the other.
#
# Usage: ci/check-licence-lists.sh [about.toml [deny.toml]]
# Exit 1 and the differences on stderr when the sets differ. Order does not matter for this check.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ABOUT="${1:-${SCRIPT_DIR}/../about.toml}"
DENY="${2:-${SCRIPT_DIR}/../deny.toml}"

python3 -I - "${ABOUT}" "${DENY}" <<'PY'
import sys
import tomllib

about_path, deny_path = sys.argv[1:3]
with open(about_path, "rb") as fh:
    about = tomllib.load(fh)
with open(deny_path, "rb") as fh:
    deny = tomllib.load(fh)

try:
    accepted = about["accepted"]
except KeyError:
    sys.exit("check-licence-lists: %s has no `accepted` list" % about_path)
try:
    allow = deny["licenses"]["allow"]
except KeyError:
    sys.exit("check-licence-lists: %s has no [licenses].allow list" % deny_path)

for name, items in (("about.toml accepted", accepted), ("deny.toml allow", allow)):
    if len(items) != len(set(items)):
        sys.exit("check-licence-lists: duplicate entry in %s" % name)

only_about = sorted(set(accepted) - set(allow))
only_deny = sorted(set(allow) - set(accepted))
if only_about or only_deny:
    sys.stderr.write("check-licence-lists: the two allow-lists differ\n")
    for lic in only_about:
        sys.stderr.write("  only in about.toml `accepted`: %s\n" % lic)
    for lic in only_deny:
        sys.stderr.write("  only in deny.toml `[licenses].allow`: %s\n" % lic)
    sys.stderr.write("Change both files together (docs/src/contributors/dev.md).\n")
    sys.exit(1)
print("check-licence-lists: ok (%d licences in both)" % len(accepted))
PY
