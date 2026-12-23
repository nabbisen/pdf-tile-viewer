//! RFC 051 spike S4c, item 0: the probe does not let a child crash itself on purpose (`render:abort`, `render:segv`, the
//! flaky fault) unless the platform cannot write a dump for it, or the run was started with `--allow-dumps N`.
//!
//! * "The switch is on" means: on Linux the child's core limit is 0 or the child is not dumpable (what S4a2's
//!   `core_guard` sets). On Windows and macOS no setting of the child stops the system's crash reports (S4b measured
//!   it), so every crash there needs `--allow-dumps N`.
//! * `--allow-dumps N` (N a count): at most N children are allowed to crash on purpose in the whole run; the count is
//!   kept in a file inside the scratch world (one byte per crash), so that the children of all supervisors share it.
//!   The N is printed at the start. A child over the count does not crash: it prints a line and exits with code 86.
//! * The parent checks first (`parent_check`): a section that would start a crashing child without the switch stops
//!   the whole probe with a line that names the argument, before the child exists. The child checks again
//!   (`child_check`) because the fault can come from any part of the code (the flaky fault, a fault given by hand).
//!
//! What this does not cover: the kills that a restriction itself causes (a seccomp rule that kills with SIGSYS in the
//! S3b rows) are not on purpose and are not gated; I did not audit S1 and S3 rows for them.

use std::io::Write;
use std::path::PathBuf;

const ENV_N: &str = "PTV_PROBE_ALLOW_DUMPS";
const ENV_FILE: &str = "PTV_PROBE_ALLOW_DUMPS_FILE";

/// Called first thing by the parent: reads `--allow-dumps N` and `--world BASE` from the arguments and puts the
/// allowance into the environment, which the children inherit.
pub fn init(args: &[String]) {
    // a child never changes what it inherited
    if args.iter().any(|a| a == "--role" || a == "--child") {
        return;
    }
    let n = args
        .iter()
        .position(|a| a == "--allow-dumps")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u64>().ok());
    let world = args
        .iter()
        .position(|a| a == "--world")
        .and_then(|i| args.get(i + 1));
    // SAFETY: called at the start of main, before any other thread exists
    unsafe {
        std::env::remove_var(ENV_N);
        std::env::remove_var(ENV_FILE);
        if let Some(n) = n {
            std::env::set_var(ENV_N, n.to_string());
            if let Some(w) = world {
                std::env::set_var(ENV_FILE, PathBuf::from(w).join("crash-count"));
            }
        }
    }
    if let Some(n) = n {
        println!(
            "crash gate: --allow-dumps {n}: at most {n} children may crash on purpose in this run; the system may write dumps or crash reports for them"
        );
    }
}

fn allowed() -> Option<(u64, Option<PathBuf>)> {
    let n = std::env::var(ENV_N).ok()?.parse::<u64>().ok()?;
    Some((n, std::env::var_os(ENV_FILE).map(PathBuf::from)))
}

/// Parent side: the allowance as the text `N@FILE` that a child gets in its options (the child's environment may not
/// be the parent's: S3c builds some children's environments itself).
pub fn allowance() -> Option<String> {
    let (n, f) = allowed()?;
    Some(format!(
        "{n}@{}",
        f.map(|p| p.display().to_string()).unwrap_or_default()
    ))
}

/// Child side: put the allowance given in the options into this process's environment.
pub fn adopt(allow: &str) {
    if let Some((n, f)) = allow.split_once('@') {
        // SAFETY: called at the start of the child, before it starts other threads
        unsafe {
            std::env::set_var(ENV_N, n);
            if !f.is_empty() {
                std::env::set_var(ENV_FILE, f);
            }
        }
    }
}

/// Can this process (a child) still produce a dump when it crashes?
pub fn dumps_possible_here() -> bool {
    #[cfg(target_os = "linux")]
    {
        let mut lim = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        let r = unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut lim) };
        let dumpable = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
        // unknown values count as "possible"
        !(r == 0 && lim.rlim_cur == 0 || dumpable == 0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Parent side, before a child is started: does this fault spec crash the child on purpose?
pub fn crashes(fault: &str) -> bool {
    fault.contains("abort") || fault.contains("segv")
}

/// Parent side: stop the whole probe if a child that crashes on purpose would be started without the switch and
/// without `--allow-dumps`. `switch_on` is what the parent knows about the child's switch (Linux: `core_guard`).
pub fn parent_check(section: &str, fault: &str, switch_on: bool) {
    if !crashes(fault) || (switch_on && cfg!(target_os = "linux")) || allowed().is_some() {
        return;
    }
    println!(
        "\nREFUSED by the crash gate: {section} would start a child that crashes on purpose (fault `{fault}`) without the dump switch, and this run has no `--allow-dumps N`. Nothing was started; the probe stops here."
    );
    let _ = std::io::stdout().flush();
    std::process::exit(86);
}

/// Child side, just before the child crashes itself on purpose.
pub fn child_check(what: &str) {
    if !dumps_possible_here() {
        return;
    }
    let Some((n, file)) = allowed() else {
        eprintln!(
            "PTV-CRASH-GATE refused {what}: dumps are possible and there is no --allow-dumps"
        );
        std::process::exit(86);
    };
    let Some(file) = file else {
        // no counter file known: the allowance is not counted
        return;
    };
    let count = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .and_then(|mut f| {
            f.write_all(b"x")?;
            f.metadata().map(|m| m.len())
        })
        .unwrap_or(u64::MAX);
    if count > n {
        eprintln!("PTV-CRASH-GATE refused {what}: more than the {n} crashes of --allow-dumps");
        std::process::exit(86);
    }
}
