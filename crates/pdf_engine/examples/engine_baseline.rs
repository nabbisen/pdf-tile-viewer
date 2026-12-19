//! Engine-level baseline (RFC 049 task 1): how long the real engine thread takes for the requests
//! the viewer makes. Not shipped; CI only compiles it (`--all-targets`).
//!
//! ```text
//! cargo run --release -p pdf_engine --example engine_baseline [FILE-FILTER]
//! cargo run --release -p pdf_engine --example engine_baseline --file PATH [--file PATH ...] [--query WORD ...]
//! ```
//!
//! With `--file` (RFC 049 task 2) the corpus is not used: each named PDF is measured **in place** (nothing is
//! copied) and the output holds **only numbers**: the page count, the render time of the first, middle and last page
//! at the three buckets, and for every `--query` the whole-document search time, the match count, the number of
//! pages with a match and the time per page. **It never prints a file name, a path or any text of a file** (the
//! files are called `file 1`, `file 2` …, the queries `query 1` …; a guard test checks the source). A series whose
//! single run takes more than about 2 s is repeated fewer times (3 at least); every line says its `n`.
//! * PDFium: `PDF_TILE_VIEWER_PDFIUM_DIR`, else `ci/.pdfium` (as the smoke tests).
//! * Corpus: `PTV_BASELINE_CORPUS`, else `.git-exclude/fixtures/corpus/wp0` (`text-100`, `text-1000`,
//!   `image-100`; made by `gen_pdfs.py` there). The only argument is a substring a file name must contain.
//! * Output on stdout: a machine line, then per series one line
//!   `name, n, median_ms, min_ms, max_ms, max/median`, with the load average before and after every series.
//!   Lines that are not timings (queue length, digests) start with `N ` or `DIGEST `.
//!
//! It talks to the real [`EngineHandle`] (same thread, same queue as the app) and calls no engine code
//! directly. Every series has an uncounted warm-up. Numbers are only meaningful from a **release** build.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use domain::document::{DocumentError, DocumentSession, PageIndex};
use domain::layout::{
    LayoutGeneration, PagesPerRowMode, TileLayout, TileLayoutInput, ViewerScale, ViewportRect,
    compute_layout, query_visibility,
};
use domain::render::{RenderFlags, RenderOutputFormat, RenderPageRequest, ScaleBucket};
use domain::search::{SearchHighlightSet, SearchQuery, SearchRequest, SearchResultSet};
use futures_executor::block_on;
use pdf_engine::worker::EngineHandle;

/// Timed repeats per series (after one uncounted warm-up).
const REPEATS: usize = 15;

// ── What the app uses (mirrored: the example cannot see the app crate). A source guard in the app's
// tests (`tests/engine_baseline_mirror.rs`) fails when one of these differs from the app. ──
const PREFETCH_MARGIN_PX: f32 = 600.0;
const TILE_GAP_PX: f32 = 12.0;
const TILE_PADDING_PX: f32 = 16.0;
/// `show_page_numbers` is off by default: no label row.
const TILE_LABEL_HEIGHT_PX: f32 = 0.0;
/// The default window (`main.rs`: 1200 × 800 when no size is saved); the viewer uses `innerWidth/Height`.
const WINDOW_W_PX: f32 = 1200.0;
const WINDOW_H_PX: f32 = 800.0;
/// Buckets: scale 1.0, the smallest and the largest scale of the UI (`ViewerScale::MIN` / `MAX`).
const SCALES: [f32; 3] = [1.0, ViewerScale::MIN, ViewerScale::MAX];

