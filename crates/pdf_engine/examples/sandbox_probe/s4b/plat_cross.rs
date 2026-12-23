//! S4b on Windows and macOS: the system part of the supervisor (how a child is created, killed and observed, what the
//! child does about crash reports, parent death and the self-test forms). It calls the launch code of S3c
//! (`pdfium_cross/win.rs`, `pdfium_cross/mac.rs`), which in turn is S2b's (Windows: registered AppContainer profile +
//! job object) and S2's (macOS: derived Seatbelt profile + kqueue watcher). CI runners only.

use super::*;
use crate::pdfium_cross::{World, sys};
use std::fs::File;
use std::time::Duration;

pub struct CrossProc(pub sys::ChildHandle);

impl Proc for CrossProc {
    fn kill(&self) {
        self.0.kill();
    }
    fn wait_exit(&self, ms: u64) -> bool {
        self.0.wait_exit(ms)
    }
    fn status(&self) -> String {
        self.0.status()
    }
    fn pid(&self) -> u32 {
        self.0.pid()
    }
}

pub struct CrossHost<'a> {
    pub w: &'a World,
    pub runs: Vec<(String, String)>,
}

#[cfg(target_os = "macos")]
fn m1_rules() -> Vec<(String, String)> {
    // the two rules S3c's iterations found for M1 (output of iteration 4), written here as constants
    vec![
        (
            r#"(allow file-read* (subpath "/System/Library/Fonts"))"#.to_string(),
            "S3c final rule".into(),
        ),
        (
            r#"(allow file-read-metadata (literal "/System/Library"))"#.to_string(),
            "S3c final rule".into(),
        ),
    ]
}

impl Host for CrossHost<'_> {
    fn title(&self) -> String {
        sys::TITLE.to_string()
    }
    fn spawn(&self, run: &str, spec: &str, doc: &Path) -> Result<Spawned, String> {
        #[cfg(windows)]
        let v = sys::Variant {
            extra: spec.to_string(),
        };
        #[cfg(target_os = "macos")]
        let v = sys::Variant {
            rules: if run == "M1" { m1_rules() } else { Vec::new() },
            label: "s4b".into(),
            extra: spec.to_string(),
        };
        let raw = sys::spawn(self.w, run, doc, &v)?;
        Ok(Spawned {
            to: raw.to_child,
            from: raw.from_child,
            proc_: Box::new(CrossProc(raw.handle)),
        })
    }
    fn drain(&self) {
        let _ = self.w.accepts();
    }
    fn doc(&self, name: &str) -> PathBuf {
        self.w.doc(name).map(Path::to_path_buf).unwrap_or_default()
    }
    fn runs(&self) -> Vec<(String, String)> {
        self.runs.clone()
    }
    fn extras(&self, which: &str, o: &Opts) {
        extras(self, which, o);
    }
}

