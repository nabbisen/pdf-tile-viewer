---
project: PDF Tile Viewer
document_family: 2.1 RFCs
language: English
date: 2026-12-07
status: Accepted — 2.1.0 (slice S1); not yet implemented
accepted: 2026-12-07 (owner; the owner may amend the text)
baseline: PDF Tile Viewer 2.0.2
priority: v2.1 committed
depends_on: RFC 008, RFC 016, RFC 017, RFC 043
supersedes: the 2026-07-10 text of this RFC ("evaluate replacing the storage with `app-json-settings`")
---

# RFC 031 — Settings Integrity and Recovery

## 1. Summary

Make the settings file **trustworthy**: a damaged, newer or hand-edited file produces a
defined, visible outcome; a save either succeeds or the user is told; keys the
program does not know are never silently destroyed; `ui.locale` accepts the language
tags people really write. No new dependency. The storage crate question that the
original RFC asked is answered in § 4.

This is the foundation of the Settings screen (RFC 044): a screen on top of a file
that can be silently reset would be worse than no screen.

## 2. Findings (verified in the 2.0.2 code)

| # | Finding | Where |
|---|---|---|
| F1 | A file that cannot be parsed is renamed to `settings.json.bak` and defaults are used. **Nothing tells the user.** `SettingsLoadOutcome` is returned but no caller reads it. | `app_services/src/settings_service.rs`, `app/src/app.rs` |
| F2 | A second damaged file **overwrites** the first `.bak` (rename onto an existing name): the earlier copy is lost. | `settings_service.rs` `backup_and_default` |
| F3 | Save errors are discarded (`let _ = store.save(&s)`): the toolbar looks as if a choice was kept; after a restart it is gone. | `app/src/screens/viewer/persistence.rs` |
| F4 | A save writes the whole struct: keys the program does not know (a newer version's, or hand-written) are dropped, and `sanitized()` rewrites `schema_version` to the current value, so opening a newer version's file and changing one control **downgrades and truncates it silently**. | `domain/src/settings.rs`, `settings_service.rs` |
| F5 | The temp file is written with default permissions and is not flushed before the rename; after a power loss the target can be empty. | `settings_service.rs` `save` |
| F6 | `Locale::from_tag("ja_JP")` is English: only `ja` and `ja-…` are recognised, but POSIX-style `ja_JP` is what people type. The documented value set (`"en"`, `"ja"`) is silently narrower than what the code accepts, and an unrecognisable value is silently English. | `app/src/i18n.rs` |
| F7 | `settings.md` documents three keys that do nothing (`persist_recent_files`, `include_full_paths_in_diagnostics`, `zoom_overlay_alpha`) in the same tables as working ones, with warnings. A reader cannot tell what is real. | `docs/src/intermediate/settings.md` |

## 3. Design

### 3.1 Load outcomes are visible

`SettingsLoadOutcome` gains the cases the user must hear about and the app **acts on
it at startup**:

| Outcome | User sees (dashboard, once, dismissible, in a `role="status"` region) |
|---|---|
| `Loaded`, `DefaultsMissingFile` | nothing |
| `DefaultsAfterBackup` | "The settings file could not be read, so default settings are in use. The damaged file was kept next to it." + button **Show the settings file** |
| `NewerSchema` (new) | "These settings were saved by a newer version of PDF Tile Viewer. They are used as they are and are not changed unless you change a setting." |
| `Corrected` (new: a value was out of range or an unrecognisable `ui.locale` was replaced) | nothing for out-of-range numbers (clamping stays silent, as documented); for `ui.locale`, see § 3.4 |
| `DefaultsNoConfigDir` | "Settings cannot be saved on this computer. They apply until you close the app." |

All texts are i18n keys in English and Japanese, covered by the catalog
completeness tests (RFC 037). No path is printed in the notice (RFC 037 § 5.1).

### 3.2 Backups are bounded and never overwritten

A damaged file is moved to `settings.corrupt-<unix-seconds>.json` in the same folder
(a name that cannot collide within a second because the move uses `create_new`
semantics, with a counter suffix if it does). At most **three** such files are kept,
the newest; older ones are deleted when a new one is made. The documentation states
the names and the limit.

### 3.3 A save is all-or-nothing, observable and merge-preserving

1. **Merge, don't replace.** `save` reads the current file as `serde_json::Value`
   (if it parses), writes every **known** key from the struct into it, and leaves
   every other key untouched, at every nesting level. A file the program cannot parse
   is treated as damaged (§ 3.2) before the first save.
2. **Newer schema.** `schema_version` is written back as the *larger* of the file's
   value and the program's. The program never lowers it.
3. **Durable replace.** Write to a temp file in the same folder (Unix mode `0600`,
   created with `create_new`), `sync_all`, then `rename` over the target (the
   standard-library rename replaces on Windows too). On error the temp file is
   removed and the old file is untouched.
4. **Errors reach the user.** `save` returns `Result`; callers do not use `let _ =`.
   A failed save shows one notice (same status region) "A setting could not be saved.
   It stays in effect until you close the app." The viewer keeps working. A grep
   guard test (as in RFC 033/037) forbids `let _ = ….save(`.
5. **Two instances.** Last writer wins, per key, because of the merge; this is
   documented and not otherwise handled (no lock files).

### 3.4 `ui.locale`

A pure function `normalize_locale_tag(&str) -> LocaleTag` in `domain` (the app crate
keeps `Locale`):

- Case-insensitive; `_` and `-` are equivalent; a `.encoding` or `@modifier` suffix is
  ignored. `ja`, `ja-JP`, `ja_JP`, `ja_JP.UTF-8`, `JA` → Japanese; `en`, `en-US`,
  `en_GB.UTF-8` → English.
- Another well-formed language (`fr`, `zh-CN`) → English, as documented today
  ("a language the app does not have uses English").
- **Not a language tag** (empty, digits, spaces, longer than 35 characters) → treated as
  **unset** (system language) and the user is told once: "The language setting was
  not recognised, so the system language is used." — better than English by accident.
- The settings screen (RFC 044) writes only `"en"`, `"ja"` or `null`.

### 3.5 Reserved keys

*Amended 2026-12-07 (S1 review): the RFC said three keys; the code has **five** that nothing reads — the three below plus `advanced.diagnostics_enabled` and `window.maximized`. All five are treated alike.*

The inert keys stay in the schema (preserved by § 3.3, tolerated on read) but
**leave the main tables**: `settings.md` gets a short section "Keys that are ignored"
naming them and saying what they are reserved for (`persist_recent_files`: RFC 032).
Nothing in the UI mentions them. They are not removed, because removing a key from a
shipped schema is a breaking change for people who set them.

## 4. The storage crate (answer to the original RFC)

`app-json-settings` 2.7.0 (published 2026-08-08; `serde` and `serde_json` only;
reviewed from its public documentation and `core.rs`) offers: a storage root and file
name, `load`/`load_or_default`/`save`/`update`, `SaveMode::Atomic` (temp file, flush,
replace; keeps Unix permission bits and creates new files `0600`) and `Direct`, and a
five-variant error type. It does **not**: back up or recover a damaged file (it
returns `Deserialize`), preserve unknown keys, validate or migrate a schema. Every
requirement of § 3 is therefore still our code; the crate would replace only the
~15 lines of path and atomic-write handling while adding a dependency (supply chain,
`cargo deny`, NOTICE entry) and an API to keep up with. **Decision: do not adopt it.**
Two ideas are taken from it (flush before replace, owner-only mode). Revisit if the
crate gains recovery, unknown-key preservation and a migration hook. The crate's
author is the project owner; this decision rests on the table above, not on that.

## 5. Non-goals

Settings UI (RFC 044); persistent history or its toggle (RFC 032, 2.2.0); lock files
or multi-instance coordination; encryption (the file holds no secrets); cloud sync;
removing any key from the schema.

## 6. Compatibility and versioning

Minor release. Documented behaviour changes: a damaged file is reported, `ja_JP`
works, an unrecognisable `ui.locale` falls back to the system language instead of
English. Existing settings files load unchanged. Files written by 2.1.0 keep every
unknown key, so a file moved between 2.0.x and 2.1.x loses nothing.

## 7. Tests and acceptance (cheapest level first)

Logic level (no UI):
- `normalize_locale_tag`: the full table of § 3.4, including `ja_JP.UTF-8`, `JA`,
  `en_GB`, `fr`, `""`, `"123"`, a 36-character string.
- `SettingsStore` against a temp dir: missing; valid; garbage; empty file; valid JSON
  with the wrong shape; `schema_version` 2 with an extra top-level key and an extra
  nested key → loaded, **round-trips with the keys intact**, `schema_version` stays 2;
  three damaged files in a row → three distinct backups, the fourth deletes the
  oldest; save into a read-only folder → `Err`, old file intact; on Unix the saved
  file is `0600`; the temp file never survives a failed save.
- Grep guard: no `let _ = ….save(` in `crates/app`.
Headless UI level (with the Slice 2 harness if it exists, else the app's existing tests):
the notice texts exist in both languages and carry `role="status"`.
Real UI, one pass: on Linux, scratch XDG dirs: a damaged `settings.json` → the notice
is shown once, the backup exists, the app runs on defaults; a settings file from a
"newer version" → the notice, and a toolbar change keeps the unknown key (compare
file bytes before/after, minus the changed key).

Acceptance: F1–F7 closed; docs (`settings.md`, FAQ, `dev.md` where the layout is
described) and CHANGELOG ("Changed"/"Fixed") updated.

## 8. Risks

| Risk | Severity | Mitigation |
|---|---:|---|
| Merge-save keeps a stale value the user deleted by hand | Low | Only unknown keys are preserved; known keys always come from the struct |
| Notice fatigue | Low | Shown once per start, only for the three cases above, dismissible |
| `sync_all` slows saves on a slow disk | Low | Saves are rare (a toolbar change); not on a hot path |
| Windows rename onto an open file fails | Low | Error path is tested; the user sees the save notice and the old file is intact |
