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

# make_report <file> [name=RESULT ...] [+name=RESULT to add a test] [-name to drop one] [@version=TEXT: the VERSION of the
# report's root element (default: the baseline's own Kit version); '@version=' leaves the attribute out]
make_report() {
    local file="$1"; shift
    python3 -I - "${BASELINE}" "${file}" "$@" <<'PY'
import sys
base, out, *edits = sys.argv[1:]
tests = []
version = ""
for line in open(base, encoding="utf-8"):
    line = line.strip()
    if line.startswith("# kit-version:"):
        version = line.partition(":")[2].strip()
    elif line and not line.startswith("#"):
        result, _, name = (p.strip() for p in line.partition("|"))
        tests.append([name, result])
for e in edits:
    if e.startswith("@version="):
        version = e[len("@version="):]
    elif e.startswith("+"):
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
        "<REPORT OVERALL_RESULT=\"WARNING\"" + (f" VERSION=\"{version}\"" if version else "") + ">", "  <REQUIREMENTS>",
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
# The Kit's version (follow-up 2): the report itself says which Kit made it (`VERSION` of its root element), and the baseline
# says which Kit it was taken from (`# kit-version:`); a MISSING baseline-PASS test blocks only when the two are equal.
V="$(sed -n 's/^# kit-version: //p' "${BASELINE}")"
[[ -n "${V}" ]] || die "ci/kit-baseline.txt has no '# kit-version:' line"
CHANGED="the Kit has changed: update ci/kit-baseline.txt in a commit that says why"
blocked "a baseline-PASS test missing from the report, report of the same Kit version, blocks" "'Properties' was PASS in the baseline and is not in the report" "${R}"
o="$(output_of "${R}")"; expect_in "Kit version (from the report) ${V}, baseline's ${V}" "${o}" "the summary line says both versions"
for other in "10.0.26100.9999" "11.0.1.0"; do
    R="${WORK}/vanished-${other}.xml"; make_report "${R}" "-Properties" "@version=${other}"
    o="$(output_of "${R}")"; gate "${R}" >/dev/null 2>&1 || die "a missing test in a report of another Kit (${other}) must not block"
    expect_in "::warning::Kit test 'Properties' was PASS in the baseline and is not in the report: ${CHANGED}" "${o}" "same test missing, report of Kit ${other}: a warning that names the test and says the Kit has changed; does not block"
    expect_not "regression" "${o}" "...and it does not say 'regression'"
done
R="${WORK}/vanished-noversion.xml"; make_report "${R}" "-Properties" "@version="
o="$(output_of "${R}")"; gate "${R}" >/dev/null 2>&1 || die "a missing test in a report without a version must not block"
expect_in "${CHANGED}" "${o}" "a report with no VERSION behaves as a different Kit: a warning, no block"
expect_in "Kit version (from the report) unknown" "${o}" "...and the summary line says 'unknown'"
for odd in "unknown" "10.0.26100.9457::error::x" "v10.0.26100.9457" "10.0.26100.9457.1"; do
    R="${WORK}/vanished-odd.xml"; make_report "${R}" "-Properties" "@version=${odd}"
    o="$(gate "${R}" 2>&1)" || die "an unusable report version (${odd}) must behave as unknown, not block"
    expect_in "${CHANGED}" "${o}" "an unusable VERSION in the report (${odd}) behaves as an unknown Kit"
    expect_not "::error::x" "${o}" "...and is not printed into a workflow command"
done
R="${WORK}/worse-newkit.xml"; make_report "${R}" "Branding=FAIL" "@version=10.0.26100.9999"
blocked "a PASS test that is present and FAIL blocks under ANOTHER Kit version too" "'Branding' was PASS in the baseline and is now FAIL" "${R}"
R="${WORK}/worse-nokit.xml"; make_report "${R}" "Branding=FAIL" "@version="
blocked "...and with no version in the report" "'Branding' was PASS in the baseline and is now FAIL" "${R}"
R="${WORK}/worse2-newkit.xml"; make_report "${R}" "DPIAwarenessValidation=FAIL" "@version=10.0.26100.9999"
blocked "WARNING -> FAIL blocks under another Kit version too" "'DPIAwarenessValidation' was WARNING in the baseline and is now FAIL" "${R}"
R="${WORK}/vanished-and-worse.xml"; make_report "${R}" "-Properties" "Branding=FAIL" "@version=10.0.26100.9999"
blocked "another Kit: a vanished test only warns, but a present failing one still blocks" "'Branding' was PASS in the baseline and is now FAIL" "${R}"
o="$(output_of "${R}")"; expect_in "Kit test 'Properties' was PASS in the baseline and is not in the report: ${CHANGED}" "${o}" "...and the vanished one is still named as a warning"
R="${WORK}/vanished.xml"
grep -v '^# kit-version:' "${BASELINE}" > "${WORK}/noversion.txt"
o="$(gate "${R}" --baseline "${WORK}/noversion.txt" 2>&1)" || die "a baseline without a Kit version: a missing test must not block"
expect_in "baseline's unknown" "${o}" "a baseline without a version line never equals a Kit: a warning"
o="$(gate "${R}" --kit-version "${V}" 2>&1)" && die "the removed --kit-version argument must not be accepted silently" || true
expect_in "Usage" "${o}" "the removed --kit-version argument is refused (usage), not ignored"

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
printf '# kit-version: 1.0\n# kit-version: 1.1\nPASS | one\n' > "${WORK}/twice.txt"
blocked "a baseline with two Kit versions is refused" "the Kit version is given twice" "${WORK}/ok.xml" --baseline "${WORK}/twice.txt"
printf '# kit-version: latest\nPASS | one\n' > "${WORK}/badver.txt"
blocked "a baseline whose Kit version is not N.N.N.N is refused" "not a Kit version" "${WORK}/ok.xml" --baseline "${WORK}/badver.txt"
printf 'MAYBE | one\n' > "${WORK}/bad.txt"
blocked "a baseline line that is not PASS|WARNING|FAIL is refused" "not 'PASS|WARNING|FAIL | test name'" "${WORK}/ok.xml" --baseline "${WORK}/bad.txt"

echo "check-kit-report self-test passed"