fn main() {
    let (filter, files, words) = parse_args();
    let root = workspace_root();
    let pdfium = std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("ci").join(".pdfium"));
    let corpus = std::env::var_os("PTV_BASELINE_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".git-exclude/fixtures/corpus/wp0"));
    if files.is_empty() && !corpus.is_dir() {
        eprintln!(
            "corpus folder not found: {} (set PTV_BASELINE_CORPUS)",
            corpus.display()
        );
        std::process::exit(2);
    }
    let (engine, thread) = EngineHandle::spawn(pdfium).unwrap_or_else(|e| {
        eprintln!("PDFium could not be bound: {e:?}");
        std::process::exit(2);
    });

    println!(
        "MACHINE nproc={} profile={} repeats={} window={}x{} margin={}px loadavg={}",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        if cfg!(debug_assertions) {
            "DEBUG (numbers not valid)"
        } else {
            "release"
        },
        REPEATS,
        WINDOW_W_PX,
        WINDOW_H_PX,
        PREFETCH_MARGIN_PX,
        load()
    );
    println!("name, n, median_ms, min_ms, max_ms, max/median");

    if !files.is_empty() {
        custom_files(&engine, &files, &words);
        engine.shutdown();
        thread.join();
        return;
    }

    let wanted = |name: &str| filter.as_deref().is_none_or(|f| name.contains(f));
    let mut docs: Vec<(&str, DocumentSession)> = Vec::new();
    for name in ["text-100", "text-1000", "image-100"] {
        if !wanted(name) {
            continue;
        }
        let path = corpus.join(format!("{name}.pdf"));
        match block_on(engine.open_document(path.clone())) {
            Ok(Ok(session)) => docs.push((name, session)),
            other => {
                eprintln!("cannot open {}: {other:?}", path.display());
                std::process::exit(2);
            }
        }
    }

    // 1. one page render
    for (name, session) in &docs {
        let last = session.pages.len() - 1;
        for scale in SCALES {
            let bucket = ScaleBucket::from_scale(scale);
            for (label, page) in [("first", 0), ("middle", last / 2), ("last", last)] {
                series(
                    &format!("render {name} b{} {label} (p{})", bucket.0, page + 1),
                    || one_render(&engine, session, page, bucket),
                );
            }
            if *name == "text-1000" {
                ten_in_a_row(&engine, session, bucket);
            }
        }
    }

    // 2 + 6. whole-document search and its digest
    for (name, session) in &docs {
        for (label, query) in queries(name) {
            search_series(&engine, name, session, label, &query);
        }
    }

    // 3. queue length (pure layout code)
    let mut queue = Vec::new();
    for (name, session) in &docs {
        if *name != "text-1000" {
            continue;
        }
        for scale in SCALES {
            let bucket = ScaleBucket::from_scale(scale);
            let (top, end) = pass_sizes(session, scale);
            println!(
                "N {name} scale={scale} bucket={} top: visible={} prefetch={} N={} | after End: visible={} prefetch={} N={}",
                bucket.0,
                top.0,
                top.1,
                top.0 + top.1,
                end.0,
                end.1,
                end.0 + end.1
            );
            queue.push((bucket, top.0 + top.1, end.0 + end.1));
        }
    }

    // 4 + 5 need text-1000
    if let Some((name, session)) = docs.iter().find(|(n, _)| *n == "text-1000") {
        let last = session.pages.len() - 1;
        for &(bucket, n_top, n_end) in &queue {
            for (which, n) in [("N-top", n_top), ("N-end", n_end)] {
                burst_series(&engine, name, session, bucket, which, n, last);
            }
        }
        let (label, query) = queries(name).remove(0);
        for &(bucket, _, _) in &queue {
            let what = format!("render page {} at bucket {}", last / 2 + 1, bucket.0);
            behind_search_series(
                &engine,
                name,
                session,
                label,
                &query,
                Behind::Render(last / 2, bucket),
                &what,
            );
        }
        behind_search_series(
            &engine,
            name,
            session,
            label,
            &query,
            Behind::Trivial,
            "DebugSessionCount",
        );
    }

    engine.shutdown();
    thread.join();
}

// ── series ───────────────────────────────────────────────────────────────────────────────────────

/// Runs `f` once uncounted, then `REPEATS` times, prints the line with the load before and after.
fn series(name: &str, mut f: impl FnMut() -> Duration) {
    let before = load();
    let warm = f();
    let samples: Vec<f64> = (0..repeats_for(warm)).map(|_| ms(f())).collect();
    print_line(name, &samples, &before);
}

