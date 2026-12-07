# Handoff — 2.1.0 Slice S2, follow-up: the `0` key resets to the default scale

Part of slice S2 ([`implementation-handoff.md`](implementation-handoff.md)); governing RFC: [`../../accepted/044-settings-screen.md`](../../accepted/044-settings-screen.md). Working model, GUI rules and "no new dependency" are as in that handoff. Directly on `main`; push to `origin/main` with a plain `git push origin main` and wait for CI before handing over (the S2 commit `73df45c` is already pushed by the architect).

## Ruling on your question (review request § 7.3)

**`0` returns to the program's default scale, always**: `ViewerSettings::default().default_scale` (1.0). Not "the scale this document opened with".

Why. `viewer.default_scale` is overwritten by every toolbar change, so it means "the scale the next document opens with", not a default. A reset key whose target moves with the document, or with the last change, is the kind of behaviour the owner calls confusing; "reset" must mean one fixed, documented value. This is a documented-behaviour change of a shortcut (it was "the default from settings", which had become "the scale at launch"), so it is a **Changed** entry in 2.1.0.

## Change scope

1. `crates/app/src/screens/viewer.rs`: remove the `default_scale` signal. `ShortcutAction::ResetScale` → `change_scale(ScaleChange::To(<the default>))`, where the default is read from `AppSettingsV1::default().viewer.default_scale` (or a named constant next to `ViewerSettings::default()` in `domain::settings`, used by both; no second literal `1.0`). The reset-epoch effect keeps taking the **reset settings'** scale, columns and page numbers (that part stays as reviewed).
2. Tests (level 1): the constant/default is what `0` targets; the existing guard `the_zero_key_does_not_read_the_live_settings_signal` is rewritten to the new rule (it must still fail if `0` reads the live signal or a per-document value).
3. Docs: `docs/src/intermediate/shortcuts.md` (`0`: "Reset the scale to the default"), `docs/src/new-users/tile-grid.md`, `docs/src/intermediate/settings.md` (line about `0`), `docs/src/contributors/release-qa.md` if it names `0`. `CHANGELOG.md` `[Unreleased]` **Changed**: "`0` resets the zoom to the default scale (it returned to the scale at launch before)".
4. The combined real-UI pass script `.git-exclude/tools/gui-session/examples/s2_settings_pass.sh`: add one assertion — change the scale with the toolbar, press `0` (focus guard first), the scale is the default. Rebuild the fixture build for the final commit (`fixtures.sh add-build HEAD`).
5. Gate green: `cargo fmt --check`, `cargo check --workspace` (0 warnings), clippy as CI runs it, `cargo test --workspace`, smoke, `ci/verify-version-consistency.sh`, `mdbook build`.

## Your other questions (answers)

* § 7.4 one new status key: **accepted**; reuse of the S1 sentence and the platform failure key is right.
* § 7.5 the file is the base except when it cannot give settings: **accepted**.
* §§ 7.2, 7.6, 7.7, 7.8, 7.10: **accepted** as written.

## Evidence plan

Level 1 only for this change; the level-3 assertion is added to the **one** combined pass, which still runs only when the owner says the machine is quiet and `GS_REQUIRE_QUIET=1`; do not run it earlier and do not run it twice.

## Prohibited shortcuts

A second literal `1.0`; reading the settings signal in the `0` handler; keeping the "opened with" signal "alongside"; changing anything else in the dialog or S1 logic.

## Review request

Append a section "Follow-up: `0` key" to `.git-exclude/review-request/2.1.0-s2-settings-screen/README.md` (same entry point): commit hash, tests by name, docs touched, the CI result of the pushed head.
