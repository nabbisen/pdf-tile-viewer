//! RFC 051 spike S4c, items 1 and 2 (the parts that do not need the supervisor): the marker string and what the
//! crash-report files hold, and parent death with a child blocked on its channel or stuck in a busy loop.
//! Handoff `rfcs/handoffs/release-2.2.0/051-spike-s4c-open-items.md`. A probe, not shipped; measure only.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4c --allow-dumps N      (Windows, macOS; the series that crash a child)
//! sandbox_probe --pdfium-probe --world BASE --s4c [--only 4,...]       (Linux: item 3 and the matrix; CI only)
//! ```

#![cfg_attr(target_os = "linux", allow(dead_code))]

use crate::common::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const EXPECTATIONS_S4C: &[&str] = &[
    "E1 (macOS) a crash report of the child (`.ips`, about 10.7 kB in S4b) is a short JSON description (header line and a body with the process, the exception, the threads' frames and registers, the loaded images, usage): the 64-character marker does not occur in it, neither as UTF-8 nor as UTF-16, although the child had the marker in its memory (page text, form field value); it holds no command line and no environment variable of the child (names of keys such as the process name, path and identifier, but no argument list). The reports of the S4b series were written by the system after the child had ended; with a wait of a few seconds after the series I expect all of them to be listed (S4b listed at most 12 names).",
    "E2 (Windows) with the default error mode (the child calls `SetErrorMode(0)`) the runner's Windows Error Reporting does what the S4b folders did not show for the opt-out: for the abort (fail-fast) and for the access violation at least one report folder appears in `%ProgramData%\\Microsoft\\Windows\\WER\\ReportArchive` or `ReportQueue` within the wait of a few seconds, holding a `Report.wer` (UTF-16 text of `key=value` lines: signature, module list, no memory) and perhaps a dump; the marker does not occur in `Report.wer`. The detection time of the parent (end of the channel) differs from the opt-out arm by tens of ms for the abort and by at most a few ms for the access violation (S4b: abort 40 to 60 ms with the opt-out already on).",
    "E3 (both) the report holds no command-line token and no environment name or value of the child, so that what leaves the machine through a crash report is not the arguments (if a file is a dump of memory, the marker is then found: I expect no dump file on either runner).",
    "E4 (macOS watcher) with the pid of the parent on the command line and the re-check of `getppid()` after the watcher is armed, 0 of 20 children survive 3 s when their parent is killed at once after the children's pids were read (S4b: 1 of 1 survived without the check). The same series without the check (the watcher on `getppid()` read in the child): more than half of 20 survive.",
    "E5 (all three systems) parent death with a child that is blocked reading its channel: the child ends in all four combinations (normal end and kill of the parent, with and without the mechanism: the pipe or socket end is closed with the parent), within a few ms (the normal end: about 300 ms after the helper started + a few ms). A child stuck in a busy loop (never reads): ends with the mechanism (Linux `PR_SET_PDEATHSIG` from a long-lived thread, Windows job object with kill-on-close, macOS watcher with the re-check) within a few ms in both ways of ending the parent, and does not end without it (still running 3 s later).",
];

// ------------------------------------------------------------------------------------------------
// The marker and the tokens
// ------------------------------------------------------------------------------------------------

