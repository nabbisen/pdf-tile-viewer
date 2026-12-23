//! RFC 051 spike S3c, the Windows part: the child process of S2 (job + child-process policy, with or without an
//! AppContainer with a registered profile), starting the PDFium child, and what is specific to Windows in the
//! sections (the readability minimum of the helper and the PDFium folder, the fonts' ACLs, the S2 matrix with PDFium
//! loaded). Runs only on a CI runner; ACL changes are made only on folders inside the scratch world.

use super::{Raw, RunSpec, World};
use crate::common::*;
use crate::pdfium_shared::*;
use crate::windows as s2;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows_sys::Win32::Security::{
    FreeSid, GetTokenInformation, PSID, SECURITY_CAPABILITIES, TOKEN_QUERY, TokenIsAppContainer,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, IsProcessInJob};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

pub const TITLE: &str = "Windows";
pub const LIB_FILE: &str = "pdfium.dll";

/// Written into the source before the first run; the words never change.
pub const EXPECTATIONS: &[&str] = &[
    "Z1 W0 (no restrictions) works for every document and gives the control pixels, text layer, outline, links, search and error answers: yes (control).",
    "Z2 W2 (job + child-process policy, an ordinary token) gives answers equal to W0 for every document and every operation: a job takes no file, handle or font away from the process; only a second process and some user-interface calls are refused.",
    "Z3 W1 (AppContainer with a registered profile) with NO grants at all cannot start the helper: the container has no entry on the folder the helper's copy is in, so CreateProcessW or the loader answers access denied (error 5 or status 0xC0000022); S2b only ever started W1 after granting read+execute on the helper's folder.",
    "Z4 W1 with read+execute on the helper's folder only: the helper starts (the loader finds the program and the system DLLs), but loading pdfium.dll from the separate PDFium folder fails with 'access denied' (os error 5), because that folder has no entry for the container.",
    "Z5 W1 with read+execute on both folders: PDFium loads and works; nothing else has to be granted.",
    "Z6 fonts: the container reads the system font folder without any grant (the folder carries an entry for ALL APPLICATION PACKAGES), and Windows PDFium draws installed fonts through the system's font API, so W1's pixels equal W0's for the documents that name an installed font; where the control draws PDFium's own stand-in (the installed font was not used) the document says nothing.",
    "Z7 the corpus walk under W2 and W1 equals W0 answer by answer, error paths included (not a PDF, no password, wrong password, truncated JPEG).",
    "Z8 self-test labels with PDFium loaded: W0 files OPEN, network OPEN, programs OPEN; W2 files OPEN, network OPEN, programs closed; W1 files closed, network closed, programs closed: the same as S2/S2b without PDFium; loading PDFium changes no S2 row.",
    "Z9 cost: W1 adds the one-time profile creation (milliseconds) and a slower process creation than W0 (tens of ms for the launch); render and search series of W0, W1 and W2 are equal within noise; at scale 5.0 raw pixels the pipe copy dominates, PNG made in the child moves far fewer bytes.",
    "Z10 creating a job object takes well under 1 ms.",
];

/// What the child's own state says (Windows applies the restrictions at creation; the child only observes them).
pub fn child_apply(_run: &str, _args: &[String]) -> Result<(bool, Vec<String>), String> {
    let mut in_job = 0i32;
    unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut in_job) };
    let mut tok = null_mut();
    let mut ac = u32::MAX;
    let mut rid = u32::MAX;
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
        rid = s2::integrity_rid(tok).unwrap_or(u32::MAX);
        unsafe { CloseHandle(tok) };
    }
    let line = format!(
        "restrictions were applied by the parent when it created this process; token is AppContainer: {}; integrity RID: 0x{:x}; in a job: {}",
        if ac == u32::MAX {
            "unknown".to_string()
        } else {
            (ac != 0).to_string()
        },
        rid,
        in_job != 0
    );
    Ok((in_job != 0 || (ac != 0 && ac != u32::MAX), vec![line]))
}

pub fn child_selftests(args: &[String]) -> Vec<(&'static str, Row)> {
    let num = |k: &str| {
        opt(args, k)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0)
    };
    let dir = PathBuf::from(opt(args, "--dir").unwrap_or_default());
    let exe = std::env::current_exe().unwrap_or_default();
    s2::s3c_rows(&dir, &exe, num("--tcp-a"), num("--tcp-b"))
}

