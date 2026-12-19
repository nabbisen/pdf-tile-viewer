# RFC 050 — search takes you to each match (one slice, three parts)

Governing RFC: `rfcs/accepted/050-search-next-previous.md` (accepted by the owner 2026-12-19; read **§ 5, § 7, § 9a** first: § 9a holds three refinements that change
the start rule, `F3` with the panel closed, and the meaning of the Search button). This handoff makes it concrete and must not redefine it. A case the RFC did not foresee:
stop and write the question into the report.

Rules as in `rfcs/handoffs/release-2.2.0/042-slice-2b-focus-fixes.md`: main only, one actor, no install, no tag/release/Store action, nothing on the owner's display
(Broadway only, `.git-exclude/tools/orca-silent/` `app-doc`), each key sent once, every wait polls with a deadline, **the first anomaly is the diagnosis, and before calling
an anomaly an app defect, read the driver lines that set its start state**, scratch only in a new `.git-exclude/tmp/<name>/` (removed at the end; record the entries first),
nothing outside the project (no `/tmp`), a refused command is reported, not worked around.
Order: **0** (premise, no code) → **A** (domain, one commit) → **B** (app, one commit, CI green) → **C** (verify that build). Do not start C before B's CI is green.

## Part 0 — premise check, before any code

RFC § 2 and § 5.6 rest on one claim: a `disabled` field or button drops keyboard focus in the web view, so `Enter, Enter` cannot work. Measure it on the current build
(`0c635de3b30c`, `text-100.pdf`): open the search panel, type a word that matches, press `Enter` (Broadway key), wait until the result is shown (poll with a deadline),
read the AT-SPI focus; then once more with the Search button focused (by AT-SPI) and `Space`. Report the two focus reads. If the field **kept** focus, say so: § 5.6 then shrinks to
"do not use `disabled` for the busy state (robustness)" and I will say whether the rest changes. Either way continue with A.

## Part A — the model, in `domain` (one commit; pure; no GUI)

1. `domain::search`: `MatchRef { page: PageIndex, index: usize }` and `Direction { Next, Previous }`; the functions of RFC § 5.1: `match_step(results, current, Direction) -> Option<(MatchRef, Wrapped)>`,
   `match_position(results, MatchRef) -> Option<(usize, usize)>` (number, total), and the **start rule** of § 5.4 as
   `match_start(results, view_top_y, rect_bottom_of: impl Fn(MatchRef) -> f32) -> (MatchRef, Wrapped)` (first match, in document order, whose bottom edge is at or below `view_top_y`; none → the first, `Wrapped`)
   plus `match_before_start(...)` for Previous without a current match. Totals and ordering come from `PageSearchSummary` only (counts include matches without rectangles).
   Define and test: empty results, a `current` that is not in the results, one match, one page, a page with matches but no highlight set.
2. The scroll target (like `scroll_target`): `match_scroll_target(match_rect, tile_origin, offset, viewport, content) -> ScrollPoint`: **no change** if the rectangle is fully inside the view; otherwise centre it
   vertically (clamped to `[0, content − viewport]`); a rectangle taller than the view is aligned to its top; a match without a rectangle takes the tile's rectangle. Horizontal: only if the rectangle is
   outside horizontally, `nearest`. Share the highlight→image-pixel conversion with `tile_grid` (it is `page_rect_to_image_rect` plus `tile_highlight_rects` today; move what is needed into `domain`, do not copy).
3. The resolver (`domain::shortcuts`): `F3` and `Shift+F3` (the descriptor carries Shift for these keys only; your choice of shape, say which) → `ShortcutAction::SearchNext` / `SearchPrevious`
   in the base, outline and search layers; **nothing** in the zoom and dialog layers and **nothing in zen** (RFC § 5.2, § 5.7). The existing rows and tests stay as they are; extend the matrix and the documented-table mirror test.
4. `should_submit(is_composing: bool, composition_just_ended: bool) -> bool` (RFC § 5.5), pure.
5. Tests, cheapest level: the cases above, a property-style loop (stepping `Next` `total` times from any start visits every match once and returns to the start; `Previous` the same backwards; the position number is `1..=total`),
   the resolver matrix, `should_submit` (all four). **Show each new test failing once for its own reason** (temporary edit, restored byte for byte, sha256 compared).
   Standard checks: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `PTV_REQUIRE_NODE=1 cargo test --workspace`, all `ci/*-self-test.sh`; `git push origin main`; CI green on all jobs.

## Part B — the app (one commit; CI green)

1. **State.** `SearchState::Results` gets `current: Option<MatchRef>` (plus what you need for "wrapped"); closing the panel keeps it; `Clear`, a new search and a new document reset it (RFC § 5.7).
2. **Buttons.** "Previous match" and "Next match" in the panel (labels en/ja; they use `aria-disabled`, not `disabled`; no results → they do nothing and the status line says there are none).
3. **Enter, in the field.** Unchanged trimmed query + results + not composing → next (`Shift+Enter` → previous); anything else → a new search as today, then the start rule (§ 5.4, always from the **current** scroll offset read from the scroller,
   as `move_page_focus` does). The **Search button always runs a new search.** A submit while a search runs is ignored (not queued).
4. **IME guard** (§ 5.5): `oncompositionstart/-end` on the field set a composing flag; a flag "ended in this turn" is cleared by the next turn of the event loop; the field's `Enter` goes through `should_submit`. Use what Dioxus 0.7.10 provides
   (`KeyboardData::is_composing`, the composition events); if an event you need does not exist, say so and propose the smallest alternative; do not use a timer.
