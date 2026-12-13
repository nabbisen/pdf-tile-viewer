# 2.2.0 — enablers 1: keep the Orca method, a scoped `press`, JPEG test files

Three small, independent parts, each reported on its own line. The owner approved Part A on 2026-12-13 ("Yes. Approved."). Plan:
`.git-exclude/plans/release-plan-2.2.0.md` (§ 5 and the early items). Working model: directly on `main`, one actor at a time.

## Rules

- No installs; presence checks only. No window on the owner's display (Part A's check run uses Broadway, as B1 did). One app instance
  at a time. Files stay inside the project; work folder `.git-exclude/tmp/enablers-1/` only (removed at the end; record the entries of
  `.git-exclude/tmp/` first). The owner's real settings, Orca, speech-dispatcher and dconf are never touched.
- Forbidden on `origin`: tags, *Prepare release*, `release.yml`, `msix-store.yml`, any Release or Store action.
- Parts A and B change only git-excluded files (nothing to commit). **Part C is the only part that commits and pushes** (`git push origin main`, wait for CI).
- A command refused by the permission check: stop and report the command and the refusal.

## Part A — the Orca method becomes a tool (git-excluded)

Create `.git-exclude/tools/orca-silent/` (**approved by the owner for this one folder; no other new folder**) from the accepted scripts
in `.git-exclude/review-request/220-orca-silent/` (`b2a-silent.sh`, `b2a-inner.sh`, `b2a-drive.sh`, `b1-a11y-manager.py` and what
they need from B1), so that the 2.2.0 keyboard slices can reuse them.
- A `README.md` of at most one screen: what it does, what it needs (names only), the five-line run command, the proof of silence (what
  is checked and where the result goes), the **limits** from the report (no active window, no keys, Broadway only), and the rule that
  Orca is never started against the owner's configuration.
- The work folder and report locations are parameters (inside `.git-exclude/tmp/` and a report folder you are given), not fixed paths.
- Keep the scripts' behaviour; change only what moving requires. One verification run of the moved copy, the B1 test window
  (no app build needed): proof of silence, the owner's state equal before and after. The old copies stay in the report folder.

## Part B — `press` with a scope (GUI tool, git-excluded)

In `.git-exclude/tools/gui-session/atspi_state.py` (and `session.sh` if it wraps `press`): an optional scope so that a press can be
limited to the subtree of one element, for example the dialog named `Settings`; without the scope the behaviour is unchanged. Reason:
the dialog's **Close** and the window's own **Close** have the same name, and the first match is the window's (B2a ended there). With a
scope that matches nothing, or an ambiguous match inside the scope, the call fails with a message naming both; it never presses the
first of several. Add self-tests in the tool's existing style (no window needed: the fake tree the tests already use). Run the whole
self-test suite.

## Part C — JPEG images in the engine tests (a commit)

**Why.** The 2.1.1 update fixed a flaw in PDFium's JPEG decoder (CVE-2026-121113), and none of our test files contained a JPEG, so the
engine tests could not tell us anything about it. The 2.1.1 comparison used six throw-away files (`step3-make-extra-pdfs.py` in
`.git-exclude/review-request/release-2.1.1-pdfium/`); keep four of those ideas as permanent fixtures.

- **Fixtures** in `crates/pdf_engine/tests/fixtures/`, built by **`generate_fixtures.py`** like the others (hand-built, standard library
  only, reproducible byte for byte; **no new dependency, no PIL or cairo in the repository**): `jpeg-rgb.pdf`, `jpeg-progressive.pdf`,
  `jpeg-cmyk.pdf`, `jpeg-truncated.pdf` (the same image cut off before its end). The JPEG data is a **small literal inside the
  script** (a few hundred bytes each: an image of a few tens of pixels), made once by you with PIL on this machine; put the exact
  commands that made it in a comment, so that anyone can see where the bytes came from. The images are your own synthetic gradients,
  no photograph, no third-party material. Update the script's docstring list and add the new files to whatever lists fixtures
  (`fixtures` README or table, if there is one).
- **Tests** in the engine smoke tests (next to `render.rs`): for each of the four, the document opens, page 1 renders as PNG with the
  expected size, and the rendered image is **not uniform** (the picture is there). For `jpeg-truncated.pdf`: it opens and renders
  **without error and without hanging** (set a time limit in the test) and has the expected size; do not assert the damaged lower part's
  colour. Derive each expected value by running the old and the current library first and write the numbers (and where they came from)
  in the test comments. **Show each new test failing once** for the right reason (for example, temporarily point it at the wrong size
  or at `not-a-pdf.pdf`) before you keep it, as in earlier slices.
- **No assertion about the vulnerability.** The tests prove the decoder path runs and the app survives it; they do not prove a fix.
  Say so in the test module's comment.
- Standard checks before the commit: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `PTV_REQUIRE_NODE=1 PDF_TILE_VIEWER_PDFIUM_DIR=<ci/.pdfium> cargo test --workspace` (no test may skip itself for lack of the library),
  all `ci/*-self-test.sh`. One commit, message in the style of earlier commits; `git push origin main`; wait for CI green on the commit.

## Report

`.git-exclude/review-request/220-enablers-1/README.md`: one section per part with the commands, expected and actual; for Part C the
fixtures' sizes and sha256, the commit, the CI run and its result, and the three numbers per fixture you derived. State what you did
not do. Close: work folder removed, `.git-exclude/tmp/` back to its earlier entries, nothing installed.
