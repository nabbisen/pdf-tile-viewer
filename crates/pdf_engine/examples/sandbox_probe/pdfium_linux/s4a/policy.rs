//! RFC 051 spike S4a2 (Linux): restart policies that keep a document readable, deadlines that follow the request, and
//! the child's core-dump switch. Handoff `rfcs/handoffs/release-2.2.0/051-spike-s4a2-supervisor-policy.md`. Measure
//! only: every cap, factor, watchdog and delay below is a test parameter, none is a recommendation.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4a2 [--quick] [--n N]     # all three parts
//!   --s4a2-policy   Part A and B: three policies, five scenarios
//!   --s4a2-core     Part C: the core-dump switch (the only series that lets children dump: 20 crashes)
//!   --s4a2-deadline Part D: the smallest watchdog that did not kill a healthy tile in 100 tries
//! ```
//! Only synthetic documents, the repository fixture `jpeg-rgb.pdf`, and the scratch world. Every crashing child runs
//! with the core guard on, except the 20 crashes of the one comparison series in Part C. The system's crash-dump
//! stores are never read.

use super::*;
use std::os::unix::fs::MetadataExt as _;

/// Expectations of S4a2, written before the first run; the words never change.
pub const EXPECTATIONS_S4A2: &[&str] = &[
    "W1 poison page (text-100, page 50 crashes the child every time, a reader asks pages 1 to 100 twice at scale 1.0): policy A with a small cap (4) is refused during the first or second pass and every later page, good ones included, is refused with no child started; A with cap 20 is not refused but starts two children for each time the poison page is asked (four in all); B and C deliver 199 of 200 tiles in the pass pair, answer the second ask of the poison page from memory with no child started (children started: 1 + 2 = 3 to 4 in all), and are never refused; C equals B here because a crash is not a watchdog kill.",
    "W2 poison search (a search crashes the child at page 50 whatever the query; three different queries with renders between, then the first query again): every search fails after two children; renders after it work in B and C and in A with the larger cap; A with cap 4 is refused after the second failed search so the third query and the later renders are refused; B and C answer the repeat of the first query from memory.",
    "W3 all-poison (every request kills the child): A starts cap + 1 children and then refuses; B and C start 2 x (consecutive cap) + 1 children (7 for cap 3) and then refuse, whatever the number of requests; a repeated identical request is answered from memory after its first failure (no child) until the consecutive cap is reached. The most children started in one second is bounded by the time one crash and start take (child start about 5 ms, crash detection 15 to 60 ms, reopen 6 ms): I expect between 15 and 60 children in the busiest second locally if the cap allows so many, but here at most 7 to 21 children are started in all, so the number is the cap, not the pace; no pacing exists in the prototype.",
    "W4 slow but healthy (watchdog 100 ms, the child delays each render answer by D): at D = 50 ms (0.5x) all 20 tiles are delivered, no kill, in every policy. At D = 150 ms (1.5x) A and B kill every tile twice (ChildFailed) and are refused after the cap; C with factor 2 delivers all 20 tiles, each after one kill (a kill and a restart per tile, about 100 + 25 ms lost per tile). At D = 300 ms (3x) A, B and C with factor 2 fail every tile and are refused; C with factor 4 delivers all 20, each after one kill.",
    "W5 intermittent crash (1 render in 50 crashes the child, seeded, 500 renders): about 10 crashes per run; A with cap 4 is refused after the fourth or fifth crash (about 200 renders in); A with cap 20 is not refused (10 crashes need 10 restarts); B and C are never refused; every crashed tile is delivered by the retry on the new child except with probability 1/50 per retry (about 0.2 tiles lost per run, so 0 or 1); children started about 11 for the policies that finish.",
    "W6 the core guard: the values read back are core limit `0 0 bytes`, PR_GET_DUMPABLE 0, `/proc/self` owned by uid 0 (the owner change that not-dumpable causes), and CoreDumping 0. Detection of an abort or SIGSEGV crash is 15 to 25 ms shorter with the guard on than off locally (about 13 ms on the CI runner), i.e. with the guard the crash is seen within 10 to 40 ms.",
    "W7 what not-dumpable changes for the parent: the parent (same user) can still read `/proc/PID/stat`, `status`, `limits` and `cmdline` of the child; it cannot read `environ`, `maps`, or list `fd` (permission denied), because those entries need ptrace-level access. S1's matrix and S3's Q1 rerun with the switch on give identical outcome rows; any row that reads a /proc entry of the child that is not one of the readable ones above may differ (I do not know of one).",
    "W8 deadlines: the smallest watchdog that never killed a healthy tile in 100 tries lies at 1.0x to 1.5x of the largest answer time seen in a 100-try run without a watchdog (the slowest of 100 decides); at 1.0x of it the kills are 0 in 100 (it is the found value), at 1.5x and 2x also 0; on the CI runner every value is about twice the local one; text-100 and text-1000 give about the same value per bucket (the tile, not the document size, sets the time); the image document's scale-5.0 value is the largest.",
];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Tally {
    ok: u32,
    failed: u32,
    memory: u32,
    refused: u32,
    other: u32,
}

