# RFC 042 — slice 2: page-by-page focus in the grid (with the stand merge and the verification)

Governing RFC: `rfcs/accepted/042-grid-keyboard-navigation.md` § 3, § 5.2, § 7 (accepted by the owner 2026-12-14). This handoff makes § 5.2 concrete;
it must not redefine it. A case the RFC did not foresee: stop and write the question into the report.
Slice 1 (`6363d49`, scrolling keys) is done and verified; this slice builds on it and **must not change** any slice 1 behaviour for focus
that is not on a tile.

Working model: directly on `main`, one actor at a time, `main` green. Forbidden on `origin`: tags, *Prepare release*, `release.yml`,
`msix-store.yml`, Release or Store actions. No new dependency, no install (compiling a scratch shim is not installing). Files stay inside
the project; scratch only in `.git-exclude/tmp/<new folder>` (removed at the end; record the entries first). **No window on the owner's
display** (Broadway only). Each key sent once, every wait polls with a deadline, the first anomaly is the diagnosis. A command refused by the
permission check: stop and report it.

Order: **A** (the tool) → **B** (the code, one commit, CI green) → **C** (verify that build). Do not start C before B's CI is green.

## Part A — fold the stand into the tool (no repository commit; `.git-exclude/tools/orca-silent/` only)

From your scratch copies (`orca-silent.scratch.diff`, `inner.scratch.diff`, `ptvdpi.c`, the driver): make them part of the accepted tool,
as one mode (`app-doc` or an option of `app`; your choice, stated), so that a later run needs no hand work:
1. the DPI shim (compiled into the run's work folder, loaded with `GTK_MODULES`; the README says why: Broadway reports -1);
2. the portal set-up and the **document-opening procedure** (AT-SPI press *Open PDF…*, set the location, read it back, Return through
   `bw-keys.py`);
3. the private service directory without the owner's installed applications (Nextcloud and anything else that is not a system service the
   stack needs);
4. the focus click (`click@X,Y` from the `main` landmark) and the scroll-position reader (`scroll.py`), as helpers with a one-paragraph README.
Verify with one run on a real document: opens, `Page_Down` moves, silent (mine 0, barriers hold), owner state equal. The toy mode must
keep working (`TOY_KEYS=1`). README updated; limits section honest.

## Part B — the code (one commit)