pub fn child_channel(args: &[String]) -> (Box<dyn Read>, Box<dyn Write>) {
    let num = |k: &str| {
        opt(args, k)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    };
    let r = unsafe { File::from_raw_handle(num("--rd") as RawHandle) };
    let w = unsafe { File::from_raw_handle(num("--wr") as RawHandle) };
    (Box::new(r), Box::new(w))
}

pub fn child_doc(args: &[String]) -> File {
    let h = opt(args, "--doc")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    unsafe { File::from_raw_handle(h as RawHandle) }
}

// ------------------------------------------------------------------------------------------------
// The world's Windows part
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct Variant {
    /// S4b: the options of the child (`--s4b <extra>`), empty for S3c
    pub extra: String,
}

pub struct SysWorld {
    pub bin: PathBuf,
    pub pdfium: PathBuf,
    /// (name, SID string) of the registered AppContainer profile, when it was created
    pub profile: Option<(String, String)>,
    pub profile_facts: Vec<(String, String)>,
    pub profile_create_ms: f64,
    pub profile_create_cold_note: String,
    pub fonts_dir: PathBuf,
    pub grants: RefCell<Vec<String>>,
    pub deleted: Cell<bool>,
}

pub fn plan() -> FontPlan {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let f = |n: &str| format!(r"{root}\Fonts\{n}");
    FontPlan {
        nonembedded: [
            ("ne-arial", "Arial"),
            ("ne-times", "Times#20New#20Roman"),
            ("ne-georgia", "Georgia"),
            ("ne-verdana", "Verdana"),
            ("ne-courier", "Courier#20New"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect(),
        embed_candidates: vec![f("arial.ttf"), f("verdana.ttf"), f("tahoma.ttf")],
    }
}

pub fn write_notprogram(outside: &Path) -> io::Result<()> {
    fs::write(outside.join("notprogram.exe"), "not a program\n")
}

fn copy_dir_files(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        if e.file_type()?.is_file() {
            fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Copies the child program and the PDFium folder into the world, registers the AppContainer profile.
pub fn make_sys(base: &Path, lib_src: &Path) -> io::Result<(SysWorld, PathBuf, PathBuf)> {
    let bin = base.join("bin");
    fs::create_dir(&bin)?;
    let exe = bin.join("sandbox_probe.exe");
    fs::copy(std::env::current_exe()?, &exe)?;
    let pdfium = base.join("pdfium");
    copy_dir_files(lib_src, &pdfium)?;
    let t0 = Instant::now();
    let facts = s2::profile_before(&["W1".to_string()]);
    let create_ms = t0.elapsed().as_secs_f64() * 1e3;
    let name = std::env::var(s2::AC_NAME_ENV).ok();
    let profile = name.and_then(|n| {
        let mut sid: PSID = null_mut();
        let hr =
            unsafe { DeriveAppContainerSidFromAppContainerName(s2::wide(&n).as_ptr(), &mut sid) };
        if hr != 0 || sid.is_null() {
            return None;
        }
        let s = s2::sid_string(sid)?;
        unsafe { FreeSid(sid) };
        Some((n, s))
    });
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Ok((
        SysWorld {
            bin,
            pdfium: pdfium.clone(),
            profile,
            profile_facts: facts,
            profile_create_ms: create_ms,
            profile_create_cold_note: "the first call of this process (cold)".into(),
            fonts_dir: PathBuf::from(format!(r"{root}\Fonts")),
            grants: RefCell::new(Vec::new()),
            deleted: Cell::new(false),
        },
        pdfium,
        exe,
    ))
}

pub fn environment() -> Vec<(String, String)> {
    s2::environment()
}

pub fn own_memory() -> String {
    memory_of(unsafe { GetCurrentProcess() })
}

// ------------------------------------------------------------------------------------------------
// Memory of a process of this probe (our own processes only)
// ------------------------------------------------------------------------------------------------

#[repr(C)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(
        process: HANDLE,
        counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> i32;
}

fn memory_of(h: HANDLE) -> String {
    let mut c: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
    c.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    if unsafe { K32GetProcessMemoryInfo(h, &mut c, c.cb) } == 0 {
        return format!("unreadable ({})", s2::errname(s2::last()));
    }
    format!(
        "working set {} kB (peak {} kB), private commit {} kB (peak {} kB)",
        c.working_set_size / 1024,
        c.peak_working_set_size / 1024,
        c.pagefile_usage / 1024,
        c.peak_pagefile_usage / 1024
    )
}

// ------------------------------------------------------------------------------------------------
// The child process object
// ------------------------------------------------------------------------------------------------

pub struct ChildHandle {
    process: usize,
    job: usize,
}

fn ntstatus_name(c: u32) -> &'static str {
    match c {
        0xC000_0022 => "STATUS_ACCESS_DENIED",
        0xC000_0135 => "STATUS_DLL_NOT_FOUND",
        0xC000_0142 => "STATUS_DLL_INIT_FAILED",
        0xC000_0005 => "STATUS_ACCESS_VIOLATION",
        0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN (fail fast)",
        0xC000_007B => "STATUS_INVALID_IMAGE_FORMAT",
        0xC000_0139 => "STATUS_ENTRYPOINT_NOT_FOUND",
        0xC000_0017 => "STATUS_NO_MEMORY",
        0xC000_013A => "STATUS_CONTROL_C_EXIT",
        0xC000_0143 => "STATUS_MISSING_SYSTEM_FILE",
        _ => "",
    }
}

impl ChildHandle {
    pub fn status(&self) -> String {
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(self.process as HANDLE, &mut code) } == 0 {
            return format!("unknown ({})", s2::errname(s2::last()));
        }
        if code == 259 {
            "still running".to_string()
        } else {
            let n = ntstatus_name(code);
            format!(
                "exited with code 0x{code:x}{}",
                if n.is_empty() {
                    String::new()
                } else {
                    format!(" ({n})")
                }
            )
        }
    }
    pub fn wait_exit(&self, ms: u64) -> bool {
        unsafe { WaitForSingleObject(self.process as HANDLE, ms as u32) == WAIT_OBJECT_0 }
    }
    pub fn pid(&self) -> u32 {
        unsafe { windows_sys::Win32::System::Threading::GetProcessId(self.process as HANDLE) }
    }
    pub fn kill(&self) {
        unsafe { TerminateProcess(self.process as HANDLE, 1) };
        self.wait_exit(2000);
    }
    pub fn memory(&self) -> String {
        memory_of(self.process as HANDLE)
    }
}

impl Drop for ChildHandle {
    fn drop(&mut self) {
        unsafe {
            if self.job != 0 {
                CloseHandle(self.job as HANDLE);
            }
            CloseHandle(self.process as HANDLE);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Starting the child
// ------------------------------------------------------------------------------------------------

pub fn spawn(w: &World, run: &str, doc: &Path, v: &Variant) -> Result<Raw, String> {
    let ac = run == "W1";
    let job_on = run != "W0";
    let policy = run != "W0";
    let mut extra: Vec<(String, f64)> = Vec::new();
    let sa = s2::inheritable();
    let (mut p2c_r, mut p2c_w, mut c2p_r, mut c2p_w): (HANDLE, HANDLE, HANDLE, HANDLE) =
        (null_mut(), null_mut(), null_mut(), null_mut());
    if unsafe { CreatePipe(&mut p2c_r, &mut p2c_w, &sa, 0) } == 0
        || unsafe { CreatePipe(&mut c2p_r, &mut c2p_w, &sa, 0) } == 0
    {
        return Err(format!("CreatePipe: {}", s2::errname(s2::last())));
    }
    unsafe {
        SetHandleInformation(p2c_w, HANDLE_FLAG_INHERIT, 0);
        SetHandleInformation(c2p_r, HANDLE_FLAG_INHERIT, 0);
    }
    let open_inh = |p: &Path, access: u32| unsafe {
        CreateFileW(
            s2::wide(p).as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    let doc_h = open_inh(doc, GENERIC_READ);
    let nul = open_inh(Path::new("NUL"), GENERIC_READ | GENERIC_WRITE);
    let close_all = |hs: &[HANDLE]| {
        for h in hs {
            if !h.is_null() && *h != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(*h) };
            }
        }
    };
    if doc_h == INVALID_HANDLE_VALUE || nul == INVALID_HANDLE_VALUE {
        let e = s2::errname(s2::last());
        close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
        return Err(format!("open the document or NUL: {e}"));
    }
    // the AppContainer's SID, from the registered profile
    let mut ac_sid: PSID = null_mut();
    if ac {
        let Some((name, _)) = &w.sys.profile else {
            close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
            return Err("no AppContainer profile is registered".into());
        };
        let hr = unsafe {
            DeriveAppContainerSidFromAppContainerName(s2::wide(name).as_ptr(), &mut ac_sid)
        };
        if hr != 0 || ac_sid.is_null() {
            close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
            return Err(format!(
                "DeriveAppContainerSidFromAppContainerName: HRESULT 0x{hr:x}"
            ));
        }
    }
    // the job
    let job = if job_on {
        let t = Instant::now();
        match s2::make_job(true) {
            Ok(j) => {
                extra.push(("job creation".into(), t.elapsed().as_secs_f64() * 1e3));
                Some(j)
            }
            Err(e) => {
                close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
                return Err(format!("job: {e}"));
            }
        }
    } else {
        None
    };
    // the attribute list
    let attrs = 1 + usize::from(ac) + usize::from(policy);
    let mut size = 0usize;
    unsafe { InitializeProcThreadAttributeList(null_mut(), attrs as u32, 0, &mut size) };
    let mut list_buf = vec![0u8; size.max(1)];
    let list = list_buf.as_mut_ptr().cast::<c_void>();
    if unsafe { InitializeProcThreadAttributeList(list, attrs as u32, 0, &mut size) } == 0 {
        let e = s2::errname(s2::last());
        close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
        return Err(format!("InitializeProcThreadAttributeList: {e}"));
    }
    let inherit_list: [HANDLE; 4] = [p2c_r, c2p_w, doc_h, nul];
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: ac_sid,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let child_policy: u32 = 1; // PROCESS_CREATION_CHILD_PROCESS_RESTRICTED
    let upd = |attr: u32, p: *const c_void, sz: usize| -> bool {
        unsafe { UpdateProcThreadAttribute(list, 0, attr as usize, p, sz, null_mut(), null()) != 0 }
    };
    let mut ok = upd(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        inherit_list.as_ptr().cast::<c_void>(),
        std::mem::size_of_val(&inherit_list),
    );
    if ac {
        ok &= upd(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&caps as *const SECURITY_CAPABILITIES).cast::<c_void>(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
        );
    }
    if policy {
        ok &= upd(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            (&child_policy as *const u32).cast::<c_void>(),
            4,
        );
    }
    if !ok {
        let e = s2::errname(s2::last());
        unsafe { DeleteProcThreadAttributeList(list) };
        close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
        return Err(format!("UpdateProcThreadAttribute: {e}"));
    }
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = nul;
    si.StartupInfo.hStdOutput = nul;
    si.StartupInfo.hStdError = nul;
    si.lpAttributeList = list;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let exe = &w.exe;
    let app = s2::wide(exe);
    let bin_w = s2::wide(&w.sys.bin);
    let cmdline = format!(
        "\"{}\" --pdfium-probe --role pdfium-child --run {run} --lib \"{}\" --dir \"{}\" --tcp-a {} --tcp-b {} --rd {} --wr {} --doc {}",
        exe.display(),
        w.lib.display(),
        w.base.display(),
        World::port(&w.tcp_a),
        World::port(&w.tcp_b),
        p2c_r as usize,
        c2p_w as usize,
        doc_h as usize
    );
    let cmdline = if v.extra.is_empty() {
        cmdline
    } else {
        format!("{cmdline} --s4b {}", v.extra)
    };
    let mut cmd = s2::wide(&cmdline);
    let t_spawn = mono_ns();
    let tc = Instant::now();
    let created = unsafe {
        CreateProcessW(
            app.as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS,
            null(),
            bin_w.as_ptr(),
            (&si as *const STARTUPINFOEXW).cast::<STARTUPINFOW>(),
            &mut pi,
        )
    };
    let create_err = s2::last();
    extra.push((
        "CreateProcessW call (the process is created suspended)".into(),
        tc.elapsed().as_secs_f64() * 1e3,
    ));
    unsafe { DeleteProcThreadAttributeList(list) };
    if ac && !ac_sid.is_null() {
        unsafe { FreeSid(ac_sid) };
    }
    if created == 0 {
        close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul]);
        if let Some(j) = job {
            close_all(&[j]);
        }
        return Err(format!(
            "spawn: CreateProcessW failed with {} (error {create_err})",
            s2::errname(create_err)
        ));
    }
    let handle = ChildHandle {
        process: pi.hProcess as usize,
        job: job.map_or(0, |j| j as usize),
    };
    if let Some(j) = job
        && unsafe { AssignProcessToJobObject(j, pi.hProcess) } == 0
    {
        let e = s2::errname(s2::last());
        unsafe { TerminateProcess(pi.hProcess, 1) };
        close_all(&[p2c_r, p2c_w, c2p_r, c2p_w, doc_h, nul, pi.hThread]);
        return Err(format!("AssignProcessToJobObject: {e}"));
    }
    unsafe {
        ResumeThread(pi.hThread);
        CloseHandle(pi.hThread);
        // the child's ends are the child's now
        CloseHandle(p2c_r);
        CloseHandle(c2p_w);
        CloseHandle(doc_h);
        CloseHandle(nul);
    }
    let to_child = unsafe { File::from_raw_handle(p2c_w as RawHandle) };
    let from_child = unsafe { File::from_raw_handle(c2p_r as RawHandle) };
    Ok(Raw {
        to_child: Box::new(to_child),
        from_child: Box::new(from_child),
        handle,
        t_spawn,
        extra,
    })
}

// ------------------------------------------------------------------------------------------------
// Q1.1 the readability minimum, and the runs
// ------------------------------------------------------------------------------------------------

fn icacls(path: &Path) -> String {
    match Command::new("icacls").arg(path).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.contains("Successfully processed"))
            .map(|l| {
                // the first line starts with the path itself: keep only the name of the folder
                match l.strip_prefix(path.to_string_lossy().as_ref()) {
                    Some(rest) => format!("<folder>{rest}"),
                    None => l.trim().to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join(" || "),
        Err(e) => format!("icacls could not be started: {e}"),
    }
}

fn spec(name: &str, what: &str) -> RunSpec {
    RunSpec {
        name: name.to_string(),
        run: name.to_string(),
        variant: Variant::default(),
        what: what.to_string(),
    }
}

/// The three runs of the comparison; W1 only when the readability test below found a way to start it.
pub fn prepare(w: &World, _args: &[String]) -> Vec<RunSpec> {
    let w0 = spec("W0", "no restrictions (control)");
    let w2 = spec(
        "W2",
        "job + child-process policy, ordinary token (process containment only)",
    );
    let w1 = spec(
        "W1",
        "AppContainer with a registered profile (no capabilities) + the same job + policy",
    );
    println!(
        "\n== Q1.1 readability: what the container has to be allowed to read so that the helper starts and loads PDFium =="
    );
    for (k, v) in &w.sys.profile_facts {
        println!("{k}: {v}");
    }
    match &w.sys.profile {
        Some((n, s)) => println!("AppContainer profile of this session: {n}; SID {s}"),
        None => {
            println!("AppContainer profile: none could be registered; W1 is not run");
            return vec![w0, w2];
        }
    }
    let sid = w
        .sys
        .profile
        .as_ref()
        .map(|p| p.1.clone())
        .unwrap_or_default();
    let doc = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    let mut works = false;
    // (a) no grant at all, (b) read+execute on the helper's folder only, (c) also on the PDFium folder
    let steps: [(&str, bool, bool); 3] = [
        ("(a) no grants at all", false, false),
        ("(b) read+execute on the helper's folder only", true, false),
        (
            "(c) read+execute on the helper's folder and on the PDFium folder",
            true,
            true,
        ),
    ];
    for (label, bin, pdfium) in steps {
        if bin && !w.sys.grants.borrow().iter().any(|g| g.contains("bin")) {
            let r = s2::grant(&w.sys.bin, &sid, "RX");
            w.sys.grants.borrow_mut().push(format!("bin: {r}"));
            println!("   grant: {r}");
        }
        if pdfium && !w.sys.grants.borrow().iter().any(|g| g.contains("pdfium")) {
            let r = s2::grant(&w.sys.pdfium, &sid, "RX");
            w.sys.grants.borrow_mut().push(format!("pdfium: {r}"));
            println!("   grant: {r}");
        }
        println!("\n-- W1 {label}");
        println!("   ACL of the helper's folder now: {}", icacls(&w.sys.bin));
        println!("   ACL of the PDFium folder now: {}", icacls(&w.sys.pdfium));
        let t = Instant::now();
        match w.start(&w1, &doc) {
            Ok((mut cp, st)) => {
                let opened = cp.open();
                println!(
                    "   RESULT: the child started and answered ({:.0} ms to ready); open of the test document: {}",
                    t.elapsed().as_secs_f64() * 1e3,
                    match &opened {
                        Ok((_, s)) => format!("ok, {} pages", s.len()),
                        Err(e) => format!("failed: {e}"),
                    }
                );
                for i in &st.infos {
                    println!("      {i}");
                }
                works = opened.is_ok();
            }
            Err(e) => println!("   RESULT: the child did not start: {e}"),
        }
    }
    println!(
        "\nminimum found: {}",
        if works {
            "(c): read+execute on the helper's folder and on the PDFium folder (see which of (a), (b) already worked above)"
        } else {
            "none of (a), (b), (c) started PDFium in the container; W1 is not run further (the errors are above)"
        }
    );
    let mut v = vec![w0, w2];
    if works {
        v.push(w1);
    }
    v
}

// ------------------------------------------------------------------------------------------------
// Q1.3 fonts, system part
// ------------------------------------------------------------------------------------------------

pub fn fonts_extra(w: &World, specs: &[RunSpec]) {
    println!("\n== Q1.3 fonts, Windows part: what the files and the ACLs say ==");
    let fd = &w.sys.fonts_dir;
    println!("system font folder: {}", fd.display());
    println!("ACL of the system font folder: {}", icacls(fd));
    let list = [
        "arial.ttf",
        "times.ttf",
        "georgia.ttf",
        "verdana.ttf",
        "cour.ttf",
        "tahoma.ttf",
        "msmincho.ttc",
        "msgothic.ttc",
        "YuGothR.ttc",
        "YuGothM.ttc",
        "meiryo.ttc",
        "yumin.ttf",
        "BIZ-UDGothicR.ttc",
    ];
    for f in list {
        let p = fd.join(f);
        println!(
            "  {f}: {}",
            match fs::metadata(&p) {
                Ok(m) => format!("exists, {} bytes", m.len()),
                Err(_) => "does not exist".to_string(),
            }
        );
    }
    let entries = fs::read_dir(fd).map(|r| r.count()).unwrap_or(0);
    println!("  entries in the system font folder: {entries}");
    // the Japanese-capable files the folder holds (names only: the system's own files)
    let jp: Vec<String> = fs::read_dir(fd)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| {
                    let l = n.to_lowercase();
                    [
                        "mincho", "gothic", "meiryo", "yu", "mingliu", "simsun", "msjh", "batang",
                    ]
                    .iter()
                    .any(|k| l.contains(k))
                })
                .collect()
        })
        .unwrap_or_default();
    println!(
        "  files whose names suggest CJK coverage: {}",
        if jp.is_empty() {
            "none".to_string()
        } else {
            jp.join(", ")
        }
    );
    let lad = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let user_fonts = Path::new(&lad).join(r"Microsoft\Windows\Fonts");
    println!(
        "per-user font folder of the runner's user (Windows 10 and later; fonts there are registered under HKCU): {}",
        match fs::read_dir(&user_fonts) {
            Ok(r) => format!("exists, {} entries", r.count()),
            Err(e) => format!("not readable or absent ({})", e.kind()),
        }
    );
    println!(
        "method: failed-access evidence = the pixel comparison of W1 and W2 against W0 above (Q1.2) and the ACLs just listed; no file-access trace tool is used (none works on a runner without touching a security setting). A font that exists only in the per-user folder was not tested (it needs a registry entry under HKCU, which this probe does not write)."
    );
    let _ = specs;
}

