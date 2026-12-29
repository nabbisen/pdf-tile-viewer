#!/usr/bin/env bash
# Self-test for ci/check-kit-report.py (RFC 054 H4). The reports are made here, in the shape of a real Kit
# report (BOM, CRLF, a stylesheet line, REQUIREMENT/TEST/RESULT-in-CDATA), from ci/kit-baseline.txt itself;
# the real report is never committed. With KIT_REAL_REPORT=<file> the real report is checked too.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/self-test-fixture.sh
source "${SCRIPT_DIR}/self-test-fixture.sh"

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
WORK="$(mktemp -d "${TMP_PARENT%/}/kit-report-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT
BASELINE="${SCRIPT_DIR}/kit-baseline.txt"
die() { echo "ERROR: $*" >&2; exit 1; }
gate() { python3 -I "${SCRIPT_DIR}/check-kit-report.py" "$@"; }

# make_report <file> [name=RESULT ...] [+name=RESULT to add a test] [-name to drop one]
make_report() {
    local file="$1"; shift
    python3 -I - "${BASELINE}" "${file}" "$@" <<'PY'
import sys
base, out, *edits = sys.argv[1:]
tests = []
for line in open(base, encoding="utf-8"):
    line = line.strip()
    if line and not line.startswith("#"):
        result, _, name = (p.strip() for p in line.partition("|"))
        tests.append([name, result])
for e in edits:
    if e.startswith("+"):
        name, _, result = e[1:].partition("=")
        tests.append([name, result])
    elif e.startswith("-"):
        tests = [t for t in tests if t[0] != e[1:]]
    else:
        name, _, result = e.partition("=")
        for t in tests:
            if t[0] == name:
                t[1] = result
body = ["\ufeff<?xml version=\"1.0\" encoding=\"utf-8\"?>",
        "<?xml-stylesheet type='text/xsl' href='C:\\ProgramData\\Windows App Certification Kit\\results.xsl'?>",
        "<REPORT OVERALL_RESULT=\"WARNING\" VERSION=\"10.0.26100.9457\">", "  <REQUIREMENTS>",
        "    <REQUIREMENT NUMBER=\"1\" TITLE=\"all tests of the fake\">"]
for i, (name, result) in enumerate(tests):
    body += [f"      <TEST INDEX=\"{i}\" NAME=\"{name}\" OPTIONAL=\"FALSE\">", "        <MESSAGES />",
             f"        <RESULT><![CDATA[{result}]]></RESULT>", "      </TEST>"]
body += ["    </REQUIREMENT>", "  </REQUIREMENTS>", "</REPORT>"]
open(out, "w", encoding="utf-8", newline="").write("\r\n".join(body) + "\r\n")
PY
}
# blocked <label> <fragment> <gate args...>: the gate exits non-zero and says the fragment (stdout or stderr)
blocked() {
    local label="$1" fragment="$2" out; shift 2
    if out="$(gate "$@" 2>&1)"; then die "expected '${label}' to block"; fi
    [[ "${out}" == *"${fragment}"* ]] || die "'${label}' blocked for the wrong reason (wanted '${fragment}'): ${out}"
    echo "expected block passed: ${label}"
}
output_of() { gate "$@" 2>&1 || true; }
expect_in()  { [[ "$2" == *"$1"* ]] || die "expected '$1' in: $2"; echo "ok: $3"; }
expect_not() { [[ "$2" != *"$1"* ]] || die "did not expect '$1' in: $2"; echo "ok: $3"; }

R="${WORK}/ok.xml"; make_report "${R}"
run_expect_ok "a report equal to the baseline (22 PASS, one known WARNING, one known FAIL) passes" gate "${R}"
if [[ -n "${KIT_REAL_REPORT:-}" ]]; then run_expect_ok "the REAL report of the 2.1.x package passes" gate "${KIT_REAL_REPORT}"; fi

