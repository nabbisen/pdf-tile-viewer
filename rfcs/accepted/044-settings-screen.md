---
project: PDF Tile Viewer
document_family: 2.1 RFCs
language: English
date: 2026-12-07
status: Accepted — 2.1.0 (slice S2); not yet implemented
accepted: 2026-12-07 (owner; the owner may amend the text)
baseline: PDF Tile Viewer 2.0.2
priority: v2.1 committed
depends_on: RFC 031 (settings integrity), RFC 033 (modal layers and the shortcut resolver), RFC 037 (accessible names, live regions), RFC 043 (locale)
origin: Owner finding in the 2.0.2 Windows QA (2026-12-07): "No UI language switcher"
---

# RFC 044 — Settings Screen

## 1. Summary

A small **Settings dialog** with exactly what a user needs and can understand today:
the interface **language**, whether the **window title shows the full file path**, a
way to **reset** everything, and a way to **show the settings file**. Changes apply the
moment they are made. Nothing is shown that does not work.

## 2. Motivation

Choosing a language, or hiding or showing the path in the title, needs a hand-edited
JSON file. A user whose system is Japanese and who wants English (or the reverse) has
no way in the product (found again in the 2.0.2 QA). The privacy choice, `show_full_path_in_title`,
is something every user should see and understand, not discover in a document.

## 3. Principles (the owner's)

1. **No dead controls.** A control that cannot do what it says is not shown. The inert
   keys of RFC 031 § 3.5 have no control. The persistent-history choice appears only
   when RFC 032 is implemented (2.2.0).
2. **Nothing surprising.** A change applies immediately and visibly; there is no
   "Save" button to forget and no "Apply". Anything that cannot be undone by the same
   control (reset) asks once.
3. **Plain words.** Each control has a label and one sentence that says what happens,
   written for a non-technical reader, in both languages. Language names are written in
   their own language (`English`, `日本語`) and never translated, so a user who cannot
   read the current language can still find theirs.
4. **Accessible by construction.** The same keyboard and screen-reader contract as every
   other dialog (RFC 033 § 5.5, RFC 037 § 5.6).

## 4. Design

### 4.1 Entry points

- A **Settings** button (gear icon with the visible text label, not an icon alone) in
  the dashboard header and in the viewer toolbar. Its accessible name is "Settings".
- **The gear means Settings only** (amendment 2026-12-09, found by the real-window pass). The viewer's
  "More controls" toggle had used a bare gear since 2.0.0, which this RFC did not take into account: two
  gears side by side, doing different things. That toggle now shows `⋯`; a guard test keeps the gear to
  the Settings button.
- **No keyboard shortcut in 2.1.0** (amendment 2026-12-07, S1 review). The project's rule is that
  `Ctrl`/`Alt`/`Meta` combinations belong to the system or the web view and are never ours
  (`keys::descriptor_from` maps them to `Other`); a settings chord would need a new descriptor
  class and an exception to that rule, for a dialog used rarely. The buttons are reachable by
  `Tab` and activated by `Enter`/`Space`; that is enough. A shortcut may be proposed later by
  its own RFC. In zen mode the toolbar is hidden, so Settings is not offered there.

### 4.2 The dialog

A modal dialog using the shared contract of `components/modal.rs` (focus first
control, Tab trap, inert background, Escape closes exactly this layer, focus returns
to the opener). In the resolver it is a `Dialog`-layer member; with it open **no**
Base shortcut fires (the existing guarantee).

```
Settings                                                     [Close]

Language
  (•) System default (now: 日本語)
  ( ) English
  ( ) 日本語
  The language of menus and messages. "System default" follows your computer.

Window title
  [ ] Show the full file path in the window title
  Off: only the file name is shown, so folder names do not appear in screenshots or
  window lists.

Settings are stored on this computer only.
[Show the settings file]                       [Reset all settings…]
```

- **Language** is a `fieldset` with a `legend`, three native radio inputs; the current
  value is selected. Choosing one writes `ui.locale` (`null`, `"en"`, `"ja"`) and
  the whole interface re-renders in that language immediately, **including this dialog
  and the focused radio, which keeps focus**. `<html lang>` and the window title
  follow (the existing `page_meta` effect depends on the same locale value). An open
  document stays open and keeps its scroll position and scale. The live region
  announces nothing for a successful change (the visible change is the confirmation).
