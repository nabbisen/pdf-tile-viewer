//! PNG encoder settings, measured (2.3.0 E2, handoff `rfcs/handoffs/release-2.3.0/e2-png-encoder-settings-measure.md`).
//! Not shipped; CI only compiles it (`--all-targets`) and runs its unit tests (`test = true` in `Cargo.toml`).
//!
//! ```text
//! cargo run --release -p pdf_engine --example png_settings -- --dir .git-exclude/tmp/s5-docs [--file PATH ...] [--reps 3] [--limit-pages N]
//! ```
//!
//! What it does: for every PDF the **same pages as S5** (the first, the last, up to 40 others spread evenly) are
//! rendered at the three scales 0.2, 1.0 and 5.0 **by the engine's own render path** (same target width rule, same 8192 cap),
//! the raw RGBA is kept for one page at a time, and every candidate setting of the `png` 0.18 encoder encodes exactly those pixels.
//!
//! * **(a)** the setting before 2.3.0: what `encode_png` did (no `set_*` call: the crate's defaults). Since 2.3.0 the program
//!   uses "b: L2 + Adaptive" (`pdf_engine::render::encode_png`; a unit test below keeps the two identical).
//! * **(b)** every compression the crate offers (`NoCompression`, `FdeflateUltraFast`, `Level(1..=9)` through
//!   `set_deflate_compression`, and the four `Compression` presets through `set_compression`), with the default filter.
//! * **(c)** every filter (`NoFilter`, `Sub`, `Up`, `Avg`, `Paeth`, `Adaptive`, `MinEntropy`) with the current compression.
//! * **(d)** the full grid of (b) × (c) is run once (stage 1); the best 3 by encode time and the best 3 by size at scale 5.0
//!   (lossless ones only) join the final series (stage 2), which repeats the whole series `--reps` times (default 3).
//!
//! Every output is decoded with the `png` crate and compared with the input (`==`): **a candidate with any difference is
//! dropped and the case is printed**. Timing is of the encode call only; decoding and comparison are outside it.
//! The adoption rule of the handoff is evaluated at the end **as written** (constants below); it recommends nothing.
//! Numbers are only meaningful from a **release** build on a quiet machine: the load average is printed before and after
//! every document and stage; a disturbed series is repeated by the person who runs it, not averaged away.

use std::path::{Path, PathBuf};
use std::time::Instant;

use pdfium_render::prelude::*;
use png::{BitDepth, ColorType, Compression, DeflateCompression, Encoder, Filter};

/// The scales of S5 (RFC 049 § 12).
const SCALES: [f32; 3] = [0.2, 1.0, 5.0];
/// The engine's cap of the longer edge (`render.rs`: `MAX_PIXEL_EDGE`).
const MAX_PIXEL_EDGE: i32 = 8192;
/// Pages other than the first and the last (S5: `OTHER_PAGES`).
const OTHER_PAGES: u32 = 40;

// The rule of the handoff, fixed before any number was read (values copied from it).
/// Whole-tile mean of S5 per scale, ms.
const TILE_MEAN_MS: [f64; 3] = [6.1, 19.2, 183.0];
/// Required net gain at scale 5.0, ms (the handoff: "at least 37 ms").
const REQUIRED_GAIN_5_MS: f64 = 37.0;
/// Allowed loss at scales 0.2 and 1.0, as a fraction of the whole-tile mean.
const ALLOWED_LOSS_FRACTION: f64 = 0.10;
/// Extra transfer cost per extra MB of output (S5: 5.3 ms for about 0.7 MB).
const TRANSFER_MS_PER_MB: f64 = 7.6;

/// How a candidate sets the encoder.
#[derive(Clone, Copy, Debug)]
enum Setting {
    /// No `set_*` call: the crate's defaults (the program's code today).
    Current,
    /// `set_compression(preset)`: the preset's own filter too.
    Preset(Compression),
    /// `set_deflate_compression` with the default filter, or with `filter` when given.
    Deflate(DeflateCompression, Option<Filter>),
}

