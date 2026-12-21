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
