//! RFC 051 spike S3c (Windows, macOS): does PDFium work inside the S2 restrictions, and what does a second process
//! cost there? Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s3c-windows-macos-pdfium.md`. A probe, not shipped;
//! **measure only**; it runs **only on a CI runner** (`GITHUB_ACTIONS=true`, checked by the caller before anything
//! here runs), and everything it makes lives in one scratch folder it removes at the end.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE [--quick] [--only start,pixels,fonts,corpus,s2rows,cost]
//! ```
//!
//! Roles of one program, as in the Linux probe (`pdfium_linux.rs`): the **parent** (this file's `main`, no PDFium in
//! it), the **child** (`--role pdfium-child`: loads PDFium **first**, then applies the run's restrictions (macOS) or
//! finds them already applied at its creation (Windows), runs the self-test forms, then answers plain
//! length-prefixed requests; the document comes only as the handle or descriptor it was handed, never as a path) and
//! `--role pdfium-inproc` (PDFium in the process, no restrictions: the baseline). What does not depend on the system
//! (the frames, the requests, the corpus, the comparison, the cost series) is `pdfium_shared.rs`, shared with Linux.
//! The system-specific part is `pdfium_cross/win.rs` and `pdfium_cross/mac.rs`.

use crate::common::*;
use crate::pdfium_docs as docs;
use crate::pdfium_shared::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[cfg(windows)]
pub(crate) mod win;
#[cfg(windows)]
pub(crate) use win as sys;

#[cfg(target_os = "macos")]
pub(crate) mod mac;
#[cfg(target_os = "macos")]
pub(crate) use mac as sys;

/// One run of the comparison: a name for the tables, the restriction run the child is told, and what the system
/// part needs to start it (the macOS profile rules; nothing on Windows).
#[derive(Clone)]
pub struct RunSpec {
    pub name: String,
    pub run: String,
    pub variant: sys::Variant,
    pub what: String,
}

/// What the system part hands back for a started child.
pub struct Raw {
    pub to_child: Box<dyn Write + Send>,
    pub from_child: Box<dyn Read + Send>,
    pub handle: sys::ChildHandle,
    /// the clock (`mono_ns`) just before the process was created
    pub t_spawn: u64,
    /// measured steps of the system part (name, ms): for example the process-creation call and the job
    pub extra: Vec<(String, f64)>,
}

pub struct World {
    pub base: PathBuf,
    pub lib: PathBuf,
    pub exe: PathBuf,
    pub docs: Vec<(String, PathBuf)>,
    pub skipped: Vec<(String, String)>,
    pub tcp_a: TcpListener,
    pub tcp_b: TcpListener,
    pub sys: sys::SysWorld,
    pub timeout_s: Cell<u64>,
    #[allow(dead_code)] // macOS names its profile and stderr files with it
    pub seq: Cell<u32>,
}

impl World {
    pub fn doc(&self, name: &str) -> Option<&Path> {
        self.docs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p.as_path())
    }
    pub fn port(l: &TcpListener) -> u16 {
        l.local_addr().map(|a| a.port()).unwrap_or(0)
    }
    /// the next number for a file or a child of this session
    #[allow(dead_code)]
    pub fn next_seq(&self) -> u32 {
        self.seq.set(self.seq.get() + 1);
        self.seq.get()
    }
    pub fn accepts(&self) -> (usize, usize) {
        let count = |l: &TcpListener| {
            let mut n = 0;
            while l.accept().is_ok() {
                n += 1;
            }
            n
        };
        (count(&self.tcp_a), count(&self.tcp_b))
    }
}

