# Handoff — Release candidate 2.1.0 (preparation; no release)

The 2.1.0 work is all on `main`: RFC 031, RFC 033 § 12, RFC 044, 045, 046 and 047, the pass-v3 fixes, and the viewer toolbar
layout fix. 2.1.0 is a minor version (`docs/src/contributors/versioning.md`): it adds documented behaviour, the Settings screen.
Release procedure: `docs/src/contributors/dev.md` § *Release procedure*. Checklist: `docs/src/contributors/release-qa.md`.
Model: `rfcs/handoffs/release-2.0.2/`.

Working model: directly on `main`, one actor at a time, `main` green. Not part of 2.1.0: RFC 048 (Flatpak); the search-panel
language shift and `.search-btn` specificity (2.2.0).

## Hard rules (DEC-001)

- **Forbidden for the dev team on `origin` (`nabbisen/pdf-tile-viewer`):**
  - tags and tag pushes;
  - running *Prepare release*, `release.yml` or `msix-store.yml`;
  - any GitHub Release or Store action;
  - creating, configuring or deleting a repository.
- No commit to `main` from this handoff. If you find a defect, report it and ask the architect first.
- Work in throw-away `git clone`s, never in a worktree: tags are shared between worktrees.
- Never touch the owner's real settings (`~/.config/pdf-tile-viewer`).
- No GUI window in this handoff. If a command is refused by the permission check, stop, report the exact command and the refusal, and
  do not try another way.

## A. Dev team — pre-flight (no window, no GitHub writes)

1. Pull `main`. Record its head commit `H` and confirm CI is green on `H` (`gh run list --branch main --limit 3`).
2. In a throw-away clone at `H`, run:
   - `cargo fmt --check`;
   - `cargo check --workspace` (0 warnings);
   - `cargo clippy --workspace --all-targets -- -D warnings`;
   - `PTV_REQUIRE_NODE=1 cargo test --workspace`;
   - the PDFium smoke;
   - every `ci/*-self-test.sh`;
   - `mdbook build docs` and the relative-link check.

   Give the number of tests run and the number of self-tests.
3. **`cargo deny check`, fresh:** run `cargo deny fetch` first. Report every warning or error with its full text. For the
   yanked `pin-project-lite` warning, also give:
   - who depends on it (`cargo tree -i pin-project-lite -e normal,build`);
   - whether a non-yanked version satisfies every requirement (`cargo update -p pin-project-lite --dry-run`).

   Do not change `Cargo.lock`: this is a report only.
4. Local packaging, to prove the scripts:
   - `ci/package-linux.sh` and `ci/archive-source.sh`;
   - record the file names, sizes and SHA-256 values, and the list of files in the Linux archive;
   - run `bash ci/smoke-release-artifact.sh` on that archive.

   Expected and acceptable: on this Arch machine the archive's `lib/libxdo.so.3` cannot be staged
   (`ci/stage-linux-runtime-libs.sh` needs the Ubuntu package). If so, say exactly what stopped and go on.
5. In the throw-away clone only:
   - rename `## [Unreleased]` to `## [2.1.0] - unreleased`;
   - run `bash ci/set-version.sh 2.1.0`, then `bash ci/verify-version-consistency.sh`;
   - report the full diff. It must touch exactly the workspace `Cargo.toml`, the workspace crates in `Cargo.lock`, the MSIX manifest
     (`Version="2.1.0.0"`) and the CHANGELOG heading date.

   Copy nothing of this to `main`.
6. **CHANGELOG against history.** Read `## [Unreleased]` against `git log 2.0.2..H`. List:
   - each user-visible change without an entry;
   - each entry without a commit;
   - each entry whose text no longer matches the behaviour, for example after the `⋯` change and the toolbar fix.
7. **Japanese strings for the owner.** A table of every Japanese string added or changed since 2.0.2
   (`git diff 2.0.2 H -- crates/app/src/i18n/ja.rs`), with columns: key, English, Japanese, and where it appears on screen.
   Mark every string that uses ASCII parentheses or brackets; the owner decides about full-width brackets.

Report: `.git-exclude/review-request/release-2.1.0/README.md`, the single entry point. Raw outputs go next to it.

## A2. Build-only run in this repository, then the dev team inspects it (do not start before the line "A2 may start" below)

