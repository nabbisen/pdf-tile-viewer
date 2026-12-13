---
project: PDF Tile Viewer
document_family: 2.2.0 candidate RFCs
language: English
date: 2026-12-14
status: Accepted 2026-12-14 (owner: "Accepted as recommended.") — 2.2.0 item A1; slice 1 handed out
baseline: PDF Tile Viewer 2.1.1
priority: 2.2.0 committed item A1
depends_on: RFC 033, RFC 037, RFC 044
---

# RFC 042 — The page grid works by keyboard

## 1. Summary

Today a person who cannot use a mouse cannot open a page, and cannot even scroll the grid. This RFC makes the grid fully operable by
keyboard and readable by a screen reader, in **two slices**: first scrolling (small), then page-by-page focus (the larger design).

## 2. What is wrong, checked in the code (2.1.1)

- `PageUp`, `PageDown`, `Home`, `End`, `←`, `→`, `↑`, `↓` do nothing in the viewer. The key resolver (`crates/domain/src/shortcuts.rs`)
  handles them **only in the zoom layer**; in the base layer they resolve to nothing. Focus sits on `#viewer-root`, which is not the
  scrolling element (`main#viewer-scroll` is its child), so the web view's own keyboard scrolling has nothing to scroll. The owner
  could not scroll with the keyboard (Windows check, 2026-12-12).
- A page tile is a `div` with `onclick` only (`tile_grid.rs`): no `tabindex`, no role, no key handler. **Opening the zoom view, and so
  text selection and links, is impossible without a pointer.**
