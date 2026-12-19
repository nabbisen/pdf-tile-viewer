# RFC 050 — follow-up measurements (three read-only checks; nothing is committed)

Why: the review of `.git-exclude/review-request/050-search-nav/README.md` accepted the code (`1df1725`, CI green) but found three things that are **unproven**, and the stand can
answer all three cheaply. Governing: `rfcs/accepted/050-search-next-previous.md` § 5.5 (IME), § 5.3 (status), `rfcs/handoffs/release-2.2.0/050-search-navigation.md`.

Rules as in the 050 handoff, **plus one new one**: the first command of the session is `export TMPDIR=<your scratch folder>/t` (create it); every tool then writes its temporary files
inside the project. (Two slips to `/tmp` in two tasks; this makes a third impossible. A self-test of ours that must write elsewhere: stop and report.) Main only, no install, no tag/release
action, Broadway only (`.git-exclude/tools/orca-silent/` `app-doc`), each key once, deadlines on every wait, the first anomaly is the diagnosis, read the driver's start-state lines before
calling anything an app defect. Part 1 edits the source **temporarily** (as in your mutation runs: copy, edit, build, restore, sha256 equal, `git status` clean); the instrumented build is never committed and
its binary is deleted at the end.

## Part 1 — does the IME guard survive the real event path? (no input method needed)

Unproven today: `Composition::ended` clears `just_ended` in a task that is `spawn`ed. The two events a WebKit input method sends (`compositionend`, then `keydown Enter`) travel **separately**
from the page to Rust; the spawned task may already have run, so the guard may be gone when the `Enter` arrives. A real input method cannot be driven on Broadway, but **the page can dispatch the same two events
itself**: add, in a scratch-only instrumented build, a debug key (for example `F9`, on the viewer root) that runs one `eval` which, **in one JavaScript task** and in this order, dispatches on the search field
(`document.querySelector('.search-input')`): (a) `new CompositionEvent('compositionend', {bubbles:true, data:'x'})`, then `new KeyboardEvent('keydown', {key:'Enter', bubbles:true, isComposing:false})`.
Variants, each its own run, each started from a fresh app, results panel state recorded before/after (the status line text and the AT-SPI focus):

| # | What the page dispatches | Expected by the design |
|---|---|---|
| a | `compositionend`, then `keydown Enter (isComposing false)` immediately (the WebKit order) | **no search, no step** (status unchanged) |
| b | `compositionend`, wait 1 s, `keydown Enter (isComposing false)` | the Enter acts (new search, or a step when a finished search exists) |
| c | `keydown Enter (isComposing true)` | ignored |
| d | `keydown Enter (isComposing true)`, then `compositionend`, wait 1 s, `keydown Enter (isComposing false)` (the Chromium/WebView2 order) | the first ignored, the **last acts** (the guard must not stick) |
| e | `compositionstart`, nothing else, wait 1 s, `keydown Enter (isComposing false)` | ignored (composition still running) |

Do the same with a finished search present (so that an acting Enter is a *step*) and without one (a *new search*), for **a** and **b** only. Record per variant the raw status text before/after.
If (a) **acts** (the guard is gone when the Enter arrives): stop after recording (b)–(e) so the picture is complete; do not fix; this is the architect's design question (an event-count based flag
or a field-side flag set in JavaScript). If everything matches the table: say so; the guard is then proven for the **Rust side of the path**, and only the real input method's order remains the owner's check.

## Part 2 — the lost first characters of typing (a delay sweep, nothing else)

The report of the 050 task shows the first two typed characters lost in 4 of 8 first typings (also on the old build), while slice 2b Part D (click, wait 0.5 s, `a` `b`) lost nothing in 3 of 3.
Do **not** hunt a cause. Measure what the delay does: fresh app per run, open the search panel **by its button** (the field gets focus by the panel's own mount) in one series and **by a click into the field** in
another; the delay D after that moment is 0.25, 0.5, 1, 2, 4 s; then one `bw-keys.py` call with the three keys `a b c`; read the field. Three runs per D in the click series, **one** per D in the button series (15 + 5 apps;
if any app run takes more than 3 minutes, say so and stop that series). Report the 5×3 + 5 read-back texts as two tables and one sentence: does the loss depend on D, on the way of focusing, or on neither
(random)? If a loss appears at D = 4 s, stop the series there and report.

## Part 3 — does the status line reach a screen reader? (AT-SPI events, no voice)

On the 050 build the polite status region produced **no** Orca speech, also for the old summary on the old build, so the stand does not speak that region. What a screen reader actually consumes is the **AT-SPI events**
of the region. With a listener on the private bus (an `Atspi.EventListener` for `object:text-changed:*`, `object:property-change:accessible-name`, `object:children-changed:*`, `object:announcement`; report which of these the toolkit emits),
record which events fire, with the node's role and name, for: (1) `Enter` stepping from match 2 to 3; (2) the wrap message; (3) a query with exactly **one** match: `Enter` twice in a row (the text is identical both times: is an event fired the second time?);
(4) the same on the **old** build `0c635de3b30c` for the old summary text after a new search. Report the tables. Do not conclude "it is spoken"; conclude what events exist.

## Report

`.git-exclude/review-request/050-follow-ups/README.md`: Part 1 (the five variants × the two states, raw status texts; the instrumented diff kept as a patch text file inside the report folder, the proof that the source was restored, the binary deleted), Part 2 (two tables and the sentence),
Part 3 (event tables). Silence numbers and owner-state line per run. Close: scratch removed (`TMPDIR` folder too), `.git-exclude/tmp/` back to its entries, nothing installed, `git status` clean, no tag or release action.