pub struct Tokens {
    /// 64 ASCII characters: a prefix and a counter; not in the probe's arguments or in the child's command line
    pub marker: String,
    /// a token on the child's command line (the child never reads it)
    pub arg: String,
    pub env_name: String,
    pub env_value: String,
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Fresh tokens from the clock and the process id (so that none of them is in the program's own text).
pub fn tokens() -> Tokens {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let a = mix(t ^ u64::from(std::process::id()));
    let b = mix(a);
    let c = mix(b);
    // prefix 7 + counter 57 = 64
    let counter = format!("{a:019}{b:019}{c:019}");
    let marker = format!("PTVS4C-{}", &counter[..57]);
    Tokens {
        marker,
        arg: format!("argtok{:016x}", mix(c)),
        env_name: format!("PTV_ENVTOK_{:08X}", mix(c ^ 1) as u32),
        env_value: format!("envval{:016x}", mix(c ^ 2)),
    }
}

// ------------------------------------------------------------------------------------------------
// Reading the files a crash left (CI runners only; the handoff of S4c allows the bytes of the new files)
// ------------------------------------------------------------------------------------------------

fn find(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// "found as UTF-8, as UTF-16LE" for one token
fn hits(bytes: &[u8], tok: &str) -> String {
    format!(
        "UTF-8 {}, UTF-16 {}",
        if find(bytes, tok.as_bytes()) {
            "yes"
        } else {
            "no"
        },
        if find(bytes, &utf16le(tok)) {
            "yes"
        } else {
            "no"
        }
    )
}

/// The keys of the top level of the first JSON object in `text` (a scan that counts braces outside strings; nothing
/// but key names is returned).
fn json_top_keys(text: &str) -> (Vec<String>, usize) {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    let mut keys = Vec::new();
    let mut in_str = false;
    let mut start = 0;
    let mut expect_key = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
                if depth == 1 && expect_key {
                    // a key if the next non-space is ':'
                    let mut j = i + 1;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < b.len() && b[j] == b':' {
                        keys.push(text[start..i].to_string());
                        expect_key = false;
                    }
                }
            }
        } else {
            match c {
                b'"' => {
                    in_str = true;
                    start = i + 1;
                }
                b'{' | b'[' => {
                    depth += 1;
                    if depth == 1 {
                        expect_key = true;
                    }
                }
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return (keys, i + 1);
                    }
                }
                b',' if depth == 1 => expect_key = true,
                _ => {}
            }
        }
        i += 1;
    }
    (keys, b.len())
}

/// What kind of file this is, and the names (never the contents) of its sections or keys.
fn structure(bytes: &[u8]) -> String {
    if bytes.starts_with(b"MDMP") {
        return "a minidump (starts with MDMP)".into();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        // UTF-16LE text with a byte order mark: Windows Error Reporting's Report.wer
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let u: Vec<u16> = pairs.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let text = String::from_utf16_lossy(&u);
        let mut names: Vec<String> = Vec::new();
        for l in text.lines() {
            if let Some((k, _)) = l.split_once('=') {
                // indices are folded: Sig[3].Name -> Sig[].Name
                let mut f = String::new();
                let mut skip = false;
                for ch in k.chars() {
                    match ch {
                        '[' => {
                            f.push('[');
                            skip = true;
                        }
                        ']' => {
                            f.push(']');
                            skip = false;
                        }
                        _ if !skip => f.push(ch),
                        _ => {}
                    }
                }
                if !names.contains(&f) {
                    names.push(f);
                }
            }
        }
        return format!(
            "UTF-16 text with a byte order mark, {} lines; key names: {}",
            text.lines().count(),
            names.join(", ")
        );
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let t = text.trim_start();
        if t.starts_with('{') {
            // `.ips`: a header object, then (after a newline) the body object
            let (k1, end) = json_top_keys(t);
            let rest = t[end..].trim_start();
            let k2 = if rest.starts_with('{') {
                json_top_keys(rest).0
            } else {
                Vec::new()
            };
            return format!(
                "JSON; first object's keys: {}; second object's keys: {}",
                k1.join(", "),
                if k2.is_empty() {
                    "(none)".into()
                } else {
                    k2.join(", ")
                }
            );
        }
        return format!("text, {} lines", text.lines().count());
    }
    "binary, not a minidump".into()
}

fn collect_files(p: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if p.is_file() {
        out.push(p.to_path_buf());
    } else if p.is_dir()
        && depth < 4
        && let Ok(rd) = std::fs::read_dir(p)
    {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for c in v {
            collect_files(&c, out, depth + 1);
        }
    }
}

