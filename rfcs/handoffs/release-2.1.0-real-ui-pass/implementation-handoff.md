# Handoff — 2.1.0 combined real-window pass (S1 + S2), one run

Not an RFC slice: a measurement task. It answers, on a real window, the questions that levels 1–2 could not (S1 settings integrity and Escape; S2 settings screen). Governing material: `rfcs/accepted/031-settings-integrity-and-recovery.md`, `rfcs/accepted/044-settings-screen.md`, `rfcs/done/033-keyboard-routing-and-dismissal-model.md` § 12, and the review records `.git-exclude/reviewed/2.1.0-s1-review-2026-12-07.md`, `2.1.0-s2-review-2026-12-07.md`, `2.1.0-s2-followup-review-2026-12-07.md`. The GUI evidence rules and the Test Optimization Rules apply in full.

**The owner has said the machine is quiet now (2026-12-08).** This is the window. Do not use it for anything else, and do not start any other heavy process (no parallel builds, no test runs) while the pass runs. Build first, then run the pass.

Working model: directly on `main`, one actor. No product code change in this task. If the pass shows a defect, **stop and report it**; do not fix it in the same step.

## Preparation (before the window is used)

1. Build the release binary of the **current head of `main`** (not the old fixture build `3c693f9`: since then the lockfile changed `serde_json`, which reads the settings file, so the binary under test must contain it). Put it under `fixtures/builds/<short-hash>` the way the earlier builds were.
2. Read `.git-exclude/tools/gui-session/examples/s2_settings_pass.sh` and `s1_settings_pass.sh` and check that their assertions match the **accepted** behaviour: the `0` key resets to the program default scale **1.0** (follow-up `rfcs/handoffs/release-2.1.0-s2-settings-screen/follow-up-reset-key.md`), not to "the scale the document opened with"; idle Escape does nothing and never leaves the document (RFC 033 § 12). Fix the *script* if it asserts older behaviour; say so in the report.

## The questions (the evidence plan; nothing else is measured)

| # | Question | Pass condition |
|---|---|---|
| S1-1 | A damaged settings file: does the app start with defaults, show the one notice (no path in it), and leave `settings.corrupt-<unix-seconds>.json` next to the file with the original bytes? | notice text present once; backup exists and equals the damaged bytes; app usable |
| S1-2 | A settings file with a newer `schema_version` and an unknown key: is the unknown key still in the file after the app saved a setting? | unknown key present, `schema_version` not lowered |
| S1-3 | Idle Escape (no dialog, no field focus, document open): nothing happens; the document stays open | document still shown; no dashboard |
| S2-1 | The Settings dialog opens, focus goes to its first control, Tab stays inside, Escape closes it and focus returns to where it came from | as stated, observed on the window |
| S2-2 | Switching the language keeps keyboard focus on the radio just chosen, and the dialog text changes language | focus unchanged after the switch; text changed |
| S2-3 | The full-path-in-title checkbox changes the window title and the file records it | title changes both ways; file value matches |
| S2-4 | Reset (two steps, focus on Cancel at step 2): Cancel changes nothing; confirm restores defaults and an open viewer follows | file defaults; viewer zoom/columns/page-number back to defaults |
| S2-5 | The `0` key sets the scale to **1.0** after the scale was changed | scale 1.0 |

Japanese dialog text is checked only for presence and for no clipped or overlapping text in a screenshot; whether the Japanese is good is the owner's reading, not yours.

## Rules for the run (owner's GUI rules, restated)

One instance of the app at a time. Isolated `XDG_CONFIG_HOME`/`XDG_DATA_HOME` in a scratch directory, never the owner's. `GS_REQUIRE_QUIET=1` stays on. Verify the focused window before every send of input; never re-send a key; poll with a deadline. No frame loops, no repeated measurements to "average out" a result. **The first failure is the diagnosis: abort, save the evidence (screenshot, the settings file, the load figure), and report.** Record the machine load next to the result. At most one repeat of the whole pass, and only if the abort was caused by something outside the app (say what).

## Not in this task

Any product code change; the Orca listening session (owner); the Windows and macOS checks; performance numbers; new test scripts beyond fixing the two named above.

## Review request

`.git-exclude/review-request/2.1.0-real-ui-pass/README.md` (single entry point): the commit built; the table above with the observed answer per row (and the artefact that shows it); the load figures; anything aborted and why; script changes made; anything unexpected that you saw but did not chase.

## Addendum 2026-12-08 — decision after the aborted first run

The first run was refused by the quiet gate (`load1` 1.07) because another project's measurement holds one core; the CPU was ~97 % idle. The dev followed the rule correctly. Owner: those other processes do not affect these tests. Decision for **the one repeat** (the whole pass, from the first row; the S1-1 answer of the first run stands as a recorded result but is measured again by the script):

- `GS_REQUIRE_QUIET=1` stays on, with **`GS_QUIET_LOAD_MAX=1.5`** for this pass only (the owner's rules file is not changed; the variable is the one the tool provides). Record the value next to every result.
- Before the run, record: `load1`, overall CPU idle over a few seconds (for example `vmstat 1 5`), and `/proc/pressure/cpu` (`some avg10`). **The pass is invalid and aborts** if CPU idle is below 90 % or `some avg10` is above 5.00; write the figures and stop. Do not touch the other project's processes.
- A **build** is not allowed during the window (it takes `load1` to ~6): build first, wait until the load has fallen, then start.
- Everything else of this handoff is unchanged: one instance, first failure is the diagnosis, no loops, no re-sent keys. This is the only repeat; if it aborts again, stop and report.

## Addendum 2 — 2026-12-08: the S2 rows, one more pass (owner: "Yes"; other projects' processes keep running)

The repeat of addendum 1 answered S1-1 … S1-3 (pass) and aborted at S2-1 on a real defect (a radio group was three Tab stops), fixed and accepted in `b48a8bb` (`follow-up-radio-tab-stop.md`). The owner allows **one more pass for the S2 rows** (S2-1 … S2-5). **Other projects' processes are running and cannot be stopped**; they are not an obstacle by themselves.

What "quiet" means for this pass (replaces the load-average gate):

1. **The CPU has room.** Before launching, and again right after the run, record `vmstat 1 5` (idle) and `/proc/pressure/cpu` (`some avg10`). Valid only if idle ≥ 90 % and `some avg10` ≤ 5.00 at both points. Record `load1` for the log, but **do not gate on it**: set `GS_QUIET_LOAD_MAX` high enough to be inert for this run (for example `8`) and say so. If the CPU check fails, abort and report the figures; do not wait for the other work to stop.
2. **Nothing else sends input to this desktop's windows.** Before the run, list what is using CPU (`ps -eo pid,etime,pcpu,args --sort=-pcpu | head`) and check that none of it is a GUI test or anything that types, clicks or opens windows. Record the list at the start and the end. Verify the focused window before every send (rule unchanged); a focus change you did not cause is an anomaly: abort. The owner will not touch the keyboard or mouse during the run.
3. **No build during the window.** Build the **current head of `main`** first (the modal code changed since the last build), wait for the load to fall, then run.

Everything else is unchanged: one instance, scratch `XDG_*`, first failure is the diagnosis, no loops, never re-send a key, poll with a deadline. If the script supports running the S2 part alone, run only that; otherwise run the whole pass (the S1 part answers again, harmlessly). The S1 results already recorded stand. This is the last pass for the 2.1.0 candidate unless it finds a defect: then stop and report.

Review request: the same `.git-exclude/review-request/2.1.0-real-ui-pass/README.md` (overwrite it with this run; keep the earlier logs, rename them if the names would clash), with the CPU and process records of both points next to every row.