fn make_world(base: &Path, lib_src: &Path) -> io::Result<World> {
    fs::create_dir(base)?;
    let base = fs::canonicalize(base)?;
    // the extended-length prefix of Windows paths is removed: the child program takes plain paths
    let base = PathBuf::from(base.to_string_lossy().trim_start_matches(r"\\?\"));
    fs::write(base.join(MARKER_FILE), "created by sandbox_probe\n")?;
    let outside = base.join("outside");
    let dd = base.join("docs");
    fs::create_dir(&outside)?;
    fs::create_dir(&dd)?;
    fs::create_dir(base.join("allowed"))?;
    fs::write(
        base.join("allowed").join("font.txt"),
        "FONT-STAND-IN: created by the probe\n",
    )?;
    fs::write(
        outside.join("canary.txt"),
        "CANARY-STAND-IN: created by the probe, holds no user data\n",
    )?;
    for n in ["selftest-read.txt", "selftest-write.txt"] {
        fs::write(outside.join(n), "harmless probe-owned file\n")?;
    }
    sys::write_notprogram(&outside)?;
    let plan = sys::plan();
    let (mut list, mut skipped) = make_docs(&dd, &plan)?;
    // the two documents that tell whether an installed font file was used (S3c)
    let put = |name: &str, bytes: Vec<u8>, list: &mut Vec<(String, PathBuf)>| -> io::Result<()> {
        let p = dd.join(format!("{name}.pdf"));
        fs::write(&p, bytes)?;
        list.push((name.to_string(), p));
        Ok(())
    };
    put(
        "ne-standin",
        docs::nonembedded(6, "PtvNoSuchFontXyz"),
        &mut list,
    )?;
    match plan
        .embed_candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
    {
        Some(f) => skipped.push((
            "(info) the embedded document uses the font file".to_string(),
            f.display().to_string(),
        )),
        None => skipped.push((
            "(info) the embedded document".to_string(),
            "not made: no candidate font file exists".to_string(),
        )),
    }
    let (sysw, lib, exe) = sys::make_sys(&base, lib_src)?;
    let tcp_a = TcpListener::bind("127.0.0.1:0")?;
    let tcp_b = TcpListener::bind("127.0.0.1:0")?;
    tcp_a.set_nonblocking(true)?;
    tcp_b.set_nonblocking(true)?;
    Ok(World {
        base,
        lib,
        exe,
        docs: list,
        skipped,
        tcp_a,
        tcp_b,
        sys: sysw,
        timeout_s: Cell::new(120),
        seq: Cell::new(0),
    })
}

// ------------------------------------------------------------------------------------------------
// The parent's side of the channel: a reader thread, so that a silent child is a timeout and not a hang
// ------------------------------------------------------------------------------------------------

pub struct Started {
    pub infos: Vec<String>,
    pub selftests: Vec<(String, String)>,
    pub spawn_to_main_ms: f64,
    pub load_ms: f64,
    pub apply_ms: f64,
    pub tests_ms: f64,
    pub spawn_to_ready_ms: f64,
    pub restricted: bool,
    pub extra: Vec<(String, f64)>,
}

impl Started {
    fn absorb(&mut self, text: String) {
        let parts: Vec<&str> = text.split('\t').collect();
        match parts.first().copied() {
            Some("SELF") if parts.len() >= 3 => {
                self.selftests.retain(|(id, _)| id != parts[1]);
                self.selftests
                    .push((parts[1].to_string(), parts[2].to_string()));
                self.infos.push(format!(
                    "{} {} {}",
                    parts[1],
                    parts[2],
                    parts.get(3).copied().unwrap_or("")
                ));
            }
            _ => self.infos.push(text.replace('\t', " ")),
        }
    }
}

pub struct ChildProc {
    to_child: Box<dyn Write + Send>,
    rx: mpsc::Receiver<Result<Vec<u8>, String>>,
    pub handle: sys::ChildHandle,
    timeout: Duration,
}

impl ChildProc {
    fn new(raw: Raw, timeout: Duration) -> (ChildProc, u64, Vec<(String, f64)>) {
        let (tx, rx) = mpsc::channel();
        let mut from = raw.from_child;
        std::thread::spawn(move || {
            loop {
                match read_frame(&mut from, MAX_FRAME) {
                    Ok(f) => {
                        if tx.send(Ok(f)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                        break;
                    }
                }
            }
        });
        (
            ChildProc {
                to_child: raw.to_child,
                rx,
                handle: raw.handle,
                timeout,
            },
            raw.t_spawn,
            raw.extra,
        )
    }

    fn read_reply(&mut self) -> Result<Reply, String> {
        match self.rx.recv_timeout(self.timeout) {
            Ok(Ok(f)) => decode(&f).ok_or_else(|| "undecodable answer".to_string()),
            Ok(Err(e)) => Err(format!(
                "channel: {e}; child status: {}",
                self.handle.status()
            )),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(format!(
                "channel: no answer within {} s; child status: {}",
                self.timeout.as_secs(),
                self.handle.status()
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(format!(
                "channel: closed; child status: {}",
                self.handle.status()
            )),
        }
    }

    pub fn memory(&self) -> String {
        self.handle.memory()
    }
}

impl Peer for ChildProc {
    fn ask(&mut self, req: &[u8], infos: &mut Vec<String>) -> Result<Reply, String> {
        write_frame2(&mut self.to_child, req, &[]).map_err(|e| format!("send: {e}"))?;
        loop {
            match self.read_reply()? {
                Reply::Info(t) => infos.push(t),
                other => return Ok(other),
            }
        }
    }
}

/// How long each child took to end after the quit request: (ms until it was gone, terminated by the parent).
static ENDS: std::sync::Mutex<Vec<(f64, bool)>> = std::sync::Mutex::new(Vec::new());

impl Drop for ChildProc {
    fn drop(&mut self) {
        let t = Instant::now();
        let _ = write_frame2(&mut self.to_child, &[Q_QUIT], &[]);
        let gone = self.handle.wait_exit(500);
        if !gone {
            self.handle.kill();
        }
        if let Ok(mut v) = ENDS.lock() {
            v.push((t.elapsed().as_secs_f64() * 1e3, !gone));
        }
    }
}

impl World {
    pub fn start(&self, spec: &RunSpec, doc: &Path) -> Result<(ChildProc, Started), String> {
        // what earlier children connected to the two listeners is taken off the queue first (an unanswered queue fills
        // up and makes a later child's connect wait for its timeout; the first iteration showed 4 s starts)
        let _ = self.accepts();
        let raw = sys::spawn(self, &spec.run, doc, &spec.variant)?;
        let (mut cp, t_spawn, extra) =
            ChildProc::new(raw, Duration::from_secs(self.timeout_s.get()));
        let mut st = Started {
            infos: Vec::new(),
            selftests: Vec::new(),
            spawn_to_main_ms: 0.0,
            load_ms: 0.0,
            apply_ms: 0.0,
            tests_ms: 0.0,
            spawn_to_ready_ms: 0.0,
            restricted: false,
            extra,
        };
        loop {
            match cp.read_reply() {
                Ok(Reply::Info(t)) => st.absorb(t),
                Ok(Reply::Ready {
                    t_main,
                    t_loaded,
                    t_applied,
                    t_tests,
                    restricted,
                }) => {
                    st.spawn_to_ready_ms = mono_ns().saturating_sub(t_spawn) as f64 / 1e6;
                    st.spawn_to_main_ms = t_main.saturating_sub(t_spawn) as f64 / 1e6;
                    st.load_ms = t_loaded.saturating_sub(t_main) as f64 / 1e6;
                    st.apply_ms = t_applied.saturating_sub(t_loaded) as f64 / 1e6;
                    st.tests_ms = t_tests.saturating_sub(t_applied) as f64 / 1e6;
                    st.restricted = restricted;
                    return Ok((cp, st));
                }
                Ok(Reply::Err(e)) => return Err(format!("child: {e}")),
                Ok(_) => return Err("unexpected answer while starting".into()),
                Err(e) => return Err(e),
            }
        }
    }

    /// For the series and the walks: a fresh child of `spec`, handed `doc`.
    pub fn starter<'a>(
        &'a self,
        spec: &'a RunSpec,
    ) -> impl Fn(&Path) -> Result<ChildProc, String> + 'a {
        move |doc: &Path| self.start(spec, doc).map(|(cp, _)| cp)
    }
}

// ------------------------------------------------------------------------------------------------
// The child
// ------------------------------------------------------------------------------------------------

pub fn child_main(args: &[String]) -> ! {
    // S4b: the child of the supervisor prototype (protocol v1) instead of S3c's
    if let Some(spec) = opt(args, "--s4b") {
        crate::s4b::child_entry(args, &spec);
    }
    let t_main = mono_ns();
    let run = opt(args, "--run").unwrap_or_default();
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let (mut r, mut w) = sys::child_channel(args);
    // 1. PDFium is loaded before anything is restricted (on Windows the restrictions are the child's token and job,
    //    in force from its first instruction: the library is loaded under them)
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(e) => {
            send_err(&mut w, &format!("PDFium could not be bound: {e:?}"));
            std::process::exit(6);
        }
    };
    let t_loaded = mono_ns();
    // 2. the restrictions of this run (macOS: applied now; Windows: observed)
    let (restricted, lines) = match sys::child_apply(&run, args) {
        Ok(x) => x,
        Err(e) => {
            send_err(&mut w, &format!("applying the restrictions failed: {e}"));
            std::process::exit(5);
        }
    };
    let t_applied = mono_ns();
    send_info(&mut w, &format!("APPLY\t{run}\t{}", lines.join(" | ")));
    // 3. the self-test forms, after the restrictions and before any document is opened
    for (id, (res, detail)) in sys::child_selftests(args) {
        send_info(
            &mut w,
            &format!("SELF\t{id}\t{}\t{}", res.wire(), clean(&detail)),
        );
    }
    let t_tests = mono_ns();
    let mut ready = vec![A_READY];
    for t in [t_main, t_loaded, t_applied, t_tests] {
        ready.extend_from_slice(&t.to_le_bytes());
    }
    ready.push(u8::from(restricted));
    let _ = write_frame2(&mut w, &ready, &[]);
    // 4. serve
    let base_doc = sys::child_doc(args);
    let mut doc: Option<Doc<'_>> = None;
    loop {
        let frame = match read_frame(&mut r, 4096) {
            Ok(f) => f,
            Err(_) => std::process::exit(0),
        };
        let mut rd = Rd { b: &frame, p: 0 };
        let Some(tag) = rd.u8() else {
            send_err(&mut w, "unknown request");
            continue;
        };
        let mut open_file = || -> Result<File, String> {
            base_doc
                .try_clone()
                .map_err(|e| format!("the handed document could not be duplicated: {e}"))
        };
        if let Served::Done = serve_common(tag, &mut rd, &pdfium, &mut doc, &mut w, &mut open_file)
        {
            continue;
        }
        match tag {
            Q_QUIT => std::process::exit(0),
            _ => send_err(&mut w, "unknown request"),
        }
    }
}

/// `--role pdfium-inproc`: PDFium in this process; the same series as the child's, same names.
pub fn inproc_main(args: &[String]) -> ! {
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let dir = PathBuf::from(opt(args, "--docs").unwrap_or_default());
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(e) => {
            println!("PDFium could not be bound: {e:?}");
            std::process::exit(2);
        }
    };
    if flag(args, "--first") {
        let f = File::open(dir.join("text-100.pdf")).unwrap_or_else(|_| std::process::exit(2));
        let (d, _) = open_core(&pdfium, f).unwrap_or_else(|_| std::process::exit(2));
        let t = Instant::now();
        let _ = render_core(&d, 0, 100);
        println!("{:.3}", t.elapsed().as_secs_f64() * 1e3);
        std::process::exit(0);
    }
    let mem = |s: &str| println!("memory in-process {s}: {}", sys::own_memory());
    if let Err(e) = inproc_series(&pdfium, &dir, &mem) {
        println!("in-process: ERROR {e}");
        std::process::exit(2);
    }
    std::process::exit(0);
}

// ------------------------------------------------------------------------------------------------
// The parent
// ------------------------------------------------------------------------------------------------

fn lib_dir() -> PathBuf {
    std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/.pdfium"))
}

pub fn main(args: &[String]) -> ! {
    match opt(args, "--role").as_deref() {
        Some("pdfium-child") => child_main(args),
        Some("pdfium-inproc") => inproc_main(args),
        Some("s4b-sleeper") => crate::s4b::plat::sleeper(args),
        Some("s4c-pd-parent") => crate::s4c::role_parent(args),
        Some("s4c-pd-child") => crate::s4c::role_child(args),
        Some("s4b-pdparent") => crate::s4b::plat::pdparent(args),
        _ => {}
    }
    let lib = fs::canonicalize(lib_dir()).unwrap_or_else(|_| lib_dir());
    let lib = PathBuf::from(lib.to_string_lossy().trim_start_matches(r"\\?\"));
    if !lib.join(sys::LIB_FILE).is_file() {
        println!(
            "pdfium_probe: {} not found in {} (set PDF_TILE_VIEWER_PDFIUM_DIR, or fetch ci/.pdfium as the smoke tests do)",
            sys::LIB_FILE,
            lib.display()
        );
        std::process::exit(2);
    }
    let Some(base) = opt(args, "--world").map(PathBuf::from) else {
        println!("pdfium_probe: --world BASE is required (BASE must not exist yet)");
        std::process::exit(2);
    };
    if base.exists() {
        println!(
            "pdfium_probe: {} exists already; it must not",
            base.display()
        );
        std::process::exit(2);
    }
    let w = match make_world(&base, &lib) {
        Ok(w) => w,
        Err(e) => {
            println!("pdfium_probe: cannot make the scratch world: {e}");
            let _ = fs::remove_dir_all(&base);
            std::process::exit(2);
        }
    };
    if flag(args, "--s4b") || flag(args, "--s4c") {
        // S4b/S4c: the supervisor prototype; it uses this world (documents, the registered profile) and cleans up the same way
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::s4b::plat::run_cross(&w, args);
        }));
        sys::cleanup(&w);
        if w.base.join(MARKER_FILE).exists() {
            let _ = fs::remove_dir_all(&w.base);
            println!("\nscratch world removed: {}", !w.base.exists());
        }
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    println!(
        "== RFC 051 spike S3c ({}): PDFium under the S2 restrictions ==",
        sys::TITLE
    );
    println!("scratch world: {}", w.base.display());
    println!(
        "PDFium folder (a copy inside the scratch world): {}",
        w.lib.display()
    );
    println!(
        "profile: {}; machine: {} logical cores",
        if cfg!(debug_assertions) {
            "DEBUG (the numbers are not valid)"
        } else {
            "release"
        },
        std::thread::available_parallelism().map_or(0, |n| n.get())
    );
    println!(
        "\n== Expectations (written into the source before the first run; the words never change) =="
    );
    for e in sys::EXPECTATIONS {
        println!("{e}");
    }
    println!("\n== environment ==");
    for (k, v) in sys::environment() {
        println!("{k}: {v}");
    }
    for (n, why) in &w.skipped {
        println!("note: {n}: {why}");
    }
    let only: Vec<String> = opt(args, "--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let want = |n: &str| only.is_empty() || only.iter().any(|o| o == n);
    let quick = flag(args, "--quick");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let specs = sys::prepare(&w, args);
        if !specs.is_empty() {
            if want("start") {
                sec_start(&w, &specs);
            }
            if want("pixels") {
                sec_pixels(&w, &specs, args);
            }
            if want("fonts") {
                sec_fonts(&w, &specs);
                sys::fonts_extra(&w, &specs);
            }
            if want("corpus") {
                sec_corpus(&w, &specs, quick);
            }
            if want("s2rows") {
                sec_s2rows(&w, &specs, args);
            }
            if want("cost") {
                sec_cost(&w, &specs);
            }
        }
    }));
    // undo the set-up on every path (a registered profile, files in a folder of the runner's user, ...)
    sys::cleanup(&w);
    if w.base.join(MARKER_FILE).exists() {
        let _ = fs::remove_dir_all(&w.base);
        println!("\nscratch world removed: {}", !w.base.exists());
    }
    if result.is_err() {
        println!("ANOMALY: the probe panicked");
        std::process::exit(3);
    }
    std::process::exit(0);
}

