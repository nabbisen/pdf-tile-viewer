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

pub(super) const FONT_FOLDERS: [&str; 4] = [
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
// Parent side: the corpus and its walk
// ------------------------------------------------------------------------------------------------

pub fn corpus(w: &World, quick: bool) -> (Vec<CorpusDoc>, Vec<String>) {
    corpus_from(&w.docs, quick)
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

fn walk_run(
    w: &World,
    d: &CorpusDoc,
    cfg: &Config,
    quick: bool,
    mark: bool,
    cache: &mut HashMap<String, Walked>,
) -> WalkResult {
    let start_ref = |p: &Path| ChildProc::start(w, "P0", p, &[], false).map(|(cp, _)| cp);
    let start_run = |p: &Path| ChildProc::start(w, cfg.run, p, &cfg.allow, mark).map(|(cp, _)| cp);
    walk_compare("P0", d, quick, &start_ref, &start_run, cache)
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
