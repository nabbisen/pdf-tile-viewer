//! The search job against the old single command, and what a render waits for during a search
//! (RFC 049 slice 1, item 5). Not shipped; CI only compiles it (`--all-targets`).
//!
//! ```text
//! cargo run --release -p pdf_engine --example search_job_budget -- --query WORD --file PATH [--file PATH ...]
//! ```
//!
//! Per file (called `file 1`, `file 2` … in the order given; **never a name, a path or any text of a file**):
//! * the whole search by the old command and by the job, three runs each, alternating, with the ratio of the
//!   medians (the job must not make the search itself more than 10 % slower);
//! * the job's own numbers: units, the longest unit, the longest page, the most any unit ran past the 50 ms
//!   budget (by construction at most the time of one page), the number of progress events;
//! * the wait of a render of page 1 (scale 1.0) requested **during** the search, every 200 ms, against the
//!   same render with no search running (the difference is what the search costs a render: at most one unit).
//!
//! The query must have at least two characters (the engine's rule, RFC 010 § 9).
//! PDFium: `PDF_TILE_VIEWER_PDFIUM_DIR`, else `ci/.pdfium`. Numbers are only meaningful from a **release**
//! build, and only when the machine is quiet: the load average is printed before and after every file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use domain::document::PageIndex;
use domain::render::{RenderFlags, RenderOutputFormat, RenderPageRequest, ScaleBucket};
use domain::search::{SearchEvent, SearchQuery, SearchRequest};
use futures_executor::block_on;
use pdf_engine::worker::EngineHandle;

/// Runs of each kind per file.
const RUNS: usize = 3;
/// A render is requested every this often during the search, at most [`WAITS`] times.
const WAIT_INTERVAL: Duration = Duration::from_millis(200);
const WAITS: usize = 12;

fn main() {
    let (query, files) = parse_args();
    let dir = pdfium_dir();
    let (engine, _thread) = EngineHandle::spawn(dir).expect("PDFium bind failed");
    println!(
        "MACHINE cores={} load={}",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        load()
    );
    println!(
        "SETTINGS query_chars={} runs={RUNS} unit_budget_ms={}",
        query.chars().count(),
        domain::search::SEARCH_UNIT_BUDGET_MS
    );
    for (index, file) in files.iter().enumerate() {
        measure(&engine, index + 1, file, &query);
    }
}

fn measure(engine: &EngineHandle, n: usize, file: &Path, word: &str) {
    let before = load();
    let session = match block_on(engine.open_document(file.to_path_buf())) {
        Ok(Ok(session)) => session,
        _ => {
            println!("FILE {n}: could not be opened");
            return;
        }
    };
    let pages = session.pages.len();
    println!("FILE {n}: pages={pages}");
    let request = SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: SearchQuery::plain(word),
    };
    if !request.query.is_runnable() {
        println!("FILE {n}: the query is too short for the engine");
        return;
    }

    // Warm-up (uncounted): the first search of a document pays for page loading.
    let _ = block_on(engine.search_document_with_highlights(request.clone()));

    let (mut old_ms, mut job_ms) = (Vec::new(), Vec::new());
    let mut last = None;
    for _ in 0..RUNS {
        let started = Instant::now();
        let old = block_on(engine.search_document_with_highlights(request.clone()))
            .expect("engine gone")
            .expect("search failed");
        old_ms.push(ms(started.elapsed()));

        let started = Instant::now();
        let (end, progress_events) = run_job(engine, request.clone());
        job_ms.push(ms(started.elapsed()));
        let done = end.expect("the job failed");
        assert_eq!(
            done.results.total_matches, old.0.total_matches,
            "job and command disagree"
        );
        assert_eq!(done.results.pages, old.0.pages, "job and command disagree");
        last = Some((
            done.stats,
            progress_events,
            old.0.total_matches,
            old.0.pages.len(),
        ));
    }
    let (stats, progress_events, matches, pages_with) = last.expect("RUNS > 0");
    println!("SEARCH file {n}: matches={matches} pages_with_a_match={pages_with}");
    let (old_median, job_median) = (median(&old_ms), median(&job_ms));
    println!(
        "WHOLE file {n}: old_ms={} job_ms={} ratio_job_over_old={:.3}",
        list(&old_ms),
        list(&job_ms),
        job_median / old_median
    );
    println!(
        "JOB file {n}: units={} longest_unit_ms={:.2} longest_page_ms={:.2} max_excess_ms={:.2} progress_events_read={progress_events}",
        stats.units,
        stats.longest_unit_us as f64 / 1000.0,
        stats.longest_page_us as f64 / 1000.0,
        stats.max_excess_us as f64 / 1000.0,
    );
    println!(
        "BUDGET file {n}: excess_within_one_page={} unit_within_budget_plus_one_page={}",
        stats.max_excess_us <= stats.longest_page_us,
        stats.longest_unit_us
            <= domain::search::SEARCH_UNIT_BUDGET_MS * 1000 + stats.longest_page_us
    );

    // A render of page 1 during the search, against the same render with the engine idle.
    let idle: Vec<f64> = (0..WAITS).map(|_| render_ms(engine, &session)).collect();
    let during = renders_during_search(engine, &session, request);
    println!(
        "RENDER file {n}: idle_ms median={:.2} max={:.2} (n={}) | during_search_ms median={:.2} max={:.2} (n={})",
        median(&idle),
        max(&idle),
        idle.len(),
        median(&during),
        max(&during),
        during.len()
    );
    println!("LOAD file {n}: {before} -> {}", load());
    block_on(engine.close_document(session.id)).ok();
    assert_eq!(block_on(engine.debug_search_job_count()).unwrap_or(1), 0);
}

