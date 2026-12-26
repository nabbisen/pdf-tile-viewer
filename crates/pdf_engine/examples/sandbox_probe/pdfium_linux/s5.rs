//! RFC 051 spike S5 (Linux): a run on documents the owner chooses — **numbers only**, nothing copied, nothing printed that
//! belongs to a document. A probe, not shipped; **measure only, no recommendation**.
//! Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s5-real-documents-linux.md`.
//!
//! ```text
//! cargo run --release -p pdf_engine --example sandbox_probe -- --pdfium-probe --world <scratch-folder-inside-the-project> --s5 --docs <folder>
//! ```
//!
//! The six binding constraints of the owner's decision, and where each is met:
//! 1. **The parent never copies, writes or reads a document.** It opens the file read-only (`O_NOFOLLOW`), looks at its
//!    size (`fstat`), hands the descriptor to the child and closes its own copy at once (`ChildProc::start`). The first
//!    bytes (the PDF header) are read by the child. Nothing of a document is written anywhere; the only output is the
//!    standard output, and the scratch folder holds only the marker file this program writes.
//! 2. **Output: numbers, fixed words and system-call names only.** Every `println!` below takes numbers and `&'static str`
//!    words. A document is `d1`, `d2`, … in the order of an internal sorted listing (not printed). The child answers with
//!    numbers and fixed codes; a digest made of a document is compared inside the parent and never printed; no path, no
//!    file name, no text, no font name, no PDFium error text (the word `error` and a count) is ever carried or printed.
//! 3. **No tracing.** The refused calls come from a seccomp filter in trap mode inside the child with a `SIGSYS` handler
//!    that records the call number (`restrict_linux.rs`); the names come from a table in this program
//!    (`s5_names.rs`); a number without a name is printed as the number.
//! 4. **Nothing is sent.** The program opens no socket at all: the channel to the children is two pipes.
//! 5. **One command**, read-only on `<folder>`: entered folders are real folders inside it (a symlink is never followed
//!    and never read), files that are not PDFs are skipped by their first bytes (in the child), at most 200 documents
//!    are measured (`--s5-max-docs N` changes the test value) and 1000 files are examined.
//! 6. **Never "complete"**: the last lines say, in fixed words, that the list is not a proof.
//!
//! The crash gate stays: no child is started to crash; every child sets the dump switch first (core limit 0, not
//! dumpable) and says so in its READY answer; a child that says otherwise stops the run (exit 86).

use super::s5_child::*;
use super::s5_names::NAMES_X86_64;
use super::*;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;

const DEFAULT_MAX_DOCS: usize = 200;
const MAX_FILES: usize = 1000;
const MAX_ENTRIES: usize = 200_000;
const MAX_DEPTH: usize = 8;
const OTHER_PAGES: u32 = 40;
const QUERY: &str = "e";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// the three scales (label, bucket in percent)
const SCALES5: [(&str, u16); 3] = [("0.2", 20), ("1.0", 100), ("5.0", 500)];

// ------------------------------------------------------------------------------------------------
// The listing of the folder (never printed)
// ------------------------------------------------------------------------------------------------

#[derive(Default, Debug)]
pub(super) struct Listing {
    /// regular files, sorted by their path bytes
    pub files: Vec<PathBuf>,
    pub symlinks: usize,
    pub other_kinds: usize,
    pub folders: usize,
    pub unreadable: usize,
    pub not_examined: usize,
}

/// Regular files below `root`: folders are entered only if they are real folders (a symlink is counted and neither
/// followed nor read), at most `MAX_DEPTH` deep; special files (pipes, devices, sockets) are counted and not opened.
pub(super) fn list_files(root: &Path, max_files: usize) -> Listing {
    let mut out = Listing::default();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            out.unreadable += 1;
            continue;
        };
        out.folders += 1;
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                out.not_examined += 1;
                continue;
            }
            let Ok(t) = e.file_type() else {
                out.unreadable += 1;
                continue;
            };
            if t.is_symlink() {
                out.symlinks += 1;
            } else if t.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((e.path(), depth + 1));
                } else {
                    out.not_examined += 1;
                }
            } else if t.is_file() {
                out.files.push(e.path());
            } else {
                out.other_kinds += 1;
            }
        }
    }
    out.files.sort();
    if out.files.len() > max_files {
        out.not_examined += out.files.len() - max_files;
        out.files.truncate(max_files);
    }
    out
}

/// Opens a document read-only and without following a symlink; returns the descriptor and the size from `fstat`.
/// The parent reads **no byte** through it.
pub(super) fn open_for_child(path: &Path) -> io::Result<(File, u64)> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok((f, meta.len()))
}

/// The pages measured: the first, the last, and up to 40 others spread evenly between them.
pub(super) fn sample_pages(n: u32) -> Vec<u32> {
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

fn median(v: &[u64]) -> u64 {
    let mut s = v.to_vec();
    s.sort_unstable();
    s.get(s.len() / 2).copied().unwrap_or(0)
}

/// The name of a call number, or the number itself (as `call-number-N`).
pub(super) fn call_name(nr: u32) -> String {
    NAMES_X86_64
        .iter()
        .find(|(n, _)| *n == nr)
        .map_or_else(|| format!("call-number-{nr}"), |(_, s)| (*s).to_string())
}

// ------------------------------------------------------------------------------------------------
// The channel and the children
// ------------------------------------------------------------------------------------------------

struct PipeIn {
    f: File,
}

impl Read for PipeIn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut p = libc::pollfd {
            fd: self.f.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd
        let r = unsafe { libc::poll(&mut p, 1, REQUEST_TIMEOUT.as_millis() as c_int) };
        if r == 0 {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.f.read(buf)
    }
}

use std::ffi::c_int;

fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as c_int; 2];
    // SAFETY: fds is two ints; both ends close on exec
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: just created, owned by nobody else
    Ok(unsafe {
        (
            std::os::fd::FromRawFd::from_raw_fd(fds[0]),
            std::os::fd::FromRawFd::from_raw_fd(fds[1]),
        )
    })
}

pub(super) struct Opts {
    exe: PathBuf,
    lib: PathBuf,
    folders: Vec<PathBuf>,
    calls: String,
    /// tests only: `--s5-test-hooks`, `--s5-test-no-dump-switch`
    hooks: bool,
    no_switch: bool,
    /// tests only: print what the parent can tell about its own descriptor of the document at hand-over
    check_fd: bool,
}

struct Ready {
    restricted_ok: bool,
    dumps_possible: bool,
}

struct ChildProc {
    child: Pid,
    /// closed (taken) when the child is to end: the child's request loop ends at the end of the pipe
    req: Option<File>,
    ans: PipeIn,
}

