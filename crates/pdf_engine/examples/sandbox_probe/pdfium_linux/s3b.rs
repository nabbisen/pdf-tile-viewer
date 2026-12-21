//! RFC 051 spike S3b (Linux): the font allowance (A7), a pre-warmed child (P1w) and an allow-list seccomp filter on a
//! broad corpus. Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s3b-linux-allowlist-fonts.md`. A probe, not shipped;
//! **measure only**. Everything here is a part of the S3 probe (`../pdfium_linux.rs`); its S1/S3 tables are untouched.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --q4 [--mark]                      # fonts: A0 / A7 / P1w
//! sandbox_probe --pdfium-probe --world BASE --q5 [--calls LIST|const] [--configs A0,A7,P1w] [--quick] [--mark]
//! sandbox_probe --pdfium-probe --world BASE --q5-ablate --calls LIST|const [--configs ..] [--quick]
//! sandbox_probe --pdfium-probe --world BASE --q5-cost --calls LIST|const
//! ```
//! Without `--calls` the corpus runs under the S1 deny list (to be traced with `strace -f`, see `--strace-summary`);
//! with `--calls` the seccomp filter of the child is an allow list (everything else answers EPERM).

use super::*;
use std::collections::{BTreeMap, HashMap};

/// Expectations of S3b, written before the first run; the words never change.
pub const EXPECTATIONS_S3B: &[&str] = &[
    "Y1 A7 (read-only on the four folders PDFium looks in) gives pixels equal to P0's for every document, `ne-libserif` and `ne-cjk` included (on the runner `ne-cjk` says nothing: no CJK font there).",
    "Y2 an unrestricted PDFium touches no font location besides the four it lists (no home or user font folder, no other X11 font folder), as S3's strace showed.",
    "Y3 P1w (start-up work done on an in-memory document, then P1 with the allowance nothing): pixels equal P0's for the documents that need no system font file (`plain`, `embedded`, the Arial/Georgia/DejaVu documents, the fixture); NOT equal for `ne-libserif` and `ne-cjk`: the scan at the first open only lists the folders and reads the face names, a font file is opened again when a glyph needs it, and that open is refused after the restriction (EACCES); PDFium then falls back silently, the same picture as with nothing allowed. If PDFium kept every file open or in memory the pixels would equal P0's and I would be wrong.",
    "Y4 comparison: nothing (A0) differs for two documents (as S3); A7 differs for none; P1w differs for the same two as A0.",
    "Y5 the whole corpus (synthetic documents, the repository fixtures, the image document of the owner's corpus where it exists) gives, under the deny list with A7, results equal to P0's for every operation (render at three scales, text layer, links, outline, search) and every error path (not a PDF, no password, wrong password, truncated JPEG): same pixels, same text/outline/link data, same error text.",
    "Y6 the allow list derived from the whole life of the child (after the restrictions) holds 12 to 25 distinct calls: the 12 of S3 plus a few from the other paths (for A7 the font scan: close, fstat or newfstatat, getdents64, stat); `exit_group` is on it; two to four iterations until the corpus runs equal.",
    "Y7 removing a call from the list: memory (mmap, munmap, brk), read, write, lseek, openat and the channel calls (recvfrom, sendto) end in a crash, a hang or an error answer; at least one call has no visible effect on the corpus when refused (PDFium or libc carry on).",
    "Y8 the two machines' lists differ by 0 to 3 calls (libc or kernel differences, e.g. a file-status call, rseq, getrandom); a list derived on one machine runs the corpus equal on the other, or fails only through the differing calls.",
    "Y9 S1's rows under nnp + Landlock + the allow list (column R1al): every F row stays D as in R1 (R1 already denies them all); the A rows 'start two new threads' and 'futex wake' become D because PDFium needs neither; the T and L rows are artefacts of a harness that needs calls the list lacks; nothing R1 denied is allowed.",
    "Y10 cost: applying the allow list takes under 0.2 ms, the same order as the deny list; render and search series equal within noise.",
    "Y11 PDFium starts no thread at load, open, render, search, text layer, outline or links.",
];

