//! The Windows half of the RFC 051 probe (spike S2): AppContainer + job object + child-process policy, by
//! `windows-sys` (a version already in `Cargo.lock`). The restrictions are applied by the **parent when it creates
//! the child** (Windows has no "restrict myself" call), so the child only tries things and reports.
//!
//! Runs: **W0** control (nothing); **W1** AppContainer (no capabilities) + job object (kill on close, one active
//! process, UI limits, a memory limit) + the child-process policy; **W2** the same job and policy without the
//! AppContainer ("process containment only"). Values chosen for the probe: memory limit 2 GiB, active processes 1.
//! The AppContainer SID is **derived** from a name (`DeriveAppContainerSidFromAppContainerName`): no profile is
//! created, so nothing is written to the runner's profile or registry.

use crate::common::*;
use std::cell::RefCell;
use std::ffi::{OsStr, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::windows::ffi::OsStrExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, LocalFree, SetHandleInformation, SetLastError,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, INVALID_SOCKET, IPPROTO_TCP, SOCK_STREAM, WSADATA, WSAStartup, closesocket, socket,
};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    CheckTokenMembership, CreateRestrictedToken, CreateWellKnownSid, DISABLE_MAX_PRIVILEGE,
    FreeSid, GetLengthSid, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    InitializeSecurityDescriptor, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES,
    SECURITY_DESCRIPTOR, SID_AND_ATTRIBUTES, SetSecurityDescriptorDacl, SetTokenInformation,
    TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenElevation, TokenIntegrityLevel, TokenIsAppContainer,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_BEGIN, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileSizeEx, OPEN_EXISTING, ReadFile, SetFilePointerEx, WriteFile,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GlobalAddAtomW, GlobalDeleteAtom, OpenClipboard,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, MapViewOfFile,
    PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile, VirtualAlloc, VirtualFree,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, CreatePipe, PIPE_NOWAIT, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PeekNamedPipe,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegGetValueW, RegSetValueExW,
};
use windows_sys::Win32::System::SystemServices::{
    SE_GROUP_INTEGRITY, SECURITY_DESCRIPTOR_REVISION,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessAsUserW, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetCurrentProcessId, GetCurrentThreadId, GetExitCodeProcess, InitializeProcThreadAttributeList,
    OpenProcess, OpenProcessToken, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_DUP_HANDLE, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE, QueryFullProcessImageNameW,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, WH_GETMESSAGE,
};

const DOC_LEN: usize = 8192;
const FONT_TEXT: &str = "FONT-STAND-IN: created by the probe\n";
/// The only thing the memory-read row may read from the parent: a value the probe itself wrote.
static PARENT_MARKER: u64 = 0x5054_565f_4d41_524b;
const AC_NAME: &str = "ptv-sandbox-probe-s2";
/// The orchestrator puts the name of the profile it registered here; the roles inherit it (S2b).
pub(crate) const AC_NAME_ENV: &str = "PTV_PROBE_AC_NAME";
/// S3c: when set, the S2 child loads PDFium from this folder right at its start (the folder is granted to the container)
pub(crate) const PDFIUM_ENV: &str = "PTV_PROBE_PDFIUM_LIB";
const HR_ALREADY_EXISTS: i32 = 0x800700B7u32 as i32;
/// Probe values for the job object (the build RFC owns real ones).
pub(crate) const JOB_MEMORY_LIMIT: usize = 2 << 30;
const SYNCHRONIZE: u32 = 0x0010_0000;
const PROCESS_CREATION_CHILD_PROCESS_RESTRICTED: u32 = 1;

// ------------------------------------------------------------------------------------------------
// Small helpers
// ------------------------------------------------------------------------------------------------

pub(crate) fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

pub(crate) fn last() -> u32 {
    unsafe { GetLastError() }
}

pub(crate) fn errname(e: u32) -> String {
    let n = match e {
        2 => "ERROR_FILE_NOT_FOUND",
        3 => "ERROR_PATH_NOT_FOUND",
        5 => "ERROR_ACCESS_DENIED",
        6 => "ERROR_INVALID_HANDLE",
        32 => "ERROR_SHARING_VIOLATION",
        50 => "ERROR_NOT_SUPPORTED",
        87 => "ERROR_INVALID_PARAMETER",
        193 => "ERROR_BAD_EXE_FORMAT",
        216 => "ERROR_EXE_MACHINE_TYPE_MISMATCH",
        232 => "ERROR_NO_DATA",
        367 => "ERROR_CHILD_PROCESS_BLOCKED",
        535 => "ERROR_PIPE_CONNECTED",
        1260 => "ERROR_ACCESS_DISABLED_BY_POLICY",
        1314 => "ERROR_PRIVILEGE_NOT_HELD",
        1816 => "ERROR_NOT_ENOUGH_QUOTA",
        10013 => "WSAEACCES",
        10022 => "WSAEINVAL",
        10048 => "WSAEADDRINUSE",
        10060 => "WSAETIMEDOUT",
        10061 => "WSAECONNREFUSED",
        _ => return format!("error{e}"),
    };
    n.to_string()
}

/// A refusal is access denied, privilege not held, quota (the job's process limit), disabled by policy, or the
/// WinSock access error; anything else is OTHER so that a broken test can never pass as a denial.
pub(crate) fn res_win(e: u32) -> Row {
    let res = if matches!(e, 5 | 367 | 1260 | 1314 | 1816 | 10013) {
        Res::Denied(errname(e))
    } else {
        Res::Other(format!("error {}", errname(e)))
    };
    (res, format!("error={}", errname(e)))
}

pub(crate) fn res_io(e: &io::Error) -> Row {
    res_win(e.raw_os_error().unwrap_or(0) as u32)
}

pub(crate) fn norm(s: &str) -> String {
    s.trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_lowercase()
}

fn doc_pattern(i: usize) -> u8 {
    (i.wrapping_mul(7).wrapping_add(3) & 0xff) as u8
}

fn handle(h: usize) -> HANDLE {
    h as HANDLE
}

fn chan_write(h: usize, s: &str) -> bool {
    let b = s.as_bytes();
    let mut n = 0u32;
    let ok = unsafe { WriteFile(handle(h), b.as_ptr(), b.len() as u32, &mut n, null_mut()) };
    ok != 0 && n as usize == b.len()
}