/// Set by `--file`: slow runs are repeated fewer times so a long real document does not take minutes.
static ADAPTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Repeats after a warm-up that took `warm`: always [`REPEATS`] for the corpus; with `--file` about 30 s
/// worth of runs, at least 3.
fn repeats_for(warm: Duration) -> usize {
    if !ADAPTIVE.load(std::sync::atomic::Ordering::Relaxed) || warm.as_secs_f64() <= 2.0 {
        return REPEATS;
    }
    ((30.0 / warm.as_secs_f64()) as usize).clamp(3, REPEATS)
}

fn parse_args() -> (Option<String>, Vec<PathBuf>, Vec<String>) {
    let usage = || -> ! {
        eprintln!(
            "usage: engine_baseline [FILE-FILTER] | --file PATH [--file PATH ...] [--query WORD ...]"
        );
        std::process::exit(2);
    };
    let (mut filter, mut files, mut words) = (None, Vec::new(), Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--file" => files.push(PathBuf::from(args.next().unwrap_or_else(|| usage()))),
            "--query" => words.push(args.next().unwrap_or_else(|| usage())),
            flag if flag.starts_with("--") => usage(),
            _ => filter = Some(arg),
        }
    }
    if files.is_empty() && !words.is_empty() {
        usage();
    }
    (filter, files, words)
}

fn print_line(name: &str, samples: &[f64], load_before: &str) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let (min, max) = (sorted[0], sorted[sorted.len() - 1]);
    let spread = if median > 0.0 { max / median } else { 0.0 };
    // Two decimals, four below one millisecond (the per-page share of a search is a few microseconds).
    let digits = if median < 1.0 { 4 } else { 2 };
    println!(
        "{name}, {}, {median:.digits$}, {min:.digits$}, {max:.digits$}, {spread:.2}{}   [load {load_before} -> {}]",
        samples.len(),
        if spread > 2.0 { "  SPREAD>2" } else { "" },
        load()
    );
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join("/"))
        .unwrap_or_else(|_| "n/a".into())
}

fn render_request(
    session: &DocumentSession,
    page: usize,
    bucket: ScaleBucket,
) -> RenderPageRequest {
    RenderPageRequest {
        document_id: session.id,
        generation: session.generation,
        page_index: PageIndex(page),
        scale_bucket: bucket,
        flags: RenderFlags::default(),
        format: RenderOutputFormat::Png,
    }
}

fn one_render(
    engine: &EngineHandle,
    session: &DocumentSession,
    page: usize,
    bucket: ScaleBucket,
) -> Duration {
    let started = Instant::now();
    let reply = block_on(engine.render_page(render_request(session, page, bucket)));
    let elapsed = started.elapsed();
    reply.expect("engine gone").expect("render failed");
    elapsed
}

/// Ten pages in a row (pages 1–10), one pass = one repeat; per-page medians and the pass total.
fn ten_in_a_row(engine: &EngineHandle, session: &DocumentSession, bucket: ScaleBucket) {
    let before = load();
    let pass = || -> Vec<f64> {
        (0..10)
            .map(|p| ms(one_render(engine, session, p, bucket)))
            .collect()
    };
    let _ = pass();
    let passes: Vec<Vec<f64>> = (0..REPEATS).map(|_| pass()).collect();
    for p in 0..10 {
        let samples: Vec<f64> = passes.iter().map(|v| v[p]).collect();
        print_line(
            &format!("render text-1000 b{} row10 page {}", bucket.0, p + 1),
            &samples,
            &before,
        );
    }
    let totals: Vec<f64> = passes.iter().map(|v| v.iter().sum()).collect();
    print_line(
        &format!("render text-1000 b{} row10 total", bucket.0),
        &totals,
        &before,
    );
}

/// The two queries per file: (a) a word on many pages, (b) a text that is on one page only (the
/// generator writes "Page N line L: …" once per page and line; image pages carry "Image page N common").
fn queries(name: &str) -> Vec<(&'static str, SearchQuery)> {
    let (label, text) = match name {
        "image-100" => (
            "(b) one page: 'Image page 42 common'",
            "Image page 42 common",
        ),
        "text-1000" => ("(b) one page: 'Page 777 line 12:'", "Page 777 line 12:"),
        _ => ("(b) one page: 'Page 57 line 12:'", "Page 57 line 12:"),
    };
    vec![
        ("(a) many pages: 'common'", SearchQuery::plain("common")),
        (label, SearchQuery::plain(text)),
    ]
}