#[derive(Clone, Debug)]
struct Candidate {
    name: String,
    setting: Setting,
}

fn deflate_name(d: DeflateCompression) -> String {
    match d {
        DeflateCompression::NoCompression => "none".to_string(),
        DeflateCompression::FdeflateUltraFast => "ultrafast".to_string(),
        DeflateCompression::Level(n) => format!("L{n}"),
        _ => "other".to_string(),
    }
}

fn filter_name(f: Filter) -> &'static str {
    match f {
        Filter::NoFilter => "NoFilter",
        Filter::Sub => "Sub",
        Filter::Up => "Up",
        Filter::Avg => "Avg",
        Filter::Paeth => "Paeth",
        Filter::Adaptive => "Adaptive",
        Filter::MinEntropy => "MinEntropy",
        _ => "other",
    }
}

fn compressions() -> Vec<DeflateCompression> {
    let mut v = vec![
        DeflateCompression::NoCompression,
        DeflateCompression::FdeflateUltraFast,
    ];
    v.extend((1..=9).map(DeflateCompression::Level));
    v
}

fn filters() -> [Filter; 7] {
    [
        Filter::NoFilter,
        Filter::Sub,
        Filter::Up,
        Filter::Avg,
        Filter::Paeth,
        Filter::Adaptive,
        Filter::MinEntropy,
    ]
}

/// The current compression of the program written as the deflate setting it maps to (`Balanced` = level 6).
const CURRENT_LEVEL: u8 = 6;

/// (a), (b), (c) and the presets.
fn base_candidates() -> Vec<Candidate> {
    let mut v = vec![Candidate {
        name: "a: current (crate defaults)".into(),
        setting: Setting::Current,
    }];
    for d in compressions() {
        v.push(Candidate {
            name: format!("b: {} + Adaptive", deflate_name(d)),
            setting: Setting::Deflate(d, None),
        });
    }
    for (n, p) in [
        ("Fastest", Compression::Fastest),
        ("Fast", Compression::Fast),
        ("Balanced", Compression::Balanced),
        ("High", Compression::High),
    ] {
        v.push(Candidate {
            name: format!("b: preset {n}"),
            setting: Setting::Preset(p),
        });
    }
    for f in filters() {
        v.push(Candidate {
            name: format!("c: L{CURRENT_LEVEL} + {}", filter_name(f)),
            setting: Setting::Deflate(DeflateCompression::Level(CURRENT_LEVEL), Some(f)),
        });
    }
    v
}

/// The grid of (b) × (c).
fn grid_candidates() -> Vec<Candidate> {
    let mut v = Vec::new();
    for d in compressions() {
        for f in filters() {
            v.push(Candidate {
                name: format!("d: {} + {}", deflate_name(d), filter_name(f)),
                setting: Setting::Deflate(d, Some(f)),
            });
        }
    }
    v
}

fn encode(setting: Setting, rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, w, h);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        match setting {
            Setting::Current => {}
            Setting::Preset(p) => encoder.set_compression(p),
            Setting::Deflate(d, f) => {
                encoder.set_deflate_compression(d);
                if let Some(f) = f {
                    encoder.set_filter(f);
                }
            }
        }
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(rgba).expect("image data");
    }
    out
}

/// Decoded pixels equal the input (`==`).
fn lossless(png_bytes: &[u8], rgba: &[u8], w: u32, h: u32) -> bool {
    let mut reader = match png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info() {
        Ok(r) => r,
        Err(_) => return false,
    };
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = match reader.next_frame(&mut buf) {
        Ok(i) => i,
        Err(_) => return false,
    };
    info.width == w
        && info.height == h
        && info.color_type == ColorType::Rgba
        && info.bit_depth == BitDepth::Eight
        && buf[..info.buffer_size()] == *rgba
}

