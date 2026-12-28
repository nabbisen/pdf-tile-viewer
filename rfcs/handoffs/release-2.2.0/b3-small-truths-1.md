# Plan item B3 — small truths, first batch (and two hygiene items of the stand)

Governing: the plan item B3 (`.git-exclude/plans/release-plan-2.2.0.md` § 3), `.git-exclude/reviewed/2.1.0-viewer-toolbar-layout-review-2026-12-10.md`, `.git-exclude/reviewed/028-029-session-memory-review-2026-12-28.md` (the stand's `broadwayd`), the standing rules (main only, no install, no tag or release action, no repository setting, scratch below `.git-exclude/tmp/`, `export TMPDIR=...` first, no `/tmp`, fmt, clippy `-D warnings`, tests and all `ci/*-self-test.sh` green before every push, `cargo tree -p app` identical, at most **2 CI iterations**, **one commit per item**, one push). **Do not start while the S5 run is open or running.** Each item: **reproduce first and say what you saw; fix only if the fix is small and the right answer is unique; otherwise stop at the facts and report** (a design question is the architect's).

## T1 — a button style rule loses to another (found 2026-12-10, pre-existing)
`.search-btn` (`crates/app/assets/main.css`, around line 392: `padding: 0.35rem 0.8rem; font-size: 0.85rem`) is overridden by `button.primary` (around line 35: `font-size: 1rem; padding: 0.6rem 1.4rem`) because the second selector is more specific. Find every element that carries both classes, say what the author evidently meant (the CSS comments, the toolbar RFC), and make the rule that was meant win **without raising specificity everywhere** (for example `button.search-btn`, or one rule order). Report the rendered size of the search button before and after (the stand's accessibility extents) in English and Japanese. **This changes a visible size**: say by how much. If the intended size is not evident, stop and report.

## T2 — the window title starts in English under a Japanese setting
`crates/app/src/main.rs` creates the window with `en::message(AppTitle)`, and the app sets the title once it runs (`app.rs`, `window_title`). Settings are loaded before the window is built. Find out what the person sees at start with the interface language Japanese (the title bar before the app sets its own), and **whether the locale the app will use can be resolved at that point by the same function the app uses** (not a copy of its logic). If yes: use it for the first title, with a unit test. If it needs the web view or a second implementation of the rule: stop and report; do not duplicate the rule.

## T3 — the search panel shifts a few pixels with the language
**Measure first:** the boxes (x, y, width, height from accessibility extents) of the panel's field, Search button, Stop/Clear/Previous/Next controls and status line with the interface in English and in Japanese, same window size; report the differences and what causes each (label widths, wrapping, flex). Fix **only** with CSS that makes the layout independent of the label's length (min-width, flex, wrapping rules); **no per-language hard-coded width**. If it is not purely CSS, report.

## T4 — the documents must not say more than we know about macOS
The release pipeline builds and tests macOS in CI, but **nobody on the project has used a macOS build by hand**. Find the places in `docs/src/new-users/` (installation, faq, features) and the README that say macOS is supported or shipped, and add one honest sentence where the macOS download is named: built and tested by CI; **not tried by hand** by the project. No other wording change.

## T5 — a comment that says more than the code
`crates/app/src/screens/viewer.rs` (around line 453): the comment says `render_gen` is "the layout/scale/document generation (RFC 007, RFC 035 § 5.4)". Read where it is bumped (around line 193 and anywhere else) and make the comment say exactly what the code does. Words only; no behaviour.

## T6 — the stand hygiene (tools outside git: `.git-exclude/tools/orca-silent/`)
(a) **`broadwayd` aborts at the end of every stand run** (SIGABRT; the system's dump list gained entries, counted by name only). Find out why the teardown ends it that way (the order in which the stack is stopped), stop it in an orderly way (term, wait, then kill only after a deadline), and report **the number of dump entries one run leaves, before and after (count only; read no dump)**; the target is 0. (b) The earlier item: the "owner state" check classifies process churn as *existed before our stack started* (reported, not a failure) or *started during the run* (reported as such); it fails only for **files** the stand could touch. One README line on the first-key limit of the stand (never rely on the first key after focusing).

## Do not
Take on: the help repeated on each Settings radio and the fieldset spoken as "panel" (design items), the focus gap after the last Tab stop (waits for the owner's Windows check), the retention/duplicate-request notes of RFC 049 (re-scoped), the search options (issue #63, its own handoff).

## Report
`.git-exclude/review-request/b3-small-truths-1/README.md`: per item T1–T6 what you saw, what you changed (file, function/rule), the evidence (numbers where measured), what you did **not** change and why; `cargo tree` comparison; CI run id; closing state. End with one line: what could not be tested and why (the title bar and the macOS wording are expected answers).
