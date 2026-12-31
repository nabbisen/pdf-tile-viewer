---
project: PDF Tile Viewer
document_family: 2.2.0 candidate RFCs
language: English
date: 2026-12-19
status: Accepted 2026-12-19 — the four decisions of § 9 accepted as recommended; philosophy refinements in § 9a. RE-SCOPED 2026-12-28 (§ 11, owner: "Approved"): the render half is withdrawn; the search half stays in a smaller form that waits for real numbers
baseline: PDF Tile Viewer 2.1.1 plus RFC 042 and RFC 050 (unreleased)
priority: 2.2.0 committed item A3
depends_on: RFC 005, RFC 007, RFC 010, RFC 035, RFC 040, RFC 050
---

# RFC 049 — The app never looks stuck: one request model for the engine

## 1. Summary

Everything the app asks of the PDF engine goes through one thread and one first-in-first-out queue. A search occupies that thread for the whole document; a jump to the end of a long document waits behind every page
render requested for the places the person has already left. Nothing can be cancelled, nothing reports progress. This RFC replaces the queue by **one request model**: every request has a priority class, a group and an epoch
(newer wins), can be cancelled, and long jobs (search) run in small units and report progress. It does **not** try to stop a single page that hangs (that needs a separate process: RFC 051), and it sets **no number before the first measurement**.

## 2. What the code does today (2.1.1), checked

- **One engine thread** (`pdf_engine::worker::run_loop`): `std::sync::mpsc`, one command at a time to completion. PDFium is not used from any other thread (by design).
- **Render** (`app/src/screens/viewer/render.rs`): each pass over the viewport spawns **one task per wanted tile** (visible first, then a 600 px margin); each task sends `RenderPage` and waits. The comment in the code admits the "visible first" yield is not implemented: the order is only the order of spawning.
  When a result returns, the app drops it if the layout generation or the scale bucket changed since, **but the engine already did the work**. A request for a tile the person has scrolled away from stays in the queue and runs.
- **Search**: `SearchDocumentWithHighlights` loops over **all pages** inside one command (`pdf_engine/src/search.rs`). On a long document the thread is busy until the end; renders, outline, links and text layers queue behind it; the panel can only show a static "Searching…". Cancel: none.
- **Cache** (`render_service.rs`) is keyed by (document, generation, page, bucket, flags): a request whose result is cached never reaches the engine. This stays.
- A **single PDFium call cannot be interrupted** from outside. The finest granularity of any cancel inside one process is therefore "between two calls": one page.

What is **not known** and is to be measured before any threshold is written (§ 7.0): how long one page render and one page of search take on the large test files; how long the visible tile waits today after a jump to the end of a 1000-page document; how long the whole of `text-1000.pdf` takes to search; how the two interact.

## 3. Goals

1. The page the person is looking at is rendered **before** anything they are not looking at, always.
2. Work for places the person has left is **dropped before it runs**, not after.
3. A search shows **progress** ("340 of 1000 pages") and can be **stopped**; it does not stop the app from rendering and scrolling meanwhile.
4. One model for all engine work (render, search, outline, links, text layer, open, close): not three special cases.
5. Messages are plain data (ids, enums, numbers, rectangles): **no closures, no shared pointers inside a message**, so the same messages can later cross a process boundary (RFC 051).
6. Numbers (unit sizes, margins, intervals) come from the baseline measurement, are written down with their evidence, and are not tuned by feel.

## 4. Non-goals

Killing a hung PDFium call (RFC 051); more than one engine thread; partial search results shown while a search runs; changing the cache, the retention rule (RFC 040) or the scale-bucket rule; a new UI beyond the progress text and a stop control in the search panel.

## 5. Design

### 5.1 The envelope