/// The pages measured: the first, the last, and up to 40 others spread evenly (S5's function, copied).
fn sample_pages(n: u32) -> Vec<u32> {
    if n == 0 {
        return Vec::new();
    }
    let mut v = vec![0, n - 1];
    let interior = n.saturating_sub(2);
    let take = interior.min(OTHER_PAGES);
    for k in 0..take {
        v.push(1 + ((2 * k + 1) as u64 * interior as u64 / (2 * take as u64)) as u32);
    }
    v.sort_unstable();
    v.dedup();
    v
}

// ── statistics ───────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
struct Series {
    /// encode times of every (image, repetition), ms
    times: Vec<f64>,
    /// output size per image (first repetition), bytes
    sizes: Vec<usize>,
    /// per repetition: sum of times and image count (for the spread)
    rep_sum: Vec<f64>,
    rep_n: Vec<usize>,
    lossless_ok: usize,
    lossless_bad: usize,
    bad_cases: Vec<String>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Clone, Copy, Default)]
struct Stats {
    median: f64,
    p95: f64,
    max: f64,
    mean: f64,
    size_mean: f64,
    size_max: f64,
    spread_pct: f64,
}

fn stats(s: &Series) -> Stats {
    let mut t = s.times.clone();
    t.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mean = if t.is_empty() {
        0.0
    } else {
        t.iter().sum::<f64>() / t.len() as f64
    };
    let size_mean = if s.sizes.is_empty() {
        0.0
    } else {
        s.sizes.iter().sum::<usize>() as f64 / s.sizes.len() as f64
    };
    let reps: Vec<f64> = s
        .rep_sum
        .iter()
        .zip(&s.rep_n)
        .filter(|(_, n)| **n > 0)
        .map(|(sum, n)| sum / *n as f64)
        .collect();
    let spread = if reps.len() > 1 {
        let lo = reps.iter().cloned().fold(f64::MAX, f64::min);
        let hi = reps.iter().cloned().fold(0.0, f64::max);
        if lo > 0.0 {
            (hi - lo) / lo * 100.0
        } else {
            0.0
        }
    } else {
        0.0
    };
    Stats {
        median: percentile(&t, 0.5),
        p95: percentile(&t, 0.95),
        max: t.last().copied().unwrap_or(0.0),
        mean,
        size_mean,
        size_max: s.sizes.iter().copied().max().unwrap_or(0) as f64,
        spread_pct: spread,
    }
}

/// The adoption rule of the handoff, **as written**. `a` = the current setting's stats per scale, `c` = the candidate's.
/// Returns (passes, the lines that say why or why not).
fn rule(a: &[Stats; 3], c: &[Stats; 3], all_lossless: bool) -> (bool, Vec<String>) {
    let mut why = Vec::new();
    let mut ok = true;
    if !all_lossless {
        ok = false;
        why.push("not lossless on every image".to_string());
    }
    let net = |i: usize| -> f64 {
        let saved = a[i].mean - c[i].mean;
        let extra_mb = (c[i].size_mean - a[i].size_mean) / 1_048_576.0;
        saved - extra_mb * TRANSFER_MS_PER_MB
    };
    let g5 = net(2);
    if g5 < REQUIRED_GAIN_5_MS {
        ok = false;
        why.push(format!(
            "scale 5.0 net gain {g5:.1} ms < {REQUIRED_GAIN_5_MS} ms"
        ));
    }
    for i in 0..2 {
        let g = net(i);
        let floor = -ALLOWED_LOSS_FRACTION * TILE_MEAN_MS[i];
        if g < floor {
            ok = false;
            why.push(format!(
                "scale {} net {g:.2} ms < allowed {floor:.2} ms",
                SCALES[i]
            ));
        }
    }
    if c[2].p95 > a[2].p95 {
        ok = false;
        why.push(format!(
            "scale 5.0 p95 {:.1} ms > current {:.1} ms",
            c[2].p95, a[2].p95
        ));
    }
    (ok, why)
}

// ── the run ──────────────────────────────────────────────────────────────────────────────────

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg")
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|_| "n/a".into())
}

