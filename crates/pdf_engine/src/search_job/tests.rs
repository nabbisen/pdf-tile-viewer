//! The job table without PDFium: a fake host whose pages cost fake time, and a fake clock (RFC 049 § 12).

use std::cell::Cell;
use std::rc::Rc;

use domain::document::{DocumentGeneration, DocumentId, PageIndex};
use domain::search::{
    CancelSearch, PageHighlightSet, SearchEvent, SearchQuery, SearchRequest, StartSearch,
};

use super::*;

#[derive(Clone)]
struct FakeClock(Rc<Cell<u64>>);

impl Clock for FakeClock {
    fn now_us(&self) -> u64 {
        self.0.get()
    }
}

/// Pages cost `cost_us[i]` of fake time; page `i` has `i % 3` matches.
struct FakeHost {
    clock: Rc<Cell<u64>>,
    cost_us: Vec<u64>,
    fail_at: Option<usize>,
    end_at: Option<usize>,
    refuse: Option<SearchError>,
    pages_run: Vec<usize>,
}

impl FakeHost {
    fn new(cost_us: Vec<u64>) -> (Self, FakeClock) {
        let clock = Rc::new(Cell::new(0));
        (
            FakeHost {
                clock: clock.clone(),
                cost_us,
                fail_at: None,
                end_at: None,
                refuse: None,
                pages_run: Vec::new(),
            },
            FakeClock(clock),
        )
    }

    fn even(pages: usize, each_us: u64) -> (Self, FakeClock) {
        Self::new(vec![each_us; pages])
    }
}

impl JobHost for FakeHost {
    fn begin(&mut self, _: &SearchRequest) -> Result<usize, SearchError> {
        match self.refuse.clone() {
            Some(e) => Err(e),
            None => Ok(self.cost_us.len()),
        }
    }

    fn page(
        &mut self,
        _: &SearchRequest,
        index: usize,
    ) -> Result<Option<PageOutcome>, SearchError> {
        if self.end_at == Some(index) {
            return Ok(None);
        }
        self.clock.set(self.clock.get() + self.cost_us[index]);
        self.pages_run.push(index);
        if self.fail_at == Some(index) {
            return Err(SearchError::SearchFailed("fake".into()));
        }
        let count = index % 3;
        if count == 0 {
            return Ok(Some(PageOutcome::default()));
        }
        Ok(Some(PageOutcome {
            summary: Some(PageSearchSummary {
                page_index: PageIndex(index),
                match_count: count,
            }),
            highlights: Some(PageHighlightSet {
                page_index: PageIndex(index),
                highlights: Vec::new(),
            }),
        }))
    }
}

fn request(doc: u64) -> SearchRequest {
    SearchRequest {
        document_id: DocumentId(doc),
        generation: DocumentGeneration(1),
        query: SearchQuery::plain("ab"),
    }
}

fn start(
    table: &mut JobTable,
    host: &mut FakeHost,
    clock: &FakeClock,
    job: u64,
    doc: u64,
) -> SearchEvents {
    let (sink, events) = event_channel();
    table.start(
        host,
        clock,
        StartSearch {
            job: SearchJobId(job),
            request: request(doc),
        },
        sink,
    );
    events
}

const BUDGET: u64 = 50_000;

fn progress_of(event: Option<SearchEvent>) -> SearchProgress {
    match event {
        Some(SearchEvent::Progress(p)) => p,
        other => panic!("expected progress, got {other:?}"),
    }
}

