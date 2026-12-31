//! RFC 049 slice 1: the search as a job, against real PDFium.
//!
//! The result of a job equals the old single command's, on the repository's test PDFs, for several
//! queries and the four option combinations; a job can be stopped; a search for a document replaces
//! the earlier one; closing the document drops the job. The deterministic rules of the loop (others
//! first, one unit, the budget) are tested without PDFium in `pdf_engine::worker` and
//! `pdf_engine::search_job`.

use std::time::Duration;

use super::*;
use domain::search::{SearchError, SearchEvent, SearchFinished, SearchQuery, SearchRequest};

/// Reads a job to its end; returns the end and the progress events seen.
fn finish(engine: &EngineHandle, request: SearchRequest) -> (SearchEvent, Vec<usize>) {
    let mut job = engine.start_search(request);
    let mut progress = Vec::new();
    loop {
        match block_on(job.events.next()) {
            Some(SearchEvent::Progress(p)) => {
                assert_eq!(p.job, job.id);
                assert!(p.pages_done <= p.pages_total);
                progress.push(p.pages_done);
            }
            Some(end) => return (end, progress),
            None => panic!("the job ended without an end"),
        }
    }
}

fn finished(end: SearchEvent) -> Result<Box<SearchFinished>, SearchError> {
    match end {
        SearchEvent::Finished { result, .. } => result,
        other => panic!("expected Finished, got {other:?}"),
    }
}

fn query(text: &str, case: bool, word: bool) -> SearchQuery {
    SearchQuery {
        text: text.to_string(),
        case_sensitive: case,
        whole_word: word,
    }
}

const FILES: [&str; 4] = [
    "multi-page-search.pdf",
    "fifty-pages-benchmark.pdf",
    "search-options-latin.pdf",
    "search-options-japanese.pdf",
];

const WORDS: [&str; 6] = ["tile", "benchmark", "the", "Page", "e", "検索"];

#[test]
fn the_job_result_equals_the_old_command_on_every_file_query_and_option_combination() {
    let engine = require_engine!();
    // One page per unit, so that the equality is shown over many units, not one.
    engine.debug_set_search_unit_budget(Duration::ZERO);
    let mut compared = 0;
    let mut refused = 0;
    let mut with_matches = 0;
    for name in FILES {
        let session = block_on(engine.open_document(fixture(name)))
            .unwrap()
            .unwrap();
        for word in WORDS {
            for (case, whole) in [(false, false), (true, false), (false, true), (true, true)] {
                let request = SearchRequest {
                    document_id: session.id,
                    generation: session.generation,
                    query: query(word, case, whole),
                };
                let old =
                    block_on(engine.search_document_with_highlights(request.clone())).unwrap();
                let (end, _) = finish(&engine, request);
                let new = finished(end);
                match (old, new) {
                    (Ok((results, highlights)), Ok(job)) => {
                        let why = format!("{name} {word:?} case={case} word={whole}");
                        assert_eq!(job.results.document_id, results.document_id, "{why}");
                        assert_eq!(job.results.generation, results.generation, "{why}");
                        assert_eq!(job.results.query, results.query, "{why}");
                        assert_eq!(job.results.total_matches, results.total_matches, "{why}");
                        assert_eq!(job.results.pages, results.pages, "{why}: pages and counts");
                        assert_eq!(job.highlights.query, highlights.query, "{why}");
                        assert_eq!(job.highlights.pages, highlights.pages, "{why}: highlights");
                        // every f32 of every rectangle, bit for bit
                        assert_eq!(
                            format!("{:?}", job.highlights.pages),
                            format!("{:?}", highlights.pages),
                            "{why}: bits"
                        );
                        compared += 1;
                        with_matches += usize::from(results.total_matches > 0);
                    }
                    // The same refusal (a one-character query is too short for both: RFC 010 § 9).
                    (Err(a), Err(b)) => {
                        assert_eq!(a, b, "{name} {word:?}");
                        refused += 1;
                    }
                    (a, b) => panic!("{name} {word:?}: old {a:?}, job {b:?}"),
                }
            }
        }
        block_on(engine.close_document(session.id)).unwrap();
    }
    engine.debug_set_search_unit_budget(Duration::from_millis(50));
    assert_eq!(compared + refused, FILES.len() * WORDS.len() * 4);
    assert_eq!(
        refused,
        FILES.len() * 4,
        "only the one-character query is refused"
    );
    assert!(
        with_matches >= 20,
        "the comparison must include searches with matches ({with_matches})"
    );
}

#[test]
fn a_job_reports_progress_in_units_and_ends_with_the_result() {
    let engine = require_engine!();
    engine.debug_set_search_unit_budget(Duration::ZERO);
    let session = block_on(engine.open_document(fixture("fifty-pages-benchmark.pdf")))
        .unwrap()
        .unwrap();
    let request = SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: SearchQuery::plain("benchmark"),
    };
    let (end, progress) = finish(&engine, request);
    let done = finished(end).unwrap();
    assert_eq!(done.results.pages.len(), 50);
    assert!(done.stats.units >= 50, "one page a unit: {:?}", done.stats);
    assert!(
        progress.windows(2).all(|w| w[0] < w[1]),
        "progress only goes forward: {progress:?}"
    );
    assert!(
        progress.iter().all(|p| *p < 50),
        "a running job is never at 100 %: {progress:?}"
    );
    engine.debug_set_search_unit_budget(Duration::from_millis(50));
    block_on(engine.close_document(session.id)).unwrap();
}

