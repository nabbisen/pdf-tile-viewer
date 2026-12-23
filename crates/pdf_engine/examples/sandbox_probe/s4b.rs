//! RFC 051 spike S4b, Part B: the supervisor of S4a with the S4a2 policies A and B on Windows and macOS (CI only), the
//! same code on Linux as a host test. Handoff `rfcs/handoffs/release-2.2.0/051-spike-s4b-supervisor-windows-macos.md`.
//! A probe, not shipped; **measure only**: every deadline, grace, cap and count below is a test parameter.
//!
//! What is system-independent is here: the child (protocol v1, the fault switch), the supervisor, the drivers. What
//! is not is behind `Host` (how a child is created, killed and observed) and `plat` (what the child does about
//! restrictions, self-tests, crash reports): `s4b/plat_cross.rs` for Windows and macOS (it calls the S3c launch code),
//! `pdfium_linux/s4a/host_b.rs` for Linux (a host test of this file, not a result).
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4b [--quick] [--only faults,crash,restarts,pdeath,stop,selftest,fuzz]
//! ```

use crate::common::*;
use crate::pdfium_shared::*;
use pdfium_render::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use crate::pdfium_linux::s4a::proto::{self, *};
#[cfg(not(target_os = "linux"))]
#[allow(dead_code)]
#[path = "pdfium_linux/s4a/proto.rs"]
mod proto;
#[cfg(not(target_os = "linux"))]
use proto::*;

#[cfg(any(windows, target_os = "macos"))]
pub mod plat_cross;
#[cfg(target_os = "linux")]
use crate::pdfium_linux::s4a::host_b as plat;
#[cfg(any(windows, target_os = "macos"))]
pub use plat_cross as plat;

pub const EXPECTATIONS_S4B_B: &[&str] = &[
    "B1 (no OS-specific basis yet; from the S4a numbers) a crash of the child (abort, an access violation, exit(0) while a request is open) is seen as the end of the channel within a few ms of the crash on both systems, the child is gone and reaped in the same ms, and the request is retried once on a new child and delivered with the same digest as an undisturbed run. A crash reporter may delay the end on one of the systems (Windows Error Reporting, macOS ReportCrash): I do not know by how much; I expect a difference of tens of ms to seconds on at least one.",
    "B2 a hang, a half frame and a trickle are found by the watchdog at its value (+ a few ms); garbage, a 4 GB length field and a wrong version at the header of the bad frame; for every fault the retry on a new child delivers, and every digest equals the undisturbed run's.",
    "B3 100 kill-and-restart cycles with a document open leave the parent's handle count (Windows) or descriptor count (macOS) unchanged within +-2, its working set within a few MB, and no orphan child process; a cycle costs about the child start (Windows W1 without the slow self-test forms: tens of ms; macOS M1: tens of ms) plus the reopen; no growth between the first and the second half. The restart cap stops a persistently failing document after exactly its number of restarts.",
    "B4 parent death: on Windows the job object with kill-on-close ends the child when the parent process ends, by a normal end and by TerminateProcess, within a few ms; a child created by a thread that later ends is NOT ended by the end of the thread (a job belongs to the process, not to a thread). On macOS the kqueue watcher in the child ends the child within a few ms of the parent's exit and of the parent's SIGKILL.",
    "B5 Stop on a running search of text-1000: the cooperative Cancel gives `Cancelled` within a few ms and the supervisor is ready at once; a child that does not look at the Cancel is killed after the grace and the supervisor is ready after about grace + one child start + one reopen (+50 ms of text-1000's reopen).",
    "B6 the self-test redesign (Windows): the S3c forms as built make W1's start about 4 s (two connect timeouts of 2 s, as S3c measured); without them (forms only once per session in a separate child) the per-child start is tens of ms; the parent's own query of the child's token, integrity level and job (no connect attempt) takes under 1 ms. On macOS the forms cost little (no timeouts). What a form proves: the S3c forms prove only what they observed being refused or allowed; the parent's query shows what is configured, not what is refused.",
    "B7 the decoder test (`cargo test`, the seeded random frames and mutations of S4a, 6 tests) passes on both systems unchanged, and the printed fuzz summary has the same counts as on Linux (0 panics, 65 of 65 constructed violations refused).",
    "B8 AppContainer profile (Windows): registering a profile once per run costs about 15 ms (S3c: 15.7 ms cold); registering and deleting one per child costs about the same again for every child.",
];

// ------------------------------------------------------------------------------------------------
// The platform seam
// ------------------------------------------------------------------------------------------------

/// A child process as the supervisor sees it.
pub trait Proc: Send {
    fn kill(&self);
    fn wait_exit(&self, ms: u64) -> bool;
    fn status(&self) -> String;
    fn pid(&self) -> u32;
}

pub struct Spawned {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
    pub proc_: Box<dyn Proc>,
}

/// What the drivers need from a system.
pub trait Host {
    fn title(&self) -> String;
    /// start a child of `run` with the child options `spec` (see `Spec`), handed `doc`
    fn spawn(&self, run: &str, spec: &str, doc: &Path) -> Result<Spawned, String>;
    /// what earlier children left on the loopback listeners is taken off before a start
    fn drain(&self);
    fn doc(&self, name: &str) -> PathBuf;
    /// (label, run name): the restricted run first, a control after it
    fn runs(&self) -> Vec<(String, String)>;
    /// the system part of the world, for the drivers that are about it
    fn extras(&self, which: &str, o: &Opts);
}

#[derive(Clone)]
pub struct Opts {
    pub n: usize,
    pub quick: bool,
    pub cycles: usize,
    /// S4c: the marker series runs without the crashes (a check of the document on a machine that must not crash children)
    pub nocrash: bool,
}

// ------------------------------------------------------------------------------------------------
// The options of one child
// ------------------------------------------------------------------------------------------------

/// `st=none|full,fault=SPEC,delay=MS,flaky=SEED:DEN:GEN,noerr=1` (no spaces, no commas inside a value)
#[derive(Clone, Default, Debug)]
pub struct Spec {
    pub st: String,
    pub fault: Option<String>,
    pub delay_ms: u64,
    pub flaky: Option<(u64, u64, u64)>,
    pub noerr: bool,
    /// S4c: `--allow-dumps` as `N@FILE` (the child puts it into its own environment)
    pub allow: Option<String>,
    /// S4c, Windows: the child calls `SetErrorMode(0)` first (the default error mode)
    pub defmode: bool,
    /// S4c: a token on the child's command line that the child never reads
    pub argmark: Option<String>,
}

