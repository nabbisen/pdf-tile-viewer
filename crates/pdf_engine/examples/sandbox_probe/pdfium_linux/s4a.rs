//! RFC 051 spike S4a (Linux): failure behaviour of the parent. A supervisor prototype, a fault-injecting PDFium child,
//! protocol v1 with bounds computed from the request, and the measurements of the handoff
//! `rfcs/handoffs/release-2.2.0/051-spike-s4a-supervisor-linux.md`. A probe, not shipped; **measure only**: every time
//! (watchdog, open deadline, grace, restart cap) is a test parameter, none is a recommendation. Part of the S3 probe
//! (`../pdfium_linux.rs`); its S1/S3/S3b tables are untouched.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4a [--quick] [--n N] [--cycles N]     # everything below
//!   --s4a-fuzz  --s4a-healthy  --s4a-faults  --s4a-stop  --s4a-restarts  --s4a-pdeath  --s4a-consistency
//!   --s4a-selftests
//! ```
//! Only synthetic documents and the scratch world; nothing is written outside it.

use super::*;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::os::unix::process::ExitStatusExt;

pub(crate) mod host_b;
mod policy;
pub(crate) mod proto;
use proto::*;

/// Expectations of S4a, written before the first run; the words never change.
pub const EXPECTATIONS_S4A: &[&str] = &[
    "V1 a crash of the child (abort, SIGSEGV, exit(0)) at open, render, search page N or start is detected as the end of the channel (EOF) within about 1 ms of the crash, independent of the watchdog value; the child is reaped in the same millisecond; the request is retried once on a new child and delivered: yes. Detection is under 5 ms; delivery (the app drawing again) is about one child start plus open plus one tile: roughly 40 to 90 ms for text-100 and 60 to 150 ms for text-1000.",
    "V2 a hang (sleep forever, or a busy loop) at render, ping or search page N is detected only by the watchdog: the detection time equals the watchdog value (50, 200, 1000 ms) plus at most 2 ms; at open it equals the open deadline (1000 ms here) and at start the start deadline; the kill and reap take under 2 ms more; the retry on a new child is delivered: yes, about the watchdog plus the crash recovery time of V1. A busy loop and a sleep look the same to the parent.",
    "V3 a half frame then silence, and a slow trickle (one byte per 50 ms), are detected by the watchdog too (the frame never completes inside the deadline; a partial frame does not reset the clock): detection time equals the watchdog value, never earlier; retried and delivered: yes.",
    "V4 an answer that is too large, has the wrong version, the wrong kind, an unknown id, a length field of 4 GB, or is garbage, is detected at the header of the bad frame (10 bytes), within 5 ms of the request and independent of the watchdog; the parent holds no payload byte of it (the decoder's peak buffer is 0 for those); the child is killed; retried once and delivered: yes.",
    "V5 a duplicate id (the same answer sent twice): the first answer is complete and valid; the second frame is read when the supervisor drains the channel after the answer (immediately) or, if it was not there yet, at the next request. Detected as a violation; when seen right after the answer the request counts as failed and is retried (delivered: yes); otherwise the next request fails once and is retried. No second answer ever reaches the caller.",
    "V6 with the fault in every child (persistent) the retry fails too: the caller gets ChildFailed after two attempts; the time is about two detections plus one child start; the next request starts a new child lazily; after the cap of restarts the document is refused with a clear error and no further child is started (the number of children started stops growing, no zombie, no child left).",
    "V7 healthy requests under a short watchdog: at 50 ms a healthy tile at scale 5.0 as PNG (about 100 to 150 ms on this machine class) is killed by the watchdog and the retry is killed too (ChildFailed); at 200 ms it passes on a machine of this class but may fail on a slow runner; scale 1.0 and 0.2 tiles and the open and search of text-1000 pass at 50 ms (search because every Progress frame restarts the clock; open because it has its own deadline).",
    "V8 Stop on a running search, cooperative: the Cancelled answer arrives within one page time of the Cancel (a text page takes roughly 0.3 to 1 ms) plus the round trip: under 3 ms from the Stop request; the supervisor is ready for the next request at that moment (a Ping answers in under 1 ms); no restart. Kill after the grace (a child that does not look at Cancel, or sits inside one page): the time from Stop until ready is about the grace plus one child start plus one reopen (about 40 ms + 25 ms for text-1000), and it is not an error and does not count toward the restart cap.",
    "V9 200 kill-and-restart cycles with a document open: the parent's open descriptors and resident memory are the same before and after (descriptors +-1, memory within 2 MB), no zombie, no child left, the restart time per cycle about the same every time (no growth), and the restart cap stops a persistently failing document after exactly that many restarts.",
    "V10 parent death: PR_SET_PDEATHSIG is tied to the thread that created the child: a child spawned from a short-lived thread dies as soon as that thread exits although the parent process continues; a child spawned from a long-lived thread survives while that thread lives; the death of the whole parent kills the child.",
    "V11 consistency: after a kill at any fault point (open, render, search page N, ping, start) and the recovery, the answers to the same requests (render digest, search result, text layer, outline) are identical to an undisturbed run: yes, because the documents are opened read-only and nothing the child holds is the parent's state.",
    "V12 the decoder: 10 000 random frames, 10 000 random headers and 10 000 mutations of valid frames never panic, never leave a payload buffer larger than the bound of the table, and every constructed violation (version, kind, id, length, duplicate) is refused.",
    "V13 the self-test forms cost under 1 ms each in the restricted child (ST2b connect and ST2a socket are refused at once by the filter), about 1 to 3 ms for the two forms that start a helper (ST3, ST3b), the six together under 5 ms; unrestricted, ST2b (a loopback connect) is under 0.5 ms. None waits for a timeout on Linux.",
];

// ------------------------------------------------------------------------------------------------
// Small system helpers
// ------------------------------------------------------------------------------------------------

fn poll_fd(fd: RawFd, ms: i32) -> i32 {
    let mut p = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&mut p, 1, ms) }
}

fn fd_count() -> usize {
    fs::read_dir("/proc/self/fd")
        .map(|d| d.count().saturating_sub(1))
        .unwrap_or(0)
}

fn rss_kb() -> u64 {
    let s = fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

/// (pid, state letter) of every process whose parent is this process
fn my_children() -> Vec<(i32, char)> {
    let me = std::process::id() as i32;
    let mut v = Vec::new();
    if let Ok(d) = fs::read_dir("/proc") {
        for e in d.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
                continue;
            };
            let Ok(s) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some(rest) = s.rfind(')').map(|i| &s[i + 2..]) else {
                continue;
            };
            let mut it = rest.split_whitespace();
            let state = it.next().and_then(|x| x.chars().next()).unwrap_or('?');
            let ppid: i32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            if ppid == me {
                v.push((pid, state));
            }
        }
    }
    v
}

fn proc_state(pid: i32) -> Option<char> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    rest.chars().next()
}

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

