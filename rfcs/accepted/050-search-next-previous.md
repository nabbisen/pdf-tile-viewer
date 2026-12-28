---
project: PDF Tile Viewer
document_family: 2.2.0 candidate RFCs
language: English
date: 2026-12-19
status: Accepted 2026-12-19 (owner: "Accepted as recommended", then re-read against the design philosophy: three refinements, § 9a) — 2.2.0 item A2
baseline: PDF Tile Viewer 2.1.1 plus RFC 042 (unreleased)
priority: 2.2.0 committed item A2
depends_on: RFC 010, RFC 011, RFC 033, RFC 037, RFC 042
---

# RFC 050 — Search takes you to each match

## 1. Summary

A search today ends in a **list**: page markers, a count, a compact page list. Nothing takes you to a match. This RFC adds a **current match**:
next and previous (buttons, `Enter`/`Shift+Enter` in the field, `F3`/`Shift+F3`), the status "Match 3 of 12, page 5" shown and spoken, the
current match drawn differently from the others, and the grid scrolled so that the match is visible. It also fixes two things that would
make that unusable by keyboard: the field and the Search button lose focus while a search runs, and `Enter` during Japanese text
conversion may start a search.

## 2. What the code does today (2.1.1), checked

- A search is **one** engine command over all pages; it returns, in page order, a per-page count (`PageSearchSummary`) and highlight rectangles
  (`PageHighlightSet`, each `TextHighlight { match_index, page_rects }`). `match_index` counts **every** match on the page; a match whose
  rectangles cannot be converted keeps its count but has no entry (`search.rs`: "only its overlay is lost"). So a global, ordered list of
  matches exists already and does not depend on highlights: (page, index within the page).
- The panel shows "N matches found / P pages" and the page list. There is no current match and no key or button to move.
- `Enter` in the field runs the search every time, even for an unchanged query (it repeats the whole engine run).
- While a search runs, the field and the Search button are `disabled`. A disabled element **drops keyboard focus** in a web view. After the
  search the focus is on the page body, so a second `Enter` does nothing. (Reasoned from how web views treat `disabled`; the real-window
  check in § 7 proves it.)
- The field handler (`editable_field_keys`) takes `Enter` with no look at an input method. With Japanese conversion, `Enter` confirms the
  conversion; it must not search. The code never checks (`is_composing` is not used anywhere). **Not tried on a real input method.**
- Highlights are one style (`.highlight-overlay`, yellow, 38 % opaque) in the grid and in the zoom view.
- Keys with Ctrl, Alt or Meta are not ours (RFC 033); there is no `F3` today.

## 3. Goals

1. From a finished search, a person reaches every match in order, forward and backward, by keyboard or by pointer, and always knows which one
   is current ("3 of 12") without looking: it is spoken.
2. The current match is visible: scrolled into view, and drawn so that it is told apart from the others **without relying on colour alone**.
3. The behaviour at the ends is stated and the same everywhere.
4. A match that cannot be highlighted is still counted, still reachable, and the person is taken to its page.
5. Japanese (and any other composed) input never starts or advances a search by confirming a conversion.
6. Nothing changes for people who never press next: the existing summary, markers and page list stay.

## 4. Non-goals