- The only focusable things in the viewer are the toolbar, the search and outline panels, and the zoom overlay.
- Screen reader: each tile has an `img` with the alt text "Page N". Nothing says that it can be activated, nor how many matches it holds
  (the match badge has its own `aria-label`, but is not part of the tile's name).

## 3. Goals

1. Every page can be reached and opened without a pointer; the focus always shows where it is.
2. Scrolling keys behave as people expect (`PageUp`/`PageDown`, `Home`/`End`, arrows).
3. A screen reader says what a tile is, which page, how many pages, and, if a search is active, how many matches.
4. No existing key changes meaning; the layers of RFC 033 stay intact (one `Escape`, one layer; Escape never leaves the document).
5. The same behaviour on Linux, Windows and macOS (no reliance on a web view's own scrolling keys).

## 4. Non-goals

Search next/previous (RFC 050, built on this one); changing the layout or the Auto-columns rule (RFC 041); text selection by keyboard;
virtualising the tile DOM.

## 5. Design

### 5.1 Slice 1 — scrolling keys (resolver actions, no focus change)

New base-layer actions in the **one resolver** (`domain::shortcuts`), in the same pure style, tested without a GUI:

| Key (base, outline and search layers; focus not in a text field) | Action |
|---|---|
| `PageDown` / `PageUp` | scroll by one viewport height minus a 10 % overlap |
| `Home` / `End` | scroll to the first / last row |
| `↓` / `↑` | scroll by a fixed 80 px step (not by a row: a row of tall tiles would make the view jump) |
| `←` / `→` | scroll sideways by 80 px (only has an effect when the grid is wider than the window) |

The app scrolls `#viewer-scroll` through Dioxus' mounted-element API (`scroll_to`), not by `eval`. The key is **consumed**
(`prevent_default`) whenever the resolver returns an action for it (so the web view never scrolls a second time), also at the ends of the grid. Nothing changes when a text field has focus, in the zoom layer (where the same keys
already change the page) or under a dialog. In the zoom view nothing changes.
*Why our own scrolling and not "make the scroller focusable and let the web view do it":* focus on the toolbar, the viewer root or after a
panel closes would still scroll nothing, and the three web views (WebKitGTK, WebView2, WKWebView) differ in keyboard scrolling. One
resolver, one behaviour. (A spike can still compare; § 8.)

### 5.2 Slice 2 — one tab stop, page-by-page focus (roving)

- The grid container gets `role="group"`, an accessible name ("Pages", localised) and holds the **single tab stop** of the grid
  (roving `tabindex`: `0` on the current tile, `-1` on the others). `Tab` from the toolbar lands on the current tile; `Tab` again leaves
  the grid. The current tile is the last focused one, else the first tile in view.
- Each tile is a native-style **button** (`role="button"`, `tabindex`, `aria-label` "Page 12 of 100"; with a search active:
  "Page 12 of 100, 3 matches"). `Enter` and `Space` open the zoom view (as a click does). Names are in both languages (RFC 017, RFC 037).
- Keys while a **tile has focus** (they replace slice 1's scrolling for these keys, because focus moves and the page scrolls to follow):

| Key | Focus moves to |
|---|---|
| `←` / `→` | previous / next page |
| `↑` / `↓` | the page one row up / down (same column; the nearest if the last row is shorter) |
| `PageUp` / `PageDown` | the page one screenful of rows up / down |
| `Home` / `End` | first / last page |
| `Enter` / `Space` | open the zoom view |

The newly focused tile is scrolled into view without animation (`scrollIntoView({block:'nearest'})`), and its image request is already
covered by the render scheduler's margin.
- **Visible-anchor rule.** After mouse-wheel scrolling the focused tile may be far out of view. The next arrow key then moves from the
  first tile in view, not from the old one, so the view does not jump back.
- **Pure core:** `grid_move(key, current, columns, page_count, rows_per_screen) -> Option<PageIndex>` in `domain` (the layout already
  knows the rows). The app only focuses the element and scrolls.
- **Layers.** Focus return from the zoom view goes to **the tile it was opened from** (RFC 033 § 5.5 says "the viewer"; this refines it).
  Zen mode keeps the grid; the toolbar is absent. `Escape` while a tile has focus behaves as today (closes the top layer, otherwise
  nothing): it does not leave the grid and does not move focus.
- **Auto columns.** When the column count changes (scale, window), the focused tile keeps focus and stays in view.

### 5.3 What changes for the user

`docs/src/intermediate/shortcuts.md` gets the two tables; `release-qa.md` gets keyboard-only lines (§ 7). The CHANGELOG says "Added".
Minor release (new documented behaviour).

## 6. Alternatives considered

- *Make the scroller focusable and rely on native keys*: rejected in 5.1.
- *Full ARIA `grid` (rows and cells)*: the tiles are absolutely positioned, not in row elements; a real `grid` role needs a DOM
  reshaped around rows, which also matters for virtualisation later. A labelled group of buttons says the same to a screen-reader user
  with far less risk. Revisit with the F14 DOM work.
- *Arrow keys always move focus, with no scrolling mode*: then a person with focus on the toolbar could still not scroll. Slice 1 keeps
  scrolling independent of tile focus.

## 7. Verification (cheapest level first, Test Optimization Rules)

1. **Unit tests, no GUI:** the resolver matrix (new keys × layers × text-field focus); `grid_move` over rows, short last row, one
   column, one page, first/last; a test that no key resolves under a dialog.
2. **Render tests (headless):** each tile has role, name, `tabindex` exactly one `0`; names in `en` and `ja`; plural of matches.
3. **Real window, keyboard only (owner and dev team):** a script of keys: open a document, `PageDown` to the last page, `Home`, `Tab`
   to the grid, arrows, `Enter` opens the zoom view, `Escape` returns focus to that tile. Windows (the owner's VM) and Linux.
4. **Orca** (the silent tool, `.git-exclude/tools/orca-silent/`): what is spoken when a tile gets focus. Keys cannot be injected on
   Broadway: the focus changes are driven by AT-SPI; whether key injection works is the spike of § 8.
5. **Release QA** lines for each key.

## 8. Open points

- Spike (dev team, half a day): can AT-SPI synthesise key events into Broadway for the silent tool; if not, the key checks need the
  owner's display and "go".
- Spike: compare the native-scroll alternative of 5.1 on one platform, only to confirm the decision; no code kept.
- The right step size (80 px, 10 % overlap) is a first value; adjust after the owner's hands-on check, not from theory.

## 9. Decisions for the owner

1. **Two slices in one release:** scrolling first, then tile focus, both shipped in 2.2.0. Recommended: yes. (Scrolling alone could ship
   sooner, but it is new documented behaviour, so it would still be a minor release by our rule: not recommended.)
2. **Roving single tab stop** (5.2) rather than every tile being a tab stop (1000 pages would be 1000 `Tab` presses)? Recommended: yes.
3. **Own scrolling** in the resolver (5.1), accepting that the step sizes are ours? Recommended: yes.

## 9a. Answers (owner, 2026-12-14, in chat: "Accepted as recommended.")

1. Two slices in one release: **yes**. 2. One roving tab stop: **yes**. 3. Own scrolling in the resolver: **yes**.

## 10. Acceptance

- [ ] A person can open a PDF, reach every page, open it, close it and return to the same page with the keyboard alone.
- [ ] Every new key is in the shortcuts table, `release-qa.md`, and tested; no key of the zoom view, the dialogs or the text fields changed.
- [ ] Screen reader: a tile is announced with page number, count and matches (silent Orca log or the owner's check).
- [ ] The Windows check by the owner passes without a mouse.