Every request is an envelope of plain data: `{ id, class, group, epoch, payload }`.
- **`id`**: unique per request; the handle for cancel and for progress.
- **`class`** (the order of service, highest first): **Control** (open, close, shutdown: never waits behind work; `close` also drops that document's queued requests) → **Visible** (render of a tile in view, the zoom view's page, the zoom page's text layer and links) →
  **Near** (render of the prefetch margin) → **Background** (search units, outline extraction).
- **`group`**: what a request belongs to, so that newer replaces older. For renders: (document, generation, scale bucket). For search: (document, generation, search). The group of a request without such a relation: none.
- **`epoch`**: a counter per group, raised by the app each time it re-decides what it wants (each scheduling pass of the viewer). **A queued request whose epoch is older than the newest seen epoch of its group is dropped without running** and answered `Superseded`.
  The app re-requests what it still wants in the new epoch; an identical request already queued (same document, generation, page, bucket) is **upgraded** (new epoch, possibly a higher class) instead of duplicated.

### 5.2 The scheduler (inside the engine thread; no locks)

The loop becomes: drain the channel into the scheduler's queues; apply cancels and supersessions; choose the best unit (class, then arrival order); run **one unit**; repeat. Because the thread looks at the channel between units, a cancel or a newer epoch takes effect **within one unit** (one page).
- A **unit** is one render, or one page of a search, or one outline/links/text-layer extraction. (Whether a search unit is one page or a few is a measured value, § 7.0.)
- **In flight** work is never abandoned mid-call: its result is returned and the app discards it if stale, as today. The waste is bounded by **one unit**, not by the queue.
- No starvation rule is invented: Background yields to anything above it. A search can therefore take longer **while the person is scrolling**; it resumes when they stop. (Decision 3, § 9.)

### 5.3 Search as a job

A search becomes a **job**: the scheduler holds (document, generation, query, next page, matches so far), runs one unit per Background turn, and sends **progress** (`pages_done`, `pages_total`, `matches_so_far`) after units (coalesced: only the newest progress is kept, so a slow reader of progress never queues up), and at the end the same result as today (`SearchResultSet`,
`SearchHighlightSet`; no change to RFC 010/011/050 types or to the page order of matches). **Cancel** drops the job; a new search for the same document cancels the previous one (epoch). Closing the document drops it.

### 5.4 In the app

- The viewer's render pass raises the epoch of its render group, requests the visible tiles as **Visible** and the margin as **Near**; tiles already wanted and queued are upgraded or kept.
- The search panel shows "Searching… 340 of 1000 pages" (en/ja) in place (RFC 050 § 5.3: still no announcement; the progress text is written quietly, the end of the search is announced once). A **Stop** button sits beside Search (§ 9a R1); it is the visible way out and the keyboard way is `Escape` (R2).
- **`Escape` while a search runs stops the search; the panel stays** (one thing per press, RFC 033); a second `Escape` closes the panel. (Decision 1.)
- A stopped search returns to **no search**, with the status "Search stopped at page 340 of 1000"; no partial results are shown (a partial list can mislead: "12 matches" that is really "12 so far"). (Decision 2.)

### 5.5 Where the types live

Request envelope, classes, progress and the pure scheduler (queues, supersession, upgrade, cancel, unit choice) in **`domain`** or `pdf_engine` without PDFium: **fully testable without PDFium and without a GUI**. The engine thread only supplies "run this unit". `app_services` carries handles
(cancel, progress receiver) to the app. The plain-data rule of § 3.5 is a test: a compile-time check that the message types hold no `Arc`, closure or channel.

## 6. Alternatives considered

- *Three fixes* (drop stale renders; chunk search; cancel button): each needs the same machinery (a queue the thread can look into between units); three versions of it is the thing to avoid.
- *A second engine thread for search*: PDFium is not safe for it; not an option.
- *Cancelling by killing the thread*: unsafe (PDFium state); only a separate process makes it safe (RFC 051).
- *Time-sliced preemption inside a page*: impossible without PDFium support.
- *Show partial results during the search*: tempting, but a first design must be unambiguous (decision 2); can be added later on the same progress channel.
- *Per-request cancel tokens (shared atomics)*: simplest in one process but cannot cross a process boundary; ids and epochs can.

## 7. Verification (cheapest level first)

0. **Baseline measurement first (a task of its own, before any code of §5):** an engine-level harness (no GUI): milliseconds per page render at the three default scale buckets on `text-100.pdf`, `text-1000.pdf` and `image-100.pdf`; whole-document search time of a common word and of a rare word; the latency of one visible render **behind** N queued renders (N is **derived, not chosen**: the number of tiles the viewer's scheduling pass requests after a jump to the end, computed with `query_visibility` at the app's default window size and at each scale bucket; § 9a R7) and **behind a running search**;
   machine load recorded; medians and maxima over repeated runs. Output: a table in a review-request file. **The owner and I read it, then the unit size and every threshold are written into this RFC (§ 5.2, § 8) with the numbers beside them.** Nothing is tuned before.
1. **Unit tests, no GUI, no PDFium:** the scheduler: class order; arrival order within a class; epoch supersession (older dropped, newer kept); upgrade instead of duplicate; cancel by id and by group; close drops the document's work; a search job interleaved with Visible work (Visible always first, the job continues); progress coalescing; the plain-data rule.
2. **Engine tests with PDFium** (the existing smoke harness): a search job over `text-1000.pdf` returns the **same** result as the old single command (page order, counts, highlight sets); cancel stops within one unit; a render requested during a search runs before the next search unit.
3. **Stand (Broadway, keys by `bw-keys.py`, measured as in RFC 042/050):** on `text-1000.pdf`: time from `End` to the last tile's image, **before and after**; start a search, press Stop: status and recovery time; start a search and scroll: tiles render while the progress counts; the progress text changes, no announcement per tick (AT-SPI events as in RFC 050).
4. **Owner:** a long, image-heavy real document: does scrolling stay lively during a search; does Stop feel immediate.

## 7a. What the baseline measured (2026-12-19, task 1; review `.git-exclude/reviewed/049-baseline-review-2026-12-19.md`)

Synthetic corpus, release build, 32-core machine in use, 15 repeats, spread max/median ≤ 1.5. **Facts:** one page render 7 ms at scale 1.0, 0.6 ms at 0.2, 120 ms at 5.0 (text); a search of 1000 text pages 326 ms (0.33 ms per page); one scheduling pass requests N = 2 / 72 / 1 tiles at scale 1.0 / 0.2 / 5.0 (1200×800); a visible render behind such a queue waits 15 / 45 / 122 ms; **any command behind a running search waits the rest of the search (224–349 ms for 1000 pages)**; on the stand `End` to the last tile's image takes 185 ms (search closed) and 444 ms (search running).
**Task 2 (2026-12-19, `.git-exclude/reviewed/049-measure-2-review-2026-12-19.md`):** the app adds 0–1 ms between a search's start and the engine's reply (engine 331–428 ms under load); duplicates were 0 in 12 runs **but at one key per 0.4 s, which cannot provoke them (a tile renders in 7 ms): not a result**; a move to a match spends 67–216 ms in three awaits before anything moves.
**Task 3 (2026-12-20, `.git-exclude/reviewed/049-measure-3-review-2026-12-20.md`), at 12–31 scroll events/s and held keys at 10 and 30/s:** every scroll event bumps the viewer's `render_gen`, so 45–55 % of completed renders are dropped as stale during a scroll and recovered one pass later from the cache (RFC 007 invalidates on scale/layout/document changes only); one duplicate engine command in 9 runs (at scale 5.0); held `F3`/`Enter`: no step lost or reordered in 24 runs; results of a 27 692-match search reach the screen ~80 ms after the state change. **Provisional reading:** the render half of § 5 (classes, epochs, upgrade) is not supported by this evidence; the search half is, in structure, with its size waiting for a real document. Nothing in § 5 changes before task 4 and the owner's real-PDF run.
**Task 4 (2026-12-20, `.git-exclude/reviewed/049-scroll-generation-review-2026-12-20.md`):** without the per-scroll generation bump, results dropped as stale during a scroll fall from 36–97 (scale 0.2) to 0, requests spawned from 159–226 to 133, the final view is complete when the scroll stops (28 tiles missing in one before run, 0 after), engine work unchanged; the web view's main thread is nearly continuously busy during a scroll at 0.2 in both builds while every Rust-side item is ≤ 3.7 ms. The fix awaits the owner's decision on one criterion (C6, written by the architect without checking the baseline).
**What this does not show, and the next measurement must:** (1) how many render commands reach the engine per scroll gesture and how many are duplicates (the viewer re-requests tiles that are still `Rendering`); (2) where the app's own search time goes (about twice the engine's); (3) the cost on real documents (the corpus is synthetic). **What this settles:** the engine stands still during a search; the engine queue is not what limits `End` at the default scale (about 15 ms of 185). No threshold is written yet (§ 8).

