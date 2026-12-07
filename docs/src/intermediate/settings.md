# Settings Reference

Settings are stored as JSON in the platform config directory and loaded at
startup. A missing file means defaults. A file the app cannot read is kept and the
app starts with defaults (see [A damaged settings file](#a-damaged-settings-file)).
Out-of-range values are clamped silently.

**Location:** `<config_dir>/pdf-tile-viewer/settings.json`
- Linux: `~/.config/pdf-tile-viewer/settings.json`
- macOS: `~/Library/Application Support/pdf-tile-viewer/settings.json`
- Windows: `%APPDATA%\pdf-tile-viewer\settings.json`

The file is created the first time a setting changes. Keys the app does not know
are never removed when it saves (see [How a save works](#how-a-save-works)).

---

## UI

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `ui.locale` | `string \| null` | `null` (system) | Force the interface language: `"en"` or `"ja"`. `null` uses the `LANG` environment variable when it is set to a real locale (for example `ja_JP.UTF-8`; empty, `C` and `POSIX` do not count), otherwise the operating system's language. See [Language tags](#language-tags) for the spellings that are accepted. |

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
controls in the viewer toolbar.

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
| `privacy.show_full_path_in_title` | `bool` | `false` | When `true`, the window title shows the full file path instead of just the filename. |

PDF passwords are not settings. They are never written to `settings.json` and
must be entered again when needed. The list of recently opened files on the
dashboard is kept in memory only and is cleared when the app closes (see
`privacy.persist_recent_files` under [Keys that are ignored](#keys-that-are-ignored)).

---

## Advanced

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `advanced.render_cache_budget_mb` | `int \| null` | `null` (256 MB) | In-memory render cache budget. Minimum enforced at 64 MB. |

---

## Window

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `window.width` | `int \| null` | `null` | Saved on document open (measured from viewport); restored at next launch. |
| `window.height` | `int \| null` | `null` | Saved on document open; restored at next launch. |

---

## Keys that are ignored

These keys exist in the settings file format, but the application does not read or
act on them in 2.x. Setting them does nothing. They are not removed, because
removing a key from a shipped format would break files that already contain it; they
are kept (and preserved when the app saves) so that a later version can use them.

| Key | Reserved for |
|-----|--------------|
| `privacy.persist_recent_files` | Saving the history of opened files between runs (planned, with its own privacy controls). Until then the history is **never** saved, whatever this key says. |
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
