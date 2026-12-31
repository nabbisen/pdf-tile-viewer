# Release QA Checklist

A manual smoke test of a **release build** that exercises every documented
shortcut and gesture ([Keyboard Shortcuts](../intermediate/shortcuts.md),
[Navigating the Tile Grid](../new-users/tile-grid.md)) plus the main workflows.
It exists because the 2.0.0 scale shortcuts crashed the application and nothing
in the release process pressed them (RFC 039). Automated tests do not cover the
GUI (see [Running Tests](testing.md)), so this list is the gate for GUI behavior.

Each line is one observable expectation. Tick the box when it holds on this
build; otherwise record the observation. Lines marked **known failing until
RFC NNN** describe the *documented* behavior that is currently wrong; they are
expected to fail until that RFC lands, and the line must be re-checked (and the
marker removed) when it does.

## 0. Setup

- Build: `cargo build --release -p app`. Fetch PDFium with `bash ci/fetch-pdfium.sh`.
- Stage the package layout the release binary expects (production mode ignores
  `PDF_TILE_VIEWER_PDFIUM_DIR`): `bin/pdf-tile-viewer` and
  `resources/pdfium/<platform>/<libpdfium>` side by side (see `ci/package-linux.sh`).
- Run with a **scratch settings directory** so your real settings are untouched
  (Linux: `XDG_CONFIG_HOME=$(mktemp -d)`), and keep the application's stderr in a file.
- Documents: a PDF with at least 100 pages (`crates/pdf_engine/tests/fixtures/fifty-pages-benchmark.pdf`
  is enough for everything except the 100-page counts), `crates/pdf_engine/tests/fixtures/navigation-links-outline.pdf`
  (outline, internal and external links), `crates/pdf_engine/tests/fixtures/password-protected.pdf`
  (user password `pdf-tile-viewer-test`), `crates/pdf_engine/tests/fixtures/not-a-pdf.pdf`.
- Window about 1280×720. Click an empty area of the tile grid before testing
  viewer shortcuts (they need focus in the viewer).

Record: version, commit, platform, date, tester.

## 1. Start and open

- [ ] The dashboard appears without a "PDF engine unavailable" message.
- [ ] **Open PDF…** opens the file chooser; choosing a PDF opens the viewer with tiles.
- [ ] Choosing `not-a-pdf.pdf` shows "This file is not a valid PDF document." and stays on the dashboard.
- [ ] Dropping one `.pdf` on the dashboard opens it (Linux drag/drop: see RFC 027).
- [ ] After **← Back**, the dashboard lists the document under "This session"; clicking it reopens it.
- [ ] The first **Open PDF…** after the start uses the chooser's own default folder. Open a document from a folder you do not usually use, press **← Back**, then **Open PDF…**: the chooser starts in that document's folder (RFC 028; Linux and Windows).
- [ ] That folder moves only when a document opened: after choosing `not-a-pdf.pdf` from another folder (it fails), and after cancelling a password prompt for a document from another folder, the next **Open PDF…** still starts in the folder of the document that opened last. A document opened by dropping, from "This session", or after giving its password counts as opened: the next chooser starts in its folder.
- [ ] Close the application and start it again: the first **Open PDF…** is back at the chooser's default folder (with *Remember recently opened files between runs* off, the default, the folder is not saved anywhere; with it on, see "Recent files between runs").
- [ ] **The window keeps its size (RFC 041 slice 1; Windows and Linux, owner).** First, **without touching the window**: start the app, open any PDF, wait three seconds, close it; do this three times. After each time, read `window.width` and `window.height` in the settings file (where it is: [Settings](../intermediate/settings.md)): the three pairs of values are **equal**. If they differ, the window grows or shrinks by itself: tell the architect; do not file it as cosmetic. Then start the app, open a long document, scroll down with `PageDown` a few times, close the app, start it again, open the document and scroll again; do this three times. The window has the **same size** every time (it does not get smaller, and does not grow). Then drag the window's edge to another size, wait two seconds, close and start again: the window opens at the size you left it. Opening and closing the outline panel does not change the size the next start uses.

## 2. Scale: shortcuts and gestures (viewer focused, 100-page document)

For each line press or scroll **20 times** and watch the slider; the application
must not close or freeze at any step.

