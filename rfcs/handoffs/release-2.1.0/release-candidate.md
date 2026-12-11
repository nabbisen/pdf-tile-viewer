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

## A2. Dev team — one dry run of the release workflows (do not start before the line "A2 may start" below)

Why: `release.yml`, `msix-store.yml`, `ci.yml`, `ci/` and the MSIX manifest have changed since the 2.0.2 dry run (head `852b07f`).
The changes are the licences file (RFC 046), `libxdo` in the Linux archive and the Ubuntu 24.04 pin (RFC 045), and the Store package
check and QA package (RFC 047). None of it has run on GitHub. `dev.md` § *Trying workflow changes on a fork* requires a dry run.

**The owner creates the throw-away repository** (public, as in 2.0.2: Actions minutes are free and the source is public anyway):
`nabbisen/pdf-tile-viewer-rc-dryrun` with Actions enabled and Dependabot off. The owner also adds permission rules for what A2
needs, scoped to that repository, and deletes it afterwards. The dev team and the architect never create or delete it.

On every `gh` command pass `--repo nabbisen/pdf-tile-viewer-rc-dryrun`. Before every `git push`, run `git remote -v` and push to the
remote `dryrun` by name. Steps, in order; record each run URL and result:

1. In a fresh throw-away clone at `H`, add the remote `dryrun` and push **only `main`**. CI must be green on it, every job.
2. **Prepare release, one negative case:** dispatch with `2.1.0-rc.1` while the CHANGELOG has no matching heading. It must fail with
   "must contain the heading".
3. **Prepare release, positive:**
   - in the clone, rename `## [Unreleased]` to `## [2.1.0-rc.1] - unreleased`, commit, push to `dryrun main`, and wait for CI;
   - dispatch *Prepare release* with `2.1.0-rc.1`;
   - expect one commit, "Prepare release 2.1.0-rc.1" by `github-actions[bot]`, touching exactly the four version files;
   - CI runs on that commit;
   - no tag exists (`git ls-remote --tags dryrun`).
4. **Tag on the dry-run repository only:** `git tag -a 2.1.0-rc.1 <printed commit> -m 2.1.0-rc.1`, then `git push dryrun 2.1.0-rc.1`.
   Expect:
   - `verify-tag` passes;
   - the `licences` job, the four builds, the source archive and "Verify release assets" succeed;
   - a **pre-release** with exactly the five files;
   - release notes equal to the CHANGELOG section plus the footer. Quote them in full.
5. **`msix-store.yml`, started by the release:**
   - the static package check passes;
   - quote the *MSIX tooling probe* line from the job summary: Kit present or absent;
   - if a Kit report artifact exists, download it and quote its overall result;
   - the unsigned `pdf-tile-viewer-msix` artifact is named `…2.1.0.0…`.
6. **QA package:** dispatch `msix-store.yml` by hand with `qa_package` = true, on the prepared commit's branch head. Expect:
   - the artifact `pdf-tile-viewer-msix-QA`, holding the QA `.msix` and `pdf-tile-viewer-QA.cer`;
   - the `signtool verify` step passes;
   - the certificate thumbprint is in the job summary. Quote it: the owner needs it to remove the certificate.

   Download nothing from it. The owner downloads it within its 7 days.
7. **Inspect the downloaded release assets.** Put each into its own new, empty directory and treat it as untrusted. No archive member is
   executed except through `ci/smoke-release-artifact.sh`.
   - Every archive extracts flat and contains `THIRD-PARTY-LICENSES.txt`, `LICENSE` and `NOTICE`. Give each `THIRD-PARTY-LICENSES.txt`'s
     size and section headings.
   - The Linux archive has `lib/libxdo.so.3` and `lib/LICENSE-xdotool`, and its licences file has the libxdo section.
     Show `readelf -d bin/pdf-tile-viewer | grep -E 'RUNPATH|RPATH'`.
   - Quote the minimum glibc of the Linux archive:
     `objdump -T bin/pdf-tile-viewer lib/libxdo.so.3 resources/pdfium/linux-x86_64/libpdfium.so | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1`.
     The docs say "built on Ubuntu 24.04 (glibc 2.39)".
   - The Windows zip's licences file carries the Visual C++ section; the MSIX does too (look inside the unsigned `.msix` with
     `unzip -l` and read the file).
   - `notes.txt` gives the PDFium SHA-256, which equals `ci/pdfium-checksums.txt`.
   - Run `bash ci/smoke-release-artifact.sh` on the Linux archive.
   - Record each archive's SHA-256.
