# Work order — real-window pass, version 3 (S2 rows)

**Status: APPROVED by the owner on 2026-12-08 (D1 as revised, D2). This is the work order; it replaces addendum 2 of `implementation-handoff.md` (which stays as the record).** Work in two steps with a review between them: Step 1 and 2 use no window; Step 3 uses the window and starts only after the architect has reviewed Steps 1–2 and the owner has said "go" (the owner then keeps hands off keyboard and mouse for the run; other projects keep running).

## Why a redesign and not another attempt

Three attempts, four different causes, only one of them the application: (1) the load-average gate; (2) a real defect, three Tab stops for a radio group (fixed, `b48a8bb`); (3) a gate switched off by an override. The structure also hides answers: the script is one long chain from one launch, so the first failure hides everything after it, and a repeat re-runs everything before the failure. Both are properties of the *test design*, not of the application. The redesign changes the design, not the questions.

## Decisions (approved)

- **D1 — what "quiet" means: make the test insensitive to load, and gate only on what is measured.** (Revised 2026-12-08 after the owner's questions about where the old numbers came from: `load1 < 1.0` was a round number chosen in Slice 1 for timing measurements, on a machine with 32 logical CPUs it is 3 % of capacity; the idle ≥ 90 % / pressure ≤ 5 figures of addendum 1 were my guesses. No threshold in this design is a guess: each is derived from the script's own waits, below.)
  **(a) Remove the dependence on load from the rows.** No *fixed sleep followed by a single read* anywhere in a row script (the S2 script has such patterns: press Tab, `sleep 0.3`, read the focus once; and others). Every expectation is a poll with a deadline (`wait_for`: every 0.2 s, up to 5 s) that reports the observed state on timeout; the tool's `gs_key` may keep its short settle delay, but no assertion may rely on it. A lint in the tool's tests (`tests/test_rows_lint.sh`) fails when a row script contains a bare `sleep` line outside a polling loop. With this, a slower app makes a row take longer, not fail.
  **(b) A measured wake-up gate, replacing the load average, idle and pressure figures.** Before each launch the tool measures how late short sleeps wake up: 200 sleeps of 10 ms (about 2 s), recording the overshoot of each. The decision is a **pure function** of that list (unit-tested with fixtures: all zero, one outlier, uniformly late, empty list). Thresholds, derived from the script's waits: **p99 overshoot ≤ 25 ms** (the poll interval is 200 ms, so a poll is never late by more than ~12 % of its period) and **max overshoot ≤ 100 ms** (half a poll interval; against the 5 s deadline that leaves at least 50 deadlines of margin for the app's own work). The question it answers is the one that matters: can the app (and the harness) get CPU promptly right now? It is the same test on any machine.
  **(c) Calibrate once, with the numbers shown.** Before the first use, the dev runs the probe ten times at different moments, including while another project's tests run, and records the overshoot distribution (p50/p99/max) in the review request. The thresholds above start as the values; they may be changed only with those numbers next to the change, never to make a run pass.
  **(d) Builds.** Refuse only while a build of **this project** runs (a `cargo`/`rustc`/linker process whose working directory is under this repository); builds of other projects are allowed.
  **(e) Records, never gates:** `load1`, CPU idle, CPU pressure, and the five busiest processes at launch and at the end of each row go into the footer. The focus guard (the focused window must be the app under test before every key) stays unchanged; it is what protects against input going to another window.
  `GS_QUIET_LOAD_MAX` is removed; `GS_REQUIRE_QUIET=1` stays the default and means (b) + (d). The owner's rules file is not touched.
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
2. Preflight without a window: the tool's self-tests (new cases for D1: the pure wake-up decision with fixtures; own build refused, foreign build allowed; the rows lint), `bash -n` on every row script, the calibration of D1 (c) once.
3. Order: C0 (old build, R1) → R1 → R2 → R3 → R4 → R5. One instance at a time; after each row the teardown check (none left, screen-reader setting unchanged).
4. Records per row: the CPU/pressure/`load1`/busiest-processes record at launch and at the end, stderr bytes, panics, `[modal]` lines.
5. A row answer of *fail*: save the evidence (screenshot, the settings file, the `focused` line), go on. A harness anomaly: stop everything, report.
6. Report: one table, one line per row (pass / fail / not run, with the artefact), then C0's result, then anything unexpected not chased.

## Not in this design

Performance numbers; other dialogs; Windows/macOS; Orca; any product change (a defect found is reported, not fixed in the same step).

## Work order