struct Args {
    files: Vec<PathBuf>,
    reps: usize,
    limit_pages: Option<usize>,
    /// `--skip-grid`: do not run stage 1; take (d) from `--d-time` / `--d-size` (the names as stage 1 printed them, comma separated).
    skip_grid: bool,
    d_time: Vec<String>,
    d_size: Vec<String>,
    /// `--only A,B`: no stage 1; the final series has (a) and these candidates only (names as printed, e.g.
    /// `b: L2 + Adaptive`).
    only: Vec<String>,
}

fn parse_args() -> Args {
    let mut files = Vec::new();
    let mut reps = 3;
    let mut limit = None;
    let (mut skip_grid, mut d_time, mut d_size) = (false, Vec::new(), Vec::new());
    let mut only: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => {
                let d = PathBuf::from(it.next().expect("--dir PATH"));
                let mut found: Vec<PathBuf> = std::fs::read_dir(&d)
                    .expect("readable --dir")
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "pdf"))
                    .collect();
                found.sort();
                files.extend(found);
            }
            "--file" => files.push(PathBuf::from(it.next().expect("--file PATH"))),
            "--reps" => reps = it.next().and_then(|v| v.parse().ok()).expect("--reps N"),
            "--limit-pages" => limit = it.next().and_then(|v| v.parse().ok()),
            "--only" => {
                only = it
                    .next()
                    .expect("--only A,B")
                    .split(',')
                    .map(str::to_string)
                    .collect()
            }
            "--skip-grid" => skip_grid = true,
            "--d-time" => {
                d_time = it
                    .next()
                    .expect("--d-time A,B,C")
                    .split(',')
                    .map(str::to_string)
                    .collect()
            }
            "--d-size" => {
                d_size = it
                    .next()
                    .expect("--d-size A,B,C")
                    .split(',')
                    .map(str::to_string)
                    .collect()
            }
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    if files.is_empty() {
        eprintln!(
            "usage: png_settings --dir DIR | --file PATH ... [--reps N] [--limit-pages N] [--skip-grid --d-time A,B,C --d-size A,B,C | --only NAME,NAME]"
        );
        std::process::exit(2);
    }
    Args {
        files,
        reps,
        limit_pages: limit,
        skip_grid,
        d_time,
        d_size,
        only,
    }
}

fn pdfium_dir() -> PathBuf {
    std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/.pdfium"))
}

/// One rendered page: raw RGBA exactly as the engine makes it.
fn render(page: &PdfPage<'_>, scale: f32) -> (Vec<u8>, u32, u32) {
    let width_points = page.width().value;
    let target_w = ((width_points * scale).round() as i32).clamp(1, MAX_PIXEL_EDGE);
    let config = PdfRenderConfig::new()
        .set_target_width(target_w)
        .set_maximum_height(MAX_PIXEL_EDGE);
    let bitmap = page.render_with_config(&config).expect("render");
    (
        bitmap.as_rgba_bytes(),
        bitmap.width() as u32,
        bitmap.height() as u32,
    )
}

