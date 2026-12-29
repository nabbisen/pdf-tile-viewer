#!/usr/bin/env python3
"""The Windows App Certification Kit gate (RFC 054 H4): blocks a release only on a REGRESSION.

Usage: check-kit-report.py REPORT.xml [--baseline ci/kit-baseline.txt] [--kit-present true|false]

Rules (exactly what was measured, no more):
  * a test that is PASS in the baseline and is not PASS now (it is in the report with another result) -> blocking, under any Kit version
  * a test that is PASS in the baseline and is MISSING from the report                         -> blocking when the Kit is the baseline's
        Kit (the `VERSION` attribute of the report's root element equals the line `# kit-version: N` of the baseline: both are
        the Kit's own statement of which Kit it is; the report is the evidence, no other reading is used); with another or an
        absent or unusable report version it is a
        ::warning:: ("the Kit has changed: update ci/kit-baseline.txt in a commit that says why"), never blocking: a newer Kit
        may have renamed the test. A regression is only a regression against the same Kit.
  * a known non-passing test (WARNING/FAIL in the baseline) that is WORSE now (WARNING -> FAIL) -> blocking
  * a test that is not in the baseline (a newer Kit)                                            -> ::warning::, never blocking
  * a test that is BETTER than its baseline                                                     -> ::notice:: asking for the baseline to be updated
  * the Kit is present but the report is missing, empty or unreadable                           -> blocking, with its own message:
        "the Kit did not produce a report: re-run the job" (a runner problem, not a regression)
  * the Kit is not on the runner (--kit-present false)                                          -> ::notice::, passes
The overall result of the report is not used: it is WARNING today, with two known results.
Test names come from the report: they are cut down to a safe alphabet before they reach a workflow command.
Standard library only. Exit 0 = pass, 1 = blocked."""
import os
import re
import sys
import xml.etree.ElementTree as ET

RANK = {"PASS": 0, "WARNING": 1, "FAIL": 2}
SAFE = re.compile(r"[^A-Za-z0-9 _.()/'+-]")


def safe(text):
    return SAFE.sub("?", text)[:120]


VERSION = re.compile(r"^[0-9]+(\.[0-9]+){1,3}$")
VERSION_LINE = re.compile(r"^#\s*kit-version:\s*(\S+)\s*$")


def read_baseline(path):
    """(tests, version): the tests as {name: result}; the Kit version of the line `# kit-version: N` (None if there is none)."""
    base = {}
    version = None
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.strip()
            found = VERSION_LINE.match(line)
            if found:
                if version is not None:
                    raise SystemExit(f"check-kit-report: {path}:{n}: the Kit version is given twice")
                if not VERSION.match(found.group(1)):
                    raise SystemExit(f"check-kit-report: {path}:{n}: not a Kit version (N.N.N.N): {line!r}")
                version = found.group(1)
                continue
            if not line or line.startswith("#"):
                continue
            result, sep, name = (p.strip() for p in line.partition("|"))
            if not sep or result not in RANK or not name:
                raise SystemExit(f"check-kit-report: {path}:{n}: not 'PASS|WARNING|FAIL | test name': {line!r}")
            if name in base:
                raise SystemExit(f"check-kit-report: {path}:{n}: the test '{name}' is listed twice")
            base[name] = result
    if not base:
        raise SystemExit(f"check-kit-report: {path}: no tests in the baseline")
    return base, version


def option(args, name):
    """Remove `name VALUE` from args and return VALUE; None if the option is absent or has no value
    (an empty PowerShell variable is dropped from the command line, so a missing value is possible)."""
    if name not in args:
        return None
    i = args.index(name)
    if i + 1 < len(args) and not args[i + 1].startswith("--"):
        value = args[i + 1]
        del args[i:i + 2]
        return value
    del args[i]
    return None