**Step 1 — tool and scripts, no window (level 1).** In `.git-exclude/tools/gui-session/`: the quiet gate of D1 (a)–(e): the wake-up probe with the pure decision function and its fixtures, project-only build check, records in the footer, `GS_QUIET_LOAD_MAX` removed, `tests/test_quiet.sh` rewritten for the new gate, `tests/test_rows_lint.sh`; deep-merge seeding in `gs_make_xdg` if needed (with a test); the five row scripts `examples/s2_r1_dialog_keyboard.sh` … `s2_r5_reset.sh` plus a thin `examples/s2_rows.sh` that runs C0, R1 … R5 in order with the D2 protocol (row answer *fail* is recorded and the run continues; a harness anomaly stops everything). Replace every fixed sleep-then-read by a deadline poll. All tool self-tests green; `bash -n` and shellcheck-level care on every script. The old `s2_settings_pass.sh` stays untouched as the record.
**Step 2 — calibration, no window of the app.** D1 (c): ten probe runs at different moments (include one while another project's tests run), the distribution in the review request, the thresholds confirmed or changed *with the numbers shown*.
**Hand-over after Steps 1–2:** `.git-exclude/review-request/2.1.0-real-ui-pass-v3/README.md` with: what changed per file, the self-test output, the calibration table, the lint result, what is not proven (the real window). **Stop there.** The architect reviews; the owner then says "go".
**Step 3 — the run (after "go").** Build the current head first (no build of this project during the window), then `s2_rows.sh`. Report per the protocol below into the same review request (a section "Run"), one table line per row plus C0.

Rules unchanged: one instance at a time, scratch `XDG_*`, never re-send a key, no loops, a defect found is reported and not fixed in the same step, the permission check is never worked around (if a command is refused, stop and say which).

## Step 3 — addition after the review of Steps 1–2 (accepted 2026-12-08); start only after the owner's "go"

The wake-up probe does not measure the CPU share the app gets (shown by the calibration check). D1 (b)'s claim is corrected: **it refuses a stalled machine (late wake-ups), nothing more.** No further gate is added and no limit changes. Instead, a result must be judgeable from the app's own response times:

1. Before the run, with no window: `row_wait` prints how long the wait took (seconds, two decimals) on its line, on success and on timeout; the row's footer names the slowest wait and its label; the runner's summary has that figure per row. Correct the description of the probe in `wakeup.py` and the tool README. Run `tests/run.sh` again (all green) and the lint. Change nothing else.
2. Then run as in § 7 of your review request (build the current head first).
3. Report into the same review request, section "Run": the summary table with the slowest wait per row, C0's result, and for any FAIL the evidence files and your reading of whether the response times point to a slow machine.

If any command is refused by the permission check, stop and say which.

## Step 3 — "go" given by the owner (2026-12-09)

Item 1 is verified by the architect (durations printed, probe description corrected, `tests/run.sh` green). **Run items 2 and 3 now.** The owner keeps hands off keyboard and mouse for the run; other projects keep running.

This "go" covers **one** run of `s2_rows.sh` (C0, then R1–R5). If it stops on a harness anomaly, or C0 does not fail at Tab 5, report and stop; do not start it again.

## Step 3 — second run, R1–R5 (starts only when the owner sends "go"; that message is the permission)

The first run (2026-12-09) answered C0: R1 sees the defect on a real window (Tab 5 on the system-default radio). R1 ended in a harness anomaly before its first key: another window had the focus. Cause unknown. R1–R5 are unanswered.

Changed by the architect since (tool only, no window; `tests/run.sh` green): a failed focus guard now also prints a `focus record` line (window id, app id and pid focused before and 0.3 s after the request; never a title); `s2_rows.sh BINARY --control-from <C0 folder>` judges the answered C0 again instead of running it. The guard's decision, the rows and the limits are unchanged.

```
bash .git-exclude/tools/gui-session/fixtures.sh add-build HEAD
OUT=.git-exclude/review-request/2.1.0-real-ui-pass-v3/run2 GS_SCRATCH=<scratch outside the project> \
  bash .git-exclude/tools/gui-session/examples/s2_rows.sh .git-exclude/fixtures/builds/<head>/bin/pdf-tile-viewer \
  --control-from .git-exclude/review-request/2.1.0-real-ui-pass-v3/run/C0
```

Report into the same review request, section "Run 2". One run only. On an anomaly, copy the `focus record` line into the report and stop; do not investigate other terminals, processes or the compositor's configuration.

## Step 3 — R2 alone, once (D2); starts only when the owner sends "go"

Run 2 (2026-12-09): R1, R3, R4, R5 **PASS**. R2's FAIL was a harness fault (the language check matched the window's title-bar `Close` button), so R2 is unanswered. Fixed by the architect (tool only): the language is read from the dialog's title and checkbox label, which must agree; the fake app has the title-bar buttons (the dry run failed with the old check) and a case where the text never changes. `tests/run.sh` green.

```
bash .git-exclude/tools/gui-session/fixtures.sh add-build HEAD
OUT=.git-exclude/review-request/2.1.0-real-ui-pass-v3/run3 GS_SCRATCH=<scratch outside the project> \
  bash .git-exclude/tools/gui-session/examples/s2_r2_language_switch.sh .git-exclude/fixtures/builds/<head>/bin/pdf-tile-viewer
```

Report into the same review request, section "Run 3". One run only; a FAIL or an anomaly is reported, not repeated.

The build for this run includes the change of the "More controls" symbol (RFC 044 § 4.1 amendment). On a PASS, R2 now also saves `viewer-after.png` (evidence only); name it in the report.