**Revised 2026-12-11 (owner's objection, accepted):** no throw-away repository. A copy has other settings and secrets, so it proves
less about the real repository, and a public copy with built programs can mislead people. The test runs **in this repository, without
a tag and without a release**. `release.yml` now has a build-only manual start (`dev.md` § *Testing release workflows: the build-only
run*). Everything changed since 2.0.2 is in its build part. `verify-tag`, the publishing job and `prepare-release.yml` are unchanged
since the 2.0.2 dry run, which tested them.

Order:
1. **Architect:** commit the CHANGELOG heading `## [2.1.0] - unreleased` on `main`, and wait for CI.
2. **Architect** (delegated by the owner 2026-12-11): run **Prepare release** with `2.1.0` on `main`. It commits the four version
   files ("Prepare release 2.1.0"), and CI runs on that commit. It creates no tag.
3. **Architect** (delegated by the owner 2026-12-11), on `main` at that commit:
   - start the build-only run: `gh workflow run release.yml --ref main`;
   - start the Store workflow by hand, with the QA package: `gh workflow run msix-store.yml --ref main -f qa_package=true`.

   The dev team runs nothing else on `origin`.
4. **Dev team, read-only:** inspect the two runs and their artifacts, and report as follows.
   - **Run results.** Run URLs; every job's result; the head SHA, which must be the Prepare commit. In the build-only run,
     `verify-tag` runs only its version-files step, `check assets (build-only run)` passes, and `publish release` is **skipped**.
     Quote the release notes printed by `check-assets` in full. Confirm that no tag or release was created: `git ls-remote --tags origin`
     and `gh release list` both unchanged.
   - **No automatic Store run.** The Store workflow did **not** start automatically after the build-only run: its `workflow_run`
     jobs are skipped or absent. Only the manual run exists.
   - **Store run:**
     - the static package check passes;
     - quote the *MSIX tooling probe* line (Kit present or absent);
     - if a Kit report artifact exists, its overall result;
     - `pdf-tile-viewer-msix` is named `…2.1.0.0…`;
     - the QA job: `signtool verify` passes, and quote the certificate thumbprint from the job summary.

     Do not download the QA package; the owner does.
   - **Archives.** Download the four program archives and the source archive from the build-only run's artifacts, each into its own
     new, empty directory, and treat them as untrusted. Run no member of them except through `ci/smoke-release-artifact.sh`. Check:
     - every program archive extracts flat and has `THIRD-PARTY-LICENSES.txt`, `LICENSE` and `NOTICE`; give each licences file's
       size and section headings;
     - the source archive has no licences file;
     - the Linux archive has `lib/libxdo.so.3`, `lib/LICENSE-xdotool` and the libxdo section;
       `readelf -d bin/pdf-tile-viewer | grep -E 'RUNPATH|RPATH'`;
     - the minimum glibc:
       `objdump -T bin/pdf-tile-viewer lib/libxdo.so.3 resources/pdfium/linux-x86_64/libpdfium.so | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1`
       (the docs say Ubuntu 24.04, glibc 2.39);
     - the Windows zip's licences file has the Visual C++ section, and so does the MSIX (`unzip -l` on the unsigned `.msix`; read
       the file);
     - `notes.txt`'s PDFium SHA-256 equals `ci/pdfium-checksums.txt`;
     - run `bash ci/smoke-release-artifact.sh` on the Linux archive;
     - record each archive's SHA-256.
   - **Annotations.** Every annotation of every run (warnings and deprecations included), with its job:
     `gh api repos/nabbisen/pdf-tile-viewer/check-runs/<id>/annotations`.

Stop at the first anomaly. Report it; do not work around it, and do not start a run again without the architect.

Report: `.git-exclude/review-request/release-2.1.0-build-run/README.md`. Give each step's command, run URL, expected and actual
result, and every anomaly. State that no tag, release or commit was made by the dev team.

## A2.5. Dev team, read-only: the repeated runs (only after the gate line "A2.5 may start")

A2.4 found two licence-text defects in the Store package; the architect fixed them (review:
`.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md`). The build-only Release run and the Store run (with the QA package)
are repeated on the fix commit by the architect. Same rules as A2.4; stop at the first anomaly. Check only:

- Both runs: success, head = the fix commit; `publish release` skipped; the automatic Store run skipped; tags and releases
  unchanged (72 lines, latest 2.0.2).
