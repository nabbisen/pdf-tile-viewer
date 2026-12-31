//! The search as a job (RFC 049 §§ 5.3, 11, 12): the plain-data messages between the app and the engine.
//!
//! A search is started with [`StartSearch`], may be stopped with [`CancelSearch`], and reports with
//! [`SearchEvent`]s: [`SearchProgress`] while it runs (only the newest is kept, at most ten a second),
//! then exactly one terminal event ([`SearchEvent::Finished`] or [`SearchEvent::Cancelled`]).
//!
//! **Plain data only** (RFC 049 § 3.5, a test in `job/tests.rs` scans this file): ids, numbers, strings
//! and the existing search types. No closure, no shared pointer, no channel is part of a message, so the
//! same messages can later cross a process boundary (RFC 051). How events reach the app is the
//! transport's business (`pdf_engine::worker`), not a field of any message.

use super::{SearchError, SearchHighlightSet, SearchRequest, SearchResultSet};

/// The time one search unit may take (RFC 049 § 12, R8): as many pages as fit in this many milliseconds
/// (at least one page), then the engine looks at its channel. Basis: a render that waits for the unit,
/// plus its own time, stays under the 100 ms limit of "feels immediate".
pub const SEARCH_UNIT_BUDGET_MS: u64 = 50;

/// The shortest time between two progress events (RFC 049 § 12): ten a second.
pub const PROGRESS_MIN_INTERVAL_MS: u64 = 100;

/// Names one search job. Chosen by the side that starts the search.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SearchJobId(pub u64);

/// Start a search (the request is the same as the old single command's).
#[derive(Clone, Debug)]
pub struct StartSearch {
    pub job: SearchJobId,
    pub request: SearchRequest,
}

/// Stop a search. A job that has ended already ignores it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CancelSearch {
    pub job: SearchJobId,
}

/// How far a running search is. Never claims more than was done (RFC 049 § 9a, R6).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SearchProgress {
    pub job: SearchJobId,
    pub pages_done: usize,
    pub pages_total: usize,
    pub matches_so_far: usize,
}

/// What the engine measured about the units of one finished job (for the budget evidence, RFC 049 § 12).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SearchRunStats {
    pub units: u32,
    /// The longest single unit, in microseconds.
    pub longest_unit_us: u64,
    /// The longest single page, in microseconds.
    pub longest_page_us: u64,
    /// The most any unit ran past the budget, in microseconds (0 when none did). By construction it
    /// is at most the time of the last page of that unit.
    pub max_excess_us: u64,
}

/// The result of a finished search: the same two sets the old single command returned.
#[derive(Clone, Debug)]
pub struct SearchFinished {
    pub results: SearchResultSet,
    pub highlights: SearchHighlightSet,
    pub stats: SearchRunStats,
}

/// What a job reports. Exactly one of [`Finished`](Self::Finished) and [`Cancelled`](Self::Cancelled)
/// ends it.
#[derive(Clone, Debug)]
pub enum SearchEvent {
    Progress(SearchProgress),
    Finished {
        job: SearchJobId,
        result: Result<Box<SearchFinished>, SearchError>,
    },
    Cancelled {
        job: SearchJobId,
        pages_done: usize,
        pages_total: usize,
    },
}

impl SearchEvent {
    /// Whether this event ends the job.
    pub fn is_terminal(&self) -> bool {
        !matches!(self, SearchEvent::Progress(_))
    }
}

/// Lets progress through at most once per interval (the first one at once). Pure: the caller passes
/// the time in milliseconds (any monotonic count).
#[derive(Clone, Copy, Debug)]
pub struct ProgressGate {
    min_interval_ms: u64,
    last_ms: Option<u64>,
}

impl ProgressGate {
    pub fn new(min_interval_ms: u64) -> Self {
        ProgressGate {
            min_interval_ms,
            last_ms: None,
        }
    }

    /// The gate for search progress ([`PROGRESS_MIN_INTERVAL_MS`]).
    pub fn for_search() -> Self {
        Self::new(PROGRESS_MIN_INTERVAL_MS)
    }

    /// `true` when a progress event may be published at `now_ms`; the time is then remembered.
    pub fn allow(&mut self, now_ms: u64) -> bool {
        let open = match self.last_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= self.min_interval_ms,
        };
        if open {
            self.last_ms = Some(now_ms);
        }
        open
    }
}

#[cfg(test)]
mod tests;
