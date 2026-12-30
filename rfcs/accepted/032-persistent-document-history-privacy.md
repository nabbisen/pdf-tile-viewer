---
project: PDF Tile Viewer
document_family: 2.3.0 committed RFCs
language: English
date: 2026-12-30
status: Accepted (owner, 2026-12-30)
baseline: PDF Tile Viewer 2.2.0 (release candidate line)
priority: 2.3.0 committed item H1 + H2 (owner-accepted placement: plan D3 of 2.2.0; D1–D5 of `release-plan-2.3.0.md`)
depends_on: RFC 009 § 6, RFC 016 § 7, RFC 028, RFC 031
supersedes: the 2026-07-10 text of this RFC (design questions only); amends RFC 028 § 4 (see § 5.7)
---

# RFC 032 — Persistent Recent Files, Opt-In, Visible and Erasable

## 1. Summary

The list of recently opened files on the dashboard already exists, in memory, for one run. This RFC lets the user choose to keep it between runs. **Off by default, and off behaves exactly as today.** On: the same list survives a restart. One checkbox in Settings turns it on; turning it off, a **Clear** button and **Reset all settings** each erase what was saved. The picker's starting folder (RFC 028) follows the same switch, because a folder path is as revealing as a file path.

## 2. Motivation

Resuming work across runs is the oldest open wish (#73). The reason it waited is real: a path names clients, projects and people. This is the first thing the app would write about the user's documents, so the design is about *how little* is written, *where the user sees it*, and *how surely it goes away*.

## 3. Goals

- Opt-in; default and "off" are indistinguishable from 2.2.0.
- Write the least that makes the list useful: the path, in order.
- The user can see that it is on (Settings, the dashboard heading), see what is kept, and erase it, in words that match `PRIVACY.md`.
- Never harm startup or opening: a missing, corrupt, hostile or huge history file cannot stop the app, slow it, or open anything by itself.
- Passwords, unlock state, search words, page positions and document content are never written.

## 4. Non-goals

- Sync, indexing, search queries, resume-at-page (decision D4 of the plan), an "incognito" mode (the switch is the control; two ways to say one thing would confuse), per-entry removal, a retention period, an operating-system "recent documents" entry (a store the app cannot clear).
- Changing what the session list shows when the switch is off.

## 5. Design

### 5.1 The switch

**A new key, `privacy.remember_recent_files`** (bool, default `false`, a checkbox in Settings). The old key `privacy.persist_recent_files` stays what it is today: documented as *ignored*, now with the sentence "replaced in 2.3.0 by `privacy.remember_recent_files`; it was never active, and still is not". Why not reuse it (my first draft did; see § 9b): a pre-existing `true` would switch writing on **the moment the user upgrades, without any act in the version that does the writing**. The only way such a `true` exists is a hand edit made when the docs said "planned", possibly long forgotten. "Opt-in" must mean *an act of the user in the version that acts*; a one-click cost for the few who did edit it is far smaller than one silent write of someone's paths. The two names are different enough in the docs table ("replaced by") not to be mistaken for each other.
The checkbox: label **"Remember recently opened files between runs"**, help line "Off: the list is forgotten when the app closes. On: the paths of the files you open, and the folder of the last one, are saved on this computer. Turning it off erases them." (final wording and the Japanese by the dev team; the sentence must say *paths*, *folder*, *this computer*, *erases*: the folder is named because the label alone would not tell that it is kept too.)

### 5.2 What is written (data minimisation, by field)

Per entry: **the path, nothing else.** The order of the file is the order of the list (most recent first). Not written: the display name (derived from the path), the page count (stale the moment the file changes; a restored entry shows no page count until it is opened), the time (nobody reads it), the document id (session-only), anything about the content.
**What this changes in the code's types (honest values):** a restored entry has no page count and no session document id. `HistoryEntry.page_count` becomes `Option<usize>` (**never `0`**: "0 pages" would be a lie), the dashboard omits the " — N pages" suffix when it is `None`, and the list key is the path, not the id. A list that mixes entries opened in this run (with a count) and restored ones (without) is accepted: a gap is true, a stale number is not.
A path that is not valid UTF-8 (possible on Linux) is **not saved** (the session list still has it); deterministic, and said in the docs. At most **20** entries, the number the session list already has (`DEFAULT_MAX_ENTRIES`, RFC 009 § 6): no new number; a longer list in a file is cut to 20 on load.

### 5.3 Where, and the file

A separate file, `recent_files.json`, in **the per-machine data directory, not the config directory**: `dirs::data_local_dir()/pdf-tile-viewer/` (Linux `~/.local/share`, Windows Local AppData, macOS `~/Library/Application Support`), through a new function beside `config_dir()` in `packaging::app_dirs` (`dirs` is already a dependency; `cargo tree -p app` stays identical). Why not next to the settings (my first draft; § 9b): the config directory is where people keep and **publish their dotfiles** (`~/.config` in a Git repository is common), and on Windows `config_dir()` is the *Roaming* profile, which a domain copies to other machines and a server. A list of file paths is neither portable nor something to be synced or committed by accident. Settings belong there; paths do not. Reasons for a separate file: the settings file is *moved aside and replaced* when it cannot be read (RFC 031), which would leave a copy of the user's paths lying next to a fresh file; a history file is derived, privacy-sensitive data and is the opposite case (below). Shape: `{"version":1,"files":["…","…"],"picker_folder":"…"}` (the last key only when § 5.7 applies).
Written like the settings file: new bytes on disk, then replace; user-only permissions where the platform has them (`0600` on Unix, as the settings file has). Two running instances: last writer wins; atomic replace keeps the file whole. Not a goal to merge.

### 5.4 When it is read and written

- **Read once, at start**, only when the switch is on; the result seeds the session list. The read is bounded (the limit is derived from the path limits and the 21 strings and recorded in the review, not chosen here); a larger file is treated as unreadable.
- **Written** when the list changes (an open, § 5.2 order), by the existing `record_opened` calls, **and once when the switch is turned on** (the list the user is looking at, and the picker folder, are saved at that moment: otherwise "on" would show a list that is gone after the next restart). Nowhere else, never on a timer.
- **Never stat'ed at start.** The app does not look whether the files still exist (a network mount or a removable drive could stall the start, and probing mounts is itself a leak of nothing it needs).

### 5.5 Unreadable, missing, hostile

Missing file = empty list. Not JSON, unknown `version`, wrong shape, too large: **treated as empty and replaced at the next write, never moved aside** (unlike settings: a moved-aside copy would be a second copy of paths the user thinks are gone). A file that cannot be *read* at all (permission, lock by another program): also an empty list for this run; the next write replaces it. The loss of a derived convenience list in that case is accepted and stated here rather than hidden. The app starts normally; no dialog (nothing the user made is lost: it is derived data). Entries are plain strings: they go through exactly the same open path as a path from the picker (validation, password prompt, size and sandbox rules); a history entry **opens nothing by itself**.

### 5.6 Erasing, with no way to be wrong about it

- Switch **off**: the saved file is deleted at once; the list on the dashboard stays **for this run** (that is exactly what "off" is today: a list for one run). The Settings notice line says it in the same breath, so nobody thinks the switch did nothing: "Saved list erased. The list on the dashboard stays until you close the app."
- **Clear** (a button in Settings next to the checkbox, labelled "Clear the list"; enabled while the list on the dashboard is not empty or a saved file exists; confirms nothing, because the list is derived data): deletes the file **and** empties the list now. It works with the switch on or off (off: it empties the run's list, which today cannot be done at all).
- The two controls differ and say so: *off* = stop saving and erase the saved copy; *Clear* = forget everything shown and saved.
- **Reset all settings** (RFC 031): also deletes the file (the Reset confirmation text lists it).
- A delete that fails (permissions, locked file) is reported in the existing Settings notice line with the file's location; the switch stays off; no silent failure.

### 5.7 The picker folder (H2; amends RFC 028 § 4)

RFC 028 kept the folder in memory and listed "persisting" and "global settings for picker behavior" as non-goals **because history did not exist**. With the switch on, `picker_folder` (the last successful PDF's parent folder) is written beside the list and read at start; off, nothing changes. If the folder no longer exists, the picker falls back to its default, exactly as RFC 028 already says for a vanished folder. Same erasing rules (§ 5.6). No second switch.

### 5.8 Words in the app

The dashboard heading is **"This session"** today. With the switch on it is untrue (the list outlives the session). On: **"Recent files"**, with the existing empty text; off: unchanged. The ja strings the same way. Screen reader: the heading is the only change; the list is the list it was.

### 5.9 `PRIVACY.md`, the docs and the Store

`PRIVACY.md` § 2 says the app "does not collect, store, share, or transmit any personal information". With the switch **on** it stores file paths on the user's computer. It must say so in the same release: § 2 gets the sentence "If you turn on *Remember recently opened files* in Settings, the paths of the files you open are saved on your computer, in a file in the application's data folder (not in the settings folder); they are never sent anywhere; turning the setting off, **Clear**, or *Reset all settings* erases them." `docs/src/intermediate/settings.md` (the Privacy table gets the new key `privacy.remember_recent_files`; the old `privacy.persist_recent_files` stays under "Keys that are ignored" with "replaced in 2.3.0 by `privacy.remember_recent_files`; it was never active"; the data file's name and where it lives are stated in one place and the other pages point to it), `docs/src/contributors/goals.md` wording if it says "never". **The Microsoft Store listing links the privacy policy: the owner re-reads the Store's privacy answer on the day of the release** (outward-facing; not an architect act).

### 5.10 What stays out of the code of the engine

Pure domain: the list type (`SessionHistory`) stays; a small `domain` type for the file contents with `to_json`/`from_json` (bounded, sanitising, 20 entries, UTF-8); `packaging::app_dirs` a `data_dir()` / `recent_files_file()` beside `config_dir()`; `app_services` a `HistoryStore` that reads, writes and deletes (like `SettingsStore`, same atomic helper); `HistoryEntry` gets `page_count: Option<usize>` and a path key; `app` wires: read at start, write after `record_opened` and once on switch-on, the Settings checkbox, "Clear the list", Reset, the notice sentences. No `pdf_engine` change, no new dependency (`cargo tree -p app` unchanged).

## 6. What was checked in the code (2026-12-30)

`history_service.rs`: the list holds `document_id`, `display_name`, `path`, `page_count`, `last_opened_at`, 20 entries, dedup by path, `clear()` exists. The two `record_opened` call sites in `app.rs` (open from picker/drop/list) are the only writers. `PrivacySettings.persist_recent_files` exists, default false, sanitised with the rest, no reader. The Settings docs list it under "Keys that are ignored". `settings_service` does atomic replace, `0600`, move-aside for unreadable settings. The dashboard heading is `RecentSessionsHeading` = "This session" (en) and the Japanese equivalent.

## 7. Evidence plan (cheapest level first)

- **Unit (domain, app_services):** round trip; 21+ entries cut to 20; non-UTF-8 path skipped; duplicate paths; empty, garbage, wrong-version, oversize, truncated files = empty and replaced at the next write, **no moved-aside file**; unknown extra keys ignored; delete on off / Clear / Reset; a failing delete reported; permissions `0600`; switch off writes **nothing** (a test that fails if a file appears with the switch off); **a settings file with the old key `privacy.persist_recent_files: true` and the new key absent writes nothing** (the upgrade case, § 9b.1); the file path is under the data directory, never the config directory (a test on the function); switch-on writes the list already shown; `page_count: None` renders no suffix.
- **Pre-registered facts for the stand run** (Broadway; no real documents): switch off, open two PDFs, restart → list empty, **no `recent_files.json` exists**; switch on, open two, restart → both listed in order, no page count; Clear → file gone, list empty; switch on, open, switch off → file gone; Reset → file gone; a file replaced by garbage → app starts, list empty; a listed file deleted from disk → clicking it shows the ordinary "not found" error and the app is otherwise unchanged.
- **Owner sessions** (lines in `release-qa.md`): Linux — the above with the real picker and the picker folder; Windows — the same, and where the file sits in the Store package (the Local, not the Roaming, application data; read it, do not assume); on both: tick the switch with a list already on the dashboard, restart, the list is there (§ 5.4).
- **Not claimed:** Flatpak document-portal paths after a restart (the app is not a Flatpak today); recorded for the Flathub phase as a measurement to take then.

## 8. Acceptance / QA checklist

- [ ] Off (default): no file written, ever; behaviour identical to 2.2.0 (guarded by a test).
- [ ] On: list and picker folder survive a restart; entries show no page count until opened.
- [ ] Off / Clear / Reset each delete the file; a failed delete is reported.
- [ ] No password, name, page count, time, position or query is written; only paths (+ one folder).
- [ ] An unreadable/hostile file never blocks start and leaves no copy behind; entries open nothing by themselves.
- [ ] The heading says "Recent files" only while the switch is on; en and ja.
- [ ] `PRIVACY.md`, `settings.md`, `goals.md` say it in the same words; the Store privacy answer re-read by the owner.
- [ ] `cargo tree -p app` unchanged; all guards green.
- [ ] Linux and Windows owner lines done.

## 9. Decisions for the owner (each with my recommendation)

**D1. A NEW key `privacy.remember_recent_files` is the switch; the old `privacy.persist_recent_files` stays ignored and is documented as replaced (§ 5.1).** Recommended: yes. *(Changed from my first draft, which reused the old key; § 9b.)*
Answer: **Accepted as recommended** (owner, 2026-12-30, "Accepted.", after the review recorded in § 9a/9b).

**D2. Write the path only (no name, page count or time); the page count becomes honestly optional in the list (§ 5.2).** Recommended: yes.
Answer: **Accepted as recommended** (owner, 2026-12-30, "Accepted.", after the review recorded in § 9a/9b).

**D3. A separate file in the per-machine data directory, not the config directory; an unparsable or unreadable file is empty and replaced, never moved aside (§ 5.3, § 5.5).** Recommended: yes. *(Location changed from my first draft; § 9b.)*
Answer: **Accepted as recommended** (owner, 2026-12-30, "Accepted.", after the review recorded in § 9a/9b).

**D4. Switching off erases the saved file at once and the dashboard list stays for the run, with the notice saying so; "Clear the list" empties both; Reset erases the file; switching on saves the list already shown (§ 5.4, § 5.6).** Recommended: yes. *(Wording and "on saves now" added after the review; § 9b.)*
Answer: **Accepted as recommended** (owner, 2026-12-30, "Accepted.", after the review recorded in § 9a/9b).

**D5. The app never checks whether listed files still exist; a vanished file gives the existing "The file could not be found." error when clicked and stays in the list until it ages out (§ 5.4).** Recommended: yes. It is not removed automatically because the app cannot tell *gone* from *on a drive that is not connected*; guessing wrong would delete a good entry. A "remove this entry" button is a later, separate wish.
Answer: **Accepted as recommended** (owner, 2026-12-30, "Accepted.", after the review recorded in § 9a/9b).

## 9a. Philosophy check by the architect (completed 2026-12-30, at the owner's request; the owner accepted the corrected decisions)

Each decision against the standard — *clean, safe and secure, robust and sophisticated; users must not be confused or misled* — with what it found:

| D | Question asked of it | Result |
|---|---|---|
| D1 | Is "opt-in" an act of the user, in the version that acts? | **No, in my first draft.** Reusing the old key would have started writing on upgrade for anyone who once hand-edited it. Corrected: a new key (§ 9b.1). |
| D2 | Least data? Does the UI stay true? | Path only is right. **Missed in the draft:** restored entries have no page count and no session id; a `0` would lie, a stale number would mislead. Corrected: optional count, omitted when unknown (§ 5.2). |
| D3 | Where can a list of paths end up by accident? | **Wrong place in my first draft** (§ 9b.2). Config directory = dotfile repositories and the Windows Roaming profile. Corrected: per-machine data directory. Not-moved-aside stays right; the read-error case is now stated, with its loss accepted openly. |
| D4 | Can a user misread what the controls did? | **Under-specified.** "Off" leaving the list on the dashboard could read as "it did nothing"; "on" mid-session could save nothing. Corrected: the notice sentence, "Clear the list" semantics, and "on saves what is shown now" (§ 5.4, § 5.6). |
| D5 | Does it make the app stall, guess, or leave the user stuck? | Holds: no probing at start (network mounts, removable drives), the ordinary error text exists (`ErrFileNotFound`). Auto-removal rejected because *gone* and *not connected* cannot be told apart. The remaining rough edge (a dead entry stays until it ages out) is named, and the later "remove this entry" wish is the cure. |

Standing points that held: default off and identical to 2.2.0; the key set small (one new bool); 20 = today's list; the read limit derived, not chosen; entries open nothing by themselves; no new dependency (`dirs` is in use); SemVer: new documented behaviour and a new control = a minor.

## 9b. What I changed in my own draft after the owner's review request

1. **New key instead of reusing `persist_recent_files`** — see D1. The mistake was reading "nobody could have set it" as "safe"; the right question is "can anything start writing paths without the user doing something in this version?".
2. **`data_local_dir`, not `config_dir`** — I chose "next to the settings" for convenience (one helper, one folder). Convenience is not a reason to put private paths where dotfiles are published and roaming profiles are copied.
3. **Optional page count / path key** — the first draft said "path only" and did not follow it through the list type and the dashboard.
4. **"On" saves the list shown; "off" tells the user what stays; the label and help name the folder** — the first draft let the controls say less than they do.
5. **Read errors named** — "unreadable = replaced" hid that a transient read failure also loses the list; stated, accepted, bounded to derived data.

## 10. Slicing for the dev team (after acceptance)

1. **domain + app_services:** the file type, `HistoryStore`, tests of § 7 (no UI).
2. **app:** read at start, write after `record_opened`, the checkbox, Clear, Reset, the heading, picker folder; strings en/ja.
3. **docs and `PRIVACY.md`, QA lines.** Stand run as in § 7 after slice 2.