/// Reads the entries of `dir` that are not in `before` (by name) and prints, for every file: size, where the tokens
/// occur, the structure's key names. Nothing else of a file's contents is printed.
pub fn analyze(dir: &Path, before: &[(String, u64)], after: &[(String, u64)], t: &Tokens) {
    let new: Vec<&(String, u64)> = after
        .iter()
        .filter(|(n, _)| !before.iter().any(|(b, _)| b == n))
        .collect();
    println!(
        "  {}: before {} entries, after {} entries, {} new",
        dir.display(),
        before.len(),
        after.len(),
        new.len()
    );
    let mut shown = 0;
    let mut total = [0usize; 6];
    for (name, _) in &new {
        let mut files = Vec::new();
        collect_files(&dir.join(name), &mut files, 0);
        for f in files {
            let Ok(mut fh) = std::fs::File::open(&f) else {
                continue;
            };
            let mut bytes = Vec::new();
            let _ = (&mut fh).take(8 << 20).read_to_end(&mut bytes);
            let size = std::fs::metadata(&f).map_or(0, |m| m.len());
            let rel = f.strip_prefix(dir).unwrap_or(&f).display().to_string();
            let m = find(&bytes, t.marker.as_bytes()) || find(&bytes, &utf16le(&t.marker));
            let pre = find(&bytes, b"PTVS4C-");
            let a = find(&bytes, t.arg.as_bytes()) || find(&bytes, &utf16le(&t.arg));
            let en = find(&bytes, t.env_name.as_bytes()) || find(&bytes, &utf16le(&t.env_name));
            let ev = find(&bytes, t.env_value.as_bytes()) || find(&bytes, &utf16le(&t.env_value));
            for (i, x) in [true, m, pre, a, en, ev].iter().enumerate() {
                if *x {
                    total[i] += 1;
                }
            }
            if shown < 6 || m || a || en || ev {
                shown += 1;
                println!(
                    "    {rel} ({size} bytes{}): marker {} ; prefix `PTVS4C-` {} ; command-line token {} ; environment name {} ; environment value {} ; {}",
                    if size > 8 << 20 {
                        ", first 8 MiB read"
                    } else {
                        ""
                    },
                    hits(&bytes, &t.marker),
                    hits(&bytes, "PTVS4C-"),
                    hits(&bytes, &t.arg),
                    hits(&bytes, &t.env_name),
                    hits(&bytes, &t.env_value),
                    structure(&bytes)
                );
            }
        }
    }
    println!(
        "    of {} files read: marker found in {}, prefix in {}, command-line token in {}, environment name in {}, environment value in {} (only the first 6 files and every file with a hit are listed above)",
        total[0], total[1], total[2], total[3], total[4], total[5]
    );
}

// ------------------------------------------------------------------------------------------------
// Item 2: parent death with a blocked child and a busy child
// ------------------------------------------------------------------------------------------------

fn alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        // a zombie is a process that has ended
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| s.rsplit(") ").next().map(|r| r.starts_with('Z')))
            .is_some_and(|z| !z)
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::s4b::plat::pid_alive(pid)
    }
}

fn kill9(pid: u32) {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        unsafe { kill(pid as i32, 9) };
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess};
        let h = unsafe { OpenProcess(0x0001, 0, pid) };
        if !h.is_null() {
            unsafe {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
        }
    }
}

