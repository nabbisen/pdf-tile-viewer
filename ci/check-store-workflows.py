#!/usr/bin/env python3
"""Structure check of the release workflows (RFC 052 § 3.7): the rules that keep the Store out of reach of
everything but a pushed, stable tag with the owner's switch on. Every rule is proved by a mutation in
ci/check-store-workflows-self-test.sh (a copy of the files is broken in exactly that way; this check must go red
and name the rule).

Usage: ci/check-store-workflows.py [--root <repository root>]      exit 0 = all rules hold, 1 = a rule is broken

Reads .github/workflows/*.yml, .github/actions/**, ci/store-*.sh. YAML is read with PyYAML, or with `yq` (as
JSON) when PyYAML is not installed.
"""

import glob
import json
import os
import re
import subprocess
import sys

STORE_SECRETS = ["AZURE_AD_TENANT_ID", "AZURE_AD_APPLICATION_CLIENT_ID", "AZURE_AD_APPLICATION_SECRET", "SELLER_ID", "STORE_PRODUCT_ID"]
STORE_JOBS = ("store-check", "publish")
FAILURES = []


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
            sys.stderr.write("check-store-workflows: neither PyYAML nor yq can read the workflow files\n")
            sys.exit(2)
        return json.loads(out.stdout)


def triggers(doc):
    value = doc.get("on", doc.get(True))
    if isinstance(value, str):
        return {value: None}
    if isinstance(value, list):
        return {name: None for name in value}
    return value or {}