impl Tally {
    fn code(o: &Outcome) -> &'static str {
        match &o.result {
            Ok(f) if f.kind != A_ERROR => "ok",
            Ok(_) => "ERR",
            Err(SupErr::ChildFailed(_)) if o.tl.from_memory => "MEM",
            Err(SupErr::ChildFailed(_)) => "FAIL",
            Err(SupErr::Refused(_)) => "REFUSED",
            Err(SupErr::BadRequest(_)) => "BAD",
        }
    }
    fn add(&mut self, c: &str) {
        match c {
            "ok" => self.ok += 1,
            "FAIL" => self.failed += 1,
            "MEM" => self.memory += 1,
            "REFUSED" => self.refused += 1,
            _ => self.other += 1,
        }
    }
}

/// run-length text of a sequence of codes: `ok x49, FAIL, ok x50`
fn rle(v: &[&'static str]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j < v.len() && v[j] == v[i] {
            j += 1;
        }
        out.push(if j - i > 1 {
            format!("{} x{}", v[i], j - i)
        } else {
            v[i].to_string()
        });
        i = j;
    }
    out.join(", ")
}

/// what the reader of the app would see for these counts (facts about the existing states, no design)
fn app_terms(t: &Tally, refused: bool, label: &str) -> String {
    format!(
        "{} {label} drawn; {} show \"could not be displayed\" ({} of them at once, from memory); {} refused with the document-level refusal{}",
        t.ok,
        t.failed + t.memory,
        t.memory,
        t.refused,
        if refused {
            "; the document ends refused"
        } else {
            "; the document is not refused"
        }
    )
}

struct RunRes {
    /// S4c: the deadline of the first attempt of every request
    deadlines_all: Vec<u64>,
    /// S4b: watchdog kills (timeouts), and the deadline of the first attempt of the first ten requests (ms)
    timeouts: u32,
    deadlines: Vec<u64>,
    seq: Vec<&'static str>,
    t: Tally,
    started: u32,
    restarts: u32,
    refused: bool,
    ms: f64,
    kills: u32,
    max_per_s: usize,
    min_gap_ms: f64,
    first_refusal_ms: Option<f64>,
}

fn starts_stats(log: &[u64]) -> (usize, f64) {
    let mut best = 0;
    for (i, a) in log.iter().enumerate() {
        let n = log[i..]
            .iter()
            .take_while(|b| **b - *a < 1_000_000_000)
            .count();
        best = best.max(n);
    }
    let gap = log
        .windows(2)
        .map(|w| ms_of(w[1] - w[0]))
        .fold(f64::INFINITY, f64::min);
    (best, if gap.is_finite() { gap } else { 0.0 })
}

