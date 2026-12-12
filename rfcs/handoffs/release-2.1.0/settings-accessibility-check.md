# Handoff — Settings dialog: what a screen reader receives (2.1.0 candidate)

**Gate: do not start until the architect's gate line at the end of this file says "GO".** It needs two things from the owner: the
owner's "go" for one real-window session, and the answer on where GUI scratch files live (see "Gate" below).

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

## Gate

The architect writes "GO" at the end of this file only after:
- the owner has said "go" for the window session (the owner then keeps hands off keyboard and mouse for it); and
- the owner has answered "Answer:" in the last section of `.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md` (where
  GUI scratch files live; the session tool's own rule says "outside the project", the owner asked for "inside the project", so the
  tool or the rule changes first, by the owner's choice).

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

Use the shared session tool (`.git-exclude/tools/gui-session/README.md`): `gs_init`, `gs_launch` with `ui.locale` seeded, `gs_snap`
for the tree, `gs_focus_key`/`gs_key` for input, `gs_press` for actions. Run `bash .git-exclude/tools/gui-session/tests/run.sh`
first. Test a release build of the commit named in the gate line. Two sessions, one after the other, never together: `ui.locale = "en"`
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

## Report

`.git-exclude/review-request/release-2.1.0-settings-a11y/README.md`. Give: the commit and the binary hash; the machine load; per session the six snapshots (compact lines, not screenshots);
the answers to Q1–Q5 per language; for Step 3 either Orca's logged text per step or the reason it was not run; every anomaly; and a
last line stating what only the owner's ears can still decide. State that the dev team made no tag, release, commit or push.

## Out of scope

The tile grid, search, other dialogs, Windows and macOS (Narrator, VoiceOver), reading page content with Orca, voice choice and
speech quality.

## Gate line

(The architect writes it here.)

- Owner's "go" for the real-window session: **received** (in chat, after the handoff was written). **Not yet GO for the dev team:** the
  owner's answer on where the isolated GUI scratch directories live (last section of
  `.git-exclude/reviewed/release-2.1.0-a2-review-2026-12-11.md`) is still open. The dev team does not start until the architect
  writes "GO" below.
