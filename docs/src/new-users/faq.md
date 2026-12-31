# FAQ

**Does the app send my PDFs anywhere?**

No. PDF Tile Viewer is strictly local-first. Your files are read from disk
and never leave your machine. See the [Privacy Policy](https://github.com/nabbisen/pdf-tile-viewer/blob/main/PRIVACY.md).

**Can it open password-protected PDFs?**

Yes. When a PDF requires a password, the app prompts for it and opens the
document if the password is accepted.

Passwords are used only for that open attempt. They are not saved to settings,
session history, logs, or diagnostics, and they must be entered again in a
future app session.

**Can the title bar show the full file path?**

Privacy is safe by default — the window title uses the filename only.
If `privacy.show_full_path_in_title` is set to `true` in the settings file,
the title shows the full local file path. Full paths can reveal usernames or
folder names, so this is opt-in.

**Where are settings stored?**

In the platform config directory:
- **Linux:** `~/.config/pdf-tile-viewer/settings.json`
- **macOS:** `~/Library/Application Support/pdf-tile-viewer/settings.json`
- **Windows:** `%APPDATA%\pdf-tile-viewer\settings.json`

The file is created on the first settings change (e.g. adjusting tile scale).
If the file cannot be read on startup, the app moves it aside as
`settings.corrupt-<seconds>.json` (the newest three are kept), starts with defaults and
tells you once; see [A damaged settings file](../intermediate/settings.md#a-damaged-settings-file).

**How is the session history stored?**

By default it is not stored on disk: the list of recently opened files shown on the
dashboard is in memory for the current session only and is cleared when
the app closes. If you turn on **Remember recently opened files between runs** in Settings,
the paths of the files you open are saved on your computer and the list is there at the next start;
turning the setting off, **Clear the list** or **Reset all settings…** erases them. What is saved, and where, is described in
[The saved list of recent files](../intermediate/settings.md#the-saved-list-of-recent-files).

**What PDFium version is used?**

Official release archives bundle the platform PDFium library under
`resources/pdfium/<platform>/`, so packaged users do not install PDFium
separately. Extract the full archive and keep `bin/` and `resources/`
together in the same directory.

Source builds use the binary fetched by `ci/fetch-pdfium.sh` (currently
chromium/8206) or an explicit `PDF_TILE_VIEWER_PDFIUM_DIR`.

**What should I do if the app says the PDF engine is unavailable?**

For an official release archive, download the archive again, extract it into a
directory, and launch the app without moving `bin/` away from `resources/`.
For source builds, see the contributor development guide for PDFium setup.

**Is the application code-signed?**

No. 2.0.2 is unsigned. On macOS or Windows you may see an OS security
prompt the first time you run it.

**Why do pages far from the view show a loading placeholder?**

To keep memory use low, the viewer keeps rendered pages only near what you are
looking at (about two screen heights above and below). Pages further away are
released, and they show the loading placeholder for a moment when you scroll
back to them, then fill in again. Pages close to the view are never affected.
This lowers the memory the application itself uses while you scroll through a long
document. The web view that displays the pages may still hold more memory than
needed; improving that is planned.

**Why is the interface in English, and how do I change the language?**

By default the app follows your system: the `LANG` environment variable when it names a real
locale, otherwise the operating system's language. Japanese and English are available; any other
system language shows English. To choose a language yourself, press **Settings** (the gear button
on the start screen or in the toolbar) and pick **English** or **日本語**; the whole interface
changes at once and an open document stays as it is. **System default** goes back to following
your computer. See the [Settings screen](../intermediate/settings.md#settings-screen).

You can also set `ui.locale` to `"en"` or `"ja"` in the [settings file](../intermediate/settings.md).
Spellings such as `ja_JP` and `ja_JP.UTF-8` work too; a value that is not a language tag is ignored
and the system language is used (the app tells you once at start). See
[Language tags](../intermediate/settings.md#language-tags).
