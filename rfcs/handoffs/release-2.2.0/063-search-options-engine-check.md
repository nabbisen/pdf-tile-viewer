# Issue #63 / plan item B5 — step 1: what PDFium does with "match case" and "whole word" in our engine (engine only; no UI)

Governing: GitHub issue #63, `rfcs/accepted/050-search-next-previous.md` § 4 (the options were left out on purpose), the plan item B5 (`.git-exclude/plans/release-plan-2.2.0.md` § 3). Standing rules of the earlier handoffs (main only, no install, no tag or release action, no repository setting, scratch below `.git-exclude/tmp/`, `export TMPDIR=...` first, no `/tmp`, fmt, clippy `-D warnings`, tests and all `ci/*-self-test.sh` green before every push, `cargo tree -p app` identical, at most **2 CI iterations**). **Start condition lifted 2026-12-28 (architect):** the S5 run still lacks the owner's folder, and a waiting run must not hold other work. This task may start now. **The S5 run, when the owner names a folder, is done on its own, when nothing else is running (one task at a time); it is not started from here.**

## Why this step exists
The engine passes the two flags to PDFium (`crates/pdf_engine/src/search.rs`, two places: the page-summary search and the highlight search) and `SearchQuery` carries them (`crates/domain/src/search.rs`). **No test anywhere sets either flag.** Before the panel offers two checkboxes, we must know what they do, **in Japanese as well as in English**: a control that behaves in a way a person cannot predict is worse than none. This step only measures and pins down behaviour; the panel is **not** touched.

## What to build
Engine tests (a new test file under `crates/pdf_engine/tests/`, the existing harness for engine tests with PDFium) with small fixtures **made by the test itself or checked in as small files** (as the JPEG fixtures were): plain text pages, standard fonts; for Japanese, a page whose text PDFium can extract without any font installed on the machine (for example a non-embedded CID font with a standard CMap); **if a Japanese fixture cannot be made without a new dependency, an install, or more than a small script, say so and do the Latin part only.** No new dependency.

For every row below the test records the **count of matches and the pages** for: default options; case on; whole word on; both on. The **expectations are written first (below); where the observed result differs, do not adjust the expectation: report both.**

| # | Fixture text (one page each, or one page with several lines) | Query | Expected by the design |
|---|---|---|---|
| 1 | `Word word WORD wOrd` | `word` | default: 4; case on: 1 |
| 2 | `art part artist art. art, art-house (art) art2 art_x` | `art` | default: 9 (substring); whole word: **only the standalone ones** — expected `art`, `art.`, `art,`, `(art)` count; `part`, `artist` do not; `art-house`, `art2`, `art_x` **unknown: record** |
| 3 | `Art art ART` | `art` | both on: 1 if case on matches `art` only; whole word does not change that |
| 4 | `big dog, big  dog, BIG DOG` | `big dog` | default 3 or 2 (the double space is the unknown: record); case on: record; whole word: record |
| 5 | `word ` with leading/trailing spaces in the query: ` word ` | record what PDFium does (the app trims before it checks the length; **record whether the text reaches the engine trimmed**) |
| 6 | The search summary function and the highlight function (the two code paths) | every query above, every option combination | **identical totals and pages** (a test); any difference is a defect to report |
| 7 | Japanese: a sentence of running text without spaces containing a word (kanji and kana), the same word alone in a line, and between `、` `。` and spaces; katakana; full-width Latin `ＡＢＣ ａｂｃ` and half-width `ABC abc` | the word / `ABC` / `abc` | **record only**: default, case on, whole word on, both on, counts and pages. No expectation: nobody knows what whole word means for text without spaces in PDFium |
| 8 | Order and geometry: the matches and their highlight rectangles in page order | any row | **identical between option settings for the matches they share** (a test) |

Test **what we will promise** (rows 1–3, 6, 8: the definition of the options for Latin text, and that the two paths agree). Rows 2 (unknowns), 4, 5 and 7 are measured and **not asserted** except that the call returns without error and the counts are printed into the report; do not freeze surprising behaviour into a test.

## Do not
Touch the panel, the app crate, or the settings; add a UI string; change the engine's behaviour (if a defect shows, report it; the fix is the architect's decision).

## Report
`.git-exclude/review-request/063-search-options-engine/README.md`: a table per row with the observed counts (default / case / whole word / both) next to the expectation; what the Japanese rows show **in words and numbers** (no judgement of what the UI should do); whether anything differs between the two engine paths; the test names and what each asserts; `cargo tree` comparison; CI run id; closing state. End with one line: what could not be tested and why.