/// Run `cands` over every sampled page at every scale. `reps` repetitions per image (interleaved: for each image all
/// candidates, rotated by repetition, so a load spike does not hit one candidate only). Returns `[scale][candidate]`.
fn series(
    pdfium: &Pdfium,
    files: &[PathBuf],
    cands: &[Candidate],
    reps: usize,
    limit_pages: Option<usize>,
    label: &str,
) -> (Vec<Vec<Series>>, [usize; 3]) {
    let mut out: Vec<Vec<Series>> = (0..3)
        .map(|_| {
            (0..cands.len())
                .map(|_| Series {
                    rep_sum: vec![0.0; reps],
                    rep_n: vec![0; reps],
                    ..Series::default()
                })
                .collect()
        })
        .collect();
    let mut images = [0usize; 3];
    for (di, path) in files.iter().enumerate() {
        println!("LOAD {label} doc {} start: {}", di + 1, load());
        let doc = pdfium.load_pdf_from_file(path, None).expect("open");
        let pages = doc.pages();
        let mut sample = sample_pages(pages.len() as u32);
        if let Some(l) = limit_pages {
            sample.truncate(l);
        }
        for &p in &sample {
            let page = pages.get(p as i32).expect("page");
            for (si, &scale) in SCALES.iter().enumerate() {
                let (rgba, w, h) = render(&page, scale);
                images[si] += 1;
                for rep in 0..reps {
                    for k in 0..cands.len() {
                        let ci = (k + rep) % cands.len();
                        let t0 = Instant::now();
                        let bytes = encode(cands[ci].setting, &rgba, w, h);
                        let ms = t0.elapsed().as_secs_f64() * 1000.0;
                        let s = &mut out[si][ci];
                        s.times.push(ms);
                        s.rep_sum[rep] += ms;
                        s.rep_n[rep] += 1;
                        if rep == 0 {
                            s.sizes.push(bytes.len());
                            if lossless(&bytes, &rgba, w, h) {
                                s.lossless_ok += 1;
                            } else {
                                s.lossless_bad += 1;
                                s.bad_cases.push(format!(
                                    "doc {} page {} scale {} ({}x{})",
                                    di + 1,
                                    p + 1,
                                    scale,
                                    w,
                                    h
                                ));
                            }
                        }
                    }
                }
            }
        }
        println!(
            "LOAD {label} doc {} end: {} pages sampled {}",
            di + 1,
            load(),
            sample.len()
        );
    }
    (out, images)
}

fn main() {
    let args = parse_args();
    let (pdfium, _) = pdf_engine::loader::bind_from_dir(&pdfium_dir()).expect("PDFium bind failed");
    println!(
        "MACHINE nproc={} profile={} reps={} load={}",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        if cfg!(debug_assertions) {
            "DEBUG (numbers not valid)"
        } else {
            "release"
        },
        args.reps,
        load()
    );
    println!(
        "INPUT documents={} sample=first,last,up to {OTHER_PAGES} spread evenly; scales {SCALES:?}",
        args.files.len()
    );

    // Stage 1: the grid, one repetition, selects (d).
    let grid = grid_candidates();
    let (best_time, best_size): (Vec<usize>, Vec<usize>) = if args.skip_grid
        || !args.only.is_empty()
    {
        let find = |names: &[String]| -> Vec<usize> {
            names
                .iter()
                .map(|n| {
                    grid.iter()
                        .position(|c| &c.name == n)
                        .unwrap_or_else(|| panic!("no grid candidate named {n}"))
                })
                .collect()
        };
        println!("STAGE 1 skipped (--skip-grid / --only): (d) taken from the command line");
        (find(&args.d_time), find(&args.d_size))
    } else {
        println!(
            "STAGE 1 grid: {} candidates (compression x filter), 1 repetition",
            grid.len()
        );
        let (g, g_images) = series(&pdfium, &args.files, &grid, 1, args.limit_pages, "grid");
        println!(
            "IMAGES per scale {g_images:?}; encodes per candidate per scale = images (1 repetition)"
        );
        let mut ranked: Vec<(usize, Stats, bool)> = (0..grid.len())
            .map(|i| {
                let all_ok = g.iter().all(|sc| sc[i].lossless_bad == 0);
                (i, stats(&g[2][i]), all_ok)
            })
            .filter(|(_, _, ok)| *ok)
            .collect();
        for (i, c) in grid.iter().enumerate() {
            let bad: usize = g.iter().map(|sc| sc[i].lossless_bad).sum();
            if bad > 0 {
                println!(
                    "DROPPED {} : {bad} lossy encodes: {:?}",
                    c.name,
                    g.iter()
                        .flat_map(|sc| sc[i].bad_cases.clone())
                        .take(3)
                        .collect::<Vec<_>>()
                );
            }
        }
        ranked.sort_by(|a, b| a.1.mean.partial_cmp(&b.1.mean).unwrap());
        let best_time: Vec<usize> = ranked.iter().take(3).map(|r| r.0).collect();
        ranked.sort_by(|a, b| a.1.size_mean.partial_cmp(&b.1.size_mean).unwrap());
        let best_size: Vec<usize> = ranked.iter().take(3).map(|r| r.0).collect();
        println!(
            "GRID best 3 by encode time at 5.0: {:?}",
            best_time
                .iter()
                .map(|&i| grid[i].name.clone())
                .collect::<Vec<_>>()
        );
        println!(
            "GRID best 3 by size at 5.0: {:?}",
            best_size
                .iter()
                .map(|&i| grid[i].name.clone())
                .collect::<Vec<_>>()
        );
        println!("LOAD after stage 1: {}", load());
        print_table("STAGE 1 GRID (1 repetition)", &grid, &g, g_images, None);
        (best_time, best_size)
    };

    // Stage 2: the final series.
    let mut finals = base_candidates();
    for &i in best_time.iter().chain(best_size.iter()) {
        let mut c = grid[i].clone();
        if !finals
            .iter()
            .any(|f| f.name.trim_start_matches("d: ") == c.name.trim_start_matches("d: "))
        {
            c.name = format!(
                "{} ({})",
                c.name,
                if best_time.contains(&i) {
                    "best time"
                } else {
                    "best size"
                }
            );
            finals.push(c);
        }
    }
    if !args.only.is_empty() {
        let all: Vec<Candidate> = base_candidates()
            .into_iter()
            .chain(grid_candidates())
            .collect();
        finals = vec![finals[0].clone()];
        for n in &args.only {
            let c = all
                .iter()
                .find(|c| &c.name == n)
                .unwrap_or_else(|| panic!("no candidate named {n}"));
            if !finals.iter().any(|f| f.name == c.name) {
                finals.push(c.clone());
            }
        }
    }
    println!(
        "STAGE 2 final: {} candidates, {} repetitions",
        finals.len(),
        args.reps
    );
    let (f, f_images) = series(
        &pdfium,
        &args.files,
        &finals,
        args.reps,
        args.limit_pages,
        "final",
    );
    println!("LOAD after stage 2: {}", load());
    print_table("STAGE 2 FINAL", &finals, &f, f_images, Some(args.reps));
    verdict(&finals, &f, args.reps);
}

