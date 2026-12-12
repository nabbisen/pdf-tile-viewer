# Handoff — Settings dialog: what a screen reader receives (2.1.0 candidate)

**Gate: do not start until the architect's line "GO 1" (Stage 1) or "GO 2" (Stage 2) at the end of this file.** The owner has given the
"go" for one real-window session and has answered where GUI scratch files live (see "Gate and stages").

Belongs to `rfcs/handoffs/release-2.1.0/release-candidate.md` § B6. Part of the 2.1.0 release candidate; no product change.

## Why

B6 asked the owner for an Orca listening check of the Settings dialog. The owner asked whether the dev team can test it. They can test
most of it. What is **already proven** on a real window (pass v3, rows R1–R5, `rfcs/handoffs/release-2.1.0-real-ui-pass/pass-v3-design.md`):
focus goes to the selected language radio; the Tab order; Escape closes one layer and focus returns to the opener; the reset question
puts focus on **Cancel**; the status line says the reset happened. What was **never tested** is the screen reader's side:

1. what the accessibility tree exposes for the dialog (role, name, description, state of each control);
2. what the live region (`role="status"`) contains at each step;
3. what Orca itself would say.

Items 1 and 2 are checkable by machine, silently. Item 3 only if Orca can run with **no sound** and without touching the owner's own
Orca or speech settings. The audible quality of a voice is the one thing that stays with the owner's ears.

## Hard rules

- **DEC-001.** Forbidden on `origin` (`nabbisen/pdf-tile-viewer`): tags and tag pushes; running *Prepare release*, `release.yml` or
  `msix-store.yml`; any GitHub Release or Store action; creating, configuring or deleting a repository.