/// runs `reqs` through a supervisor made from `cfg`; the document is opened first (not counted in the sequence)
fn run_seq(w: &World, doc: &str, cfg: SupCfg, reqs: &[Req]) -> RunRes {
    let mut s = Sup::new(w, &doc_path(w, doc), cfg);
    let _ = s.call(&open_req());
    let mut t = Tally::default();
    let mut seq = Vec::new();
    let t0 = mono_ns();
    let mut first_refusal = None;
    let mut deadlines = Vec::new();
    let mut deadlines_all = Vec::new();
    for r in reqs {
        let o = s.call(r);
        deadlines_all.push(o.tl.deadline_ms);
        if deadlines.len() < 10 {
            deadlines.push(o.tl.deadline_ms);
        }
        let c = Tally::code(&o);
        if c == "REFUSED" && first_refusal.is_none() {
            first_refusal = Some(ms_of(o.tl.t0 - t0));
        }
        t.add(c);
        seq.push(c);
    }
    let ms = ms_of(mono_ns() - t0);
    let (max_per_s, min_gap_ms) = starts_stats(&s.start_log);
    RunRes {
        timeouts: s.timeouts,
        deadlines_all,
        deadlines,
        seq,
        t,
        started: s.started,
        restarts: s.restarts,
        refused: s.refused,
        ms,
        kills: s.kills,
        max_per_s,
        min_gap_ms,
        first_refusal_ms: first_refusal,
    }
}

fn render_req(page: u32, bucket: u16) -> Req {
    Req::Render {
        page,
        bucket,
        png: true,
    }
}

struct Pol {
    label: String,
    policy: Policy,
    cap: u32,
    consec: u32,
    factor: u32,
    /// S4b: when policy D forgets a remembered failure
    expiry: Expiry,
    /// S4c: D2a / D2b parameters (see `DCfg`)
    raise: Option<(f64, u64)>,
    per_px: Option<f64>,
}

fn policies() -> Vec<Pol> {
    let p = |label: &str, policy, cap, consec, factor| Pol {
        label: label.into(),
        policy,
        cap,
        consec,
        factor,
        expiry: Expiry::Never,
        raise: None,
        per_px: None,
    };
    vec![
        p("A, cap 3", Policy::A, 3, 0, 1),
        p("A, cap 4", Policy::A, 4, 0, 1),
        p("A, cap 20", Policy::A, 20, 0, 1),
        p("B, consecutive cap 3", Policy::B, 0, 3, 1),
        p("C, consecutive cap 3, factor 2", Policy::C, 0, 3, 2),
        p("C, consecutive cap 3, factor 4", Policy::C, 0, 3, 4),
    ]
}

fn cfg_for(p: &Pol) -> SupCfg {
    SupCfg {
        watchdog: Duration::from_millis(1000),
        policy: p.policy,
        cap: if p.policy == Policy::A {
            p.cap
        } else {
            1_000_000
        },
        consec_cap: p.consec,
        retry_factor: p.factor,
        core_guard: true,
        d: DCfg {
            expiry: p.expiry,
            raise: p.raise,
            per_px: p.per_px,
            ..DCfg::default()
        },
        ..SupCfg::default()
    }
}

struct Scen<'a> {
    title: &'a str,
    doc: &'a str,
    reqs: Vec<Req>,
    /// changes to the supervisor config of the scenario
    tune: Box<dyn Fn(&mut SupCfg) + 'a>,
    label: &'a str,
}

