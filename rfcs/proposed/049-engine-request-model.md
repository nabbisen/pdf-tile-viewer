---
project: PDF Tile Viewer
document_family: 2.2.0 candidate RFCs
language: English
date: 2026-12-19
status: Proposed — architect draft for the owner's decisions (§ 9)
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
- The search panel shows "Searching… 340 of 1000 pages" (en/ja) in place (RFC 050 § 5.3: still no announcement; the progress text is written quietly, the end of the search is announced once). While a search runs, the **Search button becomes a Stop button** (same place, `aria-disabled` rules of RFC 050 § 5.6 do not apply: it is the way out).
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

0. **Baseline measurement first (a task of its own, before any code of §5):** an engine-level harness (no GUI): milliseconds per page render at the three default scale buckets on `text-100.pdf`, `text-1000.pdf` and `image-100.pdf`; whole-document search time of a common word and of a rare word; the latency of one visible render **behind** N queued renders (N = 10, 40) and **behind a running search**;
   machine load recorded; medians and maxima over repeated runs. Output: a table in a review-request file. **The owner and I read it, then the unit size and every threshold are written into this RFC (§ 5.2, § 8) with the numbers beside them.** Nothing is tuned before.
1. **Unit tests, no GUI, no PDFium:** the scheduler: class order; arrival order within a class; epoch supersession (older dropped, newer kept); upgrade instead of duplicate; cancel by id and by group; close drops the document's work; a search job interleaved with Visible work (Visible always first, the job continues); progress coalescing; the plain-data rule.
2. **Engine tests with PDFium** (the existing smoke harness): a search job over `text-1000.pdf` returns the **same** result as the old single command (page order, counts, highlight sets); cancel stops within one unit; a render requested during a search runs before the next search unit.
3. **Stand (Broadway, keys by `bw-keys.py`, measured as in RFC 042/050):** on `text-1000.pdf`: time from `End` to the last tile's image, **before and after**; start a search, press Stop: status and recovery time; start a search and scroll: tiles render while the progress counts; the progress text changes, no announcement per tick (AT-SPI events as in RFC 050).
4. **Owner:** a long, image-heavy real document: does scrolling stay lively during a search; does Stop feel immediate.

## 8. Open points (all to be closed by the baseline, § 7.0)

Unit size for search (one page or several); whether `Near` needs more than one level; the progress rate; whether the 600 px prefetch margin is still the right size once stale work is dropped (RFC 040's retention is unchanged). No value is proposed here.

## 9. Decisions for the owner

1. **`Escape` during a search stops the search and leaves the panel open; a second `Escape` closes the panel.** Recommended: yes.
2. **A stopped search returns to "no search", with a message, and shows no partial results.** Recommended: yes.
3. **The search yields to rendering and scrolling** (it may take longer while you scroll). Recommended: yes: "the app never looks stuck" is the goal of this item; search speed is not.
4. **Measure first.** The first dev task only measures; no threshold is written until you and I have read the numbers. Recommended: yes.

## 10. Acceptance

- [ ] The baseline table exists and the thresholds in this RFC cite it.
- [ ] The visible tile is rendered before queued work for places the person has left; stale requests are dropped before they run (measured before and after on `text-1000.pdf`).
- [ ] A search shows progress, can be stopped by a control and by `Escape`, and does not stop rendering or scrolling.
- [ ] The search result of the job equals the old single-command result on the test files.
- [ ] No closure, `Arc` or channel inside a message type (a test).
- [ ] No change to RFC 010/011/050 behaviour of results, markers, highlights and navigation.
