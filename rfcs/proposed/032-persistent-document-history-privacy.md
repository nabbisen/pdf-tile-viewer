---
project: PDF Tile Viewer
document_family: 2.3.0 committed RFCs
language: English
date: 2026-12-30
status: Proposed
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

`privacy.persist_recent_files` already exists in `PrivacySettings`, default `false`, documented as *ignored* ("planned, with its own privacy controls"). It becomes the switch: **one key, one meaning** (a second key with a near-identical name beside a dead one would confuse). Facts that make this safe: no version ever offered it in the Settings screen, so a `true` in a file was written by hand, by someone who read "planned" and wanted this. The Settings screen shows its state truthfully on the day it starts to act (checkbox ticked), so nothing happens that the user cannot see.
A Settings checkbox is added: label "Remember recently opened files between runs" with a help line "Off: the list is forgotten when the app closes. On: the file paths are saved on this computer, in a file next to the settings. Turning it off erases them." (final wording and the Japanese by the dev team; the sentence must say *paths*, *this computer*, *erases*.)

### 5.2 What is written (data minimisation, by field)

Per entry: **the path, nothing else.** The order of the file is the order of the list (most recent first). Not written: the display name (derived from the path), the page count (stale the moment the file changes; a restored entry shows no page count until it is opened), the time (nobody reads it), the document id (session-only), anything about the content.
A path that is not valid UTF-8 (possible on Linux) is **not saved** (the session list still has it); deterministic, and said in the docs. At most **20** entries, the number the session list already has (`DEFAULT_MAX_ENTRIES`, RFC 009 § 6): no new number; a longer list in a file is cut to 20 on load.

### 5.3 Where, and the file

A separate file, `recent_files.json`, in the same directory as `settings.json` (same platform helper: no new directory logic, and the Store package and the Flatpak already cope with that directory). Reasons for a separate file: the settings file is *moved aside and replaced* when it cannot be read (RFC 031), which would leave a copy of the user's paths lying next to a fresh file; a history file is derived, privacy-sensitive data and is the opposite case (below). Shape: `{"version":1,"files":["…","…"],"picker_folder":"…"}` (the last key only when § 5.7 applies).
Written like the settings file: new bytes on disk, then replace; user-only permissions where the platform has them (`0600` on Unix, as the settings file has). Two running instances: last writer wins; atomic replace keeps the file whole. Not a goal to merge.

### 5.4 When it is read and written

- **Read once, at start**, only when the switch is on; the result seeds the session list. The read is bounded (the limit is derived from the path limits and the 21 strings and recorded in the review, not chosen here); a larger file is treated as unreadable.
- **Written** when the list changes (an open, § 5.2 order), by the existing `record_opened` calls — nowhere else, never on a timer.
- **Never stat'ed at start.** The app does not look whether the files still exist (a network mount or a removable drive could stall the start, and probing mounts is itself a leak of nothing it needs).

### 5.5 Unreadable, missing, hostile

Missing file = empty list. Unreadable, not JSON, unknown `version`, wrong shape, too large: **treated as empty and replaced at the next write, never moved aside** (unlike settings: a moved-aside copy would be a second copy of paths the user thinks are gone). The app starts normally; no dialog (nothing the user did is lost: it is derived data). Entries are plain strings: they go through exactly the same open path as a path from the picker (validation, password prompt, size and sandbox rules); a history entry **opens nothing by itself**.

### 5.6 Erasing, with no way to be wrong about it

- Switch **off**: the file is deleted at once and the in-memory list continues for the session as today ("Off: forgotten when the app closes"; it is *not* cleared on the spot, because that is what off means today).
- **Clear** (a button in Settings next to the checkbox, enabled only when there is something saved; confirms nothing, because the list is derived data): deletes the file and empties the list now.
- **Reset all settings** (RFC 031): also deletes the file (the Reset confirmation text lists it).
- A delete that fails (permissions, locked file) is reported in the existing Settings notice line with the file's location; the switch stays off; no silent failure.

### 5.7 The picker folder (H2; amends RFC 028 § 4)

RFC 028 kept the folder in memory and listed "persisting" and "global settings for picker behavior" as non-goals **because history did not exist**. With the switch on, `picker_folder` (the last successful PDF's parent folder) is written beside the list and read at start; off, nothing changes. If the folder no longer exists, the picker falls back to its default, exactly as RFC 028 already says for a vanished folder. Same erasing rules (§ 5.6). No second switch.

### 5.8 Words in the app

The dashboard heading is **"This session"** today. With the switch on it is untrue (the list outlives the session). On: **"Recent files"**, with the existing empty text; off: unchanged. The ja strings the same way. Screen reader: the heading is the only change; the list is the list it was.

### 5.9 `PRIVACY.md`, the docs and the Store

`PRIVACY.md` § 2 says the app "does not collect, store, share, or transmit any personal information". With the switch **on** it stores file paths on the user's computer. It must say so in the same release: § 2 gets the sentence "If you turn on *Remember recently opened files* in Settings, the paths of the files you open are saved on your computer, in a file next to the settings; they are never sent anywhere; turning the setting off, **Clear**, or *Reset all settings* erases them." `docs/src/intermediate/settings.md` (the key moves out of "Keys that are ignored"; the Privacy table gets the row and the file's name and location by pointing at the page that names the config directory), `docs/src/contributors/goals.md` wording if it says "never". **The Microsoft Store listing links the privacy policy: the owner re-reads the Store's privacy answer on the day of the release** (outward-facing; not an architect act).