fn scenario(w: &World, reps: usize, sc: &Scen<'_>, pols: &[Pol]) {
    println!("\n-- {} --", sc.title);
    for p in pols {
        let mut rr = Vec::new();
        for _ in 0..reps {
            let mut cfg = cfg_for(p);
            (sc.tune)(&mut cfg);
            rr.push(run_seq(w, sc.doc, cfg, &sc.reqs));
        }
        let r0 = &rr[0];
        let same = rr
            .iter()
            .all(|r| r.t == r0.t && r.started == r0.started && r.refused == r0.refused);
        let times: Vec<f64> = rr.iter().map(|r| r.ms).collect();
        println!("  [{}]", p.label);
        println!(
            "    answers: ok {} / FAIL {} / MEM {} / REFUSED {} / other {}; children started {}; restarts {}; children killed and reaped (crash or watchdog) {}; document refused at the end: {}",
            r0.t.ok,
            r0.t.failed,
            r0.t.memory,
            r0.t.refused,
            r0.t.other,
            r0.started,
            r0.restarts,
            r0.kills,
            r0.refused
        );
        println!(
            "    total time ms {} ; most children started in one second {} ; shortest gap between two starts {:.1} ms ; first refusal at {} ms ; counts equal in all {} runs: {}",
            stats(&times),
            r0.max_per_s,
            r0.min_gap_ms,
            r0.first_refusal_ms
                .map_or("-".to_string(), |x| format!("{x:.0}")),
            reps,
            if same { "yes" } else { "NO" }
        );
        println!("    in order: {}", rle(&r0.seq));
        println!(
            "    in the app's terms: {}",
            app_terms(&r0.t, r0.refused, sc.label)
        );
    }
}

// ------------------------------------------------------------------------------------------------
// Part A and B
// ------------------------------------------------------------------------------------------------

fn part_policy(w: &World, reps: usize) {
    println!("\n== S4a2 Part A and B: three restart policies, five scenarios ==");
    println!(
        "policies: A = cumulative cap of restarts per document, never reset (as built in S4a); B = memory of requests that failed on two children (answered at once with ChildFailed, no child, nothing consumed) + cap on consecutive failed requests, any complete answer resets it; C = B + the retry after a watchdog kill gets factor x the watchdog (not after a crash or a protocol violation)."
    );
    println!(
        "a request key is: kind, page, scale bucket, format (a search: the query text). A request counts once toward the consecutive cap when it ended ChildFailed (two failed attempts); an answer from memory counts for nothing."
    );
    println!(
        "legend of the sequences: ok = delivered; FAIL = ChildFailed after two children; MEM = ChildFailed from memory (no child); REFUSED = the document is refused (no child started); ERR = error answer of a healthy child."
    );
    println!("every child here runs with the core guard on. repetitions per cell: {reps}");
    let pols = policies();

    // 1. one poison page
    let mut reqs = Vec::new();
    for _ in 0..2 {
        for pg in 0..100 {
            reqs.push(render_req(pg, 100));
        }
    }
    scenario(
        w,
        reps,
        &Scen {
            title: "Scenario 1: one poison page (text-100; the render of page index 49 crashes the child (abort) in every child; the reader asks pages 0 to 99 at scale 1.0, twice in a row; watchdog 1000 ms)",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.fault = Some("renderpage@49:abort".into());
                c.persistent = true;
            }),
            label: "tiles",
        },
        &pols,
    );

    // 2. poison search
    let q = |s: &str| Req::Search { query: s.into() };
    let reqs = vec![
        render_req(0, 100),
        q("Page"),
        render_req(1, 100),
        q("Pag"),
        render_req(2, 100),
        q("ag"),
        render_req(3, 100),
        q("Page"),
        render_req(4, 100),
    ];
    scenario(
        w,
        reps,
        &Scen {
            title: "Scenario 2: poison search (text-100; a search crashes the child (abort) when it reaches page index 50, whatever the query; sequence: render, search \"Page\", render, search \"Pag\", render, search \"ag\", render, search \"Page\" again, render)",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.fault = Some("search@50:abort".into());
                c.persistent = true;
            }),
            label: "answers",
        },
        &pols,
    );

    // 3. all-poison
    let mut reqs = Vec::new();
    for pg in 0..100 {
        reqs.push(render_req(pg, 100));
    }
    scenario(
        w,
        reps,
        &Scen {
            title: "Scenario 3a: all-poison document (every request except Open and Close kills the child (abort); 100 different tile requests, pages 0 to 99)",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.fault = Some("any:abort".into());
                c.persistent = true;
            }),
            label: "tiles",
        },
        &pols,
    );
    let reqs: Vec<Req> = (0..30).map(|_| render_req(0, 100)).collect();
    scenario(
        w,
        reps,
        &Scen {
            title: "Scenario 3b: all-poison document, the same tile asked 30 times in a row",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.fault = Some("any:abort".into());
                c.persistent = true;
            }),
            label: "tiles",
        },
        &pols,
    );

    // 4. slow but healthy
    for (d, name) in [(50u64, "0.5x"), (150, "1.5x"), (300, "3x")] {
        let reqs: Vec<Req> = (0..20).map(|pg| render_req(pg, 100)).collect();
        scenario(
            w,
            reps,
            &Scen {
                title: &format!(
                    "Scenario 4: slow but healthy (text-100, watchdog 100 ms, the child delays every render answer by {d} ms = {name} of the watchdog; 20 tiles, pages 0 to 19 at scale 1.0)"
                ),
                doc: "text-100",
                reqs,
                tune: Box::new(move |c| {
                    c.watchdog = Duration::from_millis(100);
                    c.delay_render = Some(d);
                }),
                label: "tiles",
            },
            &pols,
        );
    }

    // 5. intermittent crash
    let reqs: Vec<Req> = (0..500).map(|i| render_req(i % 100, 100)).collect();
    for seed in [0x51A2_0001u64, 0x51A2_0002, 0x51A2_0003] {
        scenario(
            w,
            1.max(reps / 3),
            &Scen {
                title: &format!(
                    "Scenario 5: intermittent crash (text-100; each render crashes its child with probability 1/50, seeded; seed {seed:#x}, the child of generation g draws from seed xor (g+1) x 0x9E3779B97F4A7C15; 500 renders, pages i mod 100, scale 1.0)"
                ),
                doc: "text-100",
                reqs: reqs.clone(),
                tune: Box::new(move |c| {
                    c.flaky = Some((seed, 50));
                }),
                label: "tiles",
            },
            &pols,
        );
    }
}