const FONT_FOLDERS: [&str; 4] = [
    "/usr/share/fonts",
    "/usr/share/X11/fonts/Type1",
    "/usr/share/X11/fonts/TTF",
    "/usr/local/share/fonts",
];

/// A tiny in-memory synthetic document, opened and rendered once: PDFium does its start-up work (the font scan).
pub fn prewarm(pdfium: &Pdfium) -> String {
    let bytes = docs::plain(1);
    match pdfium.load_pdf_from_byte_slice(&bytes, None) {
        Ok(d) => match render_core(&d, 0, 100) {
            Ok((w, h, _, _)) => format!("ok (in-memory document, one page rendered {w}x{h})"),
            Err(e) => format!("render failed: {e}"),
        },
        Err(e) => format!("open failed: {e}"),
    }
}

// ------------------------------------------------------------------------------------------------
// Child side: digests (one line of text per answer)
// ------------------------------------------------------------------------------------------------

fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let (words, rest) = b.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(23);
    }
    for &x in rest {
        h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

struct Hasher(u64);

impl Hasher {
    fn new() -> Hasher {
        Hasher(0xcbf2_9ce4_8422_2325)
    }
    fn feed(&mut self, s: &str) {
        self.0 = (self.0 ^ hash_bytes(s.as_bytes()))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(17);
    }
}

fn text_digest(doc: &Doc<'_>, page: u32) -> Result<String, String> {
    let p = doc.pages().get(page as i32).map_err(|e| e.to_string())?;
    let text = p.text().map_err(|e| e.to_string())?;
    let mut h = Hasher::new();
    let (mut n, mut chars) = (0usize, 0usize);
    for seg in text.segments().iter() {
        let s = seg.text();
        let b = seg.bounds();
        n += 1;
        chars += s.chars().count();
        h.feed(&s);
        h.feed(&format!(
            "{:.2},{:.2},{:.2},{:.2}",
            b.left().value,
            b.bottom().value,
            b.right().value,
            b.top().value
        ));
    }
    Ok(format!("segments={n} chars={chars} hash={:016x}", h.0))
}

fn action_text(action: Option<PdfAction<'_>>, dest: Option<PdfDestination<'_>>, h: &mut Hasher) {
    let dest_text = |d: PdfDestination<'_>| match d.page_index() {
        Ok(i) => format!("page {i}"),
        Err(_) => "invalid destination".to_string(),
    };
    let t = match action {
        Some(PdfAction::Uri(a)) => format!("uri {}", a.uri().unwrap_or_default()),
        Some(PdfAction::LocalDestination(a)) => match a.destination() {
            Ok(d) => dest_text(d),
            Err(_) => "invalid destination".to_string(),
        },
        Some(PdfAction::RemoteDestination(_)) => "remote".to_string(),
        Some(PdfAction::EmbeddedDestination(_)) => "embedded".to_string(),
        Some(PdfAction::Launch(_)) => "launch".to_string(),
        Some(PdfAction::Unsupported(_)) => "unsupported".to_string(),
        None => dest.map_or("none".to_string(), dest_text),
    };
    h.feed(&t);
}

fn links_digest(doc: &Doc<'_>, page: u32) -> Result<String, String> {
    let p = doc.pages().get(page as i32).map_err(|e| e.to_string())?;
    let mut h = Hasher::new();
    let mut n = 0usize;
    for link in p.links().iter() {
        n += 1;
        if let Ok(r) = link.rect() {
            h.feed(&format!(
                "{:.2},{:.2},{:.2},{:.2}",
                r.left().value,
                r.bottom().value,
                r.right().value,
                r.top().value
            ));
        }
        action_text(link.action(), link.destination(), &mut h);
    }
    Ok(format!("links={n} hash={:016x}", h.0))
}

