//! The search as a job on the engine thread (RFC 049 §§ 5.3, 11, 12).
//!
//! A job is (request, next page, matches so far). The engine loop (`worker`) runs **every other command
//! first** and one search unit only when none waits; a unit is as many pages as fit in the time budget
//! (at least one page), so a render that arrives during a search waits at most one unit, and a cancel is
//! seen within one unit.
//!
//! This file holds the part that needs no PDFium: the job table, the unit, the budget and the event
//! slot. The PDFium calls are behind [`JobHost`]; the tests (`search_job/tests.rs`) use a fake host and
//! a fake clock, so the rules are shown deterministically.
//!
//! **Events never queue.** Progress is the newest value only, in one slot; the terminal event waits in
//! the slot until it is read. A reader that is slow, or gone, costs the engine nothing (RFC 049 § 5.3).

use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use std::time::Instant;

use domain::search::{
    CancelSearch, PageHighlightSet, PageSearchSummary, ProgressGate, SearchError, SearchEvent,
    SearchFinished, SearchJobId, SearchProgress, SearchRequest, SearchRunStats, StartSearch,
};

use crate::search::PageOutcome;

// ── time ────────────────────────────────────────────────────────────────────────────────────────

/// A monotonic clock in microseconds. The engine uses [`RealClock`]; the tests a fake.
pub(crate) trait Clock {
    fn now_us(&self) -> u64;
}

pub(crate) struct RealClock(Instant);

impl RealClock {
    pub fn new() -> Self {
        RealClock(Instant::now())
    }
}

