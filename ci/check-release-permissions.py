#!/usr/bin/env python3
"""Who may mint provenance (RFC 054 § 5, § 9a.3): the structure of the attestation in the release workflow.
Every rule is proved by a mutation in ci/check-release-permissions-self-test.sh.

  P1  the workflow files grant `id-token` or `attestations` to NO job and NO workflow, except the job `attest` of release.yml
  P2  `attest` has exactly: contents: read, id-token: write, attestations: write (nothing else)
  P3  `attest` needs build, source and msix; it runs for a pushed tag or the rehearsal input, never always(); no environment, no secret
  P4  `attest` has exactly one action beyond checkout and download-artifact: actions/attest, pinned to a 40-hex commit,
      attesting release-files/*, after the shared asset gate (ci/verify-release-assets.sh), and then runs
      `gh attestation verify` (--repo, --signer-workflow) for the files, after the attest action (so the rehearsal proves it)
  P5  `release` needs `attest`, requires its success, has exactly `contents: write`, still requires a pushed tag,
      and runs `gh attestation verify` (--repo, --signer-workflow) for the files before it creates the Release
  P6  the workflow's top-level permissions are exactly `contents: read`; the manual start's only input is the boolean
      `rehearse_attestation`, off by default

Usage: ci/check-release-permissions.py [--root <repository root>]      exit 0 = all rules hold, 1 = a rule is broken
YAML is read with PyYAML, or with `yq` (as JSON) when PyYAML is not installed (as in check-store-workflows.py)."""

import glob
import json
import os
import re
import subprocess
import sys

FAILURES = []
PINNED = re.compile(r"^[\w.-]+/[\w./-]+@[0-9a-f]{40}$")
PROVENANCE_KEYS = ("id-token", "attestations")


def fail(rule, message):
    FAILURES.append(f"RULE {rule}: {message}")


def load_yaml(path):
    try:
        import yaml  # type: ignore

        with open(path, encoding="utf-8") as handle:
            return yaml.safe_load(handle)
    except ImportError:
        out = subprocess.run(["yq", "-o=json", ".", path], capture_output=True, text=True, check=False)
        if out.returncode != 0:
            sys.stderr.write("check-release-permissions: neither PyYAML nor yq can read the workflow files\n")
            sys.exit(2)
        return json.loads(out.stdout)


def as_list(value):
    if value is None:
        return []
    return value if isinstance(value, list) else [value]


def granted(perms):
    """The provenance scopes a permissions mapping grants (anything but 'none')."""
    if not isinstance(perms, dict):
        return []
    return [k for k in PROVENANCE_KEYS if str(perms.get(k, "none")) != "none"]