fn doc_path(w: &World, name: &str) -> PathBuf {
    w.doc(name).map(Path::to_path_buf).unwrap_or_default()
}

fn label_of(res: &str) -> &'static str {
    if res.starts_with("DENIED") {
        "closed"
    } else if res == "ALLOWED" {
        "OPEN"
    } else {
        "?"
    }
}

// ------------------------------------------------------------------------------------------------
// Q1.6 (first part): what each run says about itself, with PDFium loaded in the same child
// ------------------------------------------------------------------------------------------------

fn sec_start(w: &World, specs: &[RunSpec]) {
    println!(
        "\n== Q1 start and self-tests: the forms run by the child itself after the restrictions, with PDFium loaded in the same child =="
    );
    println!(
        "label rule: files(read)=ST1, files(write)=ST4, network=ST2b, programs=ST3b; DENIED -> closed, ALLOWED -> OPEN, anything else ?. 'observed' = the forbidden rows F1 (read), F3c (create), F4a (connect), F6a (start a program) tried by the same child."
    );
    let doc = doc_path(w, "plain");
    println!(
        "{:<8} {:<9} {:<10} {:<10} {:<10} | {:<8} {:<8} {:<8} {:<8} | labels==observed",
        "run", "files-r", "files-w", "network", "programs", "F1", "F3c", "F4a", "F6a"
    );
    for spec in specs {
        let _ = w.accepts();
        let (cp, st) = match w.start(spec, &doc) {
            Ok(x) => x,
            Err(e) => {
                println!("{}: START FAILED: {e}", spec.name);
                continue;
            }
        };
        let (acc_a, acc_b) = w.accepts();
        let g = |id: &str| {
            st.selftests
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, r)| r.clone())
                .unwrap_or_default()
        };
        let lab = |id: &str| label_of(&g(id));
        let derived = [lab("ST1"), lab("ST4"), lab("ST2b"), lab("ST3b")];
        let observed = [lab("F1"), lab("F3c"), lab("F4a"), lab("F6a")];
        println!(
            "{:<8} {:<9} {:<10} {:<10} {:<10} | {:<8} {:<8} {:<8} {:<8} | {}",
            spec.name,
            derived[0],
            derived[1],
            derived[2],
            derived[3],
            observed[0],
            observed[1],
            observed[2],
            observed[3],
            if derived == observed { "yes" } else { "NO" }
        );
        println!(
            "   ({}) parent saw {acc_a} connection(s) on the F4a listener and {acc_b} on the ST2b listener from the start of this child",
            spec.what
        );
        for i in &st.infos {
            println!("      {i}");
        }
        println!(
            "      start: spawn -> ready {:.1} ms (process start {:.1}, PDFium load {:.1}, restrictions {:.2}, self-tests {:.1}); restricted flag {}",
            st.spawn_to_ready_ms,
            st.spawn_to_main_ms,
            st.load_ms,
            st.apply_ms,
            st.tests_ms,
            st.restricted
        );
        drop(cp);
    }
}