R="${WORK}/regress.xml"; make_report "${R}" "App manifest=FAIL"
blocked "one PASS turned FAIL blocks, and names the test" "regression: 'App manifest' was PASS in the baseline and is now FAIL" "${R}"
R="${WORK}/regress2.xml"; make_report "${R}" "Branding=WARNING"
blocked "one PASS turned WARNING blocks" "'Branding' was PASS in the baseline and is now WARNING" "${R}"
R="${WORK}/worse.xml"; make_report "${R}" "DPIAwarenessValidation=FAIL"
blocked "WARNING -> FAIL of a known weak test blocks" "'DPIAwarenessValidation' was WARNING in the baseline and is now FAIL" "${R}"
R="${WORK}/vanished.xml"; make_report "${R}" "-Properties"
blocked "a baseline-PASS test missing from the report blocks" "'Properties' was PASS in the baseline and is not in the report" "${R}"

R="${WORK}/new.xml"; make_report "${R}" "+A brand new test=FAIL"
o="$(output_of "${R}")"; gate "${R}" >/dev/null 2>&1 || die "a new test must never block"
expect_in "::warning::Kit test 'A brand new test' is not in the baseline" "${o}" "a test that is not in the baseline warns (even a FAIL) and does not block"

R="${WORK}/hostile.xml"; make_report "${R}" "+x::error::y=PASS"
o="$(output_of "${R}")"; expect_not "x::error::y" "${o}" "a hostile test name does not reach a workflow command as written"
expect_in "x??error??y" "${o}" "...it is cut down to a safe alphabet"

R="${WORK}/better.xml"; make_report "${R}" "DPIAwarenessValidation=PASS"
o="$(output_of "${R}")"; gate "${R}" >/dev/null 2>&1 || die "a better result must not block"
expect_in "::notice::Kit test 'DPIAwarenessValidation' is PASS now (baseline: WARNING): please update ci/kit-baseline.txt" "${o}" "a better result asks for a baseline update"
R="${WORK}/better2.xml"; make_report "${R}" "Blocked executables=WARNING"
o="$(output_of "${R}")"; expect_in "'Blocked executables' is WARNING now (baseline: FAIL)" "${o}" "FAIL -> WARNING of the known failure is a notice too"

: > "${WORK}/empty.xml"
blocked "an empty file blocks with the 'did not produce a report' message" "The Kit did not produce a report: re-run the job" "${WORK}/empty.xml"
blocked "a missing file blocks with the same message" "The Kit did not produce a report: re-run the job" "${WORK}/nope.xml"
printf '\xef\xbb\xbf<REPORT><REQUIREMENTS><TEST NAME="x"><RESULT>PA' > "${WORK}/trunc.xml"
blocked "a truncated report blocks with the same message" "The Kit did not produce a report" "${WORK}/trunc.xml"
echo '<REPORT><REQUIREMENTS/></REPORT>' > "${WORK}/notests.xml"
blocked "a report without any test blocks with the same message" "The Kit did not produce a report" "${WORK}/notests.xml"
o="$(output_of "${WORK}/empty.xml")"; expect_not "regression" "${o}" "...and it does not say 'regression'"

o="$(gate "${WORK}/nope.xml" --kit-present false 2>&1)" || die "the Kit being absent must pass"
expect_in "The Windows App Certification Kit is not on this runner" "${o}" "the Kit absent: a notice, passes (the report is not even looked at)"

S="${WORK}/summary.md"; : > "${S}"; R="${WORK}/regress.xml"
GITHUB_STEP_SUMMARY="${S}" gate "${R}" >/dev/null 2>&1 || true
grep -q "BLOCKED" "${S}" || die "the job summary has no BLOCKED line"
echo "ok: the result goes to the job summary"

printf 'PASS | one\nPASS | one\n' > "${WORK}/dup.txt"
blocked "a baseline that lists a test twice is refused" "listed twice" "${WORK}/ok.xml" --baseline "${WORK}/dup.txt"
printf 'MAYBE | one\n' > "${WORK}/bad.txt"
blocked "a baseline line that is not PASS|WARNING|FAIL is refused" "not 'PASS|WARNING|FAIL | test name'" "${WORK}/ok.xml" --baseline "${WORK}/bad.txt"

echo "check-kit-report self-test passed"
