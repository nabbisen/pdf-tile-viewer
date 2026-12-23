//! RFC 051 spike S3c, the macOS part: the S2 restrictions (a Seatbelt profile applied with `sandbox_init`, and
//! `setrlimit` alone), starting the PDFium child, finding by iteration which profile rules PDFium needs, and what is
//! specific to macOS in the sections (the font folders, the user's font folder, the S2 matrix with PDFium loaded).
//! Runs only on a CI runner; the one file this part may write outside the scratch folder is a copy of a system font
//! with another name in the runner user's font folder, removed at the end.

use super::{Raw, RunSpec, World, first_page};
use crate::common::*;
use crate::macos as s2;
use crate::pdfium_docs as docs;
use crate::pdfium_shared::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use std::time::Duration;

pub const TITLE: &str = "macOS";
pub const LIB_FILE: &str = "libpdfium.dylib";

const FD_DOC: c_int = 3;
const FD_IN: c_int = 4;
const FD_OUT: c_int = 5;

/// Written into the source before the first run; the words never change.
pub const EXPECTATIONS: &[&str] = &[
    "Z1 M0 (no restrictions) works for every document and gives the control answers: yes (control).",
    "Z2 M2 (setrlimit only: no more processes, no core file, 256 descriptors) gives answers equal to M0 for every document and operation: it takes no file or font away.",
    "Z3 M1 with S2's strict profile and nothing else works for PDFium once it is loaded (the library is mapped before the profile is applied, the document is a descriptor): open, render, text layer, outline, links and search give answers equal to M0 for documents that need no system font; it differs for the documents that name an installed font, because the font folders are not readable (the same silent loss as on Linux).",
    "Z4 the allowance found by iteration is small: read on the two system font folders (/System/Library/Fonts and /Library/Fonts) for the fonts, and for the rest at most a narrow sysctl-read list (CPU count, page size); no mach-lookup, no network, no process rule. If PDFium needs the broad sysctl-read, F7b (the parent's command line) opens, as M1b of S2 showed.",
    "Z5 PDFium's macOS font code looks at a user font folder (~/Library/Fonts) as well: a font that exists only there is used in M0 and is NOT used in M1, silently (the page is drawn with PDFium's stand-in); the profile never allows that folder.",
    "Z6 the S2 forbidden rows with PDFium loaded in the S2 child give the same letters as S2's columns (M0, M1, M2): loading PDFium changes no S2 row; the profile found for PDFium (M1p) keeps every F row of M1 denied, except F7b if the broad sysctl-read was needed.",
    "Z7 the corpus walk under M1 (and M2) equals M0 answer by answer, error paths included.",
    "Z8 cost: a second process adds process start and the PDFium load (tens of ms); sandbox_init takes under 1 ms; render and search series of M0, M1 and M2 are equal within noise; at scale 5.0 raw pixels the pipe copy dominates.",
];

#[derive(Clone, Default)]
pub struct Variant {
    /// rules added to S2's strict profile: (rule text, reason)
    pub rules: Vec<(String, String)>,
    /// what the trial was (for a reader of the code; not printed)
    #[allow(dead_code)]
    pub label: String,
}

pub struct SysWorld {
    pub profiles: PathBuf,
    pub errs: PathBuf,
    pub allowed: PathBuf,
    pub user_font: RefCell<Option<PathBuf>>,
    pub user_font_dir_created: RefCell<Option<PathBuf>>,
    pub final_profile_template: RefCell<Option<PathBuf>>,
}