/// The entry of the parent (called by `pdfium_cross::main` for `--s4b`, after the world is made).
pub fn run_cross(w: &World, args: &[String]) {
    let mut runs: Vec<(String, String)> = Vec::new();
    #[cfg(windows)]
    {
        use crate::windows as s2;
        match &w.sys.profile {
            Some((_, sid)) => {
                for p in [&w.sys.bin, &w.sys.pdfium] {
                    let r = s2::grant(p, sid, "RX");
                    println!("grant read+execute to the profile on {}: {r}", p.display());
                }
                runs.push((
                    "restricted (AppContainer, registered profile, job, child-process policy)"
                        .into(),
                    "W1".into(),
                ));
            }
            None => println!("no AppContainer profile could be registered: W1 is not run"),
        }
        runs.push((
            "control (job + child-process policy, ordinary token)".into(),
            "W2".into(),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        runs.push((
            "restricted (derived Seatbelt profile + kqueue watcher)".into(),
            "M1".into(),
        ));
        runs.push((
            "control (no restrictions; the kqueue watcher is on)".into(),
            "M0".into(),
        ));
    }
    let host = CrossHost { w, runs };
    if flag(args, "--s4c") {
        super::run_c(&host, args);
    } else {
        super::run(&host, args);
    }
}

// ------------------------------------------------------------------------------------------------
// The child's part
// ------------------------------------------------------------------------------------------------

pub fn child_io(args: &[String]) -> (File, File) {
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle, RawHandle};
        let num = |k: &str| {
            opt(args, k)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let r = unsafe { File::from_raw_handle(num("--rd") as RawHandle) };
        let w = unsafe { File::from_raw_handle(num("--wr") as RawHandle) };
        (r, w)
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::FromRawFd;
        let _ = args;
        (unsafe { File::from_raw_fd(4) }, unsafe {
            File::from_raw_fd(5)
        })
    }
}

pub fn child_doc(args: &[String]) -> File {
    sys::child_doc(args)
}

pub fn boot(args: &[String], st: &str) -> Boot {
    let run = opt(args, "--run").unwrap_or_default();
    let mut b = Boot::default();
    #[cfg(target_os = "macos")]
    {
        // a child that outlives its parent is ended by the kqueue watcher (set up before the restriction, as in S2)
        match crate::macos::start_watcher_on_parent() {
            Ok(()) => b.lines.push("kqueue watcher on the parent: started".into()),
            Err(e) => b.lines.push(format!("kqueue watcher: {e}")),
        }
    }
    let t = mono_ns();
    // Windows: the restrictions were applied by the parent at creation; `st=none` does not even ask; the other two ask
    // (token, integrity level, job). macOS: the child applies its profile itself, so this always runs.
    let ask = cfg!(target_os = "macos") || st != "none";
    if ask {
        match sys::child_apply(&run, args) {
            Ok((restricted, lines)) => {
                let _ = restricted;
                b.lines.extend(lines);
            }
            Err(e) => {
                eprintln!("applying the restrictions failed: {e}");
                std::process::exit(5);
            }
        }
    }
    b.apply_ns = mono_ns().saturating_sub(t);
    if st == "full" {
        let t = mono_ns();
        for (id, (res, detail)) in sys::child_selftests(args) {
            b.forms.push((
                id.to_string(),
                format!("{}\t{}", res.wire(), clean(&detail)),
            ));
        }
        b.forms_ns = mono_ns().saturating_sub(t);
    }
    b
}

/// What the child does about crash reports before it does anything else (`noerr=1`). Returns what each call returned.
pub fn noerr() -> String {
    #[cfg(windows)]
    {
        use crate::windows as s2;
        use windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode;
        use windows_sys::Win32::System::LibraryLoader::{
            GetModuleHandleW, GetProcAddress, LoadLibraryW,
        };
        // SEM_FAILCRITICALERRORS 0x1 | SEM_NOGPFAULTERRORBOX 0x2: "the system does not invoke Windows Error Reporting"
        let prev = unsafe { SetErrorMode(0x1 | 0x2) };
        let mut h = unsafe { GetModuleHandleW(s2::wide("kernel32.dll").as_ptr()) };
        let mut p = if h.is_null() {
            None
        } else {
            unsafe { GetProcAddress(h, c"WerSetFlags".as_ptr().cast()) }
        };
        let mut dll = "kernel32.dll";
        if p.is_none() {
            h = unsafe { LoadLibraryW(s2::wide("wer.dll").as_ptr()) };
            if !h.is_null() {
                p = unsafe { GetProcAddress(h, c"WerSetFlags".as_ptr().cast()) };
                dll = "wer.dll";
            }
        }
        let wer = match p {
            Some(f) => {
                let f: unsafe extern "system" fn(u32) -> i32 = unsafe { std::mem::transmute(f) };
                // WER_FAULT_REPORTING_NO_UI (0x20 in werapi.h; the documentation page of WerSetFlags lists no number for it)
                let hr = unsafe { f(0x20) };
                format!(
                    "WerSetFlags(WER_FAULT_REPORTING_NO_UI = 0x20) from {dll}: HRESULT 0x{:08x}",
                    hr as u32
                )
            }
            None => "WerSetFlags: not found in kernel32.dll or wer.dll".to_string(),
        };
        format!(
            "SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) returned the previous mode 0x{prev:x}; {wer}"
        )
    }
    #[cfg(target_os = "macos")]
    {
        use crate::macos as s2;
        let lim = s2::Rlimit { cur: 0, max: 0 };
        let r = unsafe { s2::setrlimit(s2::RLIMIT_CORE, &lim) };
        format!("setrlimit(RLIMIT_CORE, 0, 0) returned {r}")
    }
}

/// S4c: the child asks for the default error mode (Windows: `SetErrorMode(0)`, which clears the flags the runner's
/// processes pass on); on macOS there is nothing to ask for.
pub fn defmode() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode;
        let prev = unsafe { SetErrorMode(0) };
        format!("SetErrorMode(0) returned the previous mode 0x{prev:x}; WerSetFlags not called")
    }
    #[cfg(target_os = "macos")]
    {
        "default: the child changes nothing (no setting of the child exists for the crash reporter)"
            .into()
    }
}