fn outline_node(b: &PdfBookmark<'_>, depth: usize, n: &mut usize, h: &mut Hasher) {
    if depth > 16 || *n >= 5000 {
        return;
    }
    *n += 1;
    h.feed(&format!("{depth}:{}", b.title().unwrap_or_default()));
    action_text(b.action(), b.destination(), h);
    for c in b.iter_direct_children() {
        outline_node(&c, depth + 1, n, h);
    }
}

fn outline_digest(doc: &Doc<'_>) -> Result<String, String> {
    let mut h = Hasher::new();
    let mut n = 0usize;
    let mut current = doc.bookmarks().root();
    while let Some(b) = current {
        let next = b.next_sibling();
        outline_node(&b, 1, &mut n, &mut h);
        current = next;
    }
    Ok(format!("nodes={n} hash={:016x}", h.0))
}

fn render_digest(doc: &Doc<'_>, page: u32, bucket: u16) -> Result<String, String> {
    let (w, h, rgba, _) = render_core(doc, page, bucket)?;
    Ok(format!("{w}x{h} hash={:016x}", hash_bytes(&rgba)))
}

/// Requests 7..=10 of the child: render digest, text layer, outline, links; the answer is one line of text.
pub fn child_request(tag: u8, rd: &mut Rd<'_>, doc: Option<&Doc<'_>>, w: &mut UnixStream) {
    let answer = (|| -> Result<String, String> {
        let d = doc.ok_or("no document open")?;
        match tag {
            7 => {
                let (Some(page), Some(bucket)) = (rd.u32(), rd.u16()) else {
                    return Err("bad request".into());
                };
                render_digest(d, page, bucket)
            }
            8 => text_digest(d, rd.u32().ok_or("bad request")?),
            9 => outline_digest(d),
            10 => links_digest(d, rd.u32().ok_or("bad request")?),
            _ => Err("unknown request".into()),
        }
    })();
    let _ = match answer {
        Ok(t) => write_frame2(w, &[A_TEXT], t.as_bytes()),
        Err(e) => {
            let mut h = vec![A_ERR];
            h.extend_from_slice(clean(&e).as_bytes());
            write_frame2(w, &h, &[])
        }
    };
}

// ------------------------------------------------------------------------------------------------
// Parent side: the corpus and its walk
// ------------------------------------------------------------------------------------------------

/// The password of the repository fixture `password-protected.pdf` (a documented test value, see
/// `crates/pdf_engine/tests/fixtures/generate_fixtures.py`); it is never printed or logged.
const FIXTURE_PASSWORD: &str = "pdf-tile-viewer-test";

pub struct CorpusDoc {
    name: String,
    path: PathBuf,
    password: Option<&'static str>,
}

fn corpus(w: &World, quick: bool) -> (Vec<CorpusDoc>, Vec<String>) {
    let mut v = Vec::new();
    let mut notes = Vec::new();
    for (n, p) in &w.docs {
        if n == "text-1000" {
            continue;
        }
        v.push(CorpusDoc {
            name: n.clone(),
            path: p.clone(),
            password: None,
        });
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut fx: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "pdf"))
                .collect()
        })
        .unwrap_or_default();
    fx.sort();
    for p in fx {
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem == "multi-page-search" || (quick && stem == "fifty-pages-benchmark") {
            continue; // the first is `fixture-search` already
        }
        v.push(CorpusDoc {
            name: format!("fx-{stem}"),
            password: (stem == "password-protected").then_some(FIXTURE_PASSWORD),
            path: p,
        });
    }
    let wp0 = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.git-exclude/fixtures/corpus/wp0/image-100.pdf");
    if quick {
        notes.push("quick: the image document and the 50-page fixture are left out".to_string());
    } else if wp0.is_file() {
        v.push(CorpusDoc {
            name: "wp0-image-100".into(),
            path: wp0,
            password: None,
        });
    } else {
        notes.push(
            "the image document of the owner's corpus (.git-exclude/fixtures/corpus/wp0/image-100.pdf) does not exist on this machine"
                .to_string(),
        );
    }
    (v, notes)
}

fn channel_dead(v: &str) -> bool {
    v.starts_with("ERR channel") || v.starts_with("ERR send")
}

