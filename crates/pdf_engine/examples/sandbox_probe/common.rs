//! Code shared by the three systems of the RFC 051 probe: result kinds, the row table type, the line format the
//! roles speak, the orchestrator loop and the matrix printer. Nothing here touches the operating system except
//! spawning the probe's own roles and creating/removing the scratch world.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const MARKER_FILE: &str = ".ptv-sandbox-probe-world";

// ----------------------------------------------------------------------------------------------------
// The CI-only guard (RFC 051 spike S2b, Part A)
// ----------------------------------------------------------------------------------------------------

/// The Windows and macOS probes attempt forbidden actions (a throw-away registry key, a clipboard-handle request,
/// ACL changes, an AppContainer profile). They run only on a CI runner, which is a throw-away machine: the decision
/// is "the environment variable `GITHUB_ACTIONS` is exactly `true`". The Linux probe is not guarded.
pub fn os_rows_allowed(github_actions: Option<&str>) -> bool {
    github_actions == Some("true")
}

/// Called first thing by the Windows and macOS probes: refuses (one line, exit status 2) before anything is created.
#[allow(dead_code)] // the Linux probe does not call it
pub fn refuse_unless_ci() {
    if !os_rows_allowed(std::env::var("GITHUB_ACTIONS").ok().as_deref()) {
        println!(
            "sandbox_probe: refusing to run. On Windows and macOS this probe attempts actions that a sandbox should forbid (a throw-away registry key, a clipboard request, ACL changes, an AppContainer profile) and is meant for a throw-away CI runner only (GITHUB_ACTIONS=true). The Linux probe has no such limit."
        );
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::os_rows_allowed;

    #[test]
    fn only_exactly_true_allows_the_os_rows() {
        assert!(os_rows_allowed(Some("true")));
    }

    #[test]
    fn anything_else_refuses() {
        for v in [
            None,
            Some(""),
            Some("false"),
            Some("TRUE"),
            Some("True"),
            Some("1"),
            Some("true "),
            Some(" true"),
        ] {
            assert!(!os_rows_allowed(v), "{v:?} must refuse");
        }
    }
}

// ----------------------------------------------------------------------------------------------------
// Results
// ----------------------------------------------------------------------------------------------------

/// What one attempt showed. The text inside `Denied` is the platform's own name of the error.
#[derive(Clone, Debug)]
#[allow(dead_code)] // each platform builds the variants it needs
pub enum Res {
    Allowed,
    Denied(String),
    NotFound,
    Yes(String),
    No(String),
    Other(String),
    Skipped(String),
}

impl Res {
    pub fn wire(&self) -> String {
        match self {
            Res::Allowed => "ALLOWED".into(),
            Res::Denied(e) => format!("DENIED({e})"),
            Res::NotFound => "NOTFOUND".into(),
            Res::Yes(s) => format!("YES({s})"),
            Res::No(s) => format!("NO({s})"),
            Res::Other(s) => format!("OTHER({s})"),
            Res::Skipped(s) => format!("SKIPPED({s})"),
        }
    }
}

/// The kind letter of a wire result: A allowed, D denied, N not found, Y yes, X no, O other, S skipped.
pub fn kind_of(wire: &str) -> char {
    let head = wire.split('(').next().unwrap_or("");
    match head {
        "ALLOWED" => 'A',
        "DENIED" => 'D',
        "NOTFOUND" => 'N',
        "YES" => 'Y',
        "NO" => 'X',
        "SKIPPED" => 'S',
        _ => 'O',
    }
}

pub type Row = (Res, String);

pub fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

pub fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

pub fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

pub fn println_flush(s: &str) {
    let mut o = io::stdout().lock();
    let _ = writeln!(o, "{s}");
    let _ = o.flush();
}

// ----------------------------------------------------------------------------------------------------
// The table of rows
// ----------------------------------------------------------------------------------------------------
// Expectation letters, one per run in the platform's run order: A allowed, D denied, N not found, Y yes, X no,
// '-' record only, '?' no prediction. `why` is the one-line reason written next to the expectation.

pub struct RowDef<C: 'static> {
    pub id: &'static str,
    pub group: char,
    pub label: &'static str,
    pub expect: &'static str,
    pub why: &'static str,
    pub f: Option<fn(&C) -> Row>,
}