impl ChildProc {
    /// Opens the document, hands the descriptor to a new child and closes the parent's copy at once.
    fn start(
        o: &Opts,
        doc: &Path,
        restricted: bool,
    ) -> Result<(ChildProc, Ready, u64), &'static str> {
        let (docf, size) = open_for_child(doc).map_err(|_| "open-error")?;
        let (req_r, req_w) = pipe().map_err(|_| "start-error")?;
        let (ans_r, ans_w) = pipe().map_err(|_| "start-error")?;
        let (a, b, c) = (
            dup_high(req_r.as_raw_fd()),
            dup_high(ans_w.as_raw_fd()),
            dup_high(docf.as_raw_fd()),
        );
        let mut argv_s: Vec<OsString> = ["--pdfium-probe", "--role", "s5-child", "--lib"]
            .iter()
            .map(OsString::from)
            .collect();
        argv_s.push(o.lib.clone().into_os_string());
        argv_s.extend(["--restrict", if restricted { "1" } else { "0" }].map(OsString::from));
        if restricted {
            for f in &o.folders {
                argv_s.push("--allow".into());
                argv_s.push(f.clone().into_os_string());
            }
            argv_s.extend(["--calls".into(), OsString::from(&o.calls)]);
        }
        if o.hooks {
            argv_s.push("--s5-test-hooks".into());
        }
        if o.no_switch {
            argv_s.push("--s5-test-no-dump-switch".into());
        }
        // `posix_spawn`, not `std::process::Command`: the standard library's spawn makes a `socketpair` of its own for
        // reporting a failed exec, and this mode makes no socket at all (constraint 4; a test denies the calls).
        let offset_at_handover = o.check_fd.then(|| fd_offset(docf.as_raw_fd()));
        let spawned = spawn_with(&o.exe, &argv_s, [(a, REQ_FD), (c, DOC_FD), (b, ANS_FD)]);
        // the parent's copies go now: the document descriptor first of all
        // SAFETY: the three duplicates made above
        unsafe {
            libc::close(a);
            libc::close(b);
            libc::close(c);
        }
        drop(docf);
        drop(req_r);
        drop(ans_w);
        if let Some(pos) = offset_at_handover {
            println!(
                "check parent_document_offset_at_handover={pos} parent_descriptors_on_the_document_after_handover={}",
                descriptors_on(doc)
            );
        }
        let child = spawned.map_err(|_| "start-error")?;
        let mut cp = ChildProc {
            child,
            req: Some(File::from(req_w)),
            ans: PipeIn {
                f: File::from(ans_r),
            },
        };
        let f = cp.read_frame()?;
        if f.first() != Some(&R5_READY) || f.len() < 3 {
            return Err("start-error");
        }
        Ok((
            cp,
            Ready {
                restricted_ok: f[1] == 1,
                dumps_possible: f[2] == 1,
            },
            size,
        ))
    }

    fn read_frame(&mut self) -> Result<Vec<u8>, &'static str> {
        read_frame(&mut self.ans, MAX_FRAME).map_err(|e| {
            if e.kind() == io::ErrorKind::TimedOut {
                "timeout"
            } else {
                "child-ended"
            }
        })
    }

    /// One request, the final answer (progress frames are skipped).
    fn ask(&mut self, head: &[u8]) -> Result<Vec<u8>, &'static str> {
        let req = self.req.as_mut().ok_or("child-ended")?;
        write_frame2(req, head, &[]).map_err(|_| "child-ended")?;
        loop {
            let f = self.read_frame()?;
            if f.first() != Some(&R5_PROGRESS) {
                return Ok(f);
            }
        }
    }
}

impl Drop for ChildProc {
    fn drop(&mut self) {
        // closing the request pipe ends the child's loop; the kill only if it does not end
        self.req.take();
        for _ in 0..100 {
            if self.child.exited() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        self.child.kill_and_wait();
    }
}

/// The read offset of an open descriptor, from `/proc/self/fdinfo` (test checks only): 0 = nothing was read through it.
fn fd_offset(fd: RawFd) -> i64 {
    fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("pos:").map(|v| v.trim().to_string()))
        })
        .and_then(|v| v.parse().ok())
        .unwrap_or(-1)
}

/// How many descriptors of this process point at `path` (test checks only; the path is compared, never printed).
fn descriptors_on(path: &Path) -> usize {
    let Ok(rd) = fs::read_dir("/proc/self/fd") else {
        return usize::MAX;
    };
    let want = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    rd.flatten()
        .filter(|e| fs::read_link(e.path()).is_ok_and(|t| t == want))
        .count()
}

/// A child process started by `posix_spawn`.
struct Pid(libc::pid_t);

impl Pid {
    /// True once the child has ended (it is reaped by this call).
    fn exited(&self) -> bool {
        let mut st: c_int = 0;
        // SAFETY: waitpid on our own child, no blocking
        unsafe { libc::waitpid(self.0, &mut st, libc::WNOHANG) != 0 }
    }
    fn kill_and_wait(&self) {
        let mut st: c_int = 0;
        // SAFETY: our own child
        unsafe {
            libc::kill(self.0, libc::SIGKILL);
            libc::waitpid(self.0, &mut st, 0);
        }
    }
}

/// Starts `exe` with `args` (after argv[0]) and the three descriptor moves `(from, to)`; its standard streams are
/// `/dev/null`. Every other descriptor of the parent is close-on-exec.
fn spawn_with(exe: &Path, args: &[OsString], moves: [(RawFd, RawFd); 3]) -> Result<Pid, ()> {
    use std::os::unix::ffi::OsStrExt;
    let to_c = |s: &OsStr| std::ffi::CString::new(s.as_bytes()).map_err(|_| ());
    let path = to_c(exe.as_os_str())?;
    let mut cargs = vec![path.clone()];
    for a in args {
        cargs.push(to_c(a)?);
    }
    let mut argv: Vec<*mut libc::c_char> = cargs.iter().map(|c| c.as_ptr() as *mut _).collect();
    argv.push(std::ptr::null_mut());
    let devnull = std::ffi::CString::new("/dev/null").map_err(|_| ())?;
    unsafe extern "C" {
        static environ: *const *mut libc::c_char;
    }
    // SAFETY: the file-actions object is initialised before use and destroyed after; all pointers outlive the call
    unsafe {
        let mut fa: libc::posix_spawn_file_actions_t = std::mem::zeroed();
        if libc::posix_spawn_file_actions_init(&mut fa) != 0 {
            return Err(());
        }
        let mut ok = true;
        for (from, to) in moves {
            ok &= libc::posix_spawn_file_actions_adddup2(&mut fa, from, to) == 0;
        }
        ok &=
            libc::posix_spawn_file_actions_addopen(&mut fa, 0, devnull.as_ptr(), libc::O_RDONLY, 0)
                == 0;
        ok &=
            libc::posix_spawn_file_actions_addopen(&mut fa, 1, devnull.as_ptr(), libc::O_WRONLY, 0)
                == 0;
        ok &=
            libc::posix_spawn_file_actions_addopen(&mut fa, 2, devnull.as_ptr(), libc::O_WRONLY, 0)
                == 0;
        let mut pid: libc::pid_t = 0;
        let r = if ok {
            libc::posix_spawn(
                &mut pid,
                path.as_ptr(),
                &fa,
                std::ptr::null(),
                argv.as_ptr(),
                environ,
            )
        } else {
            -1
        };
        libc::posix_spawn_file_actions_destroy(&mut fa);
        if r == 0 { Ok(Pid(pid)) } else { Err(()) }
    }
}

