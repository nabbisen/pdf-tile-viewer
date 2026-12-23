//! S4b on Linux: the system part of the Part B supervisor (`s4b.rs`) with an **unrestricted** child over a socket pair
//! (the channel of S4a). It exists to run the system-independent code of Part B (the child, the supervisor, the
//! drivers) on the development machine before it runs on Windows and macOS. **It is a host test, not a result**: the
//! numbers it prints are not S4b results of any system (the Linux numbers are S4a's and S4a2's).

use super::*;
use crate::s4b::{self, Boot, Host, Opts, Proc, Spawned};
use std::cell::RefCell;

pub struct LProc(RefCell<Child>);

impl Proc for LProc {
    fn kill(&self) {
        let _ = self.0.borrow_mut().kill();
        let _ = self.0.borrow_mut().wait();
    }
    fn wait_exit(&self, ms: u64) -> bool {
        let t = Instant::now();
        loop {
            if matches!(self.0.borrow_mut().try_wait(), Ok(Some(_))) {
                return true;
            }
            if t.elapsed() > Duration::from_millis(ms) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn status(&self) -> String {
        match self.0.borrow_mut().try_wait() {
            Ok(Some(s)) => format!("exited: {s}"),
            Ok(None) => "still running".into(),
            Err(e) => format!("unknown ({e})"),
        }
    }
    fn pid(&self) -> u32 {
        self.0.borrow().id()
    }
}

pub struct LinuxHost<'a> {
    pub w: &'a World,
}

impl Host for LinuxHost<'_> {
    fn title(&self) -> String {
        "Linux HOST TEST (unrestricted child; not a result)".into()
    }
    fn spawn(&self, _run: &str, spec: &str, doc: &Path) -> Result<Spawned, String> {
        let extra = vec![
            "--lib".to_string(),
            self.w.lib.display().to_string(),
            "--s4b".to_string(),
            spec.to_string(),
        ];
        let (child, sock) = spawn_raw(&self.w.exe, "s4b-child", &extra, Some(doc))?;
        let sock = sock.ok_or("no channel")?;
        let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
        let rd = sock.try_clone().map_err(|e| e.to_string())?;
        Ok(Spawned {
            to: Box::new(sock),
            from: Box::new(rd),
            proc_: Box::new(LProc(RefCell::new(child))),
        })
    }
    fn drain(&self) {}
    fn doc(&self, name: &str) -> PathBuf {
        doc_path(self.w, name)
    }
    fn runs(&self) -> Vec<(String, String)> {
        vec![("host test, no restriction".into(), "L0".into())]
    }
    fn extras(&self, _which: &str, _o: &Opts) {}
}

pub fn run_host(w: &World, args: &[String]) {
    let w = &policy::extended(w);
    s4b::run(&LinuxHost { w }, args);
}

// the child's part ---------------------------------------------------------------------------------

pub fn child_io(_args: &[String]) -> (File, File) {
    let r = unsafe { File::from_raw_fd(SOCK_FD) };
    let w = r.try_clone().unwrap_or_else(|_| std::process::exit(3));
    (r, w)
}

pub fn child_doc(_args: &[String]) -> File {
    unsafe { File::from_raw_fd(DOC_FD) }
}

pub fn boot(_args: &[String], _st: &str) -> Boot {
    Boot::default()
}

pub fn noerr() -> String {
    core_guard()
}

pub fn defmode() -> String {
    "default: the child changes nothing".into()
}

pub fn noerr_text() -> String {
    "core guard of S4a2 (RLIMIT_CORE 0 and PR_SET_DUMPABLE 0)".into()
}

pub fn report_dirs() -> Vec<(PathBuf, Vec<(String, u64)>)> {
    Vec::new()
}

pub fn own_memory() -> String {
    fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn own_handles() -> String {
    fs::read_dir("/proc/self/fd")
        .map(|d| d.count().to_string())
        .unwrap_or_else(|_| "unknown".into())
}

pub fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}