#[test]
fn a_job_can_be_stopped_and_leaves_nothing_behind() {
    let engine = require_engine!();
    engine.debug_set_search_unit_budget(Duration::ZERO);
    let session = block_on(engine.open_document(fixture("fifty-pages-benchmark.pdf")))
        .unwrap()
        .unwrap();
    let request = SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: SearchQuery::plain("benchmark"),
    };
    let mut job = engine.start_search(request);
    engine.cancel_search(job.id);
    // Whatever the timing, the job ends with exactly one end: Cancelled, or Finished if it was quicker.
    let end = loop {
        match block_on(job.events.next()) {
            Some(SearchEvent::Progress(_)) => {}
            Some(end) => break end,
            None => panic!("no end"),
        }
    };
    match end {
        SearchEvent::Cancelled {
            job: id,
            pages_done,
            pages_total,
        } => {
            assert_eq!(id, job.id);
            assert_eq!(pages_total, 50);
            assert!(pages_done < 50);
        }
        SearchEvent::Finished { result, .. } => assert!(result.is_ok()),
        SearchEvent::Progress(_) => unreachable!(),
    }
    assert!(
        block_on(job.events.next()).is_none(),
        "nothing after the end"
    );
    assert_eq!(block_on(engine.debug_search_job_count()).unwrap(), 0);
    engine.debug_set_search_unit_budget(Duration::from_millis(50));
    block_on(engine.close_document(session.id)).unwrap();
}

#[test]
fn a_new_search_for_the_document_replaces_the_old_and_closing_drops_the_job() {
    let engine = require_engine!();
    engine.debug_set_search_unit_budget(Duration::ZERO);
    let session = block_on(engine.open_document(fixture("fifty-pages-benchmark.pdf")))
        .unwrap()
        .unwrap();
    let request = |text: &str| SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: SearchQuery::plain(text),
    };
    let mut first = engine.start_search(request("benchmark"));
    let second = engine.start_search(request("Page"));
    // The first ends (cancelled, or finished if it was done before the second arrived); the second runs.
    let first_end = loop {
        match block_on(first.events.next()) {
            Some(SearchEvent::Progress(_)) => {}
            Some(end) => break end,
            None => panic!("no end"),
        }
    };
    assert!(matches!(
        first_end,
        SearchEvent::Cancelled { .. } | SearchEvent::Finished { .. }
    ));
    let mut second = second;
    loop {
        match block_on(second.events.next()) {
            Some(SearchEvent::Progress(_)) => {}
            Some(SearchEvent::Finished { result, .. }) => {
                assert!(result.is_ok());
                break;
            }
            other => panic!("the second must finish, got {other:?}"),
        }
    }
    // Closing the document drops a running job.
    let mut third = engine.start_search(request("benchmark"));
    block_on(engine.close_document(session.id)).unwrap();
    let end = loop {
        match block_on(third.events.next()) {
            Some(SearchEvent::Progress(_)) => {}
            Some(end) => break end,
            None => panic!("no end"),
        }
    };
    assert!(
        matches!(
            end,
            SearchEvent::Cancelled { .. } | SearchEvent::Finished { .. }
        ),
        "{end:?}"
    );
    assert_eq!(block_on(engine.debug_search_job_count()).unwrap(), 0);
    engine.debug_set_search_unit_budget(Duration::from_millis(50));
}

#[test]
fn a_job_that_cannot_run_ends_with_its_error_and_never_panics() {
    let engine = require_engine!();
    let session = block_on(engine.open_document(fixture("multi-page-search.pdf")))
        .unwrap()
        .unwrap();
    // too short
    let (end, _) = finish(
        &engine,
        SearchRequest {
            document_id: session.id,
            generation: session.generation,
            query: SearchQuery::plain("a"),
        },
    );
    assert_eq!(finished(end).unwrap_err(), SearchError::QueryTooShort);
    // a generation that is not the open one
    let (end, _) = finish(
        &engine,
        SearchRequest {
            document_id: session.id,
            generation: session.generation.next(),
            query: SearchQuery::plain("tile"),
        },
    );
    assert_eq!(finished(end).unwrap_err(), SearchError::DocumentNotOpen);
    block_on(engine.close_document(session.id)).unwrap();
    // a document that is closed
    let (end, _) = finish(
        &engine,
        SearchRequest {
            document_id: session.id,
            generation: session.generation,
            query: SearchQuery::plain("tile"),
        },
    );
    assert_eq!(finished(end).unwrap_err(), SearchError::DocumentNotOpen);
    assert_eq!(block_on(engine.debug_search_job_count()).unwrap(), 0);
}