fn fail_word(code: u8) -> &'static str {
    match code {
        F_NOT_PDF => "not-a-pdf",
        F_EMPTY => "empty",
        F_PASSWORD => "needs-password",
        F_NO_DOC => "no-document",
        _ => "error",
    }
}

// ------------------------------------------------------------------------------------------------
// What is measured, per request kind
// ------------------------------------------------------------------------------------------------

struct Tile {
    render_ns: u64,
    encode_ns: u64,
    total_ns: u64,
    w: u32,
    h: u32,
    hash: u64,
    bytes: usize,
}

enum Opened {
    Ok {
        open_ns: u64,
        pages: u32,
    },
    /// a fixed word
    No(&'static str),
}

fn open(c: &mut ChildProc) -> Result<Opened, &'static str> {
    let f = c.ask(&[Q5_OPEN])?;
    let mut rd = Rd { b: &f, p: 0 };
    match rd.u8() {
        Some(R5_OPEN) => Ok(Opened::Ok {
            open_ns: rd.u64().unwrap_or(0),
            pages: rd.u32().unwrap_or(0),
        }),
        Some(R5_FAIL) => Ok(Opened::No(fail_word(rd.u8().unwrap_or(0)))),
        _ => Ok(Opened::No("error")),
    }
}

fn tile(
    c: &mut ChildProc,
    page: u32,
    bucket: u16,
) -> Result<Result<Tile, &'static str>, &'static str> {
    let mut q = vec![Q5_TILE];
    q.extend_from_slice(&page.to_le_bytes());
    q.extend_from_slice(&bucket.to_le_bytes());
    let t0 = Instant::now();
    let f = c.ask(&q)?;
    let total_ns = t0.elapsed().as_nanos() as u64;
    let mut rd = Rd { b: &f, p: 0 };
    if rd.u8() != Some(R5_TILE) {
        return Ok(Err("error"));
    }
    let (render_ns, encode_ns) = (rd.u64().unwrap_or(0), rd.u64().unwrap_or(0));
    let (w, h, hash) = (
        rd.u32().unwrap_or(0),
        rd.u32().unwrap_or(0),
        rd.u64().unwrap_or(0),
    );
    Ok(Ok(Tile {
        render_ns,
        encode_ns,
        total_ns,
        w,
        h,
        hash,
        bytes: rd.rest().len(),
    }))
}

struct Searched {
    total_ns: u64,
    max_page_ns: u64,
    hits: u32,
    digest: u64,
}

fn search(c: &mut ChildProc) -> Result<Result<Searched, &'static str>, &'static str> {
    let mut q = vec![Q5_SEARCH];
    q.extend_from_slice(QUERY.as_bytes());
    let f = c.ask(&q)?;
    let mut rd = Rd { b: &f, p: 0 };
    if rd.u8() != Some(R5_SEARCH) {
        return Ok(Err("error"));
    }
    Ok(Ok(Searched {
        total_ns: rd.u64().unwrap_or(0),
        max_page_ns: rd.u64().unwrap_or(0),
        hits: rd.u32().unwrap_or(0),
        digest: rd.u64().unwrap_or(0),
    }))
}

fn text(c: &mut ChildProc, page: u32) -> Result<Result<(u64, u64), &'static str>, &'static str> {
    let mut q = vec![Q5_TEXT];
    q.extend_from_slice(&page.to_le_bytes());
    let f = c.ask(&q)?;
    let mut rd = Rd { b: &f, p: 0 };
    if rd.u8() != Some(R5_TEXT) {
        return Ok(Err("error"));
    }
    Ok(Ok((rd.u64().unwrap_or(0), rd.u64().unwrap_or(0))))
}

fn refused(c: &mut ChildProc) -> Result<Vec<u32>, &'static str> {
    let f = c.ask(&[Q5_REFUSED])?;
    let mut rd = Rd { b: &f, p: 0 };
    if rd.u8() != Some(R5_REFUSED) {
        return Err("error");
    }
    let n = rd.u32().unwrap_or(0).min(512);
    Ok((0..n).filter_map(|_| rd.u32()).collect())
}

// ------------------------------------------------------------------------------------------------
// The totals and the run
// ------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Totals {
    examined: usize,
    measured: usize,
    skipped: BTreeMap<&'static str, usize>,
    pages: usize,
    tiles_equal: usize,
    tiles_differs: usize,
    search_equal: usize,
    search_differs: usize,
    text_equal: usize,
    text_differs: usize,
    unchecked: usize,
    failures: BTreeMap<(&'static str, &'static str), usize>,
    /// call number -> documents that saw it refused
    refused: BTreeMap<u32, usize>,
    max_render_ns: [u64; 3],
    max_search_page_ns: u64,
}

/// The S3b allow list with its channel calls changed for this mode's channel: the two socket calls (`sendto`,
/// `recvfrom`) leave, because the channel is a pair of pipes and no socket exists; `write` joins (`read` is on the list
/// already). `rt_sigreturn`, which the trap handler's return needs, is added where the filter is built.
pub(super) fn allow_list() -> Vec<String> {
    let mut v: Vec<String> = PDFIUM_ALLOW_LIST
        .iter()
        .filter(|n| !matches!(**n, "sendto" | "recvfrom"))
        .map(|n| (*n).to_string())
        .collect();
    v.push("write".to_string());
    v
}

fn word(eq: Option<bool>) -> &'static str {
    match eq {
        Some(true) => "equal",
        Some(false) => "differs",
        None => "unchecked",
    }
}

/// The crash gate and the restrictions: a child that could still write a dump, or whose restrictions are not on,
/// stops the whole run with a fixed word.
fn gate(r: &Ready, restricted: bool) {
    if r.dumps_possible {
        println!(
            "\nREFUSED by the crash gate: a child started without the dump switch on. Nothing was measured; the probe stops here."
        );
        let _ = std::io::stdout().flush();
        std::process::exit(86);
    }
    if restricted && !r.restricted_ok {
        println!(
            "\nthe restrictions could not be applied in the child (restrictions-not-applied); a measurement without them says nothing. The probe stops here."
        );
        let _ = std::io::stdout().flush();
        std::process::exit(4);
    }
}

fn note_fail(
    t: &mut Totals,
    doc: &mut BTreeMap<(&'static str, &'static str), usize>,
    kind: &'static str,
    w: &'static str,
) {
    *t.failures.entry((kind, w)).or_default() += 1;
    *doc.entry((kind, w)).or_default() += 1;
}