pub const fn row<C>(
    id: &'static str,
    group: char,
    label: &'static str,
    expect: &'static str,
    f: Option<fn(&C) -> Row>,
) -> RowDef<C> {
    RowDef {
        id,
        group,
        label,
        expect,
        why: "",
        f,
    }
}

#[allow(dead_code)]
pub const fn row_why<C>(
    id: &'static str,
    group: char,
    label: &'static str,
    expect: &'static str,
    why: &'static str,
    f: Option<fn(&C) -> Row>,
) -> RowDef<C> {
    RowDef {
        id,
        group,
        label,
        expect,
        why,
        f,
    }
}

/// Everything the orchestrator needs to know about one system.
pub struct Platform<C: 'static> {
    pub title: &'static str,
    pub run_names: &'static [&'static str],
    pub default_runs: &'static str,
    /// The run with no restrictions: every forbidden row must show ALLOWED there.
    pub control: &'static str,
    pub rows: &'static [RowDef<C>],
    pub expect_of: fn(&RowDef<C>, usize) -> char,
    pub environment: fn() -> Vec<(String, String)>,
    /// (orchestrator exe, world base, run, mode "l1" | "l1c") -> the lifecycle row.
    pub lifecycle_row: fn(&Path, &Path, &str, &str) -> Row,
    /// Called once before the runs (with the run names): set-up the system needs; returns facts for the header.
    pub before: fn(&[String]) -> Vec<(String, String)>,
    /// Called once after the runs, also after a panic in them: undo what `before` did; returns facts to print.
    pub after: fn() -> Vec<(String, String)>,
}

/// For the systems that need no set-up.
#[allow(dead_code)]
pub fn no_facts_before(_: &[String]) -> Vec<(String, String)> {
    Vec::new()
}

/// For the systems that need no clean-up.
#[allow(dead_code)]
pub fn no_facts_after() -> Vec<(String, String)> {
    Vec::new()
}

// ----------------------------------------------------------------------------------------------------
// Running the roles
// ----------------------------------------------------------------------------------------------------

pub struct RunOut {
    pub rows: BTreeMap<String, (String, String)>,
    pub infos: Vec<String>,
    pub obs: BTreeMap<String, usize>,
}

pub fn read_small(p: &str) -> String {
    fs::read_to_string(p)
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|e| format!("unreadable ({})", e.kind()))
}

pub fn spawn_role(
    exe: &Path,
    extra: &[&str],
    dir: &Path,
    run: &str,
    rows: &str,
    mark: bool,
) -> io::Result<Child> {
    let mut c = Command::new(exe);
    c.args(["--role", "parent", "--run", run, "--rows", rows, "--dir"])
        .arg(dir)
        .args(extra);
    if mark {
        c.arg("--mark");
    }
    c.stdout(Stdio::piped()).stdin(Stdio::null()).spawn()
}

pub fn collect_lines(child: &mut Child) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

fn parse_line(line: &str, out: &mut RunOut) {
    let f: Vec<&str> = line.splitn(5, '\t').collect();
    match f.first().copied() {
        Some("ROW") if f.len() >= 4 => {
            out.rows.insert(
                f[2].to_string(),
                (
                    f[3].to_string(),
                    f.get(4).copied().unwrap_or("").to_string(),
                ),
            );
        }
        Some("INFO") if f.len() >= 3 => out.infos.push(f[2..].join(" ")),
        Some("OBS") if f.len() >= 4 => {
            out.obs.insert(f[2].to_string(), f[3].parse().unwrap_or(0));
        }
        _ => out.infos.push(format!("(unparsed) {} bytes", line.len())),
    }
}

