#!/usr/bin/env bash
# The REAL Store CLI against the telemetry settings file the scripts write (RFC 052 follow-up A2). Used only by the
# manual rehearsal job on windows-latest: it needs the installed CLI, uses no secret and reaches no Store. It
# proves two things the fake cannot: (1) the real CLI accepts the file form of `store_telemetry_off` (after a
# `--help` run the file still says TelemetryEnabled false, and the CLI has added its own TelemetryGuid keys, which
# it does only after it parsed the file); (2) the check can fail: a file of a wrong form (lower-case key) is
# replaced by the CLI's default, TelemetryEnabled true. The control run starts the CLI once with its telemetry on;
# `--help` runs no command handler (so no event: from the CLI's source, not observed on the wire).
#
# Usage: ci/store-telemetry-rehearsal.sh <path of msstore.exe>
# Output: fixed words and booleans only.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/store-lib.sh
source "${SCRIPT_DIR}/store-lib.sh"

exe="${1:?usage: store-telemetry-rehearsal.sh <path of msstore.exe>}"
export MSSTORE="${exe}"
store_pick_python
store_settings_dir
file="${STORE_CLI_SETTINGS}/telemetrySettings.json"
native="$(store_native_path "${file}")"

# state <path>: "enabled=<true|false|missing> guid_key=<yes|no> parses=<yes|no>" without any value
state() {
    "${STORE_PY}" -I - "$1" << 'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1], encoding="utf-8-sig"))
except Exception:
    print("enabled=missing guid_key=no parses=no")
    raise SystemExit(0)
e = d.get("TelemetryEnabled", None)
print("enabled=%s guid_key=%s parses=yes" % ("missing" if e is None else str(e).lower(), "yes" if "TelemetryGuid" in d else "no"))
PY
}

run_help() {
    local status=0
    store_cli --help < /dev/null > /dev/null 2>&1 || status=$?
    if [[ "${status}" -ne 0 ]]; then store_fail "The real CLI's --help failed (exit ${status})."; fi
    echo "the real CLI started: yes"
}

# 1. the control: a wrong form is not understood; the CLI resets the file to its default (telemetry on)
rm -rf "${STORE_CLI_SETTINGS}"
mkdir -p "${STORE_CLI_SETTINGS}"
printf '{"telemetryEnabled":false}\n' > "${file}"
run_help
control="$(state "${native}")"
echo "control (wrong form): ${control}"
if [[ "${control}" != "enabled=true guid_key=yes parses=yes" ]]; then
    store_fail "The control did not behave as the CLI's source says (a file of a wrong form should be replaced by the default). The test cannot tell anything; stop and read the CLI's source again."
fi

# 2. the form of the scripts
rm -rf "${STORE_CLI_SETTINGS}"
store_telemetry_off
echo "before the first run: $(state "${native}")"
run_help
after="$(state "${native}")"
echo "after the CLI started: ${after}"
if [[ "${after}" != "enabled=false guid_key=yes parses=yes" ]]; then
    store_fail "The real CLI did not keep the telemetry file of the scripts (expected enabled=false, with its own guid key added)."
fi
echo "the real CLI accepts the telemetry file of the scripts: yes"
