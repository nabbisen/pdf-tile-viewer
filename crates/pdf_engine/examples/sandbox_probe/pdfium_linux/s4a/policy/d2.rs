//! RFC 051 spike S4c, item 3 (Linux, CI): policy D2 = policy D plus two switchable additions, on the scenarios of S4b
//! and one more (a document of pages of two sizes, a delay proportional to the picture's pixels). Handoff
//! `rfcs/handoffs/release-2.2.0/051-spike-s4c-open-items.md`. Measure only: every parameter is a test value.
//!
//! * **D2a** (learn from a timeout): after a request ended in a timeout, the learned deadline of its class is raised
//!   to `r` x the deadline that timed out (at most a maximum), so that the *next* request of the class gets the
//!   longer deadline; the retry rule (once, twice the deadline) is unchanged; a success of the class removes the raise
//!   (the deadline is then the one of the history again).
//! * **D2b** (learn per pixel): the history keeps `(answer time - F) / pixels` of renders; the deadline of a render
//!   is `max(floor, k x (F + the largest rate of the last N x the request's own pixels))`.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4c [--quick] [--n N]       (Linux: runs on CI only)
//! ```

use super::d::scenario_d;
use super::*;
use std::sync::Mutex;

static WINDOW: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// The window of requests (0-based, end exclusive) whose first-attempt deadlines `scenario_d` prints as well.
pub(super) fn window() -> Option<(usize, usize)> {
    WINDOW.lock().ok().and_then(|w| *w)
}

/// Expectations of S4c item 3, written before the first run; the words never change.
pub const EXPECTATIONS_S4C_D2: &[&str] = &[
    "E6 learning from a timeout, scenario 4 at 3x (delay 300 ms; D's first deadline 100 ms, retry 200 ms): D2a with r = 2 raises the deadline to 200 after the first timeout and to 400 after the retry's; request 1 fails (both attempts time out: 2 timeouts), request 2 gets 400 ms, the answer takes about 320 ms: delivered; from then on the history gives about 3 x 320. So 19 of 20 delivered, 1 FAIL, 2 timeouts, 3 children started, never refused. With r = 3 the same counts (the raise to 300, then 600). At 6x (delay 600 ms): D as at 3x (5 FAIL, then REFUSED, 10 timeouts); D2a r = 2: request 1 fails, request 2: 400 ms times out (raise to 800), the retry gets 800 ms and delivers (the answer takes about 620 ms): 19 of 20 delivered, 1 FAIL, 3 timeouts, 4 children; D2a r = 3: request 1 fails (raise to 300, then 600); request 2 has 600 ms and the answer takes about 620: times out (raise to 1800), the retry gets 1200: delivers: 19 of 20, 1 FAIL, 4 timeouts, 5 children. At 0.5x and 1.5x D2a gives the same counts as D (at 1.5x one timeout: the first deadline's retry delivers; the raise is removed by the success).",
    "E7 learning per pixel: on documents whose tiles all have one size (every scenario of S4b) D2b gives the same counts as D (3 x the largest answer time, the fixed part cancels). On the mixed-size document (30 pages of 306 x 396 pt, then 6 of 1224 x 1584 pt, the child delaying a render by 103 ns per pixel of the picture: about 12 ms for a small tile and about 200 ms for a large one, plus the rendering time of about 8 and about 70 ms) D, whose deadline after 30 small tiles is about 3 x 20 = 60 ms, times out on the first large tile twice (60, 120 ms): FAIL; and on the next ones until the timeout cap (5 in a row) refuses the document: 30 small delivered, 5 large FAIL, the rest REFUSED. D2b reads 3 x (10 ms + the largest rate x 1.94 million pixels), several hundred ms, and delivers every large tile with 0 timeouts. D2a alone recovers after 1 to 2 failed large tiles (the raise doubles each time) and then delivers.",
    "E8 the crash scenarios (1, 3a, 5, 6): the D2 variants give the same counts as D (a crash is not a timeout: no raise; one size of tile: no change of the per-pixel history), with 0 timeouts.",
];

fn pols() -> Vec<Pol> {
    let mk = |label: &str, raise: Option<(f64, u64)>, per_px: Option<f64>| Pol {
        label: label.into(),
        policy: Policy::D,
        cap: 0,
        consec: 3,
        factor: 1,
        expiry: Expiry::Never,
        raise,
        per_px,
    };
    vec![
        mk("D (S4b; no raise, per class)", None, None),
        mk("D2a, r = 2, raise at most 5000 ms", Some((2.0, 5000)), None),
        mk("D2a, r = 3, raise at most 5000 ms", Some((3.0, 5000)), None),
        mk("D2b, fixed part F = 10 ms", None, Some(10.0)),
        mk(
            "D2ab, r = 2, raise at most 5000 ms, F = 10 ms",
            Some((2.0, 5000)),
            Some(10.0),
        ),
    ]
}

