# RFC 049 — task 4: a scroll event is not a layout change (experiment, then the fix if the numbers hold)

Governing: `.git-exclude/reviewed/049-measure-3-review-2026-12-20.md` (Part A) and RFC 007 ("invalidate stale renders on scale/layout/document changes"; risk table: "Scroll causes render storm → coalesce requests and throttle viewport updates"), RFC 035 § 5.4.
Rules as before: `export TMPDIR=<scratch>/t` first in every command; scratch is a new `.git-exclude/tmp/049g/` (removed at the end; the folder returns to its six entries); **no `/tmp` at all**; main only; no install; Broadway only; one app instance at a time; deadlines on every wait; abort on the first anomaly; read the driver's start-state lines before blaming the app. Reuse the instrumentation and drivers of task 3 (`.git-exclude/review-request/049-measure-3/method/`, `instrumentation.patch.txt`); re-apply in scratch, restore the source by sha256 before anything is committed, delete every instrumented binary.

## The fact and the change
`crates/app/src/screens/viewer.rs`, the `onscroll` handler of `main#viewer-scroll`, bumps `render_gen` on every scroll event. The result check in `schedule_visible_renders` drops every result whose generation is not the latest. **The change under test: a scroll event no longer bumps `render_gen`.** The generation stays what RFC 007 says it is: scale, layout and document changes (`invalidate`, and the other places that bump it for those reasons; keep them all). Nothing else is changed in the experiment (not `viewport_height`, not `scroll_row`, not the scheduler).

## Criteria — written before the runs and not changed afterwards
Compared **per scale** (1.0, 0.2, 5.0), three runs each, **before** (unchanged source) and **after**, in the same session, same method as task 3 Part A (path (2): the page script at 2 viewport heights per second for 3 s; scales set by keys; quiet before the gesture), the achieved event rate reported first. "Not worse" = the after-median is not greater than the before-**maximum** of the three runs (the observed run-to-run range).
- **C1** results dropped as stale during the scroll: **0** after (structural).
- **C2** tiles found `Rendering` and re-requested in a pass: not more than before; cache hits for such re-requests: 0 after.
- **C3** duplicate engine commands (commands − unique keys): not more than before.
- **C4** tiles of the final view without an image when the scroll stops, and the time from the last scroll event to the last late image: not worse at each scale.
- **C5** after a quiet period (deadline 5 s) **every tile of the final view has its image** and **no tile is left in `Rendering`** (read from the app's own records or state, say how).
- **C6** the number of `Ready` tiles after quiet is within the retention cap the app computes for that viewport (`RetentionLimits::for_viewport(..).with_min_cap(..)`: read the numbers from the app code and show them), i.e. scrolling past many pages without the drop does not keep more images than the rule allows.
- **C7** the scale-change path is unchanged: after `+`/`-` presses (task 3's setup) the tiles end at the wanted bucket, no stale-bucket image stays (`tile_needs_render` rule), by the same records.
If **every** criterion holds → commit the change (below). If **any** fails → commit nothing, report which and the numbers, and stop.

## The stalls (measure only; no change)
Task 3 saw 1.3 s and 3.2 s stalls at 0.2. In the same runs at **0.2, both builds**, record: (a) a page-side heartbeat (`setInterval` at 4 ms or an animation-frame loop; record every gap above 50 ms with its start time) — says whether the **web view's** main thread was blocked; (b) Rust-side: the time spent in the body of the viewer component and of the tile grid per run (count of executions per scroll event, total and maximum duration), the duration of each `schedule_visible_renders` pass, and the duration of each `apply` (base64 + insert). Put the stall periods (a) and the Rust-side durations (b) side by side on one time axis per run. **No conclusion about the cause**: report what overlaps what.

## The commit (only if C1–C7 hold)
Without instrumentation: the one-line change plus **a test that fails if a scroll event changes the generation** (a node-level test of the handler's effect on `render_gen`, or, if the handler cannot be reached from a test, a source guard like the ones this crate already has; say which and why), **shown failing once** by reinstating the bump (sha256-compared restore). Standard checks (`cargo fmt --check`, clippy `-D warnings`, `PTV_REQUIRE_NODE=1 cargo test --workspace`, the `ci/*-self-test.sh`), push, wait for CI green. Update the comment at the old bump so the reason cannot be re-introduced by reading it (what the generation means; that the effect already depends on `scroll_y`).

## Report
`.git-exclude/review-request/049-scroll-generation/README.md`: machine line and load per run; the achieved event rate first; before/after tables per scale with every column of task 3's Part A; C1–C7 each as met/not met with the numbers; the stall side-by-side tables; the commit id and CI run id (or "nothing committed" and why); the closing state (scratch gone, `.git-exclude/tmp` = six entries, no process left, nothing installed, source restored by sha256, stock build rebuilt). End with one line: what you could not measure and why.