/// Every operation of the app on one document, one child; each answer is a short line.
fn walk(cp: &mut ChildProc, d: &CorpusDoc, quick: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    macro_rules! put {
        ($k:expr, $v:expr) => {{
            let k: String = $k;
            let v: Result<String, String> = $v;
            let v = match v {
                Ok(s) => s,
                Err(e) => format!("ERR {e}"),
            };
            let dead = channel_dead(&v);
            out.push((k, v));
            if dead {
                return out;
            }
        }};
    }
    if d.password.is_some() {
        put!(
            "open without the password".into(),
            cp.open().map(|(_, s)| format!("opened, {} pages", s.len()))
        );
        put!(
            "open with a wrong password".into(),
            cp.open_pw(Some("this-is-not-the-password"))
                .map(|(_, s)| format!("opened, {} pages", s.len()))
        );
    }
    let sizes = match cp.open_pw(d.password) {
        Ok((_, s)) => {
            let mut h = Hasher::new();
            for (a, b) in &s {
                h.feed(&format!("{a:.2}x{b:.2}"));
            }
            put!(
                "open".into(),
                Ok(format!("{} pages, sizes hash={:016x}", s.len(), h.0))
            );
            s
        }
        Err(e) => {
            put!("open".into(), Err(e));
            return out;
        }
    };
    let mut pages: Vec<u32> = pick_pages(sizes.len()).to_vec();
    pages.dedup();
    for &pg in &pages {
        let scales: &[(f32, u16)] = if quick { &SCALES[..2] } else { &SCALES };
        for &(s, bucket) in scales {
            let mut q = vec![7u8];
            q.extend_from_slice(&pg.to_le_bytes());
            q.extend_from_slice(&bucket.to_le_bytes());
            put!(format!("render p{} @{s}", pg + 1), cp.ask_text(&q));
        }
        let mut q = vec![8u8];
        q.extend_from_slice(&pg.to_le_bytes());
        put!(format!("text layer p{}", pg + 1), cp.ask_text(&q));
        let mut q = vec![10u8];
        q.extend_from_slice(&pg.to_le_bytes());
        put!(format!("links p{}", pg + 1), cp.ask_text(&q));
    }
    put!("outline".into(), cp.ask_text(&[9u8]));
    for q in ["alpha", "tile", "Page"] {
        put!(
            format!("search \"{q}\""),
            cp.search(q).map(|(_, t, p)| format!(
                "{t} matches on {} pages {:?}",
                p.len(),
                &p[..p.len().min(8)]
            ))
        );
    }
    put!(
        "close".into(),
        cp.ask(&[Q_CLOSE], &mut Vec::new())
            .map(|r| matches!(r, Reply::Ack).to_string())
    );
    out
}

struct Config {
    name: &'static str,
    run: &'static str,
    allow: Vec<PathBuf>,
    what: String,
}

