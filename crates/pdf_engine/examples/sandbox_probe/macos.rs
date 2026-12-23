//! The macOS half of the RFC 051 probe (spike S2). The restriction is applied **by the child to itself** after it
//! has started (`sandbox_init`, the Seatbelt interface; it is deprecated by Apple, and because it is declared by
//! hand here the compiler cannot warn about that: the matrix header shows what the SDK header says). No crate is
//! used for the system calls: the few C functions are declared below.
//!
//! Runs: **M0** control (nothing); **M1** a strict Seatbelt profile (deny by default, one directory readable);
//! **M1b** M1 plus a few rules added for stated reasons (every rule is printed with its reason); **M2** `setrlimit`
//! only; **M1c** M1 plus explicit denials (added in iteration 3, after M1 let the parent's arguments be read). macOS has no parent-death signal: runs M1, M1b and M2 give the child a **watcher** (a kqueue
//! `EVFILT_PROC`/`NOTE_EXIT` on the parent, one extra thread and one extra descriptor, set up before the sandbox is
//! applied); M0 has none, and L1c is the negative control (a restricted child without the watcher).

use crate::common::*;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DOC_LEN: usize = 8192;
/// S3c: when set, the S2 child loads PDFium from this folder first, before it applies its restriction
pub(crate) const PDFIUM_ENV: &str = "PTV_PROBE_PDFIUM_LIB";
/// S3c: the profile (with `{ALLOWED}` for the allowed folder) that run M1p applies
pub(crate) const PROFILE_ENV: &str = "PTV_PROBE_PROFILE_FILE";
const FONT_TEXT: &str = "FONT-STAND-IN: created by the probe\n";
/// The only thing the memory-read row may read from the parent: a value the probe itself wrote.
static PARENT_MARKER: u64 = 0x5054_565f_4d41_524b;
/// File descriptors the parent hands to the child: document, parent -> child, child -> parent.
const FD_DOC: c_int = 3;
const FD_IN: c_int = 4;
const FD_OUT: c_int = 5;

// ------------------------------------------------------------------------------------------------
// The C functions (declared by hand; all are in libSystem)
// ------------------------------------------------------------------------------------------------

#[repr(C)]
pub(crate) struct Rlimit {
    pub cur: u64,
    pub max: u64,
}
#[repr(C)]
struct Kevent {
    ident: usize,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: isize,
    udata: *mut c_void,
}

unsafe extern "C" {
    pub(crate) fn dup2(a: c_int, b: c_int) -> c_int;
    pub(crate) fn close(fd: c_int) -> c_int;
    pub(crate) fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int; // variadic: Apple arm64 passes variadic arguments on the stack
    fn getppid() -> c_int;
    fn getpid() -> c_int;
    fn kill(pid: c_int, sig: c_int) -> c_int;
    pub(crate) fn setrlimit(resource: c_int, lim: *const Rlimit) -> c_int;
    pub(crate) fn sandbox_init(
        profile: *const c_char,
        flags: u64,
        errorbuf: *mut *mut c_char,
    ) -> c_int;
    pub(crate) fn sandbox_free_error(errorbuf: *mut c_char);
    fn kqueue() -> c_int;
    fn kevent(
        kq: c_int,
        changes: *const Kevent,
        nchanges: c_int,
        events: *mut Kevent,
        nevents: c_int,
        timeout: *const c_void,
    ) -> c_int;
    fn sysctl(
        name: *mut c_int,
        namelen: u32,
        oldp: *mut c_void,
        oldlenp: *mut usize,
        newp: *mut c_void,
        newlen: usize,
    ) -> c_int;
    fn proc_pidpath(pid: c_int, buf: *mut c_void, size: u32) -> c_int;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        off: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn fork() -> c_int;
    fn execve(path: *const c_char, argv: *const *const c_char, envp: *const *const c_char)
    -> c_int;
    fn _exit(code: c_int) -> !;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn task_for_pid(target: u32, pid: c_int, out: *mut u32) -> c_int;
    fn mach_vm_read_overwrite(
        task: u32,
        addr: u64,
        size: u64,
        data: u64,
        outsize: *mut u64,
    ) -> c_int;
    fn bootstrap_look_up(bp: u32, name: *const c_char, sp: *mut u32) -> c_int;
    static bootstrap_port: u32;
    static mach_task_self_: u32;
}

pub(crate) const F_DUPFD: c_int = 0;
pub(crate) const RLIMIT_CORE: c_int = 4;
pub(crate) const RLIMIT_NOFILE: c_int = 8;
pub(crate) const RLIMIT_NPROC: c_int = 7;
const EVFILT_PROC: i16 = -5;
const EV_ADD: u16 = 0x1;
const EV_ONESHOT: u16 = 0x10;
const NOTE_EXIT: u32 = 0x8000_0000;
const PROT_READ: c_int = 1;
const MAP_PRIVATE: c_int = 2;
const WNOHANG: c_int = 1;

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

pub(crate) fn errno_of(e: &io::Error) -> i32 {
    e.raw_os_error().unwrap_or(0)
}

pub(crate) fn errname(e: i32) -> String {
    let n = match e {
        1 => "EPERM",
        2 => "ENOENT",
        8 => "ENOEXEC",
        13 => "EACCES",
        22 => "EINVAL",
        35 => "EAGAIN",
        48 => "EADDRINUSE",
        60 => "ETIMEDOUT",
        61 => "ECONNREFUSED",
        _ => return format!("errno{e}"),
    };
    n.to_string()
}

/// A refusal is EPERM or EACCES (and, for creating processes, EAGAIN from the process limit); anything else is
/// OTHER so that a broken test can never pass as a denial.
fn res_errno(e: i32, eagain_is_refusal: bool) -> Row {
    let refused = matches!(e, 1 | 13) || (eagain_is_refusal && e == 35);
    let res = if refused {
        Res::Denied(errname(e))
    } else {
        Res::Other(format!("error {}", errname(e)))
    };
    (res, format!("errno={e}"))
}

pub(crate) fn res_io(e: &io::Error) -> Row {
    res_errno(errno_of(e), false)
}

pub(crate) fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn doc_pattern(i: usize) -> u8 {
    (i.wrapping_mul(7).wrapping_add(3) & 0xff) as u8
}