fn wait_gone(pid: u32, ms: u64) -> Option<f64> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        if !alive(pid) {
            return Some(t.elapsed().as_secs_f64() * 1e3);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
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

fn spawn_helper(args: &[&str]) -> Option<(std::process::Child, Vec<u32>)> {
    let exe = std::env::current_exe().ok()?;
    let mut c = std::process::Command::new(exe)
        .args(["--pdfium-probe", "--role", "s4c-pd-parent"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let p = read_pids(&mut c);
    Some((c, p))
}

/// The role `s4c-pd-parent`: starts one child (`--state read|busy|sleep`, `--mech 1|0`, `--how exit|wait`,
/// `--check 1|0` on macOS), prints `PIDS <child>`, then ends 300 ms later (`exit`) or waits to be killed.
pub fn role_parent(args: &[String]) -> ! {
    let state = opt(args, "--state").unwrap_or_else(|| "sleep".into());
    let mech = opt(args, "--mech").as_deref() == Some("1");
    let how = opt(args, "--how").unwrap_or_else(|| "exit".into());
    let check = opt(args, "--check").as_deref() != Some("0");
    let me = std::process::id();
    let exe = std::env::current_exe().unwrap_or_else(|_| std::process::exit(3));
    let mut cmd = std::process::Command::new(exe);
    cmd.args([
        "--pdfium-probe",
        "--role",
        "s4c-pd-child",
        "--state",
        &state,
    ])
    .stdout(std::process::Stdio::null());
    if state == "read" {
        cmd.stdin(std::process::Stdio::piped());
    } else {
        cmd.stdin(std::process::Stdio::null());
    }
    #[cfg(target_os = "macos")]
    {
        cmd.args(["--watch", if mech { "1" } else { "0" }]);
        if mech && check {
            cmd.args(["--parent", &me.to_string()]);
        }
    }
    let _ = (&check, me);
    // Linux: the child is made by a thread that stays alive until the process ends (the S4a rule), and gets
    // PR_SET_PDEATHSIG there; Windows and macOS: made by the main thread
    #[cfg(target_os = "linux")]
    let (child, keep) = {
        use std::os::unix::process::CommandExt;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if mech {
                unsafe {
                    cmd.pre_exec(|| {
                        if libc::prctl(
                            libc::PR_SET_PDEATHSIG,
                            libc::SIGKILL as libc::c_long,
                            0,
                            0,
                            0,
                        ) != 0
                        {
                            return Err(std::io::Error::last_os_error());
                        }
                        Ok(())
                    });
                }
            }
            let c = cmd.spawn();
            let _ = tx.send(
                c.as_ref()
                    .map(std::process::Child::id)
                    .map_err(|e| e.to_string()),
            );
            // the thread keeps the child (and its stdin pipe) and does not end
            let _keep = c;
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        });
        match rx.recv() {
            Ok(Ok(pid)) => (pid, ()),
            _ => std::process::exit(4),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let (child, keep) = {
        let c = cmd.spawn().unwrap_or_else(|_| std::process::exit(4));
        #[cfg(windows)]
        if mech {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
            let job = crate::windows::make_job(true).unwrap_or_else(|_| std::process::exit(3));
            let ok = unsafe { AssignProcessToJobObject(job, c.as_raw_handle() as _) };
            if ok == 0 {
                eprintln!("assign failed");
            }
        }
        (c.id(), c)
    };
    let _ = &keep;
    println!("PIDS {child}");
    let _ = std::io::stdout().flush();
    if how == "wait" {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    std::process::exit(0);
}

/// The role `s4c-pd-child`: `--state read` blocks reading its stdin (its channel); `busy` loops without reading;
/// `sleep` sleeps. macOS: `--watch 1` arms the kqueue watcher (`--parent PID`: on that pid, then the re-check).
pub fn role_child(args: &[String]) -> ! {
    #[cfg(target_os = "macos")]
    if opt(args, "--watch").as_deref() == Some("1") {
        let _ = match opt(args, "--parent").and_then(|p| p.parse::<i32>().ok()) {
            Some(p) => crate::macos::start_watcher_checked(p),
            None => crate::macos::start_watcher_on_parent(),
        };
    }
    match opt(args, "--state").as_deref() {
        Some("read") => {
            let mut b = [0u8; 64];
            let mut i = std::io::stdin();
            loop {
                match i.read(&mut b) {
                    Ok(0) | Err(_) => std::process::exit(0),
                    Ok(_) => {}
                }
            }
        }
        Some("busy") => loop {
            std::hint::black_box(0u64);
        },
        _ => loop {
            std::thread::sleep(Duration::from_secs(3600));
        },
    }
}

fn mechanism_text() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "Linux: the helper (a stand-in for the app) makes the child from a thread that stays alive, with `PR_SET_PDEATHSIG` = SIGKILL set in the child before it starts (S4a's rule)"
    }
    #[cfg(windows)]
    {
        "Windows: the helper (a stand-in for the app) puts the child into a job object with kill-on-close (`make_job(true)` of S2b)"
    }
    #[cfg(target_os = "macos")]
    {
        "macOS: the child is given its parent's pid on its command line, arms the kqueue watcher (`EVFILT_PROC`, `NOTE_EXIT`) on that pid and then re-checks `getppid()` against it (the re-check of the S4c handoff)"
    }
}

/// Item 2, all systems: a child blocked on its channel and a child in a busy loop; the parent ends normally (300 ms
/// after the child started) or is killed (600 ms after the child started); with the mechanism and without it.
pub fn matrix() {
    println!("\n== S4c 2: parent death with a blocked child and a busy child ==");
    println!("{}", mechanism_text());
    println!(
        "child states: `read` = blocked reading its channel (a pipe from the helper; closing it ends the child by itself); `busy` = a loop that never reads. The end of the parent: `exit` = the helper ends normally 300 ms after the child started; `kill` = the driver kills the helper 600 ms after the child's pid was read. The child's end is awaited by polling (2 ms steps) for up to 3 s; a child still running is ended by the probe."
    );
    for state in ["read", "busy"] {
        for mech in ["1", "0"] {
            for how in ["exit", "wait"] {
                let Some((mut c, pids)) =
                    spawn_helper(&["--state", state, "--mech", mech, "--how", how])
                else {
                    println!("   {state}/{mech}/{how}: helper did not start");
                    continue;
                };
                let label = format!(
                    "child {state}, {}, parent {}",
                    if mech == "1" {
                        "with the mechanism"
                    } else {
                        "WITHOUT the mechanism (control)"
                    },
                    if how == "exit" {
                        "ends normally"
                    } else {
                        "is killed"
                    }
                );
                if how == "wait" {
                    std::thread::sleep(Duration::from_millis(600));
                    let _ = c.kill();
                }
                let t = Instant::now();
                let _ = c.wait();
                let helper_gone = t.elapsed().as_secs_f64() * 1e3;
                for pid in &pids {
                    match wait_gone(*pid, 3000) {
                        Some(ms) => println!(
                            "   {label}: helper gone after {helper_gone:.1} ms (counted from the wait); the child (pid {pid}) was gone {ms:.1} ms later"
                        ),
                        None => {
                            println!(
                                "   {label}: helper gone after {helper_gone:.1} ms; the child (pid {pid}) was STILL RUNNING 3 s later (the probe ends it now)"
                            );
                            kill9(*pid);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
/// macOS: the race of S4b, repeated `n` times, with and without the re-check.
pub fn mac_race(n: usize) {
    println!("\n== S4c 2: the macOS watcher race, {n} repeats per variant ==");
    println!(
        "the helper starts a sleeping child with the kqueue watcher and the driver kills the helper (SIGKILL) at once after it read the child's pid; after all {n} repeats the driver waits 3 s and counts the children that are still running (S4b: 1 of 1 survived)."
    );
    for (check, label) in [
        (
            "1",
            "pid of the parent on the command line, re-check of getppid() after arming",
        ),
        (
            "0",
            "as S4b: the watcher on getppid() read in the child (no pid on the command line, no re-check)",
        ),
    ] {
        let mut pids = Vec::new();
        for _ in 0..n {
            if let Some((mut c, p)) = spawn_helper(&[
                "--state", "sleep", "--mech", "1", "--how", "wait", "--check", check,
            ]) {
                let _ = c.kill();
                let _ = c.wait();
                pids.extend(p);
            }
        }
        std::thread::sleep(Duration::from_millis(3000));
        let surv: Vec<u32> = pids.iter().copied().filter(|p| alive(*p)).collect();
        println!(
            "   {label}: {} children started, {} still running 3 s after the last kill (the probe ends them now)",
            pids.len(),
            surv.len()
        );
        for p in surv {
            kill9(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_is_64_characters_and_the_tokens_differ() {
        let t = tokens();
        assert_eq!(t.marker.len(), 64);
        assert!(t.marker.starts_with("PTVS4C-"));
        assert!(t.marker[7..].bytes().all(|b| b.is_ascii_digit()));
        assert_ne!(t.arg, t.env_value);
    }

    #[test]
    fn json_top_level_keys_are_listed_without_the_values() {
        let (k, end) = json_top_keys(r#"{"a": 1, "b": {"c": [1, 2, {"d": "x"}]}, "e": "}{"} tail"#);
        assert_eq!(k, vec!["a", "b", "e"]);
        assert!(end > 0);
    }

    #[test]
    fn a_wer_report_is_described_by_key_names_only() {
        let mut b = vec![0xFF, 0xFE];
        for u in "Version=1\r\nSig[0].Name=App\r\nSig[0].Value=secret\r\nSig[1].Name=Mod\r\n"
            .encode_utf16()
        {
            b.extend_from_slice(&u.to_le_bytes());
        }
        let d = structure(&b);
        assert!(d.contains("Version") && d.contains("Sig[].Name") && !d.contains("secret"));
    }

    #[test]
    fn the_search_sees_utf8_and_utf16() {
        let m = "PTVS4C-123";
        let mut b = b"xx".to_vec();
        b.extend(utf16le(m));
        assert_eq!(hits(&b, m), "UTF-8 no, UTF-16 yes");
    }
}