#[test]
fn a_unit_is_as_many_pages_as_fit_in_the_budget() {
    let (mut host, clock) = FakeHost::even(20, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    assert_eq!(
        host.pages_run,
        vec![0, 1, 2, 3, 4],
        "5 pages of 10 ms fill 50 ms"
    );
    let p = progress_of(events.try_next());
    assert_eq!((p.pages_done, p.pages_total), (5, 20));
    assert_eq!(
        p.matches_so_far,
        1 + 2 + 1,
        "pages 1, 2, 4 have 1, 2, 1 matches"
    );
}

#[test]
fn a_unit_has_at_least_one_page_even_when_a_page_is_longer_than_the_budget() {
    let (mut host, clock) = FakeHost::even(3, 80_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    assert_eq!(host.pages_run, vec![0]);
    assert_eq!(progress_of(events.try_next()).pages_done, 1);
    // and with a budget of zero: one page a unit
    let (mut host, clock) = FakeHost::even(3, 1_000);
    let mut table = JobTable::default();
    let _events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, 0);
    assert_eq!(host.pages_run, vec![0]);
}

#[test]
fn no_unit_runs_past_the_budget_by_more_than_one_page() {
    // Pages of very different cost, as in the real documents (0.5 ms to 5.6 ms, here exaggerated).
    let costs: Vec<u64> = (0..500u64).map(|i| 300 + (i * 7919) % 9_000).collect();
    let longest = *costs.iter().max().unwrap();
    let (mut host, clock) = FakeHost::new(costs);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    let finished = loop {
        table.run_unit(&mut host, &clock, BUDGET);
        if let Some(SearchEvent::Finished { result, .. }) = events.try_next() {
            break result.unwrap();
        }
    };
    let stats = finished.stats;
    assert!(stats.units > 1);
    assert!(
        stats.max_excess_us <= stats.longest_page_us,
        "excess {} is more than the longest page {}",
        stats.max_excess_us,
        stats.longest_page_us
    );
    assert_eq!(stats.longest_page_us, longest);
    assert!(stats.longest_unit_us <= BUDGET + longest);
}

#[test]
fn the_result_has_the_pages_and_counts_of_the_pages_run() {
    let (mut host, clock) = FakeHost::even(7, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 4, 1);
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    let Some(SearchEvent::Finished { job, result }) = events.try_next() else {
        panic!("no end")
    };
    assert_eq!(job, SearchJobId(4));
    let finished = result.unwrap();
    let pages: Vec<usize> = finished
        .results
        .pages
        .iter()
        .map(|p| p.page_index.0)
        .collect();
    assert_eq!(pages, vec![1, 2, 4, 5], "page order");
    assert_eq!(finished.results.total_matches, 1 + 2 + 1 + 2);
    assert_eq!(finished.highlights.pages.len(), 4);
    assert!(events.try_next().is_none(), "nothing after the end");
    assert!(table.is_empty());
}

#[test]
fn progress_never_claims_more_than_was_done_and_never_goes_back() {
    let (mut host, clock) = FakeHost::even(100, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    let mut last = 0;
    while !table.is_empty() {
        let before = host.pages_run.len();
        table.run_unit(&mut host, &clock, BUDGET);
        if let Some(SearchEvent::Progress(p)) = events.try_next() {
            assert!(
                p.pages_done <= host.pages_run.len(),
                "claims more than was done"
            );
            assert!(p.pages_done >= last, "went back");
            assert!(p.pages_done > before.saturating_sub(1));
            assert!(
                p.pages_done < p.pages_total,
                "a running job is not at 100 %"
            );
            last = p.pages_done;
        }
    }
}

#[test]
fn progress_is_at_most_ten_a_second() {
    // 1000 pages of 1 ms, unit 50 ms: 20 units over one fake second; at most 10 (11 with the first).
    let (mut host, clock) = FakeHost::even(1_000, 1_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    let mut seen = 0;
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
        if matches!(events.try_next(), Some(SearchEvent::Progress(_))) {
            seen += 1;
        }
    }
    assert!(seen <= 11, "{seen} progress events in one fake second");
    assert!(seen >= 9, "progress must still arrive ({seen})");
}

#[test]
fn a_slow_reader_makes_nothing_queue_up() {
    let (mut host, clock) = FakeHost::even(400, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    for _ in 0..40 {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    let newest = progress_of(events.try_next());
    // The newest that the ten-a-second gate let through (every second unit here): at most two units behind,
    // never the first one.
    let done = host.pages_run.len();
    assert!(
        newest.pages_done <= done && newest.pages_done + 10 >= done,
        "{newest:?} of {done}"
    );
    assert!(events.try_next().is_none(), "exactly one waited, not forty");
}

#[test]
fn the_end_is_read_before_older_progress() {
    let (mut host, clock) = FakeHost::even(10, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    assert!(matches!(
        events.try_next(),
        Some(SearchEvent::Finished { .. })
    ));
    assert!(events.try_next().is_none());
}

#[test]
fn cancel_is_seen_within_one_unit_and_reports_how_far_it_got() {
    let (mut host, clock) = FakeHost::even(100, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 7, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    table.run_unit(&mut host, &clock, BUDGET);
    table.cancel(CancelSearch {
        job: SearchJobId(7),
    });
    assert!(table.is_empty());
    match events.try_next() {
        Some(SearchEvent::Cancelled {
            job,
            pages_done,
            pages_total,
        }) => {
            assert_eq!((job, pages_done, pages_total), (SearchJobId(7), 10, 100));
        }
        other => panic!("expected Cancelled, got {other:?}"),
    }
    let ran = host.pages_run.len();
    table.run_unit(&mut host, &clock, BUDGET);
    assert_eq!(
        host.pages_run.len(),
        ran,
        "a cancelled job runs no more pages"
    );
}

#[test]
fn cancelling_an_ended_or_unknown_job_does_nothing() {
    let (mut host, clock) = FakeHost::even(3, 1_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    assert!(matches!(
        events.try_next(),
        Some(SearchEvent::Finished { .. })
    ));
    table.cancel(CancelSearch {
        job: SearchJobId(1),
    });
    table.cancel(CancelSearch {
        job: SearchJobId(99),
    });
    assert!(events.try_next().is_none(), "no second end");
}

#[test]
fn a_new_search_for_the_same_document_cancels_the_old_one() {
    let (mut host, clock) = FakeHost::even(100, 10_000);
    let mut table = JobTable::default();
    let mut old = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    let mut other_doc = start(&mut table, &mut host, &clock, 2, 2);
    assert_eq!(table.len(), 2, "another document's job is not touched");
    let mut new = start(&mut table, &mut host, &clock, 3, 1);
    assert_eq!(table.len(), 2);
    assert!(matches!(
        old.try_next(),
        Some(SearchEvent::Cancelled {
            job: SearchJobId(1),
            pages_done: 5,
            ..
        })
    ));
    assert!(other_doc.try_next().is_none());
    assert!(new.try_next().is_none());
}

#[test]
fn closing_a_document_drops_its_jobs() {
    let (mut host, clock) = FakeHost::even(100, 10_000);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 5);
    table.run_unit(&mut host, &clock, BUDGET);
    table.close_document(DocumentId(5));
    assert!(table.is_empty());
    assert!(matches!(
        events.try_next(),
        Some(SearchEvent::Cancelled { .. })
    ));
}

#[test]
fn a_page_error_ends_the_job_with_that_error_and_never_panics() {
    let (mut host, clock) = FakeHost::even(20, 10_000);
    host.fail_at = Some(7);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    let mut last = None;
    while let Some(e) = events.try_next() {
        last = Some(e);
    }
    match last {
        Some(SearchEvent::Finished {
            result: Err(SearchError::SearchFailed(_)),
            ..
        }) => {}
        other => panic!("expected a failed end, got {other:?}"),
    }
}

#[test]
fn a_search_that_cannot_start_ends_at_once_with_its_error() {
    for error in [SearchError::DocumentNotOpen, SearchError::QueryTooShort] {
        let (mut host, clock) = FakeHost::even(5, 1_000);
        host.refuse = Some(error.clone());
        let mut table = JobTable::default();
        let mut events = start(&mut table, &mut host, &clock, 1, 1);
        assert!(table.is_empty(), "no job for a refused search");
        match events.try_next() {
            Some(SearchEvent::Finished { result: Err(e), .. }) => assert_eq!(e, error),
            other => panic!("expected the error, got {other:?}"),
        }
    }
}

#[test]
fn a_page_that_is_missing_is_the_end_of_the_document() {
    let (mut host, clock) = FakeHost::even(10, 1_000);
    host.end_at = Some(6);
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    let Some(SearchEvent::Finished { result, .. }) = events.try_next() else {
        panic!("no end")
    };
    assert_eq!(
        result.unwrap().results.pages.len(),
        4,
        "pages 1, 2, 4, 5 of the first six"
    );
}

#[test]
fn a_document_without_pages_finishes_with_an_empty_result() {
    let (mut host, clock) = FakeHost::new(Vec::new());
    let mut table = JobTable::default();
    let mut events = start(&mut table, &mut host, &clock, 1, 1);
    table.run_unit(&mut host, &clock, BUDGET);
    let Some(SearchEvent::Finished { result, .. }) = events.try_next() else {
        panic!("no end")
    };
    assert_eq!(result.unwrap().results.total_matches, 0);
}

#[test]
fn a_reader_that_is_gone_costs_the_engine_nothing() {
    let (mut host, clock) = FakeHost::even(30, 10_000);
    let mut table = JobTable::default();
    drop(start(&mut table, &mut host, &clock, 1, 1));
    while !table.is_empty() {
        table.run_unit(&mut host, &clock, BUDGET);
    }
    assert_eq!(host.pages_run.len(), 30);
}

#[test]
fn a_reader_ends_with_none_when_the_engine_is_gone_without_an_end() {
    let (sink, mut events) = event_channel();
    drop(sink);
    assert!(futures_executor::block_on(events.next()).is_none());
    assert!(futures_executor::block_on(events.next()).is_none());
}

#[test]
fn a_waiting_reader_is_woken_by_progress_and_by_the_end() {
    let (sink, mut events) = event_channel();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        sink.progress(SearchProgress {
            job: SearchJobId(1),
            pages_done: 1,
            pages_total: 2,
            matches_so_far: 0,
        });
        std::thread::sleep(std::time::Duration::from_millis(30));
        sink.finish(SearchEvent::Cancelled {
            job: SearchJobId(1),
            pages_done: 1,
            pages_total: 2,
        });
    });
    let mut got = Vec::new();
    while let Some(event) = futures_executor::block_on(events.next()) {
        got.push(event);
    }
    writer.join().unwrap();
    assert!(matches!(got.last(), Some(SearchEvent::Cancelled { .. })));
    assert!(got.len() <= 2);
}