8. **Annotations:** for every run in steps 1–6, list every annotation (warnings included, such as deprecations) with its job, from
   `gh api repos/nabbisen/pdf-tile-viewer-rc-dryrun/check-runs/<id>/annotations`.

Not repeated: the tag and asset guards (`ci/verify-release-tag.sh` and `ci/verify-release-assets.sh` are unchanged since the 2.0.2
dry run, which ran them). Stop at the first anomaly that is not an expected failure. Report it; do not work around it, and do not
repeat a failed step without the architect. Delete only the tags and branches you created on the dry-run repository. Leave the
repository itself to the owner.

Report: `.git-exclude/review-request/release-2.1.0-dry-run/README.md`. Give the steps in order, each with its command, run URL, expected
and actual result, and every anomaly. State that nothing was done on `origin`.

## B. Owner (not the dev team)

1. Create the dry-run repository for A2, and later delete it (above).
2. **Windows:** `release-qa.md` on the installed QA package from A2 step 6 (§ 10: Trusted People, never Trusted Root), including:
   - § 5c's Japanese-Windows line;
   - the Windows memory check;
   - the Kit, run by hand, **only if** A2 step 5 says the Kit is absent.

   The QA package is built from the release-candidate code; only the version differs from the final build.
3. **Linux on Arch:** start the A2 Linux archive (`bin/pdf-tile-viewer`, scratch `XDG_CONFIG_HOME`) and open a PDF. This proves the
   bundled `libxdo.so.3` on a system whose own libxdo is `.so.4`.
4. **macOS:** `release-qa.md` on the A2 macOS archive for your Mac's architecture, if you have a Mac. Otherwise it is recorded as
   not tested.
5. **Japanese strings:** read the table from A7 and answer, in the architect's review record of section A:
   - wrong strings;
   - full-width `（）` or not.
6. **Screen reader (Orca, Linux), Settings dialog only:**
   - opening it announces the dialog and the selected language;
   - the arrow keys announce each language;
   - the checkbox announces its state;
   - the reset question is announced with focus on **Cancel**;
   - the result message is announced.

   Spoken or silent, per line.
7. After the architect's readiness report: go or no-go. On go:
   - the CHANGELOG heading becomes `## [2.1.0] - unreleased` on `main`;
   - you run **Prepare release** `2.1.0`;
   - the architect checks the printed commit;
   - you tag that commit and publish (`dev.md` steps 2–5).

## C. Architect

1. Review A. Write the owner's questions (Japanese strings, brackets) in that review record with "Answer:" lines.
2. Review A2. From it, write RFC 047's status note (Kit probe) and check the glibc statement.
3. Readiness report `.git-exclude/reviewed/release-readiness-2.1.0-….md`, written after A, A2 and B2–B6. It covers the fresh
   `cargo deny`, the annotations, the Kit result and the dry-run head. If `.github`, `ci`, `packaging` or `Cargo.toml` change after
   the dry run, the dry run is repeated.

## Gate for A2

(The architect writes "A2 may start" here after reviewing A and after the owner says the repository exists.)

- 2026-12-11: A is reviewed and accepted. `224f484` (CI run 48686595534 green) moved off the yanked crates and corrected the licences wording.
  **A2 is not open yet.** It opens with a dated line here, once the owner has created the repository and decided on the Japanese
  brackets: a "full-width" answer changes `settings_dialog.rs`, and the dry run must build the final code.