fn search_series(
    engine: &EngineHandle,
    name: &str,
    session: &DocumentSession,
    label: &str,
    query: &SearchQuery,
) {
    let request = || SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: query.clone(),
    };
    let pages = session.pages.len();
    // The call the app makes: summaries and highlight rectangles in one pass.
    let before = load();
    let run = || {
        let started = Instant::now();
        let reply =
            block_on(engine.search_document_with_highlights(request())).expect("engine gone");
        let elapsed = started.elapsed();
        (elapsed, reply.expect("search failed"))
    };
    let (_, first) = run();
    let digest = digest_of(&first.0, &first.1);
    let mut samples = Vec::new();
    let mut stable = true;
    for _ in 0..REPEATS {
        let (elapsed, result) = run();
        stable &= digest_of(&result.0, &result.1) == digest;
        samples.push(ms(elapsed));
    }
    print_line(
        &format!("search+highlights {name} {label}"),
        &samples,
        &before,
    );
    let per_page: Vec<f64> = samples.iter().map(|s| s / pages as f64).collect();
    print_line(
        &format!("  per page (total/{pages}) {name} {label}"),
        &per_page,
        &before,
    );
    // The summaries-only call, for comparison.
    series(&format!("search(summary only) {name} {label}"), || {
        let started = Instant::now();
        let reply = block_on(engine.search_document(request())).expect("engine gone");
        let elapsed = started.elapsed();
        reply.expect("search failed");
        elapsed
    });
    println!(
        "DIGEST {name} {label}: matches={} pages_with_matches={} counts_hash={:016x} rects_hash={:016x} stable_over_{}_repeats={stable}",
        first.0.total_matches,
        first.0.pages.len(),
        digest.0,
        digest.1,
        REPEATS
    );
    if first.0.pages.len() <= 12 {
        let list: Vec<String> = first
            .0
            .pages
            .iter()
            .map(|p| format!("p{}:{}", p.page_index.display_number(), p.match_count))
            .collect();
        println!("DIGEST   per page: {}", list.join(" "));
    } else {
        let mut counts: Vec<(usize, usize)> = Vec::new();
        for p in &first.0.pages {
            match counts.iter_mut().find(|c| c.0 == p.match_count) {
                Some(c) => c.1 += 1,
                None => counts.push((p.match_count, 1)),
            }
        }
        counts.sort();
        let text: Vec<String> = counts
            .iter()
            .map(|(m, n)| format!("{n} pages x {m}"))
            .collect();
        println!("DIGEST   per page (summary): {}", text.join(", "));
    }
}