- **Store run:** the "Verify staged MSIX" step passed; quote the line "Bundled Visual C++ runtime DLLs from …"; the static
  check, the Kit result (quote it; compare with A2.4), the QA `signtool verify` and the new thumbprint.
- The MSIX's `THIRD-PARTY-LICENSES.txt` Visual C++ section equals `ci/third-party/vc-runtime-msix.txt` at the fix commit.
- **MSIX contents** (unsigned `pdf-tile-viewer-msix`, `unzip -l`, then read the files): the root has `LICENSE` and `NOTICE`
  (equal to the repository's at the fix commit), `THIRD-PARTY-LICENSES.txt`, and exactly `vcruntime140.dll`, `vcruntime140_1.dll`
  and `msvcp140.dll` as DLLs; `resources/pdfium/windows-x86_64/` holds only `pdfium.dll`. `objdump -p` on the executable: its
  Visual C++ runtime imports are among those three. Record the `.msix` SHA-256.
- **Release notes** printed by `check-assets`: equal to `ci/extract-changelog.sh 2.1.0` at the fix commit; quote only the
  difference from A2.4.
- **Program archives:** SHA-256 of the four and the source archive. Then only: `bash ci/smoke-release-artifact.sh` on the Linux
  archive, and each archive's `CHANGELOG.md` heading. Anything else that differs from A2.4 beyond `CHANGELOG.md` is an anomaly to
  report (the build is not byte-reproducible, so binaries may differ; list which files differ, do not analyse them).
- **Annotations** of every job of the new runs.

Report: append a section "A2.5" to `.git-exclude/review-request/release-2.1.0-build-run/README.md`, with the same statement that
the dev team made no tag, release, commit or run.

## B. Owner (not the dev team)

1. Steps A2.2 and A2.3: delegated to the architect on 2026-12-11.
2. **Windows:** `release-qa.md` on the installed QA package from the **repeated** Store run (A2.5; the A2.3 package is superseded) (§ 10: Trusted People, never Trusted Root),
   including:
   - § 5c's Japanese-Windows line;
   - the Windows memory check;
   - the Kit, run by hand, **only if** the probe says it is absent.

   It is the commit that will be tagged. Its artifacts are kept 7 days.
3. **Linux on Arch:** start the build-only run's Linux archive (`bin/pdf-tile-viewer`, scratch `XDG_CONFIG_HOME`) and open a PDF. This
   proves the bundled `libxdo.so.3` on a system whose own libxdo is `.so.4`.
4. **macOS:** `release-qa.md` on the build-only run's macOS archive for your Mac's architecture, if you have a Mac. Otherwise it is
   recorded as not tested.
5. Japanese strings: done. Accepted 2026-12-11; full-width brackets are in `4585dbb`.
6. **Screen reader (Orca, Linux), Settings dialog only:**
   - opening it announces the dialog and the selected language;
   - the arrow keys announce each language;
   - the checkbox announces its state;
   - the reset question is announced with focus on **Cancel**;
   - the result message is announced.

   Spoken or silent, per line.
7. Tag and publish: delegated to the architect on 2026-12-11 (C5). The owner's part is the QA results B2–B6 above.
   The dev team never tags, publishes or runs a release workflow.

## C. Architect

1. Review A (done 2026-12-11). Commit the heading (A2.1).
2. Review A2. Write RFC 047's status note (Kit probe) and check the glibc statement.
3. After B3, change the CHANGELOG's libxdo "not yet confirmed" note to the result. The release notes take it word for word.
4. Readiness report `.git-exclude/reviewed/release-readiness-2.1.0-….md`, after A2 and B2–B6. It covers the fresh `cargo deny`, the
   annotations, the Kit result and the build-only run's head. If `.github`, `ci`, `packaging` or `Cargo.toml` change after that run,
   it is repeated.
5. **Cut** (delegated by the owner 2026-12-11: "You are authorized to do the tag and publishment."): after the readiness report,
   tag the readiness-checked commit and push the tag (`dev.md` step 4); the tag run publishes. Then check the release page and
   the Store run.

## Gate for A2

- 2026-12-11: A is reviewed and accepted. `224f484` (CI run 48686595534 green) moved off the yanked crates and corrected the licences
  wording.
- 2026-12-11: the owner rejected the throw-away repository. A2 is rewritten as a build-only run in this repository (`release.yml`
  manual start, architect commit). **A2 may start** with step A2.1 once that commit's CI is green. Steps A2.2–A2.3 are the owner's.
  The dev team's part is A2.4 only, after the owner says the two runs have finished.
- 2026-12-11: `55715ea` (build-only start) CI green, actionlint included. **A2.1 done:** `b562858`, heading
  `## [2.1.0] - unreleased`, CI green. Next is the owner's A2.2 (Prepare release `2.1.0`), then A2.3 (the two manual runs).
  The dev team is not involved until the owner says the runs have finished.
- 2026-12-11: the owner delegated the release steps to the architect: Prepare release, the two manual runs, the tag and the publish.
  The dev team may help with preparation only (A2.4 and reports), never the cut. A2.2 and A2.3 are the architect's; the dev
  team's A2.4 starts when the architect's line below says the runs have finished.
- 2026-12-11: **A2.2 done:** Prepare release run 48743132888 → `3223efc` "Prepare release 2.1.0" (CHANGELOG date 2026-12-11,
  manifest `2.1.0.0`); its CI passed (all 8 jobs). **A2.3 started** on `3223efc`: build-only Release run 48743723457, Store run
  48743728152 (`qa_package=true`). Before them: `git ls-remote --tags origin` gave 72 lines; latest release 2.0.2. The dev
  team's A2.4 waits for the line saying both runs have finished.
- 2026-12-11: **A2.3 finished.** Build-only Release run 48743723457: success, `publish release` skipped. Store run 48743728152
  (manual, `qa_package=true`): success. The automatic Store run 48746355767 (`workflow_run`) concluded *skipped*, as designed
  (its head shows `f9a6287` because `workflow_run` uses the default branch head). After the runs: `git ls-remote --tags origin`
  still 72 lines, latest release still 2.0.2. **A2.4 may start** (dev team, read-only, both runs on `3223efc`). The artifacts
  are kept 7 days.
- 2026-12-11: A2.4 reviewed and **accepted** (`.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md`). Its two findings are
  fixed by the architect (Store package: exactly the three named Visual C++ runtime files, at the root; `LICENSE` and `NOTICE`
  added). C2 done (RFC 047 § 7.1; glibc 2.39 agrees). The runs are repeated on the fix commit; A2.5 opens with the next line.
- 2026-12-11: fix commits `a14f113` and `9f435eb` (ShellCheck), CI green; runs 48756485526 and 48756490122 on `9f435eb` green.
  Their log showed the runtime files come from the runner's Visual Studio 2026 (v143 folder), while the notice said 2022: the
  notice is corrected in the next commit (review addendum), and the runs are repeated on it. The runs on `9f435eb` are superseded.
- 2026-12-12: **A2.5 may start.** Final fix commit `2fe32fd` (CI run 48759673910 green). Repeated runs on it, both green: build-only
  Release run 48760742222 (`publish release` skipped) and Store run 48760747558 (`qa_package=true`); the automatic Store run
  48763878028 was skipped (all 3 jobs). After them: 72 tag lines, latest release 2.0.2. The runs on `9f435eb` and `3223efc`
  are superseded; A2.5 inspects only the runs on `2fe32fd` (the dev team's A2.4 report stays the reference for everything
  else). The artifacts are kept 7 days.
- 2026-12-12: A2.5 reviewed and **accepted** (`.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md`, section "A2.5 review").
  The Kit is present, so the manual Kit run in B2 is not needed. The owner's checks B2–B4 and B6 are listed with commands in
  `.git-exclude/reviewed/release-2.1.0-owner-checks-2026-12-12.md`. The dev team has nothing further in this handoff until the
  architect writes a new gate line.

- 2026-12-12: owner results (`.git-exclude/reviewed/release-2.1.0-owner-checks-2026-12-12.md`): Windows QA package worked on Japanese
  Windows (VM) in English and Japanese; Linux archive worked on Arch in English and Japanese (B3 done: the CHANGELOG libxdo note now
  says "Confirmed on Arch Linux", C3 done); macOS not tested (no Mac). Still open: B6 (Orca, Settings dialog) and the Windows
  memory check; then the readiness report and the architect's cut.
- **Closed.** 2.1.0 is released: tag `2.1.0` on `b0eaa82`, tagged and published by the architect as the owner delegated and
  authorised. Release run 48942651100 and the automatic Store run 48943816817 succeeded. The Store upload is the owner's.