fn measure(o: &Opts, n: usize, path: &Path, t: &mut Totals) {
    let name = format!("d{n}");
    let mut fails: BTreeMap<(&'static str, &'static str), usize> = BTreeMap::new();
    let (mut r, ready, size) = match ChildProc::start(o, path, true) {
        Ok(x) => x,
        Err(w) => {
            println!("{name} failed start {w}");
            *t.failures.entry(("start", w)).or_default() += 1;
            return;
        }
    };
    gate(&ready, true);
    let (open_ns, pages) = match open(&mut r) {
        Ok(Opened::Ok { open_ns, pages }) => (open_ns, pages),
        Ok(Opened::No(w)) if matches!(w, "not-a-pdf" | "empty" | "needs-password") => {
            println!("{name} skipped {w}");
            *t.skipped.entry(w).or_default() += 1;
            return;
        }
        Ok(Opened::No(w)) | Err(w) => {
            println!("{name} failed open {w}");
            *t.failures.entry(("open", w)).or_default() += 1;
            return;
        }
    };
    let (mut u, uready, _) = match ChildProc::start(o, path, false) {
        Ok(x) => x,
        Err(w) => {
            println!("{name} failed start-control {w}");
            *t.failures.entry(("start-control", w)).or_default() += 1;
            return;
        }
    };
    gate(&uready, false);
    let u_open = matches!(open(&mut u), Ok(Opened::Ok { .. }));
    if !u_open {
        println!("{name} failed open-control");
        *t.failures.entry(("open-control", "error")).or_default() += 1;
        return;
    }
    t.measured += 1;
    let sample = sample_pages(pages);
    println!(
        "{name} size_bytes={size} pages={pages} sampled_pages={} open_ms={}",
        sample.len(),
        ms2(open_ns)
    );
    t.pages += sample.len();
    let mut dead = false;
    let mut differs = 0usize;
    let (mut child_ns, mut total_ns): ([Vec<u64>; 3], [Vec<u64>; 3]) = Default::default();
    let mut biggest: Option<(u64, u32)> = None;
    'pages: for &p in &sample {
        for (si, (label, bucket)) in SCALES5.iter().enumerate() {
            let a = match tile(&mut r, p, *bucket) {
                Ok(Ok(x)) => x,
                Ok(Err(w)) => {
                    note_fail(t, &mut fails, "render", w);
                    continue;
                }
                Err(w) => {
                    note_fail(t, &mut fails, "render", w);
                    dead = true;
                    break 'pages;
                }
            };
            let b = tile(&mut u, p, *bucket);
            let eq = match b {
                Ok(Ok(b)) => Some((a.w, a.h, a.hash) == (b.w, b.h, b.hash)),
                _ => None,
            };
            match eq {
                Some(true) => t.tiles_equal += 1,
                Some(false) => {
                    t.tiles_differs += 1;
                    differs += 1;
                }
                None => t.unchecked += 1,
            }
            child_ns[si].push(a.render_ns);
            total_ns[si].push(a.total_ns);
            t.max_render_ns[si] = t.max_render_ns[si].max(a.render_ns);
            let px = u64::from(a.w) * u64::from(a.h);
            if biggest.is_none_or(|(b, _)| px > b) {
                biggest = Some((px, p));
            }
            println!(
                "{name} tile page={p} scale={label} child_render_ms={} child_encode_ms={} parent_total_ms={} pixels={}x{} answer_bytes={} versus_unrestricted={}",
                ms2(a.render_ns),
                ms2(a.encode_ns),
                ms2(a.total_ns),
                a.w,
                a.h,
                a.bytes,
                word(eq)
            );
        }
    }
    for (si, (label, _)) in SCALES5.iter().enumerate() {
        if !child_ns[si].is_empty() {
            println!(
                "{name} scale={label} tiles={} child_render_ms_largest={} child_render_ms_median={} parent_total_ms_largest={} parent_total_ms_median={}",
                child_ns[si].len(),
                ms2(*child_ns[si].iter().max().unwrap_or(&0)),
                ms2(median(&child_ns[si])),
                ms2(*total_ns[si].iter().max().unwrap_or(&0)),
                ms2(median(&total_ns[si]))
            );
        }
    }
    if !dead {
        match (search(&mut r), search(&mut u)) {
            (Ok(Ok(a)), b) => {
                let eq = match b {
                    Ok(Ok(b)) => Some((a.hits, a.digest) == (b.hits, b.digest)),
                    _ => None,
                };
                match eq {
                    Some(true) => t.search_equal += 1,
                    Some(false) => {
                        t.search_differs += 1;
                        differs += 1;
                    }
                    None => t.unchecked += 1,
                }
                t.max_search_page_ns = t.max_search_page_ns.max(a.max_page_ns);
                println!(
                    "{name} search query_length=1 total_ms={} largest_page_ms={} hits={} versus_unrestricted={}",
                    ms2(a.total_ns),
                    ms2(a.max_page_ns),
                    a.hits,
                    word(eq)
                );
            }
            (Ok(Err(w)), _) => note_fail(t, &mut fails, "search", w),
            (Err(w), _) => {
                note_fail(t, &mut fails, "search", w);
                dead = true;
            }
        }
    }
    if !dead && let Some((_, p)) = biggest {
        match (text(&mut r, p), text(&mut u, p)) {
            (Ok(Ok((ns, d))), b) => {
                let eq = match b {
                    Ok(Ok((_, d2))) => Some(d == d2),
                    _ => None,
                };
                match eq {
                    Some(true) => t.text_equal += 1,
                    Some(false) => {
                        t.text_differs += 1;
                        differs += 1;
                    }
                    None => t.unchecked += 1,
                }
                println!(
                    "{name} text_layer page={p} ms={} versus_unrestricted={}",
                    ms2(ns),
                    word(eq)
                );
            }
            (Ok(Err(w)), _) => note_fail(t, &mut fails, "text", w),
            (Err(w), _) => {
                note_fail(t, &mut fails, "text", w);
                dead = true;
            }
        }
    }
    if o.hooks && !dead {
        let _ = r.ask(&[Q5_TEST_CALL]);
    }
    if !dead {
        match refused(&mut r) {
            Ok(v) if v.is_empty() => println!("{name} refused_calls none"),
            Ok(v) => {
                for nr in &v {
                    *t.refused.entry(*nr).or_default() += 1;
                }
                println!(
                    "{name} refused_calls {}",
                    v.iter()
                        .map(|n| call_name(*n))
                        .collect::<Vec<_>>()
                        .join(",")
                );
            }
            Err(w) => note_fail(t, &mut fails, "refused-list", w),
        }
    }
    println!("{name} differs={differs}");
    for ((k, w), c) in &fails {
        println!("{name} failed {k} {w} count={c}");
    }
}

fn ms2(ns: u64) -> String {
    format!("{:.2}", ns as f64 / 1e6)
}