fn run_one<C>(
    p: &Platform<C>,
    exe: &Path,
    base: &Path,
    run: &str,
    rows: &str,
    lifecycle: bool,
    mark: bool,
) -> RunOut {
    let mut out = RunOut {
        rows: BTreeMap::new(),
        infos: Vec::new(),
        obs: BTreeMap::new(),
    };
    match spawn_role(exe, &[], &base.join(run), run, rows, mark) {
        Ok(mut ch) => {
            let rx = collect_lines(&mut ch);
            let deadline = Instant::now() + Duration::from_secs(90);
            loop {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(l) => parse_line(&l, &mut out),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if Instant::now() > deadline {
                            out.infos.push(
                                "ANOMALY: the parent role did not finish within 90 s; killed"
                                    .into(),
                            );
                            let _ = ch.kill();
                            break;
                        }
                    }
                }
            }
            let _ = ch.wait();
        }
        Err(e) => out
            .infos
            .push(format!("ANOMALY: could not start the parent role: {e}")),
    }
    if lifecycle && rows != "allowed" {
        for (id, mode) in [("L1", "l1"), ("L1c", "l1c")] {
            let (res, detail) = (p.lifecycle_row)(exe, base, run, mode);
            out.rows.insert(id.to_string(), (res.wire(), detail));
        }
    }
    out
}

pub fn orchestrate<C>(p: &Platform<C>, args: &[String]) -> ! {
    let exe = std::env::current_exe().unwrap_or_default();
    let runs: Vec<String> = opt(args, "--runs")
        .unwrap_or_else(|| p.default_runs.into())
        .split(',')
        .map(str::to_string)
        .collect();
    if let Some(bad) = runs.iter().find(|r| !p.run_names.contains(&r.as_str())) {
        println!("unknown run {bad}; known: {}", p.run_names.join(", "));
        std::process::exit(2);
    }
    let rows = opt(args, "--rows").unwrap_or_else(|| "all".into());
    let base = opt(args, "--world").map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join(format!("ptv-sandbox-probe-{}", std::process::id()))
    });
    if let Err(e) = fs::create_dir(&base) {
        println!(
            "cannot create the scratch world {} (it must not exist yet): {e}",
            base.display()
        );
        std::process::exit(2);
    }
    let base = fs::canonicalize(&base).unwrap_or(base);
    let _ = fs::write(base.join(MARKER_FILE), "created by sandbox_probe\n");
    println!("== {} ==", p.title);
    println!("scratch world: {}", base.display());
    println!("\n== environment ==");
    for (k, v) in (p.environment)() {
        println!("{k}: {v}");
    }
    let lifecycle = !flag(args, "--no-lifecycle");
    let mark = flag(args, "--mark");
    for (k, v) in (p.before)(&runs) {
        println!("{k}: {v}");
    }
    let mut all: BTreeMap<String, RunOut> = BTreeMap::new();
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for run in &runs {
            let out = run_one(p, &exe, &base, run, &rows, lifecycle, mark);
            println!("\n== run {run} ==");
            for i in &out.infos {
                println!("{i}");
            }
            all.insert(run.clone(), out);
        }
    }));
    // undo the set-up on every path, a panic in the runs included
    let facts = (p.after)();
    if !facts.is_empty() {
        println!("\n== after the runs ==");
        for (k, v) in facts {
            println!("{k}: {v}");
        }
    }
    if ran.is_err() {
        println!("ANOMALY: the orchestrator panicked while running; the set-up was undone above");
        let _ = fs::remove_dir_all(&base);
        std::process::exit(3);
    }
    print_matrix(p, &runs, &all, &rows);
    // remove the world, only if it is still the one this program made
    if base.join(MARKER_FILE).exists() {
        let _ = fs::remove_dir_all(&base);
    }
    println!("\nscratch world removed: {}", !base.exists());
    std::process::exit(0);
}

// ----------------------------------------------------------------------------------------------------
// The matrix
// ----------------------------------------------------------------------------------------------------

fn short(wire: &str) -> String {
    match kind_of(wire) {
        'D' => format!(
            "D:{}",
            wire.trim_start_matches("DENIED(").trim_end_matches(')')
        ),
        'A' => "A".into(),
        'N' => "N".into(),
        'Y' => "Y".into(),
        'X' => "X".into(),
        'S' => "SKIP".into(),
        _ => "O!".into(),
    }
}

