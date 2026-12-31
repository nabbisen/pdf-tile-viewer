# Features

> **Status:** `2.0.2` release documentation.

## All pages as a tile grid

Open any local PDF and every page renders as a thumbnail in a scrollable
grid. You can see the whole document at once and navigate without reading
linearly.

- **Scale control**: slider, ± buttons, or Ctrl+scroll wheel — range 0.2×–5.0×.
- **Auto pages-per-row**: Auto fits as many pages per row as the page area is
  wide, and re-flows when you resize the window or open the outline; Fixed keeps
  your number (1–24; it starts at the number of columns shown).
- **Page-number labels**: toggle per-tile page numbers on or off.
- **Jump to page**: type a page number and hit Go or Enter.

## Text search

- Click the 🔍 button in the viewer toolbar to open the search panel.
- Search runs through PDFium's native text index — non-mutating, never
  modifies the PDF file.
- Matched tiles get an accent border and a match-count badge.
- Exact match positions are overlaid as semi-transparent yellow rectangles
  directly over the page image.
- Clear search instantly removes all markers without reloading the document.

## Zoom overlay

- Click any tile to open it in a full-page zoom overlay.
- Navigate previous/next/first/last page inside the overlay.
- Adjust zoom scale independently from the tile grid.
- The zoom overlay keeps the scale you chose until you close the app, also
  when you open another page or another document.
- Search highlights remain visible in the zoomed view.
- Select and copy visible PDF text in the zoomed page when the PDF exposes a
  usable text layer.
- Activate internal PDF links from the zoomed page, or inspect and copy
  external PDF link targets without launching another application.
- Close with Escape or the **Close** button; the focus returns to the viewer.
  The page behind the overlay is inert while it is open, and `Tab` stays inside it.

## Outlines and PDF links

- Open the outline panel from the viewer toolbar. PDFs without bookmarks or a
  table of contents show **No outline**.
- Outline entries, when present, scroll the tile grid to their target pages.
- PDF link hit areas are available in the zoom overlay, not in the tile grid.
- External links are copy-only; the app does not open them in another
  application.

## File opening

- **File picker**: click "Open PDF…" on the dashboard. The picker starts in
  the folder of the document you opened last; this is kept only until you close
  the app, unless you turn on *Remember recently opened files between runs* in Settings
  (see [Settings](../intermediate/settings.md#the-saved-list-of-recent-files)).
- **Drag and drop**: drop a single PDF file onto the dashboard window.
- **History**: documents opened during the current session are listed for
  quick re-opening. History is session-only by default (privacy safe); with
  *Remember recently opened files between runs* on in Settings the list is kept
  between runs and headed **Recent files**.
- **Reveal in file manager**: open the PDF's containing folder from the 📂
  button in the viewer toolbar.

## Zen mode

Press `Z` in the viewer for a distraction-free tile grid with all controls
hidden. Press `Z` again or `Escape` to return to normal mode. A floating ×
button is always visible as an exit affordance.

## Keyboard shortcuts

See the full [Keyboard Shortcuts](../intermediate/shortcuts.md) reference.

## Privacy

No telemetry. No cloud upload. Files never leave your machine. Settings and
session history are stored locally; history does not persist across app
restarts unless you turn on *Remember recently opened files between runs* in Settings
([what is saved](../intermediate/settings.md#the-saved-list-of-recent-files)).

## Multilingual

The interface is available in English (complete, compiler-enforced) and
Japanese. By default it follows your system language (the `LANG` variable when
it names a locale, otherwise the operating system's language on Windows, macOS
and Linux); you can choose a language yourself on the **Settings** screen (the gear button),
or with `ui.locale` in the settings file.