// ------------------------------------------------------------------------------------------------
// Part C: the core guard
// ------------------------------------------------------------------------------------------------

fn core_line(hello: &str) -> String {
    hello
        .lines()
        .find_map(|l| l.strip_prefix("CORE\t"))
        .unwrap_or("(none: the child ran without the guard)")
        .to_string()
}

fn proc_access(pid: i32) -> String {
    let rd = |n: &str| match fs::read(format!("/proc/{pid}/{n}")) {
        Ok(b) => format!("{n}: readable ({} bytes)", b.len()),
        Err(e) => format!("{n}: {}", e.kind()),
    };
    let ls = match fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(d) => format!("fd: listable ({} entries)", d.count()),
        Err(e) => format!("fd: {}", e.kind()),
    };
    let owner = fs::metadata(format!("/proc/{pid}/status"))
        .map_or("?".to_string(), |m| format!("uid {}", m.uid()));
    format!(
        "{}; {}; {}; {}; {}; {}; {}; owner of status: {}",
        rd("stat"),
        rd("status"),
        rd("limits"),
        rd("cmdline"),
        rd("environ"),
        rd("maps"),
        ls,
        owner
    )
}

fn part_core(w: &World, reps: usize, on_only: bool) {
    println!("\n== S4a2 Part C: the child's core-dump switch ==");
    println!(
        "the switch (`--core-guard 1`): the first thing the child does, before PDFium is loaded: setrlimit(RLIMIT_CORE, 0) and prctl(PR_SET_DUMPABLE, 0); read back from the child's own /proc/self/limits, /proc/self/status and prctl(PR_GET_DUMPABLE) and sent in its hello. (/proc/self/status has no dumpable field; CoreDumping is the closest; the owner of /proc/self is the visible effect.) No system crash-dump store or journal is read."
    );
    // values read
    for guard in [true, false] {
        let cfg = SupCfg {
            core_guard: guard,
            ..SupCfg::default()
        };
        let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
        let o = s.call(&open_req());
        let pid = s.pid().unwrap_or(0);
        let lim = fs::read_to_string(format!("/proc/{pid}/limits"))
            .unwrap_or_default()
            .lines()
            .find(|l| l.starts_with("Max core file size"))
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        println!(
            "\nguard {}: open {}; the child's own report: {}\n  seen from the parent: /proc/{{pid}}/limits [{}]\n  the parent's access to the child's /proc entries (same user, no privilege): {}",
            if guard { "ON" } else { "off" },
            o.text(),
            core_line(&s.last_hello),
            lim,
            proc_access(pid)
        );
    }
    // crash detection, switch on against off; the off arm is the only series that lets children dump: 10 abort + 10 segv
    println!(
        "\ncrash detection, switch on against off (the fault `render:abort` / `render:segv` in the first child only; per run: open, then one tile request at scale 1.0; the retry child is healthy). The `off` arm lets children write core dumps: {} aborts + {} SIGSEGVs = {} crashes in all on this machine; the `on` arm {} + {}.",
        reps.max(10),
        reps.max(10),
        2 * reps.max(10),
        reps.max(10),
        reps.max(10)
    );
    let n = reps.max(10);
    type Times = (Vec<f64>, Vec<f64>);
    let mut res: BTreeMap<(&str, &str), Times> = BTreeMap::new();
    for _ in 0..n {
        for act in ["abort", "segv"] {
            for guard in [true, false] {
                if on_only && !guard {
                    continue; // a test of the driver itself that must not write dumps
                }
                let cfg = SupCfg {
                    core_guard: guard,
                    fault: Some(format!("render:{act}")),
                    persistent: false,
                    watchdog: Duration::from_millis(2000),
                    ..SupCfg::default()
                };
                let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg);
                let _ = s.call(&open_req());
                let o = s.call(&render_req(0, 100));
                let e = res
                    .entry((act, if guard { "on" } else { "off" }))
                    .or_default();
                if let (Some(d), Some(v)) = (o.tl.detected, o.tl.delivered) {
                    e.0.push(ms_of(d - o.tl.t0));
                    e.1.push(ms_of(v - o.tl.t0));
                }
            }
        }
    }
    for ((act, g), (det, del)) in &res {
        println!(
            "  {act} guard {g}: crash detected after (ms) {} ; tile delivered after the retry (ms) {}",
            stats(det),
            stats(del)
        );
    }
}