fn fmt_row(name: &str, s: &Stats, a: &Stats, ok: usize, bad: usize) -> String {
    format!(
        "{name:<34} enc ms median {:>8.2} p95 {:>8.2} max {:>8.2} mean {:>8.2} | size KB mean {:>9.1} max {:>9.1} | vs (a): time x{:.3} size x{:.3} | spread {:>5.1} % | lossless {ok}/{}",
        s.median,
        s.p95,
        s.max,
        s.mean,
        s.size_mean / 1024.0,
        s.size_max / 1024.0,
        if a.mean > 0.0 { s.mean / a.mean } else { 0.0 },
        if a.size_mean > 0.0 {
            s.size_mean / a.size_mean
        } else {
            0.0
        },
        s.spread_pct,
        ok + bad
    )
}

fn print_table(
    title: &str,
    cands: &[Candidate],
    res: &[Vec<Series>],
    images: [usize; 3],
    _reps: Option<usize>,
) {
    println!("\n== {title} ==");
    // the current setting is the reference; in the grid (which has no (a)) the reference is L6 + Adaptive
    let ref_idx = cands
        .iter()
        .position(|c| matches!(c.setting, Setting::Current))
        .or_else(|| {
            cands
                .iter()
                .position(|c| c.name == format!("d: L{CURRENT_LEVEL} + Adaptive"))
        })
        .unwrap_or(0);
    for (si, scale) in SCALES.iter().enumerate() {
        println!("-- scale {scale}: {} images --", images[si]);
        let a = stats(&res[si][ref_idx]);
        for (ci, c) in cands.iter().enumerate() {
            let s = stats(&res[si][ci]);
            println!(
                "{}",
                fmt_row(
                    &c.name,
                    &s,
                    &a,
                    res[si][ci].lossless_ok,
                    res[si][ci].lossless_bad
                )
            );
        }
    }
}