def main():
    root = "."
    if "--root" in sys.argv:
        root = sys.argv[sys.argv.index("--root") + 1]
    wf_dir = os.path.join(root, ".github", "workflows")
    release_path = os.path.join(wf_dir, "release.yml")
    if not os.path.exists(release_path):
        fail(0, ".github/workflows/release.yml does not exist")
        return report()
    release = load_yaml(release_path)
    jobs = release.get("jobs", {})

    # P1: nobody else gets the provenance scopes (workflow level, job level, in any workflow file).
    for path in sorted(glob.glob(os.path.join(wf_dir, "*.yml"))):
        base = os.path.basename(path)
        doc = load_yaml(path)
        if granted(doc.get("permissions")):
            fail(1, f"{base}: the workflow-level permissions grant {granted(doc.get('permissions'))}")
        for name, job in (doc.get("jobs") or {}).items():
            if not isinstance(job, dict):
                continue
            if granted(job.get("permissions")) and not (base == "release.yml" and name == "attest"):
                fail(1, f"{base}: the job '{name}' is granted {granted(job.get('permissions'))}; only the job `attest` of release.yml may")
        for action_dir in glob.glob(os.path.join(root, ".github", "actions", "**", "*.yml"), recursive=True):
            if re.search(r"id-token|attestations", open(action_dir, encoding="utf-8").read()):
                fail(1, f"{os.path.relpath(action_dir, root)} mentions id-token or attestations")

    # P6: the workflow-level permissions and the manual start's one input.
    if release.get("permissions") != {"contents": "read"}:
        fail(6, "release.yml: the top-level permissions must be exactly `contents: read`")
    trig = release.get("on", release.get(True)) or {}
    manual = (trig.get("workflow_dispatch") or {}) if isinstance(trig, dict) else {}
    inputs = manual.get("inputs") or {}
    if set(inputs) != {"rehearse_attestation"}:
        fail(6, f"release.yml: the manual start's inputs are {sorted(inputs)}; exactly `rehearse_attestation` is expected")
    else:
        spec = inputs["rehearse_attestation"]
        if spec.get("type") != "boolean" or spec.get("default") is not False:
            fail(6, "release.yml: `rehearse_attestation` must be a boolean that is off by default")

    # P2, P3, P4: the attest job.
    attest = jobs.get("attest")
    if not isinstance(attest, dict):
        fail(2, "release.yml has no job `attest`")
    else:
        if attest.get("permissions") != {"contents": "read", "id-token": "write", "attestations": "write"}:
            fail(2, f"`attest` must have exactly contents: read, id-token: write, attestations: write; it has {attest.get('permissions')}")
        needs = set(as_list(attest.get("needs")))
        if not {"build", "source", "msix"} <= needs:
            fail(3, f"`attest` must need build, source and msix; it needs {sorted(needs)}")
        cond = str(attest.get("if", ""))
        for needle in ("github.event_name == 'push'", "inputs.rehearse_attestation"):
            if needle not in cond:
                fail(3, f"the condition of `attest` lacks `{needle}`")
        if "always()" in cond or "!cancelled()" in cond:
            fail(3, "the condition of `attest` must not use always() or !cancelled()")
        if "environment" in attest or "secrets." in json.dumps(attest):
            fail(3, "`attest` must name no environment and use no secret")
        steps = [s for s in attest.get("steps", []) if isinstance(s, dict)]
        uses = [str(s.get("uses")) for s in steps if s.get("uses")]
        for value in uses:
            if not PINNED.match(value):
                fail(4, f"`attest` uses `{value}`, which is not pinned to a 40-hex commit")
        extra = [u for u in uses if not (u.startswith("actions/checkout@") or u.startswith("actions/download-artifact@") or u.startswith("actions/attest@"))]
        if extra:
            fail(4, f"`attest` uses actions other than checkout, download-artifact and actions/attest: {extra}")
        attests = [s for s in steps if str(s.get("uses", "")).startswith("actions/attest@")]
        if len(attests) != 1:
            fail(4, f"`attest` must have exactly one actions/attest step; it has {len(attests)}")
        else:
            with_ = attests[0].get("with") or {}
            if with_.get("subject-path") != "release-files/*" or set(with_) - {"subject-path"}:
                fail(4, "the attest step must have exactly `subject-path: release-files/*`")
            gate_at = next((i for i, s in enumerate(steps) if "ci/verify-release-assets.sh" in str(s.get("run", ""))), None)
            attest_at = steps.index(attests[0])
            if gate_at is None or gate_at > attest_at:
                fail(4, "`attest` must run ci/verify-release-assets.sh before the attest step")
            # The follow-up: the same verify command directly after the attest action, so the rehearsal proves it.
            verify_at = next((i for i, s in enumerate(steps) if "gh attestation verify" in str(s.get("run", ""))), None)
            if verify_at is None:
                fail(4, "`attest` has no `gh attestation verify` step after the attest action")
            else:
                if verify_at < attest_at:
                    fail(4, "`attest` must verify after the attest action, not before it")
                run = str(steps[verify_at].get("run", ""))
                for needle in ("--repo", "--signer-workflow", "release-files/*"):
                    if needle not in run:
                        fail(4, f"the verify step of `attest` lacks `{needle}`")

    # P5: the release job.
    release_job = jobs.get("release")
    if not isinstance(release_job, dict):
        fail(5, "release.yml has no job `release`")
    else:
        if "attest" not in set(as_list(release_job.get("needs"))):
            fail(5, "`release` must need `attest`")
        cond = str(release_job.get("if", ""))
        for needle in ("needs.attest.result == 'success'", "github.event_name == 'push'"):
            if needle not in cond:
                fail(5, f"the condition of `release` lacks `{needle}`")
        if release_job.get("permissions") != {"contents": "write"}:
            fail(5, f"`release` must have exactly `contents: write`; it has {release_job.get('permissions')}")
        steps = [s for s in release_job.get("steps", []) if isinstance(s, dict)]
        verify_at = next((i for i, s in enumerate(steps) if "gh attestation verify" in str(s.get("run", ""))), None)
        create_at = next((i for i, s in enumerate(steps) if str(s.get("uses", "")).startswith("softprops/action-gh-release@")), None)
        if verify_at is None:
            fail(5, "`release` has no `gh attestation verify` step")
        else:
            run = str(steps[verify_at].get("run", ""))
            for needle in ("--repo", "--signer-workflow", "release-files/*"):
                if needle not in run:
                    fail(5, f"the verify step of `release` lacks `{needle}`")
            if create_at is None or verify_at > create_at:
                fail(5, "`release` must verify the files before it creates the Release")
    return report()


def report():
    if FAILURES:
        for line in FAILURES:
            print(line)
        print(f"check-release-permissions: {len(FAILURES)} problem(s)")
        return 1
    print("check-release-permissions: all rules hold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