- [ ] `+` ×20: scale rises by 0.2 per press and stops at 5.0 (further presses change nothing).
- [ ] `=` ×20: same result as `+`.
- [ ] `-` ×20: scale falls by 0.2 per press and stops at 0.2.
- [ ] `0`: scale returns to the default, 1.0, also after a different scale was used in an earlier document or session.
- [ ] `Ctrl` + scroll up ×20: scale rises by 0.2 per notch (zoom in), stops at 5.0.
- [ ] `Ctrl` + scroll down ×20: scale falls by 0.2 per notch (zoom out), stops at 0.2.
- [ ] Toolbar `−` and `+` buttons each change the scale by 0.2.
- [ ] Dragging the slider changes the scale continuously from 0.2× to 5.0×.
- [ ] After changing the scale, visible tiles end up sharp (not blurry); the old image stays visible until the sharper one arrives (RFC 035).
- [ ] The stderr log of this whole section contains no `panicked`.

## 3. Viewer shortcuts

- [ ] `Z` enters zen mode: toolbar and controls are hidden, only the exit `×` remains.
- [ ] `Z` again (or `×`) leaves zen mode.
- [ ] `Escape` in zen mode (nothing else open) leaves zen mode.
- [ ] `Escape` with a document open and nothing else open (no panel, no zen mode, no overlay, no dialog) does nothing: the document stays open and unchanged. **Back** returns to the dashboard.
- [ ] Typing `z`, `0`, `-`, `+`, `=` in the search box types the characters without zen or scale changes.
- [ ] Same for the jump-to-page input and the columns input.
- [ ] `PageDown` scrolls the grid down by one window height minus a tenth (the last tenth of the old view is the first tenth of the new one); `PageUp` does the reverse. Check on a 100-page and a 1000-page document.
- [ ] `Home` goes to the very top, `End` to the very bottom of the grid.
- [ ] `↓` / `↑` scroll by a small fixed step (80 pixels); holding the key scrolls on smoothly.
- [ ] `→` / `←` scroll sideways only when the grid is wider than the window (e.g. a large scale); with a grid that fits they do nothing.
- [ ] The five scrolling keys work with the toolbar focused, in zen mode, and with the search panel open and focus on its buttons (not in its field). In the search field and in the other fields they move the cursor and the grid stays still.
- [ ] With the outline panel focused, the arrow, `Home`, `End`, `PageUp` and `PageDown` keys do not scroll the grid.
- [ ] With the zoom overlay or a dialog open, the grid behind does not scroll.
- [ ] `Ctrl + ↓`, `Alt + ↓` and the like do not scroll the grid (left to the system).
- [ ] **Page focus, keyboard only** (no mouse): `Tab` from the toolbar puts the focus on one page (the first in view, or the last one used), with a visible ring; a second `Tab` leaves the grid (never into a second page).
- [ ] With a page focused: `→` / `←` move to the next / previous page; `↓` / `↑` to the page one row down / up in the same column (the last tile of a shorter last row); `PageDown` / `PageUp` about one window height; `Home` / `End` to the first / last page. The view follows, nothing wraps around at the ends, and the web view does not also scroll.
- [ ] `Enter` and `Space` open the zoom view for the focused page (`Space` does not scroll the grid); `Escape` closes it and the focus is back on that page.
- [ ] With a page focused: `Z`, `+`, `-`, `0` work as before and the page keeps the focus; `Escape` with nothing open does nothing.
- [ ] After scrolling with the mouse wheel away from the focused page, the next arrow key moves from a page in view (the view does not jump back).
- [ ] With a search active, a page with matches is named with its count by the screen reader ("Page 12 of 100, 3 matches"); the grid is announced as a group named "Pages".
- [ ] In the search field `←`, `→`, `Home`, `End` move the cursor; no page changes focus and the grid stays still.

## 4. Pages per row, page numbers, jump

- [ ] **Auto** fits as many pages per row as the page area is wide (RFC 041). With a long document at a small scale (about 0.4): drag the window's edge wider and narrower, maximise and restore: the tiles re-flow **once**, when you stop (about a fifth of a second), not while you drag; the page you were looking at is still in view and there is no flicker or jump. Open and close the **Outline**: the columns change with the room left and the page stays. Tiles with a focus ring stay in view. **Fixed** keeps its number through all of it.
- [ ] **Windows and Linux (owner):** dragging the window by one pixel across the width at which a column is added does not make the layout flip back and forth, with a long document and with a one-page document, with the system's scrollbars shown as they are on your machine (RFC 041 § 5.5).
- [ ] The columns control can switch to **Fixed** (starting at the number of columns shown), a number 1–24 sets the column count, and **Auto** restores the automatic count.
- [ ] The page-number checkbox shows and hides a number under each tile.
- [ ] Jump: typing `40` and pressing Enter (or **Go**) scrolls page 40 into view.
- [ ] Jump: an invalid number shows an inline hint and does not scroll.