impl Spec {
    pub fn parse(s: &str) -> Spec {
        let mut sp = Spec {
            st: "none".into(),
            ..Spec::default()
        };
        for kv in s.split(',') {
            let Some((k, v)) = kv.split_once('=') else {
                continue;
            };
            match k {
                "st" => sp.st = v.to_string(),
                "fault" => sp.fault = Some(v.to_string()),
                "delay" => sp.delay_ms = v.parse().unwrap_or(0),
                "noerr" => sp.noerr = v == "1",
                "defmode" => sp.defmode = v == "1",
                "argmark" => sp.argmark = Some(v.to_string()),
                "allow" => sp.allow = Some(v.to_string()),
                "flaky" => {
                    let p: Vec<u64> = v.split(':').filter_map(|x| x.parse().ok()).collect();
                    if p.len() == 3 {
                        sp.flaky = Some((p[0], p[1], p[2]));
                    }
                }
                _ => {}
            }
        }
        sp
    }
    pub fn to_arg(&self) -> String {
        let mut v = vec![format!(
            "st={}",
            if self.st.is_empty() { "none" } else { &self.st }
        )];
        if let Some(f) = &self.fault {
            v.push(format!("fault={f}"));
        }
        if self.delay_ms > 0 {
            v.push(format!("delay={}", self.delay_ms));
        }
        if let Some((a, b, c)) = self.flaky {
            v.push(format!("flaky={a}:{b}:{c}"));
        }
        if self.noerr {
            v.push("noerr=1".into());
        }
        if self.defmode {
            v.push("defmode=1".into());
        }
        if let Some(a) = &self.argmark {
            v.push(format!("argmark={a}"));
        }
        if let Some(a) = &self.allow {
            v.push(format!("allow={a}"));
        }
        v.join(",")
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Point {
    Start,
    Open,
    Render,
    Search,
    Ping,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Abort,
    Segv,
    Hang,
    Busy,
    Exit0,
    Half,
    Trickle,
    Big,
    WrongVer,
    WrongKind,
    UnknownId,
    DupId,
    Len4G,
    Garbage,
    NoCancel,
}

impl Act {
    fn before_answer(self) -> bool {
        matches!(
            self,
            Act::Abort | Act::Segv | Act::Hang | Act::Busy | Act::Exit0
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct Fault {
    point: Point,
    n: u32,
    act: Act,
}

impl Fault {
    fn parse(s: &str) -> Option<Fault> {
        let (p, a) = s.split_once(':')?;
        let (pn, n) = match p.split_once('@') {
            Some((a, b)) => (a, b.parse().ok()?),
            None => (p, if p == "search" { 3 } else { 1 }),
        };
        let point = match pn {
            "start" => Point::Start,
            "open" => Point::Open,
            "render" => Point::Render,
            "search" => Point::Search,
            "ping" => Point::Ping,
            _ => return None,
        };
        let act = match a {
            "abort" => Act::Abort,
            "segv" => Act::Segv,
            "hang" => Act::Hang,
            "busy" => Act::Busy,
            "exit0" => Act::Exit0,
            "half" => Act::Half,
            "trickle" => Act::Trickle,
            "big" => Act::Big,
            "wrongver" => Act::WrongVer,
            "wrongkind" => Act::WrongKind,
            "unknownid" => Act::UnknownId,
            "dupid" => Act::DupId,
            "len4g" => Act::Len4G,
            "garbage" => Act::Garbage,
            "nocancel" => Act::NoCancel,
            _ => return None,
        };
        Some(Fault { point, n, act })
    }
}

fn stall_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn act_now(a: Act) {
    match a {
        Act::Abort => {
            crate::crashgate::child_check("abort");
            std::process::abort()
        }
        Act::Segv => {
            crate::crashgate::child_check("segv");
            // a real invalid access (an access violation on Windows, SIGSEGV elsewhere)
            unsafe { std::ptr::write_volatile(std::ptr::null_mut::<u8>(), 1) };
            stall_forever()
        }
        Act::Hang => stall_forever(),
        Act::Busy => loop {
            std::hint::black_box(0u64);
        },
        Act::Exit0 => std::process::exit(0),
        _ => {}
    }
}

fn trunc_utf8(s: &str, max: usize) -> &str {
    let mut n = s.len().min(max);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

fn send_answer(w: &mut impl Write, act: Option<Act>, kind: u8, id: u32, payload: &[u8]) {
    let good = encode(kind, id, payload);
    match act {
        None => {
            let _ = w.write_all(&good);
        }
        Some(Act::Half) => {
            let _ = w.write_all(&good[..good.len() / 2]);
            let _ = w.flush();
            stall_forever()
        }
        Some(Act::Trickle) => {
            for b in &good {
                if w.write_all(&[*b]).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Some(Act::Big) => {
            let mut h = (6 + (64u32 << 20)).to_le_bytes().to_vec();
            h.extend_from_slice(&[VERSION, kind]);
            h.extend_from_slice(&id.to_le_bytes());
            let _ = w.write_all(&h);
            let z = vec![0u8; 65536];
            while w.write_all(&z).is_ok() {}
        }
        Some(Act::WrongVer) => {
            let mut b = good;
            b[4] = 2;
            let _ = w.write_all(&b);
        }
        Some(Act::WrongKind) => {
            let _ = w.write_all(&encode(A_CANCELLED, id, &[0u8; 20]));
        }
        Some(Act::UnknownId) => {
            let _ = w.write_all(&encode(kind, id.wrapping_add(1000), payload));
        }
        Some(Act::DupId) => {
            let mut b = good.clone();
            b.extend_from_slice(&good);
            let _ = w.write_all(&b);
        }
        Some(Act::Len4G) => {
            let mut b = good;
            b[..4].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
            let _ = w.write_all(&b[..HEADER]);
        }
        Some(Act::Garbage) => {
            let g: Vec<u8> = (0..64u8).map(|i| 0xDE ^ i.wrapping_mul(37)).collect();
            let _ = w.write_all(&g);
        }
        Some(_) => {
            let _ = w.write_all(&good);
        }
    }
    let _ = w.flush();
}

fn err_payload(kind: u8, text: &str) -> Vec<u8> {
    let mut v = vec![kind];
    v.extend_from_slice(trunc_utf8(&clean(text), ERR_MSG_MAX).as_bytes());
    v
}

fn err_kind(text: &str) -> u8 {
    if text.contains("assword") {
        E_PASSWORD
    } else if text.contains("ormat") {
        E_FORMAT
    } else {
        E_FAILED
    }
}

type Req3 = (u8, u32, Vec<u8>);

enum SearchEnd {
    Done(Vec<u8>),
    Cancelled(Vec<u8>),
    Failed(String),
}

fn search_paged(
    doc: &Doc<'_>,
    query: &str,
    id: u32,
    fault: Option<Fault>,
    rx: &mpsc::Receiver<Req3>,
    w: &mut impl Write,
) -> SearchEnd {
    let pages = doc.pages().len() as u32;
    let step = (pages / 100).max(1);
    let ignore_cancel = fault.is_some_and(|f| f.act == Act::NoCancel);
    let options = PdfSearchOptions::new();
    let (mut total, mut pairs) = (0u32, Vec::<(u32, u32)>::new());
    let (mut max_ns, t0) = (0u64, Instant::now());
    for (i, page) in doc.pages().iter().enumerate() {
        let i = i as u32;
        if let Some(f) = fault
            && f.point == Point::Search
            && f.n == i
            && f.act.before_answer()
        {
            act_now(f.act);
        }
        let tp = Instant::now();
        let n = match page.text().and_then(|t| {
            t.search(query, &options)
                .map(|s| s.iter(PdfSearchDirection::SearchForward).count() as u32)
        }) {
            Ok(n) => n,
            Err(e) => return SearchEnd::Failed(e.to_string()),
        };
        max_ns = max_ns.max(tp.elapsed().as_nanos() as u64);
        if n > 0 {
            pairs.push((i, n));
            total += n;
        }
        if (i + 1).is_multiple_of(step) || i + 1 == pages {
            let mut p = (i + 1).to_le_bytes().to_vec();
            p.extend_from_slice(&pages.to_le_bytes());
            let _ = w.write_all(&encode(A_PROGRESS, id, &p));
            let _ = w.flush();
        }
        if !ignore_cancel {
            while let Ok((k, _, p)) = rx.try_recv() {
                if k == K_CANCEL
                    && p.len() == 4
                    && u32::from_le_bytes([p[0], p[1], p[2], p[3]]) == id
                {
                    let mut c = (i + 1).to_le_bytes().to_vec();
                    c.extend_from_slice(&max_ns.to_le_bytes());
                    c.extend_from_slice(&(t0.elapsed().as_nanos() as u64).to_le_bytes());
                    return SearchEnd::Cancelled(c);
                }
            }
        }
    }
    let mut v = (t0.elapsed().as_nanos() as u64).to_le_bytes().to_vec();
    v.extend_from_slice(&max_ns.to_le_bytes());
    v.extend_from_slice(&total.to_le_bytes());
    v.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
    for (p, c) in pairs {
        v.extend_from_slice(&p.to_le_bytes());
        v.extend_from_slice(&c.to_le_bytes());
    }
    SearchEnd::Done(v)
}

// ------------------------------------------------------------------------------------------------
// The child
// ------------------------------------------------------------------------------------------------

/// What the system part of the child did before the first request.
#[derive(Default)]
pub struct Boot {
    pub lines: Vec<String>,
    /// (form id, wire result, detail) of the self-test forms that were run, and the time they took in all (ns)
    pub forms: Vec<(String, String)>,
    pub forms_ns: u64,
    pub apply_ns: u64,
}

pub fn child_entry(args: &[String], spec: &str) -> ! {
    let t_main = mono_ns();
    let sp = Spec::parse(spec);
    let fault = sp.fault.as_deref().and_then(Fault::parse);
    let mut hello = String::new();
    if let Some(a) = &sp.allow {
        crate::crashgate::adopt(a);
    }
    // S4c: the default error mode (Windows) instead of the opt-out
    if sp.defmode {
        hello.push_str(&format!("CORE\t{}\n", clean(&plat::defmode())));
    }
    // crash-report opt-out first, before PDFium is loaded and before any document
    if sp.noerr {
        hello.push_str(&format!("CORE\t{}\n", clean(&plat::noerr())));
    }
    let (mut r, mut w) = plat::child_io(args);
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(_) => std::process::exit(6),
    };
    let load_ns = t_main.elapsed_ns_since();
    let boot = plat::boot(args, &sp.st);
    hello.push_str(&format!(
        "LOAD\t{load_ns}\nAPPLY\t{}\nRESTRICT\t{}\n",
        boot.apply_ns,
        clean(&boot.lines.join(" | "))
    ));
    for (id, v) in &boot.forms {
        hello.push_str(&format!("{id}\t{}\n", clean(v)));
    }
    hello.push_str(&format!(
        "SELFTESTS\t{}\nREADY\t{}\n",
        boot.forms_ns,
        mono_ns().saturating_sub(t_main)
    ));
    if let Some(f) = fault.filter(|f| f.point == Point::Start) {
        if f.act.before_answer() {
            act_now(f.act);
        }
        send_answer(
            &mut w,
            Some(f.act),
            A_OK,
            0,
            trunc_utf8(&hello, HELLO_MAX - 64).as_bytes(),
        );
        stall_forever();
    }
    send_answer(
        &mut w,
        None,
        A_OK,
        0,
        trunc_utf8(&hello, HELLO_MAX - 64).as_bytes(),
    );
    // the requests arrive on a thread of their own, so that a search can look for a Cancel between pages
    let (tx, rx) = mpsc::channel::<Req3>();
    std::thread::spawn(move || {
        while let Ok(q) = read_request(&mut r) {
            if tx.send(q).is_err() {
                return;
            }
        }
        std::process::exit(0);
    });
    let base_doc = plat::child_doc(args);
    let mut flaky = sp.flaky.map(|(seed, den, generation)| {
        (
            Rng((seed ^ (generation + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1),
            den,
        )
    });
    let delay = (sp.delay_ms > 0).then(|| Duration::from_millis(sp.delay_ms));
    let mut doc: Option<Doc<'_>> = None;
    let mut counts = [0u32; 16];
    loop {
        let Ok((kind, id, payload)) = rx.recv() else {
            std::process::exit(0)
        };
        counts[(kind as usize).min(15)] += 1;
        let count = counts[(kind as usize).min(15)];
        let point = match kind {
            K_OPEN => Some(Point::Open),
            K_RENDER => Some(Point::Render),
            K_SEARCH => Some(Point::Search),
            K_PING => Some(Point::Ping),
            _ => None,
        };
        let fnow =
            fault.filter(|f| Some(f.point) == point && (f.point == Point::Search || f.n == count));
        if kind == K_RENDER
            && let Some((rng, den)) = flaky.as_mut()
            && rng.below(*den) == 0
        {
            act_now(Act::Abort);
        }
        if let Some(f) = fnow
            && f.point != Point::Search
            && f.act.before_answer()
        {
            act_now(f.act);
        }
        let ans_act = fnow
            .map(|f| f.act)
            .filter(|a| !a.before_answer() && *a != Act::NoCancel);
        match kind {
            K_OPEN => {
                let pw = String::from_utf8_lossy(&payload).into_owned();
                let f = match base_doc.try_clone() {
                    Ok(f) => f,
                    Err(e) => {
                        send_answer(
                            &mut w,
                            ans_act,
                            A_ERROR,
                            id,
                            &err_payload(E_FAILED, &format!("document handle: {e}")),
                        );
                        continue;
                    }
                };
                let t0 = Instant::now();
                match open_core_pw(
                    &pdfium,
                    f,
                    if pw.is_empty() {
                        None
                    } else {
                        Some(pw.as_str())
                    },
                ) {
                    Ok((d, sizes)) => {
                        let mut p = (t0.elapsed().as_nanos() as u64).to_le_bytes().to_vec();
                        p.extend_from_slice(&(sizes.len() as u32).to_le_bytes());
                        for (a, b) in sizes {
                            p.extend_from_slice(&a.to_bits().to_le_bytes());
                            p.extend_from_slice(&b.to_bits().to_le_bytes());
                        }
                        doc = Some(d);
                        send_answer(&mut w, ans_act, A_OK, id, &p);
                    }
                    Err(e) => {
                        send_answer(&mut w, ans_act, A_ERROR, id, &err_payload(err_kind(&e), &e))
                    }
                }
            }
            K_RENDER => {
                let mut rd = Rd { b: &payload, p: 0 };
                let (Some(page), Some(bucket), Some(fmt)) = (rd.u32(), rd.u16(), rd.u8()) else {
                    send_answer(
                        &mut w,
                        ans_act,
                        A_ERROR,
                        id,
                        &err_payload(E_BAD_REQUEST, "bad render request"),
                    );
                    continue;
                };
                let Some(d) = doc.as_ref() else {
                    send_answer(
                        &mut w,
                        ans_act,
                        A_ERROR,
                        id,
                        &err_payload(E_NO_DOCUMENT, "no document open"),
                    );
                    continue;
                };
                match render_core(d, page, bucket) {
                    Ok((iw, ih, rgba, render_ns)) => {
                        let (data, enc_ns) = if fmt == 1 {
                            let t0 = Instant::now();
                            match encode_png(&rgba, iw, ih) {
                                Ok(p) => (p, t0.elapsed().as_nanos() as u64),
                                Err(e) => {
                                    send_answer(
                                        &mut w,
                                        ans_act,
                                        A_ERROR,
                                        id,
                                        &err_payload(E_FAILED, &e),
                                    );
                                    continue;
                                }
                            }
                        } else {
                            (rgba, 0)
                        };
                        let mut p = render_ns.to_le_bytes().to_vec();
                        p.extend_from_slice(&enc_ns.to_le_bytes());
                        p.extend_from_slice(&iw.to_le_bytes());
                        p.extend_from_slice(&ih.to_le_bytes());
                        p.extend_from_slice(&data);
                        if let Some(dl) = delay {
                            std::thread::sleep(dl);
                        }
                        send_answer(&mut w, ans_act, A_OK, id, &p);
                    }
                    Err(e) => send_answer(&mut w, ans_act, A_ERROR, id, &err_payload(E_FAILED, &e)),
                }
            }
            K_SEARCH => {
                let q = String::from_utf8_lossy(&payload).into_owned();
                let Some(d) = doc.as_ref() else {
                    send_answer(
                        &mut w,
                        ans_act,
                        A_ERROR,
                        id,
                        &err_payload(E_NO_DOCUMENT, "no document open"),
                    );
                    continue;
                };
                match search_paged(d, &q, id, fnow, &rx, &mut w) {
                    SearchEnd::Done(p) => send_answer(&mut w, ans_act, A_OK, id, &p),
                    SearchEnd::Cancelled(p) => send_answer(&mut w, None, A_CANCELLED, id, &p),
                    SearchEnd::Failed(e) => {
                        send_answer(&mut w, ans_act, A_ERROR, id, &err_payload(E_FAILED, &e))
                    }
                }
            }
            K_TEXT | K_LINKS | K_OUTLINE => {
                let Some(d) = doc.as_ref() else {
                    send_answer(
                        &mut w,
                        ans_act,
                        A_ERROR,
                        id,
                        &err_payload(E_NO_DOCUMENT, "no document open"),
                    );
                    continue;
                };
                let page = Rd { b: &payload, p: 0 }.u32().unwrap_or(0);
                let a = match kind {
                    K_TEXT => text_digest(d, page),
                    K_LINKS => links_digest(d, page),
                    _ => outline_digest(d),
                };
                match a {
                    Ok(t) => send_answer(&mut w, ans_act, A_OK, id, t.as_bytes()),
                    Err(e) => send_answer(&mut w, ans_act, A_ERROR, id, &err_payload(E_FAILED, &e)),
                }
            }
            K_CLOSE => {
                doc = None;
                send_answer(&mut w, ans_act, A_OK, id, &[]);
            }
            K_PING => send_answer(&mut w, ans_act, A_OK, id, &[]),
            K_CANCEL => {}
            K_QUIT => std::process::exit(0),
            _ => send_answer(
                &mut w,
                None,
                A_ERROR,
                id,
                &err_payload(E_BAD_REQUEST, "unknown request"),
            ),
        }
    }
}

/// `t_main.elapsed_ns_since()`: nanoseconds from an earlier `mono_ns()` reading to now
trait SinceNs {
    fn elapsed_ns_since(self) -> u64;
}

impl SinceNs for u64 {
    fn elapsed_ns_since(self) -> u64 {
        mono_ns().saturating_sub(self)
    }
}

// ------------------------------------------------------------------------------------------------
// The supervisor
// ------------------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct SupCfg {
    pub run: String,
    pub spec: Spec,
    pub watchdog: Duration,
    pub open_deadline: Duration,
    pub start_deadline: Duration,
    pub grace: Duration,
    /// policy A: restarts one document may use
    pub cap: u32,
    /// policy B instead of A: a memory of requests that failed on two children, and a cap on consecutive failures
    pub policy_b: bool,
    pub consec_cap: u32,
    /// the fault of `spec` goes to every child (true) or to the first only
    pub persistent: bool,
}

impl SupCfg {
    pub fn new(run: &str) -> SupCfg {
        SupCfg {
            run: run.into(),
            spec: Spec {
                st: "none".into(),
                ..Spec::default()
            },
            watchdog: Duration::from_millis(1000),
            open_deadline: Duration::from_millis(5000),
            start_deadline: Duration::from_millis(20000),
            grace: Duration::from_millis(200),
            cap: 1_000_000,
            policy_b: false,
            consec_cap: 3,
            persistent: false,
        }
    }
}

enum Chunk {
    Data(Vec<u8>),
    Eof(String),
}

struct Chd {
    proc_: Box<dyn Proc>,
    to: Box<dyn Write + Send>,
    rx: mpsc::Receiver<Chunk>,
    dec: Decoder,
}

#[derive(Debug)]
enum Fail {
    Eof(String),
    Timeout,
    Grace,
    Violation(Violation),
    Io(String),
}

impl Fail {
    fn text(&self) -> String {
        match self {
            Fail::Eof(e) => format!("end of channel ({e})"),
            Fail::Timeout => "watchdog".into(),
            Fail::Grace => "grace expired".into(),
            Fail::Violation(v) => format!("violation: {v}"),
            Fail::Io(e) => format!("i/o: {e}"),
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Tl {
    pub t0: u64,
    pub detected: Option<u64>,
    pub gone: Option<u64>,
    pub ready: Option<u64>,
    pub delivered: Option<u64>,
    pub finished: u64,
    pub how: String,
    pub attempts: u32,
    pub from_memory: bool,
}

pub enum SupErr {
    ChildFailed(String),
    Refused,
    BadRequest(String),
}

pub struct Outcome {
    pub result: Result<Frame, SupErr>,
    pub tl: Tl,
}

impl Outcome {
    pub fn text(&self) -> String {
        match &self.result {
            Ok(f) if f.kind == A_ERROR => "error answer".into(),
            Ok(_) => "answer".into(),
            Err(SupErr::ChildFailed(m)) => format!("ChildFailed ({m})"),
            Err(SupErr::Refused) => "Refused".into(),
            Err(SupErr::BadRequest(m)) => format!("BadRequest ({m})"),
        }
    }
    pub fn delivered(&self) -> bool {
        matches!(&self.result, Ok(f) if f.kind != A_ERROR)
    }
}

struct StopPlan {
    after: Duration,
    grace: Duration,
    sent_at: Option<Instant>,
    t_stop: u64,
}

#[derive(Default, Debug)]
pub struct StopResult {
    pub how: String,
    pub t_start: u64,
    pub t_stop: u64,
    pub t_answer: u64,
    pub t_ready: u64,
    pub pages_done: u32,
}

pub struct Sup<'h> {
    host: &'h dyn Host,
    doc: PathBuf,
    pub cfg: SupCfg,
    chd: Option<Chd>,
    table: Table,
    next_id: u32,
    opened: Option<Option<String>>,
    pub started: u32,
    pub restarts: u32,
    pub refused: bool,
    pub kills: u32,
    pub last_hello: String,
    pub last_start_ns: u64,
    /// every child's process id, for the check that none is left
    pub pids: Vec<u32>,
    memory: HashSet<String>,
    consec: u32,
}

fn req_key(req: &Req) -> String {
    match req {
        Req::Render { page, bucket, png } => format!("render:{page}:{bucket}:{png}"),
        Req::Search { query } => format!("search:{query}"),
        Req::Text { page } => format!("text:{page}"),
        Req::Links { page } => format!("links:{page}"),
        Req::Open { .. } => "open".into(),
        Req::Outline => "outline".into(),
        Req::Close => "close".into(),
        Req::Ping => "ping".into(),
    }
}

impl<'h> Sup<'h> {
    pub fn new(host: &'h dyn Host, doc: &Path, cfg: SupCfg) -> Sup<'h> {
        Sup {
            host,
            doc: doc.to_path_buf(),
            cfg,
            chd: None,
            table: Table::new(),
            next_id: 1,
            opened: None,
            started: 0,
            restarts: 0,
            refused: false,
            kills: 0,
            last_hello: String::new(),
            last_start_ns: 0,
            pids: Vec::new(),
            memory: HashSet::new(),
            consec: 0,
        }
    }

    fn spawn(&mut self) -> Result<(), Fail> {
        self.host.drain();
        let generation = self.started;
        let mut spec = self.cfg.spec.clone();
        if !(self.cfg.persistent || generation == 0) {
            spec.fault = None;
        }
        if let Some((a, b, _)) = spec.flaky {
            spec.flaky = Some((a, b, u64::from(generation)));
        }
        if let Some(f) = &spec.fault {
            crate::crashgate::parent_check("an S4b supervisor", f, spec.noerr);
        }
        if spec.flaky.is_some() {
            crate::crashgate::parent_check(
                "an S4b supervisor (intermittent crash)",
                "flaky:abort",
                spec.noerr,
            );
        }
        spec.allow = crate::crashgate::allowance();
        let sp = self
            .host
            .spawn(&self.cfg.run, &spec.to_arg(), &self.doc)
            .map_err(Fail::Io)?;
        let pid = sp.proc_.pid();
        self.pids.push(pid);
        let (tx, rx) = mpsc::channel::<Chunk>();
        let mut from = sp.from;
        std::thread::spawn(move || {
            let mut b = vec![0u8; 64 * 1024];
            loop {
                match from.read(&mut b) {
                    Ok(0) => {
                        let _ = tx.send(Chunk::Eof("end of file".into()));
                        return;
                    }
                    Ok(n) => {
                        if tx.send(Chunk::Data(b[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Chunk::Eof(e.to_string()));
                        return;
                    }
                }
            }
        });
        self.started += 1;
        self.table.new_child();
        self.table.expect_hello();
        self.chd = Some(Chd {
            proc_: sp.proc_,
            to: sp.to,
            rx,
            dec: Decoder::new(),
        });
        Ok(())
    }

    fn read_until_final(
        &mut self,
        id: u32,
        deadline: Duration,
        mut stop: Option<&mut StopPlan>,
    ) -> Result<Frame, Fail> {
        let started = Instant::now();
        let mut last = started;
        loop {
            let mut wait = deadline.saturating_sub(last.elapsed());
            let mut grace_phase = false;
            if let Some(sp) = stop.as_deref_mut() {
                match sp.sent_at {
                    None => {
                        let until = sp.after.saturating_sub(started.elapsed());
                        if until.is_zero() {
                            let cid = self.next_id;
                            self.next_id += 1;
                            let c = self.chd.as_mut().ok_or(Fail::Eof("no child".into()))?;
                            c.to.write_all(&encode(K_CANCEL, cid, &id.to_le_bytes()))
                                .and_then(|_| c.to.flush())
                                .map_err(|e| Fail::Io(e.to_string()))?;
                            self.table.mark_cancelled(id);
                            sp.sent_at = Some(Instant::now());
                            sp.t_stop = mono_ns();
                            continue;
                        }
                        wait = wait.min(until);
                    }
                    Some(t) => {
                        wait = sp.grace.saturating_sub(t.elapsed());
                        grace_phase = true;
                    }
                }
            }
            if wait.is_zero() {
                return Err(if grace_phase {
                    Fail::Grace
                } else {
                    Fail::Timeout
                });
            }
            let c = self.chd.as_mut().ok_or(Fail::Eof("no child".into()))?;
            let chunk = match c.rx.recv_timeout(wait) {
                Ok(x) => x,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Fail::Eof("reader ended".into()));
                }
            };
            let data = match chunk {
                Chunk::Data(d) => d,
                Chunk::Eof(e) => return Err(Fail::Eof(e)),
            };
            let frames = c
                .dec
                .feed(&data, &mut self.table)
                .map_err(Fail::Violation)?;
            let mut fin = None;
            for f in frames {
                last = Instant::now();
                if f.kind != A_PROGRESS && f.id == id {
                    fin = Some(f);
                }
            }
            if let Some(f) = fin {
                return Ok(f);
            }
        }
    }

    fn drain_trailing(&mut self) -> Result<(), Fail> {
        let Some(c) = self.chd.as_mut() else {
            return Ok(());
        };
        while let Ok(chunk) = c.rx.try_recv() {
            match chunk {
                Chunk::Data(d) => {
                    c.dec.feed(&d, &mut self.table).map_err(Fail::Violation)?;
                }
                Chunk::Eof(e) => return Err(Fail::Eof(e)),
            }
        }
        Ok(())
    }

    fn kill_reap(&mut self) -> String {
        let Some(c) = self.chd.take() else {
            return "no child".into();
        };
        c.proc_.kill();
        let gone = c.proc_.wait_exit(3000);
        self.kills += 1;
        format!(
            "{}{}",
            c.proc_.status(),
            if gone { "" } else { " (NOT gone after 3 s)" }
        )
    }

    fn send(&mut self, id: u32, req: &Req) -> Result<(), Fail> {
        let c = self.chd.as_mut().ok_or(Fail::Eof("no child".into()))?;
        c.to.write_all(&encode(req.kind(), id, &req.payload()))
            .and_then(|_| c.to.flush())
            .map_err(|e| Fail::Io(e.to_string()))
    }

    fn start_and_reopen(&mut self, req: &Req) -> Result<(), Fail> {
        let t0 = mono_ns();
        self.spawn()?;
        let hello = self.read_until_final(0, self.cfg.start_deadline, None)?;
        self.last_hello = String::from_utf8_lossy(&hello.payload).into_owned();
        self.last_start_ns = mono_ns() - t0;
        if let (Some(pw), false) = (self.opened.clone(), matches!(req, Req::Open { .. })) {
            let old = self.table.sizes.clone();
            let id = self.next_id;
            self.next_id += 1;
            let o = Req::Open { password: pw };
            self.table.expect(id, &o).map_err(Fail::Io)?;
            self.send(id, &o)?;
            let f = self.read_until_final(id, self.cfg.open_deadline, None)?;
            if f.kind != A_OK || (!old.is_empty() && old != self.table.sizes) {
                return Err(Fail::Io(
                    "the reopened document does not answer as before".into(),
                ));
            }
        }
        Ok(())
    }

    fn attempt(&mut self, req: &Req, tl: &mut Tl) -> Result<Frame, (Fail, Option<String>)> {
        if self.chd.is_none() {
            if self.started > 0 {
                if !self.cfg.policy_b && self.restarts >= self.cfg.cap {
                    self.refused = true;
                    return Err((Fail::Io("restart cap reached".into()), Some("cap".into())));
                }
                self.restarts += 1;
            }
            self.start_and_reopen(req).map_err(|f| (f, None))?;
            if tl.detected.is_some() {
                tl.ready = Some(mono_ns());
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        if let Err(m) = self.table.expect(id, req) {
            return Err((Fail::Io(m.clone()), Some(format!("bad:{m}"))));
        }
        self.send(id, req).map_err(|f| (f, None))?;
        let dl = if matches!(req, Req::Open { .. }) {
            self.cfg.open_deadline
        } else {
            self.cfg.watchdog
        };
        let f = self.read_until_final(id, dl, None).map_err(|f| (f, None))?;
        self.drain_trailing().map_err(|f| (f, None))?;
        Ok(f)
    }

    pub fn call(&mut self, req: &Req) -> Outcome {
        let mut tl = Tl {
            t0: mono_ns(),
            ..Tl::default()
        };
        if let Req::Open { password } = req {
            self.opened = Some(password.clone());
        }
        let key = req_key(req);
        if self.cfg.policy_b && !self.refused && self.memory.contains(&key) {
            tl.from_memory = true;
            tl.finished = mono_ns();
            return Outcome {
                result: Err(SupErr::ChildFailed("answered from memory".into())),
                tl,
            };
        }
        loop {
            if self.refused {
                tl.finished = mono_ns();
                return Outcome {
                    result: Err(SupErr::Refused),
                    tl,
                };
            }
            match self.attempt(req, &mut tl) {
                Ok(f) => {
                    tl.delivered = Some(mono_ns());
                    tl.finished = mono_ns();
                    self.consec = 0;
                    if matches!(req, Req::Close) {
                        self.opened = None;
                    }
                    return Outcome { result: Ok(f), tl };
                }
                Err((_, Some(tag))) if tag.starts_with("bad:") => {
                    tl.finished = mono_ns();
                    return Outcome {
                        result: Err(SupErr::BadRequest(tag[4..].to_string())),
                        tl,
                    };
                }
                Err((_, Some(_))) => continue,
                Err((fail, None)) => {
                    if tl.detected.is_none() {
                        tl.detected = Some(mono_ns());
                    }
                    let st = self.kill_reap();
                    if tl.gone.is_none() {
                        tl.gone = Some(mono_ns());
                    }
                    if tl.how.is_empty() {
                        tl.how = format!("{}; {st}", fail.text());
                    }
                    tl.attempts += 1;
                    if tl.attempts >= 2 {
                        if self.cfg.policy_b {
                            self.memory.insert(key);
                            self.consec += 1;
                            if self.consec >= self.cfg.consec_cap {
                                self.refused = true;
                            }
                        }
                        tl.finished = mono_ns();
                        return Outcome {
                            result: Err(SupErr::ChildFailed(fail.text())),
                            tl,
                        };
                    }
                }
            }
        }
    }

    /// A search that the caller stops `stop_after` into it: first the cooperative way, then, if nothing arrives within
    /// the grace, the kill, a new child and the reopen. Not an error, not counted toward a cap.
    pub fn search_stop(&mut self, query: &str, stop_after: Duration) -> StopResult {
        let mut s = StopResult::default();
        let ping = self.call(&Req::Ping);
        if !ping.delivered() {
            s.how = "no child".into();
            return s;
        }
        let req = Req::Search {
            query: query.to_string(),
        };
        let id = self.next_id;
        self.next_id += 1;
        if self.table.expect(id, &req).is_err() || self.send(id, &req).is_err() {
            s.how = "could not send".into();
            return s;
        }
        s.t_start = mono_ns();
        let mut plan = StopPlan {
            after: stop_after,
            grace: self.cfg.grace,
            sent_at: None,
            t_stop: 0,
        };
        let r = self.read_until_final(id, self.cfg.watchdog, Some(&mut plan));
        s.t_stop = plan.t_stop;
        match r {
            Ok(f) if f.kind == A_CANCELLED => {
                s.how = "cancelled".into();
                s.t_answer = mono_ns();
                if f.payload.len() >= 4 {
                    s.pages_done = u32::from_le_bytes([
                        f.payload[0],
                        f.payload[1],
                        f.payload[2],
                        f.payload[3],
                    ]);
                }
            }
            Ok(f) => {
                s.how = if f.kind != A_OK {
                    "error answer"
                } else if plan.sent_at.is_some() {
                    "completed (the child had not looked at the Cancel) inside the grace"
                } else {
                    "completed before the stop"
                }
                .into();
                s.t_answer = mono_ns();
            }
            Err(Fail::Grace) => {
                s.how = "killed after the grace".into();
                self.kill_reap();
                s.t_answer = mono_ns();
                if self.start_and_reopen(&Req::Ping).is_err() {
                    s.how = "killed; restart failed".into();
                    self.kill_reap();
                    return s;
                }
            }
            Err(f) => {
                s.how = format!("failed: {}", f.text());
                self.kill_reap();
                return s;
            }
        }
        let p = self.call(&Req::Ping);
        s.t_ready = if p.delivered() { mono_ns() } else { 0 };
        s
    }
}

impl Drop for Sup<'_> {
    fn drop(&mut self) {
        self.kill_reap();
    }
}

// ------------------------------------------------------------------------------------------------
// Helpers of the drivers
// ------------------------------------------------------------------------------------------------

fn ms_of(ns: u64) -> f64 {
    ns as f64 / 1e6
}

fn stats(v: &[f64]) -> String {
    if v.is_empty() {
        return "-".into();
    }
    let mut x = v.to_vec();
    let (med, lo, hi) = pct(&mut x);
    format!("{med:.2} ({lo:.2}-{hi:.2}; n={})", v.len())
}

const PNG1: Req = Req::Render {
    page: 0,
    bucket: 100,
    png: true,
};

fn open_req() -> Req {
    Req::Open { password: None }
}

fn digest(o: &Outcome) -> String {
    let Ok(f) = &o.result else {
        return format!("no answer ({})", o.text());
    };
    let p = &f.payload;
    if f.kind == A_ERROR {
        return format!(
            "error {}",
            String::from_utf8_lossy(p.get(1..).unwrap_or(&[]))
        );
    }
    if p.len() >= 24 {
        format!(
            "{}x{} {:016x}",
            u32::from_le_bytes(p[16..20].try_into().unwrap_or([0; 4])),
            u32::from_le_bytes(p[20..24].try_into().unwrap_or([0; 4])),
            hash_bytes(&p[24..])
        )
    } else {
        "ok".into()
    }
}

fn section<F: FnOnce() + std::panic::UnwindSafe>(name: &str, f: F) {
    let t = Instant::now();
    if std::panic::catch_unwind(f).is_err() {
        println!("ANOMALY: the section `{name}` panicked");
    }
    println!("(section `{name}` took {:.1} s)", t.elapsed().as_secs_f64());
}

// ------------------------------------------------------------------------------------------------
// Drivers
// ------------------------------------------------------------------------------------------------

/// 1: detection and recovery per fault, digests against an undisturbed run
fn faults(h: &dyn Host, run: &str, o: &Opts) {
    println!(
        "\n== S4b 1: detection and recovery per fault (run {run}; text-100; one tile request at scale 1.0 as PNG; watchdog 200 ms; the fault is in the first child only; n = {} per row) ==",
        o.n
    );
    println!(
        "detected = the supervisor knows the child failed; gone = killed and reaped (the process handle signalled); ready = a new child is up and the document reopened; delivered = the tile arrived after the retry. All times ms after the request was sent."
    );
    let doc = h.doc("text-100");
    let control = {
        let mut s = Sup::new(h, &doc, SupCfg::new(run));
        let _ = s.call(&open_req());
        let o1 = s.call(&PNG1);
        digest(&o1)
    };
    println!("undisturbed tile: {control}");
    for spec in [
        "render:abort",
        "render:segv",
        "render:exit0",
        "render:hang",
        "render:half",
        "render:garbage",
        "render:len4g",
        "render:wrongver",
    ] {
        let (mut det, mut gone, mut ready, mut del) = (vec![], vec![], vec![], vec![]);
        let (mut how, mut eq) = (String::new(), 0);
        let mut found: BTreeMap<String, usize> = BTreeMap::new();
        for _ in 0..o.n {
            let mut cfg = SupCfg::new(run);
            cfg.watchdog = Duration::from_millis(200);
            cfg.spec.fault = Some(spec.into());
            let mut s = Sup::new(h, &doc, cfg);
            let _ = s.call(&open_req());
            let out = s.call(&PNG1);
            let t0 = out.tl.t0;
            if let Some(x) = out.tl.detected {
                det.push(ms_of(x - t0));
            }
            if let Some(x) = out.tl.gone {
                gone.push(ms_of(x - t0));
            }
            if let Some(x) = out.tl.ready {
                ready.push(ms_of(x - t0));
            }
            if let Some(x) = out.tl.delivered {
                del.push(ms_of(x - t0));
            }
            if how.is_empty() {
                how = out.tl.how.clone();
            }
            let k: String = out
                .tl
                .how
                .split(';')
                .next()
                .unwrap_or("")
                .chars()
                .take(40)
                .collect();
            *found.entry(k).or_default() += 1;
            if digest(&out) == control {
                eq += 1;
            }
        }
        println!(
            "  {spec:<16} detected {} | gone {} | ready {} | delivered {} | digest equal to the undisturbed tile: {eq} of {} | first run: {} | found by, all runs: {}",
            stats(&det),
            stats(&gone),
            stats(&ready),
            stats(&del),
            o.n,
            how,
            found
                .iter()
                .map(|(k, c)| format!("{k} x{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

/// 2: crash behaviour with and without the child's own opt-out
fn crash(h: &dyn Host, run: &str, o: &Opts) {
    println!(
        "\n== S4b 2: crash behaviour with and without the child's own opt-out (run {run}; the fault `render:abort` and `render:segv` in the first child; n = {} per cell) ==",
        o.n.max(10)
    );
    println!("opt-out of the child: {}", plat::noerr_text());
    {
        // what the opt-out calls returned in the child (the hello of a child that has the switch on)
        let mut cfg = SupCfg::new(run);
        cfg.spec.noerr = true;
        let mut s = Sup::new(h, &h.doc("text-100"), cfg);
        let _ = s.call(&open_req());
        for l in s.last_hello.lines().filter(|l| l.starts_with("CORE")) {
            println!(
                "what the opt-out calls returned in the child: {}",
                trunc_utf8(l, 400)
            );
        }
    }
    let before = plat::report_dirs();
    let n = o.n.max(10);
    let doc = h.doc("text-100");
    let mut res: BTreeMap<(String, bool), (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    let mut hows: BTreeMap<(String, bool, String), usize> = BTreeMap::new();
    for _ in 0..n {
        for act in ["abort", "segv"] {
            for noerr in [true, false] {
                let mut cfg = SupCfg::new(run);
                cfg.watchdog = Duration::from_millis(5000);
                cfg.spec.fault = Some(format!("render:{act}"));
                cfg.spec.noerr = noerr;
                let mut s = Sup::new(h, &doc, cfg);
                let _ = s.call(&open_req());
                let out = s.call(&PNG1);
                let how: String = out
                    .tl
                    .how
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(40)
                    .collect();
                *hows.entry((act.to_string(), noerr, how)).or_default() += 1;
                let e = res.entry((act.to_string(), noerr)).or_default();
                if let (Some(d), Some(v)) = (out.tl.detected, out.tl.delivered) {
                    e.0.push(ms_of(d - out.tl.t0));
                    e.1.push(ms_of(v - out.tl.t0));
                }
            }
        }
    }
    for ((act, noerr), (det, del)) in &res {
        println!(
            "  {act} opt-out {}: crash detected after (ms) {} ; tile delivered after the retry (ms) {}",
            if *noerr { "ON " } else { "off" },
            stats(det),
            stats(del)
        );
    }
    for ((act, noerr, how), c) in &hows {
        println!(
            "  {act} opt-out {}: {c} of {n} crashes were found by: {how}",
            if *noerr { "ON " } else { "off" }
        );
    }
    let after = plat::report_dirs();
    println!(
        "crash-report folders, names and sizes only, before and after the series (read-only; these are the only reads outside the scratch world):"
    );
    for (dir, b) in &before {
        let a = after
            .iter()
            .find(|(d, _)| d == dir)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let new: Vec<&(String, u64)> = a.iter().filter(|x| !b.contains(x)).collect();
        println!(
            "  {}: before {} entries, after {} entries; new or changed: {}",
            dir.display(),
            b.len(),
            a.len(),
            if new.is_empty() {
                "none".to_string()
            } else {
                new.iter()
                    .take(12)
                    .map(|(n, s)| format!("{n} ({s} bytes)"))
                    .collect::<Vec<_>>()
                    .join("; ")
            }
        );
    }
}

/// 3: many restarts, the cap, the profile cost
fn restarts(h: &dyn Host, run: &str, o: &Opts) {
    println!(
        "\n== S4b 3: kill-and-restart cycles with a document open (run {run}; each cycle: the child is killed from outside, then the next tile request detects, reaps, starts, reopens and retries) =="
    );
    let doc = h.doc("text-100");
    let mut cfg = SupCfg::new(run);
    cfg.cap = 1_000_000;
    let mut s = Sup::new(h, &doc, cfg);
    let _ = s.call(&open_req());
    let _ = s.call(&PNG1);
    let (h0, m0) = (plat::own_handles(), plat::own_memory());
    let mut times = Vec::new();
    let (mut first, mut second) = (vec![], vec![]);
    let mut digests: BTreeMap<String, usize> = BTreeMap::new();
    for i in 0..o.cycles {
        if let Some(c) = s.chd.as_ref() {
            c.proc_.kill();
            c.proc_.wait_exit(3000);
        }
        let out = s.call(&PNG1);
        *digests.entry(digest(&out)).or_default() += 1;
        let t = ms_of(out.tl.finished - out.tl.t0);
        times.push(t);
        if i < o.cycles / 2 {
            first.push(t);
        } else {
            second.push(t);
        }
    }
    let (h1, m1) = (plat::own_handles(), plat::own_memory());
    println!("cycles: {}", o.cycles);
    println!("time per cycle, ms: {}", stats(&times));
    println!(
        "first half: {} ; second half: {}",
        stats(&first),
        stats(&second)
    );
    println!("parent's open handles/descriptors: before {h0}, after {h1}");
    println!("parent's memory: before: {m0}");
    println!("parent's memory: after:  {m1}");
    println!(
        "answers of the {} recovered tiles: {} distinct ({:?}); restarts counted {}; children started {}",
        o.cycles,
        digests.len(),
        digests.values().collect::<Vec<_>>(),
        s.restarts,
        s.started
    );
    let pids = s.pids.clone();
    drop(s);
    let alive: Vec<u32> = pids
        .iter()
        .copied()
        .filter(|p| plat::pid_alive(*p))
        .collect();
    println!(
        "children started in all {}; still alive after the supervisor was dropped: {} {:?}",
        pids.len(),
        alive.len(),
        alive
    );
    println!(
        "parent's open handles/descriptors after the drop: {}",
        plat::own_handles()
    );
    // the cap
    for (cap, spec) in [(3u32, "render:abort"), (3, "render:hang")] {
        let mut cfg = SupCfg::new(run);
        cfg.watchdog = Duration::from_millis(300);
        cfg.cap = cap;
        cfg.spec.fault = Some(spec.into());
        cfg.persistent = true;
        let mut s = Sup::new(h, &doc, cfg);
        let _ = s.call(&open_req());
        println!("\nrestart cap {cap}, the fault `{spec}` in every child:");
        for k in 1..=6 {
            let out = s.call(&PNG1);
            println!(
                "  request {k}: {} ; children started so far {}; restarts counted {}; refused {}",
                out.text(),
                s.started,
                s.restarts,
                s.refused
            );
        }
    }
    h.extras("restarts", o);
}

/// 5: Stop on a running search
fn stop(h: &dyn Host, run: &str, o: &Opts) {
    println!(
        "\n== S4b 5: Stop on a running search (run {run}; text-1000; query \"Page\"; Stop 30 ms after the search started; watchdog 5000 ms; n = {} per row) ==",
        o.n
    );
    let doc = h.doc("text-1000");
    for (label, spec) in [
        (
            "cooperative (the child looks for the Cancel between pages)",
            None,
        ),
        (
            "the child does not look at the Cancel (kill after the grace)",
            Some("search:nocancel"),
        ),
    ] {
        for grace in [50u64, 200, 1000] {
            let (mut cancelled, mut ready) = (vec![], vec![]);
            let mut hows: BTreeMap<String, usize> = BTreeMap::new();
            for _ in 0..o.n {
                let mut cfg = SupCfg::new(run);
                cfg.watchdog = Duration::from_millis(5000);
                cfg.grace = Duration::from_millis(grace);
                cfg.spec.fault = spec.map(str::to_string);
                let mut s = Sup::new(h, &doc, cfg);
                let _ = s.call(&open_req());
                let r = s.search_stop("Page", Duration::from_millis(30));
                if r.t_stop > 0 && r.t_answer >= r.t_stop {
                    cancelled.push(ms_of(r.t_answer - r.t_stop));
                }
                if r.t_ready > r.t_stop && r.t_stop > 0 {
                    ready.push(ms_of(r.t_ready - r.t_stop));
                }
                *hows.entry(r.how.clone()).or_default() += 1;
            }
            let how = hows
                .iter()
                .map(|(k, c)| format!("{k} x{c}"))
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "  {label}; grace {grace} ms: Stop to answer/kill (ms) {} ; Stop to ready (ms) {} ; {how}",
                stats(&cancelled),
                stats(&ready)
            );
        }
    }
}

/// 6: the child's start with the self-test forms in the three ways
fn selftest(h: &dyn Host, run: &str, o: &Opts) {
    println!(
        "\n== S4b 6: the child's start and the self-test forms (run {run}; text-100; start = from the process creation to the hello frame; n = {} per row) ==",
        o.n
    );
    let doc = h.doc("text-100");
    for (label, st) in [
        (
            "(a) the S3c forms as built (connect attempts, file reads, program starts), in every child",
            "full",
        ),
        (
            "(b) the parent's own count of what it can see: the child asks the system for its token (AppContainer flag, integrity level) and job membership instead of trying forbidden actions; no connect attempt",
            "policy",
        ),
        (
            "(c) no forms in the child (the slow forms would run once per session in a separate child)",
            "none",
        ),
    ] {
        let mut starts = Vec::new();
        let mut hello = String::new();
        for _ in 0..o.n.clamp(2, 3) {
            let mut cfg = SupCfg::new(run);
            cfg.spec.st = st.into();
            cfg.start_deadline = Duration::from_secs(60);
            let mut s = Sup::new(h, &doc, cfg);
            let t = Instant::now();
            let out = s.call(&open_req());
            if out.delivered() {
                starts.push(s.last_start_ns as f64 / 1e6);
            } else {
                println!("   start failed: {}", out.text());
            }
            let _ = t;
            hello = s.last_hello.clone();
        }
        println!("  {label}: child start ms {}", stats(&starts));
        for l in hello.lines() {
            println!("      child said: {}", trunc_utf8(l, 300));
        }
    }
    println!(
        "what each form can and cannot prove (§ 5.7: a label comes from observed refusals only):"
    );
    println!(
        "  (a) the forms as built observe refusals themselves (a read, a connect, a program start that the system denied): they can support a label such as `files closed`; each connect attempt that is refused by a timeout costs its timeout; they prove nothing about what is not tried."
    );
    println!(
        "  (b) the policy query reports what is configured (token flags, job): it cannot show that anything is refused, so it supports no label by itself; it is fast and cannot fail by timeout."
    );
    println!(
        "  (c) no forms in the child: nothing is proven by this child; the proof would be one run of (a) per session in a separate child, whose result applies to the next children only because they are made the same way (an assumption, not an observation)."
    );
    h.extras("selftest", o);
}

/// How late a timed wait ends on this machine, idle and with one busy thread (the watchdog of the supervisor is such a wait).
fn timer(o: &Opts) {
    println!(
        "\n== S4b 8: how late a timed wait ends (the supervisor's watchdog is `recv_timeout` on a channel that stays silent) =="
    );
    let n = if o.quick { 10 } else { 20 };
    for (label, busy) in [
        ("no other thread of this probe is running", false),
        ("one thread of this probe spinning", true),
    ] {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let th = busy.then(|| {
            let s2 = stop.clone();
            std::thread::spawn(move || {
                while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::black_box(0u64);
                }
            })
        });
        for ms in [50u64, 200] {
            let (tx, rx) = mpsc::channel::<u8>();
            let mut over = Vec::new();
            for _ in 0..n {
                let t = Instant::now();
                let _ = rx.recv_timeout(Duration::from_millis(ms));
                over.push(t.elapsed().as_secs_f64() * 1e3 - ms as f64);
            }
            drop(tx);
            println!("   {label}; wait {ms} ms: lateness in ms {}", stats(&over));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = th {
            let _ = t.join();
        }
    }
}

fn fuzz() {
    println!("\n== S4b 7: the decoder alone, seeded random test (the same code as S4a) ==");
    let seed = 0x0051_5441_0000_0001u64;
    let t = Instant::now();
    let r = proto::fuzz_run(seed, 10_000);
    println!(
        "seed {seed:#x}; {} frames in total ({} random, {} mutations) in {:.0} ms; panics {}; frames accepted {}; rejected {}; accepted frames that break an independent invariant {}; decoders over their bound {}; constructed violations tried {}, refused {}",
        r.random_frames + r.mutations,
        r.random_frames,
        r.mutations,
        t.elapsed().as_secs_f64() * 1e3,
        r.panics,
        r.accepted_frames,
        r.rejected,
        r.invariant_breaks,
        r.over_bound,
        r.violations_tried,
        r.violations_refused
    );
}

pub fn run(h: &dyn Host, args: &[String]) {
    let quick = flag(args, "--quick");
    let o = Opts {
        n: opt(args, "--n")
            .and_then(|s| s.parse().ok())
            .unwrap_or(if quick { 3 } else { 5 }),
        quick,
        cycles: opt(args, "--cycles")
            .and_then(|s| s.parse().ok())
            .unwrap_or(if quick { 50 } else { 100 }),
        nocrash: flag(args, "--marker-nocrash"),
    };
    println!(
        "== RFC 051 spike S4b Part B ({}): the supervisor on this system ==",
        h.title()
    );
    println!("expectations (written before the first run; they have no system-specific basis):");
    for e in EXPECTATIONS_S4B_B {
        println!("  {e}");
    }
    let runs = h.runs();
    println!(
        "runs: {}",
        runs.iter()
            .map(|(l, r)| format!("{l} = {r}"))
            .collect::<Vec<_>>()
            .join("; ")
    );
    println!(
        "parameters: n per row {}, cycles {}, quick {}",
        o.n, o.cycles, o.quick
    );
    let only: Vec<String> = opt(args, "--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let want = |n: &str| only.is_empty() || only.iter().any(|x| x == n);
    if runs.is_empty() {
        println!("no run could be started; nothing to measure");
        return;
    }
    for (label, run) in runs.clone() {
        println!("\n######## run {run}: {label} ########");
        // does the child start at all?
        {
            let mut s = Sup::new(h, &h.doc("text-100"), SupCfg::new(&run));
            let out = s.call(&open_req());
            println!(
                "smoke: open of text-100 in run {run}: {}; child start {:.1} ms; the child said:",
                out.text(),
                s.last_start_ns as f64 / 1e6
            );
            for l in s.last_hello.lines() {
                println!("      {}", trunc_utf8(l, 300));
            }
            if !out.delivered() {
                println!("the child does not start in this run; the tables are not made");
                continue;
            }
        }
        for name in ["faults", "crash", "restarts", "stop", "selftest", "marker"] {
            if !want(name) || (name == "marker" && only.is_empty()) {
                continue;
            }
            let (r, oo) = (run.clone(), o.clone());
            match name {
                "faults" => section(name, std::panic::AssertUnwindSafe(|| faults(h, &r, &oo))),
                "crash" => section(name, std::panic::AssertUnwindSafe(|| crash(h, &r, &oo))),
                "restarts" => section(name, std::panic::AssertUnwindSafe(|| restarts(h, &r, &oo))),
                "stop" => section(name, std::panic::AssertUnwindSafe(|| stop(h, &r, &oo))),
                "marker" => section(name, std::panic::AssertUnwindSafe(|| marker(h, &r, &oo))),
                _ => section(name, std::panic::AssertUnwindSafe(|| selftest(h, &r, &oo))),
            }
        }
    }
    if want("pdeath")
        && let Some((_, run)) = runs.first().cloned()
    {
        let oo = o.clone();
        section(
            "pdeath",
            std::panic::AssertUnwindSafe(|| h.extras(&format!("pdeath:{run}"), &oo)),
        );
    }
    if want("timer") {
        let oo = o.clone();
        section("timer", std::panic::AssertUnwindSafe(|| timer(&oo)));
    }
    if want("fuzz") {
        section("fuzz", fuzz);
    }
}

// ------------------------------------------------------------------------------------------------
// S4c: the marker series, and the entry of `--s4c` on Windows and macOS
// ------------------------------------------------------------------------------------------------

/// Item 1: a document whose page text and form field hold a 64-character marker that is nowhere else; the child reads
/// the text of the page, then crashes on the render (abort, access violation); the files the system wrote for the
/// crashes are read on CI runners and searched for the marker, a command-line token and an environment variable.
fn marker(h: &dyn Host, run: &str, o: &Opts) {
    use crate::s4c;
    println!("\n== S4c 1: marker string in the crash artefacts (run {run}) ==");
    let on_ci = std::env::var("GITHUB_ACTIONS").ok().as_deref() == Some("true");
    let t = s4c::tokens();
    let Some(dir) = h.doc("text-100").parent().map(Path::to_path_buf) else {
        println!("no documents folder");
        return;
    };
    let path = dir.join("marker-s4c.pdf");
    if std::fs::write(&path, crate::pdfium_docs::marker(&t.marker)).is_err() {
        println!("the marker document could not be written");
        return;
    }
    // SAFETY: no other thread of this probe reads or writes the environment while the series runs
    unsafe { std::env::set_var(&t.env_name, &t.env_value) };
    println!(
        "the marker document `marker-s4c.pdf` (in the scratch world) holds one 64-character marker in the page text and in a text form field's value; the marker, a token on the child's command line (`argmark=...` in its options) and an environment variable (set in the probe before the child starts) are made at run time from the clock and the process id and are printed nowhere (only whether they occur). Is the environment variable inherited by the child on this system? Not known to the probe: a hit on its name or value in a report would show it; no hit does not."
    );
    println!(
        "reading files: {}",
        if on_ci {
            "this is a CI runner (GITHUB_ACTIONS=true): the bytes of the files that appeared during each series are read, and only whether the tokens occur and the key names of the structure are printed"
        } else {
            "this is not a CI runner: no crash-report file is read"
        }
    );
    // (label, opt-out on, default error mode)
    let arms: Vec<(&str, bool, bool)> = if cfg!(windows) {
        vec![
            ("opt-out ON (SetErrorMode 0x3 + WerSetFlags)", true, false),
            (
                "default error mode (the child calls SetErrorMode(0))",
                false,
                true,
            ),
        ]
    } else {
        vec![
            ("setrlimit(RLIMIT_CORE, 0) ON", true, false),
            ("as inherited (the child changes nothing)", false, false),
        ]
    };
    let n = if cfg!(windows) {
        o.n.max(10)
    } else {
        o.n.max(5)
    };
    let settle = if o.nocrash { 0 } else { 8000 };
    println!(
        "per arm and kind: {n} crashes; after each series the probe waits {settle} ms (a test parameter) for the system's reporters before it lists the folders again"
    );
    let doc = path;
    for (label, noerr, defmode) in arms {
        for act in ["abort", "segv"] {
            let before = plat::report_dirs();
            let mut det = Vec::new();
            let mut del = Vec::new();
            let mut saw_text = 0usize;
            let mut how: BTreeMap<String, usize> = BTreeMap::new();
            for _ in 0..n {
                let mut cfg = SupCfg::new(run);
                cfg.watchdog = Duration::from_millis(5000);
                cfg.spec.fault = if o.nocrash {
                    None
                } else {
                    Some(format!("render:{act}"))
                };
                cfg.spec.noerr = noerr;
                cfg.spec.defmode = defmode;
                cfg.spec.argmark = Some(t.arg.clone());
                let mut s = Sup::new(h, &doc, cfg);
                let op = s.call(&open_req());
                let tx = s.call(&Req::Text { page: 0 });
                if let Ok(f) = &tx.result
                    && f.kind == A_OK
                {
                    saw_text += 1;
                }
                if how.is_empty() && saw_text == 1 {
                    // the text answer is a digest (the probe cannot see the text); a search for the marker's prefix shows
                    // that the text is there: its answer is longer than the answer for a prefix that is not in the document
                    for l in s.last_hello.lines().filter(|l| l.starts_with("CORE")) {
                        println!(
                            "    what the child's own call returned: {}",
                            trunc_utf8(l, 300)
                        );
                    }
                    let hit = s.call(&Req::Search {
                        query: "PTVS4C-".into(),
                    });
                    let miss = s.call(&Req::Search {
                        query: "QZXWV4C-".into(),
                    });
                    println!(
                        "    first child: open: {}; text of page 1: {} ({} bytes: a digest); search for the marker's prefix `PTVS4C-`: {} bytes; search for a prefix that is not in the document: {} bytes",
                        op.text(),
                        tx.text(),
                        tx.result.as_ref().map_or(0, |f| f.payload.len()),
                        hit.result.as_ref().map_or(0, |f| f.payload.len()),
                        miss.result.as_ref().map_or(0, |f| f.payload.len())
                    );
                }
                let out = s.call(&PNG1);
                let key: String = out
                    .tl
                    .how
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(40)
                    .collect();
                *how.entry(key).or_default() += 1;
                if let (Some(d), Some(v)) = (out.tl.detected, out.tl.delivered) {
                    det.push(ms_of(d - out.tl.t0));
                    del.push(ms_of(v - out.tl.t0));
                }
            }
            println!(
                "\n  arm `{label}`, {act}: the text of page 1 was answered by {saw_text} of {n} children before the crash; crash detected after (ms) {} ; tile delivered after the retry (ms) {} ; found by: {}",
                stats(&det),
                stats(&del),
                how.iter()
                    .map(|(k, c)| format!("{k} x{c}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            std::thread::sleep(Duration::from_millis(settle));
            let after = plat::report_dirs();
            for (dir, b) in &before {
                let a = after
                    .iter()
                    .find(|(d, _)| d == dir)
                    .map(|(_, v)| v.as_slice())
                    .unwrap_or(&[]);
                if on_ci && !o.nocrash {
                    s4c::analyze(dir, b, a, &t);
                } else {
                    println!(
                        "  {}: before {} entries, after {}",
                        dir.display(),
                        b.len(),
                        a.len()
                    );
                }
            }
        }
    }
    unsafe { std::env::remove_var(&t.env_name) };
}

#[allow(dead_code)] // Windows and macOS only
/// `--s4c` on Windows and macOS: the marker series for every run, then parent death, then (macOS) the watcher race.
pub fn run_c(h: &dyn Host, args: &[String]) {
    let o = Opts {
        n: opt(args, "--n").and_then(|s| s.parse().ok()).unwrap_or(5),
        quick: flag(args, "--quick"),
        cycles: 0,
        nocrash: flag(args, "--marker-nocrash"),
    };
    println!(
        "== RFC 051 spike S4c ({}): crash artefacts with a marker, parent death ==",
        h.title()
    );
    println!("expectations (written before the first run):");
    for e in crate::s4c::EXPECTATIONS_S4C {
        println!("  {e}");
    }
    let only: Vec<String> = opt(args, "--only")
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let want = |n: &str| only.is_empty() || only.iter().any(|x| x == n);
    for (label, run) in h.runs() {
        println!("\n######## run {run}: {label} ########");
        if want("marker") {
            let (r, oo) = (run.clone(), o.clone());
            section(
                "marker",
                std::panic::AssertUnwindSafe(|| marker(h, &r, &oo)),
            );
        }
    }
    if want("pdeath") {
        section("pdeath", crate::s4c::matrix);
    }
    #[cfg(target_os = "macos")]
    if want("race") {
        section("race", || crate::s4c::mac_race(20));
    }
}