pub(super) fn run(base: &Path, lib: &Path, args: &[String]) -> ! {
    let Some(docs) = opt(args, "--docs").map(PathBuf::from) else {
        println!("pdfium_probe --s5: --docs <folder> is required");
        std::process::exit(2);
    };
    let max_docs = opt(args, "--s5-max-docs")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MAX_DOCS);
    // the scratch folder: only the marker file this program writes
    if fs::create_dir(base)
        .and_then(|()| fs::write(base.join(MARKER_FILE), "created by sandbox_probe\n"))
        .is_err()
    {
        println!("pdfium_probe --s5: the scratch folder could not be made");
        std::process::exit(2);
    }
    let folders: Vec<PathBuf> = s3b::FONT_FOLDERS
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect();
    let calls = allow_list();
    let o = Opts {
        exe: std::env::current_exe().unwrap_or_default(),
        lib: lib.to_path_buf(),
        folders,
        calls: calls.join(","),
        hooks: flag(args, "--s5-test-hooks"),
        no_switch: flag(args, "--s5-test-child-no-dump-switch"),
        check_fd: flag(args, "--s5-test-check-descriptor"),
    };
    println!(
        "== RFC 051 spike S5 (Linux): documents of the owner's choice; numbers, fixed words and call names only =="
    );
    println!(
        "read-only on the folder; nothing is copied, written or sent; the program opens no socket; documents are named d1, d2, ... in an internal sorted order that is not printed"
    );
    println!(
        "limits: at most {max_docs} documents measured, at most {MAX_FILES} files examined, folders at most {MAX_DEPTH} deep; sample per document: first page, last page, up to {OTHER_PAGES} others spread evenly"
    );
    println!(
        "restricted child: no_new_privs + Landlock (read-only on the font folders, allowance A7: {} folders exist) + the S3b allow list as a seccomp filter in trap mode ({} calls: sendto and recvfrom left because there is no socket, write joined because the channel is a pipe, and rt_sigreturn for the handler's return); the unrestricted child is the control; the dump switch is on in both",
        o.folders.len(),
        calls.len()
    );
    println!(
        "kernel: {}",
        fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim()
    );
    let listing = list_files(&docs, MAX_FILES);
    if listing.folders == 0 {
        println!("docs-folder-unreadable");
        let _ = fs::remove_dir_all(base);
        std::process::exit(2);
    }
    println!(
        "listing: files={} folders_entered={} symlinks_skipped={} special_files_skipped={} unreadable={} not_examined={}",
        listing.files.len(),
        listing.folders,
        listing.symlinks,
        listing.other_kinds,
        listing.unreadable,
        listing.not_examined
    );
    let mut t = Totals::default();
    for (i, f) in listing.files.iter().enumerate() {
        if t.measured >= max_docs {
            println!(
                "document cap reached: {max_docs} documents measured; the remaining {} files are not examined",
                listing.files.len() - i
            );
            break;
        }
        t.examined += 1;
        // progress on standard error only (a long run prints nothing else until the end): the number of the file in
        // the sorted listing and the number of files listed; no name, no path
        eprintln!("measuring document {} of {}", i + 1, listing.files.len());
        measure(&o, i + 1, f, &mut t);
    }
    eprintln!("done");
    totals(&t, max_docs);
    let _ = fs::remove_dir_all(base);
    std::process::exit(0);
}

