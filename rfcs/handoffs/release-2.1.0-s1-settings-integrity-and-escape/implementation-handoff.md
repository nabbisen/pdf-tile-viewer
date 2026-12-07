# Handoff — 2.1.0 Slice S1: Settings Integrity (RFC 031) and Escape Step 2 (RFC 033 § 12)

Governing RFCs: [`../../accepted/031-settings-integrity-and-recovery.md`](../../accepted/031-settings-integrity-and-recovery.md) and [`../../accepted/033-keyboard-routing-and-dismissal-model.md`](../../accepted/033-keyboard-routing-and-dismissal-model.md) § 12 (amendment 2026-12-07). Both are accepted by the owner. This handoff executes them; it must not redefine them. If an RFC text and the code disagree in a way the RFC did not foresee, stop and write the question into the review request; do not choose silently.

Working model: directly on `main`, one actor, hand over with the commit hash, `main` green. No tags, no releases (DEC-001). The version stays `2.0.2`; this is `[Unreleased]` work for 2.1.0 (CHANGELOG, no version change). **No new dependency** (RFC 031 § 4). **GUI rules apply** — `.git-exclude/rules/project-instructions-gui-common.md`, both sections *GUI Evidence and Automation Rules* and *Test Optimization Rules*; start every real-UI session with the shared session script `.git-exclude/tools/gui-session/session.sh` (isolation of all four XDG directories, one instance, window size at launch, absolute screenshot path, focus guard before every key, poll-with-deadline instead of sleeping). Re-read the files; line numbers have moved.

## Evidence plan (state it first in the review request, as the rules require)

| Question | Level | Capture |
|---|---|---|
| Does every load/save outcome of RFC 031 § 3.1–3.3 behave as specified? | 1 — logic and state: unit tests against a temp directory, no UI | none |
| Does `normalize_locale_tag` return the right result for every row of § 3.4? | 1 | none |
| Does the dismissal table of RFC 033 § 12 hold, including "nothing open does nothing"? | 1 — the resolver matrix | none |
| Do the notice texts exist in both languages with `role="status"` and no path? | 2 — headless: the existing app render tests / catalog completeness tests | none |
| Does the real app show the damaged-file notice once and keep the backup? Does a newer-schema file keep its unknown key after a toolbar change? Does `Escape` with a document open and nothing else open leave the document as it is? | 3 — real UI, **one** pass, English, 1280x720, Wayland backend (keyboard test) | at most 3 screenshots: the notice; the viewer before and after the idle `Escape` (byte compare, look only if they differ). Prefer recorded state (file bytes, AT-SPI state) over pictures. |

Do not repeat the real-UI pass on unchanged code. One baseline only where something is compared.

## Part A — RFC 031 (settings integrity and recovery)

1. **`normalize_locale_tag`** (pure, `domain`, with `tests.rs`): the table of RFC § 3.4 as test cases, including `ja`, `JA`, `ja-JP`, `ja_JP`, `ja_JP.UTF-8`, `en_GB.UTF-8`, `fr`, `zh-CN`, `""`, `"123"`, a 36-character string, a string with a space. `Locale::from_tag` / `Locale::resolve` in `crates/app/src/i18n.rs` use it. An unrecognisable value behaves as unset (system language) **and** is reported (item 5). `choose_locale` (RFC 043) is not changed.
2. **`SettingsStore::load`** (`crates/app_services/src/settings_service.rs`): add `NewerSchema`; add a `locale_unrecognised: bool` result next to the outcome (a value can be both `Loaded` and unrecognised). The damaged-file path uses the bounded backup of RFC § 3.2: `settings.corrupt-<unix-seconds>.json` (counter suffix on a collision, never overwrite), keep the newest three, delete older ones. A file whose JSON parses but has the wrong shape counts as damaged.
3. **`SettingsStore::save`** returns `io::Result` and implements RFC § 3.3: read the current file as `serde_json::Value`, write every known key from the struct into it, keep every unknown key at every level; `schema_version` = max(file, program) and never lowered (so `sanitized()` must stop forcing the constant into the *file*; the in-memory struct may keep the current version); temp file in the same folder created with `create_new`, Unix mode `0600`, `sync_all`, `rename`; on any error remove the temp file and leave the old file. A file that does not parse at save time is moved aside by the same backup routine first.
4. **No silent save failures.** Replace every `let _ = ….save(…)` (at least `crates/app/src/screens/viewer/persistence.rs`) by handling the `Result`. Add a grep guard test in `crates/app/src/tests/` that fails on `let _ = ` followed by a `.save(` call, in the style of the existing guards.
5. **One notice region.** `App` owns a single `role="status"` live region (present in the DOM before any text appears) fed by a context `Signal<Option<SettingsNotice>>`, where `SettingsNotice` is an enum of message **keys** (no `String` state): `DamagedFile`, `NewerSchema`, `NoConfigDir`, `LocaleUnrecognised`, `SaveFailed`. The startup notices of RFC § 3.1 appear **once per start**, are dismissible with a labelled button, and never contain a path. Add a "Show the settings file" button to `DamagedFile` using the existing platform call (a failure there sets a status key, never a path). Every text is a `MessageKey` in English and Japanese; extend the completeness tests. Layering and focus: the region is not a modal; it must not take focus.
6. **Docs:** `docs/src/intermediate/settings.md` (a "Keys that are ignored" section for the three inert keys, `ja_JP` and the accepted tag forms, the damaged-file behaviour and the backup names/limit, the newer-schema note, last-writer-wins for two instances); `docs/src/new-users/faq.md` (language answer); `docs/src/contributors/dev.md` only if it describes the save path.