### 5.10 What stays out of the code of the engine

Pure domain: the list type (`SessionHistory`) stays; a small `domain` type for the file contents with `to_json`/`from_json` (bounded, sanitising, 20 entries, UTF-8); `app_services` a `HistoryStore` that reads, writes and deletes (like `SettingsStore`, same atomic helper); `app` wires: read at start, write after `record_opened`, the Settings checkbox, Clear, Reset. No `pdf_engine` change, no new dependency (`cargo tree -p app` unchanged).

## 6. What was checked in the code (2026-12-30)

`history_service.rs`: the list holds `document_id`, `display_name`, `path`, `page_count`, `last_opened_at`, 20 entries, dedup by path, `clear()` exists. The two `record_opened` call sites in `app.rs` (open from picker/drop/list) are the only writers. `PrivacySettings.persist_recent_files` exists, default false, sanitised with the rest, no reader. The Settings docs list it under "Keys that are ignored". `settings_service` does atomic replace, `0600`, move-aside for unreadable settings. The dashboard heading is `RecentSessionsHeading` = "This session" (en) and the Japanese equivalent.

## 7. Evidence plan (cheapest level first)

- **Unit (domain, app_services):** round trip; 21+ entries cut to 20; non-UTF-8 path skipped; duplicate paths; empty, garbage, wrong-version, oversize, truncated files = empty and replaced at the next write, **no moved-aside file**; unknown extra keys ignored; delete on off / Clear / Reset; a failing delete reported; permissions `0600`; switch off writes **nothing** (a test that fails if a file appears with the switch off).
- **Pre-registered facts for the stand run** (Broadway; no real documents): switch off, open two PDFs, restart → list empty, **no `recent_files.json` exists**; switch on, open two, restart → both listed in order, no page count; Clear → file gone, list empty; switch on, open, switch off → file gone; Reset → file gone; a file replaced by garbage → app starts, list empty; a listed file deleted from disk → clicking it shows the ordinary "not found" error and the app is otherwise unchanged.
- **Owner sessions** (lines in `release-qa.md`): Linux — the above with the real picker and the picker folder; Windows — the same, and that the file sits in the same folder as `settings.json` in the Store package (`LocalCache`/real AppData: what the settings file does, the history does).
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

**D1. Reuse the existing key `privacy.persist_recent_files` as the switch (§ 5.1).** Recommended: yes. Alternative: a new key and keep the old one dead forever (confusing; the old key's text promises exactly this feature).
Answer:

**D2. Write the path only; no name, page count or time (§ 5.2).** Recommended: yes (the page count shows once a file is opened).
Answer:

**D3. A separate file; unreadable = empty and replaced, never moved aside (§ 5.3, § 5.5).** Recommended: yes (a moved-aside copy would be a second copy of paths).
Answer:

**D4. Turning the switch off erases the file at once; Clear and Reset erase it too (§ 5.6).** Recommended: yes.
Answer:

**D5. The app never checks whether listed files still exist; a vanished file gives the ordinary "not found" error when clicked and stays in the list until it ages out (§ 5.4).** Recommended: yes (no start-up stalls; no silent pruning; no new UI). A "remove this entry" button is a later, separate wish.
Answer:

## 9a. Philosophy check by the architect (to be completed after the answers)

Written before the owner's answers so that they are checked against the standard, not after: (1) *safe*: default off, the least data, deleted with certainty, no copy left behind (D3, D4); (2) *secure*: no parsing surprises, size and shape bounded, entries open nothing alone; (3) *robust*: no stat at start, no stall, no refusal to start; (4) *not confusing*: one switch, one meaning, the heading tells the truth, words that match `PRIVACY.md`; (5) *numbers with a basis*: 20 = today's list; the read limit is derived, not chosen; (6) *SemVer*: new documented behaviour and a new Settings control = a minor.

## 10. Slicing for the dev team (after acceptance)

1. **domain + app_services:** the file type, `HistoryStore`, tests of § 7 (no UI).
2. **app:** read at start, write after `record_opened`, the checkbox, Clear, Reset, the heading, picker folder; strings en/ja.
3. **docs and `PRIVACY.md`, QA lines.** Stand run as in § 7 after slice 2.