## 5. Zoom overlay

- [ ] Clicking a tile opens the overlay on that page; the header shows `Page N / total`.
- [ ] `→` and `PageDown` show the next page; `←` and `PageUp` the previous one.
- [ ] `Home` shows page 1; `End` shows the last page.
- [ ] `+` and `=` raise the overlay zoom by 30 percentage points; `-` lowers it; limits 50% and 800%.
- [ ] The overlay's own `+`/`−` buttons do the same; neither the keys nor the buttons close the application.
- [ ] While the overlay is open, `+` / `-` do not change the tile-grid scale after closing.
- [ ] The zoom view keeps its scale for the run (RFC 029): press `+` twice on one page (note the percentage), close the view, open another page: the same percentage; close it and open the same page: the same. Go **← Back**, open another document, open the zoom view: still the same percentage. The tile grid's scale is unchanged by all of this.
- [ ] With a search active and the zoom view at a scale that is not the starting one (for example 150% and 500%), the highlights, the selected text and a link's area still lie on the text they belong to.
- [ ] Close the application and start it again: the zoom view opens at the settings value (270% by default); **Reset all settings…** also takes it back to that value.
- [ ] `Escape` closes the overlay and the viewer stays open (one press closes one layer; also after stepping to the last page with the **Next** button).
- [ ] The **Close** button closes the overlay and the viewer stays open.
- [ ] With a search active, highlights appear on the zoomed page at the matching text.
- [ ] Dragging over text selects it; copying yields the selected text.

## 5a. Focus and layers (RFC 033)

- [ ] Opening a document focuses the viewer: `Z` works without clicking first.
- [ ] Opening the search panel puts the cursor in its field; `Escape` there closes the panel and focuses the 🔍 button.
- [ ] Opening the outline focuses its first entry; closing it focuses the **Outline** button.
- [ ] Entering zen mode keeps shortcuts working; `Escape` (or `×`) leaves it and focuses the zen button — unless a page tile has the focus: then entering and leaving zen mode leave the focus on that page.
- [ ] The zoom overlay focuses its **Close** button; `Tab` / `Shift + Tab` stay inside it; the page behind it is inert (no focus, no clicks); closing it returns the focus to the viewer.
- [ ] The external-link dialog and the password prompt behave the same; closing the dialog returns the focus to the link that opened it.
- [ ] In the overlay, press **Next** (or `→`) until the last page: `Escape` still closes the overlay.
- [ ] `Escape` with a dialog on top of the overlay closes only the dialog; the next `Escape` closes only the overlay; the next one (nothing open) does nothing and the document stays open.

## 5b. Names, messages and language (RFC 037)