fn trunc_utf8(s: &str, max: usize) -> &str {
    let mut n = s.len().min(max);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

// ------------------------------------------------------------------------------------------------
// The fault switch of the child
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Point {
    Start,
    Open,
    Render,
    Search,
    Ping,
    /// S4a2: a render of one given page (`n` is the page index), every time it is asked
    RenderPage,
    /// S4a2: every request except Open and Close
    Any,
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
    /// happens when the request arrives (or at the page), before any answer exists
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
    /// the Nth request of that kind (1-based); for Search the page index
    n: u32,
    act: Act,
}

impl Fault {
    /// `point[@N]:action`, e.g. `render:abort`, `search@3:hang`, `open:garbage`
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
            "renderpage" => Point::RenderPage,
            "any" => Point::Any,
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

/// the faults that happen before there is an answer; never returns for them
fn act_now(a: Act) {
    match a {
        Act::Abort => {
            crate::crashgate::child_check("abort");
            unsafe { libc::abort() }
        }
        Act::Segv => {
            crate::crashgate::child_check("segv");
            // a real invalid access (a raised SIGSEGV is swallowed by the Rust runtime's handler)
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

/// Sends one answer frame, or the misbehaviour the fault asks for instead of / around it.
fn send_answer(w: &mut UnixStream, act: Option<Act>, kind: u8, id: u32, payload: &[u8]) {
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
            // a header that declares 64 MiB, then zero bytes until the parent closes the channel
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

enum SearchEnd {
    Done(Vec<u8>),
    Cancelled(Vec<u8>),
    Failed(String),
}

/// The search of `search_core`, page by page: a Progress frame every few pages, a non-blocking look at the channel
/// between pages for a Cancel, the fault at its page.
fn search_paged(
    doc: &Doc<'_>,
    query: &str,
    id: u32,
    fault: Option<Fault>,
    r: &mut UnixStream,
    w: &mut UnixStream,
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
        }
        if !ignore_cancel
            && poll_fd(std::os::fd::AsRawFd::as_raw_fd(r), 0) > 0
            && let Ok((K_CANCEL, _, p)) = read_request(r)
            && p.len() == 4
            && u32::from_le_bytes([p[0], p[1], p[2], p[3]]) == id
        {
            let mut c = (i + 1).to_le_bytes().to_vec();
            c.extend_from_slice(&max_ns.to_le_bytes());
            c.extend_from_slice(&(t0.elapsed().as_nanos() as u64).to_le_bytes());
            return SearchEnd::Cancelled(c);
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

fn time_form<F: FnOnce() -> Row>(id: &str, f: F, out: &mut String) -> u64 {
    let t = Instant::now();
    let (res, _) = f();
    let ns = t.elapsed().as_nanos() as u64;
    out.push_str(&format!("{id}\t{ns}\t{}\n", res.wire()));
    ns
}

fn st2a() -> Row {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd >= 0 {
        unsafe { libc::close(fd) };
        (Res::Allowed, "created a socket".into())
    } else {
        let n = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        (Res::Denied(errname(n)), String::new())
    }
}

/// The S4a child: the S3 child (PDFium loaded first, then the S1 restrictions, then the self-test forms, then the
/// requests of protocol v1) plus the fault switch given as `--fault SPEC`.
/// S4a2: no core dump of this process: core limit 0 and "not dumpable"; the values are read back from the process's own
/// `/proc/self` entries (and the call that reads the flag).
pub(crate) fn core_guard() -> String {
    let z = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    let r1 = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &z) };
    let r2 = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    let limits = fs::read_to_string("/proc/self/limits").unwrap_or_default();
    let lim = limits
        .lines()
        .find(|l| l.starts_with("Max core file size"))
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "(no line)".into());
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let coredumping = status
        .lines()
        .find_map(|l| l.strip_prefix("CoreDumping:"))
        .map_or("(no field)".to_string(), |v| v.trim().to_string());
    let dumpable = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
    let owner =
        fs::metadata("/proc/self").map_or(u32::MAX, |m| std::os::unix::fs::MetadataExt::uid(&m));
    format!(
        "setrlimit={r1} set_dumpable={r2}; /proc/self/limits: [{lim}]; /proc/self/status CoreDumping: {coredumping}; prctl(PR_GET_DUMPABLE)={dumpable}; owner uid of /proc/self: {owner}"
    )
}

pub fn child(args: &[String]) -> ! {
    let t_main = Instant::now();
    // S4a2: the core-dump guard comes before anything else (before PDFium is loaded, before any document)
    let core_line = (opt(args, "--core-guard").as_deref() == Some("1")).then(core_guard);
    let delay_render = opt(args, "--delay-render")
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_millis);
    let delay_px = opt(args, "--delay-px").and_then(|s| s.parse::<f64>().ok());
    let delay_ramp = opt(args, "--delay-ramp").and_then(|s| {
        let (a, b) = s.split_once(':')?;
        Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
    });
    // `--flaky SEED:DENOMINATOR:GENERATION`: every render crashes this child with probability 1/DENOMINATOR
    let mut flaky = opt(args, "--flaky").and_then(|s| {
        let mut it = s.split(':').map(|x| x.parse::<u64>().ok());
        let (seed, den, generation) = (it.next()??, it.next()??, it.next()??);
        Some((
            Rng((seed ^ (generation + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1),
            den,
        ))
    });
    if flag(args, "--no-core") {
        let z = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        unsafe { libc::setrlimit(libc::RLIMIT_CORE, &z) };
    }
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let fault = opt(args, "--fault").and_then(|s| Fault::parse(&s));
    let restrict = opt(args, "--restrict").as_deref() != Some("0");
    let cfg = ChildCfg {
        outside: PathBuf::from(opt(args, "--outside").unwrap_or_default()),
        exe: std::env::current_exe().unwrap_or_default(),
        tcp_a: 0,
        tcp_b: opt(args, "--tcp-b")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        allow: Vec::new(),
        mark: false,
        calls: None,
    };
    let sock = unsafe { UnixStream::from_raw_fd(SOCK_FD) };
    let mut w = match sock.try_clone() {
        Ok(w) => w,
        Err(_) => std::process::exit(3),
    };
    let mut r = sock;
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(_) => std::process::exit(6),
    };
    let load_ns = t_main.elapsed().as_nanos() as u64;
    let t = Instant::now();
    let lines = if restrict {
        apply_restrictions(&cfg, true)
    } else {
        vec!["not restricted".to_string()]
    };
    let apply_ns = t.elapsed().as_nanos() as u64;
    let mut hello = format!(
        "LOAD\t{load_ns}\nAPPLY\t{apply_ns}\nRESTRICT\t{}\n",
        clean(&lines.join(" | "))
    );
    if let Some(c) = &core_line {
        hello.push_str(&format!("CORE\t{}\n", clean(c)));
    }
    let t = Instant::now();
    let mut forms = 0u64;
    forms += time_form("ST1", || st_read(&cfg.outside), &mut hello);
    forms += time_form("ST2a", st2a, &mut hello);
    forms += time_form("ST2b", || tcp_connect(cfg.tcp_b), &mut hello);
    forms += time_form("ST3", || st_exec_missing(&cfg.outside), &mut hello);
    forms += time_form("ST3b", || st_exec_notprogram(&cfg.outside), &mut hello);
    forms += time_form("ST4", || st_append(&cfg.outside), &mut hello);
    hello.push_str(&format!("SELFTESTS\t{}\n", t.elapsed().as_nanos() as u64));
    let _ = forms;
    hello.push_str(&format!("READY\t{}\n", t_main.elapsed().as_nanos() as u64));
    // faults at the start
    if let Some(f) = fault.filter(|f| f.point == Point::Start) {
        if f.act.before_answer() {
            act_now(f.act);
        }
        send_answer(&mut w, Some(f.act), A_OK, 0, hello.as_bytes());
        stall_forever();
    }
    send_answer(&mut w, None, A_OK, 0, hello.as_bytes());
    let mut doc: Option<Doc<'_>> = None;
    let mut counts = [0u32; 16];
    loop {
        let (kind, id, payload) = match read_request(&mut r) {
            Ok(x) => x,
            Err(_) => std::process::exit(0),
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
        let fnow = fault.filter(|f| match f.point {
            Point::RenderPage => kind == K_RENDER && Rd { b: &payload, p: 0 }.u32() == Some(f.n),
            Point::Any => matches!(
                kind,
                K_RENDER | K_SEARCH | K_TEXT | K_OUTLINE | K_LINKS | K_PING
            ),
            p => Some(p) == point && (p == Point::Search || f.n == count),
        });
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
        // an answer-level misbehaviour applies to the final answer of this request
        let ans_act = fnow
            .map(|f| f.act)
            .filter(|a| !a.before_answer() && *a != Act::NoCancel);
        match kind {
            K_OPEN => {
                let dup = unsafe { libc::fcntl(DOC_FD, libc::F_DUPFD_CLOEXEC, 10 as c_long) };
                if dup < 0 {
                    send_answer(
                        &mut w,
                        ans_act,
                        A_ERROR,
                        id,
                        &err_payload(E_FAILED, "descriptor 4 is not open"),
                    );
                    continue;
                }
                let f = unsafe { File::from_raw_fd(dup) };
                let pw = String::from_utf8_lossy(&payload).into_owned();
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
                        if let Some(d) = delay_render {
                            std::thread::sleep(d); // a child that is merely slow (S4a2)
                        }
                        if let Some(nspp) = delay_px {
                            // S4c: a delay proportional to the picture's pixels
                            let px = f64::from(iw) * f64::from(ih);
                            std::thread::sleep(Duration::from_secs_f64(nspp * px / 1e9));
                        }
                        if let Some((base, step)) = delay_ramp {
                            // a delay that grows with the page index (S4b)
                            let pg = u64::from(page);
                            std::thread::sleep(Duration::from_millis(base + step * pg));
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
                match search_paged(d, &q, id, fnow, &mut r, &mut w) {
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
            K_CANCEL => {} // nothing is running: a late Cancel is ignored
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

/// a child that does nothing but wait: the subject of the parent-death test
pub fn sleeper() -> ! {
    std::thread::sleep(Duration::from_secs(60));
    std::process::exit(0)
}

// ------------------------------------------------------------------------------------------------
// The supervisor
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct SupCfg {
    /// the per-request deadline (Render, TextLayer, Outline, Links, Ping, Close; for Search the longest silence)
    pub watchdog: Duration,
    /// the deadline of an Open (it has no watchdog: a first open may be slow)
    pub open_deadline: Duration,
    pub start_deadline: Duration,
    pub grace: Duration,
    /// restarts caused by failures that one document may use
    pub cap: u32,
    pub fault: Option<String>,
    /// the fault is given to every child (true) or to the first only (false)
    pub persistent: bool,
    pub restrict: bool,
    /// the child sets its core-dump limit to 0 first (`--no-core`)
    pub no_core: bool,
    /// S4a2: the child's core-dump guard (core limit 0 and not dumpable), first thing it does
    pub core_guard: bool,
    /// S4a2: the child delays every render answer by this many ms (a slow but healthy child)
    pub delay_render: Option<u64>,
    /// S4a2: (seed, denominator): every render crashes the child with probability 1/denominator
    pub flaky: Option<(u64, u64)>,
    /// S4a2: the restart policy (A is the S4a behaviour)
    pub policy: Policy,
    /// S4a2: P-B and P-C: the document is refused after this many consecutive failed requests
    pub consec_cap: u32,
    /// S4a2: P-C: the retry after a watchdog kill gets this many times the watchdog
    pub retry_factor: u32,
    /// S4b: the parameters of policy D
    pub d: DCfg,
    /// S4b: the fault is given to the first N children (instead of `persistent` / the first only)
    pub fault_gens: Option<u32>,
    /// S4b: the child delays the render of page P by BASE + STEP x P ms (a delay that grows with the page index)
    pub delay_ramp: Option<(u64, u64)>,
    /// S4c: the child delays a render answer by this many ns per pixel of the picture
    pub delay_px: Option<f64>,
}

/// S4a2: how the supervisor limits restarts of one document
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Policy {
    /// a cumulative cap of restarts per document, never reset (as built in S4a)
    A,
    /// a memory of requests that failed on two children, and a cap on consecutive failures reset by any answer
    B,
    /// B, and the retry after a watchdog kill gets a longer deadline
    C,
    /// S4b: failure classes (crash, violation, timeout), a learned deadline, optional expiry of the memory
    D,
}

/// S4b: when a remembered failure is forgotten (policy D variants)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Expiry {
    Never,
    /// after this many seconds
    Secs(f64),
    /// after this many further requests were answered by a child
    Answers(u64),
}

/// S4b: the parameters of policy D; every value is a test parameter
#[derive(Clone, Copy, Debug)]
pub struct DCfg {
    /// the deadline never goes below this (ms)
    pub floor_ms: u64,
    /// deadline = max(floor, k x the largest successful answer time among the last `n` of the class)
    pub k: f64,
    pub n: usize,
    /// before any answer of a render class: floor + c x pixels (ns per pixel)
    pub c_ns_per_px: f64,
    /// initial deadline of the classes that have no picture size (open, search, text, links, outline, ping), ms
    pub initial_other_ms: u64,
    /// the deadline of the retry after a timeout is doubled, up to this (ms)
    pub retry_max_ms: u64,
    /// the document is refused after this many consecutive requests that ended in a timeout
    pub timeout_cap: u32,
    pub expiry: Expiry,
    /// S4c, D2a: after a request ended in a timeout, the learned deadline of its class is raised to `r` x the deadline
    /// that timed out, at most `max` ms (until a request of the class succeeds)
    pub raise: Option<(f64, u64)>,
    /// S4c, D2b: the history keeps (answer time - F) / pixels of renders; a render's deadline is k x (F + the largest
    /// rate of the last N x its own pixels), at least the floor; F = this fixed part (ms)
    pub per_px: Option<f64>,
}

impl Default for DCfg {
    fn default() -> Self {
        DCfg {
            floor_ms: 20,
            k: 3.0,
            n: 20,
            c_ns_per_px: 165.0,
            initial_other_ms: 500,
            retry_max_ms: 2000,
            timeout_cap: 5,
            expiry: Expiry::Never,
            raise: None,
            per_px: None,
        }
    }
}

impl Default for SupCfg {
    fn default() -> Self {
        SupCfg {
            watchdog: Duration::from_millis(1000),
            open_deadline: Duration::from_millis(1000),
            start_deadline: Duration::from_millis(5000),
            grace: Duration::from_millis(200),
            cap: 1000,
            fault: None,
            persistent: false,
            restrict: true,
            no_core: false,
            core_guard: false,
            delay_render: None,
            flaky: None,
            policy: Policy::A,
            consec_cap: 3,
            retry_factor: 2,
            d: DCfg::default(),
            fault_gens: None,
            delay_ramp: None,
            delay_px: None,
        }
    }
}

#[derive(Debug, Clone)]
enum Fail {
    Eof,
    Timeout,
    Grace,
    Violation(Violation),
    Io(String),
}

impl Fail {
    fn text(&self) -> String {
        match self {
            Fail::Eof => "end of channel (EOF)".into(),
            Fail::Timeout => "watchdog".into(),
            Fail::Grace => "grace expired".into(),
            Fail::Violation(v) => format!("violation: {v}"),
            Fail::Io(e) => format!("i/o: {e}"),
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Timeline {
    pub t0: u64,
    pub detected: Option<u64>,
    pub gone: Option<u64>,
    pub ready: Option<u64>,
    pub delivered: Option<u64>,
    pub finished: u64,
    pub how: String,
    pub attempts: u32,
    /// S4a2: answered at once from the memory of failed requests (no child touched)
    pub from_memory: bool,
    /// S4b: the deadline of the first attempt, ms (policy D)
    pub deadline_ms: u64,
}

pub enum SupErr {
    ChildFailed(String),
    Refused(String),
    BadRequest(String),
}

pub struct Outcome {
    pub result: Result<Frame, SupErr>,
    pub tl: Timeline,
}

impl Outcome {
    pub fn text(&self) -> String {
        match &self.result {
            Ok(f) if f.kind == A_ERROR => "error answer".into(),
            Ok(_) => "answer".into(),
            Err(SupErr::ChildFailed(m)) => format!("ChildFailed ({m})"),
            Err(SupErr::Refused(m)) => format!("Refused ({m})"),
            Err(SupErr::BadRequest(m)) => format!("BadRequest ({m})"),
        }
    }
    fn delivered(&self) -> bool {
        matches!(&self.result, Ok(f) if f.kind != A_ERROR)
    }
}

struct Chd {
    child: Child,
    sock: UnixStream,
    pid: i32,
    dec: Decoder,
}

struct StopPlan {
    after: Duration,
    grace: Duration,
    sent_at: Option<Instant>,
    t_stop: u64,
}

pub struct Sup<'w> {
    w: &'w World,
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
    buf: Vec<u8>,
    /// S4a2: requests that failed on two children (keys), policies B and C
    memory: std::collections::HashMap<String, (Instant, u64)>,
    /// S4a2: failed requests in a row, reset by any answer
    consec: u32,
    /// S4b: watchdog kills (timeouts) in all, and in a row (reset by any answer)
    pub timeouts: u32,
    consec_to: u32,
    /// S4b: requests answered by a child (not from memory)
    answers: u64,
    /// S4b: the successful answer times (ms) of the last N requests of each class
    hist: std::collections::HashMap<String, std::collections::VecDeque<f64>>,
    /// S4b: the deadline of the retry after a timeout (policy D)
    retry_dl: Option<Duration>,
    /// S4c: D2a, the raised deadline per class; D2b, the largest-rate history per class
    raised: std::collections::HashMap<String, Duration>,
    rates: std::collections::HashMap<String, std::collections::VecDeque<f64>>,
    last_dl: Duration,
    pub from_memory: u32,
    /// S4a2: the time every child was started (monotonic ns)
    pub start_log: Vec<u64>,
    deadline_mul: u32,
}

fn spawn_raw(
    exe: &Path,
    role: &str,
    extra: &[String],
    doc: Option<&Path>,
) -> Result<(Child, Option<UnixStream>), String> {
    let pair = if doc.is_some() {
        Some(UnixStream::pair().map_err(|e| e.to_string())?)
    } else {
        None
    };
    let docf = match doc {
        Some(d) => Some(File::open(d).map_err(|e| format!("open document: {e}"))?),
        None => None,
    };
    let cs = pair
        .as_ref()
        .map_or(-1, |(_, t)| dup_high(std::os::fd::AsRawFd::as_raw_fd(t)));
    let cd = docf
        .as_ref()
        .map_or(-1, |f| dup_high(std::os::fd::AsRawFd::as_raw_fd(f)));
    let mut cmd = Command::new(exe);
    cmd.args(["--pdfium-probe", "--role", role]).args(extra);
    cmd.stdin(Stdio::null()).stdout(Stdio::null());
    unsafe {
        cmd.pre_exec(move || {
            if cs >= 0 && (libc::dup2(cs, SOCK_FD) < 0 || libc::dup2(cd, DOC_FD) < 0) {
                return Err(io::Error::last_os_error());
            }
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGKILL as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn().map_err(|e| format!("spawn: {e}"));
    unsafe {
        if cs >= 0 {
            libc::close(cs);
        }
        if cd >= 0 {
            libc::close(cd);
        }
    }
    Ok((child?, pair.map(|(m, _)| m)))
}

/// S4a2: what makes two requests "the same" for the memory of failed requests: kind, page, scale bucket and format;
/// for a search the query text.
fn request_key(req: &Req) -> String {
    match req {
        Req::Open { .. } => "open".into(),
        Req::Render { page, bucket, png } => format!("render:{page}:{bucket}:{png}"),
        Req::Search { query } => format!("search:{query}"),
        Req::Text { page } => format!("text:{page}"),
        Req::Outline => "outline".into(),
        Req::Links { page } => format!("links:{page}"),
        Req::Close => "close".into(),
        Req::Ping => "ping".into(),
    }
}

impl<'w> Sup<'w> {
    pub fn new(w: &'w World, doc: &Path, cfg: SupCfg) -> Sup<'w> {
        Sup {
            w,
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
            buf: vec![0u8; 256 * 1024],
            memory: std::collections::HashMap::new(),
            consec: 0,
            timeouts: 0,
            consec_to: 0,
            answers: 0,
            hist: std::collections::HashMap::new(),
            retry_dl: None,
            raised: std::collections::HashMap::new(),
            rates: std::collections::HashMap::new(),
            last_dl: Duration::ZERO,
            from_memory: 0,
            start_log: Vec::new(),
            deadline_mul: 1,
        }
    }

    pub fn pid(&self) -> Option<i32> {
        self.chd.as_ref().map(|c| c.pid)
    }

    fn spawn(&mut self) -> Result<(), Fail> {
        let _ = self.w.accepts(); // the loopback listeners are drained before every start (S3c lesson)
        let generation = self.started;
        let fault = self
            .cfg
            .fault
            .clone()
            .filter(|_| match self.cfg.fault_gens {
                Some(n) => generation < n,
                None => self.cfg.persistent || generation == 0,
            });
        if let Some(f) = &fault {
            crate::crashgate::parent_check("an S4a supervisor", f, self.cfg.core_guard);
        }
        if self.cfg.flaky.is_some() {
            crate::crashgate::parent_check(
                "an S4a supervisor (intermittent crash)",
                "flaky:abort",
                self.cfg.core_guard,
            );
        }
        let mut extra: Vec<String> = vec![
            "--lib".into(),
            self.w.lib.display().to_string(),
            "--outside".into(),
            self.w.outside.display().to_string(),
            "--tcp-b".into(),
            World::port(&self.w.tcp_b).to_string(),
            "--restrict".into(),
            if self.cfg.restrict { "1" } else { "0" }.into(),
        ];
        if self.cfg.no_core {
            extra.push("--no-core".into());
        }
        if self.cfg.core_guard {
            extra.push("--core-guard".into());
            extra.push("1".into());
        }
        if let Some(d) = self.cfg.delay_render {
            extra.push("--delay-render".into());
            extra.push(d.to_string());
        }
        if let Some((base, step)) = self.cfg.delay_ramp {
            extra.push("--delay-ramp".into());
            extra.push(format!("{base}:{step}"));
        }
        if let Some(p) = self.cfg.delay_px {
            extra.push("--delay-px".into());
            extra.push(format!("{p}"));
        }
        if let Some((seed, den)) = self.cfg.flaky {
            extra.push("--flaky".into());
            extra.push(format!("{seed}:{den}:{generation}"));
        }
        if let Some(f) = fault {
            extra.push("--fault".into());
            extra.push(f);
        }
        let (child, sock) =
            spawn_raw(&self.w.exe, "s4a-child", &extra, Some(&self.doc)).map_err(Fail::Io)?;
        let sock = sock.ok_or_else(|| Fail::Io("no channel".into()))?;
        let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
        let pid = child.id() as i32;
        self.started += 1;
        self.start_log.push(mono_ns());
        self.table.new_child();
        self.table.expect_hello();
        self.chd = Some(Chd {
            child,
            sock,
            pid,
            dec: Decoder::new(),
        });
        Ok(())
    }

    /// Reads until the final answer for `id` arrives, the deadline runs out (counted from the last complete frame; a
    /// partial frame does not reset it), the channel ends, or a violation is found.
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
                            let c = self.chd.as_mut().ok_or(Fail::Eof)?;
                            c.sock
                                .write_all(&encode(K_CANCEL, cid, &id.to_le_bytes()))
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
            let c = self.chd.as_mut().ok_or(Fail::Eof)?;
            let ms = (wait.as_secs_f64() * 1000.0).ceil().clamp(1.0, 1e9) as i32;
            if poll_fd(std::os::fd::AsRawFd::as_raw_fd(&c.sock), ms) <= 0 {
                continue;
            }
            let n = match (&c.sock).read(&mut self.buf) {
                Ok(0) => return Err(Fail::Eof),
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Fail::Io(e.to_string())),
            };
            let frames = c
                .dec
                .feed(&self.buf[..n], &mut self.table)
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

    /// bytes that are already readable after a final answer: nothing is expected, so anything is a violation
    fn drain_trailing(&mut self) -> Result<(), Fail> {
        let Some(c) = self.chd.as_mut() else {
            return Ok(());
        };
        if poll_fd(std::os::fd::AsRawFd::as_raw_fd(&c.sock), 0) > 0 {
            match (&c.sock).read(&mut self.buf) {
                Ok(0) => return Err(Fail::Eof),
                Ok(n) => {
                    c.dec
                        .feed(&self.buf[..n], &mut self.table)
                        .map_err(Fail::Violation)?;
                }
                Err(_) => {}
            }
        }
        Ok(())
    }

    fn kill_reap(&mut self) -> String {
        let Some(mut c) = self.chd.take() else {
            return "no child".into();
        };
        let _ = c.child.kill();
        let st = c.child.wait();
        self.kills += 1;
        match st {
            Ok(s) => match s.signal() {
                Some(sig) => format!("child ended by signal {sig}"),
                None => format!("child exited with {}", s.code().unwrap_or(-1)),
            },
            Err(e) => format!("wait failed: {e}"),
        }
    }

    fn send(&mut self, id: u32, req: &Req) -> Result<(), Fail> {
        let c = self.chd.as_mut().ok_or(Fail::Eof)?;
        c.sock
            .write_all(&encode(req.kind(), id, &req.payload()))
            .map_err(|e| Fail::Io(e.to_string()))
    }

    /// start a child, wait for its first frame, reopen the document it had (not for an Open request itself)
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

    /// S4b: is this request remembered as failed (and not yet forgotten)?
    fn remembered(&mut self, key: &str) -> bool {
        let Some((t, a)) = self.memory.get(key).copied() else {
            return false;
        };
        if self.cfg.policy == Policy::D {
            let gone = match self.cfg.d.expiry {
                Expiry::Never => false,
                Expiry::Secs(s) => t.elapsed().as_secs_f64() >= s,
                Expiry::Answers(m) => self.answers.saturating_sub(a) >= m,
            };
            if gone {
                self.memory.remove(key);
                return false;
            }
        }
        true
    }

    /// S4b: the class of a request for the learned deadline
    fn class_of(req: &Req) -> String {
        match req {
            Req::Render { bucket, png, .. } => format!("render:{bucket}:{png}"),
            Req::Open { .. } => "open".into(),
            Req::Search { .. } => "search".into(),
            Req::Text { .. } => "text".into(),
            Req::Links { .. } => "links".into(),
            Req::Outline => "outline".into(),
            Req::Close => "close".into(),
            Req::Ping => "ping".into(),
        }
    }

    /// S4b: deadline = max(floor, k x the largest of the last N successful times of the class); before any: floor + c x
    /// pixels (renders), the initial value of the class (others)
    pub fn learned_deadline(&self, req: &Req) -> Duration {
        let base = self.learned_base(req);
        // S4c, D2a: a raise after a timeout holds until a request of the class succeeds
        match self.raised.get(&Self::class_of(req)) {
            Some(r) => base.max(*r),
            None => base,
        }
    }

    /// S4c: the number of pixels of the picture a render request asks for (page size from the open answer)
    fn render_px(&self, req: &Req) -> Option<f64> {
        if let Req::Render { page, bucket, .. } = req {
            let (w, h) = self
                .table
                .sizes
                .get(*page as usize)
                .copied()
                .unwrap_or((612.0, 792.0));
            let (pw, ph) = render_bounds(w, h, *bucket);
            Some(f64::from(pw) * f64::from(ph))
        } else {
            None
        }
    }

    fn learned_base(&self, req: &Req) -> Duration {
        let d = &self.cfg.d;
        let floor = d.floor_ms as f64;
        // S4c, D2b: the rate history of renders
        if let (Some(f), Some(px)) = (d.per_px, self.render_px(req))
            && let Some(h) = self.rates.get(&Self::class_of(req))
            && let Some(m) = h.iter().copied().reduce(f64::max)
        {
            return Duration::from_secs_f64((floor.max(d.k * (f + m * px))) / 1e3);
        }
        if d.per_px.is_none()
            && let Some(h) = self.hist.get(&Self::class_of(req))
            && let Some(m) = h.iter().copied().reduce(f64::max)
        {
            return Duration::from_secs_f64((floor.max(d.k * m)) / 1e3);
        }
        let ms = match req {
            Req::Render { page, bucket, .. } => {
                let (w, h) = self
                    .table
                    .sizes
                    .get(*page as usize)
                    .copied()
                    .unwrap_or((612.0, 792.0));
                let (pw, ph) = render_bounds(w, h, *bucket);
                floor + d.c_ns_per_px * (f64::from(pw) * f64::from(ph)) / 1e6
            }
            Req::Open { .. } => self.cfg.open_deadline.as_secs_f64() * 1e3,
            _ => d.initial_other_ms as f64,
        };
        Duration::from_secs_f64(ms / 1e3)
    }

    fn record_time(&mut self, req: &Req, ms: f64) {
        let n = self.cfg.d.n.max(1);
        self.raised.remove(&Self::class_of(req));
        if let (Some(f), Some(px)) = (self.cfg.d.per_px, self.render_px(req)) {
            let h = self.rates.entry(Self::class_of(req)).or_default();
            h.push_back((ms - f).max(0.0) / px);
            while h.len() > n {
                h.pop_front();
            }
        }
        let h = self.hist.entry(Self::class_of(req)).or_default();
        h.push_back(ms);
        while h.len() > n {
            h.pop_front();
        }
    }

    fn attempt(&mut self, req: &Req, tl: &mut Timeline) -> Result<Frame, (Fail, Option<String>)> {
        if self.chd.is_none() {
            if self.started > 0 {
                if self.cfg.policy == Policy::A && self.restarts >= self.cfg.cap {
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
        let t_send = Instant::now();
        self.send(id, req).map_err(|f| (f, None))?;
        let dl = if self.cfg.policy == Policy::D {
            match self.retry_dl {
                Some(d) => d,
                None => self.learned_deadline(req),
            }
        } else if matches!(req, Req::Open { .. }) {
            self.cfg.open_deadline
        } else {
            self.cfg.watchdog * self.deadline_mul
        };
        self.last_dl = dl;
        if tl.deadline_ms == 0 {
            tl.deadline_ms = dl.as_millis() as u64;
        }
        let f = self.read_until_final(id, dl, None).map_err(|f| (f, None))?;
        self.drain_trailing().map_err(|f| (f, None))?;
        if self.cfg.policy == Policy::D && f.kind == A_OK {
            self.record_time(req, t_send.elapsed().as_secs_f64() * 1e3);
        }
        Ok(f)
    }

    /// One request, with the recovery of the handoff: on a failure kill and reap the child, start another, reopen the
    /// document and retry once; a second failure answers ChildFailed; after the cap no child is started.
    pub fn call(&mut self, req: &Req) -> Outcome {
        let mut tl = Timeline {
            t0: mono_ns(),
            ..Timeline::default()
        };
        if let Req::Open { password } = req {
            self.opened = Some(password.clone());
        }
        self.deadline_mul = 1;
        self.retry_dl = None;
        let key = request_key(req);
        if self.cfg.policy != Policy::A && !self.refused && self.remembered(&key) {
            // S4a2: this request failed on two children before: answered at once, no child is touched
            self.from_memory += 1;
            tl.from_memory = true;
            tl.finished = mono_ns();
            return Outcome {
                result: Err(SupErr::ChildFailed(
                    "answered from memory: the same request failed on two children".into(),
                )),
                tl,
            };
        }
        loop {
            if self.refused {
                tl.finished = mono_ns();
                return Outcome {
                    result: Err(SupErr::Refused(
                        "the restart cap of this document is used up; no child is started".into(),
                    )),
                    tl,
                };
            }
            match self.attempt(req, &mut tl) {
                Ok(f) => {
                    tl.delivered = Some(mono_ns());
                    tl.finished = mono_ns();
                    self.consec = 0; // any complete valid answer resets the count (policies B, C and D)
                    self.consec_to = 0;
                    self.answers += 1;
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
                Err((_, Some(_))) => continue, // the cap: the loop returns Refused
                Err((fail, None)) => {
                    let now = mono_ns();
                    if tl.detected.is_none() {
                        tl.detected = Some(now);
                    }
                    let st = self.kill_reap();
                    if tl.gone.is_none() {
                        tl.gone = Some(mono_ns());
                    }
                    if tl.how.is_empty() {
                        tl.how = format!("{}; {st}", fail.text());
                    }
                    tl.attempts += 1;
                    let is_timeout = matches!(fail, Fail::Timeout);
                    if is_timeout {
                        self.timeouts += 1;
                    }
                    if self.cfg.policy == Policy::C && is_timeout {
                        self.deadline_mul = self.cfg.retry_factor.max(1);
                    }
                    if self.cfg.policy == Policy::D
                        && is_timeout
                        && let Some((r, max)) = self.cfg.d.raise
                    {
                        // S4c, D2a: the next request of the class gets r x the deadline that timed out
                        let v = self.last_dl.mul_f64(r).min(Duration::from_millis(max));
                        let e = self.raised.entry(Self::class_of(req)).or_insert(v);
                        *e = (*e).max(v);
                    }
                    if self.cfg.policy == Policy::D && is_timeout {
                        let first = Duration::from_millis(tl.deadline_ms.max(1));
                        self.retry_dl =
                            Some((first * 2).min(Duration::from_millis(self.cfg.d.retry_max_ms)));
                    }
                    if tl.attempts >= 2 {
                        if self.cfg.policy == Policy::D && is_timeout {
                            // a timeout is a guess, not a fact: it is not remembered and not counted with the crashes
                            self.consec_to += 1;
                            if self.consec_to >= self.cfg.d.timeout_cap {
                                self.refused = true;
                            }
                        } else if self.cfg.policy != Policy::A {
                            self.memory.insert(key, (Instant::now(), self.answers));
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

    /// A search that the caller stops `stop_after` into it: first the cooperative way (a Cancel frame, `Cancelled`
    /// expected within the grace), then, if nothing arrives in time, the kill and a new child with the document
    /// reopened. Not an error and not counted toward the restart cap.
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
                let p = &f.payload;
                s.pages_done = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                s.max_page_ns = u64::from_le_bytes(p[4..12].try_into().unwrap_or([0; 8]));
                s.total_ns = u64::from_le_bytes(p[12..20].try_into().unwrap_or([0; 8]));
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

#[derive(Default, Debug)]
pub struct StopResult {
    pub how: String,
    pub t_start: u64,
    pub t_stop: u64,
    pub t_answer: u64,
    pub t_ready: u64,
    pub pages_done: u32,
    pub max_page_ns: u64,
    pub total_ns: u64,
}

// ------------------------------------------------------------------------------------------------
// Answers as one line (for the consistency check)
// ------------------------------------------------------------------------------------------------

fn digest(req: &Req, o: &Outcome) -> String {
    let f = match &o.result {
        Ok(f) => f,
        Err(_) => return format!("no answer ({})", o.text()),
    };
    let p = &f.payload;
    match (f.kind, req) {
        (A_ERROR, _) => format!(
            "error {}",
            String::from_utf8_lossy(p.get(1..).unwrap_or(&[]))
        ),
        (A_OK, Req::Render { .. }) => format!(
            "{}x{} {:016x}",
            u32::from_le_bytes(p[16..20].try_into().unwrap_or([0; 4])),
            u32::from_le_bytes(p[20..24].try_into().unwrap_or([0; 4])),
            hash_bytes(&p[24..])
        ),
        (A_OK, Req::Search { .. }) => format!(
            "total {} pairs {:016x}",
            u32::from_le_bytes(p[16..20].try_into().unwrap_or([0; 4])),
            hash_bytes(&p[24..])
        ),
        (A_OK, Req::Open { .. }) => format!("sizes {:016x}", hash_bytes(&p[8..])),
        (A_OK, Req::Text { .. } | Req::Outline | Req::Links { .. }) => {
            String::from_utf8_lossy(p).into_owned()
        }
        (A_OK, _) => "ok".into(),
        _ => "other".into(),
    }
}

// ------------------------------------------------------------------------------------------------
// Drivers
// ------------------------------------------------------------------------------------------------

struct Opts {
    n: usize,
    quick: bool,
    cycles: usize,
}

fn doc_path(w: &World, name: &str) -> PathBuf {
    w.doc(name).map(Path::to_path_buf).unwrap_or_default()
}

const PNG1: Req = Req::Render {
    page: 0,
    bucket: 100,
    png: true,
};

fn open_req() -> Req {
    Req::Open { password: None }
}

fn ms_list(v: &[Timeline], f: impl Fn(&Timeline) -> Option<u64>) -> String {
    let x: Vec<f64> = v
        .iter()
        .filter_map(|t| f(t).map(|e| ms_of(e - t.t0)))
        .collect();
    if x.len() == v.len() {
        stats(&x)
    } else {
        format!("{} [{} of {} runs]", stats(&x), x.len(), v.len())
    }
}

/// every request the fault table measures
fn measured(spec: &str) -> (Req, bool) {
    // (the request that meets the fault, whether the document is opened before it)
    let p = spec.split(['@', ':']).next().unwrap_or("");
    match p {
        "start" | "open" => (open_req(), false),
        "render" => (PNG1, true),
        "search" => (
            Req::Search {
                query: "Page".into(),
            },
            true,
        ),
        _ => (Req::Ping, true),
    }
}

fn fault_table(w: &World, o: &Opts) {
    println!(
        "\n== S4a: detection and recovery per fault (Q: detected / gone / ready / delivered, ms from the request) =="
    );
    println!(
        "tl: from the moment the request was sent; the fault is reached within about a millisecond (search: at page N)"
    );
    println!(
        "open deadline 1000 ms and start deadline 1000 ms in this table; 'once' = the fault is in the first child only, 'always' = in every child"
    );
    let specs: Vec<&str> = vec![
        "start:abort",
        "start:exit0",
        "start:hang",
        "start:garbage",
        "open:abort",
        "open:segv",
        "open:exit0",
        "open:hang",
        "open:busy",
        "open:garbage",
        "open:wrongkind",
        "render:abort",
        "render:segv",
        "render:exit0",
        "render:hang",
        "render:busy",
        "render:half",
        "render:trickle",
        "render:big",
        "render:wrongver",
        "render:wrongkind",
        "render:unknownid",
        "render:dupid",
        "render:len4g",
        "render:garbage",
        "search@3:abort",
        "search@3:segv",
        "search@3:exit0",
        "search@3:hang",
        "search@3:busy",
        "search:half",
        "search:garbage",
        "search:big",
        "ping:hang",
        "ping:abort",
    ];
    let docs: Vec<&str> = if o.quick {
        vec!["text-100"]
    } else {
        vec!["text-100", "text-1000"]
    };
    for persistent in [false, true] {
        let reps = if persistent { o.n.min(2) } else { o.n };
        println!(
            "\n-- fault in {} child ({reps} runs per cell) --",
            if persistent { "EVERY" } else { "the FIRST" }
        );
        println!(
            "fault | doc | watchdog | detected | gone | ready | delivered | outcome | how it was detected"
        );
        for doc in &docs {
            for spec in &specs {
                // watchdog-independent faults are shown for every watchdog too: the table says so by its numbers
                for wd in [50u64, 200, 1000] {
                    if persistent && wd != 200 {
                        continue;
                    }
                    if persistent && *doc != "text-100" {
                        continue;
                    }
                    let mut tls = Vec::new();
                    let mut outcomes: BTreeMap<String, usize> = BTreeMap::new();
                    let mut how = String::new();
                    for _ in 0..reps {
                        let cfg = SupCfg {
                            watchdog: Duration::from_millis(wd),
                            open_deadline: Duration::from_millis(1000),
                            start_deadline: Duration::from_millis(1000),
                            fault: Some(spec.to_string()),
                            persistent,
                            ..SupCfg::default()
                        };
                        let mut s = Sup::new(w, &doc_path(w, doc), cfg);
                        let (req, pre_open) = measured(spec);
                        if pre_open {
                            let _ = s.call(&open_req());
                        }
                        let out = s.call(&req);
                        *outcomes.entry(out.text()).or_default() += 1;
                        if how.is_empty() {
                            how = out.tl.how.clone();
                        }
                        tls.push(out.tl);
                    }
                    let oc: Vec<String> =
                        outcomes.iter().map(|(k, v)| format!("{k} x{v}")).collect();
                    println!(
                        "{spec} | {doc} | {wd} | {} | {} | {} | {} | {} | {}",
                        ms_list(&tls, |t| t.detected),
                        ms_list(&tls, |t| t.gone),
                        ms_list(&tls, |t| t.ready),
                        if persistent {
                            ms_list(&tls, |t| Some(t.finished))
                        } else {
                            ms_list(&tls, |t| t.delivered)
                        },
                        oc.join("; "),
                        if how.is_empty() {
                            "no failure seen in this call".to_string()
                        } else {
                            how
                        },
                    );
                }
            }
        }
    }
}

fn core_table(w: &World, o: &Opts) {
    println!(
        "\n== S4a: a crash with and without a core dump (the child sets RLIMIT_CORE to 0 itself in the second case) =="
    );
    let mut rl = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut rl) };
    println!(
        "this machine: core_pattern `{}`; RLIMIT_CORE of the probe {} / {}",
        fs::read_to_string("/proc/sys/kernel/core_pattern")
            .unwrap_or_default()
            .trim(),
        if rl.rlim_cur == libc::RLIM_INFINITY {
            "unlimited".to_string()
        } else {
            rl.rlim_cur.to_string()
        },
        if rl.rlim_max == libc::RLIM_INFINITY {
            "unlimited".to_string()
        } else {
            rl.rlim_max.to_string()
        }
    );
    println!("fault | core dumps | n | detected (EOF) ms | gone ms | delivered ms");
    let n = o.n.max(3) * 2;
    for spec in [
        "render:abort",
        "render:segv",
        "open:abort",
        "search@3:segv",
        "render:exit0",
    ] {
        for no_core in [false, true] {
            let mut tls = Vec::new();
            for _ in 0..n {
                let cfg = SupCfg {
                    watchdog: Duration::from_millis(1000),
                    fault: Some(spec.to_string()),
                    no_core,
                    ..SupCfg::default()
                };
                let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
                let (req, pre_open) = measured(spec);
                if pre_open {
                    let _ = s.call(&open_req());
                }
                tls.push(s.call(&req).tl);
            }
            println!(
                "{spec} | {} | {n} | {} | {} | {}",
                if no_core {
                    "off (RLIMIT_CORE 0)"
                } else {
                    "as the machine has it"
                },
                ms_list(&tls, |t| t.detected),
                ms_list(&tls, |t| t.gone),
                ms_list(&tls, |t| t.delivered)
            );
        }
    }
}

fn healthy_table(w: &World, o: &Opts) {
    println!(
        "\n== S4a: healthy requests under a short watchdog (does the watchdog kill work that is only slow?) =="
    );
    println!(
        "a kill = the call needed a recovery (tl.attempts > 0); 'ChildFailed' = the retry was killed too"
    );
    println!(
        "watchdog | request | n | answered without recovery | recovered by a retry | ChildFailed | request time ms (median/min/max)"
    );
    let n = if o.quick { 10 } else { 20 };
    for wd in [50u64, 200, 1000] {
        for (doc, name, req) in [
            (
                "text-1000",
                "open text-1000 (open deadline 1000)",
                open_req(),
            ),
            (
                "text-1000",
                "render scale 0.2 PNG",
                Req::Render {
                    page: 5,
                    bucket: 20,
                    png: true,
                },
            ),
            (
                "text-1000",
                "render scale 1.0 PNG",
                Req::Render {
                    page: 5,
                    bucket: 100,
                    png: true,
                },
            ),
            (
                "text-1000",
                "render scale 5.0 PNG",
                Req::Render {
                    page: 5,
                    bucket: 500,
                    png: true,
                },
            ),
            (
                "text-1000",
                "search text-1000 (Progress frames)",
                Req::Search {
                    query: "Page".into(),
                },
            ),
        ] {
            let cfg = SupCfg {
                watchdog: Duration::from_millis(wd),
                ..SupCfg::default()
            };
            let mut s = Sup::new(w, &doc_path(w, doc), cfg);
            let (mut clean_n, mut retried, mut failed) = (0, 0, 0);
            let mut times = Vec::new();
            for i in 0..n {
                if matches!(req, Req::Open { .. }) {
                    let _ = s.call(&Req::Close);
                    if i == 0 {
                        let _ = s.call(&Req::Ping);
                    }
                } else if i == 0 {
                    let _ = s.call(&open_req());
                }
                let out = s.call(&req);
                match (&out.result, out.tl.attempts) {
                    (Ok(_), 0) => clean_n += 1,
                    (Ok(_), _) => retried += 1,
                    _ => failed += 1,
                }
                times.push(ms_of(out.tl.finished - out.tl.t0));
            }
            println!(
                "{wd} | {name} | {n} | {clean_n} | {retried} | {failed} | {}",
                stats(&times)
            );
        }
    }
}

fn stop_table(w: &World, o: &Opts) {
    println!("\n== S4a: Stop on a running search ==");
    println!(
        "watchdog 5000 ms here (so that only the Stop acts); the stop comes 50 ms into the search"
    );
    println!(
        "way | doc | grace | n | Stop -> Cancelled/killed (ms) | Stop -> ready for the next request (ms) | next tile delivered after (ms) | pages done | child: mean / max per page (ms) | outcomes"
    );
    let n = o.n.max(3);
    let mut docs = vec!["text-1000", "text-5000"];
    if o.quick {
        docs.truncate(1);
    }
    for doc in docs {
        for (way, fault) in [
            ("cooperative", None),
            ("child ignores Cancel (nocancel)", Some("search@0:nocancel")),
            ("stuck inside page 3 (hang)", Some("search@3:hang")),
        ] {
            for grace in [50u64, 200, 1000] {
                if fault.is_none() && grace != 200 {
                    continue; // the grace plays no part when the child answers
                }
                let (mut a, mut r, mut t, mut pg, mut pm, mut px) =
                    (vec![], vec![], vec![], vec![], vec![], vec![]);
                let mut oc: BTreeMap<String, usize> = BTreeMap::new();
                for _ in 0..n {
                    let cfg = SupCfg {
                        watchdog: Duration::from_millis(5000),
                        grace: Duration::from_millis(grace),
                        fault: fault.map(String::from),
                        ..SupCfg::default()
                    };
                    let mut s = Sup::new(w, &doc_path(w, doc), cfg);
                    let _ = s.call(&open_req());
                    let sr = s.search_stop("Page", Duration::from_millis(50));
                    *oc.entry(sr.how.clone()).or_default() += 1;
                    if sr.t_stop > 0 && sr.t_answer >= sr.t_stop {
                        a.push(ms_of(sr.t_answer - sr.t_stop));
                    }
                    if sr.t_stop > 0 && sr.t_ready >= sr.t_stop {
                        r.push(ms_of(sr.t_ready - sr.t_stop));
                    }
                    if sr.how == "cancelled" {
                        pg.push(f64::from(sr.pages_done));
                        if sr.pages_done > 0 {
                            pm.push(ms_of(sr.total_ns) / f64::from(sr.pages_done));
                        }
                        px.push(ms_of(sr.max_page_ns));
                    }
                    let tt = mono_ns();
                    let d = s.call(&PNG1);
                    if d.delivered() {
                        t.push(
                            ms_of(mono_ns() - tt)
                                + if sr.t_ready > 0 {
                                    ms_of(tt - sr.t_stop)
                                } else {
                                    0.0
                                },
                        );
                    }
                }
                let oc: Vec<String> = oc.iter().map(|(k, v)| format!("{k} x{v}")).collect();
                println!(
                    "{way} | {doc} | {grace} | {n} | {} | {} | {} | {} | {} / {} | {}",
                    stats(&a),
                    stats(&r),
                    stats(&t),
                    stats(&pg),
                    stats(&pm),
                    stats(&px),
                    oc.join("; ")
                );
            }
        }
    }
    // a Stop is not an error and not counted toward the cap
    let cfg = SupCfg {
        watchdog: Duration::from_millis(5000),
        grace: Duration::from_millis(50),
        cap: 2,
        fault: Some("search@3:hang".into()),
        persistent: true,
        ..SupCfg::default()
    };
    let mut s = Sup::new(w, &doc_path(w, "text-1000"), cfg);
    let _ = s.call(&open_req());
    let mut hows = Vec::new();
    for _ in 0..5 {
        hows.push(s.search_stop("Page", Duration::from_millis(50)).how);
    }
    let again = s.call(&PNG1);
    println!(
        "\nstop does not count: cap 2, five Stops that each ended by a kill: {:?}; restarts counted toward the cap = {}; kills = {}; refused = {}; the next tile: {}",
        hows,
        s.restarts,
        s.kills,
        s.refused,
        again.text()
    );
}

fn restart_series(w: &World, o: &Opts) {
    println!("\n== S4a: many kill-and-restart cycles with a document open ==");
    let cycles = o.cycles;
    let cfg = SupCfg {
        cap: 100_000,
        ..SupCfg::default()
    };
    let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
    let _ = s.call(&open_req());
    let _ = s.call(&PNG1);
    let (fd0, rss0, ch0) = (fd_count(), rss_kb(), my_children().len());
    let mut times = Vec::new();
    let mut digests: BTreeMap<String, usize> = BTreeMap::new();
    let mut first_half = Vec::new();
    let mut second_half = Vec::new();
    for i in 0..cycles {
        if let Some(pid) = s.pid() {
            unsafe { libc::kill(pid, libc::SIGKILL) }; // the child is killed from outside, like a crash
        }
        let out = s.call(&PNG1);
        *digests.entry(digest(&PNG1, &out)).or_default() += 1;
        let t = ms_of(out.tl.finished - out.tl.t0);
        times.push(t);
        if i < cycles / 2 {
            first_half.push(t)
        } else {
            second_half.push(t)
        }
    }
    let (fd1, rss1, ch1) = (fd_count(), rss_kb(), my_children());
    println!(
        "cycles: {cycles}; each: SIGKILL from outside, then the next tile request (detect, reap, start, reopen, retry)"
    );
    println!("restart time per cycle, ms: {}", stats(&times));
    println!("first half: {}", stats(&first_half));
    println!("second half: {}", stats(&second_half));
    println!("parent open descriptors: before {fd0}, after {fd1}");
    println!("parent resident memory: before {rss0} kB, after {rss1} kB");
    let zombies = ch1.iter().filter(|(_, st)| *st == 'Z').count();
    println!(
        "children of the parent: before {ch0}, after {} (of them zombies: {zombies}); restarts counted: {}; children started: {}",
        ch1.len(),
        s.restarts,
        s.started
    );
    println!(
        "answers of the {cycles} recovered tiles: {} distinct ({:?})",
        digests.len(),
        digests.values().collect::<Vec<_>>()
    );
    drop(s);
    let after_drop = my_children();
    println!(
        "after the supervisor is dropped: children of the parent: {} (zombies {})",
        after_drop.len(),
        after_drop.iter().filter(|(_, s)| *s == 'Z').count()
    );
    // the cap
    for (cap, spec) in [(3u32, "render:abort"), (3, "render:hang")] {
        let cfg = SupCfg {
            watchdog: Duration::from_millis(200),
            cap,
            fault: Some(spec.into()),
            persistent: true,
            ..SupCfg::default()
        };
        let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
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
        let ch = my_children();
        println!(
            "  children of the parent now: {} (zombies {})",
            ch.len(),
            ch.iter().filter(|(_, st)| *st == 'Z').count()
        );
    }
}

fn pdeath(w: &World) {
    println!(
        "\n== S4a: parent death (PR_SET_PDEATHSIG is tied to the THREAD that created the child) =="
    );
    let obs = |c: &mut Child, ms: u64| -> String {
        let t = Instant::now();
        loop {
            if let Ok(Some(s)) = c.try_wait() {
                return format!(
                    "dead after {:.1} ms (signal {:?})",
                    t.elapsed().as_secs_f64() * 1e3,
                    s.signal()
                );
            }
            if t.elapsed() > Duration::from_millis(ms) {
                return format!("alive after {ms} ms");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    // 1. spawned from a short-lived thread
    let exe = w.exe.clone();
    let e1 = exe.clone();
    let mut c1 = std::thread::spawn(move || spawn_raw(&e1, "s4a-sleeper", &[], None).map(|x| x.0))
        .join()
        .unwrap_or(Err("panic".into()));
    if let Ok(c) = c1.as_mut() {
        println!(
            "1. child created by a thread that then EXITED (the process goes on): {}",
            obs(c, 2000)
        );
        let _ = c.kill();
        let _ = c.wait();
    }
    // 2. spawned from a long-lived thread
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let e2 = exe.clone();
    let h = std::thread::spawn(move || {
        let c = spawn_raw(&e2, "s4a-sleeper", &[], None).map(|x| x.0);
        let _ = rx.recv(); // lives until told
        c
    });
    std::thread::sleep(Duration::from_millis(100));
    let alive = my_children().iter().filter(|(_, st)| *st != 'Z').count();
    std::thread::sleep(Duration::from_millis(700));
    let still = my_children().iter().filter(|(_, st)| *st != 'Z').count();
    println!(
        "2. child created by a thread that is STILL RUNNING: children alive at 100 ms = {alive}, at 800 ms = {still}"
    );
    let _ = tx.send(());
    let handle = h.join().unwrap_or(Err("panic".into()));
    if let Ok(mut c) = handle {
        println!("   after that thread ended: {}", obs(&mut c, 2000));
        let _ = c.kill();
        let _ = c.wait();
    }
    // 3. the whole parent dies
    let out = Command::new(&w.exe)
        .args(["--pdfium-probe", "--role", "s4a-pdeath-parent"])
        .stdin(Stdio::null())
        .output();
    if let Ok(o) = out {
        let pid: i32 = String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse()
            .unwrap_or(0);
        let t = Instant::now();
        let mut st = proc_state(pid);
        while st.is_some_and(|c| c != 'Z') && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(2));
            st = proc_state(pid);
        }
        println!(
            "3. the whole parent process ended right after it created the child (main thread): child state after {:.1} ms: {}",
            t.elapsed().as_secs_f64() * 1e3,
            match st {
                None => "gone".to_string(),
                Some('Z') => "dead (zombie of the reaper, not running)".to_string(),
                Some(c) => format!("STILL RUNNING ({c})"),
            }
        );
        if st.is_some_and(|c| c != 'Z') {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

/// the program of case 3: create the child from the main thread, print its pid, end at once
pub fn pdeath_parent(w_exe: &Path) -> ! {
    let mut cmd = Command::new(w_exe);
    cmd.args(["--pdfium-probe", "--role", "s4a-sleeper"])
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGKILL as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    if let Ok(c) = cmd.spawn() {
        println!("{}", c.id());
        let _ = io::stdout().flush();
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe { libc::_exit(0) }
}

fn consistency(w: &World) {
    println!(
        "\n== S4a: the state after a recovery equals an undisturbed run (render digest, search, text layer, outline) =="
    );
    let seq: Vec<Req> = vec![
        open_req(),
        Req::Render {
            page: 0,
            bucket: 100,
            png: true,
        },
        Req::Render {
            page: 50,
            bucket: 20,
            png: true,
        },
        Req::Search {
            query: "Page 7".into(),
        },
        Req::Text { page: 3 },
        Req::Outline,
        Req::Links { page: 3 },
        Req::Ping,
        Req::Render {
            page: 99,
            bucket: 100,
            png: true,
        },
    ];
    let run = |fault: Option<&str>, persistent: bool| -> Vec<String> {
        let cfg = SupCfg {
            watchdog: Duration::from_millis(500),
            open_deadline: Duration::from_millis(1000),
            start_deadline: Duration::from_millis(1000),
            fault: fault.map(String::from),
            persistent,
            ..SupCfg::default()
        };
        let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
        seq.iter()
            .map(|r| {
                let o = s.call(r);
                let d = digest(r, &o);
                if o.tl.attempts > 0 {
                    format!("{d} [recovered after: {}]", o.tl.how)
                } else {
                    d
                }
            })
            .collect()
    };
    let base = run(None, false);
    let base2 = run(None, false);
    println!("undisturbed run twice: equal = {}", base == base2);
    let strip = |v: &[String]| -> Vec<String> {
        v.iter()
            .map(|x| x.split(" [recovered").next().unwrap_or("").to_string())
            .collect()
    };
    let mut all_equal = true;
    for spec in [
        "start:abort",
        "open:abort",
        "open:hang",
        "render:abort",
        "render:segv",
        "render:hang",
        "render:garbage",
        "render:half",
        "render:dupid",
        "search@3:abort",
        "search@3:hang",
        "search@3:garbage",
        "ping:hang",
    ] {
        let got = run(Some(spec), false);
        let eq = strip(&got) == strip(&base);
        all_equal &= eq;
        let rec: Vec<String> = got
            .iter()
            .filter(|x| x.contains("[recovered"))
            .map(|x| {
                x.split("[recovered after: ")
                    .nth(1)
                    .unwrap_or("")
                    .trim_end_matches(']')
                    .to_string()
            })
            .collect();
        println!(
            "fault {spec:<18} answers equal to the undisturbed run: {eq:<5} ; recoveries seen: {}",
            if rec.is_empty() {
                "none (the fault was not reached by this sequence or not seen)".to_string()
            } else {
                rec.join(" | ")
            }
        );
        if !eq {
            for (i, (a, b)) in strip(&got).iter().zip(strip(&base).iter()).enumerate() {
                if a != b {
                    println!(
                        "    request {i}: got `{}` expected `{}`",
                        short(a),
                        short(b)
                    );
                }
            }
        }
    }
    println!("all answers equal for every fault point: {all_equal}");
}

fn selftest_cost(w: &World, o: &Opts) {
    println!(
        "\n== S4a: cost of each self-test form in the child (ms; the time of the form itself) =="
    );
    let n = if o.quick { 10 } else { 15 };
    for restrict in [true, false] {
        let mut by: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut labels: BTreeMap<String, String> = BTreeMap::new();
        let mut starts = Vec::new();
        for _ in 0..n {
            let cfg = SupCfg {
                restrict,
                ..SupCfg::default()
            };
            let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
            let t = mono_ns();
            let _ = s.call(&Req::Ping);
            starts.push(ms_of(mono_ns() - t));
            for l in s.last_hello.lines() {
                let p: Vec<&str> = l.split('\t').collect();
                if p.len() >= 2 {
                    if let Ok(ns) = p[1].parse::<u64>() {
                        by.entry(p[0].to_string()).or_default().push(ms_of(ns));
                    }
                    if p.len() >= 3 {
                        labels.insert(p[0].to_string(), p[2].to_string());
                    }
                }
            }
        }
        println!(
            "-- child {} (n = {n}) --",
            if restrict {
                "RESTRICTED (S1 filter: landlock with no path + seccomp deny list)"
            } else {
                "NOT restricted"
            }
        );
        for (k, v) in &by {
            println!(
                "{k:<10} {}  {}",
                stats(v),
                labels.get(k).cloned().unwrap_or_default()
            );
        }
        println!(
            "spawn -> first answer of a Ping (whole start), ms: {}",
            stats(&starts)
        );
    }
}

fn fuzz_section() {
    println!("\n== S4a: the decoder alone, seeded random test ==");
    let seed = 0x0051_5441_0000_0001u64;
    let n = 10_000;
    let t = Instant::now();
    let r = fuzz_run(seed, n);
    println!(
        "seed {seed:#x}; {} frames in total ({} random bytes or random headers, {} mutations of valid frames) in {:.0} ms",
        r.random_frames + r.mutations,
        r.random_frames,
        r.mutations,
        t.elapsed().as_secs_f64() * 1e3
    );
    println!(
        "panics {}; frames accepted {}; frames rejected {}; accepted frames that break an independent invariant {}",
        r.panics, r.accepted_frames, r.rejected, r.invariant_breaks
    );
    println!(
        "largest payload buffer capacity any decoder reached: {} bytes; largest bound of its table: {} bytes; decoders that went over their bound: {}",
        r.peak_cap, r.max_bound, r.over_bound
    );
    println!(
        "constructed violations (version, kind, id, 4 GB length, short length, duplicate) tried {}, refused {}",
        r.violations_tried, r.violations_refused
    );
}

pub fn run(w: &World, args: &[String]) {
    if flag(args, "--s4b") {
        host_b::run_host(w, args);
        return;
    }
    if args.iter().any(|a| a.starts_with("--s4a2")) || flag(args, "--s4b-a") || flag(args, "--s4c")
    {
        policy::run(w, args);
        return;
    }
    let o = Opts {
        quick: flag(args, "--quick"),
        n: opt(args, "--n")
            .and_then(|s| s.parse().ok())
            .unwrap_or(if flag(args, "--quick") { 3 } else { 5 }),
        cycles: opt(args, "--cycles")
            .and_then(|s| s.parse().ok())
            .unwrap_or(if flag(args, "--quick") { 50 } else { 200 }),
    };
    let dd = w.base.join("docs");
    let _ = fs::write(dd.join("text-5000.pdf"), docs::plain(5000));
    let mut w2 = World {
        base: w.base.clone(),
        outside: w.outside.clone(),
        lib: w.lib.clone(),
        exe: w.exe.clone(),
        tcp_a: w.tcp_a.try_clone().expect("listener"),
        tcp_b: w.tcp_b.try_clone().expect("listener"),
        docs: w.docs.clone(),
        skipped: Vec::new(),
        calls: std::cell::RefCell::new(None),
        timeout_s: std::cell::Cell::new(120),
    };
    w2.docs.push(("text-5000".into(), dd.join("text-5000.pdf")));
    let w = &w2;
    println!("== RFC 051 spike S4a (Linux): the parent's failure behaviour ==");
    println!("expectations (written before the first run):");
    for e in EXPECTATIONS_S4A {
        println!("  {e}");
    }
    println!(
        "parameters: every time is a test parameter; repetitions per cell n = {}; quick = {}",
        o.n, o.quick
    );
    println!(
        "machine: {} ; load average {}",
        fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim(),
        loadavg()
    );
    let any = [
        "--s4a-fuzz",
        "--s4a-healthy",
        "--s4a-faults",
        "--s4a-stop",
        "--s4a-restarts",
        "--s4a-pdeath",
        "--s4a-consistency",
        "--s4a-selftests",
    ]
    .iter()
    .any(|f| flag(args, f));
    let on = |f: &str| !any || flag(args, f);
    if on("--s4a-fuzz") {
        fuzz_section();
    }
    if on("--s4a-selftests") {
        selftest_cost(w, &o);
    }
    if on("--s4a-pdeath") {
        pdeath(w);
    }
    if on("--s4a-consistency") {
        consistency(w);
    }
    if on("--s4a-healthy") {
        healthy_table(w, &o);
    }
    if on("--s4a-faults") {
        core_table(w, &o);
        fault_table(w, &o);
    }
    if on("--s4a-stop") {
        stop_table(w, &o);
    }
    if on("--s4a-restarts") {
        restart_series(w, &o);
    }
    let ch = my_children();
    println!(
        "\nat the end: children of the probe still present: {} (zombies {})",
        ch.len(),
        ch.iter().filter(|(_, s)| *s == 'Z').count()
    );
}