fn configs(names: &str) -> Vec<Config> {
    let fonts: Vec<PathBuf> = FONT_FOLDERS
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect();
    let all = vec![
        Config {
            name: "A0",
            run: "P1",
            allow: vec![],
            what: "P1, allowance nothing (only the handed descriptor)".into(),
        },
        Config {
            name: "A7",
            run: "P1",
            what: format!(
                "P1, read-only on the font folders that exist: {}",
                fonts
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            allow: fonts,
        },
        Config {
            name: "P1w",
            run: "P1w",
            allow: vec![],
            what: "P1w, pre-warmed on an in-memory document, then P1 with the allowance nothing"
                .into(),
        },
    ];
    all.into_iter()
        .filter(|c| names.split(',').any(|n| n == c.name))
        .collect()
}

type Walked = Vec<(String, String)>;

fn reference(
    w: &World,
    d: &CorpusDoc,
    quick: bool,
    cache: &mut HashMap<String, Walked>,
) -> Result<Walked, String> {
    if let Some(r) = cache.get(&d.name) {
        return Ok(r.clone());
    }
    let (mut cp, _) = ChildProc::start(w, "P0", &d.path, &[], false)?;
    let r = walk(&mut cp, d, quick);
    cache.insert(d.name.clone(), r.clone());
    Ok(r)
}

struct WalkResult {
    equal: usize,
    total: usize,
    diffs: Vec<String>,
    start_error: Option<String>,
}

fn walk_run(
    w: &World,
    d: &CorpusDoc,
    cfg: &Config,
    quick: bool,
    mark: bool,
    cache: &mut HashMap<String, Walked>,
) -> WalkResult {
    let refr = match reference(w, d, quick, cache) {
        Ok(r) => r,
        Err(e) => {
            return WalkResult {
                equal: 0,
                total: 0,
                diffs: vec![],
                start_error: Some(format!("the P0 reference could not be made: {e}")),
            };
        }
    };
    let total = refr.len();
    let (mut cp, _) = match ChildProc::start(w, cfg.run, &d.path, &cfg.allow, mark) {
        Ok(x) => x,
        Err(e) => {
            return WalkResult {
                equal: 0,
                total,
                diffs: vec![],
                start_error: Some(e),
            };
        }
    };
    let got = walk(&mut cp, d, quick);
    let got: BTreeMap<&str, &str> = got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut equal = 0;
    let mut diffs = Vec::new();
    for (k, v) in &refr {
        match got.get(k.as_str()) {
            Some(g) if g == v => equal += 1,
            Some(g) => diffs.push(format!("{k}: P0 [{}] / run [{}]", short(v), short(g))),
            None => diffs.push(format!(
                "{k}: P0 [{}] / run [no answer: the walk ended earlier]",
                short(v)
            )),
        }
    }
    WalkResult {
        equal,
        total,
        diffs,
        start_error: None,
    }
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(90).collect();
    if s.chars().count() > 90 {
        format!("{t}...")
    } else {
        t
    }
}

/// Classify what a refusal did, from a walk result.
fn classify(r: &WalkResult) -> String {
    if let Some(e) = &r.start_error {
        return format!("START FAILED: {}", short(e));
    }
    if r.diffs.is_empty() {
        return "no effect on the corpus".into();
    }
    let dead = r
        .diffs
        .iter()
        .find(|d| d.contains("ERR channel") || d.contains("ERR send"));
    if let Some(d) = dead {
        let hang = d.contains("still running") || d.contains("temporarily unavailable");
        return format!(
            "{}: {}",
            if hang {
                "HANG (no answer before the timeout)"
            } else {
                "CRASH or EXIT"
            },
            short(d)
        );
    }
    let errs = r.diffs.iter().filter(|d| d.contains("run [ERR")).count();
    format!(
        "{} of {} answers differ ({} are error answers); first: {}",
        r.diffs.len(),
        r.total,
        errs,
        short(&r.diffs[0])
    )
}

fn set_calls(w: &World, args: &[String]) -> Option<Vec<String>> {
    let v = opt(args, "--calls");
    let names: Option<Vec<String>> = v.map(|s| {
        if s == "const" {
            PDFIUM_ALLOW_LIST.iter().map(|x| x.to_string()).collect()
        } else {
            s.split(',')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect()
        }
    });
    *w.calls.borrow_mut() = names.as_ref().map(|n| n.join(","));
    names
}

// ------------------------------------------------------------------------------------------------
// Q4: the fonts
// ------------------------------------------------------------------------------------------------

pub fn q4(w: &World, args: &[String]) {
    let mark = flag(args, "--mark");
    let dump: Option<PathBuf> = opt(args, "--dump").map(PathBuf::from);
    println!("\n== S3b expectations (written before the first run; the words never change) ==");
    for e in EXPECTATIONS_S3B {
        println!("{e}");
    }
    println!(
        "\n== Q4 fonts: A0 / A7 / P1w, pixels against P0 (first, middle, last page x scale 1.0 / 0.2 / 5.0) =="
    );
    let cfgs = configs("A0,A7,P1w");
    for c in &cfgs {
        println!("{}: {}", c.name, c.what);
    }
    let names = [
        "plain",
        "ne-arial",
        "ne-georgia",
        "ne-dejavu",
        "ne-dejavu-sp",
        "ne-libserif",
        "ne-cjk",
        "embedded",
        "fixture-search",
    ];
    let mut table: Vec<(String, Vec<String>)> = Vec::new();
    for name in names {
        let Some(doc) = w.doc(name) else {
            println!("{name}: skipped (not made on this machine)");
            continue;
        };
        let mut cells = Vec::new();
        for c in &cfgs {
            let queries: &[&str] = if name == "fixture-search" {
                &["tile", "mosaics"]
            } else {
                &["alpha", "Page 3 line"]
            };
            let cdump = dump.as_ref().map(|d| d.join(c.name));
            if let Some(d) = &cdump {
                let _ = fs::create_dir_all(d);
            }
            let r = compare(
                w,
                doc,
                c.run,
                &c.allow,
                &CmpOpts {
                    scales: &SCALES,
                    queries,
                    mark,
                    dump: cdump.as_deref(),
                },
            );
            let equal = r.cells.iter().filter(|(_, _, v)| v == "=").count();
            let search_ok = r.search.iter().all(|(_, v)| v.starts_with("equal"));
            println!(
                "-- {name:<13} {:<4} vs P0: pixels equal {equal}/{} ; search {}",
                c.name,
                r.cells.len(),
                if search_ok { "equal" } else { "DIFFERS" }
            );
            if let Some(e) = &r.error {
                println!("   ERROR: {e}");
            }
            for (label, s, res) in r.cells.iter().filter(|(_, _, v)| v != "=") {
                println!("   {label:<12} scale {s:<4} {res}");
            }
            let first = r
                .cells
                .iter()
                .find(|(l, s, _)| l.starts_with("first") && (*s - 1.0).abs() < 0.01)
                .map(|(_, _, v)| v.clone())
                .unwrap_or_default();
            cells.push(if equal == r.cells.len() && r.error.is_none() {
                format!("{equal}/{} equal", r.cells.len())
            } else {
                format!("{equal}/{}; {}", r.cells.len(), short(&first))
            });
        }
        table.push((name.to_string(), cells));
    }
    println!(
        "\n-- comparison table (the first page at scale 1.0 shown where the run differs from P0)"
    );
    println!(
        "document | {}",
        cfgs.iter().map(|c| c.name).collect::<Vec<_>>().join(" | ")
    );
    for (n, cells) in &table {
        println!("{n} | {}", cells.join(" | "));
    }
    // one child of A7 and one of P1w, to show what they applied and how long the pre-warm took
    let doc = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    for c in &cfgs {
        if let Ok((_cp, st)) = ChildProc::start(w, c.run, &doc, &c.allow, false) {
            println!(
                "child of {}: {}",
                c.name,
                st.infos
                    .iter()
                    .filter(|i| i.starts_with("APPLY") || i.starts_with("PREWARM"))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" || ")
            );
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Q5: the corpus under the allow list
// ------------------------------------------------------------------------------------------------

fn print_corpus_header(w: &World, args: &[String], calls: &Option<Vec<String>>) -> Vec<CorpusDoc> {
    let quick = flag(args, "--quick");
    let (mut docs_v, notes) = corpus(w, quick);
    if let Some(only) = opt(args, "--only-docs") {
        docs_v.retain(|d| only.split(',').any(|n| n == d.name));
    }
    println!(
        "corpus: {} documents: {}",
        docs_v.len(),
        docs_v
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for n in notes {
        println!("corpus note: {n}");
    }
    match calls {
        Some(c) => println!("seccomp: ALLOW LIST of {} calls: {}", c.len(), c.join(" ")),
        None => println!("seccomp: the S1 deny list (no allow list)"),
    }
    docs_v
}

pub fn q5(w: &World, args: &[String]) {
    let mark = flag(args, "--mark");
    let quick = flag(args, "--quick");
    println!(
        "\n== Q5 the corpus: every operation of the app through the child, compared with P0 =="
    );
    println!(
        "operations per document: open (with the fixture password where there is one; also without and with a wrong one), render first/middle/last page at 1.0 / 0.2 / 5.0, text layer, links, outline, search x3, close; error paths: not-a-PDF, no/wrong password, truncated JPEG. The password is the fixture's documented test value and is never printed."
    );
    let calls = set_calls(w, args);
    let docs_v = print_corpus_header(w, args, &calls);
    let cfgs = configs(&opt(args, "--configs").unwrap_or_else(|| "A0,A7,P1w".into()));
    let mut cache = HashMap::new();
    for c in &cfgs {
        println!("\n-- config {}: {}", c.name, c.what);
        let (mut eq, mut tot) = (0, 0);
        for d in &docs_v {
            let r = walk_run(w, d, c, quick, mark, &mut cache);
            eq += r.equal;
            tot += r.total;
            if let Some(e) = &r.start_error {
                println!("   {:<22} START FAILED: {}", d.name, short(e));
            } else if r.diffs.is_empty() {
                println!("   {:<22} equal {}/{}", d.name, r.equal, r.total);
            } else {
                println!(
                    "   {:<22} equal {}/{} ; {} differ",
                    d.name,
                    r.equal,
                    r.total,
                    r.diffs.len()
                );
                for x in r.diffs.iter().take(4) {
                    println!("      {x}");
                }
            }
        }
        println!("   TOTAL {}: equal {eq} of {tot} answers", c.name);
    }
    println!(
        "\n-- the error paths, as P0 answers them (the runs above were equal to these answers)"
    );
    for d in &docs_v {
        if matches!(
            d.name.as_str(),
            "fx-not-a-pdf" | "fx-password-protected" | "fx-jpeg-truncated"
        ) && let Some(r) = cache.get(&d.name)
        {
            for (k, v) in r.iter().filter(|(k, _)| {
                k.starts_with("open") || (d.name == "fx-jpeg-truncated" && k.starts_with("render"))
            }) {
                println!("   {:<22} {k}: {}", d.name, short(v));
            }
        }
    }
}

pub fn q5_ablate(w: &World, args: &[String]) {
    let quick = flag(args, "--quick");
    println!(
        "\n== Q5 ablation: each call of the list refused in turn (EPERM), the corpus run again; a document counts as affected only if its answers differ from the same configuration with the full list =="
    );
    let Some(calls) = set_calls(w, args) else {
        println!("--calls LIST|const is required");
        return;
    };
    w.timeout_s.set(10);
    let docs_v = print_corpus_header(w, args, &Some(calls.clone()));
    let cfgs = configs(&opt(args, "--configs").unwrap_or_else(|| "A7".into()));
    let mut cache = HashMap::new();
    for c in &cfgs {
        println!("\n-- config {}: {}", c.name, c.what);
        // the baseline: the full list (its differences from P0 are the font effects of the configuration itself)
        let mut base: HashMap<String, Vec<String>> = HashMap::new();
        let mut base_eq = 0usize;
        for d in &docs_v {
            let r = walk_run(w, d, c, quick, false, &mut cache);
            base_eq += r.equal;
            base.insert(d.name.clone(), r.diffs);
        }
        println!(
            "baseline with the full list: {base_eq} answers equal to P0 (the rest are the configuration's own font differences)"
        );
        for skip in &calls {
            let rest: Vec<String> = calls.iter().filter(|x| *x != skip).cloned().collect();
            *w.calls.borrow_mut() = Some(rest.join(","));
            let mut affected: Vec<String> = Vec::new();
            let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
            let mut fatal = 0usize;
            let mut example = String::new();
            let mut not_run = 0usize;
            for (i, d) in docs_v.iter().enumerate() {
                if fatal >= 2 {
                    not_run = docs_v.len() - i;
                    break;
                }
                let r = walk_run(w, d, c, quick, false, &mut cache);
                let same = r.start_error.is_none() && Some(&r.diffs) == base.get(&d.name);
                if same {
                    continue;
                }
                let cl = classify(&r);
                let kind = if cl.starts_with("START FAILED") {
                    "START FAILED"
                } else if cl.starts_with("HANG") {
                    "HANG"
                } else if cl.starts_with("CRASH") {
                    "CRASH/EXIT"
                } else {
                    "wrong or error answers"
                };
                if kind != "wrong or error answers" {
                    fatal += 1;
                }
                *kinds.entry(kind).or_default() += 1;
                affected.push(format!("{}: {kind}", d.name));
                if example.is_empty() {
                    example = cl;
                }
            }
            if affected.is_empty() {
                println!(
                    "ABLATE {skip:<14} no effect on the corpus (every document as with the full list)"
                );
            } else {
                println!(
                    "ABLATE {skip:<14} {} documents affected [{}]{}; documents: {}; first: {}",
                    affected.len(),
                    kinds
                        .iter()
                        .map(|(k, v)| format!("{k} x{v}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    if not_run > 0 {
                        format!(" (+{not_run} not run after two fatal failures)")
                    } else {
                        String::new()
                    },
                    affected.join(", "),
                    short(&example)
                );
            }
        }
    }
    w.timeout_s.set(120);
}

fn median(v: &mut [f64]) -> (f64, f64, f64) {
    pct(v)
}

pub fn q5_cost(w: &World, args: &[String]) {
    println!("\n== Q5 cost: the allow list against the deny list (S3's method) ==");
    let Some(calls) = set_calls(w, args) else {
        println!("--calls LIST|const is required");
        return;
    };
    let doc = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    for (label, c) in [("deny list", None), ("allow list", Some(calls.join(",")))] {
        *w.calls.borrow_mut() = c;
        println!("\n-- {label}: child P1 (allowance nothing)");
        let mut v = Vec::new();
        for i in 0..=REPEATS {
            if let Ok((_cp, s)) = ChildProc::start(w, "P1", &doc, &[], false)
                && i > 0
            {
                v.push(s.apply_ms);
            }
        }
        if !v.is_empty() {
            let n = v.len();
            let (m, lo, hi) = median(&mut v);
            println!(
                "{label} / restrictions_ms (no_new_privs + Landlock + seccomp), n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}"
            );
        }
        q2_child(w, "P1", &[]);
    }
    *w.calls.borrow_mut() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allow_filter_allows_listed_calls_and_refuses_the_rest() {
        let nrs: Vec<u32> = ["read", "openat", "mmap"]
            .iter()
            .filter_map(|n| syscall_nr(n))
            .collect();
        assert_eq!(nrs.len(), 3);
        let p = seccomp_allow_filter(&nrs).expect("a filter");
        // arch check (3) + load (1) + one compare per call + the default answer + the allow answer
        assert_eq!(p.len(), 4 + 3 + 2);
        // every compare jumps to the allow answer, which is the last instruction
        for (i, ins) in p.iter().enumerate().skip(4).take(3) {
            assert_eq!(i + 1 + usize::from(ins.jt), p.len() - 1);
        }
        assert!(seccomp_allow_filter(&(0..300u32).collect::<Vec<_>>()).is_err());
    }

    #[test]
    fn call_names_map_to_numbers_and_unknown_names_do_not() {
        assert_eq!(syscall_nr("read"), Some(libc::SYS_read as u32));
        assert_eq!(syscall_nr("no_such_call"), None);
        assert!(
            PDFIUM_ALLOW_LIST.iter().all(|n| syscall_nr(n).is_some()),
            "every name of the compiled list is in the table"
        );
    }

    #[test]
    fn the_digest_helpers_tell_different_data_apart() {
        assert_eq!(hash_bytes(b"abcdefghi"), hash_bytes(b"abcdefghi"));
        assert_ne!(hash_bytes(b"abcdefghi"), hash_bytes(b"abcdefghj"));
        let mut a = Hasher::new();
        let mut b = Hasher::new();
        a.feed("x");
        b.feed("y");
        assert_ne!(a.0, b.0);
    }
}
