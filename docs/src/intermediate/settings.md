# Settings Reference

Settings are stored as JSON in the platform config directory and loaded at
startup. A missing file means defaults. A file the app cannot read is kept and the
app starts with defaults (see [A damaged settings file](#a-damaged-settings-file)).
Out-of-range values are clamped silently.

The settings most people want to change, the interface language, whether the window title
shows the full file path and whether the list of recent files is kept between runs, have a
[Settings screen](#settings-screen); everything else is changed in the viewer's toolbar or in this file.

**Location:** `<config_dir>/pdf-tile-viewer/settings.json`
- Linux: `~/.config/pdf-tile-viewer/settings.json`
- macOS: `~/Library/Application Support/pdf-tile-viewer/settings.json`
- Windows: `%APPDATA%\pdf-tile-viewer\settings.json`

The file is created the first time a setting changes. Keys the app does not know
are never removed when it saves (see [How a save works](#how-a-save-works)).

---

## Settings screen

Press **Settings** (the gear button on the start screen, and in the toolbar when a document is
open) to open it. It is not offered in zen mode, and there is no keyboard shortcut for it.

| Control | What it does | Key |
|---------|--------------|-----|
| **Language**: *System default*, *English*, *日本語* | Changes the language of the whole interface the moment you choose. An open document stays open, with its scroll position and zoom. The language names are always written in their own language, so you can find yours even when you cannot read the current one. *System default* says which language it gives right now. | `ui.locale` |
| **Show the full file path in the window title** | Off (the default): only the file name is shown, so folder names do not appear in screenshots or window lists. | `privacy.show_full_path_in_title` |
| **Remember recently opened files between runs** | Off (the default): the list on the start screen is forgotten when the app closes, and nothing about it is written to disk. On: the paths of the files you open, and the folder of the last one, are saved on this computer (see [The saved list of recent files](#the-saved-list-of-recent-files)), and the list on the start screen, headed **Recent files**, is there again at the next start. Turning it on saves the list you are looking at at once. Turning it off erases the saved list; the list on the start screen stays until you close the app, and the dialog says so. | `privacy.remember_recent_files` |
| **Clear the list** | Empties the list on the start screen **and** erases the saved list, with the setting on or off. It is available while the list is not empty or a saved list exists. | — |
| **Show the settings file** | Opens the folder of the settings file in your file manager. | — |
| **Reset all settings…** | Asks once, then puts every setting back to its default, including the zoom and column choices of the viewer (an open document takes them at once) and erases the saved list of recent files. The window's size is kept. Keys the app does not know stay in the file. | all |

A change is applied and saved immediately; there is no Save button. If it cannot be saved the
dialog says so and the change stays in effect until you close the app. `Escape` closes the dialog
(or, while the reset question is shown, goes back one step); the background is not usable while it
is open.

---

## UI

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `ui.locale` | `string \| null` | `null` (system) | Force the interface language: `"en"` or `"ja"` (the [Settings screen](#settings-screen) writes these). `null` uses the `LANG` environment variable when it is set to a real locale (for example `ja_JP.UTF-8`; empty, `C` and `POSIX` do not count), otherwise the operating system's language. See [Language tags](#language-tags) for the spellings that are accepted. |

### Language tags

`ui.locale` accepts the spellings people actually write. Case does not matter, `_`
and `-` are the same, and a suffix such as `.UTF-8` or `@euro` is ignored:

| Value | Interface language |
|-------|--------------------|
| `ja`, `JA`, `ja-JP`, `ja_JP`, `ja_JP.UTF-8` | Japanese |
| `en`, `en-US`, `en_GB.UTF-8` | English |
| `fr`, `zh-CN`, any other well-formed language | English (the app has no other language) |
| `""` (empty), `"123"`, a value with a space, a value longer than 35 characters, `"C"`, `"POSIX"` | **Not a language tag:** treated as if the key were `null`, so the system language is used, and the app says so once at start |

A value that is not a language tag is left in the file as you wrote it.

---

## Viewer

These settings are saved automatically when you change the corresponding
controls in the viewer toolbar. The next document you open in the same session, and the next
session, start with the last choice. The `0` key always returns to the default scale (1.0), whatever was chosen last.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `viewer.default_scale` | `float` | `1.0` | Tile scale when a document opens (0.2–5.0). |
| `viewer.pages_per_row` | object | `{ "mode": "auto" }` | `{ "mode": "auto" }` or `{ "mode": "fixed", "value": N }`. |
| `viewer.show_page_numbers` | `bool` | `false` | Show per-tile page number labels. |
| `viewer.zoom_overlay_scale` | `float` | `2.7` | Render scale for the zoom overlay (0.2–8.0). |

---

## Privacy

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `privacy.show_full_path_in_title` | `bool` | `false` | When `true`, the window title shows the full file path instead of just the filename (also a checkbox on the [Settings screen](#settings-screen)). |
| `privacy.remember_recent_files` | `bool` | `false` | When `true`, the list of recently opened files and the folder of the last one are kept between runs (also a checkbox on the [Settings screen](#settings-screen)). It takes an act of yours in Settings: nothing else switches it on. The older key `privacy.persist_recent_files` does not (see [Keys that are ignored](#keys-that-are-ignored)). |

PDF passwords are not settings. They are never written to `settings.json` and
must be entered again when needed. With `privacy.remember_recent_files` off, the list of recently
opened files on the dashboard is kept in memory only and is cleared when the app closes.

### The saved list of recent files

Only with `privacy.remember_recent_files` on, the app writes one more file, **`recent_files.json`**,
in the application's *data* folder (not the settings folder, so that it is not copied with your
configuration files or, on Windows, to other computers with a roaming profile):

- Linux: `~/.local/share/pdf-tile-viewer/recent_files.json`
- macOS: `~/Library/Application Support/pdf-tile-viewer/recent_files.json` (macOS has one folder for both, so this is the same folder as the settings file)
- Windows: `%LOCALAPPDATA%\pdf-tile-viewer\recent_files.json`

It holds the **paths** of up to 20 files, the most recent first, and the folder the file chooser
starts in (RFC 028). Nothing else: no file name apart from the path, no page count, no time, no page
position, no search word, no password. A path that is not valid UTF-8 (possible on Linux) is not
saved. The file is readable by you only where the system allows it (mode `0600` on Linux and macOS).
It is read once, at start, and only when the setting is on; the files in it are **not** looked at
at start, so a file that has since gone shows no error until you click it ("The file could not be found.")
and stays in the list until it ages out. Entries restored at start show no page count until you open them.
A file that cannot be read as this list (damaged, from another version, too large) is treated as an empty list
and replaced the next time the list is saved; it is never copied aside.

The setting being turned off, **Clear the list** and **Reset all settings…** each erase this file; if it cannot be
erased, the dialog says so and names where the file is.

If a saved list ever remains while the setting shows off (for example because the settings file could not be saved), **Clear the list** erases it.

---

## Advanced

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `advanced.render_cache_budget_mb` | `int \| null` | `null` (256 MB) | In-memory render cache budget. Minimum enforced at 64 MB. |

---

## Window

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `window.width` | `int \| null` | `null` | The window's own inner width in logical pixels. Saved while a document is open, once about a second after the window has stopped changing size, and only when it differs from the saved value; restored at next launch. |
| `window.height` | `int \| null` | `null` | The window's own inner height, saved the same way. Scrolling, the outline panel and other changes of the page area do not change it. |

---

## Keys that are ignored

These keys exist in the settings file format, but the application does not read or
act on them in 2.x. Setting them does nothing. They are not removed, because
removing a key from a shipped format would break files that already contain it; they
are kept (and preserved when the app saves) so that a later version can use them.

| Key | Reserved for |
|-----|--------------|
| `privacy.persist_recent_files` | Replaced in 2.3.0 by `privacy.remember_recent_files`; it was never active, and still is not. The history is saved only when `privacy.remember_recent_files` is on, whatever this key says; the key stays in your file if it is there. |
| `privacy.include_full_paths_in_diagnostics` | Diagnostics. There are none yet. |
| `viewer.zoom_overlay_alpha` | A transparency control for the zoom overlay. There is none. |
| `advanced.diagnostics_enabled` | Diagnostics. There is no diagnostics panel. |
| `window.maximized` | Restoring a maximized window. The maximized state is not tracked. |

---

## A damaged settings file

The app never refuses to start because of its settings. If `settings.json` cannot be
read as settings (it is not valid JSON, it is empty, it is not an object, or a key has
the wrong kind of value), the app:

1. moves the file aside, in the same folder, as `settings.corrupt-<seconds>.json`
   (`<seconds>` is the time as Unix seconds; `-1`, `-2`, … is added if the name is
   already taken). An existing file is never overwritten.
2. starts with default settings, and
3. shows a notice once, with a **Show the settings file** button that opens the
   folder.

At most **three** such files are kept, the newest ones; older ones are deleted when a
new one is made. To recover, fix the moved-aside file and rename it back to
`settings.json` while the app is closed.

If the file was saved by a **newer version** of PDF Tile Viewer (its `schema_version`
is higher than this version's), the app uses it as it is and says so once. It does not
change the file unless you change a setting, and it never lowers `schema_version`.

If settings cannot be saved at all (no config folder on this computer, a read-only
folder, a full disk), the app says so; the change stays in effect until you close the
app.

## How a save works

- **Unknown keys survive.** A save writes the keys this version knows into the existing
  file and leaves every other key as it was, at every level. A file moved between
  versions loses nothing.
- **Keys this version knows always come from the app.** A value you edited by hand
  while the app was running is replaced by the app's value when the next setting is
  saved.
- **All or nothing.** The new file is written next to the old one and replaced in one
  step after it is on disk; if anything fails the old file is untouched. On Linux and
  macOS the file is readable by you only.
- **Two copies of the app.** Each save reads the file first and changes only the values
  that changed, so when two copies run at once the last one to save a value wins. There
  is no lock file.