/// FNV-1a 64 over (page, count) and over every highlight rectangle's `f32` bits, in result order.
fn digest_of(results: &SearchResultSet, highlights: &SearchHighlightSet) -> (u64, u64) {
    let mut counts = Fnv::new();
    for p in &results.pages {
        counts.write(p.page_index.0 as u64);
        counts.write(p.match_count as u64);
    }
    let mut rects = Fnv::new();
    for page in &highlights.pages {
        rects.write(page.page_index.0 as u64);
        for h in &page.highlights {
            rects.write(h.match_index as u64);
            for r in &h.page_rects {
                for v in [r.x, r.y, r.width, r.height] {
                    rects.write(u64::from(v.to_bits()));
                }
            }
        }
    }
    (counts.0, rects.0)
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn write(&mut self, v: u64) {
        for byte in v.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

// ── 3. queue length ──────────────────────────────────────────────────────────────────────────────

/// (visible, prefetch) tiles one scheduling pass asks for with nothing rendered yet: at the top, and
/// after a jump to the end. The layout is the viewer's (`compute_layout` with its constants), the
/// visibility is `query_visibility` with the viewer's margin.
fn pass_sizes(session: &DocumentSession, scale: f32) -> ((usize, usize), (usize, usize)) {
    let layout = layout_of(session, scale);
    let count = |scroll_y: f32| {
        let v = query_visibility(
            &layout,
            ViewportRect {
                y_px: scroll_y,
                height_px: WINDOW_H_PX,
            },
            PREFETCH_MARGIN_PX,
        );
        (v.visible_pages.len(), v.prefetch_pages.len())
    };
    let end = (layout.content_height_px - WINDOW_H_PX).max(0.0);
    (count(0.0), count(end))
}

fn layout_of(session: &DocumentSession, scale: f32) -> TileLayout {
    compute_layout(
        &TileLayoutInput {
            pages: session.pages.clone(),
            viewport_width_px: WINDOW_W_PX,
            scale: ViewerScale::clamped(scale),
            mode: PagesPerRowMode::Auto,
            gap_px: TILE_GAP_PX,
            padding_px: TILE_PADDING_PX,
            label_height_px: TILE_LABEL_HEIGHT_PX,
        },
        LayoutGeneration(0),
    )
}

// ── 4. a visible render behind the queue ─────────────────────────────────────────────────────────

/// Submits `n - 1` renders of the first pages (the pages the person has left), then one render of the
/// last page. Reports the time from the first submit to the last reply (the queue drained) and the
/// time from the last submit to its own reply (what the page the person looks at waits).
fn burst_series(
    engine: &EngineHandle,
    name: &str,
    session: &DocumentSession,
    bucket: ScaleBucket,
    which: &str,
    n: usize,
    last: usize,
) {
    let before = load();
    let run = || -> (f64, f64) {
        let started = Instant::now();
        let ahead: Vec<_> = (0..n.saturating_sub(1))
            .map(|p| engine.render_page(render_request(session, p.min(last - 1), bucket)))
            .collect();
        let submitted_last = Instant::now();
        let visible = engine.render_page(render_request(session, last, bucket));
        block_on(async {
            for reply in ahead {
                reply.await.expect("engine gone").expect("render failed");
            }
        });
        block_on(visible)
            .expect("engine gone")
            .expect("render failed");
        let done = Instant::now();
        (ms(done - started), ms(done - submitted_last))
    };
    let _ = run();
    let runs: Vec<(f64, f64)> = (0..REPEATS).map(|_| run()).collect();
    let drain: Vec<f64> = runs.iter().map(|r| r.0).collect();
    let visible: Vec<f64> = runs.iter().map(|r| r.1).collect();
    print_line(
        &format!(
            "burst {name} b{} {which}={n}: first submit -> last reply",
            bucket.0
        ),
        &drain,
        &before,
    );
    print_line(
        &format!(
            "burst {name} b{} {which}={n}: last submit -> its reply",
            bucket.0
        ),
        &visible,
        &before,
    );
}

// ── 5. behind a running search ───────────────────────────────────────────────────────────────────

/// What is submitted 100 ms after the search started.
#[derive(Clone, Copy)]
enum Behind {
    /// One page render.
    Render(usize, ScaleBucket),
    /// `DebugSessionCount`: the cheapest command the engine has.
    Trivial,
}

/// Starts the whole-document search; 100 ms later submits one command. Returns the time from the
/// search's submit to its reply and from the command's submit to its reply. One command per run, so
/// the two commands do not wait for each other.
fn behind_search(
    engine: &EngineHandle,
    session: &DocumentSession,
    query: &SearchQuery,
    behind: Behind,
) -> (f64, f64) {
    let search = engine.search_document_with_highlights(SearchRequest {
        document_id: session.id,
        generation: session.generation,
        query: query.clone(),
    });
    let search_submitted = Instant::now();
    std::thread::sleep(Duration::from_millis(100));
    let command_submitted = Instant::now();
    // Replies arrive in submission order (one thread, one queue), so awaiting in this order is exact.
    match behind {
        Behind::Render(page, bucket) => {
            let render = engine.render_page(render_request(session, page, bucket));
            block_on(search)
                .expect("engine gone")
                .expect("search failed");
            let search_done = Instant::now();
            block_on(render)
                .expect("engine gone")
                .expect("render failed");
            (
                ms(search_done - search_submitted),
                ms(command_submitted.elapsed()),
            )
        }
        Behind::Trivial => {
            let trivial = engine.debug_session_count();
            block_on(search)
                .expect("engine gone")
                .expect("search failed");
            let search_done = Instant::now();
            block_on(trivial).expect("engine gone");
            (
                ms(search_done - search_submitted),
                ms(command_submitted.elapsed()),
            )
        }
    }
}

fn behind_search_series(
    engine: &EngineHandle,
    name: &str,
    session: &DocumentSession,
    query_label: &str,
    query: &SearchQuery,
    behind: Behind,
    what: &str,
) {
    let before = load();
    let _ = behind_search(engine, session, query, behind);
    let runs: Vec<(f64, f64)> = (0..REPEATS)
        .map(|_| behind_search(engine, session, query, behind))
        .collect();
    let search: Vec<f64> = runs.iter().map(|r| r.0).collect();
    let command: Vec<f64> = runs.iter().map(|r| r.1).collect();
    print_line(
        &format!("behind search {name} {query_label} [{what}]: the search, submit -> reply"),
        &search,
        &before,
    );
    print_line(
        &format!("behind search {name} [{what}]: the command, submit (+100 ms) -> reply"),
        &command,
        &before,
    );
}

// BEGIN CUSTOM-FILES (privacy guard, `tests/engine_baseline_mirror.rs`: nothing between these markers may
// print or format a file name, a path, an error text or a text of a file)

/// `--file` mode: the numbers of the files the person names, and nothing else about them.
fn custom_files(engine: &EngineHandle, files: &[PathBuf], words: &[String]) {
    ADAPTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
    for (index, file) in files.iter().enumerate() {
        let n = index + 1;
        let session = match block_on(engine.open_document(file.clone())) {
            Ok(Ok(session)) => session,
            Ok(Err(DocumentError::PasswordRequired)) => {
                println!("FILE {n}: needs a password (not supported by this harness)");
                continue;
            }
            _ => {
                println!("FILE {n}: could not be opened");
                continue;
            }
        };
        let pages = session.pages.len();
        println!("FILE {n}: pages={pages}");
        if pages == 0 {
            continue;
        }
        for scale in SCALES {
            let bucket = ScaleBucket::from_scale(scale);
            for (label, page) in [("first", 0), ("middle", pages / 2), ("last", pages - 1)] {
                series(
                    &format!("render file {n} b{} {label} (p{})", bucket.0, page + 1),
                    || one_render(engine, &session, page, bucket),
                );
            }
        }
        for (q, word) in words.iter().enumerate() {
            custom_search(engine, &session, n, q + 1, word, pages);
        }
    }
}

fn custom_search(
    engine: &EngineHandle,
    session: &DocumentSession,
    n: usize,
    q: usize,
    word: &str,
    pages: usize,
) {
    let query = SearchQuery::plain(word);
    if !query.is_runnable() {
        println!("SEARCH file {n} query {q}: too short (the engine needs at least 2 characters)");
        return;
    }
    let run = || {
        let started = Instant::now();
        let reply = block_on(engine.search_document_with_highlights(SearchRequest {
            document_id: session.id,
            generation: session.generation,
            query: query.clone(),
        }));
        (started.elapsed(), reply)
    };
    let before = load();
    let (warm, first) = run();
    let Ok(Ok((results, _))) = first else {
        println!("SEARCH file {n} query {q}: the search failed");
        return;
    };
    println!(
        "SEARCH file {n} query {q}: matches={} pages_with_a_match={} pages={pages}",
        results.total_matches,
        results.pages.len()
    );
    let samples: Vec<f64> = (0..repeats_for(warm)).map(|_| ms(run().0)).collect();
    print_line(
        &format!("search file {n} query {q}: whole document"),
        &samples,
        &before,
    );
    let per_page: Vec<f64> = samples.iter().map(|s| s / pages as f64).collect();
    print_line(
        &format!("search file {n} query {q}: per page (total/{pages})"),
        &per_page,
        &before,
    );
}

// END CUSTOM-FILES

fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .expect("crate lives at <root>/crates/pdf_engine")
        .to_path_buf()
}
