//! RFC 051 spike S4c, item 0: the probe does not let a child crash itself on purpose (`render:abort`, `render:segv`, the
//! flaky fault) unless the platform cannot write a dump for it, or the run was started with `--allow-dumps N`.
//!
//! * "The switch is on" means: on Linux the child's core limit is 0 or the child is not dumpable (what S4a2's
//!   `core_guard` sets). On Windows and macOS no setting of the child stops the system's crash reports (S4b measured
//!   it), so every crash there needs `--allow-dumps N`.
//! * `--allow-dumps N` (N a count): at most N children are allowed to be started with a fault that crashes them on
//!   purpose in the whole run (counted by the parent when it starts the child: an upper bound of the crashes; a child of
//!   a restricted run cannot write a counter of its own, which iteration 1 of S4c found out). The N is printed at the
//!   start. The N+1st such child is not started: the probe prints a line and stops with code 86.
//! * The parent checks first (`parent_check`): a section that would start a crashing child without the switch stops
//!   the whole probe with a line that names the argument, before the child exists. The child checks again
//!   (`child_check`) because the fault can come from any part of the code (the flaky fault, a fault given by hand).
//!
//! What this does not cover: the kills that a restriction itself causes (a seccomp rule that kills with SIGSYS in the
//! S3b rows) are not on purpose and are not gated; I did not audit S1 and S3 rows for them.

use std::io::Write;

const ENV_N: &str = "PTV_PROBE_ALLOW_DUMPS";
static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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
    // SAFETY: called at the start of main, before any other thread exists
    unsafe {
        std::env::remove_var(ENV_N);
        if let Some(n) = n {
            std::env::set_var(ENV_N, n.to_string());
        }
    }
    if let Some(n) = n {
        println!(
            "crash gate: --allow-dumps {n}: at most {n} children may crash on purpose in this run; the system may write dumps or crash reports for them"
        );
    }
}

fn allowed() -> Option<u64> {
    std::env::var(ENV_N).ok()?.parse::<u64>().ok()
}

/// Parent side: the allowance as the text `N@FILE` that a child gets in its options (the child's environment may not
/// be the parent's: S3c builds some children's environments itself).
pub fn allowance() -> Option<String> {
    allowed().map(|n| format!("{n}@"))
}

/// Child side: put the allowance given in the options into this process's environment.
pub fn adopt(allow: &str) {
    if let Some((n, _)) = allow.split_once('@') {
        // SAFETY: called at the start of the child, before it starts other threads
        unsafe { std::env::set_var(ENV_N, n) };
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
/// without `--allow-dumps`, or as the N+1st of `--allow-dumps N`. `switch_on` is what the parent knows about the
/// child's switch (Linux: `core_guard`).
pub fn parent_check(section: &str, fault: &str, switch_on: bool) {
    if !crashes(fault) || (switch_on && cfg!(target_os = "linux")) {
        return;
    }
    let refuse = |why: String| -> ! {
        println!(
            "\nREFUSED by the crash gate: {section} would start a child that crashes on purpose (fault `{fault}`): {why}. Nothing was started; the probe stops here."
        );
        let _ = std::io::stdout().flush();
        std::process::exit(86);
    };
    match allowed() {
        None => refuse(
            "no dump switch is on in that child and this run has no `--allow-dumps N`".into(),
        ),
        Some(n) => {
            let k = STARTED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            if k > n {
                refuse(format!(
                    "that is child number {k} of this kind; --allow-dumps allows {n}"
                ));
            }
        }
    }
}

/// Child side, just before the child crashes itself on purpose (the parent has counted it already).
pub fn child_check(what: &str) {
    if dumps_possible_here() && allowed().is_none() {
        eprintln!(
            "PTV-CRASH-GATE refused {what}: dumps are possible and there is no --allow-dumps"
        );
        std::process::exit(86);
    }
}