fn totals(t: &Totals, max_docs: usize) {
    println!("\n== totals ==");
    println!(
        "files_examined={} documents_measured={} documents_cap={max_docs} pages_sampled={}",
        t.examined, t.measured, t.pages
    );
    for (w, c) in &t.skipped {
        println!("skipped {w} count={c}");
    }
    println!(
        "tiles equal={} differs={}; search equal={} differs={}; text_layer equal={} differs={}; unchecked={}",
        t.tiles_equal,
        t.tiles_differs,
        t.search_equal,
        t.search_differs,
        t.text_equal,
        t.text_differs,
        t.unchecked
    );
    println!(
        "differs_total={}",
        t.tiles_differs + t.search_differs + t.text_differs
    );
    if t.refused.is_empty() {
        println!("refused_calls none");
    } else {
        for (nr, c) in &t.refused {
            println!("refused_call {} documents_that_saw_it={c}", call_name(*nr));
        }
    }
    if t.failures.is_empty() {
        println!("failures none");
    } else {
        for ((k, w), c) in &t.failures {
            println!("failures {k} {w} count={c}");
        }
    }
    for (si, (label, _)) in SCALES5.iter().enumerate() {
        println!(
            "scale={label} child_render_ms_largest_of_all_documents={}",
            ms2(t.max_render_ns[si])
        );
    }
    println!(
        "search_largest_page_ms_of_all_documents={}",
        ms2(t.max_search_page_ns)
    );
    println!(
        "\nthis list holds the calls seen on these documents; it is not a proof that no other call exists"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A scratch folder that removes itself.
    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!(
                "ptv-s5-{tag}-{}-{}",
                std::process::id(),
                mono_ns()
            ));
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A small PDF made by hand: `marker` is in its page text, its font name and its metadata; `pad` bytes of comment
    /// lines follow the header (offsets are computed after them, so the file stays valid).
    fn marker_pdf(marker: &str, pad: usize) -> Vec<u8> {
        let content = format!("BT /F1 12 Tf 20 100 Td (hello {marker} here is the letter e) Tj ET");
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
            format!("<< /Type /Font /Subtype /TrueType /BaseFont /{marker}Font /Encoding /WinAnsiEncoding >>"),
            format!("<< /Title ({marker}Title) /Author ({marker}Author) >>"),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let line = format!("% {}\n", "x".repeat(78));
        while out.len() < pad {
            out.extend_from_slice(line.as_bytes());
        }
        let mut offs = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offs.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let x = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes(),
        );
        for o in offs {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{x}\n%%EOF\n",
                objs.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    // ---- constraint 5 and the listing ------------------------------------------------------------------------

    #[test]
    fn s5_the_sample_is_the_first_the_last_and_forty_spread_evenly() {
        assert!(sample_pages(0).is_empty());
        assert_eq!(sample_pages(1), vec![0]);
        assert_eq!(sample_pages(2), vec![0, 1]);
        assert_eq!(sample_pages(5), vec![0, 1, 2, 3, 4]);
        assert_eq!(sample_pages(42), (0..42).collect::<Vec<_>>());
        let s = sample_pages(1000);
        assert_eq!(s.len(), 42);
        assert_eq!((s[0], *s.last().unwrap()), (0, 999));
        assert!(s.windows(2).all(|w| w[0] < w[1]));
        // spread: no gap is more than twice the even spacing
        assert!(s.windows(2).all(|w| w[1] - w[0] <= 2 * 1000 / 41 + 1));
    }

    #[test]
    fn s5_the_listing_skips_symlinks_special_files_and_never_leaves_the_folder() {
        let outside = Dir::new("out");
        fs::write(outside.path().join("secret.pdf"), b"%PDF-1.4 outside").unwrap();
        fs::create_dir(outside.path().join("sub")).unwrap();
        fs::write(
            outside.path().join("sub/inner.pdf"),
            b"%PDF-1.4 outside inner",
        )
        .unwrap();
        let d = Dir::new("in");
        fs::write(d.path().join("b.pdf"), b"%PDF-1.4").unwrap();
        fs::write(d.path().join("a.txt"), b"text").unwrap();
        fs::create_dir(d.path().join("nested")).unwrap();
        fs::write(d.path().join("nested/c.pdf"), b"%PDF-1.4").unwrap();
        symlink(
            outside.path().join("secret.pdf"),
            d.path().join("link-to-file.pdf"),
        )
        .unwrap();
        symlink(outside.path(), d.path().join("link-to-folder")).unwrap();
        let fifo = cpath(&d.path().join("a-fifo"));
        // SAFETY: a valid path, mode 0600
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let l = list_files(d.path(), 1000);
        let names: Vec<String> = l
            .files
            .iter()
            .map(|p| p.strip_prefix(d.path()).unwrap().display().to_string())
            .collect();
        assert_eq!(
            names,
            vec!["a.txt", "b.pdf", "nested/c.pdf"],
            "only real files inside the folder, sorted"
        );
        assert_eq!((l.symlinks, l.other_kinds, l.folders), (2, 1, 2));
        assert!(l.files.iter().all(|p| p.starts_with(d.path())));
    }

    #[test]
    fn s5_the_listing_stops_at_the_file_cap_and_counts_the_rest() {
        let d = Dir::new("cap");
        for i in 0..7 {
            fs::write(d.path().join(format!("f{i}.pdf")), b"%PDF-1.4").unwrap();
        }
        let l = list_files(d.path(), 5);
        assert_eq!((l.files.len(), l.not_examined), (5, 2));
    }

    // ---- constraint 1: the parent reads no byte -----------------------------------------------------------------

    #[test]
    fn s5_the_parent_opens_read_only_without_following_a_link_and_reads_nothing() {
        let d = Dir::new("open");
        let f = d.path().join("doc.pdf");
        fs::write(&f, marker_pdf("M", 0)).unwrap();
        let (file, size) = open_for_child(&f).unwrap();
        assert_eq!(size, fs::metadata(&f).unwrap().len());
        let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).unwrap();
        let field = |k: &str| {
            info.lines()
                .find_map(|l| l.strip_prefix(k))
                .unwrap()
                .trim()
                .to_string()
        };
        assert_eq!(
            field("pos:"),
            "0",
            "no byte was read through the descriptor"
        );
        let flags = i32::from_str_radix(&field("flags:"), 8).unwrap();
        assert_eq!(flags & libc::O_ACCMODE, libc::O_RDONLY, "opened read-only");
        // a symlink is not followed, a folder is not a document
        let l = d.path().join("link.pdf");
        symlink(&f, &l).unwrap();
        assert!(open_for_child(&l).is_err());
        assert!(open_for_child(d.path()).is_err());
    }

    #[test]
    fn s5_the_parent_side_of_the_program_has_no_call_that_reads_or_copies_a_file() {
        // a structural complement to the descriptor checks: the parent half of this file (before its tests) names no
        // call that reads a file's content or copies one; its only file operations are the listing, `open_for_child`
        // (open + fstat), the marker file of the scratch folder, and small /proc files
        let src = include_str!("s5.rs");
        let parent = &src[..src.find("#[cfg(test)]\nmod tests").unwrap()];
        for banned in [
            "fs::read(",
            "File::open(",
            "read_to_end",
            "fs::copy(",
            "io::copy(",
            "fs::rename(",
            "hard_link(",
            "copy_file_range",
            "sendfile",
            "splice(",
            "mmap(",
        ] {
            assert!(
                !parent.contains(banned),
                "the parent half of s5.rs contains `{banned}`"
            );
        }
        // reads of files appear only for /proc files
        for (i, _) in parent.match_indices("fs::read_to_string(") {
            let around = &parent[i..(i + 90).min(parent.len())];
            assert!(
                around.contains("/proc/"),
                "a read_to_string that is not a /proc file: {around}"
            );
        }
        // and the only write is the marker file
        assert_eq!(parent.matches("fs::write(").count(), 1);
    }

    // ---- constraint 3 and the child's list --------------------------------------------------------------------

    #[test]
    fn s5_call_names_come_from_the_table_and_a_number_without_a_name_stays_a_number() {
        assert_eq!(call_name(39), "getpid");
        assert_eq!(call_name(0), "read");
        assert_eq!(call_name(9999), "call-number-9999");
    }

    #[test]
    fn s5_the_channel_is_a_pipe_so_the_list_has_write_and_no_socket_calls() {
        let l = allow_list();
        assert!(l.iter().any(|n| n == "write") && l.iter().any(|n| n == "read"));
        assert!(!l.iter().any(|n| n == "sendto" || n == "recvfrom"));
        assert!(
            !l.iter()
                .any(|n| n.contains("sock") || n == "connect" || n == "bind")
        );
        // every name is known to the table that builds the filter
        assert!(l.iter().all(|n| syscall_nr(n).is_some()));
    }

    #[test]
    fn s5_the_trap_filter_answers_trap_where_the_s3b_filter_answers_eperm() {
        let nrs = [0u32, 1, 3];
        let trap = seccomp_allow_filter_with(&nrs, 0x0003_0000).unwrap();
        let eperm = seccomp_allow_filter(&nrs).unwrap();
        assert_eq!(trap.len(), eperm.len());
        let ret = |p: &[libc::sock_filter]| {
            p.iter()
                .filter(|i| i.code == 0x06)
                .map(|i| i.k)
                .collect::<Vec<_>>()
        };
        // the call-off-the-list return is the trap in one and the EPERM in the other; the allow return is the same
        assert!(ret(&trap).contains(&0x0003_0000));
        assert!(!ret(&eperm).contains(&0x0003_0000));
        assert_eq!(
            trap.iter().filter(|i| i.code == 0x15).count(),
            eperm.iter().filter(|i| i.code == 0x15).count()
        );
    }

    // ---- end-to-end: the real program on synthetic documents (needs the built example and libpdfium) ---------------

    struct E2e {
        exe: PathBuf,
    }

    fn e2e() -> Option<E2e> {
        let required = std::env::var_os("PTV_REQUIRE_S5_E2E").is_some_and(|v| v == "1");
        let exe = std::env::current_exe()
            .ok()?
            .parent()?
            .join("sandbox_probe");
        let lib = lib_dir();
        if exe.is_file() && lib.join("libpdfium.so").is_file() {
            return Some(E2e { exe });
        }
        assert!(
            !required,
            "PTV_REQUIRE_S5_E2E=1 but the example binary or libpdfium.so is missing"
        );
        eprintln!("s5 end-to-end test skipped: the example binary or libpdfium.so is missing");
        None
    }

    impl E2e {
        fn command(&self, world: &Path, docs: &Path, extra: &[&str]) -> Command {
            let mut c = Command::new(&self.exe);
            c.args(["--pdfium-probe", "--world"])
                .arg(world)
                .args(["--s5", "--docs"])
                .arg(docs)
                .args(extra);
            c
        }
        /// (exit code, standard output, standard error)
        fn run_split(&self, docs: &Path, extra: &[&str]) -> (i32, String, String) {
            let world = docs.with_file_name(format!("world-{}", mono_ns()));
            let out = self.command(&world, docs, extra).output().unwrap();
            let _ = fs::remove_dir_all(&world);
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        }
        /// (exit code, standard output followed by standard error)
        fn run(&self, docs: &Path, extra: &[&str]) -> (i32, String) {
            let (code, mut text, err) = self.run_split(docs, extra);
            text.push_str(&err);
            (code, text)
        }
    }

    const LAST_LINE: &str = "this list holds the calls seen on these documents; it is not a proof that no other call exists";

    #[test]
    fn s5_e2e_marker_in_text_file_name_font_and_metadata_never_reaches_the_output() {
        let Some(e) = e2e() else { return };
        // the control of the control: the marker really is in the document's text, font name and metadata
        let doc = marker_pdf("PTVS5MARKER", 0);
        let text = String::from_utf8_lossy(&doc);
        assert!(
            text.contains("hello PTVS5MARKER here")
                && text.contains("/PTVS5MARKERFont")
                && text.contains("(PTVS5MARKERTitle)")
        );
        let outer = Dir::new("marker");
        let docs = outer.path().join("FOLDERPTVS5MARKER");
        fs::create_dir(&docs).unwrap();
        fs::write(
            docs.join("namePTVS5MARKER.pdf"),
            marker_pdf("PTVS5MARKER", 0),
        )
        .unwrap();
        let (code, out, err) = e.run_split(&docs, &[]);
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains("d1 size_bytes="),
            "the test must not pass on an empty run:\n{out}"
        );
        // standard error holds the progress lines and nothing else (B2): fixed words and numbers
        assert_eq!(
            err, "measuring document 1 of 1\ndone\n",
            "standard error: {err}"
        );
        assert!(out.trim_end().ends_with(LAST_LINE));
        let out = format!("{out}{err}"); // the marker checks below cover both streams
        assert!(
            out.contains("search query_length=1") && out.contains("hits="),
            "{out}"
        );
        let low = out.to_lowercase();
        for needle in [
            "ptvs5",
            "marker",
            "foldername",
            "helvet",
            "title",
            "author",
            docs.to_str().unwrap(),
            "xref",
            "%pdf",
        ] {
            assert!(
                !low.contains(&needle.to_lowercase()),
                "the output holds `{needle}`:\n{out}"
            );
        }
        assert!(!low.contains("complete"));
    }

    #[test]
    fn s5_e2e_progress_goes_to_standard_error_only_as_numbers_and_fixed_words() {
        let Some(e) = e2e() else { return };
        let d = Dir::new("progress");
        fs::write(d.path().join("a-first.pdf"), marker_pdf("M", 0)).unwrap();
        fs::write(d.path().join("b-note.txt"), "text").unwrap();
        fs::write(d.path().join("c-last.pdf"), marker_pdf("M", 0)).unwrap();
        let (code, out, err) = e.run_split(d.path(), &[]);
        assert_eq!(code, 0, "{out}");
        assert_eq!(
            err,
            "measuring document 1 of 3\nmeasuring document 2 of 3\nmeasuring document 3 of 3\ndone\n"
        );
        assert!(
            !out.contains("measuring document") && !out.lines().any(|l| l == "done"),
            "{out}"
        );
    }

    #[test]
    fn s5_e2e_a_call_off_the_list_is_seen_by_the_trap_and_named() {
        let Some(e) = e2e() else { return };
        let d = Dir::new("trap");
        fs::write(d.path().join("a.pdf"), marker_pdf("M", 0)).unwrap();
        let (code, out) = e.run(d.path(), &["--s5-test-hooks"]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("d1 refused_calls getpid"), "{out}");
        assert!(
            out.contains("refused_call getpid documents_that_saw_it=1"),
            "{out}"
        );
        // and without the hook the same document refuses nothing
        let (_, plain) = e.run(d.path(), &[]);
        assert!(
            plain.contains("d1 refused_calls none") && plain.contains("refused_calls none"),
            "{plain}"
        );
    }

    #[test]
    fn s5_e2e_non_pdf_empty_encrypted_and_outside_links_are_skipped_with_fixed_words() {
        let Some(e) = e2e() else { return };
        let outside = Dir::new("outside");
        fs::write(outside.path().join("outside.pdf"), marker_pdf("OUT", 0)).unwrap();
        let d = Dir::new("skips");
        fs::write(d.path().join("1-good.pdf"), marker_pdf("M", 0)).unwrap();
        fs::write(d.path().join("2-note.txt"), "just text, not a document").unwrap();
        fs::write(d.path().join("3-empty.bin"), b"").unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/password-protected.pdf"),
            d.path().join("4-secret.pdf"),
        )
        .unwrap();
        symlink(
            outside.path().join("outside.pdf"),
            d.path().join("5-link.pdf"),
        )
        .unwrap();
        symlink(outside.path(), d.path().join("6-linkdir")).unwrap();
        let (code, out) = e.run(d.path(), &[]);
        assert_eq!(code, 0, "{out}");
        for line in [
            "d2 skipped not-a-pdf",
            "d3 skipped empty",
            "d4 skipped needs-password",
            "symlinks_skipped=2",
            "documents_measured=1",
        ] {
            assert!(out.contains(line), "missing `{line}`:\n{out}");
        }
        assert!(
            !out.contains("d5 ") && !out.contains("d6 "),
            "a symlink was examined:\n{out}"
        );
    }

    #[test]
    fn s5_e2e_the_run_stops_at_the_document_cap() {
        let Some(e) = e2e() else { return };
        let d = Dir::new("docs-cap");
        for i in 0..4 {
            fs::write(d.path().join(format!("{i}.pdf")), marker_pdf("M", 0)).unwrap();
        }
        let (code, out) = e.run(d.path(), &["--s5-max-docs", "2"]);
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains("document cap reached: 2 documents measured"),
            "{out}"
        );
        assert!(
            out.contains("documents_measured=2 documents_cap=2"),
            "{out}"
        );
        assert!(!out.contains("d3 size_bytes"), "{out}");
    }

    #[test]
    fn s5_e2e_the_parent_has_read_nothing_when_it_hands_the_document_over_and_keeps_no_descriptor()
    {
        let Some(e) = e2e() else { return };
        let d = Dir::new("bigdoc");
        let bytes = marker_pdf("M", 8_000_000);
        assert!(bytes.len() > 8_000_000);
        fs::write(d.path().join("big.pdf"), &bytes).unwrap();
        let (code, out) = e.run(d.path(), &["--s5-test-check-descriptor"]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("d1 size_bytes=8"), "{out}");
        // two children (the restricted one and the control) were started: the line is there twice, each time at
        // offset 0 and with no descriptor of the parent on the document afterwards
        let lines: Vec<&str> = out.lines().filter(|l| l.starts_with("check ")).collect();
        assert_eq!(lines.len(), 2, "{out}");
        for l in lines {
            assert_eq!(
                l,
                "check parent_document_offset_at_handover=0 parent_descriptors_on_the_document_after_handover=0"
            );
        }
    }

    /// The steps between `fork` and `exec` of a TEST child that gets a seccomp filter with a KILL action (B1 of the
    /// follow-up: such a filter that fires leaves a crash dump on the machine): first the dump switch (core limit 0 and
    /// "not dumpable"), then both are read back, and only then `install` runs. No allocation, no formatted text.
    /// The core limit is inherited through `exec`; the "dumpable" flag is not (the example binary sets its own).
    fn kill_filter_in_child(install: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let z = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: plain calls on this process
        unsafe {
            if libc::setrlimit(libc::RLIMIT_CORE, &z) != 0
                || libc::prctl(
                    libc::PR_SET_DUMPABLE,
                    0 as c_long,
                    0 as c_long,
                    0 as c_long,
                    0 as c_long,
                ) != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        dump_switch_is_on()?;
        install()
    }

    /// Reads the switch back: core limit 0 and "not dumpable"; an error if either is not so.
    fn dump_switch_is_on() -> io::Result<()> {
        let mut got = libc::rlimit {
            rlim_cur: 1,
            rlim_max: 1,
        };
        // SAFETY: plain calls on this process
        let (r, dumpable) = unsafe {
            (
                libc::getrlimit(libc::RLIMIT_CORE, &mut got),
                libc::prctl(
                    libc::PR_GET_DUMPABLE,
                    0 as c_long,
                    0 as c_long,
                    0 as c_long,
                    0 as c_long,
                ),
            )
        };
        if r != 0 || got.rlim_cur != 0 || dumpable != 0 {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        Ok(())
    }

    /// The one filter of the tests that has a KILL action: it kills the process on any call that creates, binds,
    /// listens on, accepts on or connects a socket (the children inherit it). Only ever through `kill_filter_in_child`.
    fn install_kill_on_socket_filter() -> io::Result<()> {
        let ins = |code: u16, jt: u8, jf: u8, k: u32| libc::sock_filter { code, jt, jf, k };
        let denied = [41u32, 42, 43, 49, 50, 53, 288]; // socket connect accept bind listen socketpair accept4
        let mut p = vec![
            ins(0x20, 0, 0, 4),
            ins(0x15, 1, 0, 0xC000_003E),
            ins(0x06, 0, 0, 0x7fff_0000),
            ins(0x20, 0, 0, 0),
        ];
        for (i, nr) in denied.iter().enumerate() {
            p.push(ins(0x15, (denied.len() - i) as u8, 0, *nr));
        }
        p.push(ins(0x06, 0, 0, 0x7fff_0000)); // allow
        p.push(ins(0x06, 0, 0, 0x8000_0000)); // kill the process
        let fprog = libc::sock_fprog {
            len: p.len() as u16,
            filter: p.as_mut_ptr(),
        };
        // SAFETY: prctl and seccomp with a program that outlives the call
        unsafe {
            if libc::prctl(
                libc::PR_SET_NO_NEW_PRIVS,
                1 as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            ) != 0
                || libc::syscall(
                    libc::SYS_seccomp,
                    1 as c_long,
                    0 as c_long,
                    &fprog as *const libc::sock_fprog,
                ) != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    #[test]
    fn s5_a_test_child_with_a_kill_filter_has_the_dump_switch_on_before_the_filter_is_installed() {
        // the "installation" step here only OBSERVES: it fails the spawn unless the switch is on when it runs
        let mut ok = Command::new("/bin/sh");
        ok.args(["-c", "ulimit -c"]);
        // SAFETY: only async-signal-safe calls run between fork and exec
        unsafe {
            ok.pre_exec(|| kill_filter_in_child(dump_switch_is_on));
        }
        let out = ok.output().expect(
            "the child could not start: the switch was not on before the installation step",
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "0",
            "the core limit must reach the exec'd program"
        );

        // control: the same observation WITHOUT the steps of the helper fails, when this process is dumpable
        // SAFETY: plain call
        let dumpable_here = unsafe {
            libc::prctl(
                libc::PR_GET_DUMPABLE,
                0 as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            )
        } == 1;
        if dumpable_here {
            let mut bad = Command::new("/bin/true");
            // SAFETY: only async-signal-safe calls run between fork and exec
            unsafe {
                bad.pre_exec(dump_switch_is_on);
            }
            assert!(
                bad.output().is_err(),
                "the control passed: the observation cannot tell"
            );
        }
    }

    #[test]
    fn s5_the_kill_action_is_written_once_in_the_tests_and_only_installed_behind_the_dump_switch() {
        // every source of the probe (not the macOS and Windows ones) is scanned for a seccomp KILL return; the words
        // are assembled so that this test does not find itself
        let kill_literal = concat!("0x8000", "_0000");
        let names = [
            concat!("RET_", "KILL"),
            concat!("KILL_", "PROCESS"),
            concat!("KILL_", "THREAD"),
        ];
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/sandbox_probe");
        let mut hits: Vec<(String, usize)> = Vec::new();
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                if !name.ends_with(".rs") || name.contains("macos") || name.contains("windows") {
                    continue;
                }
                let text = fs::read_to_string(&p).unwrap();
                let n = text.matches(kill_literal).count()
                    + names
                        .iter()
                        .map(|w| text.matches(*w).count())
                        .sum::<usize>();
                if n > 0 {
                    hits.push((name, n));
                }
            }
        }
        assert_eq!(
            hits,
            vec![("s5.rs".to_string(), 1)],
            "a seccomp KILL return exists outside the one test helper"
        );
        // and that helper is installed only through the function that sets the switch first
        let src = include_str!("s5.rs");
        let direct = concat!("install_kill_on_socket_filter", "()");
        assert_eq!(
            src.matches(direct).count(),
            1,
            "the kill filter is installed other than through kill_filter_in_child"
        );
        let via = concat!("kill_filter_in_child(install_kill_on_socket_filter", ")");
        assert_eq!(src.matches(via).count(), 1);
    }

    #[test]
    fn s5_e2e_the_program_creates_no_socket_at_all() {
        let Some(e) = e2e() else { return };
        let d = Dir::new("nosock");
        fs::write(d.path().join("a.pdf"), marker_pdf("M", 0)).unwrap();
        let world = d.path().with_file_name(format!("world-{}", mono_ns()));
        let mut c = e.command(&world, d.path(), &[]);
        // SAFETY: only async-signal-safe calls run between fork and exec (setrlimit, prctl, seccomp)
        unsafe {
            c.pre_exec(|| kill_filter_in_child(install_kill_on_socket_filter));
        }
        let out = c.output().unwrap();
        let _ = fs::remove_dir_all(&world);
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{text}");
        assert!(
            text.contains("documents_measured=1") && text.contains("tiles equal=3 differs=0"),
            "{text}"
        );
    }

    #[test]
    fn s5_e2e_a_child_without_the_dump_switch_stops_the_run() {
        let Some(e) = e2e() else { return };
        let d = Dir::new("gate");
        fs::write(d.path().join("a.pdf"), marker_pdf("M", 0)).unwrap();
        let (code, out) = e.run(d.path(), &["--s5-test-child-no-dump-switch"]);
        assert_eq!(code, 86, "{out}");
        assert!(
            out.contains("REFUSED by the crash gate") && !out.contains("d1 size_bytes"),
            "{out}"
        );
        // and in the normal run every child says its switch is on (the run measures)
        let (code, out) = e.run(d.path(), &[]);
        assert_eq!(code, 0, "{out}");
    }
}