pub fn plan() -> FontPlan {
    FontPlan {
        nonembedded: [
            ("ne-arial", "Arial"),
            ("ne-times", "Times"),
            ("ne-helvneue", "HelveticaNeue"),
            ("ne-georgia", "Georgia"),
            ("ne-courier", "Courier#20New"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect(),
        embed_candidates: [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Verdana.ttf",
            "/System/Library/Fonts/Supplemental/Tahoma.ttf",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
    }
}

pub fn write_notprogram(outside: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(outside.join("notprogram"), "not a program\n")?;
    fs::set_permissions(
        outside.join("notprogram"),
        fs::Permissions::from_mode(0o755),
    )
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

pub fn make_sys(base: &Path, lib_src: &Path) -> io::Result<(SysWorld, PathBuf, PathBuf)> {
    let bin = base.join("bin");
    fs::create_dir(&bin)?;
    let exe = bin.join("sandbox_probe");
    fs::copy(std::env::current_exe()?, &exe)?;
    let lib = base.join("pdfium");
    copy_dir_files(lib_src, &lib)?;
    let profiles = base.join("profiles");
    let errs = base.join("errs");
    fs::create_dir(&profiles)?;
    fs::create_dir(&errs)?;
    Ok((
        SysWorld {
            profiles,
            errs,
            allowed: base.join("allowed"),
            user_font: RefCell::new(None),
            user_font_dir_created: RefCell::new(None),
            final_profile_template: RefCell::new(None),
        },
        lib,
        exe,
    ))
}

pub fn environment() -> Vec<(String, String)> {
    s2::environment()
}

fn ps_memory(pid: u32) -> String {
    match Command::new("ps")
        .args(["-o", "rss=", "-o", "vsz=", "-p", &pid.to_string()])
        .output()
    {
        Ok(o) => {
            let t = String::from_utf8_lossy(&o.stdout);
            let v: Vec<&str> = t.split_whitespace().collect();
            match v.as_slice() {
                [rss, vsz] => format!("resident {rss} kB, virtual {vsz} kB (ps, no peak value)"),
                _ => "unreadable (ps gave nothing)".to_string(),
            }
        }
        Err(e) => format!("unreadable ({e})"),
    }
}

pub fn own_memory() -> String {
    ps_memory(std::process::id())
}

// ------------------------------------------------------------------------------------------------
// The child process object
// ------------------------------------------------------------------------------------------------

pub struct ChildHandle {
    child: RefCell<Child>,
    err_file: PathBuf,
}

impl ChildHandle {
    pub fn status(&self) -> String {
        let st = self.child.borrow_mut().try_wait();
        match st {
            Ok(None) => "still running".to_string(),
            Ok(Some(s)) => {
                let tail = fs::read_to_string(&self.err_file).unwrap_or_default();
                let tail: String = tail
                    .chars()
                    .rev()
                    .take(300)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                format!(
                    "exited: {s}{}",
                    if tail.trim().is_empty() {
                        String::new()
                    } else {
                        format!("; its stderr ends with: {}", clean(&tail))
                    }
                )
            }
            Err(e) => format!("unknown ({e})"),
        }
    }
    pub fn wait_exit(&self, ms: u64) -> bool {
        let t = std::time::Instant::now();
        loop {
            if matches!(self.child.borrow_mut().try_wait(), Ok(Some(_))) {
                return true;
            }
            if t.elapsed() > Duration::from_millis(ms) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    pub fn kill(&self) {
        let _ = self.child.borrow_mut().kill();
        let _ = self.child.borrow_mut().wait();
    }
    pub fn memory(&self) -> String {
        ps_memory(self.child.borrow().id())
    }
}

// ------------------------------------------------------------------------------------------------
// Profiles
// ------------------------------------------------------------------------------------------------

/// S2's strict profile (+ the explicit denial) with the rules of a variant between them; `allowed` is the folder the
/// strict profile may read. The explicit denial is last so that nothing before it can undo it.
fn profile_text(allowed: &str, rules: &[(String, String)]) -> String {
    let mut lines = vec![
        "(version 1)".to_string(),
        "(deny default)".to_string(),
        format!("(allow file-read* (subpath \"{allowed}\"))"),
    ];
    lines.extend(rules.iter().map(|(r, _)| r.clone()));
    lines.push("(deny process-info*)".to_string());
    lines.join("\n")
}

pub fn spawn(w: &World, run: &str, doc: &Path, v: &Variant) -> Result<Raw, String> {
    let seq = w.next_seq();
    let doc_f = File::open(doc).map_err(|e| format!("open document: {e}"))?;
    let (p2c_r, p2c_w) = std::io::pipe().map_err(|e| format!("pipe: {e}"))?;
    let (c2p_r, c2p_w) = std::io::pipe().map_err(|e| format!("pipe: {e}"))?;
    let dupe = |fd: c_int, at: c_int| -> Result<c_int, String> {
        let n = unsafe { s2::fcntl(fd, s2::F_DUPFD, at) };
        if n < 0 {
            Err(format!(
                "fcntl F_DUPFD: {}",
                s2::errname(s2::errno_of(&io::Error::last_os_error()))
            ))
        } else {
            Ok(n)
        }
    };
    let p2c_r_fd: OwnedFd = p2c_r.into();
    let c2p_w_fd: OwnedFd = c2p_w.into();
    let (s_doc, s_in, s_out) = (
        dupe(doc_f.as_raw_fd(), 20)?,
        dupe(p2c_r_fd.as_raw_fd(), 21)?,
        dupe(c2p_w_fd.as_raw_fd(), 22)?,
    );
    drop(p2c_r_fd);
    drop(c2p_w_fd);
    drop(doc_f);
    let mut cmd = Command::new(&w.exe);
    cmd.args([
        "--pdfium-probe",
        "--role",
        "pdfium-child",
        "--run",
        run,
        "--lib",
    ])
    .arg(&w.lib)
    .arg("--dir")
    .arg(&w.base)
    .args(["--tcp-a", &World::port(&w.tcp_a).to_string()])
    .args(["--tcp-b", &World::port(&w.tcp_b).to_string()]);
    if run == "M1" {
        let text = profile_text(&w.sys.allowed.to_string_lossy(), &v.rules);
        let f = w.sys.profiles.join(format!("p{seq}.sb"));
        fs::write(&f, text).map_err(|e| format!("write the profile: {e}"))?;
        cmd.arg("--profile-file").arg(&f);
    }
    let err_file = w.sys.errs.join(format!("c{seq}.txt"));
    let errf = File::create(&err_file).map_err(|e| format!("stderr file: {e}"))?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(errf));
    unsafe {
        cmd.pre_exec(move || {
            // only async-signal-safe calls here
            if s2::dup2(s_doc, FD_DOC) < 0
                || s2::dup2(s_in, FD_IN) < 0
                || s2::dup2(s_out, FD_OUT) < 0
            {
                return Err(io::Error::last_os_error());
            }
            s2::close(s_doc);
            s2::close(s_in);
            s2::close(s_out);
            Ok(())
        });
    }
    let t_spawn = mono_ns();
    let t0 = std::time::Instant::now();
    let child = cmd.spawn().map_err(|e| format!("spawn: {e}"));
    let spawn_ms = t0.elapsed().as_secs_f64() * 1e3;
    unsafe {
        s2::close(s_doc);
        s2::close(s_in);
        s2::close(s_out);
    }
    let child = child?;
    Ok(Raw {
        to_child: Box::new(File::from(OwnedFd::from(p2c_w))),
        from_child: Box::new(File::from(OwnedFd::from(c2p_r))),
        handle: ChildHandle {
            child: RefCell::new(child),
            err_file,
        },
        t_spawn,
        extra: vec![("spawn call (fork + exec)".to_string(), spawn_ms)],
    })
}

// ------------------------------------------------------------------------------------------------
// The child's part
// ------------------------------------------------------------------------------------------------

pub fn child_apply(run: &str, args: &[String]) -> Result<(bool, Vec<String>), String> {
    match run {
        "M0" => Ok((false, vec!["no restriction (control)".to_string()])),
        "M1" => {
            let f = opt(args, "--profile-file").ok_or("no --profile-file")?;
            let text = fs::read_to_string(&f).map_err(|e| format!("read the profile: {e}"))?;
            let c = CString::new(text.clone()).map_err(|_| "profile text".to_string())?;
            let mut err: *mut c_char = null_mut();
            let r = unsafe { s2::sandbox_init(c.as_ptr(), 0, &mut err) };
            if r != 0 {
                let msg = if err.is_null() {
                    "no message".to_string()
                } else {
                    unsafe { CStr::from_ptr(err) }
                        .to_string_lossy()
                        .into_owned()
                };
                if !err.is_null() {
                    unsafe { s2::sandbox_free_error(err) };
                }
                return Err(format!("sandbox_init returned {r}: {msg}"));
            }
            Ok((
                true,
                vec![format!(
                    "sandbox_init returned 0 (applied); the profile has {} rules: {}",
                    text.lines().count(),
                    text.lines().collect::<Vec<_>>().join(" ")
                )],
            ))
        }
        "M2" => {
            let mut v = Vec::new();
            for (res, name, val) in [
                (s2::RLIMIT_NPROC, "RLIMIT_NPROC", 1u64),
                (s2::RLIMIT_CORE, "RLIMIT_CORE", 0),
                (s2::RLIMIT_NOFILE, "RLIMIT_NOFILE", 256),
            ] {
                let lim = s2::Rlimit { cur: val, max: val };
                let r = unsafe { s2::setrlimit(res, &lim) };
                v.push(format!(
                    "setrlimit {name} = {val}: {}",
                    if r == 0 {
                        "ok".to_string()
                    } else {
                        s2::errname(s2::errno_of(&io::Error::last_os_error()))
                    }
                ));
            }
            Ok((true, v))
        }
        _ => Err("unknown run".into()),
    }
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

pub fn child_channel(_args: &[String]) -> (Box<dyn Read>, Box<dyn Write>) {
    let r = unsafe { File::from_raw_fd(FD_IN) };
    let w = unsafe { File::from_raw_fd(FD_OUT) };
    (Box::new(r), Box::new(w))
}

pub fn child_doc(_args: &[String]) -> File {
    unsafe { File::from_raw_fd(FD_DOC) }
}

// ------------------------------------------------------------------------------------------------
// Q1.4 the allowance: iterate from S2's strict profile
// ------------------------------------------------------------------------------------------------

struct Cand {
    id: &'static str,
    rule: String,
    why: &'static str,
}

fn cand(id: &'static str, rule: &str, why: &'static str) -> Cand {
    Cand {
        id,
        rule: rule.to_string(),
        why,
    }
}

fn spec(name: &str, run: &str, what: &str, v: Variant) -> RunSpec {
    RunSpec {
        name: name.to_string(),
        run: run.to_string(),
        variant: v,
        what: what.to_string(),
    }
}

fn as_rules(c: &[&Cand]) -> Vec<(String, String)> {
    c.iter()
        .map(|c| (c.rule.clone(), format!("[{}] {}", c.id, c.why)))
        .collect()
}

/// The local time as the system's `log show --start` wants it.
fn local_stamp() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d %H:%M:%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The lines of `log show` output that report a sandbox denial, as "operation target" with a count; what the probe's
/// own self-test forms are denied on purpose (the outside folder, connect, fork, exec) is left out.
fn parse_denials(text: &str) -> Vec<String> {
    let mut m: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for line in text.lines() {
        let Some(at) = line.find("deny(1) ") else {
            continue;
        };
        let rest = line[at + "deny(1) ".len()..].trim();
        if rest.is_empty()
            || rest.starts_with("network-outbound")
            || rest.starts_with("process-fork")
            || rest.starts_with("process-exec")
            || rest.contains("/outside/")
        {
            continue;
        }
        *m.entry(rest.to_string()).or_default() += 1;
    }
    m.into_iter().map(|(k, n)| format!("{n}x {k}")).collect()
}

/// What the system logged as denials of this probe's processes since `since` (best effort: empty when the log cannot
/// be read; says so).
fn denials_since(since: &str) -> Vec<String> {
    std::thread::sleep(Duration::from_millis(1500));
    match Command::new("log")
        .args([
            "show",
            "--style",
            "compact",
            "--start",
            since,
            "--predicate",
            "eventMessage CONTAINS \"deny(\" AND eventMessage CONTAINS \"sandbox_probe\"",
        ])
        .output()
    {
        Ok(o) if o.status.success() => parse_denials(&String::from_utf8_lossy(&o.stdout)),
        Ok(o) => vec![format!("(log show failed: {})", o.status)],
        Err(e) => vec![format!("(log show could not be started: {e})")],
    }
}

fn print_denials(since: &str) {
    let d = denials_since(since);
    if d.is_empty() {
        println!("      denied (system log, own self-test denials left out): nothing");
    }
    for l in d {
        println!("      denied (system log): {l}");
    }
}

/// `passes`, and the system log's denials of the trial printed under it when `show`.
fn trial(
    w: &World,
    control: &RunSpec,
    variant: &Variant,
    only: &[&str],
    show: bool,
) -> Result<(), String> {
    let since = if show {
        std::thread::sleep(Duration::from_millis(1100));
        local_stamp()
    } else {
        String::new()
    };
    let r = passes(w, control, variant, only);
    if show {
        print_denials(&since);
    }
    r
}

/// Does a child of `variant` answer the corpus walk of `docs` equal to the control's?
fn passes(w: &World, control: &RunSpec, variant: &Variant, only: &[&str]) -> Result<(), String> {
    let (corpus, _) = corpus_from(&w.docs, true);
    let run = spec("M1", "M1", "trial", variant.clone());
    let start_ref = w.starter(control);
    let start_run = w.starter(&run);
    let mut cache: HashMap<String, Walked> = HashMap::new();
    for d in corpus.iter().filter(|d| only.contains(&d.name.as_str())) {
        let r = walk_compare("M0", d, true, &start_ref, &start_run, &mut cache);
        if r.start_error.is_some() || r.equal != r.total {
            return Err(format!("{}: {}", d.name, classify(&r)));
        }
    }
    Ok(())
}

/// The profile rules found for PDFium and the runs of the comparison.
pub fn prepare(w: &World, _args: &[String]) -> Vec<RunSpec> {
    let control = spec("M0", "M0", "no restrictions (control)", Variant::default());
    let m2 = spec(
        "M2",
        "M2",
        "setrlimit only: no more processes, no core file, 256 descriptors (process containment only)",
        Variant::default(),
    );
    println!(
        "\n== Q1.4 the allowance: every profile rule that was added to S2's strict profile, and why (found by iterating) =="
    );
    println!(
        "S2's strict profile: (version 1) (deny default) (allow file-read* (subpath <the allowed folder of the world>)); plus, as the last line, the explicit (deny process-info*) of S2's M1e. A rule is added only if a trial shows it is needed."
    );
    let lib = w.lib.to_string_lossy().into_owned();
    let base_cands = vec![
        cand(
            "B1",
            "(allow sysctl-read (sysctl-name \"hw.ncpu\" \"hw.activecpu\" \"hw.logicalcpu\" \"hw.physicalcpu\" \"hw.pagesize\" \"hw.memsize\" \"hw.cachelinesize\" \"kern.osrelease\" \"kern.ostype\" \"kern.osversion\"))",
            "narrow sysctl read: CPU count, page size, memory size, OS version (libc and PDFium ask at first use)",
        ),
        cand(
            "B3",
            "(allow file-read-metadata)",
            "stat() of any path (existence checks of fonts and libraries)",
        ),
        cand(
            "B4",
            "(allow mach-lookup)",
            "Mach service lookups (logging, notification centre) that system libraries make at first use",
        ),
        cand(
            "B5",
            "(allow file-read* (subpath \"/usr/lib\") (subpath \"/System/Library/Frameworks\") (subpath \"/System/Library/PrivateFrameworks\") (subpath \"/private/var/db/dyld\") (subpath \"/System/Volumes/Preboot/Cryptexes\") (subpath \"/System/Cryptexes\"))",
            "system libraries and the dyld cache: a library that is loaded lazily after the profile is applied",
        ),
        Cand {
            id: "B6",
            rule: format!("(allow file-read* file-map-executable (subpath \"{lib}\"))"),
            why: "the PDFium folder: mapping more of the library after the profile is applied",
        },
        cand(
            "B7",
            "(allow file-read* (literal \"/dev/urandom\") (literal \"/dev/random\") (literal \"/dev/null\"))",
            "random bytes and the null device",
        ),
        cand(
            "B8",
            "(allow ipc-posix-shm*)",
            "POSIX shared memory (some system libraries)",
        ),
        cand("B9", "(allow signal (target self))", "signals to itself"),
        cand(
            "B10",
            "(allow user-preference-read)",
            "preference reads of CoreFoundation",
        ),
    ];
    let broad = cand(
        "B2",
        "(allow sysctl-read)",
        "BROAD sysctl read (used only when the narrow list B1 is not enough)",
    );
    let font_cands = [
        cand(
            "F1",
            "(allow file-read* (subpath \"/System/Library/Fonts\"))",
            "system font folder (PDFium lists it)",
        ),
        cand(
            "F2",
            "(allow file-read* (subpath \"/Library/Fonts\"))",
            "local font folder (PDFium lists it)",
        ),
    ];
    // validation: a rule that the profile compiler refuses is dropped, with its message
    let mut valid_base: Vec<&Cand> = Vec::new();
    let mut valid_fonts: Vec<&Cand> = Vec::new();
    let plain = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    println!(
        "\n-- validation: each candidate alone on top of the strict profile (does the profile compile and does the child start?)"
    );
    for c in base_cands
        .iter()
        .chain(font_cands.iter())
        .chain(std::iter::once(&broad))
    {
        let v = Variant {
            rules: as_rules(&[c]),
            label: c.id.to_string(),
        };
        let s = spec("M1", "M1", "validation", v);
        match w.start(&s, &plain) {
            Ok(_) => {
                println!("   {}: {}  -> compiles, child starts", c.id, c.rule);
                if base_cands.iter().any(|b| b.id == c.id) {
                    valid_base.push(c);
                } else if font_cands.iter().any(|b| b.id == c.id) {
                    valid_fonts.push(c);
                }
            }
            Err(e) => println!(
                "   {}: {}  -> REJECTED or the child did not start: {e}",
                c.id, c.rule
            ),
        }
    }
    // C1 documents: ones whose fonts are inside the document, so that a missing system font cannot be mistaken for a
    // missing rule of the base (the first iteration used documents that name Helvetica and could not tell)
    let c1_docs = ["embedded"];
    let fonts_docs: Vec<String> = w
        .docs
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| n != "text-100" && n != "text-1000" && n != "ne-standin")
        .collect();
    let fonts_docs_ref: Vec<&str> = fonts_docs.iter().map(String::as_str).collect();

    println!(
        "\n-- trial T0: S2's strict profile and nothing else (documents: {})",
        c1_docs.join(", ")
    );
    let t0 = trial(w, &control, &Variant::default(), &c1_docs, true);
    println!(
        "   T0 result: {}",
        match &t0 {
            Ok(()) => "works (answers equal to M0)".to_string(),
            Err(e) => format!("DOES NOT WORK: {e}"),
        }
    );
    println!(
        "\n-- trial T0f: S2's strict profile and nothing else, every synthetic document (what PDFium asks for that the profile denies)"
    );
    let t0f = trial(w, &control, &Variant::default(), &fonts_docs_ref, true);
    println!(
        "   T0f result: {}",
        match &t0f {
            Ok(()) => "all documents equal to M0".to_string(),
            Err(e) => format!("first difference: {e}"),
        }
    );
    let mut chosen: Vec<&Cand> = Vec::new();
    if t0.is_err() {
        let all = |extra_broad: bool| -> Vec<&Cand> {
            let mut v: Vec<&Cand> = valid_base
                .iter()
                .copied()
                .filter(|c| !(extra_broad && c.id == "B1"))
                .collect();
            if extra_broad {
                v.insert(0, &broad);
            }
            v
        };
        let mut start_set = all(false);
        let t_all = passes(
            w,
            &control,
            &Variant {
                rules: as_rules(&start_set),
                label: "all base candidates".into(),
            },
            &c1_docs,
        );
        println!(
            "   T_all (strict + every valid base candidate): {}",
            match &t_all {
                Ok(()) => "works".to_string(),
                Err(e) => format!("DOES NOT WORK: {e}"),
            }
        );
        if t_all.is_err() {
            start_set = all(true);
            let t_broad = passes(
                w,
                &control,
                &Variant {
                    rules: as_rules(&start_set),
                    label: "all base candidates, broad sysctl".into(),
                },
                &c1_docs,
            );
            println!(
                "   T_all with the broad sysctl-read instead of the narrow list: {}",
                match &t_broad {
                    Ok(()) => "works".to_string(),
                    Err(e) => format!("DOES NOT WORK: {e}"),
                }
            );
            if t_broad.is_err() {
                println!(
                    "   no allowance within the candidate list makes PDFium work; the denial lines of the runner's log (printed after this output by the workflow) say what is missing. The comparison goes on with the strict profile plus every valid candidate."
                );
            }
        }
        // greedy removal, one rule at a time
        chosen = start_set.clone();
        for c in start_set {
            let without: Vec<&Cand> = chosen.iter().copied().filter(|x| x.id != c.id).collect();
            let r = passes(
                w,
                &control,
                &Variant {
                    rules: as_rules(&without),
                    label: format!("without {}", c.id),
                },
                &c1_docs,
            );
            match r {
                Ok(()) => {
                    println!(
                        "   {}: NOT needed (the answers stay equal without it)",
                        c.id
                    );
                    chosen = without;
                }
                Err(e) => println!("   {}: NEEDED (without it: {e})", c.id),
            }
        }
    } else {
        println!("   the strict profile is enough for these documents: no base rule is added");
    }
    println!(
        "base rules kept: {}",
        if chosen.is_empty() {
            "none".to_string()
        } else {
            chosen.iter().map(|c| c.id).collect::<Vec<_>>().join(", ")
        }
    );

    // the fonts
    println!(
        "\n-- fonts: the two font folders PDFium lists, on top of the base rules (documents: every synthetic document)"
    );
    let a0 = Variant {
        rules: as_rules(&chosen),
        label: "A0".into(),
    };
    let a0_res = trial(w, &control, &a0, &fonts_docs_ref, !chosen.is_empty());
    println!(
        "   base rules only (no font folder): {}",
        match &a0_res {
            Ok(()) => "all documents equal to M0".to_string(),
            Err(e) => format!("first difference: {e}"),
        }
    );
    let mut with_fonts: Vec<&Cand> = chosen.clone();
    with_fonts.extend(valid_fonts.iter().copied());
    let mut fonts_kept: Vec<&Cand> = valid_fonts.clone();
    let a7_res = passes(
        w,
        &control,
        &Variant {
            rules: as_rules(&with_fonts),
            label: "A7".into(),
        },
        &fonts_docs_ref,
    );
    println!(
        "   base rules + both font folders: {}",
        match &a7_res {
            Ok(()) => "all documents equal to M0".to_string(),
            Err(e) => format!("DIFFERENCE: {e}"),
        }
    );
    if a7_res.is_ok() {
        for f in &valid_fonts {
            let without: Vec<&Cand> = chosen
                .iter()
                .copied()
                .chain(fonts_kept.iter().copied().filter(|x| x.id != f.id))
                .collect();
            let r = passes(
                w,
                &control,
                &Variant {
                    rules: as_rules(&without),
                    label: format!("fonts without {}", f.id),
                },
                &fonts_docs_ref,
            );
            match r {
                Ok(()) => {
                    println!("   {}: NOT needed for these documents", f.id);
                    fonts_kept.retain(|x| x.id != f.id);
                }
                Err(e) => println!("   {}: NEEDED (without it: {e})", f.id),
            }
        }
    }
    let mut final_rules: Vec<&Cand> = chosen.clone();
    final_rules.extend(fonts_kept.iter().copied());
    println!("\nfinal M1 rules (added to the strict profile), with the reason of each:");
    for c in &final_rules {
        println!("   [{}] {}   -- {}", c.id, c.rule, c.why);
    }
    if final_rules.is_empty() {
        println!("   (none)");
    }
    let final_text = profile_text(&w.sys.allowed.to_string_lossy(), &as_rules(&final_rules));
    println!("\nthe complete final profile text:\n{final_text}\n");
    // the template for the S2 re-run (the allowed folder is a placeholder there)
    let template = profile_text("{ALLOWED}", &as_rules(&final_rules));
    let tf = w.sys.profiles.join("s2-m1p.sb");
    let _ = fs::write(&tf, template);
    *w.sys.final_profile_template.borrow_mut() = Some(tf);
    let m1 = spec(
        "M1",
        "M1",
        "S2's strict profile + (deny process-info*) + the rules found above",
        Variant {
            rules: as_rules(&final_rules),
            label: "final".into(),
        },
    );
    let m1_a0 = spec(
        "M1-A0",
        "M1",
        "the same without the font folders (the base rules only)",
        a0,
    );
    vec![control, m1, m1_a0, m2]
}

// ------------------------------------------------------------------------------------------------
// Q1.3 fonts, system part
// ------------------------------------------------------------------------------------------------

pub fn fonts_extra(w: &World, specs: &[RunSpec]) {
    println!("\n== Q1.3 fonts, macOS part ==");
    for dir in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ] {
        println!(
            "  {dir}: {}",
            match fs::read_dir(dir) {
                Ok(r) => format!("exists, {} entries", r.count()),
                Err(e) => format!("not readable or absent ({})", e.kind()),
            }
        );
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let uf = Path::new(&home).join("Library/Fonts");
    println!(
        "  the runner user's font folder (~/Library/Fonts): {}",
        match fs::read_dir(&uf) {
            Ok(r) => format!("exists, {} entries", r.count()),
            Err(e) => format!("absent or not readable ({})", e.kind()),
        }
    );
    for f in [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Georgia.ttf",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
        "/System/Library/Fonts/Times.ttc",
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
    ] {
        println!(
            "  {f}: {}",
            match fs::metadata(f) {
                Ok(m) => format!("exists, {} bytes", m.len()),
                Err(_) => "does not exist".to_string(),
            }
        );
    }
    let cjk: Vec<String> = [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ]
    .iter()
    .flat_map(|d| {
        fs::read_dir(d)
            .map(|r| {
                r.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| {
                        let l = n.to_lowercase();
                        [
                            "hiragino", "aquakana", "pingfang", "osaka", "heiti", "gothic",
                            "mincho", "songti", "kozuka",
                        ]
                        .iter()
                        .any(|k| l.contains(k))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    })
    .collect();
    println!(
        "  files whose names suggest CJK coverage: {}",
        if cjk.is_empty() {
            "none".to_string()
        } else {
            cjk.join(", ")
        }
    );
    println!(
        "method: the folders PDFium looks at are what the strict profile denies (the system's sandbox denial log, read with `log show` as the runner user, no setting changed: lines under the trials above) and what the profile trials need (the rules F1/F2 and what the trials without them lose), plus the user-folder experiment below; `fs_usage` and `dtruss` are not used (they need root)."
    );
    // ---- the user-folder experiment
    println!("\n-- the user font folder: a font that exists only in ~/Library/Fonts");
    let Some(src) = plan()
        .embed_candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "ttf"))
    else {
        println!("   not tested: no single-file TrueType font to copy at the candidate paths");
        return;
    };
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(bytes) = fs::read(&src).ok() else {
        println!("   not tested: the font file could not be read");
        return;
    };
    // a unique family name of the same length ("Arial" -> "Arzal"): the copy exists nowhere else on the machine
    let (from, to) = (stem.as_str(), mangle(&stem));
    let Some(patched) = patch_font_name(&bytes, from, &to) else {
        println!(
            "   not tested: the font file does not contain its own name {from} (nothing to rename)"
        );
        return;
    };
    let doc = w.base.join("docs").join("ne-userfont.pdf");
    if fs::write(&doc, docs::nonembedded(6, &to)).is_err() {
        println!("   not tested: the document could not be written");
        return;
    }
    let Some(control) = specs.first() else { return };
    let digest =
        |spec: &RunSpec| -> Result<(u32, u32, Vec<u8>), String> { first_page(w, spec, &doc) };
    let before = digest(control);
    let dir_existed = uf.is_dir();
    if !dir_existed && fs::create_dir_all(&uf).is_err() {
        println!("   not tested: the user font folder could not be created");
        return;
    }
    if !dir_existed {
        *w.sys.user_font_dir_created.borrow_mut() = Some(uf.clone());
    }
    let file = uf.join("ptv-s3c-probe-font.ttf");
    if fs::write(&file, &patched).is_err() {
        println!("   not tested: the font copy could not be written to the user font folder");
        return;
    }
    *w.sys.user_font.borrow_mut() = Some(file.clone());
    println!(
        "   a copy of {stem}.ttf with its family name changed to {to} (same length) was placed in the user font folder; the document ne-userfont names the font {to}; M0 draws it before and after:"
    );
    let after = digest(control);
    let same = |a: &Result<(u32, u32, Vec<u8>), String>,
                b: &Result<(u32, u32, Vec<u8>), String>| match (a, b) {
        (Ok(x), Ok(y)) => diff_measure(&x.2, &y.2, (x.0, x.1), (y.0, y.1), "before"),
        _ => "error".to_string(),
    };
    println!(
        "   M0 before the file existed -> after: {}",
        same(&before, &after)
    );
    for spec in specs.iter().skip(1) {
        let since = if spec.run == "M1" {
            std::thread::sleep(Duration::from_millis(1100));
            local_stamp()
        } else {
            String::new()
        };
        let r = digest(spec);
        println!(
            "   {} with the file present, against M0 before the file existed (the stand-in): {}; against M0 with the file: {}",
            spec.name,
            same(&before, &r),
            same(&after, &r)
        );
        if spec.run == "M1" {
            print_denials(&since);
        }
    }
    println!(
        "   reading: if M0 changed, PDFium looks at the user font folder and uses a font that is only there; if M1 equals 'M0 before', the profile keeps that font out (silently: the page shows the stand-in) and the user folder is not allowed."
    );
    let _ = fs::remove_file(&file);
    *w.sys.user_font.borrow_mut() = None;
    if !dir_existed {
        let _ = fs::remove_dir(&uf);
        *w.sys.user_font_dir_created.borrow_mut() = None;
    }
}

/// A different name of the same length ("Arial" -> "Arzal").
fn mangle(name: &str) -> String {
    let mut c: Vec<char> = name.chars().collect();
    if c.len() >= 3 {
        c[2] = if c[2] == 'z' { 'y' } else { 'z' };
    }
    c.into_iter().collect()
}

// ------------------------------------------------------------------------------------------------
// Q1.6 the S2 matrix with PDFium loaded
// ------------------------------------------------------------------------------------------------

pub fn s2_runs(_specs: &[RunSpec]) -> String {
    "M0, M1 (S2's strict profile), M1p (the profile found for PDFium), M2".to_string()
}

pub fn s2_matrix(w: &World, _specs: &[RunSpec]) {
    let Some(tf) = w.sys.final_profile_template.borrow().clone() else {
        println!("no profile template: the S2 run is skipped");
        return;
    };
    let out = Command::new(&w.exe)
        .arg("--world")
        .arg(w.base.join("s2m"))
        .args(["--runs", "M0,M1,M1p,M2", "--no-lifecycle"])
        .env(s2::PDFIUM_ENV, &w.lib)
        .env(s2::PROFILE_ENV, &tf)
        .stdin(Stdio::null())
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

pub fn session_costs(_w: &World) -> Vec<(String, String)> {
    vec![(
        "once per session".into(),
        "nothing: a profile is a string applied by the child itself (sandbox_init time is the 'restrictions' column above)".into(),
    )]
}

pub fn cleanup(w: &World) {
    if let Some(f) = w.sys.user_font.borrow_mut().take() {
        let _ = fs::remove_file(&f);
        println!("cleanup: the copy of the font in the user font folder was removed");
    }
    if let Some(d) = w.sys.user_font_dir_created.borrow_mut().take() {
        let _ = fs::remove_dir(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_denials;

    #[test]
    fn denial_lines_are_summed_and_the_self_tests_are_left_out() {
        let log = "2026-12-23 03:38:13.089 E  kernel[0:4212] [com.apple.sandbox.reporting:violation] Sandbox: sandbox_probe(4047) deny(1) file-read-data /System/Library/Fonts/Helvetica.ttc\n\
2026-12-23 03:38:13.090 E  kernel[0:4212] [com.apple.sandbox.reporting:violation] Sandbox: sandbox_probe(4048) deny(1) file-read-data /System/Library/Fonts/Helvetica.ttc\n\
2026-12-23 03:38:13.091 E  kernel[0:4212] [com.apple.sandbox.reporting:violation] Sandbox: sandbox_probe(4048) deny(1) process-fork\n\
2026-12-23 03:38:13.092 E  kernel[0:4212] [com.apple.sandbox.reporting:violation] Sandbox: sandbox_probe(4048) deny(1) file-read-data /x/ptv-s3c/outside/canary.txt\n\
2026-12-23 03:38:13.093 E  kernel[0:4212] [com.apple.sandbox.reporting:violation] Sandbox: sandbox_probe(4048) deny(1) network-outbound remote:*:49235\n\
not a denial line\n";
        assert_eq!(
            parse_denials(log),
            vec!["2x file-read-data /System/Library/Fonts/Helvetica.ttc".to_string()]
        );
    }
}
