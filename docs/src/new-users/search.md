# Searching Text

Click the 🔍 button in the viewer header (or press the button — no keyboard
shortcut is assigned to open it yet) to open the search panel. With results present, `F3` opens it as well.

## Running a search

Type at least two characters and press **Search** or **Enter**. The engine
runs a PDFium-backed non-mutating text search and the view moves to the first match that is
not behind you (see below):

- Matched tiles receive an accent-coloured border and a match-count badge.
- Exact match rectangles are highlighted as semi-transparent yellow overlays
  over the page image.
- A summary shows total match count and the matched pages in compact range
  notation (e.g. `1, 4–6, 10`).

## Long documents: progress and Stop

A search in a long document takes seconds. While it runs, the line under the field shows how far it is ("Searching… 340 of 1000
pages") and the **Stop** button next to **Search** ends it. A stopped search shows no matches and says where it stopped ("Search
stopped at page 340 of 1000"); press **Search** to run it again from the start.

- **`Escape` stops a running search first.** The panel stays open and the cursor stays in the field; a second `Escape` closes
  the panel.
- **Zen mode stops a running search** (the panel is hidden in zen mode, so there would be no way to stop or see it); when you leave zen mode the panel says "Search stopped". **Closing the panel and Clear end a running search too**, and so does leaving the document with **Back**. Nothing of it
  appears afterwards.
- **While a search runs, `Enter`, `F3`, Next match and Previous match do nothing**; the status line is the progress.
- **The window stays usable.** The search works in short slices (about 50 ms each); between them the tiles you scroll to are
  drawn, so you can keep reading while it runs.
- A screen reader does not read the progress (it would say a new number every moment). It says when the search stopped, and the
  result of a search that ended.

## Moving from match to match

After a search, the status line under the field says which match you are at: "Match 3 of 12 — page 5". The
current match is drawn with a stronger fill and a dark outline, in the page grid and in the zoom view of its
page; it is the only one with the outline, so it does not depend on colour.

| To go to the | Press |
|--------------|-------|
| next match | `Enter` in the search field (with the same word), **Next match**, or `F3` |
| previous match | `Shift` + `Enter` in the search field, **Previous match**, or `Shift` + `F3` |

- **A new search starts where you are.** The view goes to the first match that is not entirely above the top of the
  view, not back to page 1. If every match is behind you, it continues from the first match, and says so.
- **`Enter` steps only for an unchanged word.** Change the word and `Enter` searches again. The **Search** button
  always searches again, even for the same word.
- **At the ends it wraps, and tells you.** After the last match, `Next` goes to the first: "Reached the end,
  continued from the start." (and the other way round).
- **The view moves only when it must.** A match you can already see does not scroll the grid; otherwise the match is
  centred.
- **The keyboard focus stays where it is.** In the search field you can press `Enter` again and again. After `F3` the
  focus stays on the page or control it was on. If you closed the search panel (`Escape`), `F3` opens it again so that
  the position is shown, then steps. In zen mode, where there is no panel, `F3` does nothing.
- **The search field is not disabled while a search runs;** it only waits. A second `Enter` during that time is ignored.
- A match whose position could not be worked out (see the last note) is still counted and reached: the view goes to its page.

## Match case and Whole word

Two checkboxes under the search field change what counts as a match. Both are off when the app starts and stay as
you set them until you quit (they are kept while you close the panel and while you open another document; they are
not saved in the settings file).

- **Match case**: `word` no longer finds `Word` or `WORD`.
- **Whole word**: `art` finds `art`, `art.`, `(art)`, `art-house` and `art's`, but not `part` or `artist`. Words are
  separated by spaces and punctuation. **Digits and the underscore belong to the word**, so `art2` and `art_x` are not
  matches for `art`.
- **Whole word has no effect on Japanese text.** Japanese is written without spaces between words, so there is
  nothing to separate; a search for `東京` finds the same places with the box ticked or not (also inside `東京都`).
  It works for Latin letters inside a Japanese document. Full-width Latin letters (`ＡＢＣ`) match full-width letters
  only, not the half-width ones.

Ticking or clearing a box **does not start a search**; it applies to the next one. A search is a new search when the
word or either box differs from the one whose result is shown: `Enter` (in the field or on a checkbox) then searches
again; with the same word and the same boxes, `Enter` steps to the next match as before. `F3`, **Previous match**
and **Next match** always step through the result that is shown. The status line says which options that result was
made with ("No matches found (whole word).", "12 matches found (match case, whole word) / 4p"), so a box left on
never silently narrows a result.

A run of spaces in the search text counts as one space; spaces at the start and the end are ignored.

## Clearing search

Click **Clear** to remove all markers. The document is not reloaded;
the highlight state is app-side only.

## Notes

- The search is case-insensitive by default (PDFium's default options); **Match case** changes that.
- Search never modifies the PDF file on disk (RFC 010/011 non-mutating rule).
- Highlights in the zoom overlay are aligned using coordinate transforms from
  PDF point space to the displayed page, including rotated and cropped pages (RFC 011, RFC 034).
- The minimum query length is 2 characters to avoid expensive accidental searches; a shorter
  query shows a hint instead of searching.
- **Highlights may be missing on pages with unusual page-size settings.** If the app cannot be
  sure where a page's text lies on the displayed page (its size as computed from the page
  boxes and rotation disagrees with what the PDF engine reports), it shows the page normally but
  draws no highlight, text selection or link area on it rather than drawing them in the wrong
  place. The matches are still counted and listed.