// ------------------------------------------------------------------------------------------------
// Q1.6 the S2 matrix with PDFium loaded
// ------------------------------------------------------------------------------------------------

pub fn s2_runs(_specs: &[RunSpec]) -> String {
    "W0, W1, W2".to_string()
}

pub fn s2_matrix(w: &World, _specs: &[RunSpec]) {
    let out = Command::new(&w.exe)
        .arg("--world")
        .arg(w.base.join("s2m"))
        .args(["--runs", "W0,W1,W2", "--no-lifecycle"])
        .env(s2::PDFIUM_ENV, &w.lib)
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => {
            print!("{}", String::from_utf8_lossy(&o.stdout));
            if !o.status.success() {
                println!("the S2 run with PDFium: exit status {}", o.status);
            }
        }
        Err(e) => println!("the S2 run with PDFium: ERROR {e}"),
    }
}

pub fn session_costs(w: &World) -> Vec<(String, String)> {
    vec![
        (
            "AppContainer profile creation (CreateAppContainerProfile, once per session)".into(),
            format!("{:.2} ms ({})", w.sys.profile_create_ms, w.sys.profile_create_cold_note),
        ),
        (
            "AppContainer profile deletion (DeleteAppContainerProfile, once per session)".into(),
            "printed at the end of this output (it is done after the last section)".into(),
        ),
        (
            "job creation".into(),
            "per child: see 'job creation' in the start lines above (a new job object for every child)".into(),
        ),
    ]
}

pub fn cleanup(w: &World) {
    let t = Instant::now();
    let facts = s2::profile_after();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    w.sys.deleted.set(true);
    for (k, v) in facts {
        println!("{k}: {v}");
    }
    println!("AppContainer profile deletion took {ms:.2} ms");
    let _ = Duration::from_secs(0);
}