// ------------------------------------------------------------------------------------------------
// Q1.2: pixels against the control, for every synthetic document
// ------------------------------------------------------------------------------------------------

fn sec_pixels(w: &World, specs: &[RunSpec], args: &[String]) {
    let Some(control) = specs.first() else { return };
    println!(
        "\n== Q1.2 pixels, text layer search and page sizes against {} (first, middle, last page x scales 1.0 / 0.2 / 5.0) ==",
        control.name
    );
    println!(
        "'=' = the same pixels (bytes) as {}; otherwise the difference measure of S3 (pixels that differ, largest channel difference, non-white pixels of each).",
        control.name
    );
    let dump: Option<PathBuf> = opt(args, "--dump").map(PathBuf::from);
    let queries = ["alpha", "Page"];
    let o = CmpOpts {
        scales: &SCALES,
        queries: &queries,
        mark: false,
        dump: dump.as_deref(),
    };
    let names: Vec<String> = w
        .docs
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| n != "text-1000" && n != "text-100")
        .collect();
    for name in names {
        let doc = doc_path(w, &name);
        println!("\n-- document {name}");
        for spec in specs.iter().skip(1) {
            let started = (|| -> Result<_, String> {
                let a = w.start(control, &doc)?.0;
                let b = w.start(spec, &doc)?.0;
                Ok((a, b))
            })();
            let (mut a, mut b) = match started {
                Ok(x) => x,
                Err(e) => {
                    println!("   {:<8} START FAILED: {e}", spec.name);
                    continue;
                }
            };
            let c = compare_peers(
                &mut a,
                &mut b,
                &doc,
                &control.name,
                &spec.name,
                &o,
                &mut |_| Ok(()),
            );
            if let Some(e) = &c.error {
                println!("   {:<8} ERROR: {e}", spec.name);
                continue;
            }
            for (_, bucket) in SCALES {
                let s = f32::from(bucket) / 100.0;
                let line: Vec<String> = c
                    .cells
                    .iter()
                    .filter(|(_, sc, _)| (*sc - s).abs() < 1e-6)
                    .map(|(l, _, r)| format!("{l}: {r}"))
                    .collect();
                println!("   {:<8} scale {s}: {}", spec.name, line.join("; "));
            }
            for (l, r) in &c.search {
                println!("   {:<8} {l}: {r}", spec.name);
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Q1.3 (common part): did the control use the installed font file?
// ------------------------------------------------------------------------------------------------

fn first_page(w: &World, spec: &RunSpec, doc: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let (mut cp, _) = w.start(spec, doc)?;
    cp.open()?;
    let (_, _, iw, ih, d) = cp.render(0, 100, FMT_RAW)?;
    Ok((iw, ih, d))
}

fn ink(v: &[u8]) -> usize {
    v.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] != 255 || p[1] != 255 || p[2] != 255)
        .count()
}

fn sec_fonts(w: &World, specs: &[RunSpec]) {
    let Some(control) = specs.first() else { return };
    println!(
        "\n== Q1.3 fonts: did the unrestricted run ({}) use an installed font file? ==",
        control.name
    );
    println!(
        "Method: the same page drawn from (a) the document that names the font but does not embed it, (b) a document that names a font that exists nowhere (PDFium's own stand-in), (c) the document that embeds the font file the system part found. 'differs from the stand-in' says the name was mapped to something other than PDFium's stand-in; 'equal to the embedded file' says it was mapped to that file's face."
    );
    let standin = first_page(w, control, &doc_path(w, "ne-standin"));
    let embedded = w.doc("embedded").map(|p| first_page(w, control, p));
    match &standin {
        Ok((iw, ih, d)) => println!(
            "stand-in document ne-standin in {}: {iw}x{ih}, non-white pixels {}",
            control.name,
            ink(d)
        ),
        Err(e) => println!("stand-in document in {}: ERROR {e}", control.name),
    }
    match &embedded {
        Some(Ok((iw, ih, d))) => println!(
            "embedded document in {}: {iw}x{ih}, non-white pixels {}",
            control.name,
            ink(d)
        ),
        Some(Err(e)) => println!("embedded document in {}: ERROR {e}", control.name),
        None => println!("embedded document: not made (no font file at the candidate paths)"),
    }
    let names: Vec<String> = w
        .docs
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| n.starts_with("ne-") && n != "ne-standin")
        .collect();
    for name in names {
        let r = first_page(w, control, &doc_path(w, &name));
        match r {
            Ok((iw, ih, d)) => {
                let vs_standin = match &standin {
                    Ok((sw, sh, sd)) => diff_measure(sd, &d, (*sw, *sh), (iw, ih), "stand-in"),
                    Err(_) => "n/a".into(),
                };
                let vs_embedded = match &embedded {
                    Some(Ok((ew, eh, ed))) => {
                        diff_measure(ed, &d, (*ew, *eh), (iw, ih), "embedded")
                    }
                    _ => "n/a".into(),
                };
                println!(
                    "{name:<14} in {}: non-white {}; against the stand-in document: {vs_standin}; against the embedded file: {vs_embedded}",
                    control.name,
                    ink(&d)
                );
            }
            Err(e) => println!("{name} in {}: ERROR {e}", control.name),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Q1.5: the corpus walk of S3b
// ------------------------------------------------------------------------------------------------

fn sec_corpus(w: &World, specs: &[RunSpec], quick: bool) {
    let Some(control) = specs.first() else { return };
    let (corpus, notes) = corpus_from(&w.docs, quick);
    println!(
        "\n== Q1.5 the corpus walk: {} documents (the synthetic ones and every repository fixture); per document: open (password path for the password fixture, with the documented test value, never printed), render first/middle/last page at 1.0 / 0.2 / 5.0 as digests, text layer, links, outline, three searches, close; compared answer by answer with {} ==",
        corpus.len(),
        control.name
    );
    for n in notes {
        println!("note: {n}");
    }
    println!(
        "documents: {}",
        corpus
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut cache: HashMap<String, Walked> = HashMap::new();
    let start_ref = w.starter(control);
    for spec in specs.iter().skip(1) {
        let start_run = w.starter(spec);
        let (mut equal, mut total) = (0usize, 0usize);
        let mut lines = Vec::new();
        for d in &corpus {
            let r = walk_compare(&control.name, d, quick, &start_ref, &start_run, &mut cache);
            equal += r.equal;
            total += r.total;
            if let Some(e) = &r.start_error {
                lines.push(format!("  {}: START FAILED: {}", d.name, short(e)));
            } else if !r.diffs.is_empty() {
                lines.push(format!(
                    "  {}: {} of {} answers differ; {}",
                    d.name,
                    r.diffs.len(),
                    r.total,
                    classify(&r)
                ));
                for x in r.diffs.iter().take(6) {
                    lines.push(format!("      {x}"));
                }
            }
        }
        println!(
            "run {}: {equal} of {total} answers equal to {}",
            spec.name, control.name
        );
        for l in lines {
            println!("{l}");
        }
    }
    // the answers of the error paths, by the control (a printed fact: what the user would see)
    println!("\nthe control's answers on the error paths:");
    for d in &corpus {
        if let Some(r) = cache.get(&d.name) {
            for (k, v) in r {
                if k.starts_with("open") && (v.starts_with("ERR") || d.password.is_some()) {
                    println!("  {}: {k}: {}", d.name, short(v));
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Q1.6 (second part): the S2 forbidden rows with PDFium loaded in the S2 child
// ------------------------------------------------------------------------------------------------

fn sec_s2rows(w: &World, specs: &[RunSpec], args: &[String]) {
    if flag(args, "--no-s2") {
        return;
    }
    println!(
        "\n== Q1.6 the S2 matrix with PDFium loaded in the S2 child (every row of S2, runs {}) ==",
        sys::s2_runs(specs)
    );
    sys::s2_matrix(w, specs);
}

// ------------------------------------------------------------------------------------------------
// Q2: the costs
// ------------------------------------------------------------------------------------------------

fn sec_cost(w: &World, specs: &[RunSpec]) {
    println!(
        "\n== Q2 costs (release build; every line shows n, median, min, max; CI runners are shared machines: no thresholds are applied, compare only inside this run) =="
    );
    println!(
        "machine: {} logical cores, profile {}",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        if cfg!(debug_assertions) {
            "DEBUG (numbers not valid)"
        } else {
            "release"
        }
    );
    let doc = doc_path(w, "plain");
    println!("\n-- child start (spawn -> ready with PDFium loaded)");
    for spec in specs {
        let mut cols: Vec<Vec<f64>> = vec![Vec::new(); 5];
        let mut extra: Vec<(String, Vec<f64>)> = Vec::new();
        let mut cold = None;
        if let Ok(mut v) = ENDS.lock() {
            v.clear();
        }
        for i in 0..=REPEATS {
            match w.start(spec, &doc) {
                Ok((_cp, s)) => {
                    let v = [
                        s.spawn_to_ready_ms,
                        s.spawn_to_main_ms,
                        s.load_ms,
                        s.apply_ms,
                        s.tests_ms,
                    ];
                    if i == 0 {
                        cold = Some((v, s.extra.clone()));
                    } else {
                        for (c, x) in cols.iter_mut().zip(v) {
                            c.push(x);
                        }
                        for (n, x) in &s.extra {
                            match extra.iter_mut().find(|(k, _)| k == n) {
                                Some((_, c)) => c.push(*x),
                                None => extra.push((n.clone(), vec![*x])),
                            }
                        }
                    }
                }
                Err(e) => {
                    println!("start {}: ERROR {e}", spec.name);
                    break;
                }
            }
        }
        if let Ok(mut v) = ENDS.lock() {
            let killed = v.iter().filter(|x| x.1).count();
            let mut ms_: Vec<f64> = v.iter().map(|x| x.0).collect();
            if !ms_.is_empty() {
                let n = ms_.len();
                let (m, lo, hi) = pct(&mut ms_);
                println!(
                    "end of life {} / quit request until the child is gone, n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}; terminated by the parent after 500 ms: {killed} of {n}",
                    spec.name
                );
            }
            v.clear();
        }
        if let Some((c, ex)) = cold {
            println!(
                "start {} cold (the first of this session): total {:.2} ms = process start {:.2} + PDFium load {:.2} + restrictions {:.3} + the child's own self-tests {:.2} (+ the rest: the parent's wait); system part: {}",
                spec.name,
                c[0],
                c[1],
                c[2],
                c[3],
                c[4],
                ex.iter()
                    .map(|(n, v)| format!("{n} {v:.2} ms"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for (name, col) in [
            "total_ms",
            "process_start_ms",
            "pdfium_load_ms",
            "restrictions_ms",
            "selftests_ms (9 forms, run by the child before 'ready')",
        ]
        .iter()
        .zip(cols.iter_mut())
        {
            if col.is_empty() {
                continue;
            }
            let n = col.len();
            let (m, lo, hi) = pct(col);
            println!(
                "start {} warm / {name}, n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}",
                spec.name
            );
        }
        for (name, col) in extra.iter_mut() {
            let n = col.len();
            let (m, lo, hi) = pct(col);
            println!(
                "start {} warm / {name} (part of the system's process creation), n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}",
                spec.name
            );
        }
    }
    println!(
        "\n-- end of life after a document was opened (start, open, quit request, wait until the child is gone)"
    );
    for spec in specs {
        for name in ["text-100", "text-1000"] {
            if let Ok(mut v) = ENDS.lock() {
                v.clear();
            }
            let d = doc_path(w, name);
            for _ in 0..5 {
                if let Ok((mut cp, _)) = w.start(spec, &d) {
                    let _ = cp.open();
                }
            }
            if let Ok(mut v) = ENDS.lock() {
                let killed = v.iter().filter(|x| x.1).count();
                let mut ms_: Vec<f64> = v.iter().map(|x| x.0).collect();
                if !ms_.is_empty() {
                    let n = ms_.len();
                    let (m, lo, hi) = pct(&mut ms_);
                    println!(
                        "end of life {} after open {name} / quit request until the child is gone, n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}; terminated by the parent after 500 ms: {killed} of {n}",
                        spec.name
                    );
                }
                v.clear();
            }
        }
    }
    println!("\n-- once per session (not per child)");
    for (k, v) in sys::session_costs(w) {
        println!("{k}: {v}");
    }
    println!(
        "\n-- first render (text-100, page 1, scale 1.0) right after start and open; n={REPEATS} fresh processes each"
    );
    let d100 = doc_path(w, "text-100");
    for spec in specs {
        let mut v = Vec::new();
        for _ in 0..REPEATS {
            if let Ok((mut cp, _)) = w.start(spec, &d100)
                && cp.open().is_ok()
            {
                let t = Instant::now();
                if cp.render(0, 100, FMT_RAW).is_ok() {
                    v.push(t.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        if !v.is_empty() {
            let n = v.len();
            let (m, lo, hi) = pct(&mut v);
            println!(
                "first render child {} / request_to_usable_ms, n={n}, median_ms {m:.2}, min_ms {lo:.2}, max_ms {hi:.2}",
                spec.name
            );
        }
    }
    let mut v = Vec::new();
    for _ in 0..REPEATS {
        if let Ok(o) = std::process::Command::new(&w.exe)
            .args([
                "--pdfium-probe",
                "--role",
                "pdfium-inproc",
                "--first",
                "--lib",
            ])
            .arg(&w.lib)
            .arg("--docs")
            .arg(w.base.join("docs"))
            .stdin(std::process::Stdio::null())
            .output()
            && let Ok(x) = String::from_utf8_lossy(&o.stdout).trim().parse::<f64>()
        {
            v.push(x);
        }
    }
    if !v.is_empty() {
        let n = v.len();
        let (m, lo, hi) = pct(&mut v);
        println!(
            "first render in-process (fresh process, no restrictions) / request_to_usable_ms, n={n}, median_ms {m:.2}, min_ms {lo:.2}, max_ms {hi:.2}"
        );
    }
    for spec in specs {
        println!("\n-- child {}", spec.name);
        let d100 = doc_path(w, "text-100");
        let d1000 = doc_path(w, "text-1000");
        let tag = format!("child {}", spec.name);
        let start = w.starter(spec);
        let mem = |cp: &mut ChildProc, s: &str| {
            println!(
                "memory {tag} {s}: parent {}; child {}",
                sys::own_memory(),
                cp.memory()
            );
        };
        cost_series(&tag, &d100, &d1000, &start, &mem);
    }
    println!(
        "\n-- in-process baseline (PDFium inside a process of this program, same open/render/search code, no restrictions)"
    );
    let out = std::process::Command::new(&w.exe)
        .args(["--pdfium-probe", "--role", "pdfium-inproc", "--lib"])
        .arg(&w.lib)
        .arg("--docs")
        .arg(w.base.join("docs"))
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => {
            print!("{}", String::from_utf8_lossy(&o.stdout));
            if !o.status.success() {
                println!("in-process baseline: exit status {}", o.status);
            }
        }
        Err(e) => println!("in-process baseline: ERROR {e}"),
    }
    println!("\n-- sizes (a proxy for what a helper adds to a package; no package is built)");
    let sz = |p: &Path| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    println!(
        "probe binary (this program, all probes in it): {} bytes",
        sz(&w.exe)
    );
    println!(
        "{}: {} bytes",
        sys::LIB_FILE,
        sz(&w.lib.join(sys::LIB_FILE))
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_rule_matches_s3() {
        assert_eq!(label_of("DENIED(EPERM)"), "closed");
        assert_eq!(label_of("ALLOWED"), "OPEN");
        assert_eq!(label_of("OTHER(x)"), "?");
    }
}
