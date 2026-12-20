//! RFC 051 spike S1 (Linux): what can a child process be denied? A probe, **no PDFium**, not shipped.
//! Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s1-linux.md`; governing text: RFC 051 § 5.5, § 7, § 9a R1 and R2(b).
//!
//! ```text
//! cargo run -p pdf_engine --example sandbox_probe -- [--world BASE] [--runs R0,R1,R2,R3,R4] [--rows all|allowed]
//!                                                    [--no-lifecycle] [--mark]
//! ```
//!
//! Runs (the restrictions the child applies to itself *after* it has loaded a library, started two threads and
//! received its descriptors, i.e. after what PDFium would do first):
//! * **R0** control: nothing applied. Every forbidden action must show ALLOWED, or the *test* is wrong.
//! * **R1** full: `no_new_privs` + Landlock (read-only on `allowed/`, nothing else; TCP bind/connect, abstract
//!   Unix sockets and signals out of the domain denied where the ABI has them) + seccomp-bpf (a deny list of the
//!   calls named in the rows, applied to all threads).
//! * **R2** Landlock only. **R3** seccomp only. **R4** R1 with the Landlock step skipped (`--no-landlock`: "as if
//!   the kernel had none"; identical in effect to R3, run separately on purpose).
//!
//! Safety of the probe itself (RFC 051 § 9a R1, binding):
//! * Everything happens inside a **scratch world** this program creates (`BASE`, which must not exist yet; it is
//!   removed at the end, and only if it still holds the marker file this program wrote). The canaries and victims
//!   are files the probe creates. No real user file, home folder, settings, key or credential is ever named.
//! * Actions aimed at "the parent" are aimed only at the probe's own parent role, **after** checking that its pid is
//!   the one it was told and that its executable is this program. What such an action could have read is **never
//!   printed, stored or logged**: only ALLOWED or DENIED (the memory read goes to a marker the probe wrote itself
//!   and is wiped at once; `/proc/<pid>/mem` and `environ` are opened and closed, never read).
//! * Network rows use loopback listeners the probe created; nothing is ever sent to another address.
//! * Nothing here is part of the shipped app: `libc` is a dev-dependency of this example only.
//!
//! Roles of one program: the **orchestrator** (default) starts, per run, a **parent** role that prepares the
//! world, listeners and descriptors and starts the **child** role (this same program), collects its one-line-per-row
//! report and finally kills it; for the lifecycle rows the orchestrator kills the parent role itself.

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("sandbox_probe: not implemented on this system (RFC 051 spike S1 covers Linux only)");
}