Case-sensitive and whole-word options (issue #63; the query type already has the two flags, the panel does not offer them: separate item, now RFC 053);
progress and cancel of the search (RFC 049; this RFC must work with the model of today and not block it); results list/sidebar;
"replace"; search across several documents; selecting the matched text for copy.

## 5. Design

### 5.1 The model (pure, in `domain`)

- `MatchRef { page: PageIndex, index: usize }`: the `index`-th match on that page, counted as the engine counts (all matches).
- Order: by page, then by index. Position number ("3 of 12") = matches on earlier pages + `index` + 1; total = `total_matches`.
- `SearchState::Results` gets `current: Option<MatchRef>`. A new search starts with `None`.
- Pure functions (no GUI, all tested): `match_step(results, current, Direction) -> (MatchRef, Wrapped)`, `match_position(results, m) -> (number, total)`,
  `first_match_from(results, page) -> MatchRef` (§ 5.4). Invalid input (empty results, a `current` that is not in the results): defined, no panic.

### 5.2 Ways to move

| Where | Next | Previous |
|---|---|---|
| Search field | `Enter` | `Shift+Enter` |
| Anywhere in the viewer where the page grid shortcuts work (not in a text field other than the search field, not in the zoom view or a dialog) | `F3` | `Shift+F3` |
| Panel buttons "Previous match" / "Next match", enabled only when there are results | click, `Enter`, `Space` | |

- **`Enter` in the field** with an **unchanged** query (same trimmed text as the finished search, results present) means **next**; with a changed or no
  query it **runs a search** (as today) and then goes to the first match (§ 5.4). So a person can type, press `Enter`, `Enter`, `Enter` and
  walk through the document.
- **Why `F3` and not a letter such as `n`:** single letters are taken by screen readers in browse mode (Orca reported "Browse mode" on the first
  `Tab` into the page in our own runs); the existing `Z` and `0` have the same weakness, which is a separate question. `F3`/`Shift+F3` is the
  usual find-next of Windows and Linux. On a Mac laptop `F3` needs the Fn key, so the **buttons and `Enter`** are the Mac way; `Cmd+G` is not
  ours (Meta keys stay the system's, RFC 033).
- The resolver gets `ShortcutAction::SearchNext`/`SearchPrevious` and `KeyDescriptor::F3` with the Shift flag (the descriptor carries
  Shift only for these keys); in the zoom and dialog layers they resolve to nothing, as the scroll keys do.
- **The Search button always runs a new search** (§ 5.4); it never means "next". `Shift+Enter` with a **changed** query also just runs the search (Shift only
  means "backward" when there is a finished search to step through). Two ways to submit, each with one meaning, stated in the user guide.
- **`F3` with the panel closed** (results exist, the person closed the panel with `Escape`): it **re-opens the panel** (focus goes to the field, as when the
  panel is opened by its button) and then steps, so the status line, which is where the position is shown and spoken, is always perceivable. In **zen mode** the
  panel does not exist (RFC 033); `F3` does nothing there, as every other panel shortcut. Documented. (Refinement 2, § 9a.)
- Field and buttons stay **focusable while a search runs** (§ 5.6).

### 5.3 What the person sees and hears

- **Status line** (the existing polite live region; **each move re-creates its paragraph** — the node is keyed by a move counter — because the web view emits an accessibility event when a node appears, and none when the text of an existing node is
  replaced; measured in the follow-up report, Part 3. With a repeated identical text, a re-created node is the only way a second announcement can happen): before any move, the summary of today ("12 matches found / 4 pages"); after a move,
  "Match 3 of 12 — page 5" (ja: "12 件中 3 件目 — ページ 5"). Each move replaces the text, so a screen reader speaks it once per move.
- **One announcement per action** (added 2026-12-19, after the status events were measured): a new search used to raise up to three announcements in a row (`Searching…`, the summary, the position), which a polite live region queues and reads one after another. Now: `Searching…`
  is written quietly (in place, never as a new node); the end of a search that **has results** announces nothing itself, because the move to the first match that always follows announces the position; the end of a search **without** results, a too-short query and a failure announce their message; each step announces once.
  The paragraph exists from the moment the panel opens (empty), so that its first text does not create a node by itself.
- **At the ends** (§ 9, decision 1): the message becomes "Match 1 of 12 — page 1. Reached the end, continued from the start." (backward: "...the start,
  continued from the end"), spoken the same way, shown for as long as the status stays that way (it is replaced by the next move).
- **The current match** is drawn with a second class: stronger fill, a **2 px outline in the text colour** and a small marker, so that it is not told apart by
  yellow versus orange alone (WCAG 1.4.1). In forced-colours mode the outline uses `Highlight`. The same class is used in the zoom view for the page
  it shows, if that page holds the current match (so what was seen in the grid is seen when it is opened).
- **The page** that holds the current match keeps its markers and badge. The tile's accessible name (RFC 042) gets no change: the status line is
  the announcement; a second spoken message on focus would be noise.

### 5.4 Where a move goes

- **A new search** (button or `Enter` with a changed query) selects the **first match, in document order, that is not entirely above the top of the view**
  (its rectangle's bottom edge is at or below the view's top edge; a match without a rectangle uses its tile's rectangle), and if every match is above the view,
  the first match of the document (wrap, with the end message). Reason: a person reading page 500 of 1000 wants the next match they have not scrolled past, not page 3.
  *Why not "the first page in view":* `first_visible_page` counts a row of which one pixel is visible; a person reading page 11 would be sent **back** to a match on page 10.
  A match-level rule has no such sliver. (Refinement 1, § 9a.)
  **Previous without a current match:** the match just before the one a new search would select (wrap to the last match, with the end message, if that is the first).
- **The scroll** (pure function in `domain`, like `scroll_target`): the match's rectangle, in grid coordinates (tile position + the highlight rectangle
  in image space, both already known), is brought into view: if it is already fully visible, **no scroll**; otherwise it is centred vertically,
  clamped to the ends. If the match has no rectangle (§ 2), the **tile** is brought into view by the same centring rule (as built; `nearest` was the first wording). Instant, never animated (long jumps; reduced
  motion; the same as the keys of RFC 042).
- **Focus does not move.** In the field it stays in the field (that is what makes `Enter, Enter, Enter` possible); after `F3` it stays where it was.
  Only the status line and the highlight change. (A person who wants to open the page presses `Escape` or `Tab` into the grid, as before.)
- A match on a page whose tile is not yet rendered: the existing render scheduler follows the scroll (verified for the end of a 1000-page document in RFC 042).

### 5.5 Japanese and other composed input

Keys that belong to an input method must reach none of our handlers: not `Enter` (it would search or step), and not `Escape` (it would close the panel instead of cancelling the conversion).

**Amended 2026-12-19, after measurement.** The first design (ignore `Enter` that arrives "in the same turn" as a `compositionend`: a flag cleared by a `spawn`ed task) was measured on the real web view
by dispatching the two events from the page in one JavaScript task: the task clears the flag 0.03–0.06 ms after `compositionend`, the `Enter` arrives 0.14–0.38 ms after it: **the guard is gone when the key arrives**
(report `.git-exclude/review-request/050-follow-ups/README.md`, Part 1). A guard that depends on how fast two events cross the IPC boundary is not a guard. It is removed.

**The design now is stateless: a property of the key event itself, no flag between events.**
- A `keydown` that the input method has handled has `isComposing === true` (Chromium, WebView2) **or** `keyCode === 229` (the "process key" code; this is how WebKit marks the confirming `Enter`, which it delivers
  after `compositionend` with `isComposing` already false). The guard is: such a `keydown` is **not delivered to the app**.
- Dioxus' `KeyboardData` has `is_composing()` but no key code, so the part that needs `keyCode` is a small **capture-phase listener** installed on the search field when it is mounted
  (`keydown` with `keyCode === 229` → `stopPropagation()`, so Dioxus' root listener never sees it). The script is a constant in the app, tested under `node` like the focus script. The Rust side keeps
  `is_composing()` as the second, independent signal, and the pure `should_submit(is_composing)` (the `just_ended` parameter and the composition flags are removed).
- This is the same widely documented rule used by other web applications; **it is proved here only as far as the stand can**: synthetic events with `keyCode: 229` / `isComposing` (the page dispatches them) show that
  the guard hides them and does not hide a normal `Enter`. Whether the real input methods really produce those signatures (ibus, fcitx5, Microsoft IME) **is the owner's check**:
  type "かんじ", press `Space` to convert, press `Enter`: the field shows the converted word and **no** search starts; press `Escape` while converting: the conversion is cancelled and the **panel stays open**;
  a second `Enter` searches. The release checklist has those lines. Until the owner has done it, the CHANGELOG must not claim input-method safety.
- Scope: the search field only. Other text fields in the app (password prompt, settings) use `editable_field_keys`; the follow-up report lists which accept free text; no change to them in this RFC.

### 5.6 The field and the buttons keep focus while a search runs

- The search field becomes `readonly` (not `disabled`) and `aria-busy="true"` while a search runs; the Search button uses `aria-disabled="true"` and
  ignores activation (not `disabled`). A submit while a search runs is **ignored** (it is not queued, not repeated).
- Why this belongs here and not in RFC 049: without it, `Enter, Enter` cannot work at all. RFC 049 will add progress and cancel on top.
- The Previous/Next buttons use `aria-disabled` too, and say "no results" through the status line, not by vanishing.

### 5.7 State and edge cases

- Closing the panel (`Escape`, ×) **keeps** the results and the current match (as today the markers stay); re-opening shows the same status. `Clear` resets everything.
- **A new document or a re-open** (new generation) resets the state; `F3` with no results does nothing and says nothing.
- **Zen mode:** the panel is not shown and `F3` does nothing (5.2); leaving zen brings the panel and the current match back as they were.
- **One match:** next and previous stay on it; the end message is shown (the same as a wrap).
- **Match count 0 / query too short:** buttons `aria-disabled`; `F3` does nothing.
- **Scale or layout change:** the current match is **not** re-centred (struck 2026-12-19 after the first build: the rule "only if the person moved it last" cannot be stated without
  hidden state, and a view that moves by itself after `+` is the kind of surprise we avoid). The next `Enter`/`F3` steps from the current match and brings the next one into view. Revisit only
  if the owner's hands show it is missed.
- **Resizing the window or changing columns** changes where the match is on screen, not which match is current.

## 6. Alternatives considered

- *Auto-jump to the first match on the first search*: kept (5.4) but from the view, not from page 1.
- *A results list (sidebar)*: heavier, needs its own focus design; later, if wanted.
- *Letter keys (`n`/`N`)*: rejected (5.2).
- *Not wrapping at the ends*: simpler but leaves people at a dead end with no message; browsers wrap with a notice; so do we (decision 1).
- *Moving the focus to the match's tile on each step*: breaks `Enter, Enter, Enter` and floods the screen reader (the tile name, the status).
- *Handling IME by delaying `Enter`*: a timer is a guess; the composition flags are the facts.

## 7. Verification (cheapest level first)

0. **Premise check first (before any code):** on the current build, type a word, press `Enter`, wait for the result, read the AT-SPI focus. If the field has kept focus,
   § 2's "disabled drops focus" is wrong and § 5.6 shrinks to "do not `disable`, as a matter of robustness"; if the focus is gone, § 5.6 stays. Report the measured fact either way.
1. **Unit tests, no GUI:** `match_step` (one page / many; first, last, wrap, backward wrap; a page with matches but no highlight; empty; invalid current);
   `match_position` (numbers across pages); `first_match_from` (before the first, in the middle, past the last); the scroll-target function (visible: no scroll; above;
   below; taller than the viewport; at the ends); `should_submit` (the four combinations); the resolver rows for `F3`/`Shift+F3` in every layer × zen; the
   documented-table mirror test; a guard that the field and the Search button never use `disabled` for the busy state.
2. **Render tests (headless):** the current match gets the extra class and only it; the status text for before/after/end messages in en and ja; plurals.
3. **Real web view on the stand (Broadway, keys by `bw-keys.py`, as in RFC 042):** type a word, `Enter`: first match from the view, scrolled, status text; `Enter` ×N through
   all matches and the wrap on `text-100.pdf` and `text-1000.pdf`; `Shift+Enter` backwards; `F3`/`Shift+F3` from the grid; focus stays where it was (AT-SPI);
   the field keeps focus during a search (the disabled-drops-focus claim of § 2: **measure it on the old build first**); no scroll when the match is visible; a page with
   no highlight rectangles (a fixture with an odd page box).
4. **Orca silent tool:** the speech log after each move (the status text once per move, nothing else); the stand's Orca does not speak this region at all (also not the 2.1.1 summary), so the evidence is the **AT-SPI events** of the region, not speech.
5. **The owner:** Japanese conversion (5.5) on the real input method, Windows and Linux; a held `Enter`; `F3` and `Shift+F3` on Windows (WebView2 has browser accelerator keys: `F3`
   must do only what we do; the key is consumed by the resolver like every other shortcut, which is the expectation to be confirmed, not assumed).
6. Release checklist lines for each key and for the IME check.

## 8. Open points

- The exact marker of the current match (outline thickness, a corner mark): a first value from the CSS; adjusted after the owner's eyes, not from theory.
- Performance with very many matches (a common word in a long document: tens of thousands of highlight elements are built today): not new, not made worse
  here; it belongs to RFC 049. The step function is linear in the number of matched pages; if a measurement shows a cost, it gets an index.

## 9. Decisions for the owner

1. **Wrap at the ends, with a spoken and written notice** ("Reached the end, continued from the start"). Recommended: yes. (Alternative: stop at the last match and say so.)
2. **A new search goes to the first match on or after the page in view**, not to page 1, and not only to the markers as today. Recommended: yes.
3. **Keys:** `Enter`/`Shift+Enter` in the field, `F3`/`Shift+F3` elsewhere, buttons; no single-letter key. Recommended: yes.

## 9a. Answers (owner, 2026-12-19, in chat: "Accepted as recommended. Verify carefully each of them matches my fundamental philosophy.")

1. Wrap with a spoken and written notice: **yes**. 2. First jump from the view: **yes**. 3. `Enter`/`Shift+Enter`, `F3`/`Shift+F3`, buttons, no letter keys: **yes**.

**Result of the philosophy review (architect, same day)** — each decision kept, three refinements to the text under them, none changes what was accepted:
- *Refinement 1 (decision 2):* "on or after the page in view" would send a reader back one page when one pixel of the previous row shows. The rule is now match-level: the first match
  **not entirely above the top of the view** (5.4). Same intent, no surprise.
- *Refinement 2 (decision 3 and "shown and spoken"):* the position is shown in the panel's status line; with the panel closed, `F3` would move the grid with no visible or
  spoken sign. So `F3` re-opens the panel first (5.2); in zen it does nothing, like other panel shortcuts.
- *Refinement 3 (decision 3):* two submit paths needed one meaning each: the Search button always searches anew; `Enter` is "next" only for an unchanged query with results (5.2).
- *Checked and kept:* wrapping with a notice (a silent wrap or a dead end are both confusing); no letter keys (screen readers take them in browse mode); `F3` not usable on Mac
  laptops without `Fn`, which the buttons and `Enter` cover; no new input reaches the engine, no new file or network access (safe); a submit during a search is ignored, not queued (robust);
  no invented numbers: the only style value, the outline width, is marked a first value (8); the IME guard is stated as unproven until the owner's check (honest).

## 10. Acceptance

- [ ] From a finished search, every match is reachable forward and backward by keyboard alone and by the buttons; the position "N of M" is shown and spoken.
- [ ] The current match is visible without relying on colour, and the grid scrolls only when it must.
- [ ] A new search never moves the view backwards past the reader's position (the match-level start rule); with the panel closed, `F3` re-opens it.
- [ ] The field and the Search button keep focus while a search runs; `Enter, Enter` works.
- [ ] A match without a highlight is counted and reachable by its page.
- [ ] No search is started by confirming a Japanese conversion (owner's real input method, Windows and Linux).
- [ ] Existing summary, markers, page list and `Clear` behave as in 2.1.1.

## 12. Measured after implementation (2026-12-20; RFC 049 task 3, stand, 30 presses per run)
A held `F3` or `Enter` at 10 and at 30 presses per second, 3 runs each: **all 30 steps applied, in order, none lost** (positions 2…31). At 10/s the display keeps up (2–38 ms after the last press); at 30/s it **trails by 277–427 ms** after the last press. A single press takes 1–22 ms from key to announcement. The first step right after a large search takes ~90 ms (the web view is busy). Not changed; the Windows check of the owner's list stands. (`.git-exclude/reviewed/049-measure-3-review-2026-12-20.md`.)