/// Runs one job to its end; returns its result and how many progress events were read.
fn run_job(
    engine: &EngineHandle,
    request: SearchRequest,
) -> (
    Result<Box<domain::search::SearchFinished>, domain::search::SearchError>,
    usize,
) {
    let mut job = engine.start_search(request);
    let mut progress = 0;
    loop {
        match block_on(job.events.next()) {
            Some(SearchEvent::Progress(_)) => progress += 1,
            Some(SearchEvent::Finished { result, .. }) => return (result, progress),
            Some(SearchEvent::Cancelled { .. }) | None => panic!("the job did not finish"),
        }
    }
}

/// The latency of a render of page 1 requested every [`WAIT_INTERVAL`] while the job runs.
fn renders_during_search(
    engine: &EngineHandle,
    session: &domain::document::DocumentSession,
    request: SearchRequest,
) -> Vec<f64> {
    let mut job = engine.start_search(request);
    let mut samples = Vec::new();
    while samples.len() < WAITS {
        std::thread::sleep(WAIT_INTERVAL);
        // Is it still running? (Read what is there; the end is read again below.)
        let mut peeked = Vec::new();
        while let Some(event) = job.events.try_next() {
            peeked.push(event);
        }
        if peeked.iter().any(SearchEvent::is_terminal) {
            break;
        }
        samples.push(render_ms(engine, session));
    }
    // Let the job end so that nothing is left running into the next measurement.
    engine.cancel_search(job.id);
    while let Some(event) = block_on(job.events.next()) {
        if event.is_terminal() {
            break;
        }
    }
    samples
}

fn render_ms(engine: &EngineHandle, session: &domain::document::DocumentSession) -> f64 {
    let started = Instant::now();
    block_on(engine.render_page(RenderPageRequest {
        document_id: session.id,
        generation: session.generation,
        page_index: PageIndex(0),
        scale_bucket: ScaleBucket::from_scale(1.0),
        flags: RenderFlags::default(),
        format: RenderOutputFormat::Png,
    }))
    .expect("engine gone")
    .expect("render failed");
    ms(started.elapsed())
}

fn parse_args() -> (String, Vec<PathBuf>) {
    let usage = || -> ! {
        eprintln!("usage: search_job_budget --query WORD --file PATH [--file PATH ...]");
        std::process::exit(2);
    };
    let (mut query, mut files) = (None, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--query" => query = Some(args.next().unwrap_or_else(|| usage())),
            "--file" => files.push(PathBuf::from(args.next().unwrap_or_else(|| usage()))),
            _ => usage(),
        }
    }
    match (query, files.is_empty()) {
        (Some(query), false) => (query, files),
        _ => usage(),
    }
}

fn pdfium_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR") {
        return PathBuf::from(dir);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate lives at <root>/crates/pdf_engine")
        .join("ci")
        .join(".pdfium")
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn median(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return f64::NAN;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

fn max(samples: &[f64]) -> f64 {
    samples.iter().copied().fold(f64::NAN, f64::max)
}

fn list(samples: &[f64]) -> String {
    samples
        .iter()
        .map(|s| format!("{s:.0}"))
        .collect::<Vec<_>>()
        .join("/")
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join("/"))
        .unwrap_or_else(|_| "n/a".into())
}