## Part B — RFC 033 § 12 (Escape never leaves the document)

1. In `crates/domain/src/shortcuts.rs`: delete `ESCAPE_LEAVES_DOCUMENT_WHEN_IDLE`, the `resolve_with` parameter and the "back to the dashboard" outcome; `Dismiss` with nothing open resolves to the idle outcome and the viewer ignores it (no `Phase` change). Delete the tests of the removed branch; keep the full matrix and add the idle row. No new constant, no feature flag.
2. `crates/app/src/screens/viewer.rs` (and anywhere the outcome is matched): exhaustive `match`, no wildcard.
3. The **Back** button keeps its text and accessible name.
4. Docs: `docs/src/intermediate/shortcuts.md` — remove the "Nothing open → returns to the dashboard" row and the 2.0.x note; say that Back is the way to the start screen. `docs/src/contributors/release-qa.md` — update the Escape lines. `docs/src/contributors/dioxus-desktop-lessons.md` — only if a statement about the idle fallback exists.

## Both parts

- `CHANGELOG.md` `[Unreleased]`: **Changed** — Escape no longer leaves the document; a damaged settings file is reported and kept (bounded backups); settings keep keys the program does not know; **Fixed** — `ja_JP` and similar language tags; settings save errors are no longer ignored; **Documentation** — the ignored keys.
- `ROADMAP.md` and `rfcs/README.md` are the architect's; leave them.
- Gate green on `main`: `cargo fmt --check`, `cargo check --workspace` (0 warnings), `cargo clippy` as CI runs it, `cargo test --workspace`, smoke, and `ci/verify-version-consistency.sh`.

## Non-change scope

The Settings dialog and any new control (RFC 044, next slice); persistent history; `persist_recent_files` stays inert; no new setting keys; no lock files; no change to window-size persistence; Linux packaging, licences, MSIX (RFC 045–047); the system-locale function `choose_locale`.

## Prohibited shortcuts

A new crate; `String` for notice state; a path in any user-visible text; `let _ =` on a save; a wildcard arm on the new enums; setting the removed constant to `false` instead of deleting it; rewriting the file from the struct alone (it must merge); lowering `schema_version`; leaving a damaged file in place; hard-coded UI strings; claiming the Japanese text was read by a speaker (the owner checks that).

## Acceptance criteria

RFC 031 § 2 findings F1–F7 closed as § 3 states; RFC 033 § 12 acceptance (idle `Escape` changes nothing, state compared before/after; every other row unchanged); both languages complete; grep guard in place; docs and CHANGELOG match; gate green; the single real-UI pass recorded with its answers.

## Review request

`.git-exclude/review-request/2.1.0-s1-settings-integrity/README.md` (single entry point): the evidence plan with the answers, the test list with names, before/after of `settings.json` bytes for the newer-schema case, the three captures if taken, deviations (there should be none), and any question you had to stop on.
