# RFC 032 — persistent recent files, opt-in (2.3.0 items H1 + H2)

Governing: `rfcs/accepted/032-persistent-document-history-privacy.md` (accepted 2026-12-30; read § 5, § 7, § 9a, § 9b first: the corrections of § 9b are binding) and `.git-exclude/plans/release-plan-2.3.0.md`.

**Start condition.** Do not start before the architect has told the owner and you that **2.2.0 is tagged** (one actor at a time; the release readiness and the tag are the architect's and owner's). Until then the only open dev task is `rfcs/handoffs/release-2.2.0/220-changelog-and-qa-lines.md`.

**Standing rules.** No tag, no release, no setting in the repository's GitHub configuration, no secret, no workflow run by hand, no new dependency (`cargo tree -p app` identical; `dirs` is already used), no change to `pdf_engine`, no version number changed. At most 2 CI iterations per slice; every guard and self-test green. Scratch folder back to its six entries. Never open real documents: the stand uses the synthetic PDFs of the earlier stand runs.

## Slice 1 — domain and app_services (no UI)

1. `packaging::app_dirs`: `data_dir()` = `dirs::data_local_dir()/pdf-tile-viewer` and `recent_files_file()` beside `config_dir()`. **A test that the file is under the data directory and never under the config directory** (RFC § 5.3; the reason is in § 9b.2).
2. `domain`: the file contents type (`version`, `files`, optional `picker_folder`), `to_json` / `from_json`: bounded read (the byte limit **derived** from 21 strings × the path limits with the derivation written in the report, not chosen), at most 20 files (longer cut on load), unknown `version` / wrong shape / garbage = empty, unknown extra keys ignored, a path that is not valid UTF-8 not written.
3. `app_services::HistoryStore`: load (missing = empty; unparsable, too large, unreadable = empty and **no moved-aside copy**), save (new bytes on disk, then replace; `0600` on Unix like the settings file), delete (a failure is returned, not swallowed). `HistoryEntry.page_count` becomes `Option<usize>` and an entry restored from the file has `None`; the list key is the path (RFC § 5.2). `SessionHistory::clear()` stays.
4. `domain` settings: **the new key `privacy.remember_recent_files`** (bool, default false; sanitised with the rest). **`privacy.persist_recent_files` is not read for anything** (it stays a field only if removing it would drop it from a user's file; the settings save merges, so unknown keys survive either way: check which is true and say).
5. Tests of RFC § 7 "Unit": round trip; 21+ cut to 20; non-UTF-8 skipped; duplicates; empty / garbage / wrong version / oversize / truncated; unreadable; **old key `true` and new key absent writes nothing**; switch off writes nothing (a test that fails if a file appears); delete failure reported; `0600`; `page_count: None`.

Report slice 1 before slice 2 is started only if a test showed something that changes the RFC; otherwise continue.

## Slice 2 — app

1. Read the file once at start **only when the switch is on**; seed the session list. No stat of listed files, ever (RFC § 5.4).
2. Write after `record_opened` (both call sites in `app.rs`) and **once when the switch is turned on** (the list shown now and the picker folder).
3. Settings: the checkbox "Remember recently opened files between runs" with the help line of § 5.1 (it must say *paths*, *folder*, *this computer*, *erases*); en and ja. **"Clear the list"** button (§ 5.6: empties the dashboard list and deletes the file; enabled while the list is not empty or a file exists; works with the switch off). Turning the switch off: delete the file, keep the dashboard list for the run, and show the notice "Saved list erased. The list on the dashboard stays until you close the app." (and a failed delete in the same notice line with the file's location, switch stays off).
4. **Reset all settings** deletes the file and the Reset confirmation text lists it (RFC 031 wording kept; the sentence is extended, en and ja).
5. The picker folder (RFC 028): with the switch on, written beside the list and read at start; off = as today. A folder that no longer exists = the picker's default as today.
6. The dashboard heading is **"Recent files"** only while the switch is on (en, ja), otherwise "This session" unchanged. The " — N pages" suffix is omitted when `page_count` is `None`.
7. Accessibility: the checkbox and button have names and the notice is announced like the other Settings notices; focus after Clear stays on the button (use `aria-disabled` where the button becomes unavailable, as in the zoom controls, so the focus is not dropped).

**Stand run** (Broadway, synthetic PDFs), the pre-registered facts of RFC § 7: switch off → open two → restart: empty list, **no `recent_files.json` anywhere**; switch on with a list already shown → restart: the list is there in order, no page counts; Clear → file gone, list empty; on → off: file gone, list stays, notice shown; Reset: file gone; file replaced by garbage: starts, empty, no moved-aside file; a listed file deleted from disk: click → "The file could not be found.", app unchanged; heading text in both states. Numbers or screenshots for each; if the stand cannot show one (e.g. the Windows location), say "not shown" — do not infer.

## Slice 3 — words

`PRIVACY.md` § 2 (the sentence of RFC § 5.9, edited only as that section allows), `docs/src/intermediate/settings.md` (new key; the old key stays under "Keys that are ignored" with "replaced in 2.3.0 by …; it was never active"; the data file's name and location stated in one place), `docs/src/contributors/goals.md` if it says "never", `release-qa.md` lines (Linux and Windows of RFC § 7, including "tick the switch with a list already shown, restart"), CHANGELOG `[Unreleased]` entry (*Added*; the privacy sentence; **"not yet tried on Windows"** until the owner's session). `ROADMAP.md` if it lists 032 as future.

## Stop and ask (write the question in the report, do not decide)

- The settings merge keeps or drops the old key in a way that surprises (item 4 of slice 1).
- The stand shows the file written with the switch off, anywhere, at any moment.
- The data directory cannot be created or written on a platform runner (CI) and the test needs an exception.
- Anything in the RFC that the code makes impossible.

**Report:** `.git-exclude/review-request/032-recent-files/README.md` per slice: commits, CI runs, the derivation of the byte limit, the stand facts (each with its number), the answer to item 4, what was not shown.