- **Window title** is a native checkbox with a label; it writes
  `privacy.show_full_path_in_title`. The title updates immediately.
- **Show the settings file** opens the folder in the system file manager
  (`platform` module, as "Reveal in file manager" does today). If the platform call
  fails, a status message says so, without a path.
- **Reset all settings…** is a two-step control: the first activation turns the row
  into "Reset all settings, including zoom and column choices? [Reset] [Cancel]" with
  focus on Cancel; **Reset** writes defaults (§ 4.4), `Escape` or Cancel returns to
  the first state. A reset that completes is announced once in the status region.
- The dialog contains no other setting. Viewer values (scale, columns, page numbers)
  stay in the toolbar where they are changed, and are reset by "Reset all settings".

### 4.3 Where state lives

`settings` stays the single `Signal<AppSettingsV1>` that `App` already owns
(`locale` is already a memo of `settings.ui.locale`). The dialog changes it through
one pure function, `settings_change::apply(settings, SettingsChange) -> settings`,
with `SettingsChange::{SetLocale(Option<Tag>), SetFullPathInTitle(bool), ResetAll}`.
The function is unit-tested; the component only builds the `SettingsChange`. Saving
uses RFC 031's `save`; a failed save shows the RFC 031 notice inside the dialog (the
status region) and the value stays in effect for the session. Signal borrow rule:
read, drop the guard, then set.

### 4.4 Reset

`ResetAll` replaces the settings with `AppSettingsV1::default()` **and** keeps
unknown keys in the file (RFC 031 § 3.3), i.e. it resets what the program knows. It
does not touch the user's documents or the session history. The window's size is not
part of the reset.

### 4.5 Strings and accessibility

All texts are `MessageKey`s in English and Japanese (completeness tests). Required
accessibility properties, each asserted by a test: dialog `role="dialog"`,
`aria-modal="true"`, `aria-labelledby` the heading; radios in a named group;
checkbox with an associated label; every button has a text name; the status region
exists before its text changes; focus on opening is the selected language radio;
Tab cycles within the dialog; focus returns to the Settings button on close.

## 5. Non-goals

Theme or colour choices; font size; per-document settings; export or import of
settings; a persistent-history toggle (2.2.0, RFC 032); advanced or diagnostic
options; a settings search; "About"/version text (separate, small, may be added by the
owner's request).

## 6. Compatibility and versioning

Minor release: new documented UI. No settings keys are added; the
two it writes already exist. `settings.md` gains a "Settings screen" section and says
the two keys can be changed there.

## 7. Tests and acceptance (cheapest level first)

Logic: `apply` for every `SettingsChange` including idempotence and reset keeping
unknown keys; the resolver is unchanged (no new shortcut); a test asserts that no key opens Settings.
Headless UI (Slice 2 harness; if it is not yet available the same properties are
asserted by render-to-string tests in the app crate): the dialog markup in both
languages: names, roles, label association, the radio group, no unlabeled control.
Real UI (one pass, worst case = Japanese): scratch XDG dirs; open Settings by the button on the dashboard and on the viewer toolbar; switch language both ways with a document open (document, scroll and scale
unchanged; title and `<html lang>` follow); toggle the title checkbox; reset; `Escape`
closes only the dialog; focus return; no key leaks to the viewer. Evidence follows the
GUI rules and the Test Optimization Rules (evidence plan first).
Owner check: Windows with a Japanese system language: switch to English and back.

Acceptance: a user can change the language without editing a file; nothing in the
dialog is inert; all properties above hold; docs, FAQ (the language
answer now names the dialog) and CHANGELOG updated.

## 8. Risks

| Risk | Severity | Mitigation |
|---|---:|---|
| Re-rendering all text while focus is in the dialog drops focus | Medium | The focus-keeping test in § 7; the radio element is keyed and stable |
| Strings missing for the new keys in one language | Low | Existing catalog completeness tests |
| Scope creep into more settings | Medium | § 5 is the contract; anything else is a new RFC |
| Settings opened while a document is still opening | Low | The dialog is a modal layer; the background is inert (RFC 033); opening is allowed, the render pipeline is unaffected |