def read_report(path):
    """({test name: result} (the worst, if a name occurs twice), the report's `VERSION` as N.N.N.N or None), or None when there
    is no usable report."""
    try:
        raw = open(path, "rb").read()
    except OSError:
        return None
    if not raw.strip():
        return None
    try:
        text = raw.decode("utf-8-sig")
        root = ET.fromstring(text)
    except (UnicodeDecodeError, ET.ParseError):
        return None
    found = {}
    for test in root.iter("TEST"):
        name = test.get("NAME")
        node = test.find("RESULT")
        result = (node.text or "").strip().upper() if node is not None else ""
        if not name:
            continue
        previous = found.get(name)
        if previous is None or RANK.get(result, 3) > RANK.get(previous, 3):
            found[name] = result
    if not found:
        return None
    version = (root.get("VERSION") or "").strip()
    return found, (version if VERSION.match(version) else None)


def main(argv):
    args = list(argv)
    kit_present = True
    here = os.path.dirname(os.path.abspath(__file__))
    baseline_path = os.path.join(here, "kit-baseline.txt")
    baseline_path = option(args, "--baseline") or baseline_path
    kit_present = option(args, "--kit-present") != "false"
    if len(args) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    lines = []

    def out(text):
        print(text)
        lines.append(text)

    if not kit_present:
        out("::notice::The Windows App Certification Kit is not on this runner, so its report cannot be checked: run it manually (docs/src/contributors/release-qa.md).")
        flush(summary_path, lines)
        return 0

    baseline, baseline_version = read_baseline(baseline_path)
    read = read_report(args[0])
    if read is None:
        out("::error::The Kit did not produce a report: re-run the job. (The report is missing, empty or unreadable. This is a problem of the runner, not a finding about the package.)")
        flush(summary_path, lines)
        return 1

    report, kit_version = read
    same_kit = kit_version is not None and kit_version == baseline_version
    blocked, warned, better, changed = [], [], [], []
    for name, was in sorted(baseline.items()):
        now = report.get(name)
        if now is None:
            if was == "PASS" and same_kit:
                blocked.append(f"'{safe(name)}' was PASS in the baseline and is not in the report (the Kit, the same version as the baseline's, did not run it)")
            elif was == "PASS":
                changed.append(f"'{safe(name)}' was PASS in the baseline and is not in the report")
            else:
                warned.append(f"'{safe(name)}' (known: {was}) is not in the report")
        elif now not in RANK:
            if was == "PASS":
                blocked.append(f"'{safe(name)}' was PASS and is now '{safe(now)}'")
        elif RANK[now] > RANK[was]:
            blocked.append(f"'{safe(name)}' was {was} in the baseline and is now {now}")
        elif RANK[now] < RANK[was]:
            better.append(f"'{safe(name)}' is {now} now (baseline: {was})")
    for name in sorted(set(report) - set(baseline)):
        warned.append(f"'{safe(name)}' is not in the baseline (a newer Kit?): {safe(report[name])}")

    counts = {k: sum(1 for v in report.values() if v == k) for k in RANK}
    out(f"Kit report: {len(report)} tests, {counts['PASS']} PASS, {counts['WARNING']} WARNING, {counts['FAIL']} FAIL; "
        f"baseline {len(baseline)} tests. Kit version (from the report) {kit_version or 'unknown'}, baseline's {baseline_version or 'unknown'}. "
        f"Blocking: {len(blocked)}, warnings: {len(warned) + len(changed)}, better: {len(better)}.")
    for m in warned:
        out(f"::warning::Kit test {m}. It does not block; look at it and update ci/kit-baseline.txt in a commit that says why.")
    for m in changed:
        out(f"::warning::Kit test {m}: the Kit has changed: update ci/kit-baseline.txt in a commit that says why "
            f"(Kit version of the report: {kit_version or 'unknown'}; the baseline's: {baseline_version or 'unknown'}). It does not block.")
    for m in better:
        out(f"::notice::Kit test {m}: please update ci/kit-baseline.txt in a commit that says why.")
    for m in blocked:
        out(f"::error::Windows App Certification Kit regression: {m}.")
    flush(summary_path, lines)
    return 1 if blocked else 0


def flush(summary_path, lines):
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as f:
            f.write("### Windows App Certification Kit gate (RFC 054)\n\n")
            for line in lines:
                f.write(line.replace("::error::", "**BLOCKED:** ").replace("::warning::", "warning: ").replace("::notice::", "note: ") + "\n\n")


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