pub fn noerr_text() -> String {
    #[cfg(windows)]
    {
        "SetErrorMode(SEM_FAILCRITICALERRORS 0x1 | SEM_NOGPFAULTERRORBOX 0x2) (Microsoft Learn, SetErrorMode: SEM_NOGPFAULTERRORBOX = \"the system does not invoke Windows Error Reporting\"; the mode is per process and inherited by child processes) and WerSetFlags(WER_FAULT_REPORTING_NO_UI) (Microsoft Learn, WerSetFlags: sets the WER reporting settings for the current process; the page of SetErrorMode names this flag as the way to disable the WER UI). Both are called by the child before PDFium is loaded.".into()
    }
    #[cfg(target_os = "macos")]
    {
        "setrlimit(RLIMIT_CORE, 0) (setrlimit(2): RLIMIT_CORE is \"the largest size (in bytes) core file that may be created\"; the page says nothing about the crash reporter, which is a separate service). Called by the child before PDFium is loaded.".into()
    }
}

// ------------------------------------------------------------------------------------------------
// The parent's observations
// ------------------------------------------------------------------------------------------------

fn dir_listing(p: &Path) -> Vec<(String, u64)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let size = e
                .metadata()
                .map(|m| if m.is_file() { m.len() } else { 0 })
                .unwrap_or(0);
            v.push((e.file_name().to_string_lossy().into_owned(), size));
        }
    }
    v.sort();
    v
}

/// Names and sizes (nothing else) of the entries of the systems' crash-report folders (the only reads outside the
/// scratch world; CI runners only).
pub fn report_dirs() -> Vec<(PathBuf, Vec<(String, u64)>)> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            let l = PathBuf::from(l);
            dirs.push(l.join("CrashDumps"));
            dirs.push(l.join(r"Microsoft\Windows\WER\ReportArchive"));
            dirs.push(l.join(r"Microsoft\Windows\WER\ReportQueue"));
        }
        if let Some(p) = std::env::var_os("ProgramData") {
            let p = PathBuf::from(p);
            dirs.push(p.join(r"Microsoft\Windows\WER\ReportArchive"));
            dirs.push(p.join(r"Microsoft\Windows\WER\ReportQueue"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(h) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(h).join("Library/Logs/DiagnosticReports"));
        }
        dirs.push(PathBuf::from("/Library/Logs/DiagnosticReports"));
        dirs.push(PathBuf::from("/cores"));
    }
    dirs.into_iter()
        .map(|d| {
            let l = dir_listing(&d);
            (d, l)
        })
        .collect()
}

pub fn own_memory() -> String {
    sys::own_memory()
}

pub fn own_handles() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
        let mut n = 0u32;
        let ok = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
        if ok == 0 {
            "unknown".into()
        } else {
            n.to_string()
        }
    }
    #[cfg(target_os = "macos")]
    {
        // the entries of /dev/fd (one of them is the listing's own descriptor, the same every time)
        std::fs::read_dir("/dev/fd")
            .map(|d| d.count().to_string())
            .unwrap_or_else(|_| "unknown".into())
    }
}