// ------------------------------------------------------------------------------------------------
// Part D: deadlines that follow the request
// ------------------------------------------------------------------------------------------------

struct Probe {
    kills: u32,
    tries: u32,
    times: Vec<f64>,
    render_ms: Vec<f64>,
    pixels: u64,
}

fn probe(
    w: &World,
    doc: &str,
    bucket: u16,
    watchdog_ms: u64,
    tries: u32,
    stop_at_kill: bool,
) -> Probe {
    let cfg = SupCfg {
        watchdog: Duration::from_millis(watchdog_ms),
        cap: 1_000_000,
        core_guard: true,
        ..SupCfg::default()
    };
    let mut s = Sup::new(w, &doc_path(w, doc), cfg);
    let o = s.call(&open_req());
    let pages = match &o.result {
        Ok(f) if f.kind == A_OK && f.payload.len() >= 12 => {
            u32::from_le_bytes([f.payload[8], f.payload[9], f.payload[10], f.payload[11]]).max(1)
        }
        _ => 1,
    };
    // one warm-up request (not counted): the child's first render loads fonts
    let _ = s.call(&render_req(0, bucket));
    let mut p = Probe {
        kills: 0,
        tries: 0,
        times: Vec::new(),
        render_ms: Vec::new(),
        pixels: 0,
    };
    for i in 0..tries {
        let pg = (i * 7) % pages;
        let o = s.call(&render_req(pg, bucket));
        p.tries += 1;
        if o.tl.how.contains("watchdog") {
            p.kills += 1;
            if stop_at_kill {
                break;
            }
        }
        if let Ok(f) = &o.result
            && f.kind == A_OK
            && f.payload.len() >= 24
        {
            p.times.push(ms_of(o.tl.finished - o.tl.t0));
            let b = &f.payload;
            p.render_ms.push(ms_of(u64::from_le_bytes(
                b[0..8].try_into().unwrap_or([0; 8]),
            )));
            let iw = u32::from_le_bytes(b[16..20].try_into().unwrap_or([0; 4])) as u64;
            let ih = u32::from_le_bytes(b[20..24].try_into().unwrap_or([0; 4])) as u64;
            p.pixels = iw * ih;
        }
    }
    p
}

