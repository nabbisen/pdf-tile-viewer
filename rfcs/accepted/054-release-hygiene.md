---
project: PDF Tile Viewer
document_family: 2.2.0 RFCs
language: English
date: 2026-12-29
status: Accepted 2026-12-29 (owner: "Accepted. Verify carefully it matches my fundamental philosophy." — D1–D4 as recommended, with the corrections of § 9a made by the architect's own check) — plan item B4
baseline: PDF Tile Viewer 2.1.1 plus the unreleased 2.2.0 work
priority: 2.2.0 Tier B item B4
depends_on: RFC 036 (release workflow, PDFium checksums), RFC 047 (MSIX validation), RFC 052 (Store from CI)
---

# RFC 054 — Release hygiene: the PDFium pin, the source archive, build provenance, the certification gate

## 1. Summary
Four small things about the release path. None changes what the app does. Each is judged by the owner's measure: nothing that could confuse a user or a maintainer, nothing that widens what the build may do without a reason that can be stated, and numbers that have a basis.

| # | Item | Decision size |
|---|---|---|
| H1 | Tell the maintainers when the pinned PDFium has become old | a step in the existing CI workflow; read-only; never fails a build |
| H2 | Make the source archive a pure function of the tagged commit (`git archive`) | internal; one script; no new permission |
| H3 | Publish **build provenance** (GitHub artifact attestations) for the five release files | new job, **two new permission scopes**, public transparency-log entries |
| H4 | Let the Windows certification check block — **only for regressions** | a script that compares the Kit report with a recorded baseline |

## 2. Facts read first (2026-12-29)
1. PDFium is pinned in three workflows (`chromium/8206`, published 2026-12-09) with the archive checksums in `ci/pdfium-checksums.txt` from two independent sources (RFC 036 § 5.1). Upstream's latest today is `chromium/8230` (2026-12-23); upstream publishes about weekly (8193 on 11-30, 8206 on 12-09, 8218 on 12-20, 8230 on 12-23). Nothing tells a maintainer that the pin ages: a security fix in PDFium would be noticed only by chance.
2. The source archive of the release is built by `ci/archive-source.sh` with `tar` over the **working tree** and a list of excludes (RFC 036 finding S-04 made it use a fresh output directory). In CI the checkout is clean, so the content is right; but the content depends on what happens to be in the directory, and the archive's bytes depend on file times and order. (The plan said "via git archive"; the archive step itself already exists.)
3. The release job is the only job with a write scope (`contents: write`). The five release files are exactly: Linux, macOS arm64, macOS x64 and Windows archives, plus the source archive; a gate (`ci/verify-release-assets.sh`) refuses anything else.
4. The repository is public. The Windows App Certification Kit runs on the hosted runner in the MSIX build; its report for the 2.1.x package (artifact of run `52024753081`, which I read on 2026-12-29): overall **WARNING**, 24 tests, 22 PASS, one FAIL (*Blocked executables*: standard-library process-API strings in our code and in `pdfium.dll`; the Kit marks the test optional) and one WARNING (*DPIAwarenessValidation*). RFC 047 recorded the same two items as informational. The step is report-only, and its own warning annotation never fired because the Kit's exit code is 0 even with those results.

## 3. H1 — a note when the PDFium pin is old
**Design.** A step in the existing `ci.yml` (no new workflow file), run on pushes to `main`: a small script `ci/pdfium-pin-age.sh` asks the public releases API (`gh api`, the workflow's own read-only token, no secret) for the **pinned tag's date** and the **latest tag and its date**. It always writes one line to the job summary ("PDFium pin `chromium/8206`, 20 days old; latest `chromium/8230`"). It raises an annotation **`::warning::`** only when **the pin is older than 56 days and a newer release exists**; the message names both tags and dates and says that updating is a deliberate act (new checksums from two sources, RFC 036 § 5.1, and the render comparison). If the API cannot be reached the step says so in the summary and **passes** (a notice, never a warning, never a failure).
**Basis of 56 days:** Chrome ships a stable major every four weeks and PDFium security fixes travel with it; two cycles without taking any of them is the point where "nobody decided" should become "somebody sees it". A warning that is always on teaches people to ignore warnings; this one is silent for eight weeks after every update. Today's state (20 days) is a summary line only.
**Not:** automatic update pull requests (the pin and its two-source checksums are a reviewed act); a schedule (no routine tasks: this runs when somebody pushes, which is when the number is being looked at); failing the build.
**Two parts: **(a) agreement, blocking, local, no network:** the pin is written in five places (`ci/fetch-pdfium.sh`, `ci/package-linux.sh`, and `PDFIUM_RELEASE_TAG` in `ci.yml`, `release.yml`, `msix-build.yml`) with no check that they agree; the script fails the build when they differ (one build must not test one PDFium and ship another); **(b) age, network, never blocking** (as above). Tag names read from the API are accepted only if they match `^chromium/[0-9]+$` before they reach an annotation (nothing from outside is printed into a workflow command unchecked). The step runs on `push` only (`ci.yml` also runs for pull requests and as a called workflow).
**Tests:** the script with a fake API response file (pin 20 days old: no warning; 57 days and newer exists: warning; 57 days and no newer: none; API error: summary says so, exit 0), added to the `ci/*-self-test.sh` family.

## 4. H2 — the source archive from the commit (`git archive`)
**Design.** `ci/archive-source.sh` builds the archive with `git archive --format=tar --prefix=pdf-tile-viewer-vX.Y.Z/ <tagged commit>` piped to `gzip -n`. Tracked files at the tagged commit only; the commit's own time is used for every file (so the same commit gives the same tar stream; the `.gz` bytes are the same for the same `gzip` version, and the check compares the **uncompressed** tar, which does not depend on it), the order is the tree's. Excludes that today are `tar` flags become `export-ignore` lines in `.gitattributes` **only if** a tracked path must stay out (the dev team compares first).
**First task for the dev team is a comparison, not a change:** build the archive for the `2.1.1` tag both ways and report the difference of the file lists and of the sizes (files only in one of them, by name). The change is accepted if the new archive is the old one minus nothing that a source user needs, and plus nothing that is not meant to ship; any difference is listed and decided by the architect.
**Tests:** the archive built twice gives an identical uncompressed tar stream; the listing equals `git ls-tree -r` of the commit minus the `export-ignore` set; the release-asset gate unchanged (the file name does not change).
**What it does not do:** it does not make the *binaries* reproducible (RFC 036 and the plan keep that out).

## 5. H3 — build provenance (artifact attestations)
**What it is.** For each release file a signed statement "this file was produced by *this* workflow of *this* repository at *this* commit" is made by GitHub with a short-lived key (Sigstore) and stored by GitHub. Anyone can check a downloaded file with `gh attestation verify <file> --repo nabbisen/pdf-tile-viewer` (or offline with the bundle). It is the answer to "is this the file your CI built?" which today is unanswerable beyond trusting the web page.
**Design.** A new job `attest` in `release.yml` after `build`, `source` and `msix`: downloads the same artifacts the release job downloads, flattens them the same way, runs the gate, and attests `release-files/*` with GitHub's own action **`actions/attest`** (the older `actions/attest-build-provenance` is only a wrapper on it, and its own README says new uses should call `actions/attest`) (**pinned by commit SHA**, as every action here; the SHA is read from GitHub at handoff time and checked against the tag). Its permissions: `contents: read`, **`id-token: write`, `attestations: write`**, nothing else. The release job stays the only job with `contents: write`, **needs** `attest` (no release without provenance), and **verifies the files it is about to upload against the attestation** (`gh attestation verify`, read-only) so that what is published is provably what was attested. The attestation is stored by GitHub; **no new file is added to the release**, so the five-asset gate is unchanged. Runs on `push` of a tag only: a build-only dry run does not attest (it would write permanent public entries for files nobody publishes). Because of that the first real exercise would be the first tag; **a rehearsal path** is built: a manual run with an input that attests the dry run's files. **It is used once, and only after the owner's go at that moment** (its entries are permanent), in its own handoff after the code is reviewed.
**What the owner should know before saying yes (outward-facing, not reversible):**
- Attestations of a public repository are written to the **public** Sigstore transparency log. Each entry names the repository, the workflow file, the commit and the file's hash. That information is already public in this repository; the log entries are permanent and cannot be deleted.
- It needs the job-level permissions `id-token: write` and `attestations: write`. The OIDC token exists only inside that job, for minutes. A mistake in this job could mint a false statement *from this repository's identity*; therefore the job has no other secret, runs nothing but the pinned action and the shared gate, and the action is a first-party GitHub one.
**What it does not give (to be written into the docs in the same words):** it does not make the files signed in the operating-system sense (the macOS and Windows warnings stay as documented; the Store package is signed by Microsoft); it does not say the code is free of defects; it helps only people who verify. It is an honest, cheap, standard step, not a seal.
**Docs:** one short section in `docs/src/new-users/installation.md` ("Checking a download"), the `gh attestation verify` line, and the limits above in plain words; one line in `release-qa.md` for the owner after the first tag.
**Alternatives rejected.** A `SHA256SUMS` file as a sixth asset (same channel as the files: a replaced file comes with a replaced list; it also changes the five-asset gate); signing the archives with a project key (a long-lived secret, which RFC 052's philosophy avoids); doing nothing (the gap in fact 3 stays).

## 6. H4 — the certification check blocks only on a regression
**Why not simply "blocking":** the Kit's overall result is WARNING today with one optional FAIL and one WARNING that are known and explained (fact 4). Blocking on the overall result would stop every release; leaving it report-only means a real regression (a test that passed on 22 earlier and now fails) goes unseen — the report-only step does not even warn today (its exit code is 0).
**Design.** `ci/check-kit-report.py` reads the report XML and compares it with **`ci/kit-baseline.txt`** (the names of the 22 tests that pass, plus the two known non-passing ones). Rules: a baseline-PASS test that is not PASS now → **blocking failure** naming the test; a known non-passing test that is *worse* (WARNING→FAIL) → blocking; a test **not in the baseline** (a newer Kit version) → a `::warning::` with its name, never blocking (a runner-image update must not stop a release at the worst moment); the report missing or unreadable when the Kit is present → blocking (silence is not success), **with a message that says "the Kit did not produce a report" (a runner problem: re-run the job) and not "a test regressed"**; a test that is better than its baseline (for example DPI WARNING → PASS) is a notice that asks for the baseline to be updated. The baseline changes only by a commit that says why. The step stays `continue-on-error: false` only in release runs; in ordinary CI the MSIX job is not run.
**Tests:** the script with the real report, a copy with one PASS turned into FAIL (blocks), a copy with a new test (warns), an empty file (blocks), a Kit-absent run (passes with a notice, as the probe already says).
**Philosophy note:** this keeps "report first, then enforce" of RFC 047 § 3.1.2, and enforces exactly what was measured, no more.

## 7. Alternatives and non-goals
Reproducible builds, automatic Store upload and automatic dependency updates stay out (plan § 4). Dependabot-style PDFium pull requests: rejected (§ 3). A scheduled PDFium check: rejected (no routine tasks).

## 8. Decisions for the owner (recommendation first)
- **D1 — H1 as designed** (a step in `ci.yml`, 56 days, warns only when old, never fails, no schedule). *Recommend yes.*
- **D2 — H2 as designed** (`git archive`, after the comparison). *Recommend yes.* (Internal; you may leave it to the architect.)
- **D3 — H3 as designed**, including: the two new permission scopes in a separate job; permanent public log entries; **one rehearsal** run that creates real attestations of a dry run's files before the first tag. *Recommend yes.* Without your yes nothing about this is built.
- **D4 — H4 as designed** (blocking on regression only, new-in-Kit tests warn). *Recommend yes.*

## 9. Philosophy check
- **Clean:** H1 and H4 are scripts with self-tests in the repository's existing family; H2 removes a list of excludes in favour of "what git tracks".
- **Safe and secure:** H3 adds a signed statement and widens permissions by two scopes in a job that does nothing else; the release job's single write scope is untouched. H1 uses no secret; H4 reads an artifact the job itself made.
- **Robust:** no new step can fail a release by its own network or by a runner image change, except the one that must (H4's regression, H3's missing provenance — the latter by design).
- **Never confusing:** no warning that is always on; the limits of provenance are written next to its instructions; users see no change in the app.
- **Basis for numbers:** 56 days = two Chrome stable cycles; the baseline = the measured 22 + 2 of a real report.

## 10. Verification and order of work
1. H2 comparison (read-only), then the change. 2. H1 script + self-test + step. 3. H4 script + baseline + self-test, wired into the release path. 4. H3 job, rehearsal once, docs. Each as its own commit; at most two CI iterations each; no tag, no release.

## 11. Acceptance
- [ ] The pin note: self-test passes; today's CI run shows the summary line and **no** warning.
- [ ] The source archive is byte-identical when built twice; its listing equals the commit's tracked files minus the documented set; the 2.1.1 comparison is in the report.
- [ ] `gh attestation verify` succeeds for each of the five files of the rehearsal run; the release job cannot run without the attest job and verifies before it uploads; **a guard script with a mutation self-test fails if any job other than `attest` has `id-token` or `attestations` write, or if the release job loses its `needs: attest`** (required, not optional).
- [ ] The Kit gate blocks the mutated report and passes the real one.
- [ ] Docs: "Checking a download" with the limits; QA line.

## 9a. Philosophy check by the architect (2026-12-29, after "Verify carefully it matches my fundamental philosophy") — what I corrected in my own proposal
Read against *clean, safe and secure, robust, sophisticated, never confusing*; each item either held or was changed:
1. **H3 used the wrong action (corrected).** I named `actions/attest-build-provenance`; I read its README: since v4 it is a wrapper and new uses should call `actions/attest`. A wrapper that its authors steer people away from is not a clean choice. Now `actions/attest`, pinned by SHA read at handoff.
2. **H3 left a gap between "attested" and "published" (corrected).** Two jobs download the same artifacts; nothing proved the release job published what the attest job signed. The release job now verifies before it uploads. (Artifacts of one run are immutable, so the gap is theoretical today; a safety property should not rest on that.)
3. **H3's safety rested on review (corrected).** "Only the attest job may have `id-token`/`attestations` write" is now a guard script with a mutation self-test, like the Store workflow guard; not an intention.
4. **H3's rehearsal (tightened).** Permanent public entries are outward-facing and cannot be taken back: the owner's yes to the design is not the go for the act. The code is built and reviewed first; the single rehearsal run needs the owner's go at that moment.
5. **H2 overstated reproducibility (corrected).** The tar stream is a function of the commit; the `.gz` bytes also depend on the `gzip` version on the runner image. The claim and the test now say "uncompressed tar". Not claiming what we cannot hold is part of *robust*.
6. **H1 had a bigger gap beside it (added).** The pin is repeated in five places with no check that they agree: CI could test one PDFium while the release ships another. The same script now checks agreement (blocking, local) next to the age note (never blocking). External text (tag names) is validated before it reaches an annotation.
7. **H4's failure messages (sharpened).** A Kit that did not run must not read like a regression, or the person at the worst moment (a release) will chase the wrong thing; the remedy for a runner problem is a re-run. A better-than-baseline result asks for a baseline update instead of passing silently.
8. **Held without change:** H1's 56 days (two Chrome stable cycles; silent otherwise: no always-on warning); H1 in the existing workflow with no schedule; H2 after a comparison (nothing shipped changes unseen); H4 blocks only what was measured and lets new Kit tests warn; H3's limits written into the docs in the same plain words (no seal, no OS-level signature).
9. **Decision size:** nothing here changes what the app does or what a user sees; the only user-visible effect is the optional "Checking a download" section.

## 12. Result of the rehearsal (2026-12-30; run `52647036714`, `main` = `a7e02b9`, started by the architect with the owner's go; the Intel macOS job was cancelled by the runner in the first attempt and re-run with a second go)
- **`attest` succeeded** with exactly `contents: read`, `id-token: write`, `attestations: write`: the asset gate passed on the five real files (`verify-release-assets: OK 5 assets`); `actions/attest@1e69f48… # v4.2.2` printed "Attestation created for 5 subjects", signed with the Public Good Sigstore instance, uploaded to the Rekor log (index `4639670854`) and to the repository (`attestations/88676204`); the step **"Verify the files against their provenance" passed inside the job** for all five files. No extra scope was needed (the generic `artifact-metadata: write` of the action's README was not required).
- **Checked again from outside** by the architect with the user instructions of the docs: `gh attestation verify <file> --repo nabbisen/pdf-tile-viewer --signer-workflow nabbisen/pdf-tile-viewer/.github/workflows/release.yml` exits 0 for the Linux archive and the source archive of the run; a copy with one appended byte exits 1 (no attestation for its digest). `gh` prints nothing on success when its output is not a terminal; only the exit code tells.
- **What the five public entries say:** repository `nabbisen/pdf-tile-viewer`, workflow `release.yml`, `refs/heads/main`, trigger `workflow_dispatch`, commit `a7e02b9…`, and the five files' hashes. The **file names carry `v2.1.1`** (the workspace version of `main` at that commit, not a release): the commit and the trigger in the certificate are what tell a reader these are not the released 2.1.1 files, which have no attestation.
- **Not shown by this run, still unproven:** the `release` job's own verify step (it runs only for a tag push). Its token has `contents: write` and no attestation scope; reading a public repository's attestations should need none, but the first real tag is its first run. If it fails for permission, the cure is `attestations: read` on that job, with the guard updated.