- [ ] Every control in the viewer has a name that matches its meaning (no control is announced as an emoji or as nothing): the search, reveal, zen and exit-zen buttons, the tile-size slider (with its value, e.g. "1.4×"), the page-number checkbox, the jump-to-page and columns fields.
- [ ] A search with results says "1 match found / 1p" for one match and "N matches found / Pp" otherwise; a search for fewer than two characters shows "Enter at least 2 characters."; a search without results says so.
- [ ] A wrong page number in "Go to page" shows one sentence ("Enter a page number between 1 and the last page.").
- [ ] Opening a file that is not a PDF, or **Show in File Manager** without a file manager, shows a plain sentence without a path or technical text.
- [ ] The same messages appear in Japanese after switching the interface language.
- [ ] The window title and the web document title are `<file> — PDF Tile Viewer` (or the app name on the dashboard); with a screen reader, results and errors are announced without moving the focus (owner's listening session).

## 5c. Settings screen (RFC 044)

- [ ] **Settings** (gear and the word) is on the start screen and in the viewer toolbar, and is not offered in zen mode. It opens with `Enter` or `Space` from the keyboard; no shortcut key opens it.
- [ ] The viewer's **More controls** button shows `⋯` (three dots, not an empty box); the gear appears on **Settings** alone.
- [ ] The dialog opens with focus on the selected language; `Tab` and `Shift+Tab` stay inside it; the page behind cannot be clicked or tabbed to; no viewer key (`z`, `+`, `-`, `0`) does anything while it is open.
- [ ] With a document open and zoomed, choose **日本語** and then **English** (and **System default**): the whole interface, the dialog itself, the window title and the page language follow at once; the document, scroll position and zoom are unchanged; the focus stays on the radio you chose.
- [ ] `Tab` through the viewer's top toolbar: every focus ring is complete on all four sides. With the search panel closed, switching the language does not move the page.
- [ ] The title checkbox shows and hides the full path in the window title at once.
- [ ] **Reset all settings…** asks once with focus on **Cancel**; `Escape` or **Cancel** goes back without resetting; **Reset** restores the language, zoom, columns and page numbers (the open document takes them at once) and says so; the window size stays.
- [ ] `Escape` with nothing else open closes the dialog and returns the focus to the **Settings** button that opened it; with the reset question shown it only goes back one step.
- [ ] **Show the settings file** opens the folder in the file manager; no message contains a path.
- [ ] Open document A, change the zoom, press **Back**, open document B: it opens at the last zoom.
- [ ] **Language help line (owner; Linux and Windows):** with a screen reader, arrow through the three language radios: is the repeated help text disturbing? (Yes on Linux and on Windows = report it.)
- [ ] Windows with a Japanese system language: switch to English and back (owner).

### Recent files between runs (RFC 032; Linux and Windows, owner)

Use any two or three PDFs from two different folders. "The saved file" is `recent_files.json` in the data folder named in [The saved list of recent files](../intermediate/settings.md#the-saved-list-of-recent-files).

- [ ] **Off is the default and writes nothing.** With a new settings file (or after **Reset all settings…**): open two documents, **← Back**: the list is headed **This session** and shows both with their page counts. Close the app: **no** `recent_files.json` exists anywhere (look in the data folder and on Windows also in the package's own data). Start again: the list is empty.
- [ ] **Tick the switch with a list already shown, then restart (RFC 032 § 5.4).** With the list from the line above on the start screen (nothing saved yet), open Settings and tick **Remember recently opened files between runs**: the file appears at once. Close the app and start it again, **without opening anything**: the list is there, in the same order, headed **Recent files**, with **no** page count; the file chooser (**Open PDF…**) starts in the folder of the document opened last.
- [ ] The saved file holds only paths: open it (a text editor): `version`, `files` (the paths, most recent first) and `picker_folder`; no page counts, names, times or anything else.
- [ ] **The setting on, open a third document, close, start:** it is first in the list; opening a document that is already in the list moves it to the top.
- [ ] **Turn the switch off:** the file is gone at once, the list on the start screen stays, and the dialog says "Saved list erased. The list on the dashboard stays until you close the app." (a screen reader reads it); restart: the list is empty and the heading is **This session** again.
- [ ] **Clear the list** with the setting on empties the start screen and erases the file; the button stays focused and is then unavailable until there is a list again; with the setting **off** it empties the list of this run. Pressing it while unavailable changes nothing.
- [ ] **Reset all settings…** names the saved list in its question; after **Reset** the file is gone, the setting is off, the list on the start screen stays for this run.
- [ ] A listed file that has been deleted or moved: clicking it shows "The file could not be found.", nothing else changes and the entry stays. Start with a file that is not a list (replace `recent_files.json` by some text): the app starts normally with an empty list, the file is not moved or copied, and the next opened document replaces it.
- [ ] **Where the file is.** Linux: `~/.local/share/pdf-tile-viewer/`. **Windows (owner): read where the file sits, in the Store package as well as in the unpackaged app: it must be the *Local*, not the *Roaming*, application data; write down the path you found.**
- [ ] **Delete that cannot happen (owner, either system):** make the file read-only for the folder or lock it, turn the switch off: the dialog says it could not be erased and names the file; the switch stays off.
- [ ] **Japanese:** the same pages in Japanese: the checkbox, its help (it says paths, folder, this computer and that turning off erases), **一覧を消去**, the notices, and the heading **最近開いたファイル**.
- [ ] **Screen reader (owner):** the checkbox is announced with its help text; **Clear the list** is announced as unavailable (not "dimmed" only) when there is nothing to clear; the notice after turning off or clearing is read without moving the focus.
- [ ] The Microsoft Store's privacy answer and the policy text (`PRIVACY.md`, section 2) are read again by the owner on the day of the release.

## 6. Search

- [ ] The 🔍 button opens the search panel.
- [ ] A term of at least two characters + `Enter` (or **Search**) shows a match count and the matching pages.
- [ ] Matching tiles are marked and the text is highlighted in the page image.
- [ ] A term without matches shows "No matches found."
- [ ] **Clear** removes markers and highlights without reloading the document.
- [ ] `Escape` inside the search box closes the panel (while a search is running it stops the search first; see "A running search" below).

### A running search: progress and Stop (RFC 049; Linux and Windows, owner)

Use a document of 1,000 pages or more (a long public manual is fine) and a word that occurs often (`th`, `in`).

- [ ] While the search runs, the line under the field says "Searching… N of M pages" and N rises; when it ends, the line shows the match count and the position as before. The window stays usable (the 🔍 panel, the other buttons, scrolling with the keys and the mouse): scroll while it runs, tiles still appear.
- [ ] The **Stop** button sits right of **Search**, is dimmed when no search runs and has a name for a screen reader ("Stop"). Press it while the search runs: the line says "Search stopped at page N of M", there are no matches, markers or highlights, the focus stays on **Stop**, and **Search** starts a new search with one press.
- [ ] `Escape` in the search field while the search runs stops it (the panel stays open, the cursor stays in the field); a second `Escape` closes the panel and focuses the 🔍 button.
- [ ] While a search runs, **Close** (×), **Clear** and **← Back** each end it without a message; after reopening the panel it is idle, nothing appears later, and the application's CPU use goes down to idle (task manager) within a second or two.
- [ ] Press `Z` (zen mode) while a search runs: the search stops (the application's CPU use goes down to idle); leave zen mode: the panel shows **Search stopped** (no page numbers), no matches, and the screen reader does not say it again when the panel returns. A finished search (with matches) is unchanged by zen mode.
- [ ] While a search runs, `Enter`, `F3`, **Next match** and **Previous match** do nothing and say nothing (the status line is the progress); after the search they step as before.
- [ ] **Screen reader (owner):** the progress is not read (no "340 of 1000" every moment); pressing **Stop** or `Escape` says "Search stopped at page N of M" exactly once; a finished search says its end line once, as before.
- [ ] A one-page or ten-page document: the search ends so fast that "Searching…" may flash or not show at all, and the end line is the usual one.

### Next / previous match (RFC 050)

Use `text-100.pdf` or `text-1000.pdf`: a word that occurs on several pages, and one that occurs once.

- [ ] A new search takes the view to the first match that is **not above** the view (at the top of the document: the first match), and the status line says "Match 1 of N — page P". Scroll down past the first matches, search for another word: the view does not go back to page 1.
- [ ] `Enter` in the search field with the **same** word steps to the next match; `Shift + Enter` to the previous one. The field keeps the keyboard focus (type, `Enter`, `Enter`, `Enter` walks through the document). The status line changes at every step; a screen reader says it once per step.
- [ ] At the last match `Enter` continues at the first and the status says "Reached the end, continued from the start."; `Shift + Enter` at the first match continues at the last ("Reached the start, continued from the end.").
- [ ] With a **changed** word, `Enter` (and **Shift + Enter**) runs a new search; the **Search** button always runs a new search, also for an unchanged word.
- [ ] **Previous match** and **Next match** step like `Shift + Enter` and `Enter`; with no results they do nothing and the status line says there are no results to move through.
- [ ] `F3` / `Shift + F3`, with the focus on a page of the grid, on the toolbar, in the search field, or on one of the two option checkboxes, step to the next / previous match. A focused page keeps its focus. With the search panel closed (`Escape`), `F3` opens it, puts the cursor in the field and steps. With no results, `F3` does nothing. In zen mode and in the zoom view, `F3` does nothing.
- [ ] A match that is fully in view does not scroll the grid; one that is not is centred.
- [ ] The current match is drawn differently from the others (stronger fill and a dark outline), in the grid and in the zoom view of its page; in a high-contrast theme the outline uses the system highlight colour. It is not told apart by colour alone.
- [ ] A match that has no highlight (see the notes of the search page) is still counted and reached: the view goes to its page.
- [ ] While a search runs, the field and the **Search** button keep the keyboard focus (they are read-only / inactive, not disabled).
- [ ] **Windows (owner): `F3` and `Shift + F3`** do only what is described here; the web view's own find-next is not triggered.
- [ ] **Input method (owner, Windows and Linux; RFC 050 § 5.5):** type "かんじ" in the search field, press `Space` to convert, press `Enter`: the field shows the converted word and **no** search starts and the view does not move. A second `Enter` searches. Repeat with `Shift + Enter`. Then convert again and press `Escape` **while converting**: the conversion is cancelled and the search **panel stays open**; a second `Escape` closes it. The search field leaves the keys of an input method alone by their signature (`keyCode` 229, or the key event's own composing flag); whether ibus, fcitx5 and the Microsoft IME really produce it is exactly what this line checks. The release notes must not claim input-method safety until this has been done on each platform.
- [ ] **Screen reader (owner):** after a search, each `Enter` / `F3` / **Next match** is announced once ("Match 3 of 12 — page 5"); with a one-match word, pressing it again announces the end message again (each announcement is a new message, so identical text is heard twice). A new search announces **once**, the position of the first match (not "Searching…", the summary and the position one after another).
- [ ] **Held key (owner):** hold `Enter` in the field with results: the view follows, the status settles on the last step, nothing freezes.

### Match case and Whole word (RFC 053)

Use `search-options-latin.pdf` (the file of the engine test, `crates/pdf_engine/tests/fixtures/`): a search covers every page, so the counts are the sums per row of the engine test (`crates/pdf_engine/tests/smoke/search_options.rs`, which prints them).

- [ ] Under the search field there are two checkboxes, **Match case** and **Whole word**, in both languages, both off at the start of the app, the same panel height in English and Japanese.
- [ ] Ticking or clearing a box starts **no** search (the status line does not change). `Enter` afterwards (in the field or on the checkbox) searches again; `Enter` once more steps to the next match.
- [ ] `word` with **Match case** finds fewer matches than without; `art` with **Whole word** does not find `part`, `artist`, `art2`, `art_x`, and does find `art-house`, `(art)`.
- [ ] The result names the options it was made with ("12 matches found (whole word) / 4p", "No matches found (match case)."); with both off nothing is added.
- [ ] After a search with an option on, close the panel (`Escape`), open another document, open the panel: the boxes are still as you left them; after restarting the app both are off. Nothing about them appears in the settings file; **Reset all settings** leaves them alone.
- [ ] A box can be ticked while a search runs; the running search is not changed, the next one uses it. A box never loses the keyboard focus.
- [ ] **Screen reader (owner):** **Whole word** is announced with its description ("… It has no effect on Japanese text."), once, when the box gets the focus.
- [ ] **Japanese (owner, with the input method):** a Japanese word (`東京`) with **Whole word** on finds the same as with it off; the description says so.

## 7. Outline and links (`navigation-links-outline.pdf`)

- [ ] The ☰ button opens the outline panel; entries are listed.
- [ ] Clicking an entry scrolls the grid to its page.
- [ ] A PDF without an outline shows "No outline".
- [ ] In the zoom overlay, clicking the internal link jumps to page 3; the same link activated with `Enter` also jumps.
- [ ] Clicking the external link opens the **External link** dialog with the raw address.
- [ ] **Copy** in the dialog shows "Copied."; **Cancel** and `Escape` close the dialog and leave the overlay open.

## 8. Password prompt (`password-protected.pdf`)

- [ ] Opening it shows the **Password required** prompt.
- [ ] A wrong password keeps the prompt open and reports that it was not accepted.
- [ ] The correct password opens the document.
- [ ] **Cancel** returns to the unchanged dashboard or viewer.

## 9. Closing

- [ ] Reopening several documents in a row (open, **← Back**, open) works without slowing down and memory does not grow per open (RFC 035: a closed document is released).
- [ ] Memory plateau (RFC 040): on a 100-page document, scroll from the first to the last page and back, twice. Total memory (app plus WebKit processes) after the second pass is within 10 % of the first pass (the application process alone should be clearly lower than without RFC 040; the WebKit processes may still grow — RFC 040 § 9). Tiles within two screens of the view never blink; far tiles show the loading placeholder and fill in.
- [ ] Closing the window ends the process; the stderr log contains no `panicked`.
- [ ] Paste the stderr log (or "empty") into the release record.

## 10. Windows package: the QA MSIX (owner, release candidates; RFC 047)

The Store package is unsigned and cannot be installed as it is. (The tag run builds it and, when the owner's
switch `STORE_PUBLISH` is on for a stable tag, puts it into a Store **draft** that is not submitted: after the
run, open Partner Center, check the draft, write the "What's new" text per language and submit; see `dev.md`,
*Microsoft Store*, for the order and for what each failure message means.) For a real install test, start the workflow
**Microsoft Store (MSIX)** by hand (Actions tab, *Run workflow*) with **`qa_package` switched on**: a separate
job signs a *copy* of the package with a throw-away certificate (valid 7 days; its private key never leaves the
runner and is not downloadable). Download the artifact **`pdf-tile-viewer-msix-QA`** (the QA `.msix` and
`pdf-tile-viewer-QA.cer`; kept 7 days). On the **test machine**, in an administrator PowerShell:

```powershell
Import-Certificate -FilePath .\pdf-tile-viewer-QA.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople
# double-click pdf-tile-viewer-<version>-QA.msix and install, then run the checklist above on the installed app
```

After the test:

```powershell
Get-AppxPackage *pdf-tile-viewer* | Remove-AppxPackage
Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Thumbprint -eq '<thumbprint from the job summary>' | Remove-Item
```

Three warnings:

1. **Trusted People, never Trusted Root.** A certificate in Trusted People lets this one package install; in Trusted
   Root it would make Windows trust anything signed with that key.
2. **The QA package has the same identity as the Store app: it replaces a Store installation on that machine.** Use a
   test machine, or expect to reinstall the Store version afterwards.
3. **It is a test package: never submit it to Partner Center, never attach it to a release.** The package for
   submission is the unsigned `pdf-tile-viewer-msix` artifact (the one the tag run's draft already holds).

- [ ] **Windows App Certification Kit, run manually — only if** the *MSIX tooling probe* in the job summary of the
  MSIX workflow says the Kit is **absent** (then CI could not run it): on a Windows machine with the Kit, run
  `appcert.exe reset`, then `appcert.exe test -appxpackagepath <the .msix> -reportoutputpath <report.xml>` as
  administrator, and attach the report to the release-candidate notes. If the probe says *PRESENT*, the workflow ran
  it and uploaded `pdf-tile-viewer-msix-kit-report`, and its gate (`ci/check-kit-report.py`, baseline
  `ci/kit-baseline.txt`) blocked or passed the job: read the job summary and that report instead.

## Before every release: the bundled PDF engine

`cargo deny` covers Rust crates only. Nothing else watches PDFium, so this is checked by hand at every release, patch releases
included:

- [ ] Note the pinned `PDFIUM_RELEASE_TAG`, its date, and the newest release of `bblanchon/pdfium-binaries` (the job summary of
      the last push to `main` has this as one line, "PDFium pin … days old; latest …"; a warning there means the pin is older
      than 56 days and a newer release exists).
- [ ] Look up PDFium vulnerabilities published since the pin's date (NVD, GitHub advisory database) and record, for each rated High
      or Critical, whether this app can reach it and whether the pin contains the fix.
- [ ] A reachable one that the pin does not fix: update before releasing. Releasing without it needs the maintainer's written
      acceptance in the release notes.

## After the first tag that carries provenance (owner; RFC 054)

- [ ] On a machine that is not the build machine, download one release file (for example the Linux archive) from the GitHub
      Release and run `gh attestation verify <file> --repo nabbisen/pdf-tile-viewer`. It must say that the verification succeeded
      and name this repository's release workflow and the tag's commit. Do the same for the source archive. If it does not, say so
      before announcing the release: the files are still the files, but the statement is missing.
- [ ] Read the *Checking a download* section of `installation.md` once, as a user: nothing in it claims more than the three limits it names.

## When to run

Before every release candidate, on the build that will be published, on each
platform that ships (Linux, Windows, macOS). Add a line here whenever a shortcut,
gesture, or workflow is added or documented; a documented behavior that is not on
this list is untested.
- [ ] **Windows memory check (owner, release candidates):** open a long document (for example a 1000-page text PDF and a 100-page image-heavy PDF), scroll from the first to the last page and back twice, and note in Task Manager (Details) the sum of `pdf-tile-viewer.exe` and its `msedgewebview2.exe` children before opening, after the first down-and-back and after the second. Record the numbers in the release-candidate notes; the WebView2 behavior has not been measured yet (RFC 040 § 9.1).

