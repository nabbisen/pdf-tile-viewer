# Changelog

All notable changes to PDF Tile Viewer are recorded here.

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added

- **The list of recent files can be kept between runs, if you choose.** In **Settings** there is a new check box, **Remember recently opened files
  between runs**, **off** by default; off behaves exactly as before, and nothing is written. When you turn it on, the paths of the files you open
  (up to 20, most recent first) and the folder of the last one are saved on your computer, in a file called `recent_files.json` in the application's
  *data* folder (not in the settings folder; the exact places are in the Settings reference), and the list on the start screen, now headed **Recent files**
  instead of **This session**, is there again at the next start. Nothing else is written: no page counts, names, times, positions, search words or
  passwords. Turning it on saves the list you are looking at; if a save fails, a line under the list on the start screen says so for as long as it lasts. **Turning it off**, the new **Clear the list** button and **Reset all settings…** each erase the saved list
  (the list on the start screen stays until you close the app after turning the setting off; **Clear the list** empties it too, also with the setting off). A
  listed file that has moved shows the usual "The file could not be found." when you click it; the app does not look at the files when it starts. A damaged or oversize
  saved file is treated as an empty list and replaced at the next save. The older setting key `privacy.persist_recent_files` stays unused and is not a switch: it
  never did anything, and a `true` in your file does **not** turn the new feature on. `PRIVACY.md` now says that with this setting on the app stores file paths on your
  computer. Shown on the Linux test stand (synthetic PDFs, English and Japanese): the file appears when the setting is turned on, the list and the chooser's folder come back after a restart, and the
  file is gone after turning off, **Clear the list** and **Reset all settings…**. Not yet tried on Windows or macOS; where the file sits in the Windows Store package is to be read
  in the owner's session. (RFC 032)
- **A running search shows its progress and can be stopped.** While a search runs, the line under the search field says
  "Searching… 340 of 1000 pages" (written so that a screen reader is not told of every step, only of the end; not yet heard with a real screen reader), and a **Stop** button beside **Search**
  ends it: the line then says "Search stopped at page 340 of 1000", and no matches or highlights are shown. `Escape` in the
  search field stops a running search **first**; a second `Escape` closes the panel as before. Closing the
  panel and **Clear** end a running search without a word; zen mode stops it too, and the line says "Search stopped" when you come
  back (without page numbers). **Next match**, **Previous match**, `Enter` and `F3` do nothing while
  one runs. The search now works in slices of about 50 ms, between which the tiles you scroll to are drawn, so a long search no longer
  holds the window up. Shown on the Linux test stand with a 5,364-page public document (the progress rises and the result is the same
  as before; **Stop** and `Escape` end it within a second; closing the panel leaves the application idle); how drawing tiles
  while a search runs feels in the real window was not timed there. Not yet tried on Windows or macOS, and the Japanese wording
  ("検索中…", "停止") is a first version. (RFC 049)

### Changed