fn verdict(cands: &[Candidate], res: &[Vec<Series>], reps: usize) {
    println!("\n== THE RULE, AS WRITTEN (handoff): which candidates are adoptable ==");
    let a_idx = cands
        .iter()
        .position(|c| matches!(c.setting, Setting::Current))
        .unwrap();
    let a: [Stats; 3] = std::array::from_fn(|i| stats(&res[i][a_idx]));
    let mut passing = 0;
    for (ci, c) in cands.iter().enumerate() {
        if ci == a_idx {
            continue;
        }
        let s: [Stats; 3] = std::array::from_fn(|i| stats(&res[i][ci]));
        let all_ok = res.iter().all(|sc| sc[ci].lossless_bad == 0);
        let (ok, why) = rule(&a, &s, all_ok);
        if ok {
            passing += 1;
        }
        println!(
            "{} : {}{}",
            c.name,
            if ok { "PASSES" } else { "fails" },
            if ok {
                String::new()
            } else {
                format!(" ({})", why.join("; "))
            }
        );
    }
    println!("PASSING candidates: {passing}; repetitions {reps}");
    let total: usize = res
        .iter()
        .map(|sc| {
            sc.iter()
                .map(|s| s.lossless_ok + s.lossless_bad)
                .sum::<usize>()
        })
        .sum();
    let bad: usize = res
        .iter()
        .map(|sc| sc.iter().map(|s| s.lossless_bad).sum::<usize>())
        .sum();
    println!(
        "LOSSLESS: {} checked, {bad} differences (a check is made on the first repetition of every candidate and image)",
        total
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small synthetic set: gradient, flat colour, noise, text-like (black strokes on white), one pixel, one row.
    fn images() -> Vec<(String, Vec<u8>, u32, u32)> {
        let mut v = Vec::new();
        let (w, h) = (67u32, 41u32);
        let mut gradient = Vec::new();
        for y in 0..h {
            for x in 0..w {
                gradient.extend([
                    (x * 255 / w) as u8,
                    (y * 255 / h) as u8,
                    ((x + y) * 255 / (w + h)) as u8,
                    255,
                ]);
            }
        }
        v.push(("gradient".to_string(), gradient, w, h));
        v.push((
            "flat".to_string(),
            [200u8, 30, 90, 255].repeat((w * h) as usize),
            w,
            h,
        ));
        let mut seed = 0x1234_5678u32;
        let mut noise = Vec::new();
        for _ in 0..(w * h * 4) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            noise.push((seed >> 24) as u8);
        }
        v.push(("noise".to_string(), noise, w, h));
        let mut text = [255u8, 255, 255, 255].repeat((w * h) as usize);
        for y in (4..h - 4).step_by(6) {
            for x in 3..w - 3 {
                if (x / 3 + y) % 4 != 0 {
                    let i = ((y * w + x) * 4) as usize;
                    text[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
        v.push(("text-like".to_string(), text, w, h));
        v.push(("one pixel".to_string(), vec![1, 2, 3, 4], 1, 1));
        v.push(("one row".to_string(), (0..64u8).collect(), 16, 1));
        v
    }

    fn every_setting() -> Vec<Candidate> {
        let mut v = base_candidates();
        v.extend(grid_candidates());
        v
    }

    #[test]
    fn every_candidate_is_lossless_on_the_synthetic_set() {
        for (name, rgba, w, h) in images() {
            for c in every_setting() {
                let bytes = encode(c.setting, &rgba, w, h);
                assert!(lossless(&bytes, &rgba, w, h), "{} on {name}", c.name);
            }
        }
    }

    #[test]
    fn the_check_catches_a_difference() {
        let (_, rgba, w, h) = images().remove(0);
        let mut bytes = encode(Setting::Current, &rgba, w, h);
        assert!(lossless(&bytes, &rgba, w, h));
        let mut other = rgba.clone();
        other[10] ^= 1;
        assert!(
            !lossless(&bytes, &other, w, h),
            "one changed value must be seen"
        );
        let n = bytes.len();
        bytes.truncate(n / 2);
        assert!(
            !lossless(&bytes, &rgba, w, h),
            "a truncated file is not lossless"
        );
    }

    #[test]
    fn candidate_a_is_the_setting_before_2_3_0() {
        // The setting before 2.3.0 made no set_* call; candidate (a) makes none either, and the preset it maps to
        // (Balanced = level 6 + adaptive) gives the same bytes.
        let (_, rgba, w, h) = images().remove(0);
        let current = encode(Setting::Current, &rgba, w, h);
        let balanced = encode(Setting::Preset(Compression::Balanced), &rgba, w, h);
        assert_eq!(current, balanced);
        let level6 = encode(
            Setting::Deflate(
                DeflateCompression::Level(CURRENT_LEVEL),
                Some(Filter::Adaptive),
            ),
            &rgba,
            w,
            h,
        );
        assert_eq!(current, level6);
    }

    /// The program's `encode_png` and the harness candidate "b: L2 + Adaptive" make the same bytes, so the measured
    /// numbers are the program's (2.3.0 E2 part 2).
    #[test]
    fn the_program_uses_the_measured_candidate_b_l2_adaptive() {
        let candidate = base_candidates()
            .into_iter()
            .find(|c| c.name == "b: L2 + Adaptive")
            .expect("the candidate exists");
        let explicit = Setting::Deflate(DeflateCompression::Level(2), Some(Filter::Adaptive));
        for (name, rgba, w, h) in images() {
            let program = pdf_engine::render::encode_png(&rgba, w, h).expect("encode");
            assert_eq!(program, encode(candidate.setting, &rgba, w, h), "{name}");
            assert_eq!(
                program,
                encode(explicit, &rgba, w, h),
                "{name} (explicit filter)"
            );
        }
    }

    #[test]
    fn the_sample_is_the_one_of_s5() {
        assert!(sample_pages(0).is_empty());
        assert_eq!(sample_pages(1), vec![0]);
        assert_eq!(sample_pages(42), (0..42).collect::<Vec<_>>());
        let s = sample_pages(1000);
        assert_eq!(s.len(), 42);
        assert_eq!((s[0], *s.last().unwrap()), (0, 999));
    }

    #[test]
    fn the_rule_is_applied_as_written() {
        let st = |mean: f64, p95: f64, size: f64| Stats {
            mean,
            p95,
            size_mean: size,
            ..Stats::default()
        };
        let a = [
            st(1.0, 2.0, 1e5),
            st(10.0, 20.0, 1e6),
            st(125.0, 300.0, 7e5),
        ];
        // saves 40 ms at 5.0 with the same size, and is not worse elsewhere: passes
        let good = [st(1.0, 2.0, 1e5), st(10.0, 20.0, 1e6), st(85.0, 250.0, 7e5)];
        assert!(rule(&a, &good, true).0);
        // not lossless: never
        assert!(!rule(&a, &good, false).0);
        // saves 40 ms but 10 MB larger: the transfer cost eats it
        let big = [
            st(1.0, 2.0, 1e5),
            st(10.0, 20.0, 1e6),
            st(85.0, 250.0, 7e5 + 10.0 * 1_048_576.0),
        ];
        assert!(!rule(&a, &big, true).0);
        // 36 ms saved: below the 37 ms bar
        let little = [st(1.0, 2.0, 1e5), st(10.0, 20.0, 1e6), st(89.0, 250.0, 7e5)];
        assert!(!rule(&a, &little, true).0);
        // p95 worse
        let tail = [st(1.0, 2.0, 1e5), st(10.0, 20.0, 1e6), st(85.0, 301.0, 7e5)];
        assert!(!rule(&a, &tail, true).0);
        // 1.0 scale loses more than 10 % of 19.2 ms (1.92 ms)
        let slow1 = [st(1.0, 2.0, 1e5), st(12.0, 20.0, 1e6), st(85.0, 250.0, 7e5)];
        assert!(!rule(&a, &slow1, true).0);
    }
}