5. **Busy state (§ 5.6):** field `readonly` + `aria-busy`, Search button `aria-disabled` and inert (not `disabled`). If Part 0 shows the focus is kept anyway, keep this change as a robustness rule and say so.
6. **`F3`/`Shift+F3`** dispatched in `viewer.rs`: results present → if the panel is closed, open it (focus goes to the field by the panel's own mount), then step; no results → nothing (and the key is not consumed).
7. **Moving.** The scroll via the mounted element, instant, as slice 1; focus stays where it was; the status line (the existing `role=status` region) shows "Match N of M — page P" and the end messages (new `MessageKey`s, **en and ja** — list all new texts in the report; follow the existing wording).
8. **The current match is drawn** with a second class on its overlays in the grid and in the zoom view (RFC § 5.3): stronger fill, a **2 px outline in the text colour**, `@media (forced-colors: active)` uses `Highlight`; the width is a first value (RFC § 8), do not tune.
9. **Docs:** `docs/src/new-users/search.md` (the new ways, the wrap, the view now moves when you search, `Enter` steps for an unchanged query), `docs/src/intermediate/shortcuts.md` (rows, mirrored by the test), `release-qa.md` (every key; the **IME lines of RFC § 5.5 as the owner's check**; `F3` on Windows), CHANGELOG `[Unreleased]`: **Added** (next/previous, current match, position) and **Changed** (a search now scrolls to the first match not behind you; `Enter` on an unchanged query steps). **Do not claim input-method safety** anywhere.
10. **Tests:** render tests (the current class on exactly one match; status texts en/ja, plurals); a guard that neither the field nor the Search button uses `disabled` for the busy state, and that the field's `Enter` path calls `should_submit` (in the style of `own_scroll_keys` / `tile_keys`); the resolver rows. Each shown failing once. Standard checks and CI as in A.

## Part C — verify the CI-green build on the real web view (Broadway, silent stack; no commit)

`app-doc` on `text-100.pdf` (pages contain searchable text; state the word you use and its match counts per page from the engine tests or from the first result) and `text-1000.pdf` for the last row. Keys by `bw-keys.py`, each once.

| # | State | Action | Expected |
|---|---|---|---|
| 1 | panel open, field focused (click first, as in Part D of 2b), word typed | `Enter` | the result is shown; the view moved to the first match not above the view (here: the top), status "Match 1 of M — page P"; **the field still has focus** (AT-SPI) |
| 2 | | `Enter` ×(M−1), each once | the status counts 2…M; the page changes as the counts say; focus stays in the field |
| 3 | at the last match | `Enter` | wraps to match 1; the status carries the end message |
| 4 | | `Shift+Enter` | backwards from 1 to the last, with the other end message; then `Shift+Enter` once more: M−1 |
| 5 | scroll the grid with the slice 1 keys until the first matches are **above** the view (use a word with matches on pages 1, 2 and 60), click the field, edit the word to the second word, `Enter` | the view goes to the first match **not above** the view, not back to page 1; the status number is that match's position |
| 6 | a match fully visible | `Enter` | the grid does not scroll (offset equal before and after) |
| 7 | grid focus on a tile (RFC 042) | `F3`, `Shift+F3` | steps; the tile keeps focus; the status line updates (panel open) |
| 8 | `Escape` closes the panel (results kept) | `F3` | the panel re-opens with the focus in the field; the status shows the step |
| 9 | zen on | `F3` | nothing happens (offset and status unchanged); leaving zen shows the panel as it was |
| 10 | Search button focused (AT-SPI), results present | `Space` | a **new** search (status resets to match 1 from the view), not a step |
| 11 | field focused, `←`/`Home`/`End` | | the caret moves; no step; no scroll (as in RFC 042 row 16) |
| 12 | Orca running in the stack | rows 1–4 and 8 | the speech log lines after each move; quote them (the status once per move; what happens on a repeated identical text: report, do not work around) |
| 13 | a page with matches but no highlight rectangles (build a fixture with an odd page box if none exists, say how) | `Enter` to reach it | counted in the position, the view goes to its tile, no error |
| 14 | `text-1000.pdf`, a word with matches far apart | `Enter` through five matches | each lands in view; the last tile rendered (image present) within the polling deadline |
| 15 | Japanese UI | row 1 status | the ja text |
| 16 | the closing check of Part 0 on the **new** build | | the field keeps focus (row 1 already shows it; state the Part 0 comparison) |

Anything unexpected is a finding: give numbers and the raw reads, retune nothing.

**What cannot be done here (say so in the report):** the Japanese conversion with a real input method; `F3` on Windows/WebView2; a held `Enter`. These are the owner's checks (RFC § 7.5).

## Report

`.git-exclude/review-request/050-search-nav/README.md`: Part 0 (the two focus reads and the conclusion); A (commit, CI run, test counts, failing-once table); B (commit, CI run, all new texts en/ja, the Dioxus composition API you used or the gap, failing-once table,
what you did not do); C (the table with measured values and pass/fail, raw reads next to the report, binary sha256, machine load, silence numbers and owner-state line per run, anomalies). End with one line: what only the owner's hands can decide.
Close: scratch removed, `.git-exclude/tmp/` back to its entries, nothing installed, no tag or release action.
