---
project: PDF Tile Viewer
document_family: 2.2.0 RFCs
language: English
date: 2026-12-29
status: Accepted 2026-12-29 (owner: "Accepted." — decisions D1–D4 as recommended; philosophy check in § 9a) — 2.2.0 item B2
baseline: PDF Tile Viewer 2.1.1 plus the unreleased 2.2.0 work
priority: 2.2.0 Tier B item B2
depends_on: RFC 006, RFC 007, RFC 008, RFC 042 (focus stays in view), RFC 040
---

# RFC 041 — Auto columns follow the space the page grid has

## 1. Summary
"Auto" pages-per-row picks the number of columns once, when a document opens or the scale changes, from the **window's** width. After that it never changes: maximise the window and the tiles stay in the few columns they had; narrow it and tiles run out of view; open the outline panel (it takes 14–22 rem from the grid) and the columns do not make room. The documentation says so ("does not re-flow while you resize the window yet"). This RFC makes Auto mean what its name says: **as many columns as fit in the width the page grid has now**, re-flowing when that width changes, without jumping, without work per pixel, and without writing the settings file on every resize.
(There was no file for RFC 041 until now; the plan item and two RFCs refer to the number.)

## 2. What the code does today (read 2026-12-29)
- `viewer.rs`: `viewport_width` / `viewport_height` are signals started at 1200 × 800; `persistence::use_viewport_measurement` reads `window.innerWidth` and `window.innerHeight` **once** (an effect with no input), so they never change afterwards.
- `domain::layout::auto_pages_per_row`: `floor((available + gap) / (tile_w + gap))`, `available = viewport_width − 2·padding`, clamped to 1…16 (`MAX_AUTO_PAGES_PER_ROW`), the width of the **first page** is representative.
- `compute_layout` is pure and takes the viewport width in its input; the layout memo is rebuilt when `viewport_width`, `scale`, `mode` or the page-number setting change.
- **A second use of the same signal:** `use_window_size_persistence` saves `viewport_width`/`viewport_height` as the **window size** in the settings file, and `main.rs` starts the window with it. If the signal were simply made live **and** switched to the grid's width, every use of the outline panel would shrink the saved window size and the app would reopen narrower each time. This is the main trap of the change (§ 5.7).
- The outline panel is a flex sibling of the grid (`.viewer-body`, `.outline-panel { width: min(18rem, 48vw) }`): opening it narrows the grid, and nothing changes the columns. (Not yet measured on a stand: first task.)
- Dioxus 0.7 offers `onresize` on an element (a `ResizeObserver` underneath), so the grid area can measure itself; `window.innerWidth` is not needed.

## 3. Goals
1. Auto = "as many columns as fit in the page area's width right now" (one sentence, true at all times, stated in the documentation).
2. A change of that width that does not change the column count changes **nothing** (no layout rebuild, no render request, no scroll).
3. A change that does change it re-flows **once**, after the width has settled, and **keeps what the person is looking at in view** (the focused tile; otherwise the first page of the first visible row).
4. The saved window size stays the window's, and is written rarely.
5. No new control, no new message, no animation, no announcement.