- No product change and no commit to `main`. A defect found is reported, not fixed in the same step.
- No installs on the owner's machine. If a tool is missing, stop and report which; the owner gets the command.
- No new kind of folder under `.git-exclude/` (the owner's rule). The report uses the same convention as every earlier report,
  `.git-exclude/review-request/<name>/README.md`, with the one name given below.
- **GUI rules** (`.git-exclude/rules/project-instructions-gui-common.md`, both sections): one app instance at a time; isolated
  `XDG_*`; the session script's focus guard before every key; never re-send a key; poll with a deadline; no frame loops; no repeated
  runs to "average out"; **the first failure is the diagnosis: abort, save the evidence, report.** Record the machine load. At most
  one repeat of a session, and only if the abort was caused by something outside the app (say what).
- The owner's real settings (`~/.config/pdf-tile-viewer`) and the owner's Orca and speech-dispatcher settings are never touched.
  Never start Orca against the owner's own configuration.
- If the permission check refuses a command, stop, report the exact command and the refusal, and do not try another way.

## Gate and stages

Decided by the owner: the "go" for one real-window session, and (answer "2") the isolated `XDG_*` directories of a GUI session live in
`.git-exclude/tmp/`, so the session tool is changed first. Two stages with a review between them:
- **Stage 1 — no window:** Step 0 (the tool change) and Step 1. Start at the architect's line "GO 1" at the end of this file.
- **Stage 1b — no window:** Step 0b (the `inspect` command). Start at "GO 1b". Report, then stop.
- **Stage 2 — window:** Steps 2 and 3. Start only at the architect's line "GO 2", after the architect has reviewed Stage 1b.

## Step 0 — session tool: scratch inside the project (no window, level 1)

In `.git-exclude/tools/gui-session/` (git-excluded; this is the only place you change):
- `session.sh` `gs_init`: `GS_SCRATCH` must be **inside** `.git-exclude/tmp/` (the exact prefix `<project root>/.git-exclude/tmp/`) and
  is refused anywhere else, outside the project and elsewhere inside it. The owner's rule is that files stay in the project, and that no new kind
  of folder appears under `.git-exclude/`; the per-session `xdg-<label>` folders go below `.git-exclude/tmp/` as earlier scratch work
  did. Update the header comment and `README.md` (its examples say "outside the project").
- A self-test in `tests/` for the new rule: accepted `.git-exclude/tmp/<name>`; refused: unset, the project root, `.git-exclude/` itself,
  `.git-exclude/fixtures/...`, any other in-project path, and any path outside the project. Run `bash .git-exclude/tools/gui-session/tests/run.sh`.
- Teardown: every session ends by removing its own `xdg-*` folders and log under the scratch root (say what is kept as evidence and
  where: the report folder, not `tmp/`).
- List, without changing, anything else the tool writes **outside** the project (for example unit logs of `systemd-run --user`,
  screenshots, `mktemp`), so the architect can decide. Do not hide a write you did not change.
- No window in this step.

## Step 0b — an `inspect` command in the session tool (no window, level 1) — approved by the architect after Stage 1

Reason (your Stage 1 report): `dump` has no description, no CHECKED, no SELECTED and no relations, so moments 2–5 and Q1 cannot be
answered. In `.git-exclude/tools/gui-session/atspi_state.py` (git-excluded, the only place you change):
- a new read-only command `inspect` that prints, for the dialog's subtree (or the whole window if no dialog), one line per node:
  role, name, description, **all** state names of the node (`get_state_set`), the relations (`get_relation_set`: labelled-by,
  described-by, member-of) and the live-region attributes (`live`, `atomic`, `relevant`) if the node has them. It presses nothing,
  focuses nothing and sends no key.
- a self-test against `tests/fake_app.py` and the canned data of `test_atspi.py` (a node with a description, a checked radio, a
  relation, a live region; and the absence of each), wired into `tests/run.sh`.
- the tool's README: how to call `inspect`, and the rule that the self-tests and `fixtures.sh add-build` run with `TMPDIR` and
  `FIXTURES_BUILD_TMP` set to an absolute path **inside** `.git-exclude/tmp/` (the system `/tmp` is not used).
- Run `bash .git-exclude/tools/gui-session/tests/run.sh` with that `TMPDIR`. No window in this step. Then report under "Stage 1b" in the
  same report file and **stop**; Stage 2 waits for "GO 2".

## Step 1 — no window (level 1)

Read `crates/app/src/components/settings_dialog.rs` and its tests, and write down, per control, what the markup says the tree must
show. The architect's reading of the source (check it, do not copy it):

| element | expected in the tree |
|---|---|
| dialog | role `dialog`, modal, named by the heading (`aria-labelledby="settings-dialog-title"`) |
| language group | a `fieldset` with a `legend` (the language legend), described by `settings-language-help`; three `radio` inputs (system default with the current system language in its label, English, 日本語), exactly one checked |
| title option | a `checkbox` in its own `fieldset`/`legend`, described by `settings-full-path-help`, with its checked state |
| status region | `role="status"` **inside** the dialog (the app's own notice region is outside it and inert while the dialog is open) |
| reset | a button; after it, the question with the buttons Confirm and **Cancel**, focus on Cancel |
| background | inert while the dialog is open |

Also read `crates/app/src/i18n/en.rs` and `ja.rs` for the exact strings of each name, so Step 2 compares against the catalog and
not against what the tree happens to say.

## Step 2 — one window session per language (level 3), AT-SPI tree only, no sound

Use the shared session tool (`.git-exclude/tools/gui-session/README.md`) with `GS_SCRATCH` inside `.git-exclude/tmp/` (Step 0): `gs_init`, `gs_launch` with `ui.locale` seeded, `gs_snap`
for the tree, `gs_focus_key`/`gs_key` for input, `gs_press` for actions. Run `bash .git-exclude/tools/gui-session/tests/run.sh`
first. Test a release build of the commit named in the gate line, built with `FIXTURES_BUILD_TMP` and `TMPDIR` set to an absolute path inside `.git-exclude/tmp/`. Two sessions, one after the other, never together: `ui.locale = "en"`
and `"ja"`.

At each moment take **one** `gs_snap` and write down, for the named elements, their role, accessible name, description and states
(focused, checked, selected, modal, showing):
1. dashboard, the **Settings** button: name (not just the gear glyph), role button;
2. the dialog just opened: the dialog, the language group, the radios (names and which is checked), the checkbox, the status region
   (empty at this point), which element has focus;
3. after one arrow key on the language group: which radio is checked and focused, and the status region;
4. after toggling the checkbox: the checkbox state, the status region;
5. after **Reset** was pressed: the question, the buttons, which one has focus, the status region;
6. after **Confirm**: the status region's text, and that it is the dialog's own `role="status"`.

Per language, answer these questions explicitly (pass / fail / cannot be read from the tree, with the evidence line):
- Q1 Does every control have a non-empty accessible name equal to the catalog string?
- Q2 Is the dialog named, modal, and is the background hidden from the tree or inert?
- Q3 Does the status region exist **before** its text changes (so that a screen reader announces the change)?
- Q4 Does the status text after a change equal the catalog string for that change?
- Q5 Is the focus where the design says at moments 2, 3 and 5?

- Q6 (architect's lead L2, reviewed in `.git-exclude/reviewed/release-2.1.0-settings-a11y-stage1-review-2026-12-12.md`): at moment 5, do
  **Cancel** and **Reset** have a description, and is it the reset question? Is the question's text anywhere in the tree except as a
  plain paragraph? Report what `inspect` shows; do not conclude beyond it.
- Q7 (L1): at moment 2, does the language group carry the help text as its description, and does any radio or the checkbox have
  a description of its own?
- The language the started process really has (L3): read it from the process and compute the system-default radio's label from
  it; do not use the shell's `LANG`.

Stop at the first failure and report.

## Step 3 — Orca's own output (conditional)

Only if **all** of these hold, otherwise skip this step and say which did not:
- Orca and its tooling are already installed (they are: `orca` is on the machine; install nothing);
- Orca can be started with an **isolated** configuration (its own `XDG_*`, never the owner's) and its speech can be captured to a
  log or a file **without any audible output** on the owner's machine (for example, speech configured to a silent/dummy output in the
  isolated configuration, and Orca's own debug or speech log);
- starting it does not change anything of the owner's session.

If so: in one session (English), repeat moments 2–6, and record the text Orca *would speak* for each (the lines its log shows
after each step). If the key injection Orca needs does not work on this compositor (earlier finding: Orca cannot inject its own
navigation keys on Wayland), say so and stop: the tree evidence of Step 2 stands on its own.

## Step 3b (Stage 3) — confirm the reset-question fix (one window session, English only)

Only after "GO 3". One app instance, built from the commit named in the gate line, same tool and rules as Step 2: seed
`ui.locale = "en"`, open the Settings dialog from the dashboard, press **Reset all settings…**, take **one** `inspect` snapshot, then
`Escape` twice (question, dialog) and end with `gs_cleanup`. Expected and nothing else: `button 'Cancel'` is focused and both
`Cancel` and `Reset` have `desc='Reset all settings, including zoom and column choices?'` with a `described-by` relation. No Confirm
press, no other question, no Orca. Report under "Stage 3".

## Report

`.git-exclude/review-request/release-2.1.0-settings-a11y/README.md`. Give: the commit and the binary hash; the machine load; per session the six snapshots (compact lines, not screenshots);
the answers to Q1–Q5 per language; for Step 3 either Orca's logged text per step or the reason it was not run; every anomaly; and a
last line stating what only the owner's ears can still decide. State that the dev team made no tag, release, commit or push.

## Out of scope

The tile grid, search, other dialogs, Windows and macOS (Narrator, VoiceOver), reading page content with Orca, voice choice and
speech quality.

## Gate line

(The architect writes "GO 1" and "GO 2" here.)

- Owner's "go" for the real-window session: **received** (in chat, after the handoff was written). (Superseded by GO 1 below.) Not yet GO then: the
  owner's answer on where the isolated GUI scratch directories live (last section of
  `.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md`) is still open. The dev team does not start until the architect
  writes "GO" below.

- **GO 1** (Stage 1: Step 0 and Step 1, no window). The owner answered "2" for the scratch location (isolated `XDG_*` directories in
  `.git-exclude/tmp/`) and gave the "go" for the window session. Commit: the head of `main` when you start (record it). Report Stage 1 in
  `.git-exclude/review-request/release-2.1.0-settings-a11y/README.md` under "Stage 1" and **stop**. Stage 2 waits for "GO 2".
- **GO 1b** (Stage 1b: Step 0b, no window). Stage 1 is reviewed and accepted
  (`.git-exclude/reviewed/release-2.1.0-settings-a11y-stage1-review-2026-12-12.md`). Do Step 0b, report under "Stage 1b", and stop.
  The window sessions wait for "GO 2".
- **GO 2** (Stage 2: Steps 2 and 3, the window sessions). Stage 1b is reviewed and accepted
  (`.git-exclude/reviewed/release-2.1.0-settings-a11y-stage1-review-2026-12-12.md`, section "Stage 1b review"). Before the first window:
  (1) make `tests/test_atspi.py` remove the temp files it creates (it leaves three `tmp*.txt` in `TMPDIR` per run; line ~66,
  `delete=False`), and run `tests/run.sh` again with `TMPDIR` and `FIXTURES_BUILD_TMP` inside `.git-exclude/tmp/`; leave that folder with
  the entries it had. (2) Record the commit (the head of `main`) and build that commit's release binary. Then run the two sessions
  (English, then Japanese; one app instance at a time; the quiet gate stays on; first failure = abort and report) and Step 3 only
  if its conditions hold. **The owner keeps hands off keyboard and mouse while a session runs.** Report under "Stage 2" in the same
  report file; remove every `xdg-*` folder, log and build scratch you made under `.git-exclude/tmp/` at the end (`gs_cleanup`), keeping
  the evidence only in the report folder.
- Stage 2 is reviewed and accepted (`.git-exclude/reviewed/release-2.1.0-settings-a11y-stage2-review-2026-12-12.md`). Its Q6 finding is
  fixed in `3d5a495`. **Stage 3 is not yet "GO 3":** it waits for the owner's "go" for that one short session.
- **GO 3** (Step 3b). The owner said "go" for one short app window on the Linux desktop. Build the head of `main` (record it; the
  product code is that of `3d5a495`), with `TMPDIR` and `FIXTURES_BUILD_TMP` inside `.git-exclude/tmp/`. One session, English, exactly
  the steps of Step 3b; first failure = abort and report; `gs_cleanup` at the end, `.git-exclude/tmp/` left with the entries it had. The
  owner keeps hands off keyboard and mouse while the window is open. Report under "Stage 3" in the same report file.

- **Closed.** Stage 3 is reviewed and accepted: Cancel and Reset carry the reset question as their description
  (`.git-exclude/reviewed/release-2.1.0-settings-a11y-stage2-review-2026-12-12.md`, "Stage 3 review"). Nothing further for the dev team.