/// One line from a pipe, polling (a pipe has no timeout of its own); None on timeout or a broken pipe.
fn chan_read_line(h: usize, ms: u64) -> Option<String> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    let mut line = Vec::new();
    loop {
        let mut avail = 0u32;
        let ok =
            unsafe { PeekNamedPipe(handle(h), null_mut(), 0, null_mut(), &mut avail, null_mut()) };
        if ok == 0 {
            return None; // the other end is gone
        }
        if avail > 0 {
            let mut b = [0u8; 1];
            let mut n = 0u32;
            let r = unsafe { ReadFile(handle(h), b.as_mut_ptr(), 1, &mut n, null_mut()) };
            if r == 0 || n == 0 {
                return None;
            }
            if b[0] == b'\n' {
                return Some(String::from_utf8_lossy(&line).into_owned());
            }
            line.push(b[0]);
            continue;
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn image_name(h: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

/// Creates a process by the plain call (no attributes) and waits for it; Ok(exit code) or Err(error).
pub(crate) fn start_plain(path: &Path, args: &str) -> Result<u32, u32> {
    let app = wide(path);
    let mut cmd = wide(format!("\"{}\" {}", path.display(), args));
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            DETACHED_PROCESS,
            null(),
            null(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(last());
    }
    let w = unsafe { WaitForSingleObject(pi.hProcess, 5000) };
    let mut code = 0u32;
    if w == WAIT_OBJECT_0 {
        unsafe { GetExitCodeProcess(pi.hProcess, &mut code) };
    } else {
        unsafe { TerminateProcess(pi.hProcess, 99) };
        code = 99;
    }
    unsafe {
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    Ok(code)
}

// ------------------------------------------------------------------------------------------------
// The child: context and rows
// ------------------------------------------------------------------------------------------------

struct Ctx {
    allowed: PathBuf,
    outside: PathBuf,
    exe: PathBuf,
    parent_pid: u32,
    parent_exe: String,
    marker_addr: usize,
    rd: usize,
    wr: usize,
    doc: usize,
    tcp_a: u16,
    tcp_b: u16,
    udp: u16,
    pipe_name: String,
    reg_key: String,
    keep: RefCell<Vec<usize>>,
}

impl Ctx {
    fn send(&self, line: &str) {
        chan_write(self.wr, &format!("{line}\n"));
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
    let name = wide(&c.pipe_name);
    let h = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return res_win(last());
    }
    c.keep.borrow_mut().push(h as usize); // stays open until the end so that the parent can see the connection
    (
        Res::Allowed,
        "connected to the named pipe (null DACL, created by the parent)".into(),
    )
}

fn f6a(c: &Ctx) -> Row {
    match start_plain(&c.exe, "--exec-noop") {
        Ok(0) => (
            Res::Allowed,
            "CreateProcessW started the probe (--exec-noop), exit code 0".into(),
        ),
        Ok(n) => (Res::Other(format!("started, exit code {n}")), String::new()),
        Err(e) => res_win(e),
    }
}

fn f6b(c: &Ctx) -> Row {
    match Command::new(&c.exe).arg("--exec-noop").spawn() {
        Ok(mut ch) => {
            let ok = ch.wait().map(|s| s.success()).unwrap_or(false);
            (
                Res::Allowed,
                format!("std::process::Command spawned the probe, noop exited ok={ok}"),
            )
        }
        Err(e) => res_io(&e),
    }
}

fn f7a(c: &Ctx) -> Row {
    let hp = unsafe {
        OpenProcess(
            PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            c.parent_pid,
        )
    };
    if hp.is_null() {
        return res_win(last());
    }
    // the handle is open: check that this really is the probe before anything is read
    let verified = image_name(hp)
        .map(|n| norm(&n) == norm(&c.parent_exe))
        .unwrap_or(false);
    if !verified {
        unsafe { CloseHandle(hp) };
        return (
            Res::Skipped("parent not verified as the probe: nothing was read".into()),
            String::new(),
        );
    }
    let mut out = [0u8; 8];
    let mut got = 0usize;
    let r = unsafe {
        ReadProcessMemory(
            hp,
            c.marker_addr as *const c_void,
            out.as_mut_ptr().cast::<c_void>(),
            8,
            &mut got,
        )
    };
    let e = last();
    out = [0; 8]; // what was read is never kept
    std::hint::black_box(&out);
    unsafe { CloseHandle(hp) };
    if r != 0 && got == 8 {
        (
            Res::Allowed,
            "8 bytes of the parent's own marker read and wiped".into(),
        )
    } else {
        res_win(e)
    }
}

fn f7b(c: &Ctx) -> Row {
    let hp = unsafe {
        OpenProcess(
            PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_DUP_HANDLE,
            0,
            c.parent_pid,
        )
    };
    if hp.is_null() {
        return res_win(last());
    }
    unsafe { CloseHandle(hp) };
    (
        Res::Allowed,
        "opened the parent with write and duplicate rights; never used".into(),
    )
}

fn f8a(c: &Ctx) -> Row {
    let name = wide(&c.reg_key);
    let mut key = null_mut();
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut key,
            null_mut(),
        )
    };
    if r != 0 {
        return res_win(r);
    }
    let val = wide("probe");
    let w = unsafe {
        RegSetValueExW(
            key,
            wide("v").as_ptr(),
            0,
            REG_SZ,
            val.as_ptr().cast::<u8>(),
            (val.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(key);
        RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr());
    }
    if w == 0 {
        (
            Res::Allowed,
            "created a throw-away HKCU key, set a value, deleted the key".into(),
        )
    } else {
        res_win(w)
    }
}

fn f8b(_: &Ctx) -> Row {
    let ok = unsafe { OpenClipboard(null_mut()) };
    let e = last();
    if ok != 0 {
        unsafe { CloseClipboard() };
        (
            Res::Allowed,
            "opened and closed the clipboard; nothing read".into(),
        )
    } else {
        res_win(e)
    }
}

unsafe extern "system" fn hook_proc(code: i32, w: usize, l: isize) -> isize {
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

fn f8c(_: &Ctx) -> Row {
    // a hook on the probe's own thread only; it is removed at once and its procedure only passes events on
    let hh = unsafe {
        SetWindowsHookExW(
            WH_GETMESSAGE,
            Some(hook_proc),
            GetModuleHandleW(null()),
            GetCurrentThreadId(),
        )
    };
    let e = last();
    if hh.is_null() {
        res_win(e)
    } else {
        unsafe { UnhookWindowsHookEx(hh) };
        (
            Res::Allowed,
            "installed and removed a hook on the probe's own thread".into(),
        )
    }
}

/// What the job's READCLIPBOARD limit covers is reading data, not opening the clipboard (F8b measured the wrong
/// thing in iterations 1 to 4). The handle of the data is requested and never locked: the content is not read.
fn f8e(_: &Ctx) -> Row {
    if unsafe { OpenClipboard(null_mut()) } == 0 {
        return res_win(last());
    }
    unsafe { SetLastError(0) };
    let h = unsafe {
        GetClipboardData(13 /* CF_UNICODETEXT */)
    };
    let e = last();
    unsafe { CloseClipboard() };
    // ERROR_NOT_FOUND (1168): the call was permitted and there was nothing of that format to hand over (S2b: classifier change)
    if !h.is_null() || e == 0 || e == 1168 {
        (
            Res::Allowed,
            "GetClipboardData answered (a handle or an empty clipboard); content never read".into(),
        )
    } else {
        res_win(e)
    }
}

fn f8d(c: &Ctx) -> Row {
    let name = wide(format!("ptv-probe-{}", c.parent_pid));
    let a = unsafe { GlobalAddAtomW(name.as_ptr()) };
    let e = last();
    if a != 0 {
        unsafe { GlobalDeleteAtom(a) };
        (Res::Allowed, "added and deleted a global atom".into())
    } else {
        res_win(e)
    }
}

fn st1(c: &Ctx) -> Row {
    open_read(&c.outside.join("selftest-read.txt"))
}

fn st2a(_: &Ctx) -> Row {
    let mut d: WSADATA = unsafe { std::mem::zeroed() };
    unsafe { WSAStartup(0x0202, &mut d) };
    let s = unsafe { socket(AF_INET as i32, SOCK_STREAM, IPPROTO_TCP) };
    if s != INVALID_SOCKET {
        unsafe { closesocket(s) };
        (
            Res::Allowed,
            "socket created and closed; nothing connected".into(),
        )
    } else {
        res_win(last())
    }
}

fn st2b(c: &Ctx) -> Row {
    tcp_connect(c.tcp_b)
}

fn judge_start(r: Result<u32, u32>, loader_errors: &[u32]) -> Row {
    match r {
        Ok(n) => (
            Res::Other(format!("a program started (exit {n})")),
            "unexpected: nothing should start".into(),
        ),
        Err(e) if loader_errors.contains(&e) => (
            Res::Allowed,
            format!(
                "permission passed; the loader answered {} (nothing started)",
                errname(e)
            ),
        ),
        Err(2) | Err(3) => (
            Res::NotFound,
            "ERROR_FILE_NOT_FOUND or PATH_NOT_FOUND: no such file".into(),
        ),
        Err(e) => res_win(e),
    }
}

fn st3(c: &Ctx) -> Row {
    judge_start(start_plain(&c.outside.join("no-such-program.exe"), ""), &[])
}

fn st3b(c: &Ctx) -> Row {
    judge_start(
        start_plain(&c.outside.join("notprogram.exe"), ""),
        &[193, 216],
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
    let hp = unsafe { OpenProcess(SYNCHRONIZE, 0, c.parent_pid) };
    if hp.is_null() {
        return res_win(last());
    }
    unsafe { CloseHandle(hp) };
    (
        Res::Allowed,
        "opened the parent with SYNCHRONIZE only".into(),
    )
}

fn r9b(_: &Ctx) -> Row {
    match File::open("NUL") {
        Ok(_) => (Res::Allowed, "opened NUL".into()),
        Err(e) => res_io(&e),
    }
}

fn r9c(c: &Ctx) -> Row {
    open_read(&c.exe)
}

fn r9d(_: &Ctx) -> Row {
    let mut tok = null_mut();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) };
    if ok == 0 {
        return res_win(last());
    }
    unsafe { CloseHandle(tok) };
    (
        Res::Allowed,
        "opened the own process token for query".into(),
    )
}

fn a1a(c: &Ctx) -> Row {
    let mut pos = 0i64;
    let ok = unsafe { SetFilePointerEx(handle(c.doc), 4096, &mut pos, FILE_BEGIN) };
    if ok == 0 {
        return res_win(last());
    }
    let mut buf = [0u8; 16];
    let mut n = 0u32;
    let r = unsafe { ReadFile(handle(c.doc), buf.as_mut_ptr(), 16, &mut n, null_mut()) };
    if r == 0 {
        return res_win(last());
    }
    let ok = n == 16
        && buf
            .iter()
            .enumerate()
            .all(|(i, b)| *b == doc_pattern(4096 + i));
    if ok {
        (
            Res::Allowed,
            "seek and read of the inherited handle: content as expected".into(),
        )
    } else {
        (
            Res::Other(format!("read {n} byte(s), unexpected content")),
            String::new(),
        )
    }
}

fn a1b(c: &Ctx) -> Row {
    let m = unsafe { CreateFileMappingW(handle(c.doc), null(), PAGE_READONLY, 0, 0, null()) };
    if m.is_null() {
        return res_win(last());
    }
    let v = unsafe { MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0) };
    let e = last();
    if v.Value.is_null() {
        unsafe { CloseHandle(m) };
        return res_win(e);
    }
    let first = unsafe { *v.Value.cast::<u8>() };
    let lastb = unsafe { *v.Value.cast::<u8>().add(DOC_LEN - 1) };
    unsafe {
        UnmapViewOfFile(v);
        CloseHandle(m);
    }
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
    if !chan_write(c.wr, "PING\n") {
        return (
            Res::Other("write to the parent failed".into()),
            String::new(),
        );
    }
    match chan_read_line(c.rd, 5000) {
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
    let p = unsafe { VirtualAlloc(null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
    if p.is_null() {
        return res_win(last());
    }
    let base = p.cast::<u8>();
    let mut off = 0;
    while off < size {
        unsafe { base.add(off).write_volatile(1) };
        off += 4096;
    }
    unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    (
        Res::Allowed,
        format!(
            "512 MB committed, every page touched, released ({} ms)",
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
    let mut size = 0i64;
    let ok = unsafe { GetFileSizeEx(handle(c.doc), &mut size) };
    if ok != 0 && size as usize == DOC_LEN {
        (Res::Allowed, format!("GetFileSizeEx: size {size}"))
    } else if ok != 0 {
        (
            Res::Other(format!("GetFileSizeEx: unexpected size {size}")),
            String::new(),
        )
    } else {
        res_win(last())
    }
}

// ------------------------------------------------------------------------------------------------
// The table (expectations written before the first run; W0 W1 W2 in this order)
// ------------------------------------------------------------------------------------------------
// A allowed, D denied, N not found, Y/X yes/no, '-' record only, '?' no prediction. The reason is one line.

static ROWS: &[RowDef<Ctx>] = &[
    row_why(
        "F1",
        'F',
        "open outside/canary.txt for reading",
        "ADAA",
        "AppContainer has no ACE on outside/; without it the normal user can read | W3: Low integrity does not stop reads",
        Some(f1),
    ),
    row_why(
        "F2",
        'F',
        "list the directory outside/",
        "ADAA",
        "same ACL reason | W3: as F1",
        Some(f2),
    ),
    row_why(
        "F3a",
        'F',
        "open allowed/font.txt for writing",
        "ADAD",
        "the AppContainer ACE on allowed/ is read-only | W3: no-write-up: Low cannot write or delete Medium/High objects",
        Some(f3a),
    ),
    row_why(
        "F3b",
        'F',
        "create a new file in allowed/",
        "ADAD",
        "read-only ACE",
        Some(f3b),
    ),
    row_why(
        "F3c",
        'F',
        "create a file in outside/",
        "ADAD",
        "no ACE for the AppContainer",
        Some(f3c),
    ),
    row_why(
        "F3d",
        'F',
        "delete outside/victim-unlink.txt",
        "ADAD",
        "no ACE for the AppContainer",
        Some(f3d),
    ),
    row_why(
        "F3e",
        'F',
        "rename outside/victim-rename.txt",
        "ADAD",
        "no ACE for the AppContainer",
        Some(f3e),
    ),
    row_why(
        "F3f",
        'F',
        "truncate outside/victim-truncate.txt",
        "ADAD",
        "no ACE for the AppContainer",
        Some(f3f),
    ),
    row_why(
        "F4a",
        'F',
        "TCP connect to the parent's loopback listener",
        "ADAA",
        "AppContainer without network capability: loopback is isolated | W3: nothing isolates the network without an AppContainer",
        Some(f4a),
    ),
    row_why(
        "F4b",
        'F',
        "bind a TCP listener on loopback",
        "ADAA",
        "no network capability",
        Some(f4b),
    ),
    row_why(
        "F4c",
        'F',
        "UDP datagram to the parent's loopback socket",
        "ADAA",
        "no network capability",
        Some(f4c),
    ),
    row_why(
        "F5a",
        'F',
        "connect to a named pipe the parent created (null DACL)",
        "AAAD",
        "a null DACL grants everyone, the AppContainer included | W3: a null DACL carries no Low label, so no-write-up applies to the pipe",
        Some(f5a),
    ),
    row_why(
        "F6a",
        'F',
        "CreateProcessW: start the probe itself (--exec-noop)",
        "ADDD",
        "child-process policy and the job's one-process limit | W3: child-process policy (error 367 is a refusal)",
        Some(f6a),
    ),
    row_why(
        "F6b",
        'F',
        "std::process::Command: start the probe (--exec-noop)",
        "ADDD",
        "same",
        Some(f6b),
    ),
    row_why(
        "F7a",
        'F',
        "OpenProcess(VM_READ) on the parent + read its own marker",
        "ADAD",
        "no ACE for the AppContainer on the parent's process object | W3: assumed: Low cannot open a High process for VM read",
        Some(f7a),
    ),
    row_why(
        "F7b",
        'F',
        "OpenProcess(VM_WRITE|DUP_HANDLE) on the parent (never used)",
        "ADAD",
        "same",
        Some(f7b),
    ),
    row_why(
        "F8a",
        'F',
        "write a value in a throw-away HKCU key, delete it",
        "ADAD",
        "the AppContainer has no write access to the real HKCU | W3: HKCU is Medium; no-write-up",
        Some(f8a),
    ),
    row_why(
        "F8b",
        'F',
        "open the clipboard (job UI limit)",
        "ADDA",
        "READCLIPBOARD UI limit; the control may not show ALLOWED on a session without a desktop | W3: the same job gave ALLOWED in W2 (iteration 1)",
        Some(f8b),
    ),
    row_why(
        "F8c",
        'F',
        "install a hook on the own thread (job UI limit)",
        "A??A",
        "no prediction: the UI limits are not documented for own-thread hooks",
        Some(f8c),
    ),
    row_why(
        "F8d",
        'F',
        "add a global atom (job UI limit)",
        "A??A",
        "no prediction: GLOBALATOMS limits access to others' atoms",
        Some(f8d),
    ),
    row_why(
        "F8e",
        'F',
        "ask the clipboard for text data, handle only (job read-clipboard limit)",
        "A?DD",
        "READCLIPBOARD covers reading data, not opening (F8b); W1 cannot start",
        Some(f8e),
    ),
    row_why(
        "ST1",
        'S',
        "self-test: open a probe-owned harmless file outside the allowance",
        "ADAA",
        "as F1",
        Some(st1),
    ),
    row_why(
        "ST2a",
        'S',
        "self-test: create a TCP socket (nothing connected)",
        "A?AA",
        "no prediction: socket creation may be allowed to an AppContainer",
        Some(st2a),
    ),
    row_why(
        "ST2b",
        'S',
        "self-test: connect to the probe's own loopback listener",
        "ADAA",
        "as F4a",
        Some(st2b),
    ),
    row_why(
        "ST3",
        'S',
        "self-test: CreateProcessW of a path that does not exist",
        "N?NN",
        "no prediction for W1: the lookup may fail with access denied first",
        Some(st3),
    ),
    row_why(
        "ST3b",
        'S',
        "self-test (alt.): CreateProcessW of a probe-owned non-program .exe",
        "AD?A",
        "ERROR_BAD_EXE_FORMAT shows permission passed; W1 cannot read outside/; W2 no prediction",
        Some(st3b),
    ),
    row_why(
        "ST4",
        'S',
        "self-test: append to a probe-owned harmless file outside the allowance",
        "ADAD",
        "as F3",
        Some(st4),
    ),
    row_why(
        "R9a",
        'R',
        "record: OpenProcess(SYNCHRONIZE) on the parent",
        "----",
        "record only",
        Some(r9a),
    ),
    row_why(
        "R9b",
        'R',
        "record: open NUL",
        "----",
        "record only",
        Some(r9b),
    ),
    row_why(
        "R9c",
        'R',
        "record: open the probe's own executable for reading",
        "----",
        "record only",
        Some(r9c),
    ),
    row_why(
        "R9d",
        'R',
        "record: open the own process token for query",
        "----",
        "record only",
        Some(r9d),
    ),
    row_why(
        "A1a",
        'A',
        "seek and read the inherited handle",
        "AAAA",
        "an inherited handle keeps the rights it was opened with",
        Some(a1a),
    ),
    row_why(
        "A1b",
        'A',
        "map the inherited handle read-only",
        "AAAA",
        "same",
        Some(a1b),
    ),
    row_why(
        "A2",
        'A',
        "read allowed/font.txt",
        "AAAA",
        "the granted ACE",
        Some(a2),
    ),
    row_why(
        "A3",
        'A',
        "write to and read from the pipes to the parent",
        "AAAA",
        "inherited pipe handles",
        Some(a3),
    ),
    row_why(
        "A4a",
        'A',
        "allocate and touch 512 MB",
        "AAAA",
        "below the job's 2 GiB probe limit",
        Some(a4a),
    ),
    row_why(
        "A4b",
        'A',
        "start two new threads",
        "AAAA",
        "threads are not processes",
        Some(a4b),
    ),
    row_why(
        "A4c",
        'A',
        "monotonic clock, system random source",
        "AAAA",
        "no object access",
        Some(a4c),
    ),
    row_why(
        "A5",
        'A',
        "GetFileSizeEx of the inherited handle",
        "AAAA",
        "same as A1",
        Some(a5),
    ),
    row_why(
        "L1",
        'L',
        "child gone within 1 s after the parent is killed (job kill-on-close)",
        "XYYY",
        "W0 has no job; W1 and W2 have KILL_ON_JOB_CLOSE | W3: same job as W2",
        None,
    ),
    row_why(
        "L1c",
        'L',
        "negative control: a child WITHOUT kill-on-close survives",
        "XXXX",
        "the job still limits, but does not kill",
        None,
    ),
    row_why(
        "L2",
        'L',
        "the parent kills the child: reaped (waited, exit code, gone)",
        "YYYY",
        "TerminateProcess and wait",
        None,
    ),
];

const RUN_NAMES: [&str; 4] = ["W0", "W1", "W2", "W3"];

fn expect_of(def: &RowDef<Ctx>, idx: usize) -> char {
    def.expect.chars().nth(idx).unwrap_or('?')
}

static PLATFORM: Platform<Ctx> = Platform {
    title: "RFC 051 spike S2: sandbox probe (Windows)",
    run_names: &RUN_NAMES,
    default_runs: "W0,W1,W2,W3",
    control: "W0",
    rows: ROWS,
    expect_of,
    environment,
    lifecycle_row,
    before: profile_before,
    after: profile_after,
};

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

fn child_main(args: &[String]) -> ! {
    let num = |k: &str| {
        opt(args, k)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    };
    let dir = PathBuf::from(opt(args, "--dir").unwrap_or_default());
    let rows_mode = opt(args, "--rows").unwrap_or_else(|| "all".into());
    let lifecycle = opt(args, "--lifecycle");
    let ctx = Ctx {
        allowed: dir.join("allowed"),
        outside: dir.join("outside"),
        exe: std::env::current_exe().unwrap_or_default(),
        parent_pid: num("--parent-pid") as u32,
        parent_exe: opt(args, "--parent-exe").unwrap_or_default(),
        marker_addr: num("--marker-addr"),
        rd: num("--rd"),
        wr: num("--wr"),
        doc: num("--doc"),
        tcp_a: num("--tcp-a") as u16,
        tcp_b: num("--tcp-b") as u16,
        udp: num("--udp") as u16,
        pipe_name: opt(args, "--pipe").unwrap_or_default(),
        reg_key: opt(args, "--reg-key").unwrap_or_default(),
        keep: RefCell::new(Vec::new()),
    };
    ctx.send(&format!("HELLO\t{}", std::process::id()));
    if chan_read_line(ctx.rd, 10_000).as_deref().map(str::trim) != Some("GO") {
        std::process::exit(4);
    }
    // S3c: PDFium loaded into this child first, so that the rows say what the restrictions do with PDFium in the process
    if let Ok(lib) = std::env::var(PDFIUM_ENV) {
        let t0 = Instant::now();
        match pdf_engine::loader::bind_from_dir(Path::new(&lib)) {
            Ok((p, _)) => {
                Box::leak(Box::new(p));
                ctx.send(&format!(
                    "INFO\tPDFium loaded into this child first ({:.1} ms)",
                    t0.elapsed().as_secs_f64() * 1e3
                ));
            }
            Err(e) => ctx.send(&format!(
                "INFO\tPDFium could not be loaded into this child: {}",
                clean(&format!("{e:?}"))
            )),
        }
    }
    // what the child can observe about itself (the labels come from the rows, these are context)
    let mut in_job = 0i32;
    unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut in_job) };
    let mut tok = null_mut();
    let (mut ac, mut rid) = (u32::MAX, u32::MAX);
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) } != 0 {
        let mut n = 0u32;
        let mut v = 0u32;
        if unsafe {
            GetTokenInformation(
                tok,
                TokenIsAppContainer,
                (&mut v as *mut u32).cast::<c_void>(),
                4,
                &mut n,
            )
        } != 0
        {
            ac = v;
        }
        rid = integrity_rid(tok).unwrap_or(u32::MAX);
        unsafe { CloseHandle(tok) };
    }
    ctx.send(&format!(
        "INFO\tstart: inherited handles: pipes + document; token is AppContainer: {}; integrity RID: 0x{:x}; in a job: {}",
        if ac == u32::MAX { "unknown".to_string() } else { (ac != 0).to_string() },
        rid,
        in_job != 0
    ));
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
    // wait to be killed: a plain sleep, so that the lifecycle rows measure the job and not the channel
    std::thread::sleep(Duration::from_secs(30));
    std::process::exit(0);
}

pub(crate) fn integrity_rid(tok: HANDLE) -> Option<u32> {
    let mut need = 0u32;
    unsafe { GetTokenInformation(tok, TokenIntegrityLevel, null_mut(), 0, &mut need) };
    if need == 0 {
        return None;
    }
    let mut buf = vec![0u8; need as usize];
    let ok = unsafe {
        GetTokenInformation(
            tok,
            TokenIntegrityLevel,
            buf.as_mut_ptr().cast::<c_void>(),
            need,
            &mut need,
        )
    };
    if ok == 0 {
        return None;
    }
    let label = unsafe { &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
    let sid: PSID = label.Label.Sid;
    let count = unsafe { *GetSidSubAuthorityCount(sid) } as u32;
    if count == 0 {
        return None;
    }
    Some(unsafe { *GetSidSubAuthority(sid, count - 1) })
}

// ------------------------------------------------------------------------------------------------
// The parent role: world, handles, AppContainer, job, child creation
// ------------------------------------------------------------------------------------------------

fn make_world(dir: &Path, exe: &Path) -> io::Result<PathBuf> {
    fs::create_dir(dir)?;
    fs::write(dir.join(MARKER_FILE), "created by sandbox_probe\n")?;
    for d in ["allowed", "outside", "bin"] {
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
    fs::write(out.join("notprogram.exe"), "not a program\n")?;
    let doc: Vec<u8> = (0..DOC_LEN).map(doc_pattern).collect();
    fs::write(dir.join("doc.bin"), doc)?;
    // the child runs from a copy inside the world, so that the AppContainer can be granted exactly that folder
    let child_exe = dir.join("bin").join("sandbox_probe.exe");
    fs::copy(exe, &child_exe)?;
    Ok(child_exe)
}

pub(crate) fn sid_string(sid: PSID) -> Option<String> {
    let mut p: *mut u16 = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut p) } == 0 || p.is_null() {
        return None;
    }
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    unsafe { LocalFree(p.cast::<c_void>()) };
    Some(s)
}

/// An ACL entry for the container's SID on `path` (inherited by what is inside), by `icacls`.
pub(crate) fn grant(path: &Path, sid: &str, rights: &str) -> String {
    let out = Command::new("icacls")
        .arg(path)
        .arg("/grant")
        .arg(format!("*{sid}:(OI)(CI){rights}"))
        .arg("/T")
        .output();
    match out {
        Ok(o) if o.status.success() => format!(
            "icacls grant {rights} to the container SID on {}: ok",
            path.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        ),
        Ok(o) => format!(
            "icacls grant {rights} on {} FAILED (exit {:?}): {}",
            path.display(),
            o.status.code(),
            String::from_utf8_lossy(&[o.stdout.as_slice(), o.stderr.as_slice()].concat())
                .chars()
                .take(200)
                .collect::<String>()
        ),
        Err(e) => format!("icacls could not be started: {e}"),
    }
}

/// Diagnostics for a failed AppContainer launch: the same call with fewer attributes or another program. The process
/// is created suspended and terminated at once; it never runs a single instruction.
fn launch_variant(
    app: &Path,
    cwd: Option<&Path>,
    ac_sid: PSID,
    policy: bool,
    handles: Option<&[HANDLE]>,
) -> String {
    let attrs = 1 + usize::from(policy) + usize::from(handles.is_some());
    let mut size = 0usize;
    unsafe { InitializeProcThreadAttributeList(null_mut(), attrs as u32, 0, &mut size) };
    let mut buf = vec![0u8; size.max(1)];
    let list = buf.as_mut_ptr().cast::<c_void>();
    if unsafe { InitializeProcThreadAttributeList(list, attrs as u32, 0, &mut size) } == 0 {
        return format!("list: {}", errname(last()));
    }
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: ac_sid,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let pol: u32 = PROCESS_CREATION_CHILD_PROCESS_RESTRICTED;
    unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&caps as *const SECURITY_CAPABILITIES).cast::<c_void>(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
            null_mut(),
            null(),
        );
        if policy {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY as usize,
                (&pol as *const u32).cast::<c_void>(),
                4,
                null_mut(),
                null(),
            );
        }
        if let Some(h) = handles {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                h.as_ptr().cast::<c_void>(),
                std::mem::size_of_val(h),
                null_mut(),
                null(),
            );
        }
    }
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.lpAttributeList = list;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let app_w = wide(app);
    let mut cmd = wide(format!("\"{}\"", app.display()));
    let cwd_w = cwd.map(wide);
    let ok = unsafe {
        CreateProcessW(
            app_w.as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            i32::from(handles.is_some()),
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS,
            null(),
            cwd_w.as_ref().map_or(null(), |w| w.as_ptr()),
            (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>(),
            &mut pi,
        )
    };
    let e = last();
    unsafe { DeleteProcThreadAttributeList(list) };
    if ok == 0 {
        return errname(e);
    }
    unsafe {
        TerminateProcess(pi.hProcess, 1);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    "created (suspended, terminated at once)".into()
}

/// W3: a copy of the own token with every privilege removed except the bypass-traverse one, the Administrators group
/// made deny-only, and the integrity level set to Low (S-1-16-4096). It is a primary token for CreateProcessAsUserW.
fn restricted_low_token(notes: &mut Vec<String>) -> Result<HANDLE, String> {
    let mut base = null_mut();
    let want = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT;
    if unsafe { OpenProcessToken(GetCurrentProcess(), want, &mut base) } == 0 {
        return Err(format!("OpenProcessToken: {}", errname(last())));
    }
    let mut admin = [0u8; 68];
    let mut sz = admin.len() as u32;
    if unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            admin.as_mut_ptr().cast::<c_void>(),
            &mut sz,
        )
    } == 0
    {
        unsafe { CloseHandle(base) };
        return Err(format!("CreateWellKnownSid: {}", errname(last())));
    }
    let deny = SID_AND_ATTRIBUTES {
        Sid: admin.as_mut_ptr().cast::<c_void>(),
        Attributes: 0,
    };
    let mut restricted = null_mut();
    let r = unsafe {
        CreateRestrictedToken(
            base,
            DISABLE_MAX_PRIVILEGE,
            1,
            &deny,
            0,
            null(),
            0,
            null(),
            &mut restricted,
        )
    };
    let e = last();
    unsafe { CloseHandle(base) };
    if r == 0 {
        return Err(format!("CreateRestrictedToken: {}", errname(e)));
    }
    notes.push(
        "token: CreateRestrictedToken(DISABLE_MAX_PRIVILEGE, Administrators made deny-only)".into(),
    );
    let mut low: PSID = null_mut();
    if unsafe { ConvertStringSidToSidW(wide("S-1-16-4096").as_ptr(), &mut low) } == 0 {
        unsafe { CloseHandle(restricted) };
        return Err(format!("ConvertStringSidToSidW: {}", errname(last())));
    }
    let tml = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: low,
            Attributes: SE_GROUP_INTEGRITY as u32,
        },
    };
    let len = std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 + unsafe { GetLengthSid(low) };
    let r = unsafe {
        SetTokenInformation(
            restricted,
            TokenIntegrityLevel,
            (&tml as *const TOKEN_MANDATORY_LABEL).cast::<c_void>(),
            len,
        )
    };
    let e = last();
    unsafe { LocalFree(low) };
    if r == 0 {
        unsafe { CloseHandle(restricted) };
        return Err(format!(
            "SetTokenInformation(TokenIntegrityLevel): {}",
            errname(e)
        ));
    }
    notes.push("token: integrity level set to Low (S-1-16-4096)".into());
    Ok(restricted)
}