pub fn pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess};
        let h = unsafe { OpenProcess(0x1000, 0, pid) }; // PROCESS_QUERY_LIMITED_INFORMATION
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(h, &mut code) };
        unsafe { CloseHandle(h) };
        ok != 0 && code == 259
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        unsafe { kill(pid as i32, 0) == 0 }
    }
}

// ------------------------------------------------------------------------------------------------
// Extra drivers: profile cost, parent death
// ------------------------------------------------------------------------------------------------

fn extras(h: &CrossHost<'_>, which: &str, o: &Opts) {
    if which == "restarts" {
        profile_cost(o);
    } else if let Some(run) = which.strip_prefix("pdeath:") {
        parent_death(h, run);
    }
}

#[cfg(windows)]
fn profile_cost(o: &Opts) {
    use crate::windows as s2;
    use windows_sys::Win32::Security::FreeSid;
    use windows_sys::Win32::Security::Isolation::{
        CreateAppContainerProfile, DeleteAppContainerProfile,
        DeriveAppContainerSidFromAppContainerName,
    };
    println!("\n-- S4b 3b: the AppContainer profile, registered once per run or once per child --");
    let n = if o.quick { 10 } else { 30 };
    let (mut cr, mut de, mut dv) = (vec![], vec![], vec![]);
    let id = std::process::id();
    for i in 0..n {
        let name = format!("ptv-s4b-{id:x}-{i}");
        let t = Instant::now();
        let mut sid: windows_sys::Win32::Security::PSID = std::ptr::null_mut();
        let hr = unsafe {
            CreateAppContainerProfile(
                s2::wide(&name).as_ptr(),
                s2::wide(&name).as_ptr(),
                s2::wide("RFC 051 spike S4b, throw-away").as_ptr(),
                std::ptr::null(),
                0,
                &mut sid,
            )
        };
        cr.push(t.elapsed().as_secs_f64() * 1e3);
        if hr != 0 {
            println!(
                "   CreateAppContainerProfile: HRESULT 0x{:08x}; the series stops",
                hr as u32
            );
            break;
        }
        if !sid.is_null() {
            unsafe { FreeSid(sid) };
        }
        let t = Instant::now();
        let mut s2sid: windows_sys::Win32::Security::PSID = std::ptr::null_mut();
        let hr2 = unsafe {
            DeriveAppContainerSidFromAppContainerName(s2::wide(&name).as_ptr(), &mut s2sid)
        };
        dv.push(t.elapsed().as_secs_f64() * 1e3);
        if hr2 == 0 && !s2sid.is_null() {
            unsafe { FreeSid(s2sid) };
        }
        let t = Instant::now();
        unsafe { DeleteAppContainerProfile(s2::wide(&name).as_ptr()) };
        de.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!(
        "   n = {} profiles, each created, its SID derived, deleted (names ptv-s4b-<pid>-<i>; all deleted)",
        cr.len()
    );
    println!("   CreateAppContainerProfile ms: {}", stats(&cr));
    println!(
        "   DeriveAppContainerSidFromAppContainerName ms (done for every child start in both ways): {}",
        stats(&dv)
    );
    println!("   DeleteAppContainerProfile ms: {}", stats(&de));
    println!(
        "   once per run: create + delete once for the whole run (the run's own registered profile; its numbers are in the S3c section start of the run); once per child: create + delete for every child, per child = the two medians above added to the child's start"
    );
}

#[cfg(target_os = "macos")]
fn profile_cost(_o: &Opts) {
    println!(
        "\n-- S4b 3b: profile cost --\n   macOS: the profile is a text file written per child (S3c: written by the parent, applied by the child with sandbox_init); there is nothing to register: its cost is inside the child start (the `apply` time of the hello) and the file write"
    );
}

// roles --------------------------------------------------------------------------------------------

/// `--role s4b-sleeper [--watch 1]`: does nothing; on macOS with `--watch 1` the kqueue watcher ends it with its parent.
pub fn sleeper(args: &[String]) -> ! {
    #[cfg(target_os = "macos")]
    if opt(args, "--watch").as_deref() == Some("1") {
        let _ = crate::macos::start_watcher_on_parent();
    }
    let _ = args;
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn spawn_sleeper(watch: bool) -> std::io::Result<std::process::Child> {
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .args(["--pdfium-probe", "--role", "s4b-sleeper"])
        .args(["--watch", if watch { "1" } else { "0" }])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
}

/// `--role s4b-pdparent --mode exit|wait|nojob`: starts sleepers, prints their pids, then exits (after 300 ms) or waits.
pub fn pdparent(args: &[String]) -> ! {
    let mode = opt(args, "--mode").unwrap_or_default();
    let mut pids = Vec::new();
    let mut keep = Vec::new();
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        if mode == "thread" {
            // the job and the child are made by a thread that ends before anything is printed
            let t = std::thread::spawn(|| {
                let job = crate::windows::make_job(true).ok()?;
                let c = spawn_sleeper(false).ok()?;
                let ok = unsafe { AssignProcessToJobObject(job, c.as_raw_handle() as _) };
                (ok != 0).then_some(c)
            });
            match t.join() {
                Ok(Some(c)) => {
                    pids.push(c.id());
                    keep.push(c);
                }
                _ => std::process::exit(3),
            }
        } else if mode != "nojob" {
            let job = crate::windows::make_job(true).unwrap_or_else(|_| std::process::exit(3));
            let c = spawn_sleeper(false).unwrap_or_else(|_| std::process::exit(4));
            let ok = unsafe { AssignProcessToJobObject(job, c.as_raw_handle() as _) };
            pids.push(c.id());
            if ok == 0 {
                eprintln!("assign failed");
            }
            keep.push(c);
        } else {
            let c = spawn_sleeper(false).unwrap_or_else(|_| std::process::exit(4));
            pids.push(c.id());
            keep.push(c);
        }
    }
    #[cfg(target_os = "macos")]
    {
        for watch in [true, false] {
            let c = spawn_sleeper(watch).unwrap_or_else(|_| std::process::exit(4));
            pids.push(c.id());
            keep.push(c);
        }
    }
    println!(
        "PIDS {}",
        pids.iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    );
    let _ = std::io::stdout().flush();
    if mode == "wait" || mode == "thread" {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    std::process::exit(0);
}

fn read_pids(c: &mut std::process::Child) -> Vec<u32> {
    use std::io::BufRead;
    let Some(out) = c.stdout.take() else {
        return vec![];
    };
    let mut line = String::new();
    let _ = std::io::BufReader::new(out).read_line(&mut line);
    line.trim()
        .strip_prefix("PIDS ")
        .unwrap_or("")
        .split(' ')
        .filter_map(|s| s.parse().ok())
        .collect()
}

fn wait_gone(pid: u32, ms: u64) -> Option<f64> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        if !pid_alive(pid) {
            return Some(t.elapsed().as_secs_f64() * 1e3);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
}

#[cfg(windows)]
fn kill_pid(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess};
    let h = unsafe { OpenProcess(0x0001, 0, pid) }; // PROCESS_TERMINATE
    if !h.is_null() {
        unsafe {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

#[cfg(target_os = "macos")]
fn kill_pid(pid: u32) {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe { kill(pid as i32, 9) };
}

fn parent_death(h: &CrossHost<'_>, run: &str) {
    println!("\n== S4b 4: parent death (run {run}) ==");
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            println!("no program path: {e}");
            return;
        }
    };
    let helper = |mode: &str| -> Option<(std::process::Child, Vec<u32>)> {
        let mut c = std::process::Command::new(&exe)
            .args(["--pdfium-probe", "--role", "s4b-pdparent", "--mode", mode])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        let p = read_pids(&mut c);
        Some((c, p))
    };
    #[cfg(windows)]
    {
        println!(
            "Windows: a helper process (a stand-in for the app) puts a sleeping child into a job object with kill-on-close (the same `make_job(true)` the real children get), then ends. A sleeper's end is awaited by polling its process (2 ms steps)."
        );
        for (label, mode, kill_helper) in [
            ("the helper ends normally (exit 0)", "exit", false),
            ("the helper is terminated (TerminateProcess)", "wait", true),
            (
                "negative control: no job, the helper ends normally",
                "nojob",
                false,
            ),
        ] {
            let Some((mut c, pids)) = helper(mode) else {
                println!("   {label}: helper did not start");
                continue;
            };
            let t = Instant::now();
            if kill_helper {
                let _ = c.kill();
            }
            let _ = c.wait();
            let helper_gone = t.elapsed().as_secs_f64() * 1e3;
            for pid in &pids {
                match wait_gone(*pid, 3000) {
                    Some(ms) => println!(
                        "   {label}: the helper was gone after {helper_gone:.1} ms; its child (pid {pid}) was gone {ms:.1} ms later"
                    ),
                    None => {
                        println!(
                            "   {label}: the helper was gone after {helper_gone:.1} ms; its child (pid {pid}) was STILL RUNNING 3 s later (the probe ends it now)"
                        );
                        kill_pid(*pid);
                    }
                }
            }
        }
        // the thread: a job belongs to the process, not to the thread that created the child
        if let Some((mut c, pids)) = helper("thread") {
            std::thread::sleep(Duration::from_millis(500));
            for pid in &pids {
                println!(
                    "   a child put into the job by a thread that has ended (the helper process is still running): 500 ms after the thread ended the child (pid {pid}) is {}",
                    if pid_alive(*pid) {
                        "still running"
                    } else {
                        "GONE"
                    }
                );
            }
            let _ = c.kill();
            let _ = c.wait();
            for pid in &pids {
                match wait_gone(*pid, 3000) {
                    Some(ms) => println!(
                        "   then the helper was terminated: the child was gone {ms:.1} ms later"
                    ),
                    None => {
                        println!(
                            "   then the helper was terminated: the child was STILL RUNNING 3 s later (the probe ends it now)"
                        );
                        kill_pid(*pid);
                    }
                }
            }
        } else {
            println!("   the thread test: helper did not start");
        }
        let _ = h;
    }
    #[cfg(target_os = "macos")]
    {
        println!(
            "macOS: a helper process (a stand-in for the app) starts two sleeping children, one with the kqueue watcher on its parent (`EVFILT_PROC`, `NOTE_EXIT`; the same function the real children use; it watches `getppid()` read when the child has started) and one without (negative control). The helper ends in three ways; for the kill, the delay between reading the children's pids and the kill is a parameter."
        );
        for (label, mode, kill_helper, delay_ms) in [
            (
                "the helper ends normally (exit 0, 300 ms after the children started)",
                "exit",
                false,
                0u64,
            ),
            (
                "the helper is killed with SIGKILL 600 ms after the children were started",
                "wait",
                true,
                600,
            ),
            (
                "the helper is killed with SIGKILL at once after its pids were read (the children may not have started their watcher)",
                "wait",
                true,
                0,
            ),
        ] {
            let Some((mut c, pids)) = helper(mode) else {
                println!("   {label}: helper did not start");
                continue;
            };
            std::thread::sleep(Duration::from_millis(delay_ms));
            let t = Instant::now();
            if kill_helper {
                let _ = c.kill();
            }
            let _ = c.wait();
            let helper_gone = t.elapsed().as_secs_f64() * 1e3;
            for (i, pid) in pids.iter().enumerate() {
                let what = if i == 0 {
                    "with the watcher"
                } else {
                    "WITHOUT the watcher (control)"
                };
                match wait_gone(*pid, 3000) {
                    Some(ms) => println!(
                        "   {label}: helper gone after {helper_gone:.1} ms; its child {what} (pid {pid}) was gone {ms:.1} ms later"
                    ),
                    None => {
                        println!(
                            "   {label}: helper gone after {helper_gone:.1} ms; its child {what} (pid {pid}) was STILL RUNNING 3 s later (the probe ends it now)"
                        );
                        kill_pid(*pid);
                    }
                }
            }
        }
        let _ = h;
    }
}
