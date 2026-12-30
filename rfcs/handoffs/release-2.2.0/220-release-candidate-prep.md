# 2.2.0 — the release-candidate text (heading, one resolved sentence, one docs truth); words only

Governing: `.git-exclude/plans/release-plan-2.2.0.md` and the review of `220-changelog-and-qa-lines.md`. The version itself is **not** changed by you: it is changed by the *Prepare release* workflow (`ci/set-version.sh`), which the architect starts with the owner's go on that act. You prepare what it expects.

**Start word, set by the architect in this file (2026-12-30): "window-size: not checked" = variant B.** The owner relays this file without a message of their own, so the word is written here and not in a relay message (the first relay was correctly refused for lack of it: `.git-exclude/review-request/220-release-prep/README.md`). The owner handed the file over without having done the check, after the architect had said that this means variant B. **Start now, variant B.** If the owner later reports numbers, the architect changes this line and says so in the file; a line other than the one above, or numbers that differ, means do not start.

**Start condition (the two phrases, for the record).** The architect's word is exactly one of two phrases:
- **"window-size result: equal"**: the owner's three untouched starts on a real desktop gave equal `window.width` / `window.height` (variant A below).
- **"window-size: not checked"**: the owner has not done the check; it is not a gate for the tag (the failure would be a patch-level fix, the calibration offset of RFC 041 § 5.7 is designed and its trigger fixed) (variant B below).
If the message carries anything else (in particular numbers that differ), do **not** start; the architect builds the calibration first and this file waits.

**Standing rules.** No tag, no release, no workflow run (none: not *Prepare release*, not a dry run), no repository setting, no secret, no code change, no version number changed (`Cargo.toml`, `Cargo.lock`, the MSIX manifest stay as they are), one commit, at most 2 CI iterations, `cargo tree -p app` identical. Scratch under `.git-exclude/tmp/` only and gone afterwards.

## 1. `CHANGELOG.md`
1. The heading `## [Unreleased]` becomes **`## [2.2.0] - unreleased`**, exactly the form of commit `903db40` for 2.1.1 (the workflow replaces `unreleased` by the date). No empty `[Unreleased]` section is left above it (as for 2.1.1).
2. **The *Fixed* entry (the shrinking window):** delete the HTML comment `<!-- owner: window-size check -->` in both variants. **Variant A:** replace the sentence "Shown on the Linux test stand; **not yet checked on a real desktop**." by the true one: "Shown on the Linux test stand, and checked by the owner on a real Linux desktop: three starts without touching the window gave the same size each time. Not yet checked on Windows or macOS." (If the architect's message names the desktop or other platforms the owner checked, use exactly those, no more.) **Variant B:** keep that sentence as it is, and add after it: "If your window grows or shrinks by itself from one start to the next, please report it." Nothing else in that entry changes in either variant.
3. **Do not touch** any other entry, the Store sentence (the architect re-reads it on the release day) or the provenance sentence.

## 2. `docs/src/contributors/architecture.md` (the file tree drifted; issue #33 was closed with that remark)
Compare the file tree in the "Crate graph" block with the real files (`git ls-files 'crates/*/src/**'`, directories one level below the files already named) and **add only files that exist and are missing** — at least those RFC 041 and 054's neighbours added: under `viewer/`: `columns.rs`, `grid_size.rs`, `settle_watch.rs` (and `persistence.rs`'s new content: the window size is the window's own); in `domain`: `settle.rs`, `settings/window_size.rs`, `grid_focus.rs`, `layout` (`auto_columns`). Describe each in the words of **its own module comment** (`//!`) — do not invent a purpose; if a file has no module comment, say "no comment" in the report and describe it from its public items. Remove nothing; if a listed file no longer exists, list it in the report (the architect decides). `mdbook build docs` without a warning (do not install it; if it is absent, say so).

## 3. Check that the release notes will be clean
On a **scratch copy** of `CHANGELOG.md` (under `.git-exclude/tmp/`), change `unreleased` to `2026-12-31` and run `ci/extract-changelog.sh 2.2.0 <copy>`. Report: exit code; the number of lines; **that no `<!--`, no "not yet checked" and no "owner:" is in the output** (counts, must be 0); the first and last line of the output. Delete the copy.

## Report
`.git-exclude/review-request/220-release-prep/README.md`: the commit, CI run, the diff of the tree (files added), the three counts of § 3, and every place you were unsure.