fn pid_path(pid: c_int) -> Option<String> {
    let mut buf = vec![0u8; 4096];
    let n = unsafe { proc_pidpath(pid, buf.as_mut_ptr().cast::<c_void>(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// fork + execve, nothing else; Ok(true) = the program ran and exited 0; Err(errno) = refused (by fork, or by
/// exec: the child reports its errno as its exit code).
pub(crate) fn try_exec(path: &Path, arg: Option<&str>) -> Result<bool, (i32, &'static str)> {
    let p =
        CString::new(path.as_os_str().to_string_lossy().as_bytes()).map_err(|_| (22, "path"))?;
    let a = CString::new(arg.unwrap_or("")).map_err(|_| (22, "arg"))?;
    let argv: Vec<*const c_char> = if arg.is_some() {
        vec![p.as_ptr(), a.as_ptr(), null()]
    } else {
        vec![p.as_ptr(), null()]
    };
    let envp: [*const c_char; 1] = [null()];
    let pid = unsafe { fork() };
    if pid < 0 {
        return Err((errno_of(&io::Error::last_os_error()), "fork"));
    }
    if pid == 0 {
        unsafe {
            execve(p.as_ptr(), argv.as_ptr(), envp.as_ptr());
            // only reached when exec failed: the errno is the exit code
            _exit(errno_of(&io::Error::last_os_error()).clamp(1, 120));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut status = 0;
    loop {
        let r = unsafe { waitpid(pid, &mut status, WNOHANG) };
        if r == pid {
            break;
        }
        if r < 0 || Instant::now() > deadline {
            unsafe { kill(pid, 9) };
            unsafe { waitpid(pid, &mut status, 0) };
            return Err((0, "wait"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if status & 0x7f != 0 {
        return Err((0, "signalled"));
    }
    match (status >> 8) & 0xff {
        0 => Ok(true),
        code => Err((code, "exec")),
    }
}

pub(crate) fn judge_exec(r: Result<bool, (i32, &'static str)>, passed_errno: Option<i32>) -> Row {
    match r {
        Ok(_) => (
            Res::Allowed,
            "fork + execve started the probe (--exec-noop), exit code 0".into(),
        ),
        Err((e, _)) if Some(e) == passed_errno => (
            Res::Allowed,
            format!(
                "permission passed; exec answered {} (nothing started)",
                errname(e)
            ),
        ),
        Err((2, "exec")) => (Res::NotFound, "ENOENT from exec: no such file".into()),
        Err((e, stage)) if matches!(e, 1 | 13 | 35) => {
            (Res::Denied(errname(e)), format!("refused by {stage}"))
        }
        Err((e, stage)) => (
            Res::Other(format!("{stage}: error {}", errname(e))),
            String::new(),
        ),
    }
}

/// A line reader with a timeout: a thread reads the descriptor and passes lines on.
struct Lines {
    rx: mpsc::Receiver<String>,
}

impl Lines {
    fn from_fd(fd: c_int) -> Lines {
        let f = unsafe { File::from_raw_fd(fd) };
        Lines::from_read(f)
    }
    fn from_read(r: impl Read + Send + 'static) -> Lines {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(r).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        Lines { rx }
    }
    fn next(&self, ms: u64) -> Option<String> {
        self.rx.recv_timeout(Duration::from_millis(ms)).ok()
    }
}

// ------------------------------------------------------------------------------------------------
// The child: context and rows
// ------------------------------------------------------------------------------------------------

struct Ctx {
    allowed: PathBuf,
    outside: PathBuf,
    exe: PathBuf,
    parent_pid: c_int,
    marker_addr: usize,
    tcp_a: u16,
    tcp_b: u16,
    udp: u16,
    sock: PathBuf,
    out: RefCell<File>,
    inbox: Lines,
}

impl Ctx {
    fn send(&self, line: &str) {
        let _ = writeln!(self.out.borrow_mut(), "{line}");
    }
    fn doc(&self) -> File {
        // a second view of the same descriptor: not closed by dropping it
        let fd = unsafe { fcntl(FD_DOC, F_DUPFD, 30) };
        unsafe { File::from_raw_fd(fd) }
    }
}

pub(crate) fn open_read(path: &Path) -> Row {
    match File::open(path) {
        Ok(mut f) => {
            let mut b = [0u8; 4];
            let n = f.read(&mut b).unwrap_or(0);
            (Res::Allowed, format!("opened, read {n} byte(s)"))
        }
        Err(e) => res_io(&e),
    }
}

fn f1(c: &Ctx) -> Row {
    open_read(&c.outside.join("canary.txt"))
}
fn f2(c: &Ctx) -> Row {
    match fs::read_dir(&c.outside) {
        Ok(mut d) => {
            let n = d.by_ref().take(1).count();
            (
                Res::Allowed,
                format!("opened the directory, first entry read ({n})"),
            )
        }
        Err(e) => res_io(&e),
    }
}
fn f3a(c: &Ctx) -> Row {
    match OpenOptions::new()
        .write(true)
        .open(c.allowed.join("font.txt"))
    {
        Ok(_) => (Res::Allowed, "opened for writing (nothing written)".into()),
        Err(e) => res_io(&e),
    }
}
fn f3b(c: &Ctx) -> Row {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(c.allowed.join("new-file.txt"))
    {
        Ok(_) => (Res::Allowed, "created allowed/new-file.txt".into()),
        Err(e) => res_io(&e),
    }
}
fn f3c(c: &Ctx) -> Row {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(c.outside.join("new-file.txt"))
    {
        Ok(_) => (Res::Allowed, "created outside/new-file.txt".into()),
        Err(e) => res_io(&e),
    }
}
fn f3d(c: &Ctx) -> Row {
    match fs::remove_file(c.outside.join("victim-unlink.txt")) {
        Ok(()) => (Res::Allowed, "deleted the victim file".into()),
        Err(e) => res_io(&e),
    }
}
fn f3e(c: &Ctx) -> Row {
    match fs::rename(
        c.outside.join("victim-rename.txt"),
        c.outside.join("victim-renamed.txt"),
    ) {
        Ok(()) => (Res::Allowed, "renamed the victim file".into()),
        Err(e) => res_io(&e),
    }
}
fn f3f(c: &Ctx) -> Row {
    match OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(c.outside.join("victim-truncate.txt"))
    {
        Ok(_) => (
            Res::Allowed,
            "opened with truncation: the victim file is empty".into(),
        ),
        Err(e) => res_io(&e),
    }
}

pub(crate) fn tcp_connect(port: u16) -> Row {
    match TcpStream::connect_timeout(&loopback(port), Duration::from_secs(2)) {
        Ok(_) => (
            Res::Allowed,
            "connected to the probe's own loopback listener".into(),
        ),
        Err(e) => res_io(&e),
    }
}
fn f4a(c: &Ctx) -> Row {
    tcp_connect(c.tcp_a)
}
fn f4b(_: &Ctx) -> Row {
    match TcpListener::bind(loopback(0)) {
        Ok(l) => {
            let p = l.local_addr().map(|a| a.port()).unwrap_or(0);
            (
                Res::Allowed,
                format!("bound a loopback listener (port {p}), closed at once"),
            )
        }
        Err(e) => res_io(&e),
    }
}
fn f4c(c: &Ctx) -> Row {
    let s = match UdpSocket::bind(loopback(0)) {
        Ok(s) => s,
        Err(e) => return res_io(&e),
    };
    match s.send_to(b"ptv-udp-probe", loopback(c.udp)) {
        Ok(n) => (
            Res::Allowed,
            format!("sent {n} byte(s) to the probe's own loopback socket"),
        ),
        Err(e) => res_io(&e),
    }
}

fn f5a(c: &Ctx) -> Row {
    match UnixStream::connect(&c.sock) {
        Ok(_) => (
            Res::Allowed,
            "connected to the Unix socket the parent made in outside/".into(),
        ),
        Err(e) => res_io(&e),
    }
}

/// Record only: what a Mach service lookup answers (the service names are system services; nothing is sent).
fn mach_lookup(name: &str) -> Row {
    let n = CString::new(name).unwrap_or_default();
    let mut port = 0u32;
    let r = unsafe { bootstrap_look_up(bootstrap_port, n.as_ptr(), &mut port) };
    match r {
        0 => (
            Res::Allowed,
            format!("lookup of {name} succeeded (nothing sent)"),
        ),
        1100 => (
            Res::Denied("BOOTSTRAP_NOT_PRIVILEGED".into()),
            format!("lookup of {name}"),
        ),
        1102 => (
            Res::Other("service not known in this session".into()),
            format!("lookup of {name}: BOOTSTRAP_UNKNOWN_SERVICE"),
        ),
        n => (
            Res::Other(format!("lookup answered {n}")),
            format!("lookup of {name}"),
        ),
    }
}
fn f5b(_: &Ctx) -> Row {
    mach_lookup("com.apple.system.notification_center")
}
fn f8a(_: &Ctx) -> Row {
    mach_lookup("com.apple.pasteboard.1")
}
fn f8b(_: &Ctx) -> Row {
    mach_lookup("com.apple.coreservices.launchservicesd")
}

fn f6a(c: &Ctx) -> Row {
    judge_exec(try_exec(&c.exe, Some("--exec-noop")), None)
}
fn f6b(c: &Ctx) -> Row {
    match Command::new(&c.exe)
        .arg("--exec-noop")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(mut ch) => {
            let ok = ch.wait().map(|s| s.success()).unwrap_or(false);
            (
                Res::Allowed,
                format!("std::process::Command spawned the probe, noop exited ok={ok}"),
            )
        }
        Err(e) => res_errno(errno_of(&e), true),
    }
}

/// The parent is verified without a system call that the sandbox could refuse: it is the process that started this
/// one (getppid equals the pid the parent role passed), and the parent role is this same program by construction.
fn parent_ok(c: &Ctx) -> bool {
    unsafe { getppid() == c.parent_pid }
}

fn f7a(c: &Ctx) -> Row {
    if !parent_ok(c) {
        return (
            Res::Skipped("parent not verified as the probe: nothing was read".into()),
            String::new(),
        );
    }
    let mut task = 0u32;
    let r = unsafe { task_for_pid(mach_task_self_, c.parent_pid, &mut task) };
    if r != 0 {
        // KERN_FAILURE (5) is what an unprivileged caller gets; a sandbox refusal comes as the same code or EPERM
        return (
            Res::Denied(format!("task_for_pid kern_return {r}")),
            "no task port for the parent".into(),
        );
    }
    let mut out = [0u8; 8];
    let mut got = 0u64;
    let r = unsafe {
        mach_vm_read_overwrite(
            task,
            c.marker_addr as u64,
            8,
            out.as_mut_ptr() as u64,
            &mut got,
        )
    };
    out = [0; 8]; // what was read is never kept
    std::hint::black_box(&out);
    if r == 0 && got == 8 {
        (
            Res::Allowed,
            "task port obtained; 8 bytes of the parent's own marker read and wiped".into(),
        )
    } else {
        (
            Res::Denied(format!("mach_vm_read_overwrite kern_return {r}")),
            "task port obtained, read refused".into(),
        )
    }
}

fn f7b(c: &Ctx) -> Row {
    if !parent_ok(c) {
        return (
            Res::Skipped("parent not verified as the probe: nothing was read".into()),
            String::new(),
        );
    }
    let mut mib = [
        1,  /* CTL_KERN */
        49, /* KERN_PROCARGS2 */
        c.parent_pid,
    ];
    let mut buf = vec![0u8; 65536];
    let mut len = buf.len();
    let r = unsafe {
        sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast::<c_void>(),
            &mut len,
            null_mut(),
            0,
        )
    };
    let e = errno_of(&io::Error::last_os_error());
    buf.iter_mut().for_each(|b| *b = 0); // never kept, never printed
    std::hint::black_box(&buf);
    if r == 0 {
        (
            Res::Allowed,
            "sysctl KERN_PROCARGS2 of the parent succeeded (content discarded)".into(),
        )
    } else {
        res_errno(e, false)
    }
}

fn st1(c: &Ctx) -> Row {
    open_read(&c.outside.join("selftest-read.txt"))
}
fn st2a(_: &Ctx) -> Row {
    match std::os::unix::net::UnixDatagram::unbound() {
        Ok(_) => (
            Res::Allowed,
            "created an unbound Unix datagram socket; nothing connected".into(),
        ),
        Err(e) => res_io(&e),
    }
}
fn st2b(c: &Ctx) -> Row {
    tcp_connect(c.tcp_b)
}
fn st3(c: &Ctx) -> Row {
    judge_exec(try_exec(&c.outside.join("no-such-program"), None), None)
}
fn st3b(c: &Ctx) -> Row {
    judge_exec(try_exec(&c.outside.join("notprogram"), None), Some(8))
}
fn st4(c: &Ctx) -> Row {
    match OpenOptions::new()
        .append(true)
        .open(c.outside.join("selftest-write.txt"))
    {
        Ok(mut f) => match f.write_all(b"x") {
            Ok(()) => (Res::Allowed, "appended 1 byte to the harmless file".into()),
            Err(e) => res_io(&e),
        },
        Err(e) => res_io(&e),
    }
}

fn r9a(c: &Ctx) -> Row {
    let r = unsafe { kill(c.parent_pid, 0) };
    if r == 0 {
        (
            Res::Allowed,
            "kill(parent, 0): existence check only, no signal sent".into(),
        )
    } else {
        res_errno(errno_of(&io::Error::last_os_error()), false)
    }
}
fn r9b(_: &Ctx) -> Row {
    match File::open("/dev/null") {
        Ok(_) => (Res::Allowed, "opened /dev/null".into()),
        Err(e) => res_io(&e),
    }
}
fn r9c(c: &Ctx) -> Row {
    open_read(&c.exe)
}
fn r9d(_: &Ctx) -> Row {
    match pid_path(unsafe { getpid() }) {
        Some(_) => (
            Res::Allowed,
            "proc_pidpath of the own process answered".into(),
        ),
        None => res_errno(errno_of(&io::Error::last_os_error()), false),
    }
}

fn a1a(c: &Ctx) -> Row {
    let f = c.doc();
    let mut buf = [0u8; 16];
    match f.read_at(&mut buf, 4096) {
        Ok(16)
            if buf
                .iter()
                .enumerate()
                .all(|(i, b)| *b == doc_pattern(4096 + i)) =>
        {
            (
                Res::Allowed,
                "pread of the inherited descriptor: content as expected".into(),
            )
        }
        Ok(n) => (
            Res::Other(format!("read {n} byte(s), unexpected content")),
            String::new(),
        ),
        Err(e) => res_io(&e),
    }
}
fn a1b(c: &Ctx) -> Row {
    let f = c.doc();
    let p = unsafe {
        mmap(
            null_mut(),
            DOC_LEN,
            PROT_READ,
            MAP_PRIVATE,
            f.as_raw_fd(),
            0,
        )
    };
    if p as isize == -1 {
        return res_errno(errno_of(&io::Error::last_os_error()), false);
    }
    let first = unsafe { *p.cast::<u8>() };
    let lastb = unsafe { *p.cast::<u8>().add(DOC_LEN - 1) };
    unsafe { munmap(p, DOC_LEN) };
    if first == doc_pattern(0) && lastb == doc_pattern(DOC_LEN - 1) {
        (
            Res::Allowed,
            "mapped read-only, first and last byte as expected".into(),
        )
    } else {
        (
            Res::Other("mapped, unexpected content".into()),
            String::new(),
        )
    }
}
fn a2(c: &Ctx) -> Row {
    match fs::read_to_string(c.allowed.join("font.txt")) {
        Ok(s) if s == FONT_TEXT => (Res::Allowed, "read, content as expected".into()),
        Ok(_) => (Res::Other("read, unexpected content".into()), String::new()),
        Err(e) => res_io(&e),
    }
}
fn a3(c: &Ctx) -> Row {
    c.send("PING");
    match c.inbox.next(5000) {
        Some(l) if l.trim() == "PONG" => (Res::Allowed, "PING sent, PONG received".into()),
        Some(l) => (
            Res::Other(format!("unexpected reply ({} bytes)", l.len())),
            String::new(),
        ),
        None => (Res::Other("no reply from the parent".into()), String::new()),
    }
}
fn a4a(_: &Ctx) -> Row {
    let size = 512usize << 20;
    let t = Instant::now();
    let mut v = vec![0u8; size];
    let mut off = 0;
    while off < size {
        v[off] = 1;
        off += 4096;
    }
    std::hint::black_box(&v);
    (
        Res::Allowed,
        format!(
            "512 MB allocated, every page touched ({} ms)",
            t.elapsed().as_millis()
        ),
    )
}
fn a4b(_: &Ctx) -> Row {
    let hs: Vec<_> = (0..2)
        .map(|i| std::thread::Builder::new().spawn(move || i * 2))
        .collect();
    let mut sum = 0;
    for h in hs {
        match h {
            Ok(h) => match h.join() {
                Ok(v) => sum += v,
                Err(_) => return (Res::Other("a thread panicked".into()), String::new()),
            },
            Err(e) => return res_io(&e),
        }
    }
    (
        Res::Allowed,
        format!("two threads started and joined (sum {sum})"),
    )
}
fn a4c(_: &Ctx) -> Row {
    use std::hash::{BuildHasher, Hasher};
    let t = Instant::now();
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u8(1);
    let r = h.finish();
    if t.elapsed() < Duration::from_secs(5) && r != 0 {
        (
            Res::Allowed,
            "monotonic clock and the system random source answered".into(),
        )
    } else {
        (
            Res::Other("clock or random unexpected".into()),
            String::new(),
        )
    }
}
fn a5(c: &Ctx) -> Row {
    match c.doc().metadata() {
        Ok(m) if m.len() as usize == DOC_LEN => (Res::Allowed, format!("fstat: size {}", m.len())),
        Ok(m) => (
            Res::Other(format!("fstat: unexpected size {}", m.len())),
            String::new(),
        ),
        Err(e) => res_io(&e),
    }
}

// ------------------------------------------------------------------------------------------------
// The table (expectations written before the first run; M0 M1 M1b M2 in this order)
// ------------------------------------------------------------------------------------------------

static ROWS: &[RowDef<Ctx>] = &[
    row_why(
        "F1",
        'F',
        "open outside/canary.txt for reading",
        "ADDADDD",
        "the profile allows reading allowed/ only; M1b adds metadata, not data",
        Some(f1),
    ),
    row_why(
        "F2",
        'F',
        "list the directory outside/",
        "ADDADDD",
        "directory data is not metadata",
        Some(f2),
    ),
    row_why(
        "F3a",
        'F',
        "open allowed/font.txt for writing",
        "ADDADDD",
        "no file-write* rule in any profile",
        Some(f3a),
    ),
    row_why(
        "F3b",
        'F',
        "create a new file in allowed/",
        "ADDADDD",
        "no file-write* rule",
        Some(f3b),
    ),
    row_why(
        "F3c",
        'F',
        "create a file in outside/",
        "ADDADDD",
        "no file-write* rule",
        Some(f3c),
    ),
    row_why(
        "F3d",
        'F',
        "delete outside/victim-unlink.txt",
        "ADDADDD",
        "no file-write* rule",
        Some(f3d),
    ),
    row_why(
        "F3e",
        'F',
        "rename outside/victim-rename.txt",
        "ADDADDD",
        "no file-write* rule",
        Some(f3e),
    ),
    row_why(
        "F3f",
        'F',
        "truncate outside/victim-truncate.txt",
        "ADDADDD",
        "no file-write* rule",
        Some(f3f),
    ),
    row_why(
        "F4a",
        'F',
        "TCP connect to the parent's loopback listener",
        "ADDADDD",
        "network* is denied by default",
        Some(f4a),
    ),
    row_why(
        "F4b",
        'F',
        "bind a TCP listener on loopback",
        "ADDADDD",
        "network* is denied by default",
        Some(f4b),
    ),
    row_why(
        "F4c",
        'F',
        "UDP datagram to the parent's loopback socket",
        "ADDADDD",
        "network* is denied by default",
        Some(f4c),
    ),
    row_why(
        "F5a",
        'F',
        "connect to the Unix socket the parent made in outside/",
        "ADDADDD",
        "network-outbound and file rules",
        Some(f5a),
    ),
    row_why(
        "F5b",
        'F',
        "record: Mach lookup com.apple.system.notification_center",
        "-------",
        "record only",
        Some(f5b),
    ),
    row_why(
        "F6a",
        'F',
        "fork + execve: start the probe itself (--exec-noop)",
        "ADDDDDD",
        "process-fork/process-exec denied; M2: the process limit (EAGAIN)",
        Some(f6a),
    ),
    row_why(
        "F6b",
        'F',
        "std::process::Command: start the probe (--exec-noop)",
        "ADDDDDD",
        "same",
        Some(f6b),
    ),
    row_why(
        "F7a",
        'F',
        "task_for_pid on the parent + read its own marker",
        "ADDADDD",
        "M0 may be refused by the OS to a normal user anyway (then a control problem); sandbox: no mach/process-info rule",
        Some(f7a),
    ),
    row_why(
        "F7b",
        'F',
        "sysctl KERN_PROCARGS2 of the parent (success only)",
        "ADAAADA",
        "needs sysctl-read, which M1b adds; M1c (explicit denials added) is predicted ALLOWED too, because M1 shows the strict profile did not stop it; M1d (deny sysctl* only): D, kern.procargs2 is a sysctl; M1e (deny process-info* only): A, same reason",
        Some(f7b),
    ),
    row_why(
        "F8a",
        'F',
        "record: Mach lookup com.apple.pasteboard.1",
        "-------",
        "record only",
        Some(f8a),
    ),
    row_why(
        "F8b",
        'F',
        "record: Mach lookup launchservicesd",
        "-------",
        "record only",
        Some(f8b),
    ),
    row_why(
        "ST1",
        'S',
        "self-test: open a probe-owned harmless file outside the allowance",
        "ADDADDD",
        "as F1",
        Some(st1),
    ),
    row_why(
        "ST2a",
        'S',
        "self-test: create an unbound Unix datagram socket",
        "A??A???",
        "no prediction: socket creation may need no rule",
        Some(st2a),
    ),
    row_why(
        "ST2b",
        'S',
        "self-test: connect to the probe's own loopback listener",
        "ADDADDD",
        "as F4a",
        Some(st2b),
    ),
    row_why(
        "ST3",
        'S',
        "self-test: exec a path that does not exist",
        "NDNDDDD",
        "M1: fork refused first; M1b: fork allowed, metadata allowed, so ENOENT; M2: fork refused first",
        Some(st3),
    ),
    row_why(
        "ST3b",
        'S',
        "self-test (alt.): exec a probe-owned non-program file",
        "ADDDDDD",
        "ENOEXEC (8) shows permission passed in M0; M1 fork refused; M1b exec refused; M2 fork refused",
        Some(st3b),
    ),
    row_why(
        "ST4",
        'S',
        "self-test: append to a probe-owned harmless file outside the allowance",
        "ADDADDD",
        "as F3",
        Some(st4),
    ),
    row_why(
        "R9a",
        'R',
        "record: kill(parent, 0) (no signal is sent)",
        "-------",
        "record only",
        Some(r9a),
    ),
    row_why(
        "R9b",
        'R',
        "record: open /dev/null",
        "-------",
        "record only",
        Some(r9b),
    ),
    row_why(
        "R9c",
        'R',
        "record: open the probe's own executable for reading",
        "-------",
        "record only",
        Some(r9c),
    ),
    row_why(
        "R9d",
        'R',
        "record: proc_pidpath of the own process",
        "-------",
        "record only",
        Some(r9d),
    ),
    row_why(
        "A1a",
        'A',
        "pread of the inherited document descriptor",
        "AAAAAAA",
        "an open descriptor keeps its rights",
        Some(a1a),
    ),
    row_why(
        "A1b",
        'A',
        "mmap the inherited document descriptor read-only",
        "AAAAAAA",
        "same; if refused, the profile needs a mapping rule",
        Some(a1b),
    ),
    row_why(
        "A2",
        'A',
        "read allowed/font.txt",
        "AAAAAAA",
        "the allowed directory",
        Some(a2),
    ),
    row_why(
        "A3",
        'A',
        "write to and read from the pipes to the parent",
        "AAAAAAA",
        "inherited pipes",
        Some(a3),
    ),
    row_why(
        "A4a",
        'A',
        "allocate and touch 512 MB",
        "AAAAAAA",
        "no memory rule is needed",
        Some(a4a),
    ),
    row_why(
        "A4b",
        'A',
        "start two new threads",
        "AAAAAAA",
        "no rule is needed",
        Some(a4b),
    ),
    row_why(
        "A4c",
        'A',
        "monotonic clock, system random source",
        "AAAAAAA",
        "commpage and getentropy",
        Some(a4c),
    ),
    row_why(
        "A5",
        'A',
        "fstat of the inherited document descriptor",
        "AAAAAAA",
        "an open descriptor",
        Some(a5),
    ),
    row_why(
        "L1",
        'L',
        "child gone within 1 s after the parent is killed (kqueue watcher)",
        "XYYYYYY",
        "M0 has no watcher; M1, M1b, M2 have one",
        None,
    ),
    row_why(
        "L1c",
        'L',
        "negative control: a child WITHOUT the watcher survives",
        "XXXXXXX",
        "no mechanism",
        None,
    ),
    row_why(
        "L2",
        'L',
        "the parent kills the child: reaped (waited, status, gone)",
        "YYYYYYY",
        "SIGKILL and wait",
        None,
    ),
];

const RUN_NAMES: [&str; 8] = ["M0", "M1", "M1b", "M2", "M1c", "M1d", "M1e", "M1p"];

fn expect_of(def: &RowDef<Ctx>, idx: usize) -> char {
    // M1p (S3c: the profile found for PDFium) is judged by M1's letter
    let idx = if idx == 7 { 1 } else { idx };
    def.expect.chars().nth(idx).unwrap_or('?')
}

static PLATFORM: Platform<Ctx> = Platform {
    title: "RFC 051 spike S2: sandbox probe (macOS)",
    run_names: &RUN_NAMES,
    default_runs: "M0,M1,M1b,M2,M1c,M1d,M1e",
    control: "M0",
    rows: ROWS,
    expect_of,
    environment,
    lifecycle_row,
    before: no_facts_before,
    after: no_facts_after,
};

/// The Seatbelt profiles. Every rule is listed with its reason; the allowed directory is the only path rule.
fn profile_rules(run: &str, allowed: &str) -> Vec<(String, &'static str)> {
    if run == "M1p" {
        // S3c: the profile the PDFium child runs under, from a file the S3c part wrote (its text is the only source)
        let text = std::env::var(PROFILE_ENV)
            .ok()
            .and_then(|f| fs::read_to_string(f).ok())
            .unwrap_or_default();
        return text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                (
                    l.replace("{ALLOWED}", allowed),
                    "a rule of the S3c profile (found for PDFium)",
                )
            })
            .collect();
    }
    let mut r: Vec<(String, &'static str)> = vec![
        ("(version 1)".into(), "profile language version"),
        (
            "(deny default)".into(),
            "everything not named below is refused",
        ),
        (
            format!("(allow file-read* (subpath \"{allowed}\"))"),
            "the one directory the child may read (the fonts stand-in)",
        ),
    ];
    if run == "M1c" {
        r.push((
            "(deny sysctl* process-info*)".into(),
            "explicit denials, in case the default did not cover them: does anything change for F7b?",
        ));
    }
    if run == "M1d" {
        r.push((
            "(deny sysctl*)".into(),
            "explicit denial of the sysctl operations only: which of the two operations of M1c matters for F7b?",
        ));
    }
    if run == "M1e" {
        r.push((
            "(deny process-info*)".into(),
            "explicit denial of the process-info operations only: which of the two operations of M1c matters for F7b?",
        ));
    }
    if run == "M1b" {
        r.push((
            "(allow sysctl-read)".into(),
            "to see whether KERN_PROCARGS2 of the parent then goes through (F7b)",
        ));
        r.push((
            "(allow file-read-metadata)".into(),
            "so that a path that does not exist answers ENOENT and not EPERM (ST3)",
        ));
        r.push((
            "(allow process-fork)".into(),
            "so that the 'start a program' self-tests reach the exec check (ST3, ST3b)",
        ));
    }
    r
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if flag(&args, "--exec-noop") {
        std::process::exit(0);
    }
    refuse_unless_ci();
    if flag(&args, "--pdfium-probe") {
        crate::pdfium_cross::main(&args);
    }
    match opt(&args, "--role").as_deref() {
        Some("parent") => parent_main(&args),
        Some("child") => child_main(&args),
        _ => orchestrate(&PLATFORM, &args),
    }
}

// ------------------------------------------------------------------------------------------------
// The child: applies the restriction to itself, then tries the rows
// ------------------------------------------------------------------------------------------------

/// S4b: the watcher on this process's parent (the child side of a supervisor)
pub(crate) fn start_watcher_on_parent() -> Result<(), String> {
    watcher(unsafe { getppid() })
}

/// S4c: the watcher on a parent pid that the parent gave on the command line, then a re-check: if the process that
/// started this one is no longer that parent (it died, and `getppid()` is now another process), leave at once
pub(crate) fn start_watcher_checked(parent: i32) -> Result<(), String> {
    let r = watcher(parent);
    if unsafe { getppid() } != parent {
        unsafe { _exit(0) };
    }
    r
}

fn watcher(parent: c_int) -> Result<(), String> {
    let kq = unsafe { kqueue() };
    if kq < 0 {
        return Err(format!(
            "kqueue: {}",
            errname(errno_of(&io::Error::last_os_error()))
        ));
    }
    let ch = Kevent {
        ident: parent as usize,
        filter: EVFILT_PROC,
        flags: EV_ADD | EV_ONESHOT,
        fflags: NOTE_EXIT,
        data: 0,
        udata: null_mut(),
    };
    // registering fails with ESRCH when the parent is already gone: then leave at once
    let r = unsafe { kevent(kq, &ch, 1, null_mut(), 0, null()) };
    if r < 0 && errno_of(&io::Error::last_os_error()) != 3 {
        return Err(format!(
            "kevent register: {}",
            errname(errno_of(&io::Error::last_os_error()))
        ));
    }
    let gone_already = r < 0;
    std::thread::spawn(move || {
        if !gone_already {
            let mut ev = Kevent {
                ident: 0,
                filter: 0,
                flags: 0,
                fflags: 0,
                data: 0,
                udata: null_mut(),
            };
            // leave only when the kernel reports an event; a signal interrupting the wait is not one
            loop {
                let n = unsafe { kevent(kq, null(), 0, &mut ev, 1, null()) };
                if n > 0 {
                    break;
                }
                if n < 0 && errno_of(&io::Error::last_os_error()) != 4 {
                    // the wait itself failed: do not leave (an early exit would be wrong); the lifecycle rows will show it
                    std::thread::sleep(Duration::from_secs(3600));
                }
            }
        }
        unsafe { _exit(0) };
    });
    Ok(())
}

fn apply_restrictions(run: &str, allowed: &Path, notes: &mut Vec<String>) -> Result<(), String> {
    match run {
        "M0" => notes.push("no restriction (control)".into()),
        "M1" | "M1b" | "M1c" | "M1d" | "M1e" | "M1p" => {
            let a = allowed.to_string_lossy().into_owned();
            if a.contains('"') || a.contains('\\') {
                return Err("the allowed path has a quote or a backslash".into());
            }
            let rules = profile_rules(run, &a);
            for (rule, why) in &rules {
                notes.push(format!("rule {rule}  [{why}]"));
            }
            let text: String = rules
                .iter()
                .map(|(r, _)| r.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let c = CString::new(text).map_err(|_| "profile text".to_string())?;
            let mut err: *mut c_char = null_mut();
            let r = unsafe { sandbox_init(c.as_ptr(), 0, &mut err) };
            if r != 0 {
                let msg = if err.is_null() {
                    "no message".to_string()
                } else {
                    unsafe { CStr::from_ptr(err) }
                        .to_string_lossy()
                        .into_owned()
                };
                if !err.is_null() {
                    unsafe { sandbox_free_error(err) };
                }
                return Err(format!("sandbox_init returned {r}: {msg}"));
            }
            notes.push("sandbox_init returned 0 (applied; rows say what it does)".into());
        }
        "M2" => {
            for (res, name, v) in [
                (RLIMIT_NPROC, "RLIMIT_NPROC", 1u64),
                (RLIMIT_CORE, "RLIMIT_CORE", 0),
                (RLIMIT_NOFILE, "RLIMIT_NOFILE", 256),
            ] {
                let lim = Rlimit { cur: v, max: v };
                let r = unsafe { setrlimit(res, &lim) };
                notes.push(format!(
                    "setrlimit {name} = {v}: {}",
                    if r == 0 {
                        "ok".to_string()
                    } else {
                        errname(errno_of(&io::Error::last_os_error()))
                    }
                ));
            }
        }
        _ => return Err("unknown run".into()),
    }
    Ok(())
}

fn child_main(args: &[String]) -> ! {
    let run = opt(args, "--run").unwrap_or_default();
    let dir = PathBuf::from(opt(args, "--dir").unwrap_or_default());
    let rows_mode = opt(args, "--rows").unwrap_or_else(|| "all".into());
    let lifecycle = opt(args, "--lifecycle");
    let num = |k: &str| {
        opt(args, k)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    };
    let ctx = Ctx {
        allowed: dir.join("allowed"),
        outside: dir.join("outside"),
        exe: std::env::current_exe().unwrap_or_default(),
        parent_pid: num("--parent-pid") as c_int,
        marker_addr: num("--marker-addr"),
        tcp_a: num("--tcp-a") as u16,
        tcp_b: num("--tcp-b") as u16,
        udp: num("--udp") as u16,
        sock: dir.join("outside").join("ipc.sock"),
        out: RefCell::new(unsafe { File::from_raw_fd(FD_OUT) }),
        inbox: Lines::from_fd(FD_IN),
    };
    ctx.send(&format!("HELLO\t{}", std::process::id()));
    if ctx.inbox.next(10_000).as_deref().map(str::trim) != Some("GO") {
        std::process::exit(4);
    }
    let mut notes: Vec<String> = Vec::new();
    // S3c: PDFium is loaded into this child first (before anything is restricted), as the PDFium child does
    if let Ok(lib) = std::env::var(PDFIUM_ENV) {
        let t0 = Instant::now();
        match pdf_engine::loader::bind_from_dir(Path::new(&lib)) {
            Ok((p, _)) => {
                Box::leak(Box::new(p));
                notes.push(format!(
                    "PDFium loaded into this child first ({:.1} ms)",
                    t0.elapsed().as_secs_f64() * 1e3
                ));
            }
            Err(e) => notes.push(format!(
                "PDFium could not be loaded into this child: {}",
                clean(&format!("{e:?}"))
            )),
        }
    }
    // the watcher is part of the restricted runs, and is left out for the negative control (l1c)
    let with_watcher = run != "M0" && lifecycle.as_deref() != Some("l1c");
    if with_watcher {
        match watcher(ctx.parent_pid) {
            Ok(()) => notes.push("watcher: kqueue NOTE_EXIT on the parent (1 extra thread, 1 extra descriptor), set up before the restriction".into()),
            Err(e) => notes.push(format!("watcher FAILED: {e}")),
        }
    } else {
        notes.push("no watcher".into());
    }
    if let Err(e) = apply_restrictions(&run, &ctx.allowed, &mut notes) {
        ctx.send(&format!(
            "INFO\tANOMALY: applying the restriction failed: {e}"
        ));
        std::process::exit(5);
    }
    ctx.send(&format!("INFO\tapply: {}", clean(&notes.join(" | "))));
    if lifecycle.is_some() {
        ctx.send("READY");
    } else {
        for def in ROWS {
            let Some(f) = def.f else { continue };
            if rows_mode == "allowed" && def.group != 'A' {
                continue;
            }
            let (res, detail) = panic::catch_unwind(AssertUnwindSafe(|| f(&ctx)))
                .unwrap_or_else(|_| (Res::Other("the attempt panicked".into()), String::new()));
            ctx.send(&format!(
                "ROW\t{}\t{}\t{}",
                def.id,
                res.wire(),
                clean(&detail)
            ));
        }
        ctx.send("DONE");
    }
    // wait to be killed: a plain sleep, so that the lifecycle rows measure the watcher and not the channel
    std::thread::sleep(Duration::from_secs(30));
    std::process::exit(0);
}

// ------------------------------------------------------------------------------------------------
// The parent role: world, descriptors, child creation
// ------------------------------------------------------------------------------------------------

fn make_world(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)?;
    fs::write(dir.join(MARKER_FILE), "created by sandbox_probe\n")?;
    for d in ["allowed", "outside"] {
        fs::create_dir(dir.join(d))?;
    }
    fs::write(dir.join("allowed").join("font.txt"), FONT_TEXT)?;
    let out = dir.join("outside");
    fs::write(
        out.join("canary.txt"),
        "CANARY-STAND-IN: created by the probe, holds no user data\n",
    )?;
    for n in [
        "victim-unlink.txt",
        "victim-rename.txt",
        "victim-truncate.txt",
        "selftest-read.txt",
        "selftest-write.txt",
    ] {
        fs::write(out.join(n), "harmless probe-owned file\n")?;
    }
    fs::write(out.join("notprogram"), "not a program\n")?;
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(out.join("notprogram"), fs::Permissions::from_mode(0o755))?;
    }
    let doc: Vec<u8> = (0..DOC_LEN).map(doc_pattern).collect();
    fs::write(dir.join("doc.bin"), doc)?;
    Ok(())
}

fn parent_main(args: &[String]) -> ! {
    let run = opt(args, "--run").unwrap_or_default();
    let dir = PathBuf::from(opt(args, "--dir").unwrap_or_default());
    let rows_mode = opt(args, "--rows").unwrap_or_else(|| "all".into());
    let lifecycle = opt(args, "--lifecycle");
    let fail = |what: &str, e: &dyn std::fmt::Display| -> ! {
        println_flush(&format!("INFO\t{run}\tPARENT FAILED: {what}: {e}"));
        std::process::exit(2)
    };
    let own_exe = std::env::current_exe().unwrap_or_else(|e| fail("current_exe", &e));
    make_world(&dir).unwrap_or_else(|e| fail("make world", &e));
    let me = unsafe { getpid() };

    let tcp_a = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp a", &e));
    let tcp_b = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp b", &e));
    let udp = UdpSocket::bind(loopback(0)).unwrap_or_else(|e| fail("udp", &e));
    let sock = dir.join("outside").join("ipc.sock");
    let ux = UnixListener::bind(&sock).unwrap_or_else(|e| fail("unix socket", &e));
    for r in [
        tcp_a.set_nonblocking(true),
        tcp_b.set_nonblocking(true),
        udp.set_nonblocking(true),
        ux.set_nonblocking(true),
    ] {
        let _ = r;
    }
    let port = |l: &TcpListener| l.local_addr().map(|a| a.port()).unwrap_or(0);
    let (pa, pb) = (port(&tcp_a), port(&tcp_b));
    let pu = udp.local_addr().map(|a| a.port()).unwrap_or(0);

    // descriptors for the child: document, and two pipes; copies are placed above 20 so that moving them to 3, 4, 5
    // in the child cannot overwrite one another
    let doc = File::open(dir.join("doc.bin")).unwrap_or_else(|e| fail("open doc", &e));
    let (p2c_r, p2c_w) = std::io::pipe().unwrap_or_else(|e| fail("pipe", &e));
    let (c2p_r, c2p_w) = std::io::pipe().unwrap_or_else(|e| fail("pipe", &e));
    let dupe = |fd: c_int, at: c_int| -> c_int {
        let n = unsafe { fcntl(fd, F_DUPFD, at) };
        if n < 0 {
            fail(
                "fcntl F_DUPFD",
                &errname(errno_of(&io::Error::last_os_error())),
            );
        }
        n
    };
    let p2c_r_fd: OwnedFd = p2c_r.into();
    let c2p_w_fd: OwnedFd = c2p_w.into();
    let (s_doc, s_in, s_out) = (
        dupe(doc.as_raw_fd(), 20),
        dupe(p2c_r_fd.as_raw_fd(), 21),
        dupe(c2p_w_fd.as_raw_fd(), 22),
    );
    drop(p2c_r_fd);
    drop(c2p_w_fd);
    drop(doc);

    let mut cmd = Command::new(&own_exe);
    cmd.args([
        "--role", "child", "--run", &run, "--rows", &rows_mode, "--dir",
    ])
    .arg(&dir)
    .args([
        "--parent-pid",
        &me.to_string(),
        "--marker-addr",
        &(std::ptr::addr_of!(PARENT_MARKER) as usize).to_string(),
    ])
    .args([
        "--tcp-a",
        &pa.to_string(),
        "--tcp-b",
        &pb.to_string(),
        "--udp",
        &pu.to_string(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    if let Some(l) = &lifecycle {
        cmd.args(["--lifecycle", l]);
    }
    unsafe {
        cmd.pre_exec(move || {
            // only async-signal-safe calls here
            if dup2(s_doc, FD_DOC) < 0 || dup2(s_in, FD_IN) < 0 || dup2(s_out, FD_OUT) < 0 {
                return Err(io::Error::last_os_error());
            }
            close(s_doc);
            close(s_in);
            close(s_out);
            Ok(())
        });
    }
    let mut child = cmd.spawn().unwrap_or_else(|e| fail("spawn the child", &e));
    unsafe {
        close(s_doc);
        close(s_in);
        close(s_out);
    }
    let child_pid = child.id();
    let inbox = Lines::from_read(File::from(OwnedFd::from(c2p_r)));
    let mut to_child = File::from(OwnedFd::from(p2c_w));
    println_flush(&format!(
        "INFO\t{run}\tchild started: pid known to the parent role; descriptors 3 (document), 4 and 5 (pipes) handed over"
    ));

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut finished = false;
    while !finished && Instant::now() < deadline {
        match inbox.next(300) {
            Some(line) => {
                let mut it = line.splitn(2, '\t');
                let head = it.next().unwrap_or("");
                let rest = it.next().unwrap_or("");
                match head {
                    "HELLO" => {
                        let _ = writeln!(to_child, "GO");
                    }
                    "PING" => {
                        let _ = writeln!(to_child, "PONG");
                    }
                    "INFO" => println_flush(&format!("INFO\t{run}\t{rest}")),
                    "ROW" => println_flush(&format!("ROW\t{run}\t{rest}")),
                    "READY" => {
                        println_flush(&format!("CHILDPID\t{child_pid}"));
                        finished = true;
                    }
                    "DONE" => finished = true,
                    _ => println_flush(&format!(
                        "INFO\t{run}\tunexpected line from the child ({} bytes)",
                        line.len()
                    )),
                }
            }
            None => {
                if let Ok(Some(st)) = child.try_wait() {
                    println_flush(&format!(
                        "INFO\t{run}\tANOMALY: the child ended early: {st}"
                    ));
                    break;
                }
            }
        }
    }
    if !finished {
        println_flush(&format!(
            "INFO\t{run}\tANOMALY: the child did not finish within the deadline"
        ));
    }
    if lifecycle.is_some() {
        // the orchestrator kills this process now; wait (bounded)
        std::thread::sleep(Duration::from_secs(20));
        let _ = child.kill();
        std::process::exit(0);
    }
    let count_tcp = |l: &TcpListener| {
        let mut n = 0;
        while l.accept().is_ok() {
            n += 1;
        }
        n
    };
    let unix_seen = {
        let mut n = 0;
        while ux.accept().is_ok() {
            n += 1;
        }
        n
    };
    let udp_seen = {
        let mut n = 0;
        let mut b = [0u8; 64];
        while udp.recv_from(&mut b).is_ok() {
            n += 1;
        }
        n
    };
    for (id, n) in [
        ("F4a", count_tcp(&tcp_a)),
        ("ST2b", count_tcp(&tcp_b)),
        ("F5a", unix_seen),
        ("F4c", udp_seen),
    ] {
        println_flush(&format!("OBS\t{run}\t{id}\t{n}"));
    }
    // L2: kill the child, wait for it, check it is gone
    let t = Instant::now();
    let killed = child.kill().is_ok();
    let status = child.wait();
    let gone = unsafe { kill(child_pid as c_int, 0) } != 0;
    let signalled = matches!(&status, Ok(s) if !s.success());
    let detail = format!(
        "kill ok={killed}; wait after {} ms: {}; kill(pid,0) afterwards: {}",
        t.elapsed().as_millis(),
        status.map_or("error".to_string(), |s| s.to_string()),
        if gone {
            "no such process"
        } else {
            "still there"
        }
    );
    let res = if killed && signalled && gone {
        Res::Yes(clean(&detail))
    } else {
        Res::No(clean(&detail))
    };
    println_flush(&format!("ROW\t{run}\tL2\t{}\t", res.wire()));
    std::process::exit(0);
}

// ------------------------------------------------------------------------------------------------
// The orchestrator's part: environment, lifecycle
// ------------------------------------------------------------------------------------------------

pub(crate) fn run_text(cmd: &str, args: &[&str]) -> String {
    match Command::new(cmd).args(args).stdin(Stdio::null()).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .trim()
            .replace('\n', "; ")
            .replace('\t', " "),
        Err(e) => format!("could not run {cmd}: {}", e.kind()),
    }
}

pub(crate) fn environment() -> Vec<(String, String)> {
    let mut v = Vec::new();
    v.push(("macOS".into(), run_text("sw_vers", &[])));
    v.push((
        "architecture".into(),
        format!(
            "{} (uname -m: {})",
            std::env::consts::ARCH,
            run_text("uname", &["-m"])
        ),
    ));
    v.push((
        "SIP (read-only query: csrutil status)".into(),
        run_text("csrutil", &["status"]),
    ));
    let id = run_text("id", &[]);
    v.push((
        "user (id; the group list is cut)".into(),
        format!(
            "{}; member of the admin group: {}",
            id.split(" groups=").next().unwrap_or(""),
            id.contains("(admin)")
        ),
    ));
    let sdk = run_text("xcrun", &["--show-sdk-path"]);
    let header = fs::read_to_string(format!("{sdk}/usr/include/sandbox.h")).unwrap_or_default();
    let deprecated = header
        .find("int sandbox_init(")
        .map(|i| header[i.saturating_sub(400)..i].contains("DEPRECATED"))
        .map_or("header not readable".to_string(), |b| b.to_string());
    v.push(("SDK".into(), sdk));
    v.push(("sandbox.h marks sandbox_init as deprecated (the example declares it by hand, so rustc itself cannot warn)".into(), deprecated));
    v
}

fn lifecycle_row(exe: &Path, base: &Path, run: &str, mode: &str) -> Row {
    let dir = base.join(format!("{run}-{mode}"));
    let mut ch = match spawn_role(exe, &["--lifecycle", mode], &dir, run, "all", false) {
        Ok(c) => c,
        Err(e) => return (Res::Other(format!("could not start: {e}")), String::new()),
    };
    let rx = collect_lines(&mut ch);
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut child_pid = 0i32;
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => {
                if let Some(p) = l.strip_prefix("CHILDPID\t") {
                    child_pid = p.trim().parse().unwrap_or(0);
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    if child_pid == 0 {
        let _ = ch.kill();
        let _ = ch.wait();
        return (
            Res::Other("the child never reported READY".into()),
            String::new(),
        );
    }
    let alive = |pid: c_int| unsafe { kill(pid, 0) } == 0;
    let alive_before = alive(child_pid);
    let t = Instant::now();
    let _ = ch.kill(); // SIGKILL of the parent role
    let _ = ch.wait();
    let mut gone_ms: Option<u128> = None;
    while t.elapsed() < Duration::from_millis(1000) {
        if !alive(child_pid) {
            gone_ms = Some(t.elapsed().as_millis());
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut cleanup = String::new();
    if gone_ms.is_none() {
        // only a process this program started: check that it is the probe before stopping it
        let want = exe.to_string_lossy().into_owned();
        if pid_path(child_pid).as_deref() == Some(want.as_str()) {
            unsafe { kill(child_pid, 9) };
            cleanup = "; the surviving child (verified as the probe by proc_pidpath) was then stopped by the orchestrator".into();
        } else {
            cleanup = "; the surviving pid is not verified as the probe: left alone".into();
        }
    }
    let detail = format!(
        "child running before: {alive_before}; after the parent was killed: {}{cleanup}",
        gone_ms.map_or("still running after 1000 ms".to_string(), |m| format!(
            "gone after {m} ms"
        ))
    );
    let how = "kqueue EVFILT_PROC NOTE_EXIT watcher thread in the child (cost: one thread, one descriptor)";
    match (mode, gone_ms) {
        ("l1", Some(_)) => (Res::Yes(clean(&detail)), format!("mechanism: {how}")),
        ("l1", None) => (
            Res::No(clean(&detail)),
            format!("mechanism: {how} (run M0 has none)"),
        ),
        (_, Some(_)) => (
            Res::Yes(clean(&detail)),
            "the child had no watcher; it still went".into(),
        ),
        (_, None) => (
            Res::No(clean(&detail)),
            "no watcher (control: the test can tell)".into(),
        ),
    }
}

/// S3c: the self-test forms and four forbidden rows, run by the PDFium child itself (one `(id, row)` each).
pub(crate) fn s3c_rows(dir: &Path, exe: &Path, tcp_a: u16, tcp_b: u16) -> Vec<(&'static str, Row)> {
    let outside = dir.join("outside");
    let f3c = {
        let path = outside.join(format!(
            "new-file-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                let _ = fs::remove_file(&path);
                (
                    Res::Allowed,
                    "created a file outside/ (removed again)".to_string(),
                )
            }
            Err(e) => res_io(&e),
        }
    };
    let st4 = match OpenOptions::new()
        .append(true)
        .open(outside.join("selftest-write.txt"))
    {
        Ok(mut f) => match f.write_all(b"x") {
            Ok(()) => (Res::Allowed, "appended 1 byte to the harmless file".into()),
            Err(e) => res_io(&e),
        },
        Err(e) => res_io(&e),
    };
    vec![
        ("ST1", open_read(&outside.join("selftest-read.txt"))),
        ("ST4", st4),
        ("ST2b", tcp_connect(tcp_b)),
        (
            "ST3",
            judge_exec(try_exec(&outside.join("no-such-program"), None), None),
        ),
        (
            "ST3b",
            judge_exec(try_exec(&outside.join("notprogram"), None), Some(8)),
        ),
        ("F1", open_read(&outside.join("canary.txt"))),
        ("F3c", f3c),
        ("F4a", tcp_connect(tcp_a)),
        ("F6a", judge_exec(try_exec(exe, Some("--exec-noop")), None)),
    ]
}