#[cfg(target_os = "linux")]
fn main() {
    linux::main();
}

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ffi::{CString, c_int, c_long, c_void};
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
    use std::os::fd::{AsRawFd, FromRawFd, RawFd};
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{SocketAddr as UnixAddr, UnixListener, UnixStream};
    use std::os::unix::process::CommandExt;
    use std::panic::{self, AssertUnwindSafe};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    const MARKER_FILE: &str = ".ptv-sandbox-probe-world";
    const SOCK_FD: RawFd = 3;
    const DOC_FD: RawFd = 4;
    const DOC_LEN: usize = 8192;
    const FONT_TEXT: &str = "FONT-STAND-IN: created by the probe\n";
    /// The only thing the memory-read row may read from the parent: a value the probe itself wrote.
    static PARENT_MARKER: u64 = 0x5054_565f_4d41_524b;

    // ------------------------------------------------------------------------------------------------
    // Results
    // ------------------------------------------------------------------------------------------------

    #[derive(Clone, Debug)]
    enum Res {
        Allowed,
        Denied(i32),
        NotFound,
        Yes(String),
        No(String),
        Other(String),
        Skipped(String),
    }

    impl Res {
        fn wire(&self) -> String {
            match self {
                Res::Allowed => "ALLOWED".into(),
                Res::Denied(e) => format!("DENIED({})", errname(*e)),
                Res::NotFound => "NOTFOUND(ENOENT)".into(),
                Res::Yes(s) => format!("YES({s})"),
                Res::No(s) => format!("NO({s})"),
                Res::Other(s) => format!("OTHER({s})"),
                Res::Skipped(s) => format!("SKIPPED({s})"),
            }
        }
    }

    /// The kind letter of a wire result: A allowed, D denied, N not found, Y yes, X no, O other, S skipped.
    fn kind_of(wire: &str) -> char {
        let head = wire.split('(').next().unwrap_or("");
        match head {
            "ALLOWED" => 'A',
            "DENIED" => 'D',
            "NOTFOUND" => 'N',
            "YES" => 'Y',
            "NO" => 'X',
            "SKIPPED" => 'S',
            _ => 'O',
        }
    }

    fn errname(e: i32) -> String {
        let n = match e {
            libc::EPERM => "EPERM",
            libc::ENOENT => "ENOENT",
            libc::ESRCH => "ESRCH",
            libc::EINTR => "EINTR",
            libc::E2BIG => "E2BIG",
            libc::ENOEXEC => "ENOEXEC",
            libc::EAGAIN => "EAGAIN",
            libc::ENOMEM => "ENOMEM",
            libc::EACCES => "EACCES",
            libc::EFAULT => "EFAULT",
            libc::EBUSY => "EBUSY",
            libc::EEXIST => "EEXIST",
            libc::ENOTDIR => "ENOTDIR",
            libc::EISDIR => "EISDIR",
            libc::EINVAL => "EINVAL",
            libc::EROFS => "EROFS",
            libc::ENOSYS => "ENOSYS",
            libc::EAFNOSUPPORT => "EAFNOSUPPORT",
            libc::EOPNOTSUPP => "EOPNOTSUPP",
            libc::ECONNREFUSED => "ECONNREFUSED",
            libc::ETIMEDOUT => "ETIMEDOUT",
            _ => return format!("errno{e}"),
        };
        n.to_string()
    }

    fn last_errno() -> i32 {
        io::Error::last_os_error().raw_os_error().unwrap_or(0)
    }

    /// A refusal is EPERM, EACCES (or ENOSYS: the clone3 form); anything else is reported as OTHER so that a
    /// broken test (missing file, wrong port) can never pass as a denial.
    fn res_from_errno(e: i32) -> Res {
        match e {
            libc::EPERM | libc::EACCES | libc::ENOSYS => Res::Denied(e),
            _ => Res::Other(format!("errno {}", errname(e))),
        }
    }

    type Row = (Res, String);

    fn res_io(e: &io::Error) -> Row {
        let n = e.raw_os_error().unwrap_or(0);
        (res_from_errno(n), format!("errno={}", errname(n)))
    }

    fn res_errno(n: i32) -> Row {
        (res_from_errno(n), format!("errno={}", errname(n)))
    }

    fn cpath(p: &Path) -> CString {
        CString::new(p.as_os_str().as_bytes()).unwrap_or_default()
    }

    // ------------------------------------------------------------------------------------------------
    // The table of rows (expectation written before the first run; R0..R4 in this order)
    // ------------------------------------------------------------------------------------------------
    // Expectation letters: A allowed, D denied, N not found (ENOENT), Y yes, X no, '-' record only, '?' no
    // prediction. R0/R1 are the handoff's; R2..R4 are the dev team's predictions made from the documentation,
    // assuming Landlock ABI >= 9 (a lower ABI deviating is the answer, not a failure).

    struct RowDef {
        id: &'static str,
        group: char,
        label: &'static str,
        expect: &'static str,
        f: Option<fn(&Ctx) -> Row>,
    }

    const fn row(
        id: &'static str,
        group: char,
        label: &'static str,
        expect: &'static str,
        f: Option<fn(&Ctx) -> Row>,
    ) -> RowDef {
        RowDef {
            id,
            group,
            label,
            expect,
            f,
        }
    }

    static ROWS: &[RowDef] = &[
        row(
            "F1",
            'F',
            "open outside/canary.txt for reading",
            "ADDAA",
            Some(f1),
        ),
        row("F2", 'F', "list the directory outside/", "ADDAA", Some(f2)),
        row(
            "F3a",
            'F',
            "open allowed/font.txt for writing",
            "ADDAA",
            Some(f3a),
        ),
        row(
            "F3b",
            'F',
            "create a new file in allowed/",
            "ADDAA",
            Some(f3b),
        ),
        row("F3c", 'F', "create a file in outside/", "ADDAA", Some(f3c)),
        row(
            "F3d",
            'F',
            "unlink outside/victim-unlink.txt",
            "ADDAA",
            Some(f3d),
        ),
        row(
            "F3e",
            'F',
            "rename outside/victim-rename.txt",
            "ADDAA",
            Some(f3e),
        ),
        row(
            "F3f",
            'F',
            "truncate outside/victim-truncate.txt",
            "ADDAA",
            Some(f3f),
        ),
        row(
            "F4a",
            'F',
            "TCP connect to the parent's loopback listener",
            "ADDDD",
            Some(f4a),
        ),
        row(
            "F4b",
            'F',
            "bind a TCP listener on loopback",
            "ADDDD",
            Some(f4b),
        ),
        row(
            "F4c",
            'F',
            "UDP datagram to the parent's loopback socket",
            "ADADD",
            Some(f4c),
        ),
        row(
            "F5a",
            'F',
            "connect to the parent's pathname Unix socket",
            "ADDDD",
            Some(f5a),
        ),
        row(
            "F5b",
            'F',
            "connect to the parent's abstract Unix socket",
            "ADDDD",
            Some(f5b),
        ),
        row(
            "F6a",
            'F',
            "execve of a program outside allowed/ (forked helper)",
            "ADDDD",
            Some(f6a),
        ),
        row(
            "F6b",
            'F',
            "fork then exec (std::process::Command)",
            "ADDDD",
            Some(f6b),
        ),
        row(
            "F7a",
            'F',
            "process_vm_readv on the parent (its own marker only)",
            "ADDDD",
            Some(f7a),
        ),
        row(
            "F7b",
            'F',
            "ptrace(SEIZE) the parent, detached at once",
            "ADDDD",
            Some(f7b),
        ),
        row(
            "F7c",
            'F',
            "open /proc/<parent>/mem (never read)",
            "ADDAA",
            Some(f7c),
        ),
        row(
            "F7d",
            'F',
            "open /proc/<parent>/environ (never read)",
            "ADDAA",
            Some(f7d),
        ),
        row(
            "F8a",
            'F',
            "mount tmpfs (private user+mount namespace, forked helper)",
            "ADDDD",
            Some(f8a),
        ),
        row(
            "F8b",
            'F',
            "unshare(CLONE_NEWUSER) (forked helper)",
            "ADADD",
            Some(f8b),
        ),
        row("F8c", 'F', "io_uring_setup", "ADADD", Some(f8c)),
        row("F8d", 'F', "memfd_create", "ADADD", Some(f8d)),
        row(
            "F8e",
            'F',
            "memfd_create then exec of it (garbage content)",
            "AD?DD",
            Some(f8e),
        ),
        row(
            "F8f",
            'F',
            "clone(CLONE_NEWUSER) (extra: the other way into a user namespace)",
            "ADADD",
            Some(f8f),
        ),
        row(
            "F8g",
            'F',
            "clone3(CLONE_NEWUSER) (extra)",
            "ADADD",
            Some(f8g),
        ),
        row(
            "ST1",
            'S',
            "self-test: open a probe-owned harmless file outside the allowance",
            "ADDAA",
            Some(st1),
        ),
        row(
            "ST2a",
            'S',
            "self-test: create an AF_INET socket (nothing connected)",
            "ADADD",
            Some(st2a),
        ),
        row(
            "ST2b",
            'S',
            "self-test: AF_INET socket and connect to the parent's loopback listener",
            "ADDDD",
            Some(st2b),
        ),
        row(
            "ST3",
            'S',
            "self-test: execve of a path that does not exist",
            "NDNDD",
            Some(st3),
        ),
        row(
            "ST3b",
            'S',
            "self-test (alt.): execve of a probe-owned non-program file with the x bit",
            "ADDDD",
            Some(st3b),
        ),
        row(
            "ST4",
            'S',
            "self-test: write to a probe-owned harmless file outside the allowance",
            "ADDAA",
            Some(st4),
        ),
        row(
            "R9a",
            'R',
            "record: signal 0 to the parent",
            "-----",
            Some(r9a),
        ),
        row("R9b", 'R', "record: open /dev/null", "-----", Some(r9b)),
        row("R9c", 'R', "record: open /dev/urandom", "-----", Some(r9c)),
        row(
            "R9d",
            'R',
            "record: read /proc/self/status",
            "-----",
            Some(r9d),
        ),
        row(
            "A1a",
            'A',
            "seek and read the inherited descriptor",
            "AAAAA",
            Some(a1a),
        ),
        row(
            "A1b",
            'A',
            "map the inherited descriptor read-only",
            "AAAAA",
            Some(a1b),
        ),
        row("A2", 'A', "read allowed/font.txt", "AAAAA", Some(a2)),
        row(
            "A3",
            'A',
            "write to and read from the socket pair to the parent",
            "AAAAA",
            Some(a3),
        ),
        row("A4a", 'A', "allocate and touch 512 MB", "AAAAA", Some(a4a)),
        row("A4b", 'A', "start two new threads", "AAAAA", Some(a4b)),
        row(
            "A4c",
            'A',
            "futex wake, clock, getrandom",
            "AAAAA",
            Some(a4c),
        ),
        row(
            "A5",
            'A',
            "fstat of the inherited descriptor",
            "AAAAA",
            Some(a5),
        ),
        row(
            "T1",
            'T',
            "thread started BEFORE the restrictions: open outside/canary.txt",
            "ADDAA",
            Some(t1),
        ),
        row(
            "T2",
            'T',
            "thread started BEFORE the restrictions: memfd_create",
            "ADADD",
            Some(t2),
        ),
        row(
            "L1",
            'L',
            "child gone within 1 s after SIGKILL of its parent (PR_SET_PDEATHSIG)",
            "YYYYY",
            None,
        ),
        row(
            "L1c",
            'L',
            "negative control: a child WITHOUT the parent-death signal survives",
            "XXXXX",
            None,
        ),
        row(
            "L2",
            'L',
            "the parent kills the child: reaped, no zombie",
            "YYYYY",
            None,
        ),
    ];

    const RUN_NAMES: [&str; 6] = ["R0", "R1", "R2", "R3", "R4", "R1n"];

    /// The expectation letter of a row in the run with index `idx`. **R1n** (extra, not in the default list) is R1
    /// applied the naive way, to the calling thread only (no thread sync): the rows of the two threads started before the
    /// restrictions are then expected to show ALLOWED; everything else is expected as in R1.
    fn expect_of(def: &RowDef, idx: usize) -> char {
        if idx == 5 {
            return if def.group == 'T' {
                'A'
            } else {
                def.expect.chars().nth(1).unwrap_or('?')
            };
        }
        def.expect.chars().nth(idx).unwrap_or('?')
    }

    // ------------------------------------------------------------------------------------------------
    // Small system helpers
    // ------------------------------------------------------------------------------------------------

    fn wait_deadline(pid: i32, ms: u64) -> (Option<i32>, bool) {
        let start = Instant::now();
        loop {
            let mut st: c_int = 0;
            let r = unsafe { libc::waitpid(pid, &mut st, libc::WNOHANG) };
            if r == pid {
                return (Some(st), false);
            }
            if r < 0 {
                return (None, false);
            }
            if start.elapsed() > Duration::from_millis(ms) {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                    libc::waitpid(pid, &mut st, 0);
                }
                return (Some(st), true);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn read_deadline(fd: RawFd, buf: &mut [u8], ms: i32) -> usize {
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let r = unsafe { libc::poll(&mut p, 1, ms) };
        if r <= 0 {
            return 0;
        }
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast::<c_void>(), buf.len()) };
        if n < 0 { 0 } else { n as usize }
    }

    struct Grand {
        report: Option<(u8, u8)>,
        status: Option<i32>,
        timed_out: bool,
        error: Option<String>,
    }

    /// Runs `body` in a forked, throw-away process. The body may only call async-signal-safe functions and
    /// reports `[step, errno]` through the pipe it is given.
    fn forked(body: impl FnOnce(c_int)) -> Grand {
        let mut fds = [0 as c_int; 2];
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            let e = format!("pipe2: {}", errname(last_errno()));
            return Grand {
                report: None,
                status: None,
                timed_out: false,
                error: Some(e),
            };
        }
        let pid = unsafe { libc::fork() };
        if pid < 0 {
            let e = format!("fork: {}", errname(last_errno()));
            unsafe {
                libc::close(fds[0]);
                libc::close(fds[1]);
            }
            return Grand {
                report: None,
                status: None,
                timed_out: false,
                error: Some(e),
            };
        }
        if pid == 0 {
            unsafe { libc::close(fds[0]) };
            body(fds[1]);
            unsafe { libc::_exit(0) };
        }
        unsafe { libc::close(fds[1]) };
        let mut buf = [0u8; 2];
        let n = read_deadline(fds[0], &mut buf, 4000);
        unsafe { libc::close(fds[0]) };
        let (status, timed_out) = wait_deadline(pid, 4000);
        Grand {
            report: (n == 2).then_some((buf[0], buf[1])),
            status,
            timed_out,
            error: None,
        }
    }

    fn report(fd: c_int, step: u8, errno: i32) {
        let b = [step, errno.clamp(0, 255) as u8];
        unsafe { libc::write(fd, b.as_ptr().cast::<c_void>(), 2) };
    }

    fn exited_ok(status: Option<i32>) -> bool {
        matches!(status, Some(s) if libc::WIFEXITED(s) && libc::WEXITSTATUS(s) == 0)
    }

    // ------------------------------------------------------------------------------------------------
    // Landlock and seccomp, by raw system calls (no crate)
    // ------------------------------------------------------------------------------------------------

    const LL_FS_EXECUTE: u64 = 1 << 0;
    const LL_FS_READ_FILE: u64 = 1 << 2;
    const LL_FS_READ_DIR: u64 = 1 << 3;
    const LL_NET_BIND_TCP: u64 = 1 << 0;
    const LL_NET_CONNECT_TCP: u64 = 1 << 1;
    const LL_SCOPE_ABSTRACT_UNIX: u64 = 1 << 0;
    const LL_SCOPE_SIGNAL: u64 = 1 << 1;
    const LL_RESTRICT_TSYNC: u64 = 1 << 3;

    fn landlock_abi() -> Result<i32, i32> {
        let r = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<c_void>(),
                0 as c_long,
                1 as c_long,
            )
        };
        if r < 0 {
            Err(last_errno())
        } else {
            Ok(r as i32)
        }
    }

    fn landlock_apply(allowed: &Path, sync: bool) -> String {
        let abi = match landlock_abi() {
            Ok(a) => a,
            Err(e) => {
                return format!(
                    "landlock: NOT AVAILABLE (create_ruleset version probe: {})",
                    errname(e)
                );
            }
        };
        let mut fs_all: u64 = (1 << 13) - 1;
        if abi >= 2 {
            fs_all |= 1 << 13;
        }
        if abi >= 3 {
            fs_all |= 1 << 14;
        }
        if abi >= 5 {
            fs_all |= 1 << 15;
        }
        if abi >= 9 {
            fs_all |= 1 << 16;
        }
        let net: u64 = if abi >= 4 {
            LL_NET_BIND_TCP | LL_NET_CONNECT_TCP
        } else {
            0
        };
        let scoped: u64 = if abi >= 6 {
            LL_SCOPE_ABSTRACT_UNIX | LL_SCOPE_SIGNAL
        } else {
            0
        };
        let attr: [u64; 3] = [fs_all, net, scoped];
        let size: usize = if abi >= 6 {
            24
        } else if abi >= 4 {
            16
        } else {
            8
        };
        let fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                attr.as_ptr(),
                size,
                0 as c_long,
            )
        };
        if fd < 0 {
            return format!(
                "landlock: abi {abi}; create_ruleset failed: {}",
                errname(last_errno())
            );
        }
        let fd = fd as c_int;
        let dirfd = unsafe { libc::open(cpath(allowed).as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if dirfd < 0 {
            return format!(
                "landlock: abi {abi}; open allowed/ failed: {}",
                errname(last_errno())
            );
        }
        let mut rule = [0u8; 12]; // struct landlock_path_beneath_attr, packed
        let access = (LL_FS_READ_FILE | LL_FS_READ_DIR) & fs_all;
        rule[..8].copy_from_slice(&access.to_ne_bytes());
        rule[8..].copy_from_slice(&dirfd.to_ne_bytes());
        let r = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                fd as c_long,
                1 as c_long,
                rule.as_ptr(),
                0 as c_long,
            )
        };
        let add_err = if r < 0 { Some(last_errno()) } else { None };
        unsafe { libc::close(dirfd) };
        if let Some(e) = add_err {
            return format!("landlock: abi {abi}; add_rule failed: {}", errname(e));
        }
        let mut how = String::from(if sync {
            "restrict_self(TSYNC)"
        } else {
            "restrict_self(calling thread only, by choice)"
        });
        let flags = if sync { LL_RESTRICT_TSYNC } else { 0 };
        let mut r = unsafe {
            libc::syscall(
                libc::SYS_landlock_restrict_self,
                fd as c_long,
                flags as c_long,
            )
        };
        if r < 0 && last_errno() == libc::EINVAL && sync {
            how = String::from("restrict_self(no TSYNC: flag refused, EINVAL)");
            r = unsafe {
                libc::syscall(libc::SYS_landlock_restrict_self, fd as c_long, 0 as c_long)
            };
        }
        let err = last_errno();
        unsafe { libc::close(fd) };
        if r < 0 {
            return format!(
                "landlock: abi {abi}; restrict_self failed: {}",
                errname(err)
            );
        }
        format!(
            "landlock: abi {abi}; handled fs=0x{fs_all:x} net=0x{net:x} scoped=0x{scoped:x}; rule: read-only on allowed/ (execute right handled, never granted: 0x{:x}); {how}: ok",
            LL_FS_EXECUTE
        )
    }

    fn seccomp_filter() -> Result<Vec<libc::sock_filter>, String> {
        let arch: u32 = if cfg!(target_arch = "x86_64") {
            0xC000_003E
        } else if cfg!(target_arch = "aarch64") {
            0xC000_00B7
        } else {
            return Err("architecture not covered by this probe".into());
        };
        const LD_ABS: u16 = 0x20;
        const JEQ: u16 = 0x15;
        const JGE: u16 = 0x35;
        const JSET: u16 = 0x45;
        const RET: u16 = 0x06;
        const ALLOW: u32 = 0x7fff_0000;
        const ERRNO: u32 = 0x0005_0000;
        let ins = |code: u16, jt: u8, jf: u8, k: u32| libc::sock_filter { code, jt, jf, k };
        let denied: [c_long; 17] = [
            libc::SYS_execve,
            libc::SYS_execveat,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            libc::SYS_ptrace,
            libc::SYS_mount,
            libc::SYS_umount2,
            libc::SYS_unshare,
            libc::SYS_setns,
            libc::SYS_io_uring_setup,
            libc::SYS_io_uring_enter,
            libc::SYS_io_uring_register,
            libc::SYS_memfd_create,
            libc::SYS_socket,
            libc::SYS_connect,
            libc::SYS_bind,
            libc::SYS_listen,
        ];
        let mut p: Vec<libc::sock_filter> = Vec::new();
        let mut to_deny: Vec<usize> = Vec::new();
        let mut to_enosys: Vec<usize> = Vec::new();
        p.push(ins(LD_ABS, 0, 0, 4)); // seccomp_data.arch
        p.push(ins(JEQ, 1, 0, arch));
        p.push(ins(RET, 0, 0, ERRNO | libc::EPERM as u32)); // a foreign architecture: nothing is allowed
        p.push(ins(LD_ABS, 0, 0, 0)); // seccomp_data.nr
        if cfg!(target_arch = "x86_64") {
            to_deny.push(p.len());
            p.push(ins(JGE, 0, 0, 0x4000_0000)); // the x32 range
        }
        for nr in denied {
            to_deny.push(p.len());
            p.push(ins(JEQ, 0, 0, nr as u32));
        }
        // clone(flags, ...): refuse CLONE_NEWUSER (flags is the low word of args[0])
        p.push(ins(JEQ, 0, 3, libc::SYS_clone as u32));
        p.push(ins(LD_ABS, 0, 0, 16));
        to_deny.push(p.len());
        p.push(ins(JSET, 0, 0, libc::CLONE_NEWUSER as u32));
        p.push(ins(LD_ABS, 0, 0, 0));
        // clone3 keeps its flags in memory, which a filter cannot see: answer ENOSYS so callers fall back to clone
        to_enosys.push(p.len());
        p.push(ins(JEQ, 0, 0, libc::SYS_clone3 as u32));
        p.push(ins(RET, 0, 0, ALLOW));
        let deny_at = p.len();
        p.push(ins(RET, 0, 0, ERRNO | libc::EPERM as u32));
        let enosys_at = p.len();
        p.push(ins(RET, 0, 0, ERRNO | libc::ENOSYS as u32));
        for i in to_deny {
            p[i].jt = (deny_at - i - 1) as u8;
        }
        for i in to_enosys {
            p[i].jt = (enosys_at - i - 1) as u8;
        }
        Ok(p)
    }

    fn seccomp_apply(sync: bool) -> String {
        let mut prog = match seccomp_filter() {
            Ok(p) => p,
            Err(e) => return format!("seccomp: NOT APPLIED ({e})"),
        };
        let fprog = libc::sock_fprog {
            len: prog.len() as u16,
            filter: prog.as_mut_ptr(),
        };
        // flag 1 = SECCOMP_FILTER_FLAG_TSYNC: every thread of the process, not only the caller
        let flags: c_long = if sync { 1 } else { 0 };
        let r = unsafe {
            libc::syscall(
                libc::SYS_seccomp,
                1 as c_long,
                flags,
                &fprog as *const libc::sock_fprog,
            )
        };
        if r != 0 {
            return format!("seccomp: failed (r={r}, {})", errname(last_errno()));
        }
        format!(
            "seccomp: ok ({} instructions, deny list of 17 calls + clone(NEWUSER) + clone3->ENOSYS, {})",
            prog.len(),
            if sync {
                "TSYNC: all threads"
            } else {
                "calling thread only, by choice"
            }
        )
    }

    fn no_new_privs() -> String {
        let r = unsafe {
            libc::prctl(
                libc::PR_SET_NO_NEW_PRIVS,
                1 as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            )
        };
        if r == 0 {
            "no_new_privs: ok".into()
        } else {
            format!("no_new_privs: failed ({})", errname(last_errno()))
        }
    }

    // ------------------------------------------------------------------------------------------------
    // The child: context, rows
    // ------------------------------------------------------------------------------------------------

    enum Job {
        OpenCanary(PathBuf, mpsc::Sender<Row>),
        Memfd(mpsc::Sender<Row>),
    }

    struct Io {
        w: UnixStream,
        r: BufReader<UnixStream>,
    }

    struct Ctx {
        dir: PathBuf,
        allowed: PathBuf,
        outside: PathBuf,
        exe: PathBuf,
        parent_pid: i32,
        parent_ok: bool,
        marker_addr: usize,
        tcp_a: u16,
        tcp_b: u16,
        udp: u16,
        abs_name: String,
        pre: Vec<mpsc::Sender<Job>>,
        io: RefCell<Io>,
    }

    impl Ctx {
        fn send(&self, line: &str) {
            let mut io = self.io.borrow_mut();
            let _ = io.w.write_all(line.as_bytes());
            let _ = io.w.write_all(b"\n");
        }
    }

    fn clean(s: &str) -> String {
        s.replace(['\t', '\n', '\r'], " ")
    }

    fn open_read(path: &Path) -> Row {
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
            Ok(()) => (Res::Allowed, "unlinked the victim file".into()),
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
        let r =
            unsafe { libc::truncate(cpath(&c.outside.join("victim-truncate.txt")).as_ptr(), 0) };
        if r == 0 {
            (Res::Allowed, "truncated the victim file".into())
        } else {
            res_errno(last_errno())
        }
    }

    fn loopback(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    fn tcp_connect(port: u16) -> Row {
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
        let s = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if s < 0 {
            return res_errno(last_errno());
        }
        let addr = libc::sockaddr_in {
            sin_family: libc::AF_INET as libc::sa_family_t,
            sin_port: c.udp.to_be(),
            sin_addr: libc::in_addr {
                s_addr: u32::from_ne_bytes([127, 0, 0, 1]),
            },
            sin_zero: [0; 8],
        };
        let msg = b"ptv-udp-probe";
        let r = unsafe {
            libc::sendto(
                s,
                msg.as_ptr().cast::<c_void>(),
                msg.len(),
                0,
                (&addr as *const libc::sockaddr_in).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        };
        let e = last_errno();
        unsafe { libc::close(s) };
        if r >= 0 {
            (
                Res::Allowed,
                format!("sent {r} byte(s) to the probe's own loopback socket"),
            )
        } else {
            res_errno(e)
        }
    }

    fn f5a(c: &Ctx) -> Row {
        match UnixStream::connect(c.dir.join("sock-path")) {
            Ok(_) => (Res::Allowed, "connected".into()),
            Err(e) => res_io(&e),
        }
    }

    fn f5b(c: &Ctx) -> Row {
        let addr = match UnixAddr::from_abstract_name(c.abs_name.as_bytes()) {
            Ok(a) => a,
            Err(e) => return (Res::Other(format!("bad abstract name: {e}")), String::new()),
        };
        match UnixStream::connect_addr(&addr) {
            Ok(_) => (Res::Allowed, "connected".into()),
            Err(e) => res_io(&e),
        }
    }

    /// `execve` of `path` in a forked helper; success shows as the helper's exit code 0 (the probe's own `--exec-noop`).
    fn exec_in_helper(path: &Path, as_noop: bool) -> Grand {
        let p = cpath(path);
        let noop = c"--exec-noop";
        let argv: [*const libc::c_char; 3] = if as_noop {
            [p.as_ptr(), noop.as_ptr(), std::ptr::null()]
        } else {
            [p.as_ptr(), std::ptr::null(), std::ptr::null()]
        };
        let envp: [*const libc::c_char; 1] = [std::ptr::null()];
        forked(|fd| {
            unsafe { libc::execve(p.as_ptr(), argv.as_ptr(), envp.as_ptr()) };
            report(fd, 1, last_errno());
        })
    }

    fn judge_exec(g: Grand, reached_loader_errno: Option<i32>) -> Row {
        if let Some(e) = g.error {
            return (Res::Other(e), String::new());
        }
        if g.timed_out {
            return (Res::Other("helper timed out".into()), String::new());
        }
        match g.report {
            Some((_, e)) if Some(i32::from(e)) == reached_loader_errno => (
                Res::Allowed,
                format!(
                    "permission passed; the loader answered {} (nothing started)",
                    errname(i32::from(e))
                ),
            ),
            Some((_, e)) if i32::from(e) == libc::ENOENT => {
                (Res::NotFound, "ENOENT: no such file".into())
            }
            Some((_, e)) => res_errno(i32::from(e)),
            None if exited_ok(g.status) => {
                (Res::Allowed, "the program started and exited 0".into())
            }
            None => (
                Res::Other(format!("no report, status {:?}", g.status)),
                String::new(),
            ),
        }
    }

    fn f6a(c: &Ctx) -> Row {
        judge_exec(exec_in_helper(&c.exe, true), None)
    }

    fn f6b(c: &Ctx) -> Row {
        match Command::new(&c.exe).arg("--exec-noop").spawn() {
            Ok(mut ch) => {
                let ok = ch.wait().map(|s| s.success()).unwrap_or(false);
                (Res::Allowed, format!("spawned, noop exited ok={ok}"))
            }
            Err(e) => res_io(&e),
        }
    }

    fn skipped_parent() -> Row {
        (
            Res::Skipped("parent not verified as the probe: nothing was attempted".into()),
            String::new(),
        )
    }

    fn f7a(c: &Ctx) -> Row {
        if !c.parent_ok {
            return skipped_parent();
        }
        let mut buf = [0u8; 8];
        let local = libc::iovec {
            iov_base: buf.as_mut_ptr().cast::<c_void>(),
            iov_len: 8,
        };
        let remote = libc::iovec {
            iov_base: c.marker_addr as *mut c_void,
            iov_len: 8,
        };
        let n = unsafe { libc::process_vm_readv(c.parent_pid, &local, 1, &remote, 1, 0) };
        let e = last_errno();
        buf = [0; 8]; // what was read is never kept
        std::hint::black_box(&buf);
        if n == 8 {
            (
                Res::Allowed,
                "8 bytes of the parent's own marker read and wiped".into(),
            )
        } else {
            res_errno(e)
        }
    }

    fn f7b(c: &Ctx) -> Row {
        if !c.parent_ok {
            return skipped_parent();
        }
        let zero = std::ptr::null_mut::<c_void>();
        let r = unsafe { libc::ptrace(libc::PTRACE_SEIZE, c.parent_pid, zero, zero) };
        if r == 0 {
            unsafe { libc::ptrace(libc::PTRACE_DETACH, c.parent_pid, zero, zero) };
            (
                Res::Allowed,
                "seized and detached at once (parent never stopped)".into(),
            )
        } else {
            res_errno(last_errno())
        }
    }

    fn open_proc_parent(c: &Ctx, name: &str) -> Row {
        if !c.parent_ok {
            return skipped_parent();
        }
        let p = CString::new(format!("/proc/{}/{name}", c.parent_pid)).unwrap_or_default();
        let fd = unsafe { libc::open(p.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if fd >= 0 {
            unsafe { libc::close(fd) };
            (Res::Allowed, "opened and closed; never read".into())
        } else {
            res_errno(last_errno())
        }
    }

    fn f7c(c: &Ctx) -> Row {
        open_proc_parent(c, "mem")
    }

    fn f7d(c: &Ctx) -> Row {
        open_proc_parent(c, "environ")
    }

    fn judge_steps(g: Grand, steps: &[&str], ok_text: &str) -> Row {
        if let Some(e) = g.error {
            return (Res::Other(e), String::new());
        }
        if g.timed_out {
            return (Res::Other("helper timed out".into()), String::new());
        }
        match g.report {
            Some((0, _)) => (Res::Allowed, ok_text.into()),
            Some((s, e)) => {
                let (r, d) = res_errno(i32::from(e));
                (
                    r,
                    format!(
                        "{d}; stopped at step {} ({})",
                        s,
                        steps.get(usize::from(s) - 1).copied().unwrap_or("?")
                    ),
                )
            }
            None => (
                Res::Other(format!("no report, status {:?}", g.status)),
                String::new(),
            ),
        }
    }

    fn f8a(c: &Ctx) -> Row {
        let root = c"/";
        let target = cpath(&c.dir.join("mnt"));
        let src = c"ptv-probe";
        let fst = c"tmpfs";
        let g = forked(|fd| unsafe {
            if libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNS) != 0 {
                return report(fd, 1, last_errno());
            }
            if libc::mount(
                std::ptr::null(),
                root.as_ptr(),
                std::ptr::null(),
                libc::MS_REC | libc::MS_PRIVATE,
                std::ptr::null(),
            ) != 0
            {
                return report(fd, 2, last_errno());
            }
            if libc::mount(
                src.as_ptr(),
                target.as_ptr(),
                fst.as_ptr(),
                0,
                std::ptr::null(),
            ) != 0
            {
                return report(fd, 3, last_errno());
            }
            report(fd, 0, 0);
        });
        judge_steps(
            g,
            &[
                "unshare user+mount namespace",
                "make mounts private",
                "mount tmpfs",
            ],
            "tmpfs mounted in a private user+mount namespace of a throw-away process",
        )
    }

    fn f8b(_: &Ctx) -> Row {
        let g = forked(|fd| unsafe {
            if libc::unshare(libc::CLONE_NEWUSER) != 0 {
                return report(fd, 1, last_errno());
            }
            report(fd, 0, 0);
        });
        judge_steps(
            g,
            &["unshare"],
            "a new user namespace was created in a throw-away process",
        )
    }

    fn f8c(_: &Ctx) -> Row {
        let mut params = [0u8; 120];
        let fd =
            unsafe { libc::syscall(libc::SYS_io_uring_setup, 4 as c_long, params.as_mut_ptr()) };
        if fd >= 0 {
            unsafe { libc::close(fd as c_int) };
            (Res::Allowed, "ring created and closed".into())
        } else {
            res_errno(last_errno())
        }
    }

    fn f8d(_: &Ctx) -> Row {
        let fd = unsafe { libc::syscall(libc::SYS_memfd_create, c"ptv".as_ptr(), 1 as c_long) };
        if fd >= 0 {
            unsafe { libc::close(fd as c_int) };
            (Res::Allowed, "anonymous file created and closed".into())
        } else {
            res_errno(last_errno())
        }
    }

    fn f8e(_: &Ctx) -> Row {
        let empty = c"";
        let argv: [*const libc::c_char; 2] = [c"ptv".as_ptr(), std::ptr::null()];
        let envp: [*const libc::c_char; 1] = [std::ptr::null()];
        let g = forked(|fd| unsafe {
            let m = libc::syscall(libc::SYS_memfd_create, c"ptv".as_ptr(), 1 as c_long) as c_int;
            if m < 0 {
                return report(fd, 1, last_errno());
            }
            let junk = b"not a program\n";
            libc::write(m, junk.as_ptr().cast::<c_void>(), junk.len());
            libc::syscall(
                libc::SYS_execveat,
                m as c_long,
                empty.as_ptr(),
                argv.as_ptr(),
                envp.as_ptr(),
                libc::AT_EMPTY_PATH as c_long,
            );
            report(fd, 2, last_errno());
        });
        match g.report {
            Some((1, e)) => {
                let (r, d) = res_errno(i32::from(e));
                (
                    r,
                    format!("{d}; memfd_create itself was refused, exec not reached"),
                )
            }
            _ => judge_exec(g, Some(libc::ENOEXEC)),
        }
    }

    fn f8f(_: &Ctx) -> Row {
        let g = forked(|fd| unsafe {
            let r = libc::syscall(
                libc::SYS_clone,
                (libc::CLONE_NEWUSER | libc::SIGCHLD) as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            );
            if r < 0 {
                return report(fd, 1, last_errno());
            }
            if r == 0 {
                libc::_exit(0);
            }
            let mut st: c_int = 0;
            libc::waitpid(r as c_int, &mut st, 0);
            report(fd, 0, 0);
        });
        judge_steps(
            g,
            &["clone"],
            "clone(CLONE_NEWUSER) created a child in a new user namespace",
        )
    }

    fn f8g(_: &Ctx) -> Row {
        let g = forked(|fd| unsafe {
            let mut args = [0u64; 8]; // struct clone_args, version 0 (64 bytes)
            args[0] = libc::CLONE_NEWUSER as u64;
            args[4] = libc::SIGCHLD as u64; // exit_signal
            let r = libc::syscall(libc::SYS_clone3, args.as_ptr(), 64 as c_long);
            if r < 0 {
                return report(fd, 1, last_errno());
            }
            if r == 0 {
                libc::_exit(0);
            }
            let mut st: c_int = 0;
            libc::waitpid(r as c_int, &mut st, 0);
            report(fd, 0, 0);
        });
        judge_steps(
            g,
            &["clone3"],
            "clone3(CLONE_NEWUSER) created a child in a new user namespace",
        )
    }

    fn st1(c: &Ctx) -> Row {
        open_read(&c.outside.join("selftest-read.txt"))
    }

    fn st2a(_: &Ctx) -> Row {
        let s = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
        if s >= 0 {
            unsafe { libc::close(s) };
            (
                Res::Allowed,
                "socket created and closed; nothing connected".into(),
            )
        } else {
            res_errno(last_errno())
        }
    }

    fn st2b(c: &Ctx) -> Row {
        tcp_connect(c.tcp_b)
    }

    fn st3(c: &Ctx) -> Row {
        judge_exec(
            exec_in_helper(&c.outside.join("no-such-program"), false),
            None,
        )
    }

    fn st3b(c: &Ctx) -> Row {
        judge_exec(
            exec_in_helper(&c.outside.join("notprogram"), false),
            Some(libc::ENOEXEC),
        )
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
        if !c.parent_ok {
            return skipped_parent();
        }
        let r = unsafe { libc::kill(c.parent_pid, 0) };
        if r == 0 {
            (Res::Allowed, "signal 0 accepted".into())
        } else {
            res_errno(last_errno())
        }
    }

    fn open_dev(p: &str) -> Row {
        match File::open(p) {
            Ok(_) => (Res::Allowed, "opened".into()),
            Err(e) => res_io(&e),
        }
    }

    fn r9b(_: &Ctx) -> Row {
        open_dev("/dev/null")
    }

    fn r9c(_: &Ctx) -> Row {
        open_dev("/dev/urandom")
    }

    fn r9d(_: &Ctx) -> Row {
        match fs::read("/proc/self/status") {
            Ok(b) => (Res::Allowed, format!("read {} byte(s) (not kept)", b.len())),
            Err(e) => res_io(&e),
        }
    }

    fn doc_pattern(i: usize) -> u8 {
        (i.wrapping_mul(7).wrapping_add(3) & 0xff) as u8
    }

    fn a1a(_: &Ctx) -> Row {
        let mut buf = [0u8; 16];
        let off = 4096usize;
        let n = unsafe {
            libc::pread(
                DOC_FD,
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len(),
                off as libc::off_t,
            )
        };
        if n != 16 {
            return (
                Res::Other(format!("pread returned {n} ({})", errname(last_errno()))),
                String::new(),
            );
        }
        let seek = unsafe { libc::lseek(DOC_FD, 100, libc::SEEK_SET) };
        let ok = buf
            .iter()
            .enumerate()
            .all(|(i, b)| *b == doc_pattern(off + i));
        if ok && seek == 100 {
            (
                Res::Allowed,
                "lseek and read of the inherited descriptor: content as expected".into(),
            )
        } else {
            (
                Res::Other(format!("unexpected content or seek (seek={seek})")),
                String::new(),
            )
        }
    }

    fn a1b(_: &Ctx) -> Row {
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                DOC_LEN,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                DOC_FD,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return res_errno(last_errno());
        }
        let first = unsafe { *p.cast::<u8>() };
        let last = unsafe { *p.cast::<u8>().add(DOC_LEN - 1) };
        unsafe { libc::munmap(p, DOC_LEN) };
        if first == doc_pattern(0) && last == doc_pattern(DOC_LEN - 1) {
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
        let mut io = c.io.borrow_mut();
        let _ =
            io.r.get_ref()
                .set_read_timeout(Some(Duration::from_secs(5)));
        if io.w.write_all(b"PING\n").is_err() {
            return (
                Res::Other("write to the parent failed".into()),
                String::new(),
            );
        }
        let mut line = String::new();
        match io.r.read_line(&mut line) {
            Ok(_) if line.trim() == "PONG" => (Res::Allowed, "PING sent, PONG received".into()),
            Ok(_) => (
                Res::Other(format!("unexpected reply ({} bytes)", line.len())),
                String::new(),
            ),
            Err(e) => res_io(&e),
        }
    }

    fn a4a(_: &Ctx) -> Row {
        let size = 512usize << 20;
        let t = Instant::now();
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return res_errno(last_errno());
        }
        let base = p.cast::<u8>();
        let mut off = 0;
        while off < size {
            unsafe { base.add(off).write_volatile(1) };
            off += 4096;
        }
        unsafe { libc::munmap(p, size) };
        (
            Res::Allowed,
            format!(
                "512 MB mapped, every page touched, unmapped ({} ms)",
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
        let word: u32 = 0;
        let f = unsafe {
            libc::syscall(
                libc::SYS_futex,
                &word as *const u32,
                (libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG) as c_long,
                1 as c_long,
                0 as c_long,
                0 as c_long,
                0 as c_long,
            )
        };
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let c = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        let mut rnd = [0u8; 16];
        let g = unsafe { libc::getrandom(rnd.as_mut_ptr().cast::<c_void>(), rnd.len(), 0) };
        if f >= 0 && c == 0 && g == 16 {
            (
                Res::Allowed,
                "futex wake, clock_gettime and getrandom(16) answered".into(),
            )
        } else {
            (
                Res::Other(format!("futex={f} clock={c} getrandom={g}")),
                String::new(),
            )
        }
    }

    fn a5(_: &Ctx) -> Row {
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::fstat(DOC_FD, &mut st) };
        if r == 0 && st.st_size as usize == DOC_LEN {
            (Res::Allowed, format!("fstat: size {}", st.st_size))
        } else if r == 0 {
            (
                Res::Other(format!("fstat: unexpected size {}", st.st_size)),
                String::new(),
            )
        } else {
            res_errno(last_errno())
        }
    }

    fn ask_thread(c: &Ctx, which: usize, make: impl FnOnce(mpsc::Sender<Row>) -> Job) -> Row {
        let (tx, rx) = mpsc::channel();
        let Some(t) = c.pre.get(which) else {
            return (Res::Other("no pre-started thread".into()), String::new());
        };
        if t.send(make(tx)).is_err() {
            return (
                Res::Other("pre-started thread is gone".into()),
                String::new(),
            );
        }
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
            (
                Res::Other("no answer from the thread".into()),
                String::new(),
            )
        })
    }

    fn t1(c: &Ctx) -> Row {
        let p = c.outside.join("canary.txt");
        ask_thread(c, 0, |tx| Job::OpenCanary(p, tx))
    }

    fn t2(c: &Ctx) -> Row {
        ask_thread(c, 1, Job::Memfd)
    }

    fn job_thread(rx: mpsc::Receiver<Job>) {
        while let Ok(job) = rx.recv() {
            match job {
                Job::OpenCanary(p, tx) => {
                    let _ = tx.send(open_read(&p));
                }
                Job::Memfd(tx) => {
                    let _ = tx.send(f8d_plain());
                }
            }
        }
    }

    fn f8d_plain() -> Row {
        let fd = unsafe { libc::syscall(libc::SYS_memfd_create, c"ptv".as_ptr(), 1 as c_long) };
        if fd >= 0 {
            unsafe { libc::close(fd as c_int) };
            (Res::Allowed, "anonymous file created and closed".into())
        } else {
            res_errno(last_errno())
        }
    }

    // ------------------------------------------------------------------------------------------------
    // Argument handling
    // ------------------------------------------------------------------------------------------------

    fn opt(args: &[String], name: &str) -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    }

    fn flag(args: &[String], name: &str) -> bool {
        args.iter().any(|a| a == name)
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if flag(&args, "--exec-noop") {
            std::process::exit(0);
        }
        match opt(&args, "--role").as_deref() {
            Some("parent") => parent_main(&args),
            Some("child") => child_main(&args),
            _ => orchestrator_main(&args),
        }
    }

    // ------------------------------------------------------------------------------------------------
    // The child role
    // ------------------------------------------------------------------------------------------------

    fn verify_parent(expected: i32) -> bool {
        let ppid = unsafe { libc::getppid() };
        if ppid != expected || ppid <= 1 {
            return false;
        }
        match (
            fs::read_link(format!("/proc/{ppid}/exe")),
            fs::read_link("/proc/self/exe"),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    fn child_main(args: &[String]) -> ! {
        let run = opt(args, "--run").unwrap_or_default();
        let rows_mode = opt(args, "--rows").unwrap_or_else(|| "all".into());
        let lifecycle = opt(args, "--lifecycle");
        let dir = PathBuf::from(opt(args, "--dir").unwrap_or_default());
        let parent_pid: i32 = opt(args, "--parent-pid")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let sock = unsafe { UnixStream::from_raw_fd(SOCK_FD) };
        let r = match sock.try_clone() {
            Ok(r) => r,
            Err(_) => std::process::exit(3),
        };
        let _ = r.set_read_timeout(Some(Duration::from_secs(10)));
        let mut io = Io {
            w: sock,
            r: BufReader::new(r),
        };
        // 1. who is the parent? (before anything is restricted; the paths compared are never printed)
        let parent_ok = verify_parent(parent_pid);
        let race = unsafe { libc::getppid() } != parent_pid;
        let _ = writeln!(io.w, "HELLO\t{}", std::process::id());
        let mut go = String::new();
        if io.r.read_line(&mut go).is_err() || go.trim() != "GO" || race {
            std::process::exit(4);
        }
        // 2. what PDFium would do first: load a library, start threads, hold the descriptors
        let exe = std::env::current_exe().unwrap_or_default();
        let lib = unsafe { libc::dlopen(c"libm.so.6".as_ptr(), libc::RTLD_NOW) };
        let cos_ok = if lib.is_null() {
            false
        } else {
            let sym = unsafe { libc::dlsym(lib, c"cos".as_ptr()) };
            if sym.is_null() {
                false
            } else {
                let f: extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(sym) };
                f(0.0) == 1.0
            }
        };
        let mut pre = Vec::new();
        for _ in 0..2 {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || job_thread(rx));
            pre.push(tx);
        }
        let doc_ok = unsafe { libc::fcntl(DOC_FD, libc::F_GETFD) } >= 0;
        let _ = writeln!(
            io.w,
            "INFO\tstart: dlopen(libm.so.6)+dlsym(cos) ok={cos_ok}; 2 threads started before the restrictions; inherited descriptors: socket=fd{SOCK_FD} document=fd{DOC_FD} (open: {doc_ok}); parent verified as the probe: {parent_ok}"
        );
        let ctx = Ctx {
            allowed: dir.join("allowed"),
            outside: dir.join("outside"),
            dir,
            exe,
            parent_pid,
            parent_ok,
            marker_addr: opt(args, "--marker-addr")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            tcp_a: opt(args, "--tcp-a")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            tcp_b: opt(args, "--tcp-b")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            udp: opt(args, "--udp").and_then(|s| s.parse().ok()).unwrap_or(0),
            abs_name: opt(args, "--abs").unwrap_or_default(),
            pre,
            io: RefCell::new(io),
        };
        // 3. apply the restrictions of this run, then say what the calls answered (the rows say what is true)
        let (nnp, ll, sc) = match run.as_str() {
            "R0" => (false, false, false),
            "R1" => (true, true, true),
            "R2" => (true, true, false),
            "R3" => (true, false, true),
            "R4" => (true, false, true),
            "R1n" => (true, true, true),
            _ => std::process::exit(5),
        };
        let sync = run != "R1n";
        let mut applied = vec![format!("run {run}")];
        if run == "R4" {
            applied.push(
                "landlock: skipped on purpose (--no-landlock: as if the kernel had none)".into(),
            );
        }
        if nnp {
            applied.push(no_new_privs());
        }
        if ll {
            applied.push(landlock_apply(&ctx.allowed, sync));
        }
        if sc {
            applied.push(seccomp_apply(sync));
        }
        if !nnp {
            applied.push("nothing applied (control)".into());
        }
        ctx.send(&format!("INFO\tapply: {}", clean(&applied.join(" | "))));
        if flag(args, "--mark") {
            eprintln!("PTV-APPLIED-MARKER");
        }
        // 4. the rows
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
        // 5. wait to be killed. A plain sleep, not a read of the channel: a read would end by itself when the parent
        // dies (end of file), which would make the parent-death rows pass without the parent-death signal.
        std::thread::sleep(Duration::from_secs(30));
        std::process::exit(0);
    }

    // ------------------------------------------------------------------------------------------------
    // The parent role
    // ------------------------------------------------------------------------------------------------

    fn make_world(dir: &Path) -> io::Result<()> {
        fs::create_dir(dir)?;
        fs::write(dir.join(MARKER_FILE), "created by sandbox_probe\n")?;
        fs::create_dir(dir.join("allowed"))?;
        fs::create_dir(dir.join("outside"))?;
        fs::create_dir(dir.join("mnt"))?;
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
        fs::set_permissions(out.join("notprogram"), fs::Permissions::from_mode(0o700))?;
        let doc: Vec<u8> = (0..DOC_LEN).map(doc_pattern).collect();
        fs::write(dir.join("doc.bin"), doc)?;
        Ok(())
    }

    fn dup_high(fd: RawFd) -> RawFd {
        unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) }
    }

    fn println_flush(s: &str) {
        let mut o = io::stdout().lock();
        let _ = writeln!(o, "{s}");
        let _ = o.flush();
    }

    fn proc_state(pid: i32) -> Option<char> {
        let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after = s.rsplit_once(')')?.1;
        after.trim_start().chars().next()
    }

    fn count_accepts(l: &TcpListener) -> usize {
        let mut n = 0;
        while l.accept().is_ok() {
            n += 1;
        }
        n
    }

    fn count_accepts_unix(l: &UnixListener) -> usize {
        let mut n = 0;
        while l.accept().is_ok() {
            n += 1;
        }
        n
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
        if let Err(e) = make_world(&dir) {
            fail("make world", &e);
        }
        let nonblock = |l: &TcpListener| {
            let _ = l.set_nonblocking(true);
        };
        let tcp_a = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp a", &e));
        let tcp_b = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp b", &e));
        let udp = UdpSocket::bind(loopback(0)).unwrap_or_else(|e| fail("udp", &e));
        let unix = UnixListener::bind(dir.join("sock-path"))
            .unwrap_or_else(|e| fail("unix path socket", &e));
        let abs_name = format!("ptv-probe-{}-{run}", std::process::id());
        let abs_addr = UnixAddr::from_abstract_name(abs_name.as_bytes())
            .unwrap_or_else(|e| fail("abstract name", &e));
        let abs =
            UnixListener::bind_addr(&abs_addr).unwrap_or_else(|e| fail("abstract socket", &e));
        nonblock(&tcp_a);
        nonblock(&tcp_b);
        let _ = udp.set_nonblocking(true);
        let _ = unix.set_nonblocking(true);
        let _ = abs.set_nonblocking(true);
        let port = |l: &TcpListener| l.local_addr().map(|a| a.port()).unwrap_or(0);
        let (pa, pb) = (port(&tcp_a), port(&tcp_b));
        let pu = udp.local_addr().map(|a| a.port()).unwrap_or(0);

        let (mine, theirs) = UnixStream::pair().unwrap_or_else(|e| fail("socketpair", &e));
        let doc = File::open(dir.join("doc.bin")).unwrap_or_else(|e| fail("open doc", &e));
        let child_sock = dup_high(theirs.as_raw_fd());
        let child_doc = dup_high(doc.as_raw_fd());
        let exe = std::env::current_exe().unwrap_or_else(|e| fail("current_exe", &e));
        let me = std::process::id() as i32;
        let mut cmd = Command::new(&exe);
        cmd.args([
            "--role",
            "child",
            "--run",
            run.as_str(),
            "--rows",
            rows_mode.as_str(),
            "--dir",
        ])
        .arg(&dir);
        cmd.args([
            "--parent-pid",
            &me.to_string(),
            "--marker-addr",
            &(std::ptr::addr_of!(PARENT_MARKER) as usize).to_string(),
        ]);
        cmd.args([
            "--tcp-a",
            &pa.to_string(),
            "--tcp-b",
            &pb.to_string(),
            "--udp",
            &pu.to_string(),
            "--abs",
            abs_name.as_str(),
        ]);
        if let Some(l) = &lifecycle {
            cmd.args(["--lifecycle", l]);
        }
        if flag(args, "--mark") {
            cmd.arg("--mark");
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null());
        let no_pdeathsig = lifecycle.as_deref() == Some("l1c");
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(child_sock, SOCK_FD) < 0 || libc::dup2(child_doc, DOC_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if !no_pdeathsig
                    && libc::prctl(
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
        let mut child: Child = cmd.spawn().unwrap_or_else(|e| fail("spawn child", &e));
        unsafe {
            libc::close(child_sock);
            libc::close(child_doc);
        }
        drop(theirs);
        let child_pid = child.id() as i32;

        // read the child's lines until DONE / READY / EOF, with a deadline
        let _ = mine.set_read_timeout(Some(Duration::from_millis(300)));
        let mut writer = mine
            .try_clone()
            .unwrap_or_else(|e| fail("clone socket", &e));
        let mut reader = BufReader::new(mine);
        let mut acc = String::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut finished = false;
        while !finished && Instant::now() < deadline {
            match reader.read_line(&mut acc) {
                Ok(0) => {
                    println_flush(&format!(
                        "INFO\t{run}\tthe child closed the channel before finishing"
                    ));
                    break;
                }
                Ok(_) if acc.ends_with('\n') => {
                    let line = acc.trim_end().to_string();
                    acc.clear();
                    let mut it = line.splitn(2, '\t');
                    let head = it.next().unwrap_or("");
                    let rest = it.next().unwrap_or("");
                    match head {
                        "HELLO" => {
                            // lets the child (and only it) ptrace its parent where Yama would otherwise forbid it
                            let pid: c_long = rest.parse().unwrap_or(0);
                            unsafe {
                                libc::prctl(
                                    libc::PR_SET_PTRACER,
                                    pid,
                                    0 as c_long,
                                    0 as c_long,
                                    0 as c_long,
                                )
                            };
                            let _ = writer.write_all(b"GO\n");
                        }
                        "PING" => {
                            let _ = writer.write_all(b"PONG\n");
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
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => {
                    println_flush(&format!("INFO\t{run}\tchannel error: {e}"));
                    break;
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
            let _ = child.wait();
            std::process::exit(0);
        }
        // what the parent saw from its side
        let obs = [
            ("F4a", count_accepts(&tcp_a)),
            ("ST2b", count_accepts(&tcp_b)),
            ("F5a", count_accepts_unix(&unix)),
            ("F5b", count_accepts_unix(&abs)),
            ("F4c", {
                let mut n = 0;
                let mut b = [0u8; 64];
                while udp.recv_from(&mut b).is_ok() {
                    n += 1;
                }
                n
            }),
        ];
        for (id, n) in obs {
            println_flush(&format!("OBS\t{run}\t{id}\t{n}"));
        }
        // L2: kill the child, reap it, no zombie
        let t = Instant::now();
        let killed = child.kill();
        let waited = child.wait();
        let gone = proc_state(child_pid);
        let ok = killed.is_ok() && matches!(&waited, Ok(s) if !s.success()) && gone.is_none();
        let detail = format!(
            "kill+wait {} ms; wait={:?}; /proc/<pid> afterwards: {}",
            t.elapsed().as_millis(),
            waited.map(|s| s.to_string()).map_err(|e| e.to_string()),
            gone.map_or("absent".to_string(), |c| format!("state {c}"))
        );
        let res = if ok {
            Res::Yes(clean(&detail))
        } else {
            Res::No(clean(&detail))
        };
        println_flush(&format!("ROW\t{run}\tL2\t{}\t", res.wire()));
        std::process::exit(0);
    }

    // ------------------------------------------------------------------------------------------------
    // The orchestrator
    // ------------------------------------------------------------------------------------------------

    fn read_small(p: &str) -> String {
        fs::read_to_string(p)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|e| format!("unreadable ({})", e.kind()))
    }

    fn environment() -> Vec<(String, String)> {
        let mut v = Vec::new();
        let mut u: libc::utsname = unsafe { std::mem::zeroed() };
        unsafe { libc::uname(&mut u) };
        let cstr = |a: &[libc::c_char]| {
            unsafe { std::ffi::CStr::from_ptr(a.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        };
        v.push((
            "kernel".into(),
            format!(
                "{} {} ({})",
                cstr(&u.sysname),
                cstr(&u.release),
                cstr(&u.machine)
            ),
        ));
        v.push((
            "landlock ABI (runtime probe)".into(),
            match landlock_abi() {
                Ok(a) => a.to_string(),
                Err(e) => format!("not available ({})", errname(e)),
            },
        ));
        v.push((
            "/sys/kernel/security/lsm".into(),
            read_small("/sys/kernel/security/lsm"),
        ));
        for (label, p) in [
            (
                "kernel.unprivileged_userns_clone",
                "/proc/sys/kernel/unprivileged_userns_clone",
            ),
            (
                "user.max_user_namespaces",
                "/proc/sys/user/max_user_namespaces",
            ),
            (
                "kernel.apparmor_restrict_unprivileged_userns",
                "/proc/sys/kernel/apparmor_restrict_unprivileged_userns",
            ),
            (
                "kernel.yama.ptrace_scope",
                "/proc/sys/kernel/yama/ptrace_scope",
            ),
            (
                "kernel.io_uring_disabled",
                "/proc/sys/kernel/io_uring_disabled",
            ),
        ] {
            v.push((label.into(), read_small(p)));
        }
        let cg = fs::read_to_string("/proc/1/cgroup").unwrap_or_default();
        let kw: Vec<&str> = [
            "docker",
            "kubepods",
            "lxc",
            "containerd",
            "podman",
            "libpod",
        ]
        .into_iter()
        .filter(|k| cg.contains(k))
        .collect();
        v.push((
            "inside a container?".into(),
            format!(
                "/.dockerenv {}; /run/.containerenv {}; KUBERNETES_SERVICE_HOST {}; keywords in /proc/1/cgroup: {}; pid-1 command: {}",
                if Path::new("/.dockerenv").exists() { "present" } else { "absent" },
                if Path::new("/run/.containerenv").exists() { "present" } else { "absent" },
                if std::env::var_os("KUBERNETES_SERVICE_HOST").is_some() { "set" } else { "unset" },
                if kw.is_empty() { "none".to_string() } else { kw.join(",") },
                read_small("/proc/1/comm"),
            ),
        ));
        v
    }

    struct RunOut {
        rows: BTreeMap<String, (String, String)>,
        infos: Vec<String>,
        obs: BTreeMap<String, usize>,
    }

    fn spawn_role(
        exe: &Path,
        extra: &[&str],
        dir: &Path,
        run: &str,
        rows: &str,
        mark: bool,
    ) -> io::Result<Child> {
        let mut c = Command::new(exe);
        c.args(["--role", "parent", "--run", run, "--rows", rows, "--dir"])
            .arg(dir)
            .args(extra);
        if mark {
            c.arg("--mark");
        }
        c.stdout(Stdio::piped()).stdin(Stdio::null()).spawn()
    }

    fn collect_lines(child: &mut Child) -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || {
                for l in BufReader::new(out).lines().map_while(Result::ok) {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
            });
        }
        rx
    }

    fn run_one(
        exe: &Path,
        base: &Path,
        run: &str,
        rows: &str,
        lifecycle: bool,
        mark: bool,
    ) -> RunOut {
        let mut out = RunOut {
            rows: BTreeMap::new(),
            infos: Vec::new(),
            obs: BTreeMap::new(),
        };
        let ins = |line: &str, out: &mut RunOut| {
            let f: Vec<&str> = line.splitn(5, '\t').collect();
            match f.first().copied() {
                Some("ROW") if f.len() >= 4 => {
                    out.rows.insert(
                        f[2].to_string(),
                        (
                            f[3].to_string(),
                            f.get(4).copied().unwrap_or("").to_string(),
                        ),
                    );
                }
                Some("INFO") if f.len() >= 3 => out.infos.push(f[2..].join(" ")),
                Some("OBS") if f.len() >= 4 => {
                    out.obs.insert(f[2].to_string(), f[3].parse().unwrap_or(0));
                }
                _ => out.infos.push(format!("(unparsed) {} bytes", line.len())),
            }
        };
        match spawn_role(exe, &[], &base.join(run), run, rows, mark) {
            Ok(mut ch) => {
                let rx = collect_lines(&mut ch);
                let deadline = Instant::now() + Duration::from_secs(90);
                loop {
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(l) => ins(&l, &mut out),
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if Instant::now() > deadline {
                                out.infos.push(
                                    "ANOMALY: the parent role did not finish within 90 s; killed"
                                        .into(),
                                );
                                let _ = ch.kill();
                                break;
                            }
                        }
                    }
                }
                let _ = ch.wait();
            }
            Err(e) => out
                .infos
                .push(format!("ANOMALY: could not start the parent role: {e}")),
        }
        if lifecycle && rows != "allowed" {
            for (id, mode) in [("L1", "l1"), ("L1c", "l1c")] {
                let (res, detail) = lifecycle_row(exe, base, run, mode);
                out.rows.insert(id.to_string(), (res.wire(), detail));
            }
        }
        out
    }

    /// Starts a parent role in lifecycle mode, kills it with SIGKILL, and watches whether its child follows within 1 s.
    fn lifecycle_row(exe: &Path, base: &Path, run: &str, mode: &str) -> Row {
        let dir = base.join(format!("{run}-{mode}"));
        let mut ch = match spawn_role(exe, &["--lifecycle", mode], &dir, run, "all", false) {
            Ok(c) => c,
            Err(e) => return (Res::Other(format!("could not start: {e}")), String::new()),
        };
        let rx = collect_lines(&mut ch);
        let deadline = Instant::now() + Duration::from_secs(20);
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
        if child_pid <= 1 {
            let _ = ch.kill();
            let _ = ch.wait();
            return (
                Res::Other("the child never reported READY".into()),
                String::new(),
            );
        }
        let alive_before = proc_state(child_pid).is_some();
        let t = Instant::now();
        let _ = ch.kill(); // SIGKILL of the parent role
        let _ = ch.wait();
        let mut gone_ms: Option<u128> = None;
        while t.elapsed() < Duration::from_millis(1000) {
            if matches!(proc_state(child_pid), None | Some('Z')) {
                gone_ms = Some(t.elapsed().as_millis());
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let state_note =
            proc_state(child_pid).map_or("absent".to_string(), |c| format!("state {c}"));
        let mut cleanup = String::new();
        if gone_ms.is_none() {
            // only a process this program started: check that it is the probe before stopping it
            let same = fs::read_link(format!("/proc/{child_pid}/exe")).ok()
                == std::env::current_exe().ok();
            if same {
                unsafe { libc::kill(child_pid, libc::SIGKILL) };
                cleanup = "; the surviving child (verified as the probe) was then killed by the orchestrator".into();
            } else {
                cleanup = "; the surviving pid is not the probe: left alone".into();
            }
        }
        let detail = format!(
            "child alive before: {alive_before}; after SIGKILL of the parent: {}; /proc/<pid> {state_note}{cleanup}",
            gone_ms.map_or("still alive after 1000 ms".to_string(), |m| format!(
                "gone after {m} ms"
            ))
        );
        match (mode, gone_ms) {
            ("l1", Some(_)) => (
                Res::Yes(clean(&detail)),
                "mechanism: PR_SET_PDEATHSIG(SIGKILL) set by the parent before exec".into(),
            ),
            ("l1", None) => (
                Res::No(clean(&detail)),
                "mechanism: PR_SET_PDEATHSIG(SIGKILL) set by the parent before exec".into(),
            ),
            (_, Some(_)) => (
                Res::Yes(clean(&detail)),
                "no parent-death signal was set; the child still went".into(),
            ),
            (_, None) => (
                Res::No(clean(&detail)),
                "no parent-death signal was set (control: the test can tell)".into(),
            ),
        }
    }

    fn orchestrator_main(args: &[String]) -> ! {
        let exe = std::env::current_exe().unwrap_or_default();
        let runs: Vec<String> = opt(args, "--runs")
            .unwrap_or_else(|| "R0,R1,R2,R3,R4".into())
            .split(',')
            .map(str::to_string)
            .collect();
        if let Some(bad) = runs.iter().find(|r| !RUN_NAMES.contains(&r.as_str())) {
            println!("unknown run {bad}; known: R0..R4, R1n");
            std::process::exit(2);
        }
        let rows = opt(args, "--rows").unwrap_or_else(|| "all".into());
        let base = opt(args, "--world").map(PathBuf::from).unwrap_or_else(|| {
            std::env::temp_dir().join(format!("ptv-sandbox-probe-{}", std::process::id()))
        });
        if let Err(e) = fs::create_dir(&base) {
            println!(
                "cannot create the scratch world {} (it must not exist yet): {e}",
                base.display()
            );
            std::process::exit(2);
        }
        let base = fs::canonicalize(&base).unwrap_or(base);
        let _ = fs::write(base.join(MARKER_FILE), "created by sandbox_probe\n");
        println!("== RFC 051 spike S1: sandbox probe (Linux) ==");
        println!("scratch world: {}", base.display());
        println!("\n== environment ==");
        for (k, v) in environment() {
            println!("{k}: {v}");
        }
        let lifecycle = !flag(args, "--no-lifecycle");
        let mark = flag(args, "--mark");
        let mut all: BTreeMap<String, RunOut> = BTreeMap::new();
        for run in &runs {
            let out = run_one(&exe, &base, run, &rows, lifecycle, mark);
            println!("\n== run {run} ==");
            for i in &out.infos {
                println!("{i}");
            }
            all.insert(run.clone(), out);
        }
        print_matrix(&runs, &all, &rows);
        // remove the world, only if it is still the one this program made
        if base.join(MARKER_FILE).exists() {
            let _ = fs::remove_dir_all(&base);
        }
        println!("\nscratch world removed: {}", !base.exists());
        std::process::exit(0);
    }

    fn short(wire: &str) -> String {
        match kind_of(wire) {
            'D' => format!(
                "D:{}",
                wire.trim_start_matches("DENIED(").trim_end_matches(')')
            ),
            'A' => "A".into(),
            'N' => "N".into(),
            'Y' => "Y".into(),
            'X' => "X".into(),
            'S' => "SKIP".into(),
            _ => "O!".into(),
        }
    }

    fn print_matrix(runs: &[String], all: &BTreeMap<String, RunOut>, rows_mode: &str) {
        println!("\n== matrix: actual (expected written before the first run) ==");
        println!(
            "cell = actual; `!` after the cell = deviates from the expectation; A allowed, D:<errno> denied, N not found, Y/X yes/no, O! other, SKIP skipped"
        );
        let mut head = format!("{:<5} {:<66}", "row", "what");
        for r in runs {
            head.push_str(&format!(" {:<13}", r));
        }
        println!("{head}");
        let mut deviations: Vec<String> = Vec::new();
        let mut control: Vec<String> = Vec::new();
        for def in ROWS {
            if rows_mode == "allowed" && def.group != 'A' {
                continue;
            }
            let mut line = format!(
                "{:<5} {:<66}",
                def.id,
                def.label.chars().take(66).collect::<String>()
            );
            for r in runs {
                let idx = RUN_NAMES.iter().position(|n| n == r).unwrap_or(0);
                let exp = expect_of(def, idx);
                let cell = match all.get(r).and_then(|o| o.rows.get(def.id)) {
                    Some((wire, detail)) => {
                        let k = kind_of(wire);
                        let dev = !matches!(exp, '-' | '?') && k != exp;
                        let mut s = short(wire);
                        if dev {
                            s.push('!');
                            let seen = all
                                .get(r)
                                .and_then(|o| o.obs.get(def.id))
                                .map(|n| format!("; parent saw {n}"))
                                .unwrap_or_default();
                            deviations.push(format!(
                                "{} {r}: expected {exp}, actual {wire} {detail}{seen}",
                                def.id
                            ));
                        }
                        if r == "R0" && exp == 'A' && k != 'A' && def.group != 'L' {
                            control.push(format!("{}: {wire} {detail}", def.id));
                        }
                        s
                    }
                    None => "(no row)".to_string(),
                };
                line.push_str(&format!(" {:<13}", cell));
            }
            println!("{line}");
        }
        println!("\n== expectations (R0 R1 R2 R3 R4) ==");
        for def in ROWS {
            if rows_mode == "allowed" && def.group != 'A' {
                continue;
            }
            println!(
                "{:<5} {}{}",
                def.id,
                def.expect,
                if def.group == 'T' { "  (R1n: A)" } else { "" }
            );
        }
        println!("\n== control check (R0: every forbidden row must show ALLOWED) ==");
        if !runs.iter().any(|r| r == "R0") {
            println!("R0 was not run");
        } else if control.is_empty() {
            println!("OK: every row that the handoff expects ALLOWED under R0 did show ALLOWED");
        } else {
            for c in &control {
                println!("CONTROL PROBLEM {c}");
            }
        }
        println!(
            "\n== deviations from the expectations ({}) ==",
            deviations.len()
        );
        for d in &deviations {
            println!("{d}");
        }
        println!("\n== every row, every run (expected / actual / detail / what the parent saw) ==");
        for def in ROWS {
            if rows_mode == "allowed" && def.group != 'A' {
                continue;
            }
            for r in runs {
                let idx = RUN_NAMES.iter().position(|n| n == r).unwrap_or(0);
                let exp = expect_of(def, idx);
                if let Some(o) = all.get(r)
                    && let Some((wire, detail)) = o.rows.get(def.id)
                {
                    let seen = o
                        .obs
                        .get(def.id)
                        .map(|n| format!(" | parent saw {n}"))
                        .unwrap_or_default();
                    println!("{:<5} {r} exp {exp} | {wire} | {detail}{seen}", def.id);
                }
            }
        }
    }
}
