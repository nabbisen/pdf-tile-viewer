//! Linux restrictions shared by the probes (RFC 051 spikes S1 and S3): `no_new_privs`, Landlock and the seccomp deny
//! list, by raw system calls. Moved here from `linux.rs` (S3) so that the PDFium child probe applies exactly S1's code.

use std::ffi::{CString, c_int, c_long, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub fn errname(e: i32) -> String {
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

pub fn last_errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub fn cpath(p: &Path) -> CString {
    CString::new(p.as_os_str().as_bytes()).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------
// Landlock and seccomp, by raw system calls (no crate)
// ------------------------------------------------------------------------------------------------

pub const LL_FS_READ_FILE: u64 = 1 << 2;
pub const LL_FS_READ_DIR: u64 = 1 << 3;
pub const LL_NET_BIND_TCP: u64 = 1 << 0;
pub const LL_NET_CONNECT_TCP: u64 = 1 << 1;
pub const LL_SCOPE_ABSTRACT_UNIX: u64 = 1 << 0;
pub const LL_SCOPE_SIGNAL: u64 = 1 << 1;
pub const LL_RESTRICT_TSYNC: u64 = 1 << 3;

pub fn landlock_abi() -> Result<i32, i32> {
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

/// S1's rule: read-only on one folder.
pub fn landlock_apply(allowed: &Path, sync: bool) -> String {
    landlock_apply_paths(
        &[allowed],
        sync,
        "read-only on allowed/ (execute right handled, never granted: 0x1)",
    )
}

/// Landlock with a read-only rule for each path of `allowed` (a folder: read file + read directory; a file: read
/// file only, the kernel refuses directory rights on a file). `rule_text` goes into the answer line. S3 uses
/// this with the PDFium child's allowance (possibly empty: then nothing at all may be opened by path).
pub fn landlock_apply_paths(allowed: &[&Path], sync: bool, rule_text: &str) -> String {
    let rules: Vec<(&Path, bool)> = allowed.iter().map(|p| (*p, false)).collect();
    landlock_apply_rules(&rules, sync, rule_text)
}

/// Like [`landlock_apply_paths`]; a rule marked `true` grants **listing the folder only** (read directory, not
/// read file): names can be listed, nothing in the folder can be opened unless another rule allows it.
pub fn landlock_apply_rules(allowed: &[(&Path, bool)], sync: bool, rule_text: &str) -> String {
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
    for (path, list_only) in allowed {
        let dirfd = unsafe { libc::open(cpath(path).as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if dirfd < 0 {
            return format!(
                "landlock: abi {abi}; open allowed/ failed: {}",
                errname(last_errno())
            );
        }
        let is_dir = std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(true);
        let mut rule = [0u8; 12]; // struct landlock_path_beneath_attr, packed
        let access = if *list_only {
            LL_FS_READ_DIR & fs_all
        } else if is_dir {
            (LL_FS_READ_FILE | LL_FS_READ_DIR) & fs_all
        } else {
            LL_FS_READ_FILE & fs_all
        };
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
        r = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, fd as c_long, 0 as c_long) };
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
        "landlock: abi {abi}; handled fs=0x{fs_all:x} net=0x{net:x} scoped=0x{scoped:x}; rule: {rule_text}; {how}: ok"
    )
}

pub fn seccomp_filter() -> Result<Vec<libc::sock_filter>, String> {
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

pub fn seccomp_apply(sync: bool) -> String {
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

pub fn no_new_privs() -> String {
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
// S3b: an allow-list filter (default: refuse), built at run time from a list of call names
// ------------------------------------------------------------------------------------------------

/// Call names the probe can put on an allow list: the x86-64 numbers of the `libc` crate. (Per architecture: other
/// architectures have a different table and different calls; this probe was only run on x86-64.)
#[cfg(target_arch = "x86_64")]
pub fn syscall_table() -> Vec<(&'static str, u32)> {
    macro_rules! t {
        ($($n:ident),* $(,)?) => { vec![$((&stringify!($n)[4..], libc::$n as u32)),*] };
    }
    t![
        SYS_read,
        SYS_write,
        SYS_open,
        SYS_close,
        SYS_stat,
        SYS_fstat,
        SYS_lstat,
        SYS_poll,
        SYS_lseek,
        SYS_mmap,
        SYS_mprotect,
        SYS_munmap,
        SYS_brk,
        SYS_rt_sigaction,
        SYS_rt_sigprocmask,
        SYS_rt_sigreturn,
        SYS_ioctl,
        SYS_pread64,
        SYS_pwrite64,
        SYS_readv,
        SYS_writev,
        SYS_access,
        SYS_pipe,
        SYS_select,
        SYS_sched_yield,
        SYS_mremap,
        SYS_msync,
        SYS_mincore,
        SYS_madvise,
        SYS_dup,
        SYS_dup2,
        SYS_nanosleep,
        SYS_getpid,
        SYS_sendfile,
        SYS_socket,
        SYS_connect,
        SYS_accept,
        SYS_sendto,
        SYS_recvfrom,
        SYS_sendmsg,
        SYS_recvmsg,
        SYS_shutdown,
        SYS_bind,
        SYS_listen,
        SYS_getsockname,
        SYS_getpeername,
        SYS_socketpair,
        SYS_setsockopt,
        SYS_getsockopt,
        SYS_clone,
        SYS_fork,
        SYS_vfork,
        SYS_execve,
        SYS_exit,
        SYS_wait4,
        SYS_kill,
        SYS_uname,
        SYS_fcntl,
        SYS_flock,
        SYS_fsync,
        SYS_fdatasync,
        SYS_ftruncate,
        SYS_getdents,
        SYS_getcwd,
        SYS_chdir,
        SYS_rename,
        SYS_mkdir,
        SYS_rmdir,
        SYS_unlink,
        SYS_readlink,
        SYS_chmod,
        SYS_umask,
        SYS_gettimeofday,
        SYS_getrlimit,
        SYS_getrusage,
        SYS_sysinfo,
        SYS_times,
        SYS_getuid,
        SYS_getgid,
        SYS_geteuid,
        SYS_getegid,
        SYS_getppid,
        SYS_getpgrp,
        SYS_setsid,
        SYS_getgroups,
        SYS_sigaltstack,
        SYS_prctl,
        SYS_arch_prctl,
        SYS_setrlimit,
        SYS_gettid,
        SYS_time,
        SYS_futex,
        SYS_sched_setaffinity,
        SYS_sched_getaffinity,
        SYS_getdents64,
        SYS_set_tid_address,
        SYS_clock_gettime,
        SYS_clock_getres,
        SYS_clock_nanosleep,
        SYS_exit_group,
        SYS_epoll_wait,
        SYS_epoll_ctl,
        SYS_tgkill,
        SYS_openat,
        SYS_mkdirat,
        SYS_newfstatat,
        SYS_unlinkat,
        SYS_renameat,
        SYS_readlinkat,
        SYS_fchmodat,
        SYS_faccessat,
        SYS_pselect6,
        SYS_ppoll,
        SYS_set_robust_list,
        SYS_get_robust_list,
        SYS_epoll_pwait,
        SYS_eventfd2,
        SYS_epoll_create1,
        SYS_dup3,
        SYS_pipe2,
        SYS_prlimit64,
        SYS_getrandom,
        SYS_memfd_create,
        SYS_statx,
        SYS_rseq,
        SYS_clone3,
        SYS_faccessat2,
        SYS_close_range,
        SYS_pread64,
        SYS_membarrier,
        SYS_rt_sigtimedwait,
        SYS_rt_sigpending,
        SYS_rt_sigsuspend,
        SYS_getpgid,
        SYS_getsid,
        SYS_capget,
        SYS_statfs,
        SYS_fstatfs,
        SYS_mlock,
        SYS_munlock,
        SYS_set_mempolicy,
        SYS_get_mempolicy,
        SYS_mbind,
        SYS_fadvise64,
        SYS_getcpu,
        SYS_userfaultfd,
        SYS_pidfd_open,
        SYS_landlock_create_ruleset,
        SYS_landlock_add_rule,
        SYS_landlock_restrict_self,
        SYS_seccomp,
        SYS_ptrace,
        SYS_unshare,
        SYS_mount,
        SYS_io_uring_setup,
        SYS_process_vm_readv,
    ]
}

#[cfg(not(target_arch = "x86_64"))]
pub fn syscall_table() -> Vec<(&'static str, u32)> {
    Vec::new()
}

/// Number of a call name (e.g. "openat"), or None when the table does not know it.
pub fn syscall_nr(name: &str) -> Option<u32> {
    syscall_table()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, nr)| nr)
}

/// A filter that allows exactly the listed calls and answers EPERM to everything else (also to a foreign
/// architecture and the x32 range). EPERM, not a kill, so that a missing call shows up as an error.
pub fn seccomp_allow_filter(nrs: &[u32]) -> Result<Vec<libc::sock_filter>, String> {
    seccomp_allow_filter_with(nrs, 0x0005_0000 | libc::EPERM as u32)
}

/// [`seccomp_allow_filter`] with the answer for every call off the list given as the filter's return value:
/// `ERRNO | EPERM` (the S3b form) or `SECCOMP_RET_TRAP` = `0x0003_0000` (S5: the thread gets `SIGSYS` carrying the call
/// number; the probe's handler records the number and answers EPERM, so the call behaves exactly as under the S3b form).
pub fn seccomp_allow_filter_with(
    nrs: &[u32],
    deny_return: u32,
) -> Result<Vec<libc::sock_filter>, String> {
    let arch: u32 = if cfg!(target_arch = "x86_64") {
        0xC000_003E
    } else {
        return Err("architecture not covered by this probe".into());
    };
    let mut nrs: Vec<u32> = nrs.to_vec();
    nrs.sort_unstable();
    nrs.dedup();
    if nrs.len() > 250 {
        return Err("allow list too long for one-byte jumps".into());
    }
    const LD_ABS: u16 = 0x20;
    const JEQ: u16 = 0x15;
    const RET: u16 = 0x06;
    const ALLOW: u32 = 0x7fff_0000;
    const ERRNO: u32 = 0x0005_0000;
    let ins = |code: u16, jt: u8, jf: u8, k: u32| libc::sock_filter { code, jt, jf, k };
    let mut p: Vec<libc::sock_filter> = vec![
        ins(LD_ABS, 0, 0, 4), // seccomp_data.arch
        ins(JEQ, 1, 0, arch),
        ins(RET, 0, 0, ERRNO | libc::EPERM as u32),
        ins(LD_ABS, 0, 0, 0), // seccomp_data.nr
    ];
    let first = p.len();
    for nr in &nrs {
        p.push(ins(JEQ, 0, 0, *nr));
    }
    let deny_at = p.len();
    p.push(ins(RET, 0, 0, deny_return));
    let allow_at = p.len();
    p.push(ins(RET, 0, 0, ALLOW));
    for (i, f) in p.iter_mut().enumerate().take(deny_at).skip(first) {
        f.jt = (allow_at - i - 1) as u8;
    }
    Ok(p)
}

/// Install the allow list on every thread (TSYNC when `sync`). Returns the line for the probe's output.
pub fn seccomp_apply_allow(names: &[String], sync: bool) -> String {
    let mut nrs = Vec::new();
    for n in names {
        match syscall_nr(n) {
            Some(nr) => nrs.push(nr),
            None => return format!("seccomp allow list: NOT APPLIED (unknown call name {n})"),
        }
    }
    let mut prog = match seccomp_allow_filter(&nrs) {
        Ok(p) => p,
        Err(e) => return format!("seccomp allow list: NOT APPLIED ({e})"),
    };
    let fprog = libc::sock_fprog {
        len: prog.len() as u16,
        filter: prog.as_mut_ptr(),
    };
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
        return format!(
            "seccomp allow list: failed (r={r}, {})",
            errname(last_errno())
        );
    }
    format!(
        "seccomp allow list: ok ({} calls allowed, everything else EPERM, {} instructions, {})",
        names.len(),
        prog.len(),
        if sync {
            "TSYNC: all threads"
        } else {
            "calling thread only, by choice"
        }
    )
}

/// The allow list of the S3b spike (names of calls), derived from the whole life of the PDFium child after its
/// restrictions; filled in from the traces. Empty until then.
pub const PDFIUM_ALLOW_LIST: &[&str] = &[
    "brk",
    "close",
    "exit_group",
    "fcntl",
    "fstat",
    "futex",
    "getdents64",
    "getrandom",
    "lseek",
    "mmap",
    "munmap",
    "openat",
    "read",
    "recvfrom",
    "rt_sigprocmask",
    "sendto",
    "stat",
];

// ------------------------------------------------------------------------------------------------
// S5: the allow list in TRAP mode, and the record of the call numbers it refused (numbers only)
// ------------------------------------------------------------------------------------------------

/// One bit per call number below 512 that the trap refused in this process. Set from the `SIGSYS` handler (a single
/// atomic `or`: nothing in the handler allocates, locks or makes a system call).
pub static REFUSED_BITS: [std::sync::atomic::AtomicU64; 8] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 8];

/// `SIGSYS` handler of the trap filter: records the call **number** (from `siginfo`, nothing else of the call: no
/// argument is read) and makes the refused call return `-EPERM`, as the S3b filter (`ERRNO | EPERM`) does, by
/// setting the result register in the saved context.
#[cfg(target_arch = "x86_64")]
extern "C" fn on_sigsys(_sig: c_int, info: *mut libc::siginfo_t, ctx: *mut c_void) {
    // SAFETY: for a handler installed with SA_SIGINFO the kernel passes a valid siginfo and ucontext. In the SIGSYS
    // siginfo the call number `si_syscall` (an int) sits at byte 24 (after signo, errno, code, padding, call address).
    unsafe {
        let nr = *((info as *const u8).add(24) as *const i32);
        if (0..512).contains(&nr) {
            REFUSED_BITS[nr as usize / 64].fetch_or(
                1u64 << (nr as usize % 64),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        let uc = ctx as *mut libc::ucontext_t;
        (*uc).uc_mcontext.gregs[libc::REG_RAX as usize] = -(libc::EPERM as i64);
    }
}

/// Installs the handler (before the filter: a handler cannot be installed after it unless `rt_sigaction` is allowed).
#[cfg(target_arch = "x86_64")]
pub fn install_sigsys_handler() -> Result<(), String> {
    // SAFETY: plain sigaction/sigprocmask calls with a zeroed, then filled, structure
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction =
            on_sigsys as extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) as usize;
        sa.sa_flags = libc::SA_SIGINFO;
        libc::sigemptyset(&mut sa.sa_mask);
        if libc::sigaction(libc::SIGSYS, &sa, std::ptr::null_mut()) != 0 {
            return Err(format!("sigaction: {}", errname(last_errno())));
        }
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGSYS);
        if libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut()) != 0 {
            return Err("pthread_sigmask".into());
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "x86_64"))]
pub fn install_sigsys_handler() -> Result<(), String> {
    Err("the trap mode is built for x86-64 only".into())
}

/// The call numbers the trap has refused in this process so far, ascending.
pub fn refused_numbers() -> Vec<u32> {
    let mut v = Vec::new();
    for (w, bits) in REFUSED_BITS.iter().enumerate() {
        let b = bits.load(std::sync::atomic::Ordering::Relaxed);
        for i in 0..64 {
            if b & (1u64 << i) != 0 {
                v.push((w * 64 + i) as u32);
            }
        }
    }
    v
}

/// Installs the allow list as a **trap** filter on every thread (TSYNC): a call off the list raises `SIGSYS`, the
/// handler records its number and answers EPERM. `rt_sigreturn` is added to the list because the handler's return
/// needs it. Returns whether it was applied, and the line for the child's own notes (never printed with a document).
pub fn seccomp_apply_trap(names: &[String]) -> Result<usize, String> {
    install_sigsys_handler()?;
    let mut nrs = Vec::new();
    for n in names.iter().map(String::as_str).chain(["rt_sigreturn"]) {
        nrs.push(syscall_nr(n).ok_or_else(|| "unknown call name".to_string())?);
    }
    let mut prog = seccomp_allow_filter_with(&nrs, 0x0003_0000)?;
    let fprog = libc::sock_fprog {
        len: prog.len() as u16,
        filter: prog.as_mut_ptr(),
    };
    // SAFETY: the program outlives the call; flag 1 = TSYNC
    let r = unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            1 as c_long,
            1 as c_long,
            &fprog as *const libc::sock_fprog,
        )
    };
    if r != 0 {
        return Err(format!("seccomp: {}", errname(last_errno())));
    }
    nrs.sort_unstable();
    nrs.dedup();
    Ok(nrs.len())
}