def text_of(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read()


def as_list(value):
    if value is None:
        return []
    return value if isinstance(value, list) else [value]


def job_dump(job):
    return json.dumps(job, sort_keys=True)


def main():
    root = "."
    if "--root" in sys.argv:
        root = sys.argv[sys.argv.index("--root") + 1]
    wf_dir = os.path.join(root, ".github", "workflows")
    release_path = os.path.join(wf_dir, "release.yml")
    build_path = os.path.join(wf_dir, "msix-build.yml")
    starter_path = os.path.join(wf_dir, "msix-store.yml")
    for path in (release_path, build_path, starter_path):
        if not os.path.exists(path):
            fail(0, f"{os.path.relpath(path, root)} does not exist")
    if FAILURES:
        return report()

    release = load_yaml(release_path)
    build = load_yaml(build_path)
    starter = load_yaml(starter_path)
    rjobs = release.get("jobs", {})

    # RULE 1: the tag workflow's triggers: a pushed tag of the two semver shapes, and the build-only manual start.
    trig = triggers(release)
    if set(trig) != {"push", "workflow_dispatch"}:
        fail(1, f"release.yml has the triggers {sorted(map(str, trig))}; only push (tags) and workflow_dispatch are allowed")
    push = trig.get("push") or {}
    if set(push) != {"tags"} or sorted(as_list(push.get("tags"))) != sorted(["[0-9]+.[0-9]+.[0-9]+", "[0-9]+.[0-9]+.[0-9]+-*"]):
        fail(1, "release.yml's push trigger is not exactly the two semver tag patterns (no branches, no paths)")
    # The manual start is the build-only run. Its one input is the rehearsal of the provenance (RFC 054): a boolean,
    # off by default; nothing else (the Store is never reachable from a manual run: RULES 5, 6, 8).
    manual = trig.get("workflow_dispatch") or {}
    inputs = manual.get("inputs") or {}
    if set(manual) - {"inputs"} or set(inputs) - {"rehearse_attestation"}:
        fail(1, "release.yml's manual start may have the one input `rehearse_attestation` and nothing else")
    rehearse = inputs.get("rehearse_attestation")
    if rehearse is not None and (rehearse.get("type") != "boolean" or rehearse.get("default") is not False):
        fail(1, "release.yml's input `rehearse_attestation` must be a boolean that is off by default")

    # RULE 2: the MSIX workflows: a reusable build, and a manual starter, with no automatic trigger.
    if set(triggers(starter)) != {"workflow_dispatch"}:
        fail(2, f"msix-store.yml has the triggers {sorted(map(str, triggers(starter)))}; only workflow_dispatch is allowed")
    if set(triggers(build)) != {"workflow_call"}:
        fail(2, f"msix-build.yml has the triggers {sorted(map(str, triggers(build)))}; only workflow_call is allowed")
    qa = build.get("jobs", {}).get("qa-package", {})
    qa_if = str(qa.get("if", ""))
    if "github.event_name == 'workflow_dispatch'" not in qa_if or "inputs.qa_package" not in qa_if:
        fail(2, "the QA package job of msix-build.yml must need a manual start AND the qa_package input")
    if any("environment" in job for job in build.get("jobs", {}).values()):
        fail(2, "msix-build.yml must not name an environment")

    # RULE 3: the environment is named by exactly the two Store jobs of release.yml, and by nothing else.
    for path in sorted(glob.glob(os.path.join(wf_dir, "*.yml"))):
        doc = load_yaml(path)
        base = os.path.basename(path)
        for name, job in (doc.get("jobs") or {}).items():
            env = job.get("environment") if isinstance(job, dict) else None
            if env is None:
                continue
            env_name = env.get("name") if isinstance(env, dict) else env
            allowed = base == "release.yml" and name in STORE_JOBS and env_name == "microsoft-store"
            if not allowed:
                fail(3, f"{base}: the job '{name}' names the environment '{env_name}'; only store-check and publish of release.yml may, and only 'microsoft-store'")
    for name in STORE_JOBS:
        env = rjobs.get(name, {}).get("environment")
        if env != "microsoft-store":
            fail(3, f"release.yml: the job '{name}' must name the environment 'microsoft-store'")

    # RULE 4: the Store's secrets are used by the two Store jobs only; no inherited or enumerated secrets anywhere.
    for path in sorted(glob.glob(os.path.join(wf_dir, "*.yml"))) + sorted(glob.glob(os.path.join(root, ".github", "actions", "**", "*.yml"), recursive=True)):
        base = os.path.relpath(path, os.path.join(root, ".github"))
        text = text_of(path)
        doc = load_yaml(path)
        if re.search(r"secrets:\s*inherit", text) or "toJSON(secrets)" in text or re.search(r"secrets\[", text):
            fail(4, f"{base}: `secrets: inherit`, toJSON(secrets) or secrets[...] hands secrets over wholesale")
        for name, job in (doc.get("jobs") or {}).items():
            dump = job_dump(job)
            is_store_job = os.path.basename(path) == "release.yml" and name in STORE_JOBS
            for secret in STORE_SECRETS:
                if re.search(r"secrets\.%s\b" % secret, dump) and not is_store_job:
                    fail(4, f"{base}: the job '{name}' uses secrets.{secret}; only store-check and publish of release.yml may")
            if "vars.STORE_PUBLISH" in dump and not (os.path.basename(path) == "release.yml" and name == "verify-tag"):
                fail(4, f"{base}: the job '{name}' reads vars.STORE_PUBLISH; only verify-tag decides, once")
        if os.path.basename(path) != "release.yml" and "vars.STORE_PUBLISH" in text:
            fail(4, f"{base} reads vars.STORE_PUBLISH; only release.yml's verify-tag decides")

    # RULE 5: the one decision, in verify-tag.
    verify = rjobs.get("verify-tag", {})
    if str((verify.get("outputs") or {}).get("store", "")).replace(" ", "") != "${{steps.store.outputs.on}}":
        fail(5, "verify-tag must expose the output `store` as ${{ steps.store.outputs.on }}")
    gate = next((s for s in verify.get("steps", []) if s.get("id") == "store"), None)
    if gate is None:
        fail(5, "verify-tag has no step with the id `store`")
    else:
        env = gate.get("env") or {}
        wanted_env = {"EVENT": "${{ github.event_name }}", "REF_TYPE": "${{ github.ref_type }}", "TAG": "${{ github.ref_name }}", "STORE_PUBLISH": "${{ vars.STORE_PUBLISH }}"}
        for key, value in wanted_env.items():
            if env.get(key) != value:
                fail(5, f"the `store` step's environment {key} must be {value}")
        run = gate.get("run", "")
        for needle, meaning in [
            ('"${EVENT}" != "push"', "a manual run is refused"),
            ('"${REF_TYPE}" != "tag"', "a non-tag ref is refused"),
            ("^[0-9]+\\.[0-9]+\\.[0-9]+$", "only a stable X.Y.Z tag passes"),
            ('"${STORE_PUBLISH}" != "true"', "the owner's switch is required"),
            ('echo "on=${on}" >> "${GITHUB_OUTPUT}"', "the decision is published as the output"),
        ]:
            if needle not in run:
                fail(5, f"the `store` step lacks `{needle}` ({meaning})")
        if run.count("on=true") != 1:
            fail(5, "the `store` step must set on=true in exactly one place (the last branch)")

    # RULE 6: the Store jobs and the order.
    want_if = "${{ needs.verify-tag.outputs.store == 'true' }}"
    for name in STORE_JOBS:
        job = rjobs.get(name, {})
        if str(job.get("if", "")).strip() != want_if:
            fail(6, f"release.yml: the job '{name}' must have exactly `if: {want_if}`")
        if "verify-tag" not in as_list(job.get("needs")):
            fail(6, f"release.yml: the job '{name}' must need verify-tag")
    need_sets = {
        "publish": {"verify-tag", "msix", "store-check", "release"},
        "release": {"verify-tag", "build", "source", "msix", "attest", "store-check"},
    }
    for name, wanted in need_sets.items():
        have = set(as_list(rjobs.get(name, {}).get("needs")))
        if not wanted <= have:
            fail(6, f"release.yml: the job '{name}' must need {sorted(wanted - have)} as well")

    # RULE 7: no always(); !cancelled() only on `release`, with every result named.
    for base in ("release.yml", "msix-build.yml", "msix-store.yml"):
        doc = release if base == "release.yml" else (build if base == "msix-build.yml" else starter)
        for name, job in (doc.get("jobs") or {}).items():
            conditions = [str(job.get("if", ""))]
            if base == "release.yml":  # a step of the MSIX build may use always() (its report-only uploads)
                conditions += [str(step.get("if", "")) for step in job.get("steps", []) if isinstance(step, dict)]
            for cond in conditions:
                if "always()" in cond:
                    fail(7, f"{base}: the job '{name}' uses always() in a condition")
                if "!cancelled()" in cond and not (base == "release.yml" and name == "release"):
                    fail(7, f"{base}: the job '{name}' uses !cancelled(); only `release` may")
    rel_if = str(rjobs.get("release", {}).get("if", ""))
    for needle in [
        "!cancelled()", "github.event_name == 'push'", "needs.verify-tag.result == 'success'", "needs.build.result == 'success'",
        "needs.source.result == 'success'", "needs.msix.result == 'success'", "needs.attest.result == 'success'", "needs.verify-tag.outputs.store != 'true'", "needs.store-check.result == 'success'",
    ]:
        if needle not in rel_if:
            fail(7, f"release.yml: the condition of `release` lacks `{needle}`")

    # RULE 8: the rehearsal is for manual runs only and has no environment and no secret.
    rehearsal = rjobs.get("store-rehearsal", {})
    if str(rehearsal.get("if", "")).strip() != "${{ github.event_name == 'workflow_dispatch' }}":
        fail(8, "release.yml: `store-rehearsal` must run for a manual start only (`if: ${{ github.event_name == 'workflow_dispatch' }}`)")
    if "secrets." in job_dump(rehearsal) or "environment" in rehearsal:
        fail(8, "release.yml: `store-rehearsal` must name no environment and use no secret")

    # RULE 9: permissions.
    if release.get("permissions") != {"contents": "read"}:
        fail(9, "release.yml: the top-level permissions must be exactly `contents: read`")
    for name, job in rjobs.items():
        perms = job.get("permissions")
        if name == "attest":
            continue  # the provenance job's permissions (and that no other job has them) are ci/check-release-permissions.py's rules
        if name == "release":
            if perms != {"contents": "write"}:
                fail(9, "release.yml: `release` must have exactly `contents: write`")
        elif perms is not None:
            fail(9, f"release.yml: the job '{name}' sets its own permissions; only `release` may")
    for base, doc in (("msix-build.yml", build), ("msix-store.yml", starter)):
        if doc.get("permissions") != {"contents": "read"}:
            fail(9, f"{base}: the top-level permissions must be exactly `contents: read`")
    for path in glob.glob(os.path.join(wf_dir, "*.yml")):
        if os.path.basename(path) in ("msix-build.yml", "msix-store.yml") and "id-token" in text_of(path):
            fail(9, f"{os.path.basename(path)} mentions id-token (no OIDC in these workflows)")

    # RULE 10: what the Store scripts may ask the CLI to do.
    lib = text_of(os.path.join(root, "ci", "store-lib.sh"))
    check = text_of(os.path.join(root, "ci", "store-check.sh"))
    pub = text_of(os.path.join(root, "ci", "store-publish.sh"))
    for name, text in (("store-lib.sh", lib), ("store-check.sh", check), ("store-publish.sh", pub)):
        for match in re.finditer(r"submission[ \t]+(publish|commit|delete|update|rollout)", text):
            fail(10, f"ci/{name} runs `submission {match.group(1)}`; no Store script commits, publishes, deletes or updates a submission")
    used_check = set(re.findall(r"store_cli[ \t]+([a-z]+)", lib + check))
    if not used_check <= {"settings", "reconfigure", "apps"}:
        fail(10, f"store-check (and the shared library) may run only settings, reconfigure and apps; found {sorted(used_check)}")
    used_pub = set(re.findall(r"store_cli[ \t]+([a-z]+)", pub))
    if not used_pub <= {"publish", "submission"}:
        fail(10, f"store-publish may run only publish and submission get on top of the library; found {sorted(used_pub)}")
    if not re.search(r"store_cli publish .*--noCommit", pub.replace("\\\n", " ")):
        fail(10, "ci/store-publish.sh must call `publish` with --noCommit")
    if "store_cli publish" in check or "store_cli publish" in lib:
        fail(10, "`publish` of the CLI must be called by ci/store-publish.sh only")

    # RULE 11: no test seam is set in a workflow.
    for path in sorted(glob.glob(os.path.join(wf_dir, "*.yml"))):
        text = text_of(path)
        for seam in ("MSSTORE_DOWNLOAD_BASE", "MSSTORE_ARCHIVE_FILE", "TOOL_CHECKSUMS_FILE", "FAKE_MSSTORE", "MSSTORE:"):
            if seam in text:
                fail(11, f"{os.path.basename(path)} sets or mentions the test seam {seam}; workflows must not")

    # RULE 12: every third-party action is pinned to a commit.
    for base, doc in (("release.yml", release), ("msix-build.yml", build), ("msix-store.yml", starter)):
        for name, job in (doc.get("jobs") or {}).items():
            uses = [job.get("uses")] + [step.get("uses") for step in job.get("steps", []) if isinstance(step, dict)]
            for value in uses:
                if value and not str(value).startswith("./") and not re.match(r"^[\w.-]+/[\w./-]+@[0-9a-f]{40}$", str(value)):
                    fail(12, f"{base}: the job '{name}' uses `{value}`, which is not pinned to a 40-hex commit")

    # RULE 13: the Store CLI comes from the pinned installer only.
    for name in STORE_JOBS:
        steps = rjobs.get(name, {}).get("steps", [])
        if not any('bash ci/install-msstore.sh "${RUNNER_TEMP}/msstore"' in str(step.get("run", "")) for step in steps):
            fail(13, f"release.yml: the job '{name}' must install the Store CLI with ci/install-msstore.sh")
    release_text = text_of(release_path)
    for banned in ("winget", "choco ", "dotnet tool", "microsoft-store-apppublisher", "npm install -g", "msstore-cli/releases"):
        if banned in release_text:
            fail(13, f"release.yml installs or names the Store CLI by another way ({banned})")

    # RULE 14: `publish` uploads THIS run's package.
    pub_steps = rjobs.get("publish", {}).get("steps", [])
    downloads = [s for s in pub_steps if str(s.get("uses", "")).startswith("actions/download-artifact@")]
    if len(downloads) != 1 or (downloads[0].get("with") or {}).get("name") != "pdf-tile-viewer-msix" or set((downloads[0].get("with") or {})) - {"name", "path"}:
        fail(14, "release.yml: `publish` must download exactly this run's artifact `pdf-tile-viewer-msix` (no run-id, no token)")

    return report()


def report():
    if FAILURES:
        for line in FAILURES:
            print(line)
        print(f"check-store-workflows: {len(FAILURES)} problem(s)")
        return 1
    print("check-store-workflows: all rules hold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