## 8. Open points (all to be closed by the baseline, § 7.0)

Unit size for search (one page or several); whether `Near` needs more than one level; the progress rate; whether the 600 px prefetch margin is still the right size once stale work is dropped (RFC 040's retention is unchanged). No value is proposed here.

## 9. Decisions for the owner

1. **`Escape` during a search stops the search and leaves the panel open; a second `Escape` closes the panel.** Recommended: yes.
2. **A stopped search returns to "no search", with a message, and shows no partial results.** Recommended: yes.
3. **The search yields to rendering and scrolling** (it may take longer while you scroll). Recommended: yes: "the app never looks stuck" is the goal of this item; search speed is not.
4. **Measure first.** The first dev task only measures; no threshold is written until you and I have read the numbers. Recommended: yes.

## 9a. Philosophy review of the four decisions (2026-12-19)

The owner accepted the four decisions as recommended and asked that each be checked against the standing philosophy (clean, safe, secure, robust; no confusing UI or API; no hasty way; numbers with a real basis). **All four stand.** The check found places where the *text of this RFC* would have let a confusing or unsafe detail through; each is fixed here and is part of what is accepted.

- **Decision 1 (`Escape` stops, second `Escape` closes) — stands; R1, R2, R3 added.**
  - **R1 — Stop is its own control, not the Search button turned into Stop (replaces the first draft of § 5.4).** The same place with a different meaning is a trap: a double-click on Search would start a search and stop it at once. Stop is a separate button next to Search, **always present**, `aria-disabled` while no search runs (RFC 050 § 5.6 pattern: no layout jump when a search starts, focus is never dropped — a `disabled` element drops focus, verified in RFC 050 Part 0). Label "Stop" / ja "停止". While a search runs, Search is `aria-disabled` as today and Stop is enabled.
  - **R2 — the order of `Escape` (checked in `domain::shortcuts`: today `Escape` in the search layer always closes the panel).** The resolver gets one more dismissal that comes first in the search layer: **a running search is stopped**; the panel closes only when none runs. Dialog and zoom layers above keep their priority; one thing per press (RFC 033 § 5.4). In the field the key helper's `is_composing` rule is unchanged (RFC 050 § 5.5): an `Escape` that belongs to an input method does nothing here.
  - **R3 — no hidden work.** Closing the panel by its Close button while a search runs **stops the search** (the panel is where its progress and its Stop live; closing it must not leave work whose result appears later while `F3` is live). Closing the document or opening another drops the job by its group.
- **Decision 2 (stopped = "no search", message, no partial results) — stands; R4 added.**
  - **R4 — the exact outcome (checked in `search_panel.rs`: starting a search already replaces the previous results by `Searching`, so there is nothing "before" to return to).** After Stop: no results, no highlights, no current match; the query text stays in the field; one status message "Search stopped at page 340 of 1000" (ja in implementation), announced **once** (RFC 050 § 5.3 bump rule); focus stays where it was (Stop/Escape never moves it). Search again is one press.
  - **R5 — dropped is not failed.** A request answered `Superseded` or `Cancelled` is **never** shown as an error: a tile goes back to `Pending` silently (the next scheduling pass requests it again if it is still wanted); no "failed" tile, no message. A test must show that dropping a queued render cannot leave a tile in `Rendering` forever (today `Rendering(gen)` is only left by a result).
- **Decision 3 (search yields to rendering and scrolling) — stands; R6 added.**
  - **R6 — honest about starvation.** While the person scrolls without a pause, the search may not advance; the progress then does not move, and it never claims more than has been done. **Stop works at all times** (a cancel is looked at between two units: latency at most one unit). Whether Background work needs a guaranteed share is **not decided here**: any share is a number, and numbers wait for the baseline (§ 8). Acceptance: when scrolling stops, the progress resumes (stand, § 7.3).
- **Decision 4 (measure first) — stands; R7 added.**
  - **R7 — the baseline has a basis too.** The queue lengths used in § 7.0 are derived from the layout (see there), not picked. The harness is **kept in the repository** as an example of `pdf_engine` (not shipped; compiled by CI like any example), because "before and after" needs the same harness; it also records, per query, the match count and a digest of the ordered result, so the later job can be shown **equal** to the old command. Machine load (`/proc/loadavg`, `nproc`) is recorded with every series; a series disturbed by load is repeated, not averaged away.

## 10. Acceptance

- [ ] The baseline table exists and the thresholds in this RFC cite it.
- [ ] The visible tile is rendered before queued work for places the person has left; stale requests are dropped before they run (measured before and after on `text-1000.pdf`).
- [ ] A search shows progress, can be stopped by a control and by `Escape`, and does not stop rendering or scrolling.
- [ ] The search result of the job equals the old single-command result on the test files.
- [ ] No closure, `Arc` or channel inside a message type (a test).
- [ ] No change to RFC 010/011/050 behaviour of results, markers, highlights and navigation.
- [ ] Stop is a separate, always-present button; `Escape` stops a running search before it closes the panel; closing the panel stops the search (§ 9a R1–R3).
- [ ] After Stop: no results, query kept, one announcement, focus unmoved; a dropped request is never shown as an error and never leaves a tile `Rendering` (§ 9a R4–R5).
- [ ] When scrolling stops, a waiting search resumes; Stop is immediate within one unit (§ 9a R6).

## 11. Re-scope (2026-12-28; owner: "Approved")

**Why.** § 7a measured what the first draft only assumed. The engine thread stands still during a scroll; a visible render waits 15 / 45 / 122 ms behind the queue a scheduling pass makes; `End` to the last tile took 185 ms, of which about 15 ms is the queue; the only real loss was the per-scroll generation bump, and that is fixed (`984965d`). What is slow is **a search** (every other command waits for the rest of it) and, as S3 and S5 showed, **PNG encoding** (85–90 % of a tile's engine time at scale 5.0).

**Withdrawn.** § 5.1 (classes, groups, epochs, upgrade of queued renders), § 5.2 as a general scheduler, goals 1 and 2 (priority and dropping of render work), the render parts of § 7 and of the acceptance list (first and second boxes), and R5's render case. A render request is not superseded or upgraded: it runs, and the app discards a stale result as it does today. *Reopened only by a measurement* that shows a visible render waiting behind renders for a time a person notices; it is not reopened by theory.

**Kept, in the smallest form that does the job.**
- **Search is a job on the engine thread**, run in units of N pages. **Two levels of service only:** every other request (render, outline, links, text layer, open, close) first, the next search unit only when none waits. Between two units the engine looks at its channel, so a render waits at most **one unit**, not the rest of the search.
- **Progress** (`pages_done`, `pages_total`, `matches_so_far`; only the newest is kept) and **cancel by job id** (a new search for the document, closing it, or Stop). The result at the end equals the old single command's (page order, counts, highlight sets; a test shows it).
- Messages stay **plain data** (ids, enums, numbers; no closure, `Arc` or channel in them: a test), so that they can cross the process boundary of RFC 051 later.
- **The behaviour the owner accepted is unchanged:** § 5.4 and § 9a R1–R4 and R6 (a separate always-present Stop button, `Escape` stops a running search before it closes the panel, closing the panel stops it, a stopped search shows no partial results and one announcement, the search yields to scrolling and rendering). Only the machinery under them is smaller.

**N and the progress rate are not set.** They wait for the real-document numbers of the S5 run (per page: the search time; per document: the whole search time of the one-character query `e`). **A rule fixed before the numbers are read:** the search half proceeds as designed only if the **longest whole-document search on the owner's documents is at least one second** (the commonly used limit below which a wait is felt as the app's own reaction, not as waiting; Nielsen 1993). Below that, a Stop button and a progress line would be controls for a wait nobody sees, which is the confusing kind of interface: then the Stop and progress parts are withdrawn too and only the yield (a render waits at most one unit) remains, if the numbers show it matters at all. The architect writes this decision down with the numbers beside it before any dev handoff of the job.

**PNG encoding is a separate, measured task, not part of this RFC's mechanism.** Facts from the code: the encode runs on the engine thread right after the render (`pdf_engine/src/render.rs`, `encode_png`, the `png` crate with its default settings), and the app turns the bytes into a base64 data address for the web view. The S5 output shows render against encode time on the owner's real documents at each scale. **No change is proposed before those numbers are read.** What the task may then examine (each lossless, pixel-identical after decoding, by test): the encoder's compression and filter settings; encoding off the engine thread; the size of the answer. The handoff is written after the numbers.

**Acceptance of this RFC after re-scope** (replaces § 10's first three and fifth boxes): the S5 numbers exist and the one-second rule is applied in writing; **if** the search half proceeds: a search shows progress, can be stopped by the control and by `Escape`, a render requested during a search waits at most one unit, the job's result equals the old command's on the test files, no closure/`Arc`/channel in a message type, and the R1–R4 and R6 boxes below hold. The render boxes are struck.

## 12. Result of the S5 run and the rule applied (2026-12-30)

**The run.** RFC 051 spike S5 on a **public set of six PDFs** chosen by the architect before any number existed (the owner asked the architect and the dev team to proceed instead of naming a folder; list and checksums in `.git-exclude/review-request/051-s5-real/corpus.txt`). Linux, restricted child, exit 0, 1 min 50 s, shared machine (load 3.7 → 14.9 on 32 cores). The one-character query `e`, whole document, per document:

| pages | hits | whole search | mean per page | largest page |
|---|---|---|---|---|
| 5364 | 1 080 341 | **2594 ms** | 0.48 ms | 2.28 ms |
| 3120 | 696 098 | **2076 ms** | 0.67 ms | 2.69 ms |
| 320 (Japanese) | 3 178 | **1698 ms** | 5.31 ms | 5.58 ms |
| 756 | 198 063 | 469 ms | 0.62 ms | 0.99 ms |
| 568 (scan) | 133 569 | 289 ms | 0.51 ms | 0.53 ms |
| 2 | 813 | 4 ms | 1.97 ms | 1.01 ms |

**The rule of § 11, applied:** the longest whole-document search is 2594 ms, at least one second; three of six documents exceed it, and two would still do at half the speed. **The search half proceeds as designed** (job, progress, Stop, `Escape`, yield). Limits, stated and not argued away: the documents are public ones, not the owner's; one query; the probe's child process, not the app's engine thread (the same PDFium work); one character is the worst case for the number of hits; the app's handling of a million highlight rectangles was not measured (a lead: the build task asks what the app does with that many, and reports before it designs a cap). The owner's own folder remains an optional later run; it would reopen this decision only by showing a figure that contradicts the rule.

**R8 (a correction of § 11 made by the numbers, not a change of behaviour): the unit is a time budget, not N pages.** The per-page cost differs by 11× between documents (0.48 ms and 5.31 ms mean). A fixed N is wrong for one of them: N = 50 would hold a render back 24 ms on the first and 265 ms on the third. The search runs **as many pages as fit in a budget of 50 ms (at least one page)**, then looks at the channel. Basis: a render waiting for the unit, plus its own time (mean 6 ms at scale 0.2, 19 ms at 1.0), stays under the 100 ms limit below which a reaction feels immediate (Nielsen 1993, the same source as the one-second rule); one page adds at most 5.6 ms. **Progress** is published as the newest value only and at most ten times a second (the same 100 ms). The build task shows on the stand that no unit exceeds the budget by more than one page.

**PNG encoding (real documents, 212 sampled pages):** encode is 15 % of render+encode at scale 0.2 (whole tile 6.1 ms mean), 56 % at 1.0 (19.2 ms), 68 % at 5.0 (183 ms mean, 706 ms worst, encode 584 ms on a scan). Only the zoom view at a high scale is felt. The measured task, if built, is **encoder settings only** (lossless, pixel-identical after decoding by test; time and answer size on the same six documents), not moving the encode to another thread. Decision of the owner (plan 2.3.0).

**Acceptance (replaces § 11's last paragraph):** the S5 numbers exist and the rule is applied in writing (this section) ✔. The remaining boxes (progress, Stop and `Escape`, a render waits at most one budget, the result equals the old command's, no closure/`Arc`/channel in a message, R1–R4 and R6) belong to the build task.

## 13. Result of the build (2026-12-31) and a correction to § 12

**Correction to § 12 (mine).** The S5 numbers used the one-character query `e`; the probe does not apply the engine's rule that a query has at least two characters (RFC 010 § 9), so **the app cannot run that query**. The rule of § 11 is re-applied with a query the app can run (the dev team's harness, `th`, old command, release build, same six public documents): longest whole-document search **2670 ms** (5364 pages), then 1626 ms (320 pages, Japanese) and 1596 ms (3120 pages). The one-second rule is still met; the decision stands, on the corrected basis. (The S5 figures remain valid for what they measured, the restricted child.)

**Built (commits `6594930`, `e96b166`, `40a6a25`, `22f9112`; CI green).** The search is a job on the engine thread, run in units of at most 50 ms (at least one page); every other command runs first; messages are plain data (a scan test); progress is the newest value, at most 10 a second; cancel is seen within one unit. Result equals the old command's (96 cases, 80 compared, bit for bit on the types). The job costs the search **0.986–1.045×** the old command's time (limit 1.10); no unit exceeded the budget by more than one page (longest unit 58.29 ms); a render requested during a search waited **+1–2 ms** on the English documents and **+13 ms** on the Japanese one (one page there takes up to 12 ms). App: progress line written quietly, a separate always-present **Stop** (`aria-disabled`), `Escape` stops first and a second `Escape` closes, closing the panel / Clear stop it, one announcement, focus unmoved, no partial results.
**Not shown, accepted on the evidence named:** scrolling during a search at app level (engine-level wait above + owner QA line), Stop by a mouse click on the stand (same handler as the keyboard path; QA line), leaving the document mid-search at app level (engine tests: closing drops the jobs; the reader task belongs to the panel and ends with it; QA line), Stop latency below one second at app level (the engine's part is one unit, tested), Windows and macOS. The million-hit case cannot be produced through the app (two-character minimum); the largest reachable was 175 172 matches: +13 MB, grid usable; **no cap built**.
**Kept:** the old command `search_document_with_highlights` stays as the reference of the equality test and of `engine_baseline` (no caller in the app).