impl Clock for RealClock {
    fn now_us(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

// ── the event slot (the transport of this process) ──────────────────────────────────────────────

#[derive(Default)]
struct Slot {
    /// The newest progress; a newer one replaces it (nothing queues).
    progress: Option<SearchProgress>,
    /// The event that ended the job, kept until it is read.
    terminal: Option<SearchEvent>,
    /// The writing side is gone (the engine thread ended, or the command was never delivered).
    closed: bool,
    waker: Option<Waker>,
}

fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The engine's end of a job's event slot.
pub(crate) struct EventSink {
    slot: Arc<Mutex<Slot>>,
}

/// The app's end: the events of one job, read one at a time ([`SearchEvents::next`]).
///
/// Delivery is a detail of this process (a slot with a waker). The **messages** are `domain` types
/// and carry no channel; an engine in another process would fill the same reader from a pipe.
pub struct SearchEvents {
    slot: Arc<Mutex<Slot>>,
    ended: bool,
}

/// A connected sink and reader.
pub(crate) fn event_channel() -> (EventSink, SearchEvents) {
    let slot = Arc::new(Mutex::new(Slot::default()));
    (
        EventSink { slot: slot.clone() },
        SearchEvents { slot, ended: false },
    )
}

impl EventSink {
    fn progress(&self, progress: SearchProgress) {
        let mut slot = lock(&self.slot);
        slot.progress = Some(progress);
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    }

    /// Ends the job with `event` (a terminal one).
    fn finish(self, event: SearchEvent) {
        debug_assert!(event.is_terminal());
        let mut slot = lock(&self.slot);
        slot.terminal = Some(event);
        slot.progress = None;
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    }
}

impl Drop for EventSink {
    fn drop(&mut self) {
        let mut slot = lock(&self.slot);
        slot.closed = true;
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    }
}

impl SearchEvents {
    /// The next event: the end of the job as soon as it exists, else the newest progress that was not
    /// read yet, else it waits. `None` after the end of the job was returned, or when the engine is gone
    /// without having ended the job.
    pub async fn next(&mut self) -> Option<SearchEvent> {
        poll_fn(|cx| {
            if self.ended {
                return Poll::Ready(None);
            }
            let mut slot = lock(&self.slot);
            if let Some(event) = slot.terminal.take() {
                self.ended = true;
                return Poll::Ready(Some(event));
            }
            if let Some(progress) = slot.progress.take() {
                return Poll::Ready(Some(SearchEvent::Progress(progress)));
            }
            if slot.closed {
                self.ended = true;
                return Poll::Ready(None);
            }
            slot.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The same without waiting: `None` when there is nothing to read now.
    pub fn try_next(&mut self) -> Option<SearchEvent> {
        if self.ended {
            return None;
        }
        let mut slot = lock(&self.slot);
        if let Some(event) = slot.terminal.take() {
            self.ended = true;
            return Some(event);
        }
        slot.progress.take().map(SearchEvent::Progress)
    }
}

// ── the host: what the engine supplies ──────────────────────────────────────────────────────────

/// What a job needs from the engine (implemented over PDFium by `worker`, by a fake in the tests).
pub(crate) trait JobHost {
    /// Checks that the search may start and returns the number of pages.
    fn begin(&mut self, request: &SearchRequest) -> Result<usize, SearchError>;
    /// Searches one page; `Ok(None)` = no such page (the end).
    fn page(
        &mut self,
        request: &SearchRequest,
        index: usize,
    ) -> Result<Option<PageOutcome>, SearchError>;
}

// ── the job table ───────────────────────────────────────────────────────────────────────────────

struct Job {
    id: SearchJobId,
    request: SearchRequest,
    pages_total: usize,
    next_page: usize,
    summaries: Vec<PageSearchSummary>,
    highlights: Vec<PageHighlightSet>,
    matches: usize,
    gate: ProgressGate,
    started_us: u64,
    stats: SearchRunStats,
    sink: EventSink,
}

impl Job {
    fn cancelled(self) {
        let event = SearchEvent::Cancelled {
            job: self.id,
            pages_done: self.next_page,
            pages_total: self.pages_total,
        };
        self.sink.finish(event);
    }
}

/// The running jobs, oldest first. The engine runs the first one; there is normally one (the app
/// searches one document at a time, and a new search for a document replaces the old one).
#[derive(Default)]
pub(crate) struct JobTable {
    jobs: Vec<Job>,
}

impl JobTable {
    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    /// Starts a job. A search for a document that already has one **cancels the old one** first. A
    /// request that cannot run ends at once with its error.
    pub fn start(
        &mut self,
        host: &mut impl JobHost,
        clock: &impl Clock,
        message: StartSearch,
        sink: EventSink,
    ) {
        self.close_document(message.request.document_id);
        match host.begin(&message.request) {
            Err(error) => sink.finish(SearchEvent::Finished {
                job: message.job,
                result: Err(error),
            }),
            Ok(pages_total) => self.jobs.push(Job {
                id: message.job,
                request: message.request,
                pages_total,
                next_page: 0,
                summaries: Vec::new(),
                highlights: Vec::new(),
                matches: 0,
                gate: ProgressGate::for_search(),
                started_us: clock.now_us(),
                stats: SearchRunStats::default(),
                sink,
            }),
        }
    }

    /// Stops a job (a job that has ended already is ignored).
    pub fn cancel(&mut self, message: CancelSearch) {
        if let Some(at) = self.jobs.iter().position(|j| j.id == message.job) {
            self.jobs.remove(at).cancelled();
        }
    }

    /// Drops the jobs of a document (it is being closed, or a new search for it starts).
    pub fn close_document(&mut self, id: domain::document::DocumentId) {
        let mut at = 0;
        while at < self.jobs.len() {
            if self.jobs[at].request.document_id == id {
                self.jobs.remove(at).cancelled();
            } else {
                at += 1;
            }
        }
    }

    /// Runs **one unit** of the first job: pages until `budget_us` is used up (at least one page), then
    /// the progress (at most ten a second) or the end. Does nothing when there is no job.
    pub fn run_unit(&mut self, host: &mut impl JobHost, clock: &impl Clock, budget_us: u64) {
        if self.jobs.is_empty() {
            return;
        }
        let job = &mut self.jobs[0];
        let unit_start = clock.now_us();
        let mut failed: Option<SearchError> = None;
        loop {
            if job.next_page >= job.pages_total {
                break;
            }
            let page_start = clock.now_us();
            match host.page(&job.request, job.next_page) {
                Err(error) => {
                    failed = Some(error);
                    break;
                }
                // No such page: the end of the document, as the old single loop saw it.
                Ok(None) => {
                    job.pages_total = job.next_page;
                    break;
                }
                Ok(Some(outcome)) => {
                    if let Some(summary) = outcome.summary {
                        job.matches += summary.match_count;
                        job.summaries.push(summary);
                    }
                    if let Some(highlights) = outcome.highlights {
                        job.highlights.push(highlights);
                    }
                    job.next_page += 1;
                }
            }
            let now = clock.now_us();
            job.stats.longest_page_us = job.stats.longest_page_us.max(now - page_start);
            if now - unit_start >= budget_us {
                break;
            }
        }
        let unit_us = clock.now_us() - unit_start;
        job.stats.units += 1;
        job.stats.longest_unit_us = job.stats.longest_unit_us.max(unit_us);
        job.stats.max_excess_us = job
            .stats
            .max_excess_us
            .max(unit_us.saturating_sub(budget_us));

        if let Some(error) = failed {
            let job = self.jobs.remove(0);
            let id = job.id;
            job.sink.finish(SearchEvent::Finished {
                job: id,
                result: Err(error),
            });
        } else if job.next_page >= job.pages_total {
            let job = self.jobs.remove(0);
            let (results, highlights) =
                crate::search::sets(&job.request, job.summaries, job.highlights, job.matches);
            job.sink.finish(SearchEvent::Finished {
                job: job.id,
                result: Ok(Box::new(SearchFinished {
                    results,
                    highlights,
                    stats: job.stats,
                })),
            });
        } else if job.gate.allow((clock.now_us() - job.started_us) / 1_000) {
            job.sink.progress(SearchProgress {
                job: job.id,
                pages_done: job.next_page,
                pages_total: job.pages_total,
                matches_so_far: job.matches,
            });
        }
    }
}

#[cfg(test)]
mod tests;
