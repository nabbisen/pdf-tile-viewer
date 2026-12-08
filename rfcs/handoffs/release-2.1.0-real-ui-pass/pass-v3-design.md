# Design — real-window pass, version 3 (S2 rows), for the owner's approval

**Status: DRAFT. Do not start before the owner has approved decisions D1 and D2 below.** It replaces the dispatch of addendum 2 (which asked the dev team to switch the load gate off with an environment variable: a patch on a poor measure, refused by the permission check, rightly). Addenda 1 and 2 of `implementation-handoff.md` stay as the record.

## Why a redesign and not another attempt

Three attempts, four different causes, only one of them the application: (1) the load-average gate; (2) a real defect, three Tab stops for a radio group (fixed, `b48a8bb`); (3) a gate switched off by an override. The structure also hides answers: the script is one long chain from one launch, so the first failure hides everything after it, and a repeat re-runs everything before the failure. Both are properties of the *test design*, not of the application. The redesign changes the design, not the questions.

## Decisions for the owner

- **D1 — what "quiet" means (a change of the tool, reviewed, no override).** The load average is a poor proxy: a steady single-core job of another project raises it to ~1 while the CPU is idle. Replace the gate in `.git-exclude/tools/gui-session/session.sh` by what the pass actually needs: **(a)** CPU room: idle ≥ 90 % over a 5 s sample and `/proc/pressure/cpu` `some avg10` ≤ 5.00 (if the file is missing: say so and rely on idle); **(b)** **no build of this project** is running (a `cargo`/`rustc`/linker process whose working directory is under this repository); builds of *other* projects are allowed; **(c)** the existing focus guard (the focused window must be the app under test before every key) stays as it is and is what protects against input going elsewhere. `GS_QUIET_LOAD_MAX` is removed; `load1`, CPU idle, pressure and the five busiest processes are **recorded** at launch and at the end, never gated. Your rules file is not touched; `GS_REQUIRE_QUIET=1` stays the default and means this.
- **D2 — rows are independent.** Each row is its own script with its own launch, scratch directory and seeded settings. A row that ends with **a wrong answer** (the application did not do what is expected) is an *answer*: it is recorded and the next row still runs. Only a **harness anomaly** aborts the whole run: focus taken by another window, a second instance, an instance left after teardown, the CPU gate failing at a launch. This amends "the first failure ends the run" for application answers only; "no loops, never re-send a key, no repeated measurement" stay. A failed row may be re-run **alone, once**, after a fix, never the others.

## Why each row needs a window (and what is already proven without one)

| Row | Question | Already proven below level 3 | Why a window is still needed |
|---|---|---|---|
| R1 dialog keyboard | Open → focus on the selected radio → Tab order → Escape closes → focus back | the tab-stop list (node test on the real helper, `b48a8bb`); layer resolution; modal contract tests | what WebKitGTK does with `focus()`, `inert` and the restore |
| R2 language switch | Switching language keeps focus on the radio, text changes, tiles do not move, file says `en`; arrow keys select | the settings change logic, the file write | RFC 044's own top risk: a re-render of all text while focus is in the dialog |
| R3 title | The checkbox adds and removes the path in the window title; the file agrees | the title string, the file write | the real window title (tao) |
| R4 `0` key | After the scale was changed, `0` gives **1.0** | the resolver; the viewer's scale function | the settings signal following the viewer (the earlier defect lived in this flow) |
| R5 reset | Question step; Escape goes back one step; keys do not reach the viewer; confirm resets the file and the open viewer follows | the reset logic, `apply_change` | the reset epoch reaching an open viewer; Escape layering |

## Row scripts (each: seeded start, short, one question)

Seeding replaces driving the UI into a state. `gs_launch LABEL BIN '<json>'` already takes extra settings; if it cannot express nested keys (`ui.locale`, `viewer.default_scale`), extend `gs_make_xdg` to deep-merge and give that its own tool self-test.

- **R1** seed `ui.locale = "ja"`. Dashboard → Settings button → focus on `日本語` → **Tab ×5 expected exactly: checkbox, Show the settings file, Reset, Close, `日本語`** (print each press) → Escape → dialog gone, focus on the Settings button. Evidence: the printed sequence, focus line, one screenshot (presence, not clipping judgement).
- **R2** seed `ui.locale = "ja"`, `viewer.default_scale = 1.2`. Open fixture, open dialog from the toolbar, focus on `日本語`; focus English; Space → interface in English, focus still on the English radio, tile rectangles identical before/after, file `ui.locale = "en"`; then ArrowDown → `日本語` (interface Japanese, focus on that radio, file), ArrowUp → back. Each key sent once.
- **R3** seed `ui.locale = "en"`. Open fixture, open dialog, title has no `/`; Space on the checkbox → title has a path, file `true`; Space → gone, file `false`.
- **R4** seed `viewer.default_scale = 1.2`. Open fixture (scale must be 1.2), focus inside the viewer, key `0` → scale 1.0.
- **R5** seed `ui.locale = "en"`, `viewer.default_scale = 1.2`, an unknown key, a window size. Open fixture, open dialog, Reset → question, focus on Cancel; Escape → back one step, file unchanged, dialog still open; `z` and `plus` change nothing in the viewer; Reset → Confirm: file has locale `null`, scale `1.0`, window size and unknown key kept; the open viewer is at 1.0; the dialog's status line says so; Escape closes, focus back.

The existing assertions of `s2_settings_pass.sh` are reused; the work is splitting and seeding, not new assertions (except the Tab order and the arrow steps already added). The S1 results (S1-1 … S1-3, pass) stand.

## Control run C0 (proves R1 can see the defect)

R1's Tab sequence is brand new and has never run on a window. Before the real R1, run R1 against the **old** build (`fixtures/builds/09e1cf8c583c`, which has the three-tab-stop bug). Expected: it **fails at Tab 5** (focus lands on the *system-default* radio, the wrap target of the old list, instead of `日本語`). If it passes, the test cannot see the defect: stop and report. Rationale of the expected press: with the old list (system, English, `日本語`, checkbox, …) Tab 1–4 go checkbox, Show, Reset, Close exactly as in the new build; only the wrap differs. This is a mutation check at level 3, costs one short launch, and is the proof that a later pass of R1 means something.

## Run protocol

1. Build the current head first (no build of this project in the window). Record the commit and binary hash.
2. Preflight without a window: the tool's self-tests (they must include new cases for D1: idle high/low, pressure high/low/missing file, own build refused, foreign build allowed), `bash -n` on every row script.
3. Order: C0 (old build, R1) → R1 → R2 → R3 → R4 → R5. One instance at a time; after each row the teardown check (none left, screen-reader setting unchanged).
4. Records per row: the CPU/pressure/`load1`/busiest-processes record at launch and at the end, stderr bytes, panics, `[modal]` lines.
5. A row answer of *fail*: save the evidence (screenshot, the settings file, the `focused` line), go on. A harness anomaly: stop everything, report.
6. Report: one table, one line per row (pass / fail / not run, with the artefact), then C0's result, then anything unexpected not chased.

## Not in this design

Performance numbers; other dialogs; Windows/macOS; Orca; any product change (a defect found is reported, not fixed in the same step).