pub fn run(w: &World, reps: usize, only: &[String]) {
    let want = |n: &str| only.is_empty() || only.iter().any(|x| x == n);
    println!("== RFC 051 spike S4c item 3 (Linux): policy D2 ==");
    println!("expectations (written before the first run):");
    for e in EXPECTATIONS_S4C_D2 {
        println!("  {e}");
    }
    println!(
        "machine: {} ; load average {}",
        fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim(),
        loadavg()
    );
    println!(
        "variants: D as in S4b (floor 20 ms, k 3, last 20, 165 ns per pixel initial, retry x2 up to 2000 ms, timeout cap 5, crash cap 3); D2a: after a timeout the class's deadline is raised to r x the deadline that timed out (r = 2 or 3; at most 5000 ms) until a request of the class succeeds; D2b: history of (answer time - 10 ms) / pixels, deadline = max(20 ms, 3 x (10 ms + the largest rate of the last 20 x the request's pixels)); D2ab: both. Every one of these values is a test value. Every child runs with the core guard on; repetitions per cell: {reps}"
    );
    let ps = pols();
    // 1 and 3a (crash scenarios)
    let mut reqs = Vec::new();
    for _ in 0..2 {
        for pg in 0..100 {
            reqs.push(render_req(pg, 100));
        }
    }
    if want("1") {
        scenario_d(
            w,
            reps,
            &Scen {
                title: "Scenario 1: one poison page (text-100, page index 49 crashes the child every time; pages 0 to 99 twice)",
                doc: "text-100",
                reqs,
                tune: Box::new(|c| {
                    c.fault = Some("renderpage@49:abort".into());
                    c.persistent = true;
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    let reqs: Vec<Req> = (0..100).map(|pg| render_req(pg, 100)).collect();
    if want("3a") {
        scenario_d(
            w,
            reps,
            &Scen {
                title: "Scenario 3a: all-poison document (every request except Open and Close kills the child; 100 different tiles)",
                doc: "text-100",
                reqs,
                tune: Box::new(|c| {
                    c.fault = Some("any:abort".into());
                    c.persistent = true;
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    // 4: slow but healthy, 0.5x .. 6x of the first deadline (about 100 ms)
    for (dly, name) in if want("4") {
        vec![(50u64, "0.5x"), (150, "1.5x"), (300, "3x"), (600, "6x")]
    } else {
        vec![]
    } {
        let reqs: Vec<Req> = (0..20).map(|pg| render_req(pg, 100)).collect();
        scenario_d(
            w,
            reps,
            &Scen {
                title: &format!(
                    "Scenario 4: slow but healthy (text-100; the child delays every render answer by {dly} ms = {name} of the first deadline of about 100 ms; 20 tiles)"
                ),
                doc: "text-100",
                reqs,
                tune: Box::new(move |c| {
                    c.delay_render = Some(dly);
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    let reqs: Vec<Req> = (0..30).map(|pg| render_req(pg, 100)).collect();
    if want("drift") {
        scenario_d(
            w,
            reps,
            &Scen {
                title: "Scenario 4 drift: the child's render delay grows with the page index: 50 ms + 10 ms x page (30 tiles)",
                doc: "text-100",
                reqs,
                tune: Box::new(|c| {
                    c.delay_ramp = Some((50, 10));
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    // 5: intermittent crash
    let reqs: Vec<Req> = (0..500).map(|i| render_req(i % 100, 100)).collect();
    for seed in if want("5") {
        vec![0x51A2_0001u64, 0x51A2_0002, 0x51A2_0003]
    } else {
        vec![]
    } {
        scenario_d(
            w,
            1,
            &Scen {
                title: &format!(
                    "Scenario 5: intermittent crash, 1 render in 50 (seed {seed:#x}; 500 renders; text-100, scale 1.0)"
                ),
                doc: "text-100",
                reqs: reqs.clone(),
                tune: Box::new(move |c| {
                    c.flaky = Some((seed, 50));
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    // 6: transient failure
    if want("6") {
        println!(
            "\n-- Scenario 6: a transient failure (text-100; the first two children crash when they render page index 10; every later child renders it; tile 10, then 31 times: another tile, tile 10) --"
        );
        let mut reqs = vec![render_req(10, 100)];
        for i in 0..31u32 {
            reqs.push(render_req(20 + i % 10, 100));
            reqs.push(render_req(10, 100));
        }
        for p in &ps {
            let mut cfg = cfg_for(p);
            cfg.fault = Some("renderpage@10:abort".into());
            cfg.fault_gens = Some(2);
            let r = run_seq(w, "text-100", cfg, &reqs);
            let asks: Vec<&'static str> = r.seq.iter().copied().step_by(2).collect();
            let failed_all = asks.iter().filter(|c| **c != "ok").count();
            println!("  [{}]", p.label);
            println!(
                "    asks of the tile: {}; failed in all: {}; children started {}; document refused at the end: {}; answers in order: {}",
                asks.len(),
                failed_all,
                r.started,
                r.refused,
                rle(&asks)
            );
        }
    }
    // mixed sizes, delay proportional to the picture's pixels
    let mut reqs: Vec<Req> = (0..36).map(|pg| render_req(pg, 100)).collect();
    reqs.extend((30..36).map(|pg| render_req(pg, 100)));
    if let Ok(mut g) = WINDOW.lock() {
        *g = Some((26, 42));
    }
    if want("mixed") {
        scenario_d(
            w,
            reps,
            &Scen {
                title: "Scenario mixed sizes: the document `mixed-s4c` (pages 1-30: 306 x 396 pt; pages 31-36: 1224 x 1584 pt; made by the generator of the other synthetic documents); the child delays a render by 103 ns per pixel of the picture (about 12 ms for a small tile, about 200 ms for a large one); tiles 1 to 36, then the 6 large ones again (42 requests)",
                doc: "mixed-s4c",
                reqs,
                tune: Box::new(|c| {
                    c.delay_px = Some(103.0);
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    if let Ok(mut g) = WINDOW.lock() {
        *g = None;
    }
    let ch = my_children();
    println!(
        "\nat the end: children of the probe still present: {} (zombies {})",
        ch.len(),
        ch.iter().filter(|(_, s)| *s == 'Z').count()
    );
}