**Behaviour (RFC § 5.2, concrete):**
1. **Tiles become buttons.** Each page tile (`tile_grid.rs`) gets `role="button"`, `aria-label` = "Page N of M" and, when a search is
   active and the page has matches, "Page N of M, K matches" (use the existing plural keys for matches; add message keys for the label in
   **en and ja** and follow the wording already used in `ja`; list the two new texts in the report so I can check them). Keep the inner `img`
   alt as it is (the button's name wins; children of a button are not read separately). The match badge keeps its own `aria-label`.
2. **Roving tab stop.** Exactly one tile has `tabindex="0"`, the others `-1`. The "current" tile is the one that last had focus (a `focused_page`
   signal in the viewer, set from the tile's `onfocus`, so a **click** on a tile also makes it current); before any focus it is the first
   tile that is in view (use the domain function of item 5), else page 1. A signal read inside the 1000-tile grid re-renders the grid on every
   change: **measure** it (key sent → focused element changed, on `text-1000.pdf`) and report the number. If it is clearly slow, say so and
   propose the alternative (the tab stop set by a tiny script on the DOM); do not choose silently.
3. **The grid container** (`div.tile-grid-canvas`) gets `role="group"` and an accessible name "Pages" (en/ja).
4. **Keys while a tile has focus** (the tile's `onkeydown`, which `stop_propagation`s and `prevent_default`s **only** the keys it handles; all
   other keys bubble to the viewer as today — `Z`, `+`, `-`, `0`, `Escape`, `Tab`):

| Key | Result |
|---|---|
| `←` / `→` | previous / next page (no wrap; at the ends nothing moves, the key is still consumed) |
| `↑` / `↓` | the page one row up / down in the **same column**; if the last row is shorter, its last tile; at the first / last row nothing moves |
| `PageUp` / `PageDown` | the page in the same column about one viewport up / down: the row whose top is nearest to `current row top ± 0.9 × viewport height` (same overlap constant as slice 1, `PAGE_OVERLAP`), at least one row, clamped |
| `Home` / `End` | first / last page |
| `Enter` / `Space` | open the zoom view for this page (as a click does); `Space` must not scroll |

   Moving focus: focus the new tile **without** the browser's own scroll (`focus({preventScroll:true})`), then
   `scrollIntoView({block:'nearest', inline:'nearest', behavior:'instant'})`. A small function next to `modal::focus_by_id`.
5. **Pure core in `domain`** (no GUI, fully tested): `grid_move(rows_of_tiles, key, current, viewport_h, ...) -> Option<PageIndex>` and
   `first_visible_page(layout, scroll_y, viewport_h) -> PageIndex`. Use the layout's `rows` (`tile_indices`, `y_px`, `height_px`); the
   column of a tile is its position in its row. Add `GridKey`/a mapping from `KeyDescriptor` so the tile and the tests share one definition
   of which keys the grid handles. `Enter` and `Space` are not in `KeyDescriptor`: add them only if the mapping needs them and say so.
6. **Visible-anchor rule.** If the current tile is **entirely out of view** (after wheel scrolling, or after slice 1's keys), the next arrow key
   acts as if the focus were on the first tile in view, so the view does not jump back. (The key then moves from that tile.)
7. **Focus return.** Opening the zoom view from a tile (Enter, Space or click) and closing it returns focus to **that tile** (the existing
   modal opener mechanism should do it if the click focuses the tile; verify, and if a click does not focus a `tabindex=-1` element on a web
   view, say so). Closing the search or outline panel keeps its current rule (focus to its toolbar button).
8. **Focus ring.** A tile with keyboard focus shows the same visible ring as other focusable controls (reuse the existing `:focus-visible`
   style; check it in the high-contrast/forced-colours rule the CSS already has; say what you found).
9. **Auto columns / scale changes.** The focused tile keeps focus when the layout changes (`+`, `-`, `0`, window size) and is brought into view
   (`block:'nearest'`); if it is not, report it (do not tune).
10. **Docs:** `docs/src/intermediate/shortcuts.md` ("Page grid" table: Tab, arrows, Page keys, Home/End, Enter/Space), the accessibility page
    of the user guide if there is one (what a screen reader says), `docs/src/contributors/release-qa.md` (one line per key and for Tab in/out
    and focus return), CHANGELOG `## [Unreleased]` → **Added** (a second, plain paragraph).

**Tests (cheapest level first):**
- `grid_move` matrix: one column, many columns, short last row, one page, first/last row and column, PageUp/PageDown with different viewport
  heights (at least one row), Home/End, a property-style loop (never out of range, never the same tile except at an edge, `Left` then `Right` returns).
- `first_visible_page`: top, middle, bottom, a gap between rows, empty layout is not reachable (say how it is excluded).
- The key mapping (`GridKey`): exactly the keys of the table; Ctrl/Alt/Meta variants are not ours.
- A render test of `TileGrid` in the style of the existing `tile_grid/tests.rs`: exactly one tile has `tabindex="0"`; role and label text in `en`
  and `ja`; match count in the label; the group's name.
- A guard test, in the style of `own_scroll_keys`, that the tile's key handler exists and stops only grid keys (a fake non-grid key bubbles).
- **Show each new test failing once for its own reason** (temporary edit, restored byte for byte).
- Standard checks: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `PTV_REQUIRE_NODE=1 cargo test --workspace`, all
  `ci/*-self-test.sh`; one commit; `git push origin main`; wait for CI green on all jobs.

## Part C — verify the build on the real web view (Broadway, silent stack; no commit)

Use the Part A tool on `text-100.pdf` (and `text-1000.pdf` for row 12). Build the pushed commit with `fixtures.sh add-build`. Each row: key sent
once, the AT-SPI focus (name, role, states) read after it; the tile's position read as in the slice 1 check.

| # | State | Key | Expected |
|---|---|---|---|
| 1 | document just opened, the viewer focused by one click on the empty grid | `Tab` ×1 (from the viewer root) | exactly one tile has focus; it is a button named "Page 1 of 100" (or the first tile in view); a second `Tab` leaves the grid (to the next control or out), never into a second tile |
| 2 | tile 1 focused, columns known from the layout | `→`, `←`, `↓`, `↑` | page 2, 1, then one row down (same column), back |
| 3 | | `End`, `Home` | page 100, page 1; the view scrolls to show them (tile fully visible or at least `nearest`) |
| 4 | tile focused, scale such that the last row is short (state the column count) | `↓` from the column beyond the short row | lands on the last tile |
| 5 | | `PageDown`, `PageUp` | the tile about 0.9 viewport lower / back; state the measured row difference against the prediction |
| 6 | focus on a tile; the grid scrolled with the mouse wheel-equivalent (a `Page_Down` of slice 1 from the viewer root is **not** this: use scroll via the AT-SPI scroll action or the slice 1 key from a non-tile focus) so the tile is out of view | `↓` | focus goes to a tile **near the current view**, not back to the old tile |
| 7 | tile focused | `Enter` | the zoom view opens on that page |
| 8 | zoom view open | `Escape` | zoom closes; focus is on **that tile** (AT-SPI focused element) |
| 9 | tile focused | `Space` | zoom opens; the grid did not scroll |
| 10 | tile focused | `z`, `+`, `0` | zen toggles / scale changes as before; the tile keeps focus (or, after zen, the focus rule that already exists; report which) |
| 11 | tile focused | `Escape` with nothing open | nothing happens; focus stays |
| 12 | `text-1000.pdf`, tile focused | `End`, `Home`, then 20 × `↓` as 20 separate sends | time per key (send → focus changed) median and max; the report's number for the re-render question (Part B item 2) |
| 13 | search for a word that matches on some pages (type via AT-SPI text write, press the Search button), then focus a matching tile | (no key) read the tile's name | "Page N of 100, K matches" in the AT-SPI name |
| 14 | tile focused, Japanese UI (set via Settings as in earlier runs) | read the name | the Japanese label |
| 15 | **Orca** running in the stack, tile focus moved with `→` | the speech log | what Orca says for a tile (name, role); the group's name on entering the grid; quote the lines |
| 16 | search panel open, focus in its text field | `←`, `→`, `Home`, `End` | the cursor moves in the field; no tile focus change; the grid does not scroll |

Anything unexpected in a row is a finding: give the numbers, do not retune.

**Part C2 — the lost character (controlled, fresh app per experiment; slice 1 verification row 8):** in the search field (focus set by
AT-SPI and read back as focused), (a) send `a` and `b` as two separate `bw-keys` calls one second apart; (b) after waiting 3 seconds past the
focus, send `a`, `b` in one call. Read the entry text after each. Report the three outcomes plainly (`ab`, `b`, other). If (b) loses a character
too, the app is suspect: stop there and report; do not look for the cause.

## Report

`.git-exclude/review-request/042-slice-2/README.md`: Part A (what is in the tool, the verification run), Part B (commit, CI run, test counts,
the failing-once table, the two label texts in en and ja, the re-render measurement and your recommendation, the focus ring finding, what you did
not do), Part C (the table with measured values and pass/fail per row, the C2 outcomes, the raw reads next to the report, the binary's sha256,
machine load, anomalies). End with one line: what only the owner's hands can decide (Windows hands-on without a mouse, Orca's voice). Close:
scratch removed, `.git-exclude/tmp/` back to its entries, nothing installed, no tag or release action.