- **Page images are prepared faster.** At the largest zoom a page image is prepared in about half the time (engine time, measured on six public
  documents at three zoom levels; the image files are about 4 % larger, which is the price of not making them much larger still, because the
  pages on screen are kept in memory as these files). The pictures themselves are exactly the same, pixel for pixel (checked on every image
  measured and on the repository's test pages). Not yet timed in the real window, and not yet tried on Windows or macOS; this says nothing about
  how scrolling feels. (RFC 049)

## [2.2.0] - 2026-12-31

### Added

- **The page grid scrolls with the keyboard.** `PageDown` and `PageUp` scroll by one window height (a tenth of it stays in view),
  `Home` and `End` go to the top and the bottom, the arrow keys scroll by a small step (and sideways, when the grid is wider than the
  window). Until now the grid could only be scrolled with a mouse or a touchpad. The keys do nothing while you type in a field, and
  the zoom view and the dialogs keep the keys they had; the outline panel keeps its own arrow keys.

- **Every page of the grid can be reached and opened with the keyboard.** `Tab` puts the focus on one page (one stop for the whole
  grid, so a long document does not take a thousand presses); the arrow keys, `PageUp` / `PageDown` and `Home` / `End` move from page
  to page and the view follows; `Enter` or `Space` opens the page in the zoom view, and closing it returns you to that page. A screen
  reader says "Page 12 of 100", and, after a search, how many matches the page holds.

- **A search takes you to each match.** After a search, `Enter` in the search field (with the same word), `F3` and the new
  **Next match** button go to the next match; `Shift` + `Enter`, `Shift` + `F3` and **Previous match** go back. The status line
  says "Match 3 of 12 — page 5" (and a screen reader reads it); at the last match the search continues from the first and says
  so. The current match is drawn with a stronger fill and an outline, in the grid and in the zoom view, so it can be told apart
  without relying on colour. The view scrolls only when the match is not already in view. The search field and the **Search**
  button now keep the keyboard focus while a search runs (they used to lose it), so `Enter`, `Enter` works. While an input method is converting text,
  the search field leaves its `Enter` (which confirms the conversion) and its `Escape` (which cancels it) to the input method
  instead of searching or closing the panel; this has not yet been tried with a real input method. Each action (a search, a step, the wrap) is
  announced once, as a new message, so a screen reader can say the same text twice and says nothing extra for a new search.

- **The file picker starts in the folder of the document you opened last.** After a document has opened (from the picker, by drag and
  drop, or from the list of this session), the next **Open PDF…** starts in that document's folder. If the folder is gone, or the
  system ignores the suggestion, the picker starts where it always did. The folder is remembered only while the app runs: nothing
  is written to disk, and no list of files is made. Shown with the file chooser of the Linux test stand; not yet tried with the
  chooser of Windows or macOS. (RFC 028)

- **The zoom scale you chose is kept.** In the zoom view, the scale stays when you close the view and open another page, and for the next
  document you open in the same run, also after going back to the start screen. The grid's own scale is separate and unchanged. The scale is not saved: after a restart the zoom view starts from the zoom of the settings again, and **Reset all
  settings…** also clears the remembered scale. Shown on the Linux test stand; not yet tried on Windows or macOS. (RFC 029)

- **The search can match case, and can match whole words only.** Two checkboxes in the search panel, **Match case** and **Whole
  word**, are always visible and start off. Switching one on or off does not start a search: `Enter` in the field or the **Search**
  button does, and `Enter` with the same word *and* the same options steps to the next match, as before. The line that shows the
  result names the options it was made with ("12 matches found (match case, whole word)"), so a forgotten option does not explain
  an empty result silently. Words are separated by spaces and punctuation; digits and the underscore belong to the word. **Whole
  word does nothing for Japanese text** (kanji and katakana have no spaces to separate words; it does work for Latin letters inside
  Japanese text), and its description in the panel says so. The options are kept while the app runs and are not saved; the number
  of matches shown equals what the search engine finds with the same options. Shown on the Linux test stand; not yet tried on
  Windows or macOS, and the Japanese wording of the two checkboxes is a first version. (RFC 053)

- **For maintainers: the Microsoft Store draft and a provenance statement come with the release workflow.** A release tag lets CI
  prepare an uncommitted Microsoft Store draft; it submits nothing, and it stays off until the owner switches it on. From this release
  on, every file of a GitHub Release (the four program archives and the source archive) carries a build provenance attestation made by
  GitHub, which anyone can check with `gh attestation verify`; it says where a file was built, not that it is free of defects (see
  [Checking a download](docs/src/new-users/installation.md#checking-a-download)). (RFC 052, 054)

- **For maintainers: the release checks catch more.** The report of the Windows App Certification Kit on the Store package can no
  longer get worse unnoticed: a test that passed before and does not now stops the build (a newer Kit that only renames a test is a
  warning, not a stop). The PDFium version is checked for agreement in its five places, with its checksums, and its age is reported
  once it is older than 56 days and a newer build exists (a note, never a stop). The source archive of a release is made from the
  tagged commit with `git archive`, so it holds exactly the tracked files. (RFC 054)

### Changed

- **A search now starts where you are.** The view goes to the first match that is not entirely above the top of the view, and
  the status line shows its position; until now a search only marked the pages. `Enter` in the search field steps to the next
  match when the word has not changed since the search (a changed word searches again, as before; the **Search** button always
  searches again).

- **Auto columns follow the room the page grid has.** With **Auto**, the number of pages per row follows the width of the grid
  itself, not of the window at the moment the document opened: it changes when you resize the window and when you open or close the
  outline panel (which takes room from the grid). The tiles are re-flowed once, about a fifth of a second after the width stops
  changing, not while you drag; the page you were looking at stays in view, and a page that has the keyboard focus stays in view.
  **Fixed** keeps your number. Shown on the Linux test stand; not yet tried on Windows or macOS. (RFC 041)

- **Tiles that are scrolled into view appear sooner.** A tile that had finished drawing while you scrolled was often thrown away and
  drawn again; a scroll no longer does that, so the view you stop on is complete without those second draws. Measured on the Linux
  test stand; not yet timed on a real desktop. (RFC 049)

- **Screen readers: several small things said more truthfully.** In **Settings**, the title checkbox is read as its label, its state and
  its help once, without the word "panel". In the zoom view, the zoom buttons at the ends of the range (50 % and 800 %) and the
  **Previous** and **Next** page buttons at the first and the last page stay focusable and say that they are at their limit; the
  focus no longer jumps to **Close** when you press one of them there. The zoom scale is announced as "Zoom 330%" once for each change, and the
  visible "Zoom" label is no longer read a second time. Checked on the Linux test stand with the Orca screen reader and its
  accessibility tree; no real screen reader has judged them yet (the stand's Orca does not speak live announcements, and NVDA on
  Windows has not been tried).

- **The first window title is in the chosen language; the Search button is the size of the buttons beside it; macOS wording.** With
  the interface language set to Japanese, the window's title bar started in English and changed once the page had loaded; it now
  starts in the chosen language (read from the code; not yet seen in a title bar). The **Search** button had grown larger than the
  other buttons of its row by mistake; it now matches them (a little smaller). The README and the installation page now say plainly
  that the macOS builds are built and tested by the project's continuous integration, and that nobody on the project has tried them by
  hand.

### Fixed

- **The window no longer gets smaller from one start to the next.** The saved window height was taken from the page area, which is
  smaller than the window, and it was overwritten when a document was scrolled; so each session that scrolled could start a smaller
  window than the last (found in 2.0.2, and present in 2.1.0 and 2.1.1; the first value written could also be the 1200 × 800
  default). What is saved now is the window's own size, written once, about a second after the size has stopped changing, and
  nothing is written before the size is known. Opening or closing the outline panel changes the grid, not the window, and writes
  nothing. A window that has already become too small must be made large once by hand. Shown on the Linux test stand; **not yet
  checked on a real desktop**. If your window grows or shrinks by itself from one start to the next, please report it.


---

## [2.1.1] - 2026-12-12

### Security

- **The bundled PDF engine (PDFium) is updated from `chromium/7920` to `chromium/8206`. Please update.** The old build lacked
  security fixes published after it, among them CVE-2026-121113: a crafted PDF could corrupt memory while a page was drawn. The app
  does not sandbox PDFium. The update also carries the fixes for CVE-2026-121179, CVE-2026-147964 and CVE-2026-147995, which, as far
  as we can tell, this app cannot reach.

## [2.1.0] - 2026-12-11

### Added

- **The Microsoft Store workflow checks the package before it is uploaded (RFC 047).** A static check of the
  package (identity, version, logos and their sizes, capabilities, no debug files) must pass before the package is
  built; the same check on the finished package and, where the runner has it, the Windows App Certification Kit
  are reported without failing the build.
- **The Microsoft Store workflow can build a QA copy for installing on a test machine (RFC 047).** Started by hand with
  the new `qa_package` input, it adds the artifact `pdf-tile-viewer-msix-QA`, signed with a throw-away certificate; the
  package for submission is unchanged, and the install steps are in `release-qa.md`.
- **The Release workflow can be started by hand for a build-only run.** It builds and checks everything a release
  contains (licences, the four platform archives, the source archive, the asset check, the release notes) without a
  tag and without publishing anything, so release changes are tested in this repository before the tag.
- **The Linux archive contains `lib/libxdo.so.3` (RFC 045)**, with its licence in `lib/LICENSE-xdotool`, and the
  program finds it there. `installation.md` now lists the system libraries that remain yours (GTK 3, WebKitGTK 4.1,
  `libX11`, `libXtst`, `libXinerama`, `libxkbcommon`) with package names for Debian/Ubuntu, Fedora and Arch, and
  states the glibc the archive needs.

- **Every program archive (Linux, Windows, macOS) and the Store package include `THIRD-PARTY-LICENSES.txt`
  (RFC 046).** Next to `LICENSE` and `NOTICE`, it lists the open-source Rust libraries of that build (name, version,
  licence), reproduces each licence text with its copyright notice, and carries PDFium's own licence files; the
  Microsoft Store package also carries the notice for the Visual C++ runtime files it contains. It is generated for
  each release target from `Cargo.lock`, so it matches what the build contains. `NOTICE` now says where to find it.

- **A Settings screen (RFC 044).** The **Settings** button (a gear and the word, on the start screen and in the
  viewer toolbar) opens a small dialog where you can choose the interface language (*System default*, *English*,
  *日本語*), choose whether the window title shows the full file path, show the settings file, and reset all
  settings after one question. A change applies and is saved at once; an open document stays open with its scroll
  position and zoom. It follows the same keyboard and screen-reader rules as the other dialogs (the three languages are
  one `Tab` stop, and the arrow keys move between them), and no shortcut key opens it.

### Changed

- **The viewer's *More controls* button shows `⋯` instead of a gear** (columns, page numbers and go to page; its
  name is unchanged), so the gear now means **Settings** and nothing else.
- **`0` resets the zoom to the default scale (1.0).** It used to return to the zoom the app had at launch (the
  value from the settings file, which every zoom change overwrites); the target is now one fixed value.
- **`Escape` no longer leaves the document (RFC 033 § 12).** With a document open and nothing else open (no
  dialog, zoom overlay, search or outline panel, zen mode), `Escape` now does nothing; it used to return to the
  start screen. The **Back** button is the way to the start screen. `Escape` still closes exactly one layer per press.
- **A damaged settings file is reported and kept (RFC 031).** A `settings.json` that cannot be read is moved aside
  as `settings.corrupt-<seconds>.json` (never overwriting an earlier one; the newest three are kept), the app
  starts with default settings, and a notice with a **Show the settings file** button says so once. Before, the file
  was silently renamed to `settings.json.bak` (a second one replaced the first) and nothing was shown.
- **Settings keep keys the program does not know (RFC 031).** Saving a setting now merges into the existing file
  instead of rewriting it from the program's own fields, so keys written by a newer version or by hand survive, and
  `schema_version` is never lowered. A file saved by a newer version is used as it is and reported once.
- **Settings are written safely (RFC 031).** The new file is written next to the old one, flushed to disk and then
  put in place in one step; on Linux and macOS it is readable by its owner only.
- **A `ui.locale` that is not a language tag** (empty, digits, a value with a space, longer than 35 characters) now
  uses the system language and says so once, instead of silently giving English.
- Dependency updates by lockfile only: `serde_json` 1.0.154 → 1.0.157 (RUSTSEC-2026-0649, -0650); `serde`,
  `serde_core` and `serde_derive` 1.0.229 → 1.0.230 and `pin-project-lite` 0.2.17 → 0.2.19 (the earlier versions
  were withdrawn from crates.io).
- **The Microsoft Store package contains `LICENSE` and `NOTICE`**, which its other files refer to, and of the
  Visual C++ runtime exactly the three files its notice names (`vcruntime140.dll`, `vcruntime140_1.dll`,
  `msvcp140.dll`). It used to carry every file of Visual Studio's runtime folder (ten), and a second copy of them
  next to `pdfium.dll`, which uses none of them.

### Fixed

- **The focus ring of the viewer's top toolbar is complete.** The bar below it covered the lower edge of the ring
  of a focused button.
- **The page no longer shifts when the language changes** with the search panel closed: the viewer's toolbar and
  control bar now have the same height in English and Japanese.
- **The Microsoft Store package declares its architecture, x64.** Its manifest had none (neutral) although every file in
  it is 64-bit-only, which the Windows App Certification Kit fails; the manifest now says `x64`, and the pre-submission
  check requires it.

- **A second document opened in the same session now uses the last zoom, columns and page-number choice.** The
  choices were saved to the settings file but the running app kept the values it started with, so a document opened
  after another one in the same session started with the old zoom.
- **`ja_JP` and similar language tags (RFC 031).** `ui.locale` set to `ja_JP`, `ja_JP.UTF-8` or any other
  spelling of Japanese was treated as English; case, `_` and `-`, and `.encoding` / `@modifier` suffixes are now
  handled as they are for the `LANG` variable.
- **Settings save errors are no longer ignored (RFC 031).** When a changed setting (scale, columns, page numbers,
  window size) cannot be saved, a notice says so and that the change stays in effect until the app is closed; it
  used to look as if the choice had been kept.
- **The Linux archive starts on distributions whose `libxdo` has another soname (RFC 045).** On Arch Linux (which
  ships `libxdo.so.4`) the archive stopped with *error while loading shared libraries*; it now brings its own
  `libxdo.so.3`. (Confirmed on Arch Linux: the archive starts and works in English and in Japanese.)

### Documentation

- The Settings Reference describes the Settings screen; the FAQ answer about the language names it.
- The Settings Reference lists the keys that are ignored by the application (`privacy.persist_recent_files`,
  `privacy.include_full_paths_in_diagnostics`, `viewer.zoom_overlay_alpha`, `advanced.diagnostics_enabled`,
  `window.maximized`) in their own section instead of among the working keys, and describes the accepted
  language tags, the damaged-file behavior and how a save works. The keyboard shortcuts page drops the
  "nothing open returns to the dashboard" row.

---

## [2.0.2] - 2026-12-07

### Fixed

- **Page geometry (RFC 034).** Search highlights, text selection areas and link areas on pages with a `/Rotate`
  of 90°, 180° or 270°, or with a crop box that does not start at the origin, are now placed correctly (they were
  computed for upright, uncropped pages only). One place in the engine converts all page geometry, including link
  and outline destination coordinates, to the displayed page. Pages whose geometry PDFium reports inconsistently
  (for example unusual page-size settings) are still shown; only their overlays are omitted, never misplaced.
- **Keyboard (RFC 033).** Typing `z`, `0`, `-`, `+` or `=` in the search box, the jump-to-page or columns field, or
  the password field no longer changes the zoom or toggles zen mode; keys pressed in the zoom overlay or in a
  dialog no longer reach the tile grid underneath; one `Escape` closes exactly one layer (dialog, zoom overlay,
  search, outline, zen) and never also leaves the document. `Escape` with nothing open still returns to the
  dashboard in this release (that step is planned for 2.1.0).
- **Focus (RFC 033).** Dialogs and the zoom overlay now keep the keyboard and the focus: focus moves into the
  layer, `Tab` stays inside, the page behind is inert while it is open, and the focus returns to where it was when
  it closes (to the *Open PDF…* button when the password prompt was opened from the dashboard). The search and
  outline panels and leaving zen mode follow the same rules; focus used to be lost on the page body, which made the
  keyboard inert.
- **Closing a document releases it (RFC 035).** Returning to the dashboard or opening another file used to leave
  the native PDFium document, its text and link data and its cached page images in memory for the rest of the
  process; one session owner now closes everything, and results that arrive after the close are refused by every
  cache. The page-image cache is now a true least-recently-used cache that evicts images of other documents first.
- **Tiles follow the scale (RFC 035).** After changing the scale, tiles that were already rendered are re-rendered at
  the new scale (they used to stay blurry until the document was reopened); the old image stays visible until the
  sharper one arrives. The zoom overlay likewise keeps the previous image while the next scale renders instead of
  flashing blank.
- **Memory while scrolling (RFC 040).** Rendered pages are kept only within about two screen heights of the view
  (and at most 80 at a time); pages further away are released and show the loading placeholder when you scroll back
  to them. In our measurements on Linux, a 100-page image-heavy document used about half the memory after
  scrolling to the end and back; long text documents improved much less, because the web view's own memory is not
  reduced by this change.
- **Messages (RFC 037).** A failed search, a page that cannot be rendered, a file manager that cannot be opened, an
  outline that cannot be read and a wrong page number in "Go to page" each show a plain, localized sentence in
  English or Japanese; internal text (`SearchFailed("…")` and similar) is no longer shown. "1 match" / "N matches"
  use the right form.
- **Accessibility (RFC 037).** Icon buttons, the tile-size slider and the page-number fields have names; results and
  errors are exposed as live regions; the viewer has a main landmark (also in zen mode); the window title and the
  page language follow the interface language and the open document.
- **Interface language (RFC 043).** The interface now follows the operating system's language on Windows, macOS and
  Linux. It used to be English unless the `LANG` environment variable said otherwise, which Windows and macOS do
  not set, so a Japanese system showed English. `LANG` still decides first when it is set to a real locale, and
  `ui.locale` still overrides everything. Also fixed: `LANG=ja_JP.UTF-8` (the usual spelling) now selects Japanese;
  only `ja` and `ja-…` were recognised before.
- Dependency advisories fixed by lockfile-only updates: `crossbeam-epoch` 0.9.18 → 0.9.21 (RUSTSEC-2026-0204),
  `webbrowser` 1.2.1 → 1.2.5 (RUSTSEC-2026-0257), `wayland-scanner` 0.31.10 → 0.31.11 and `quick-xml` 0.39.4 →
  0.41.0 (RUSTSEC-2026-0194, -0195); `serde_json` 1.0.150 → 1.0.154; `cookie` 0.18.1 → 0.18.3
  (RUSTSEC-2026-0594) and `url` 2.5.8 → 2.5.9 (RUSTSEC-2026-0592).

### Changed

- The columns control is now **Auto | Fixed** with a number field for Fixed (it used to be impossible to reach
  Fixed from Auto). Switching to Fixed starts at the number of columns shown at that moment.
- The toolbar's search button is now named "Find in document" (its tooltip and accessible name; it used to be
  "Search", the same as the button inside the panel). A search for fewer than two characters now says so instead of
  doing nothing.
- **Build and release process (RFC 036).** The PDFium library that builds download is verified against pinned
  SHA-256 values and the download fails if they differ; the Rust toolchain is pinned; dependency advisories
  (`cargo deny`) block CI; workflows use least privilege and commit-pinned actions; release versions and tags are
  checked against each other, the release assets are checked before publication, and the GitHub release notes are
  taken from this file.
- The Microsoft Store package manifest declares Japanese (`ja-JP`) next to English (`en-US`) as a supported
  language.
- Dependency updates are no longer proposed by a weekly bot (Dependabot version updates removed); advisories are
  checked by `cargo deny` on every push and at release time, and a pinned action is updated by hand when needed.
- New dependency: `sys-locale` (MIT OR Apache-2.0), used to read the system language. Routine dependency updates
  (lockfile only): Dioxus 0.7.9 → 0.7.10, `serde` 1.0.228 → 1.0.229 (adds `syn` 3 as a build-time dependency of
  `serde_derive`), `futures-*` 0.3.32 → 0.3.34.

### Documentation

- Clarified what v2 does **not** include. PDF Tile Viewer 2 has no Ctrl + drag
  panning, no zoom-overlay background lock, and no zoom-overlay transparency
  control; these v1 behaviors were intentionally not carried over. Earlier
  "feature parity with v1.1.x" wording meant the core workflow (open, tile grid,
  scale, search, zoom, zen mode), not every v1 gesture. Removed the Ctrl + drag
  claim from the READMEs.
- Settings reference: the keys `privacy.persist_recent_files`,
  `privacy.include_full_paths_in_diagnostics`, `advanced.diagnostics_enabled`,
  `window.maximized` and `viewer.zoom_overlay_alpha` exist in the file schema but are
  **reserved and not functional** in 2.x; in particular, setting
  `privacy.persist_recent_files` to `true` has no effect.
- Added the versioning policy (contributor guide), linked the privacy policy from
  the READMEs, and corrected documentation drift (platform list, RFC index, roadmap,
  architecture notes).
- Installation guide: the prebuilt Linux package needs GTK 3, WebKitGTK 4.1 and `libxdo` (Ubuntu name
  `libxdo.so.3`) at run time; on distributions with another `libxdo` version, build from source.
- `NOTICE` now names the one MPL-2.0 component that is shipped (`option-ext`, through `dirs`) with where its
  source is available; the licence policy (permissive and MPL-2.0 accepted, GPL/LGPL/AGPL never) is written next to
  the allow-list in `deny.toml`.
- Keyboard shortcuts reference rewritten around layers ("Escape closes one layer") and checked against the code
  by a test; new FAQ entries (language, loading placeholder on far pages); a note in the search guide that
  highlights may be missing on pages with unusual page-size settings; release QA checklist extended (focus and
  layers, names and messages); architecture overview and the "Lessons for Dioxus Desktop Apps" chapter updated.

---

## [2.0.1] - 2026-10-24

### Fixed

- The application no longer aborts when the scale shortcuts `+`, `=`, `-` or
  `Ctrl` + scroll are used in the viewer (RFC 039).

### Added

- Documentation: release QA checklist, the signal borrow rule in the
  contributor guide, and the "Lessons for Dioxus Desktop Apps" chapter.

---

## [2.0.0] - 2026-07-14

### Added

- Added PDF outline/bookmark navigation and zoom-overlay PDF link activation
  (RFC 026). Internal document links navigate in-app; external URI targets are
  inspectable and copy-only.

### Fixed

- Centered icon-only toolbar buttons in the main viewer.
- Bundled Visual C++ runtime DLLs app-locally in the Microsoft Store MSIX
  artifact and removed the unavailable `Microsoft.VCLibs.140.00.UWPDesktop`
  framework dependency from the manifest.
- Trigger the Microsoft Store MSIX workflow from successful `release.yml`
  completion so releases created by Actions with `GITHUB_TOKEN` still produce
  the Store artifact automatically.
- Updated the macOS x64 release job to use the current Intel macOS GitHub
  Actions runner label instead of the stale `macos-13` label.

---

## [2.0.0-beta.11]

### Added

- Added a password prompt workflow for password-protected PDFs, including
  retry/cancel behavior, transient password handling, and fixture-backed
  PDFium smoke coverage.

---

## [2.0.0-beta.10]

### Fixed

- Hardened encrypted/password-protected PDF detection by mapping PDFium's
  typed password error directly, with fixture-backed smoke coverage.

---

## [2.0.0-beta.9]

### Added

- Added an RFC 018 packaged-artifact smoke gate. Release archives are extracted
  after compression and checked with production bundled-resource PDFium
  resolution before upload.
- Added smoke self-tests for malformed package archive layouts.

### Fixed

- Moved remaining obvious hardcoded user-visible app strings into the i18n
  catalog and wired the app catalog completeness tests.
- Corrected bundled-PDFium user documentation so official release archives are
  described as self-contained, with source-build PDFium setup kept separate.
- Corrected the FAQ entry for `privacy.show_full_path_in_title`; the setting
  is wired to the window title and remains opt-in for privacy.
- Corrected contributor test-layout documentation to prefer co-located module
  tests and reserve crate-level `tests/` for integration boundaries.

---

## [2.0.0-beta.8]

### Added

- Restored best-effort PDF text selection and copy in the single-page zoom
  overlay (RFC 023). The tile grid remains bitmap/search-overlay only.
- Added a PDFium-backed text-layer extraction path, serialized through the PDF
  engine worker, with domain-owned text segments and page-space bounds.
- Added a memory-only text-layer service cache keyed by document, generation,
  and page, with stale-result suppression for closed document sessions.

### Fixed

- Added request guards for zoom overlay bitmap and text-layer results so rapid
  page navigation or zoom changes do not apply stale asynchronous results.
- Kept zoom text spans, search highlights, and the rendered page bitmap aligned
  by using one natural-size rendered page coordinate system.

---

## [2.0.0-beta.7]

### Fixed

- Aligned all PDFium pins to the current `bblanchon/pdfium-binaries` release:
  `chromium/7920` is now used consistently by CI, release, MSIX, and local
  fetch/package helpers.
- Cleared the current `cargo clippy --workspace --all-targets -- -D warnings`
  findings across library crates and GUI glue.
- Improved the missing-PDFium boot error so packaged users get install/archive
  recovery guidance before low-level diagnostic details.
- Aligned resource-root resolution with release archives that place the binary
  under `bin/` and bundled PDFium under top-level `resources/`.

---

## [2.0.0-beta.6]

### Added

- **NOTICE**: PDFium is licensed under the BSD 3-Clause License
  ("Copyright 2014 The PDFium Authors"), not Apache 2.0.
  `pdfium-render` is MIT OR Apache-2.0 (Alastair Carey). Dioxus is MIT OR
  Apache-2.0. NOTICE now lists all three with accurate license statements.
- **GitHub Actions CI** (`.github/workflows/ci.yml`): rustfmt check,
  `cargo check --workspace`, library/service unit tests, and engine smoke
  tests against the pinned PDFium — on every push to `main` and every PR.
- **GitHub Actions release** (`.github/workflows/release.yml`): triggered by
  a semver tag (no `v` prefix). Builds the RFC 014 artifact matrix (Linux x64, Windows x64,
  macOS arm64, macOS x64), each with its bundled PDFium, runs the package
  verification smoke test per platform, builds a source archive, and
  publishes a GitHub Release. Pre-release tags (`-alpha`/`-beta`/`-rc`) are
  marked as GitHub pre-releases.
- **Microsoft Store MSIX workflow** (`.github/workflows/msix-store.yml`):
  manual (`workflow_dispatch`) pathway that builds the Windows binary with
  bundled PDFium, stages the package via `ci/stage-msix.sh`, runs `makeappx`,
  and produces a `.msix` artifact for Partner Center. Optional `signtool`
  signing when cert secrets are present. Store submission stays manual.
- **`ci/stage-msix.sh`**: assembles the MSIX package root and substitutes the
  `@VERSION@` placeholder in `AppxManifest.xml` with the semver core + revision.
- `AppxManifest.xml`: replaced the stale `1.1.2.0` version with a `@VERSION@`
  placeholder resolved at build time.
- Documented both release pathways (executable build vs Store MSIX) in
  `docs/src/contributors/dev.md`.

### Fixed

- **`open_action` warning** (`app.rs:113`): the `settings: Signal<AppSettingsV1>`
  parameter was unused after the beta.5 dead-code cleanup. Removed from the
  function signature and both call sites.

### Changed — test structure

All three library crates that had a monolithic `src/tests.rs` + `src/tests/`
pattern now use per-module co-location as required by the project rules
(`src/some_mod.rs` → `src/some_mod/tests.rs`):

- **`domain`**: `document`, `layout`, `search`, `settings` tests each live
  beside their module. Centralised `src/tests.rs` + `src/tests/` removed.
- **`app_services`**: `document_service`, `engine_boot`, `history_service`,
  `render_service`, `settings_service` tests co-located. Centralised files
  removed. `src/` is now as clean as `domain/src/`.
- **`packaging`**: `pdfium_bundle` tests moved to `src/pdfium_bundle/tests.rs`.
  `src/tests.rs` removed.

`pdf_engine/tests/smoke.rs` is a crate-level integration test (standard Rust
`tests/` directory) — that structure is correct and was not changed.

---

## [2.0.0-beta.5]

* Codebase housekeeping.
* `packaging/windows`: App manifest and assets for Microsoft Store publish.

---

## [2.0.0-beta.4]

Codebase housekeeping.

---

## [2.0.0-beta.3]

Source archive format.

### Changed

- **Source archive format** (takes effect from this release onward):
  - Archive name: `pdf-tile-viewer-vX.X.X.tar.gz` (added `v` prefix).
  - Archive root: `pdf-tile-viewer-vX.X.X/` containing files directly —
    no more nested `pdf-tile-viewer/` subdirectory.
  - `ci/archive-source.sh` added as the canonical source-archive builder;
    uses GNU tar `--transform` to rename the top-level directory.
  - `ci/package-linux.sh` updated with the same naming convention for
    binary release artifacts.

---

## [2.0.0-beta.2]

Performance hardening (M9), RFC lifecycle completion (M10),
documentation audit, window title/size persistence, and code-quality fixes.

### Performance and large-document hardening (M9)

- **Viewport-based render scheduling** (`screens/viewer/render.rs`): only
  visible and near-visible tiles (within a 600 px prefetch margin) are
  scheduled; distant tiles stay `Pending` until scrolled into view.
- **Scroll tracking**: `onscroll` on the tile-grid container updates
  `scroll_y` and `viewport_height`, re-triggering the scheduler on each
  scroll event.
- **Viewport height measurement**: `eval("return window.innerHeight")` on
  mount; combined with `window.innerWidth` for accurate layout.
- **Settings-wired cache budget**: `advanced.render_cache_budget_mb` now
  propagates to `RenderService::new(engine, budget)`.
- **50-page benchmark fixture** and 2 new engine smoke tests (7 total).
- **`viewer.rs` module split**: render scheduling extracted to
  `screens/viewer/render.rs` (both files under 200 ELOC).

### RFC lifecycle completion (M10)

- All 17 migration RFCs moved `rfcs/proposed/` → `rfcs/done/` with
  `status: Implemented`.
- `rfcs/README.md` rewritten with all-implemented index and milestone
  cross-references.

### Window title and size (RFC 008/016)

- **Window title** respects `privacy.show_full_path_in_title`: default
  shows `<filename> — PDF Tile Viewer`; `true` shows the full path.
  Implemented via `document::Title` (dioxus-document).
- **Window size save**: viewport dimensions written to
  `settings.window.width/height` when measured on document open.
- **Window size restore**: `main.rs` uses `LaunchBuilder::with_cfg` +
  `Config::new().with_window(WindowBuilder::new().with_inner_size(...))`
  to restore the last-used size at launch.

### Code-quality

- `zoom_overlay/util.rs` sub-module extracted (`png_dimensions`,
  `zoom_highlight_rects`); `zoom_overlay.rs` now 295 ELOC (under the
  300 soft limit).

### Documentation audit

Comprehensive review of all docs against the codebase. Corrections in:
`README.md`, `features.md`, `settings.md`, `shortcuts.md`, `faq.md`,
`testing.md`, `installation.md`, `tile-grid.md`, `search.md`,
`opening.md`, `architecture.md`. Key fixes: stale version references,
removed unimplemented shortcuts (`Ctrl+O/F`, `G`), marked schema-only
settings clearly, updated test counts (58).

---

## [2.0.0-beta.1]

Zoom overlay (M7) and release packaging infrastructure (M8).
This milestone achieves feature parity with the original v1.1.x
Tauri + SvelteKit application (minus multi-tab and per-document state).

### Added — Zoom Overlay (RFC 012)

- **`app/components/zoom_overlay.rs`**: click any tile → full overlay with
  dimmed backdrop, high-resolution page render at `viewer.zoom_overlay_scale`
  (default 2.7×), scale ±, prev/next/first/last navigation, RFC 011 highlight
  overlays, `autofocus` on close button, stop-propagation on panel click.
- **Keyboard shortcuts** (RFC 012 §9 / RFC 013 §8): Escape close,
  ←/→/PageUp/PageDown navigate, Home/End, +/- scale.
- Escape key priority order in viewer: zoom overlay → search panel →
  zen mode → back to dashboard.
- `png_dimensions()` helper reads the IHDR chunk without full decode for
  correct coordinate transform scaling.

### Added — Release Packaging (RFC 014)

- **`packaging/src/build_info.rs`**: `BuildInfo` struct populated at
  compile-time (`env!("CARGO_PKG_VERSION")`, `option_env!("VERGEN_GIT_SHA")`,
  `env!("TARGET")`); short_version() for diagnostics display (RFC 014 §8).
- **`crates/packaging/build.rs`**: re-exports the `TARGET` triple as
  `CARGO_ENV_TARGET` for use in `BuildInfo`.
- **`ci/package-linux.sh`**: full packaging pipeline — release build,
  staging directory with binary + bundled PDFium + docs, engine smoke test,
  `.tar.gz` archive output (RFC 014 §7).

### Changed

- `zoom_page: Signal<Option<PageIndex>>` in viewer drives overlay open/close.
- Tile click callback wired: `on_tile_click: Some(Callback::new(…))`.
- Search highlights passed into zoom overlay for RFC 011 alignment in zoomed view.

---

## [2.0.0-alpha.4]

Text search with page markers and highlight coordinate overlays (M6).

### Added

- **Search panel** (`app/components/search_panel.rs`): floating search bar
  with text input (Enter or Search button), Clear button, match summary
  ("N matches / Np"), compact matched-page range display ("1, 4–6, 10"),
  and Searching/NoResults/Failed states (RFC 010 §8). Toggled by 🔍
  button in the viewer header; Escape closes it.
- **Page-level search markers** (`tile_grid.rs`): matched tiles receive an
  accent-coloured border and a badge showing the match count (RFC 010 §7).
- **Highlight coordinate overlays** (RFC 011): semi-transparent yellow
  `<div>` overlays positioned over each match rectangle. Coordinates are
  extracted from PDFium's `PdfPageTextSegment::bounds()` and converted
  from PDF bottom-left space to image-pixel space via
  `page_rect_to_image_rect` (RFC 011 §6–§7).
- **RFC 011 domain types** (`domain/search.rs`): `PageCoordinateSpace`,
  `PageRect`, `TextHighlight`, `PageHighlightSet`, `SearchHighlightSet`.
- **RFC 011 transform functions** (`domain/layout.rs`):
  `page_rect_to_image_rect` and `image_rect_to_tile_rect` with full test
  coverage (4 new tests: y-axis flip, identity pass-through, scale, offset).
- **`search_document_with_highlights`** in both `pdf_engine/search.rs` and
  `pdf_engine/worker.rs`: single PDFium pass returning page summaries +
  match rects together.
- `EngineHandle` now implements `PartialEq` via an `Arc<()>` identity token
  (required by Dioxus `#[component]` props).
- 6 new i18n message keys (Search, Clear, Placeholder, Summary, NoResults,
  Searching) in English and Japanese.
- Total: **56 tests** (up from 52); all passing.

---

## [2.0.0-alpha.3]

Drag-and-drop, settings persistence, viewport measurement, zen mode,
keyboard shortcuts, reveal-in-file-manager (M5).

### Added

- **Drag-and-drop** (`app/components/drop_zone.rs`): reusable `DropZone`
  component accepting a single dropped PDF via HTML5 ondrop with Wry
  native path injection (RFC 002 §5.2). Rejects multiple files with a
  clear error toast; shows visual `drag-over` highlight.
- **Settings persistence** (RFC 008 §8): scale, pages-per-row, and
  show-page-numbers are written back to `AppSettingsV1` and saved on
  every viewer-control change (immediate save; debounce deferred to M6).
- **Viewport width measurement** (RFC 005→M5): `eval("return window.innerWidth")`
  called on viewer mount; result feeds the layout engine so tile columns
  adapt to the actual window width instead of the 1200 px placeholder.
- **Reveal in file manager** (RFC 002 §9): "📂" button in the viewer
  header calls `app_services::platform::reveal_in_file_manager`. Shows
  inline error if the OS command fails.
- **Zen mode** (RFC 013 §5–§7): `Z` key toggles full-screen tile view;
  controls and header are hidden; a floating `×` exit button stays
  visible. `Escape` exits zen mode (or navigates to dashboard when not
  in zen).
- **Keyboard shortcuts** (RFC 013 §8): `+`/`=` scale up, `-` scale
  down, `0` reset scale to default, `Z` toggle zen, `Escape` exit zen /
  back to dashboard. Viewer container is focusable (`tabindex="0"`) with
  a visible focus ring.
- `SettingsStore` provided via Dioxus context so the viewer can save
  without prop-drilling.
- 5 new i18n message keys (`ErrMultipleFilesDropped`, `DropZoneHint`,
  `RevealInFileManager`, `ZenModeEnter`, `ZenModeExit`) in both English
  and Japanese catalogs.
- `HasFileData` trait import resolved for `DragData::files()` in Dioxus
  desktop drop events.

### Changed

- `Dashboard` component gains `on_open_path` callback and `last_error`
  signal for drop-zone error display and history-item re-open.
- `app.rs` refactored: `open_action` handles both picker (no path) and
  direct path (drag/drop, history re-open) in a single function.
- Drop zone visual polish: dashed border, `drag-over` highlight, focus
  rings on all interactive elements (RFC 013 §9).

---

## [2.0.0-alpha.2]

Tile grid renderer, lazy page rendering, and viewer controls (M4).

### Added

- **Tile grid** (`app/components/tile_grid.rs`): all document pages rendered
  as absolute-positioned tiles in a scroll container, sized by the layout
  engine (RFC 006). Shows a loading pulse animation while rendering, an error
  state on failure, and optional per-tile page-number labels.
- **Render service** (`app_services/render_service.rs`): `RenderCache` (LRU,
  budget-aware, generation-eviction, 6 new unit tests) and `RenderService`
  wrapping `EngineHandle`. Cache is provided via Dioxus context and shared
  across all spawned render tasks (RFC 007).
- **Lazy render scheduling** (RFC 007 §8): on viewer mount and scale/mode
  change, `render_gen` is bumped; `use_effect` spawns one async task per tile.
  Tasks guard-check the generation on completion to silently discard stale
  results (Appendix A §8).
- **Viewer controls** (`app/components/viewer_controls.rs`): scale slider with
  ± buttons (RFC 008 §9.1), auto/fixed pages-per-row toggle (RFC 008 §9.2),
  page-number visibility checkbox, jump-to-page with one-based validation and
  JS `scrollIntoView` (RFC 008 §9.3).
- **Ctrl+scroll** wheel binding on the tile grid container rescales tiles.
- **`dioxus::document` feature** enabled for JS `eval` support (jump-to-page).
- `PartialEq` added to layout domain types (`TileLayout`, `TileRow`,
  `PageTileLayout`, `TileLayoutInput`, `ViewerScale`) required by Dioxus
  `#[component]` props and `use_memo`.

### Changed

- Viewer screen (`app/screens/viewer.rs`) fully rewritten to use the tile grid;
  page-1 data-URI preview retained as fallback only.

---

## [2.0.0-alpha.1]

Complete architectural migration from the Tauri + SvelteKit + PDF.js stack
to a Rust-first Dioxus Desktop application backed by a serialized PDFium
engine worker. This release implements the **RFC 005 vertical slice**:
open a local PDF and display the rendered first page.

### Architecture

- New Cargo workspace: `domain`, `pdf_engine`, `app_services`, `packaging`,
  `app` (RFC 001).
- `domain` crate: pure Rust types — document sessions, render requests,
  search results, settings schema, tile-layout model (RFCs 002, 005–010).
- `pdf_engine` crate: PDFium binding, serialized engine worker (`EngineHandle`
  + dedicated OS thread), page rendering to PNG, non-mutating text search
  (RFCs 003, 004, 005, 010).
- `packaging` crate: app-directory policy, PDFium resolution rules (production
  loads only from `resources/pdfium/<platform>/`; RFC 016 §6).
- `app_services` crate: file intake validation (RFC 002 §7), engine bootstrap,
  settings persistence with backup-on-corruption (RFC 008 §11), session
  history with dedupe-to-top (RFC 009), platform file picker and
  reveal-in-file-manager (RFC 002).
- `app` crate: Dioxus 0.7 desktop shell — dashboard and viewer screens,
  provisional page-1 PNG preview (RFC 005).

### Internationalization

- RFC 017 i18n layer: closed `MessageKey` enum, complete English reference
  catalog, Japanese translation with automatic fallback to English.

### Testing

- 51 unit tests covering RFC specifications across all library crates.
- 5 engine smoke tests (RFC 015) exercising open / geometry / render /
  search / close against the then-pinned real PDFium binary; gracefully skipped
  when PDFium is not available (`PDF_TILE_VIEWER_PDFIUM_DIR` unset).
- `ci/fetch-pdfium.sh` fetches the pinned PDFium prebuilt binary.
- `fixtures/generate_fixtures.py` produces deterministic hand-built PDF
  test fixtures without third-party dependencies.

### Known gaps (planned in subsequent milestones)

- Tile grid renderer, lazy page cache, and scale controls (RFC 006/007, M4).
- Full search UI with coordinate-based highlights (RFC 010/011, M6).
- Drag-and-drop, multi-page navigation, jump-to-page (RFC 002/013, M5).
- Zoom overlay and zen mode (RFC 012/013, M7).
- Bundled/embedded PDFium packaging (RFC 014/006, M8).
- Password-protected PDF support (deferred, noted in RFC 002).

---

## [1.x] (previous Tauri + SvelteKit releases)

See the v1 branch for the changelog of the Tauri + SvelteKit + PDF.js
application. The v2 rewrite preserves feature parity as its target but
does not share source history with v1.