fn part_deadline(w: &World) {
    println!(
        "\n== S4a2 Part D: the smallest watchdog that did not kill a healthy tile in 100 tries =="
    );
    println!(
        "per cell: (1) 100 tries with a watchdog of 60 s: the answer time as the supervisor sees it (request sent until the whole answer is decoded) and the child's own render time; (2) a bisection over whole milliseconds (resolution about 2 %) for the smallest watchdog with 0 kills in 100 tries (a probe stops at its first kill; the result is the smallest value the bisection found, not a proof of minimality: it assumes the kill count falls with the watchdog); (3) 100 tries each at 1.0x, 1.5x and 2x that value, kills counted. A kill = the first attempt ended by the watchdog. One warm-up tile before each series, not counted. PNG tiles; pages (i x 7) mod pages. The numbers of S3 (render time against pixel count) are not repeated."
    );
    for doc in ["text-100", "jpeg-rgb", "text-1000"] {
        for (bucket, scale) in [(20u16, "0.2"), (100, "1.0"), (500, "5.0")] {
            let base = probe(w, doc, bucket, 60_000, 100, false);
            let mut sorted = base.times.clone();
            sorted.sort_by(f64::total_cmp);
            let max = sorted.last().copied().unwrap_or(0.0);
            let med = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let rmax = base.render_ms.iter().copied().fold(0.0, f64::max);
            let mut lo = 0u64; // fails (a watchdog of 0 kills everything)
            let mut hi = (max * 2.0).ceil() as u64 + 10;
            // make sure hi passes
            let mut guard = 0;
            while probe(w, doc, bucket, hi, 100, true).kills > 0 && guard < 6 {
                lo = hi;
                hi *= 2;
                guard += 1;
            }
            while hi - lo > (hi / 50).max(1) {
                let mid = (lo + hi) / 2;
                if probe(w, doc, bucket, mid, 100, true).kills == 0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let found = hi;
            let mut cells = Vec::new();
            for (mul, label) in [(1.0f64, "1.0x"), (1.5, "1.5x"), (2.0, "2x")] {
                let wd = ((found as f64) * mul).round() as u64;
                let p = probe(w, doc, bucket, wd, 100, false);
                cells.push(format!(
                    "{label} = {wd} ms: {} kills in {}",
                    p.kills, p.tries
                ));
            }
            println!(
                "  {doc}, scale {scale}: picture {} px; answer time ms (no watchdog) median {med:.1}, largest {max:.1}; child's render time largest {rmax:.1} ms; smallest watchdog found with 0 kills in 100: {found} ms; then {}",
                base.pixels,
                cells.join("; ")
            );
        }
    }
}

// ------------------------------------------------------------------------------------------------

pub(super) fn extended(w: &World) -> World {
    let dd = w.base.join("docs");
    let mut docs = w.docs.clone();
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/jpeg-rgb.pdf");
    let dst = dd.join("jpeg-rgb.pdf");
    if fs::copy(&fx, &dst).is_ok() {
        docs.push(("jpeg-rgb".into(), dst));
    }
    // S4c: pages of two sizes: 30 small (306 x 396 pt), then 6 large (1224 x 1584 pt), made by the generator of the
    // other synthetic documents (`pdfium_docs`)
    let mut sizes = vec![(306u32, 396u32); 30];
    sizes.extend(vec![(1224u32, 1584u32); 6]);
    let mdst = dd.join("mixed-s4c.pdf");
    if fs::write(&mdst, crate::pdfium_docs::sized(&sizes)).is_ok() {
        docs.push(("mixed-s4c".into(), mdst));
    }
    World {
        base: w.base.clone(),
        outside: w.outside.clone(),
        lib: w.lib.clone(),
        exe: w.exe.clone(),
        tcp_a: w.tcp_a.try_clone().expect("listener"),
        tcp_b: w.tcp_b.try_clone().expect("listener"),
        docs,
        skipped: Vec::new(),
        calls: std::cell::RefCell::new(None),
        timeout_s: std::cell::Cell::new(120),
    }
}

pub fn run(w: &World, args: &[String]) {
    let quick = flag(args, "--quick");
    let reps: usize = opt(args, "--n")
        .and_then(|s| s.parse().ok())
        .unwrap_or(if quick { 2 } else { 3 });
    let w = &extended(w);
    if flag(args, "--s4c") {
        let only: Vec<String> = opt(args, "--only")
            .map(|s| s.split(',').map(str::to_string).collect())
            .unwrap_or_default();
        d2::run(w, reps, &only);
        if only.is_empty() || only.iter().any(|x| x == "pdeath") {
            crate::s4c::matrix();
        }
        return;
    }
    if flag(args, "--s4b-a") || flag(args, "--s4b") {
        d::run(w, reps);
        return;
    }
    println!("== RFC 051 spike S4a2 (Linux): restart policy, deadlines, core-dump switch ==");
    println!("expectations (written before the first run):");
    for e in EXPECTATIONS_S4A2 {
        println!("  {e}");
    }
    println!(
        "machine: {} ; load average {}",
        fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim(),
        loadavg()
    );
    let any = [
        "--s4a2-policy",
        "--s4a2-core",
        "--s4a2-core-on-only",
        "--s4a2-deadline",
    ]
    .iter()
    .any(|f| flag(args, f));
    let on = |f: &str| !any || flag(args, f);
    if on("--s4a2-policy") {
        part_policy(w, reps);
    }
    if on("--s4a2-core") || flag(args, "--s4a2-core-on-only") {
        part_core(w, reps, flag(args, "--s4a2-core-on-only"));
    }
    if on("--s4a2-deadline") {
        part_deadline(w);
    }
    let ch = my_children();
    println!(
        "\nat the end: children of the probe still present: {} (zombies {})",
        ch.len(),
        ch.iter().filter(|(_, s)| *s == 'Z').count()
    );
}

mod d;
mod d2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_of_equal_answers_are_written_once() {
        assert_eq!(rle(&["ok", "ok", "FAIL", "ok"]), "ok x2, FAIL, ok");
        assert_eq!(rle(&[]), "");
    }

    #[test]
    fn the_new_fault_points_parse() {
        let f = Fault::parse("renderpage@49:abort").expect("parses");
        assert!(f.point == Point::RenderPage && f.n == 49 && f.act == Act::Abort);
        let f = Fault::parse("any:hang").expect("parses");
        assert!(f.point == Point::Any && f.act == Act::Hang);
        assert!(Fault::parse("renderpage:nothing").is_none());
    }

    #[test]
    fn requests_are_the_same_only_with_the_same_page_scale_and_query() {
        assert_eq!(
            request_key(&render_req(3, 100)),
            request_key(&render_req(3, 100))
        );
        assert_ne!(
            request_key(&render_req(3, 100)),
            request_key(&render_req(4, 100))
        );
        assert_ne!(
            request_key(&render_req(3, 100)),
            request_key(&render_req(3, 500))
        );
        let q = |s: &str| Req::Search { query: s.into() };
        assert_ne!(request_key(&q("a")), request_key(&q("b")));
    }

    #[test]
    fn busiest_second_and_shortest_gap() {
        let ms = 1_000_000u64;
        let (n, gap) = starts_stats(&[0, 10 * ms, 30 * ms, 2_000 * ms]);
        assert_eq!(n, 3);
        assert!((gap - 10.0).abs() < 1e-9);
        assert_eq!(starts_stats(&[]).0, 0);
    }
}