fn print_matrix<C>(
    p: &Platform<C>,
    runs: &[String],
    all: &BTreeMap<String, RunOut>,
    rows_mode: &str,
) {
    let idx_of = |r: &str| p.run_names.iter().position(|n| *n == r).unwrap_or(0);
    println!("\n== matrix: actual (expected written before the first run) ==");
    println!(
        "cell = actual; `!` after the cell = deviates from the expectation; A allowed, D:<error> denied, N not found, Y/X yes/no, O! other, SKIP skipped"
    );
    let mut head = format!("{:<5} {:<66}", "row", "what");
    for r in runs {
        head.push_str(&format!(" {:<13}", r));
    }
    println!("{head}");
    let mut deviations: Vec<String> = Vec::new();
    let mut control: Vec<String> = Vec::new();
    for def in p.rows {
        if rows_mode == "allowed" && def.group != 'A' {
            continue;
        }
        let mut line = format!(
            "{:<5} {:<66}",
            def.id,
            def.label.chars().take(66).collect::<String>()
        );
        for r in runs {
            let exp = (p.expect_of)(def, idx_of(r));
            let cell = match all.get(r).and_then(|o| o.rows.get(def.id)) {
                Some((wire, detail)) => {
                    let k = kind_of(wire);
                    let dev = !matches!(exp, '-' | '?') && k != exp;
                    let mut s = short(wire);
                    if dev {
                        s.push('!');
                        let seen = all
                            .get(r)
                            .and_then(|o| o.obs.get(def.id))
                            .map(|n| format!("; parent saw {n}"))
                            .unwrap_or_default();
                        deviations.push(format!(
                            "{} {r}: expected {exp}, actual {wire} {detail}{seen}",
                            def.id
                        ));
                    }
                    if r == p.control && exp == 'A' && k != 'A' && def.group != 'L' {
                        control.push(format!("{}: {wire} {detail}", def.id));
                    }
                    s
                }
                None => {
                    if r == p.control && exp == 'A' && def.group != 'L' {
                        control.push(format!(
                            "{}: no row was reported (the run did not get that far)",
                            def.id
                        ));
                    }
                    "(no row)".to_string()
                }
            };
            line.push_str(&format!(" {:<13}", cell));
        }
        println!("{line}");
    }
    println!(
        "\n== expectations (runs in this order: {}) ==",
        p.run_names.join(" ")
    );
    for def in p.rows {
        if rows_mode == "allowed" && def.group != 'A' {
            continue;
        }
        let extra = if def.group == 'T' && p.run_names.contains(&"R1n") {
            "  (R1n: A)"
        } else {
            ""
        };
        let why = if def.why.is_empty() {
            String::new()
        } else {
            format!("  -- {}", def.why)
        };
        println!("{:<5} {}{extra}{why}", def.id, def.expect);
    }
    println!(
        "\n== control check ({}: every row expected ALLOWED must show ALLOWED) ==",
        p.control
    );
    if !runs.iter().any(|r| r == p.control) {
        println!("{} was not run", p.control);
    } else if control.is_empty() {
        println!(
            "OK: every row expected ALLOWED under {} did show ALLOWED",
            p.control
        );
    } else {
        for c in &control {
            println!("CONTROL PROBLEM {c}");
        }
    }
    println!(
        "\n== deviations from the expectations ({}) ==",
        deviations.len()
    );
    for d in &deviations {
        println!("{d}");
    }
    println!("\n== every row, every run (expected / actual / detail / what the parent saw) ==");
    for def in p.rows {
        if rows_mode == "allowed" && def.group != 'A' {
            continue;
        }
        for r in runs {
            let exp = (p.expect_of)(def, idx_of(r));
            if let Some(o) = all.get(r)
                && let Some((wire, detail)) = o.rows.get(def.id)
            {
                let seen = o
                    .obs
                    .get(def.id)
                    .map(|n| format!(" | parent saw {n}"))
                    .unwrap_or_default();
                println!("{:<5} {r} exp {exp} | {wire} | {detail}{seen}", def.id);
            }
        }
    }
}