## 4. Non-goals
Fixed mode (unchanged); a different representative page than the first; columns above 16; tile-size changes by window width; animated re-flow (RFC 030's trade-offs); remembering the layout per document.

## 5. Design
### 5.1 One rule, in one place
`auto_pages_per_row` stays the single rule. What changes is what feeds it: the **width of the page area** instead of the window's width at open.

### 5.2 Measure the page area, not the window
The scroll container `main#viewer-scroll` reports its own content width and height through `onresize` (the content box: **without** the vertical scrollbar). These replace `window.innerWidth/innerHeight` as the layout's and the render scheduler's viewport. The starting values stay 1200 × 800 until the first report (as today).

### 5.3 Settling, and no work for an unchanged count
- The reported width goes into a **settled width**: it takes a new value only when the reports have stopped changing for a settle time (**200 ms**, from the measurement of 2026-12-29: one re-flow costs about 30 ms until the first change reaches the page and 100–125 ms (largest 154 ms) until the new tile images have arrived, so the settle time must not be shorter than that; it stays well below the time in which a wait is felt as a delay. Adjusted only after the owner's hands).
- The column count is derived from the settled width in **its own derived value** (a memo of one number). The layout is rebuilt only when that number, the scale, the mode or the page-number setting changes. A resize that leaves the count unchanged therefore causes no layout, no render request and no scroll. (This is a property to be tested, not a hope.)
- While a window is being dragged, the grid shows the layout it had; it re-flows once at the end. No frame-by-frame reflow, no flicker, no per-event rebuild of a 1000-page grid.

### 5.4 Keeping the person's place
When the count changes, the scroll position is recomputed by a **pure function** `anchor_scroll(old_layout, new_layout, old_scroll_y) -> new_scroll_y`: the page that was the first of the first visible row stays the first visible page (its row's new top is the new scroll position, clamped). If a tile has the keyboard focus, the existing RFC 042 rule keeps it in view and wins. Tests: same page after a re-flow from 1 → 4 → 1 columns on a long document; the first and the last page; a one-page document; a short last row.

### 5.5 No loop with the scrollbar
A re-flow can change the document's height and with it whether a vertical scrollbar exists, which changes the content width by the scrollbar's width, which could flip the count back. **Measured 2026-12-29 (WebKitGTK 2.54, the stand):** with overlay scrollbars the width does not depend on a scrollbar at all; with classic scrollbars a vertical bar takes 21 px of the width, and **`scrollbar-gutter: stable` is honoured**: the 21 px are then reserved whether or not a bar is needed, so the content width no longer depends on it. **Decision:** `scrollbar-gutter: stable` on `main#viewer-scroll`; the sweep below is the proof, on the stand now and on WebView2 in the owner's Windows session (Chromium supports the property; unmeasured here). **Acceptance (fixed now):** a sweep of the grid's width in 1 px steps across each column threshold, on a one-page and a 1000-page document, in both directions, changes the count **exactly once per crossing** and never oscillates.

### 5.6 The outline panel and other things that take space
Whatever narrows the page area narrows Auto's width, because the rule is about the area (opening the outline panel may therefore reduce the columns by one or two; closing it gives them back; the first visible page stays, § 5.4). Dialogs and the zoom view are overlays: they do not change the grid's width.

### 5.7 The window size is not the grid size
**Amended 2026-12-29 after the measurement (§ 5.10):** the saved size is **the quantity the next start applies**: the window's own inner size as the window API reports it (logical pixels), not `window.innerWidth/innerHeight` of the web view and never the scroll container's height (the measured defect). It is read separately from the grid's viewport; it is written **once after the window size has stopped changing for 1 s** and only if it differs from what is stored. Opening or closing the outline panel changes the grid, not the window, and writes nothing. Test: a change of the grid width alone never reaches the settings store; a sequence of 100 window-size reports within a second causes at most one write.

### 5.8 Documentation
`docs/src/new-users/features.md` and `tile-grid.md` lose "does not re-flow … yet" and say: *Auto fits as many pages per row as the page area is wide, and re-flows when you resize the window or open the outline; Fixed keeps your number.* QA lines (window drag, maximise, outline open/close, no jump).

### 5.10 What the measurement found (2026-12-29, `.git-exclude/review-request/041-measure-viewport/README.md`; review `.git-exclude/reviewed/041-measure-review-2026-12-29.md`)
1. **The page area is 48 px narrower than the window** (`#viewer-root` has 24 px padding each side): at a 1000 px window the area is 952 px. Today's rule computes from the window's width, so it assumes 48 px more than the grid has; when a row just fits the window it does not fit the area (a horizontal bar). Measuring the area (§ 5.2) removes this.
2. **A defect that exists since 2.0.2 and is fixed by § 5.7, as its own first slice:** the settings file's window size is written from the web view's size, and the **height is overwritten by the scroll container's height at the first scroll** (stand: 700 → 673 at open → **562** after one scroll). The app applies the saved size as the window's **inner** size at the next start, so each session that scrolls can start a smaller window than the last (the stand's menu bar alone costs 27 px per start). Not yet shown by a restart cycle: the first step of the implementation is to **reproduce it** (three start–scroll–quit cycles, report the saved and the applied sizes) before fixing it.
3. **The first measurement can fail** (`window.innerWidth` returned an error at mount in 5 of 8 openings of the instrumented build; the app then keeps its 1200 × 800 defaults, **which it also writes to the settings file before the first measurement**). § 5.7 therefore adds: **nothing is written before a successful measurement**, and the saved size is the quantity the next start applies (the window's own inner size from the window API), so that a restart returns the same size.
4. The grid is not virtualised: a layout change rewrites about 3000 attributes (three per tile) for 1000 pages; layout itself takes 0.05–0.1 ms. The 30 ms to the first change is the web view applying them. This is why an unchanged column count must do **nothing** (§ 5.3), and it is a candidate for a later RFC, not part of this one.

## 6. Alternatives considered
- **Reflow at every resize event:** a layout and a render pass per pixel of a drag; jank, wasted engine work (RFC 049's measurements show what stale renders cost), and writes.
- **CSS grid with `auto-fill` instead of absolute tile positions:** the keyboard model (RFC 042), the row-based retention (RFC 040) and the viewport scheduling (RFC 007) work on computed rows; replacing them is a different, much larger change.
- **Keep it as documented ("not yet"):** honest but the first thing a person does with a new window is maximise it; the app then looks unfinished.
- **Re-flow only when the window is released:** not observable from a web view; a settle time is the portable form of it.
- **Measure `window.innerWidth` live:** simpler, but wrong for the outline panel and mixes the window with the grid (§ 5.7).

## 7. Verification (cheapest level first)
1. **First task, measurement only (before any code of § 5):** on the stand, with `text-1000.pdf` at scale 1.0: how long a rebuild of the layout plus the render re-scheduling takes at 1 / 4 / 16 columns; what the content width of `main#viewer-scroll` is with and without the vertical scrollbar; whether `scrollbar-gutter: stable` is honoured by the stand's WebKitGTK; whether the outline panel's opening changes the grid width today and by how much (the lever of the stand: it narrows the grid without a window manager); and whether the stand can resize the window (Broadway protocol) at all. Output: a table. The settle time of § 5.3 is checked against it.
2. **Unit tests, no GUI:** `anchor_scroll` (§ 5.4); the count memo's equality (an unchanged count does not rebuild: a test with a counter); the settle logic as a pure state machine over (time, report) events; the window-size writer (§ 5.7).
3. **Render/source tests:** `viewer.rs` no longer reads `window.innerWidth` for layout; the persistence reads only the window values; the guard that no layout input is read twice.
4. **Stand:** open `text-1000.pdf`, scroll to a middle page, open and close the outline: the count changes, the same page stays first visible; the sweep of § 5.5 as far as the stand can drive it; `Tab`/arrows after a re-flow still move by the new columns and the focus stays.
5. **Owner (Windows and Linux):** maximise and restore the window, drag its edge, open the outline: the tiles re-flow once when you stop, the page you were looking at stays, no flicker; the window reopens at its size.

## 8. Open points
The settle time (200 ms) has its basis in § 5.3; the persistence quiet time (1 s) is a first value (a burst of resize reports must cause one write, nothing more precise is needed); WebView2's scrollbar behaviour is the owner's check.

## 9. Decisions for the owner
1. **Auto follows the width of the page area, so opening the outline panel can change the number of columns.** Recommended: yes (the rule stays one sentence and true; the alternative leaves tiles under or beside the panel).
2. **Re-flow after the width has settled (first value 150 ms), once, not while you drag.** Recommended: yes.
3. **The first visible page stays in place after a re-flow (the focused tile wins if there is one).** Recommended: yes.
4. **The saved window size is the window's, written once after 1 s of quiet.** Recommended: yes (without it the feature would corrupt the setting).

## 9a. Philosophy check (written before asking)
- *Clean:* one rule, one function feeds it; the window and the grid are separated where they were conflated. *Predictable, never confusing:* Auto always means the same sentence; a re-flow never moves the page you are on; nothing animates, nothing is announced, no new control. *Safe/robust:* an unchanged count does nothing; the settings file is not written per pixel; the scrollbar loop is excluded by a pre-registered sweep. *Honest:* the two time values are first values, marked as such, with the task that checks them; the stand's limits (window resize, WebView2) are named.
- *Two of my own risks:* (1) the window-size trap of § 5.7, found by reading the code, is the kind of side effect that makes "a small change" unsafe; it has its own test. (2) Decision 1 changes what happens when the outline opens, which is a visible behaviour change in 2.2.0 (a minor release, as the documented "not yet" sentence changes); the CHANGELOG states it under *Changed*.

## 10. Acceptance
- [ ] Maximising, restoring and dragging the window re-flow Auto once, after the width settles; Fixed is unchanged.
- [ ] A resize that leaves the count unchanged causes no layout rebuild, render request or scroll (test).
- [ ] After a re-flow the first visible page (or the focused tile) is still in view (tests and stand).
- [ ] The sweep of § 5.5: one change per crossing, no oscillation, with and without a scrollbar.
- [ ] The saved window size is the window's; opening the outline writes nothing; a burst of resize reports writes at most once (tests).
- [ ] The documentation and QA lines say what Auto does now; CHANGELOG *Changed* at release.

## 9b. Answers (owner, 2026-12-29, in chat: "Accepted.")
D1–D4: **yes, as recommended.** Order of work: the measurement task of § 7.1 first (handoff `rfcs/handoffs/release-2.2.0/041-measure-viewport.md`); the architect reads it and writes the numbers and the scrollbar safeguard into § 5.3 / § 5.5 / § 8; then the implementation handoff.
- [ ] A start–scroll–quit cycle repeated three times leaves the saved window size and the opened window's size equal each time (the defect of § 5.10.2 reproduced first, then gone); nothing is written to the settings file before the first successful measurement.
- [ ] `main#viewer-scroll` has `scrollbar-gutter: stable`; the sweep of § 5.5 passes on the stand (and on WebView2 in the owner's session).