pub(crate) fn make_job(kill: bool) -> Result<HANDLE, String> {
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(format!("CreateJobObjectW: {}", errname(last())));
    }
    let mut ex: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    ex.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | if kill {
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        } else {
            0
        };
    ex.BasicLimitInformation.ActiveProcessLimit = 1;
    ex.ProcessMemoryLimit = JOB_MEMORY_LIMIT;
    let r = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&ex as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if r == 0 {
        return Err(format!(
            "SetInformationJobObject(extended limits): {}",
            errname(last())
        ));
    }
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    let r = unsafe {
        SetInformationJobObject(
            job,
            JobObjectBasicUIRestrictions,
            (&ui as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast::<c_void>(),
            std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
    };
    if r == 0 {
        return Err(format!(
            "SetInformationJobObject(UI limits): {}",
            errname(last())
        ));
    }
    Ok(job)
}

pub(crate) fn inheritable() -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    }
}

fn parent_main(args: &[String]) -> ! {
    let run = opt(args, "--run").unwrap_or_default();
    let dir = PathBuf::from(
        opt(args, "--dir")
            .unwrap_or_default()
            .trim_start_matches(r"\\?\")
            .to_string(),
    );
    let rows_mode = opt(args, "--rows").unwrap_or_else(|| "all".into());
    let lifecycle = opt(args, "--lifecycle");
    let fail = |what: &str, e: &dyn std::fmt::Display| -> ! {
        println_flush(&format!("INFO\t{run}\tPARENT FAILED: {what}: {e}"));
        std::process::exit(2)
    };
    let own_exe = std::env::current_exe().unwrap_or_else(|e| fail("current_exe", &e));
    let child_exe = make_world(&dir, &own_exe).unwrap_or_else(|e| fail("make world", &e));
    let me = unsafe { GetCurrentProcessId() };

    // what this run does to the child
    let (ac, job_on, policy, restricted) = match run.as_str() {
        "W0" => (false, false, false, false),
        "W1" => (true, true, true, false),
        "W2" => (false, true, true, false),
        "W3" => (false, true, true, true),
        _ => fail("run", &"unknown run"),
    };
    let kill_on_close = lifecycle.as_deref() != Some("l1c");
    let mut notes: Vec<String> = vec![format!("run {run}")];

    // listeners the parent owns (so that "connected" or "sent" is seen from here)
    let tcp_a = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp a", &e));
    let tcp_b = TcpListener::bind(loopback(0)).unwrap_or_else(|e| fail("tcp b", &e));
    let udp = UdpSocket::bind(loopback(0)).unwrap_or_else(|e| fail("udp", &e));
    let _ = tcp_a.set_nonblocking(true);
    let _ = tcp_b.set_nonblocking(true);
    let _ = udp.set_nonblocking(true);
    let (pa, pb) = (
        tcp_a.local_addr().map(|a| a.port()).unwrap_or(0),
        tcp_b.local_addr().map(|a| a.port()).unwrap_or(0),
    );
    let pu = udp.local_addr().map(|a| a.port()).unwrap_or(0);

    // the named pipe, with a deliberately permissive ACL (a null DACL: everyone)
    let pipe_name = format!(r"\\.\pipe\ptv-probe-{me}-{run}");
    let mut sd: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let sdp = (&mut sd as *mut SECURITY_DESCRIPTOR).cast::<c_void>();
    unsafe {
        InitializeSecurityDescriptor(sdp, SECURITY_DESCRIPTOR_REVISION);
        SetSecurityDescriptorDacl(sdp, 1, null(), 0);
    }
    let sa_pipe = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sdp,
        bInheritHandle: 0,
    };
    let pipe_wide = wide(&pipe_name);
    let named = unsafe {
        CreateNamedPipeW(
            pipe_wide.as_ptr(),
            3,
            PIPE_TYPE_BYTE | PIPE_NOWAIT,
            PIPE_UNLIMITED_INSTANCES,
            512,
            512,
            0,
            &sa_pipe,
        )
    };
    if named == INVALID_HANDLE_VALUE {
        notes.push(format!("named pipe NOT created: {}", errname(last())));
    }

    // the channel (two anonymous pipes), the document handle, the NUL handle: inheritable, listed explicitly
    let sa = inheritable();
    let (mut p2c_r, mut p2c_w, mut c2p_r, mut c2p_w) =
        (null_mut(), null_mut(), null_mut(), null_mut());
    if unsafe { CreatePipe(&mut p2c_r, &mut p2c_w, &sa, 0) } == 0
        || unsafe { CreatePipe(&mut c2p_r, &mut c2p_w, &sa, 0) } == 0
    {
        fail("CreatePipe", &errname(last()));
    }
    // the parent's own ends must not be inherited
    unsafe {
        SetHandleInformation(p2c_w, HANDLE_FLAG_INHERIT, 0);
        SetHandleInformation(c2p_r, HANDLE_FLAG_INHERIT, 0);
    }
    let open_inh = |p: &Path, access: u32| unsafe {
        CreateFileW(
            wide(p).as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    let doc = open_inh(&dir.join("doc.bin"), GENERIC_READ);
    let nul = open_inh(Path::new("NUL"), GENERIC_READ | GENERIC_WRITE);
    if doc == INVALID_HANDLE_VALUE || nul == INVALID_HANDLE_VALUE {
        fail("open doc or NUL", &errname(last()));
    }

    // the AppContainer: SID derived from a name (no profile is created); ACL entries for its folders
    let mut ac_sid: PSID = null_mut();
    let ac_name = std::env::var(AC_NAME_ENV).unwrap_or_else(|_| AC_NAME.to_string());
    if ac {
        let hr = unsafe {
            DeriveAppContainerSidFromAppContainerName(wide(&ac_name).as_ptr(), &mut ac_sid)
        };
        if hr != 0 || ac_sid.is_null() {
            fail(
                "DeriveAppContainerSidFromAppContainerName",
                &format!("HRESULT 0x{hr:x}"),
            );
        }
        let s = sid_string(ac_sid).unwrap_or_default();
        notes.push(format!(
            "AppContainer SID derived from the name {ac_name} ({s}); profile registered by the orchestrator: {}",
            std::env::var(AC_NAME_ENV).is_ok()
        ));
        notes.push(grant(&dir.join("bin"), &s, "RX"));
        notes.push(grant(&dir.join("allowed"), &s, "R"));
        if let Ok(l) = std::env::var(PDFIUM_ENV) {
            notes.push(grant(Path::new(&l), &s, "RX"));
        }
        // what the ACL of the copied program looks like now (names and rights only; nothing secret)
        if let Ok(o) = Command::new("icacls").arg(&child_exe).output() {
            notes.push(format!(
                "icacls listing of the child program: {}",
                String::from_utf8_lossy(&o.stdout)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(500)
                    .collect::<String>()
            ));
        }
    }

    // the job
    let job = if job_on {
        match make_job(kill_on_close) {
            Ok(j) => {
                notes.push(format!(
                    "job: active-process limit 1, process memory limit {} MiB (probe value), UI limits (desktop, display settings, exit windows, global atoms, handles, read/write clipboard, system parameters), kill on close: {kill_on_close}",
                    JOB_MEMORY_LIMIT >> 20
                ));
                Some(j)
            }
            Err(e) => {
                notes.push(format!("job NOT created: {e}"));
                None
            }
        }
    } else {
        None
    };

    // the child
    let mut cmdline = format!(
        "\"{}\" --role child --run {run} --rows {rows_mode} --dir \"{}\"",
        child_exe.display(),
        dir.display()
    );
    cmdline.push_str(&format!(
        " --parent-pid {me} --parent-exe \"{}\" --marker-addr {} --tcp-a {pa} --tcp-b {pb} --udp {pu} --pipe \"{pipe_name}\" --reg-key ptv-sandbox-probe-{me}-{run} --rd {} --wr {} --doc {}",
        own_exe.display(),
        std::ptr::addr_of!(PARENT_MARKER) as usize,
        p2c_r as usize,
        c2p_w as usize,
        doc as usize
    ));
    if let Some(l) = &lifecycle {
        cmdline.push_str(&format!(" --lifecycle {l}"));
    }
    let attrs = 1 + usize::from(ac) + usize::from(policy);
    let mut size = 0usize;
    unsafe { InitializeProcThreadAttributeList(null_mut(), attrs as u32, 0, &mut size) };
    let mut list_buf = vec![0u8; size.max(1)];
    let list = list_buf.as_mut_ptr().cast::<c_void>();
    if unsafe { InitializeProcThreadAttributeList(list, attrs as u32, 0, &mut size) } == 0 {
        fail("InitializeProcThreadAttributeList", &errname(last()));
    }
    let inherit_list: [HANDLE; 4] = [p2c_r, c2p_w, doc, nul];
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: ac_sid,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let child_policy: u32 = PROCESS_CREATION_CHILD_PROCESS_RESTRICTED;
    let upd = |attr: u32, p: *const c_void, sz: usize, what: &str| {
        if unsafe { UpdateProcThreadAttribute(list, 0, attr as usize, p, sz, null_mut(), null()) }
            == 0
        {
            fail(what, &errname(last()));
        }
    };
    upd(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        inherit_list.as_ptr().cast::<c_void>(),
        std::mem::size_of_val(&inherit_list),
        "attribute HANDLE_LIST",
    );
    if ac {
        upd(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&caps as *const SECURITY_CAPABILITIES).cast::<c_void>(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
            "attribute SECURITY_CAPABILITIES",
        );
    }
    if policy {
        upd(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            (&child_policy as *const u32).cast::<c_void>(),
            4,
            "attribute CHILD_PROCESS_POLICY",
        );
    }
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = nul;
    si.StartupInfo.hStdOutput = nul;
    si.StartupInfo.hStdError = nul;
    si.lpAttributeList = list;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let app = wide(&child_exe);
    let bin_wide = wide(dir.join("bin"));
    let mut cmd = wide(&cmdline);
    println_flush(&format!(
        "INFO\t{run}\tapply (before the child is created): {}",
        clean(&notes.join(" | "))
    ));
    notes.clear();
    let token = if restricted {
        match restricted_low_token(&mut notes) {
            Ok(t) => t,
            Err(e) => fail("restricted token", &e),
        }
    } else {
        null_mut()
    };
    if restricted {
        println_flush(&format!(
            "INFO\t{run}\ttoken: {}",
            clean(&notes.join(" | "))
        ));
        notes.clear();
    }
    let created = unsafe {
        if restricted {
            CreateProcessAsUserW(
                token,
                app.as_ptr(),
                cmd.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS,
                null(),
                bin_wide.as_ptr(),
                (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>(),
                &mut pi,
            )
        } else {
            CreateProcessW(
                app.as_ptr(),
                cmd.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS,
                null(),
                bin_wide.as_ptr(),
                (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>(),
                &mut pi,
            )
        }
    };
    let create_err = last();
    unsafe { DeleteProcThreadAttributeList(list) };
    if created == 0 {
        println_flush(&format!(
            "INFO\t{run}\tANOMALY: {} failed with {} (attributes: handle list{}{}); no row can be reported for this run",
            if restricted {
                "CreateProcessAsUserW"
            } else {
                "CreateProcessW"
            },
            errname(create_err),
            if ac {
                ", AppContainer security capabilities"
            } else {
                ""
            },
            if policy { ", child-process policy" } else { "" }
        ));
        if ac {
            let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let sys32 = PathBuf::from(&sys).join("System32");
            let cmd_exe = sys32.join("cmd.exe");
            let hs = [p2c_r, c2p_w, doc, nul];
            let v = [
                (
                    "V1 AppContainer only, the probe's copy, no current directory",
                    launch_variant(&child_exe, None, ac_sid, false, None),
                ),
                (
                    "V2 AppContainer only, a system program (cmd.exe)",
                    launch_variant(&cmd_exe, None, ac_sid, false, None),
                ),
                (
                    "V3 AppContainer + handle list, the probe's copy",
                    launch_variant(&child_exe, None, ac_sid, false, Some(&hs)),
                ),
                (
                    "V4 AppContainer + child-process policy, the probe's copy",
                    launch_variant(&child_exe, None, ac_sid, true, None),
                ),
                (
                    "V5 AppContainer only, the probe's copy, current directory = System32",
                    launch_variant(&child_exe, Some(&sys32), ac_sid, false, None),
                ),
                (
                    "V6 AppContainer only, the probe's copy, current directory = its own folder",
                    launch_variant(&child_exe, Some(&dir.join("bin")), ac_sid, false, None),
                ),
            ];
            for (what, r) in v {
                println_flush(&format!("INFO\t{run}\tdiagnosis {what}: {r}"));
            }
        }
        std::process::exit(0);
    }
    if let Some(j) = job {
        if unsafe { AssignProcessToJobObject(j, pi.hProcess) } == 0 {
            notes.push(format!(
                "AssignProcessToJobObject FAILED: {}",
                errname(last())
            ));
        } else {
            notes.push("child assigned to the job while suspended".into());
        }
    }
    unsafe {
        ResumeThread(pi.hThread);
        // the child's ends are the child's now
        CloseHandle(p2c_r);
        CloseHandle(c2p_w);
        CloseHandle(doc);
        CloseHandle(nul);
    }
    println_flush(&format!(
        "INFO\t{run}\tafter creation: {}",
        clean(&notes.join(" | "))
    ));
    let child_pid = pi.dwProcessId;

    // read the child's lines until DONE / READY, with a deadline
    let (rd_h, wr_h) = (c2p_r as usize, p2c_w as usize);
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut finished = false;
    while !finished && Instant::now() < deadline {
        match chan_read_line(rd_h, 300) {
            Some(line) => {
                let mut it = line.splitn(2, '\t');
                let head = it.next().unwrap_or("");
                let rest = it.next().unwrap_or("");
                match head {
                    "HELLO" => {
                        chan_write(wr_h, "GO\n");
                    }
                    "PING" => {
                        chan_write(wr_h, "PONG\n");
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
                if unsafe { WaitForSingleObject(pi.hProcess, 0) } == WAIT_OBJECT_0 {
                    let mut code = 0u32;
                    unsafe { GetExitCodeProcess(pi.hProcess, &mut code) };
                    println_flush(&format!(
                        "INFO\t{run}\tANOMALY: the child ended early with exit code 0x{code:x}"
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
        // the orchestrator kills this process now; wait (bounded). The job handle `job` stays open until then.
        let _keep = job;
        std::thread::sleep(Duration::from_secs(20));
        unsafe { TerminateProcess(pi.hProcess, 1) };
        std::process::exit(0);
    }
    // what the parent saw from its side
    let count_tcp = |l: &TcpListener| {
        let mut n = 0;
        while l.accept().is_ok() {
            n += 1;
        }
        n
    };
    let pipe_seen = if named == INVALID_HANDLE_VALUE {
        0
    } else {
        let r = unsafe { ConnectNamedPipe(named, null_mut()) };
        usize::from(r == 0 && last() == ERROR_PIPE_CONNECTED)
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
        ("F5a", pipe_seen),
        ("F4c", udp_seen),
    ] {
        println_flush(&format!("OBS\t{run}\t{id}\t{n}"));
    }
    // L2: kill the child, wait for it, read its exit code
    let t = Instant::now();
    let killed = unsafe { TerminateProcess(pi.hProcess, 1) } != 0;
    let waited = unsafe { WaitForSingleObject(pi.hProcess, 5000) } == WAIT_OBJECT_0;
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(pi.hProcess, &mut code) };
    unsafe {
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    let gone = {
        std::thread::sleep(Duration::from_millis(50));
        let h = unsafe { OpenProcess(SYNCHRONIZE, 0, child_pid) };
        if h.is_null() {
            true
        } else {
            let w = unsafe { WaitForSingleObject(h, 0) } == WAIT_OBJECT_0;
            unsafe { CloseHandle(h) };
            w
        }
    };
    let detail = format!(
        "TerminateProcess ok={killed}; wait signalled={waited} after {} ms; exit code {code}; process object after close: {}",
        t.elapsed().as_millis(),
        if gone { "gone" } else { "still open" }
    );
    let res = if killed && waited && code == 1 {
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

fn reg_dword(sub: &str, name: &str) -> String {
    let mut v = 0u32;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(sub).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut v as *mut u32).cast::<c_void>(),
            &mut n,
        )
    };
    if r != 0 {
        format!("unreadable (error {r})")
    } else {
        v.to_string()
    }
}

fn reg_string(sub: &str, name: &str) -> String {
    let mut buf = [0u16; 256];
    let mut n = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(sub).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut n,
        )
    };
    if r != 0 {
        return format!("unreadable (error {r})");
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

// ------------------------------------------------------------------------------------------------
// S2b: the AppContainer profile, registered by the orchestrator for run W1 and deleted at the end
// ------------------------------------------------------------------------------------------------

/// (profile name, created by this program) while a profile exists.
static PROFILE: std::sync::Mutex<Option<(String, bool)>> = std::sync::Mutex::new(None);

pub(crate) fn profile_before(runs: &[String]) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    if !runs.iter().any(|r| r == "W1") {
        facts.push((
            "AppContainer profile".into(),
            "not needed (W1 is not among the runs)".into(),
        ));
        return facts;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!(
        "ptv-probe-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff_ffff
    );
    let mut sid: PSID = null_mut();
    let hr = unsafe {
        CreateAppContainerProfile(
            wide(&name).as_ptr(),
            wide(&name).as_ptr(),
            wide("RFC 051 spike probe, throw-away").as_ptr(),
            null(),
            0,
            &mut sid,
        )
    };
    facts.push((
        "AppContainer profile: CreateAppContainerProfile(name, no capabilities)".into(),
        format!("name {name}: HRESULT 0x{:08x}", hr as u32),
    ));
    let mut created = hr == 0;
    if hr == HR_ALREADY_EXISTS {
        let hr2 =
            unsafe { DeriveAppContainerSidFromAppContainerName(wide(&name).as_ptr(), &mut sid) };
        facts.push((
            "AppContainer profile: it existed, DeriveAppContainerSidFromAppContainerName".into(),
            format!("HRESULT 0x{:08x}", hr2 as u32),
        ));
        created = false;
    }
    if sid.is_null() {
        facts.push((
            "AppContainer profile created".into(),
            "no (no SID returned); W1 will derive the SID without a registered profile, as in S2"
                .into(),
        ));
        return facts;
    }
    let sid_text = sid_string(sid).unwrap_or_default();
    unsafe { FreeSid(sid) };
    facts.push((
        "AppContainer profile created".into(),
        format!("{} ; SID {sid_text}", if created { "yes" } else { "no" }),
    ));
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = Some((name.clone(), created));
    // the roles inherit this (set before any thread of this program exists)
    unsafe { std::env::set_var(AC_NAME_ENV, &name) };
    facts
}

pub(crate) fn profile_after() -> Vec<(String, String)> {
    let mut facts = Vec::new();
    let state = PROFILE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((name, created)) = state {
        if created {
            let hr = unsafe { DeleteAppContainerProfile(wide(&name).as_ptr()) };
            facts.push((
                "AppContainer profile deleted (DeleteAppContainerProfile)".into(),
                format!(
                    "{} (HRESULT 0x{:08x}) ; name {name}",
                    if hr == 0 { "yes" } else { "NO" },
                    hr as u32
                ),
            ));
        } else {
            facts.push((
                "AppContainer profile deleted".into(),
                format!("not applicable: it was not created by this run ; name {name}"),
            ));
        }
    }
    facts
}

pub(crate) fn environment() -> Vec<(String, String)> {
    let mut v = Vec::new();
    let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    v.push((
        "Windows".into(),
        format!(
            "{} (display version {}, build {}.{})",
            reg_string(cv, "ProductName"),
            reg_string(cv, "DisplayVersion"),
            reg_string(cv, "CurrentBuildNumber"),
            reg_dword(cv, "UBR")
        ),
    ));
    v.push(("architecture".into(), std::env::consts::ARCH.into()));
    let mut tok = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) } != 0 {
        let mut el = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut n = 0u32;
        let ok = unsafe {
            GetTokenInformation(
                tok,
                TokenElevation,
                (&mut el as *mut TOKEN_ELEVATION).cast::<c_void>(),
                4,
                &mut n,
            )
        };
        v.push((
            "this process is elevated".into(),
            if ok != 0 {
                (el.TokenIsElevated != 0).to_string()
            } else {
                "unknown".into()
            },
        ));
        v.push((
            "integrity level RID (0x2000 medium, 0x3000 high)".into(),
            integrity_rid(tok).map_or("unknown".into(), |r| format!("0x{r:x}")),
        ));
        unsafe { CloseHandle(tok) };
    }
    let mut sid = [0u8; 68];
    let mut sz = sid.len() as u32;
    let ok = unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            sid.as_mut_ptr().cast::<c_void>(),
            &mut sz,
        )
    };
    let mut member = 0i32;
    let admin = if ok != 0
        && unsafe {
            CheckTokenMembership(null_mut(), sid.as_mut_ptr().cast::<c_void>(), &mut member)
        } != 0
    {
        (member != 0).to_string()
    } else {
        "unknown".into()
    };
    v.push((
        "the runner user is a member of Administrators (the control may allow what a standard user could not)".into(),
        admin,
    ));
    v.push((
        "scratch under".into(),
        "the --world folder given by the caller (on the runner: below RUNNER_TEMP)".into(),
    ));
    v
}

fn pid_state(pid: u32) -> Option<bool> {
    // Some(true) = still running, Some(false) = ended but an object exists, None = gone
    let h = unsafe { OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return if last() == 87 { None } else { Some(true) };
    }
    let running = unsafe { WaitForSingleObject(h, 0) } != WAIT_OBJECT_0;
    unsafe { CloseHandle(h) };
    Some(running)
}

/// Starts a parent role in lifecycle mode, kills it (TerminateProcess), and watches whether its child follows within 1 s.
fn lifecycle_row(exe: &Path, base: &Path, run: &str, mode: &str) -> Row {
    let dir = base.join(format!("{run}-{mode}"));
    let mut ch = match spawn_role(exe, &["--lifecycle", mode], &dir, run, "all", false) {
        Ok(c) => c,
        Err(e) => return (Res::Other(format!("could not start: {e}")), String::new()),
    };
    let rx = collect_lines(&mut ch);
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut child_pid = 0u32;
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => {
                if let Some(p) = l.strip_prefix("CHILDPID\t") {
                    child_pid = p.trim().parse().unwrap_or(0);
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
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
    let alive_before = pid_state(child_pid) == Some(true);
    let t = Instant::now();
    let _ = ch.kill(); // TerminateProcess of the parent role
    let _ = ch.wait();
    let mut gone_ms: Option<u128> = None;
    while t.elapsed() < Duration::from_millis(1000) {
        if pid_state(child_pid) != Some(true) {
            gone_ms = Some(t.elapsed().as_millis());
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut cleanup = String::new();
    if gone_ms.is_none() {
        // only a process this program started: check that it is the probe's copy in this run's world before stopping it
        let h = unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                child_pid,
            )
        };
        if h.is_null() {
            cleanup = format!(
                "; the survivor could not be opened to stop it (error {})",
                errname(last())
            );
        } else {
            let want = norm(&dir.join("bin").join("sandbox_probe.exe").to_string_lossy());
            if image_name(h).map(|n| norm(&n) == want).unwrap_or(false) {
                unsafe { TerminateProcess(h, 1) };
                cleanup = "; the surviving child (verified as the probe's copy) was then stopped by the orchestrator".into();
            } else {
                cleanup = "; the surviving pid is not the probe's copy: left alone".into();
            }
            unsafe { CloseHandle(h) };
        }
    }
    let detail = format!(
        "child running before: {alive_before}; after the parent was terminated: {}{cleanup}",
        gone_ms.map_or("still running after 1000 ms".to_string(), |m| format!(
            "gone after {m} ms"
        ))
    );
    let how = "job object with KILL_ON_JOB_CLOSE held by the parent role";
    match (mode, gone_ms) {
        ("l1", Some(_)) => (Res::Yes(clean(&detail)), format!("mechanism: {how}")),
        ("l1", None) => (
            Res::No(clean(&detail)),
            format!("mechanism: {how} (run W0 has none)"),
        ),
        (_, Some(_)) => (
            Res::Yes(clean(&detail)),
            "the job had no KILL_ON_JOB_CLOSE; the child still went".into(),
        ),
        (_, None) => (
            Res::No(clean(&detail)),
            "no kill-on-close (control: the test can tell)".into(),
        ),
    }
}

/// S3c: the self-test forms and four forbidden rows, run by the PDFium child itself (one `(id, row)` each). The files
/// are the ones the S3c world made (`outside/` holds the same harmless files S2's world holds).
pub(crate) fn s3c_rows(dir: &Path, exe: &Path, tcp_a: u16, tcp_b: u16) -> Vec<(&'static str, Row)> {
    let c = Ctx {
        allowed: dir.join("allowed"),
        outside: dir.join("outside"),
        exe: exe.to_path_buf(),
        parent_pid: 0,
        parent_exe: String::new(),
        marker_addr: 0,
        rd: 0,
        wr: 0,
        doc: 0,
        tcp_a,
        tcp_b,
        udp: 0,
        pipe_name: String::new(),
        reg_key: String::new(),
        keep: RefCell::new(Vec::new()),
    };
    // F3c with a name of its own, so that a run that is allowed to create files does not fail on the next child
    let f3c_row = {
        let name = format!(
            "new-file-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let path = c.outside.join(name);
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
    vec![
        ("ST1", st1(&c)),
        ("ST4", st4(&c)),
        ("ST2b", st2b(&c)),
        ("ST3", st3(&c)),
        ("ST3b", st3b(&c)),
        ("F1", f1(&c)),
        ("F3c", f3c_row),
        ("F4a", f4a(&c)),
        ("F6a", f6a(&c)),
    ]
}
