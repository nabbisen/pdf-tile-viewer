//! RFC 051 spike S4b, Part A (Linux): failure classes and a learned deadline (policy D), on the S4a2 scenarios and two
//! more (a delay that drifts, a transient failure). Handoff `rfcs/handoffs/release-2.2.0/051-spike-s4b-supervisor-
//! windows-macos.md`. Measure only: every parameter below is a test value, none is a recommendation.
//!
//! ```text
//! sandbox_probe --pdfium-probe --world BASE --s4b-a [--quick] [--n N]
//! ```

use super::*;

/// Expectations of S4b Part A, written before the first run; the words never change.
pub const EXPECTATIONS_S4B_A: &[&str] = &[
    "X1 a crash or a protocol violation is the same failure class in B and D, so scenarios 1, 2, 3a, 3b and 5 give D the same answers as B (poison page: 198 of 200 tiles, one FAIL, one MEM, 3 children; poison search: 5 ok, 3 FAIL, 1 MEM, 7 children; all-poison: 3 FAIL then REFUSED, 6 children; the same tile 30 times: 1 FAIL, 29 MEM, 2 children; intermittent crash: 500 of 500 delivered, never refused), with 0 timeouts in every one of them (a crash is seen by the end of the channel, long before the learned deadline).",
    "X2 slow but healthy, D at 0.5x of its initial deadline (delay 50 ms; D's initial deadline for the scale-1.0 tile is floor 20 ms + 165 ns x 484 704 pixels = about 100 ms): 20 of 20 delivered, 0 timeouts. At 1.5x (delay 150 ms): the first tile's first attempt times out (100 ms), the retry (200 ms) delivers it; every later tile has a learned deadline of k=3 x 155 ms = about 465 ms: 20 of 20 delivered, exactly 1 timeout (1 healthy child killed), 2 children started, never refused. At 3x (delay 300 ms): the first deadline (100) and the doubled one (200) both fail, for every tile, because nothing is ever learned from a failure: 5 FAIL then the timeout cap (5 in a row) refuses the document (REFUSED x15); 10 timeouts, 10 children started; the doubling is not enough at 3x.",
    "X3 drift (the child's render delay grows with the page index: 50 ms + 10 ms x page, 30 tiles; A, B and C have a fixed watchdog of 100 ms): D delivers all 30 tiles with at most 2 timeouts (it learns as the delay grows: each tile is at most 1.2 x the one before and k is 3); A, B and C fail from page 5 (delay 100 ms) on and the document ends refused (B, C: after 3 failed tiles; A cap 4: after 2).",
    "X4 transient failure (the first two children crash on one tile, the third never does): A fails the tile once (1 failed ask) and delivers it at the next ask; B and D without expiry answer every later ask of that tile from memory, so 31 of 31 asks fail; D with expiry after 0.2 s recovers the tile after about 0.2 s of wall time (about 10 to 15 of the 31 asks fail); D with expiry after 10 answered requests recovers after about 10 asks.",
    "X5 learned deadline over time in scenario 4 at 1.5x: tile 1: 100 ms (initial); tile 2 onward: about 465 ms (3 x the 155 ms the first answer took), then constant, because the largest of the last 20 stays the first answer until it is replaced by shorter ones (they are all about 155 ms, so the value stays near 465 ms).",
    "X6 kills of healthy work (scenario 4 and drift, child never faulty): A cap 4: 5 at 1.5x and 5 at 3x; B 6 and 6; C factor 2: 20 at 1.5x (every tile killed once) and 6 at 3x; D: 1 at 1.5x, 10 at 3x, at most 2 in the drift; so D reduces the kills of healthy work only where its learning has an answer to learn from.",
];

fn pols() -> Vec<Pol> {
    let mk = |label: &str, policy, cap, consec, factor, expiry| Pol {
        label: label.into(),
        policy,
        cap,
        consec,
        factor,
        expiry,
        raise: None,
        per_px: None,
    };
    vec![
        mk("A, cap 4", Policy::A, 4, 0, 1, Expiry::Never),
        mk("B, consecutive cap 3", Policy::B, 0, 3, 1, Expiry::Never),
        mk(
            "C, consecutive cap 3, factor 2",
            Policy::C,
            0,
            3,
            2,
            Expiry::Never,
        ),
        mk(
            "D (no expiry; floor 20 ms, k 3, last 20, 165 ns/px, retry x2 up to 2000 ms, timeout cap 5, crash cap 3)",
            Policy::D,
            0,
            3,
            1,
            Expiry::Never,
        ),
        mk(
            "D + expiry after 0.2 s",
            Policy::D,
            0,
            3,
            1,
            Expiry::Secs(0.2),
        ),
        mk(
            "D + expiry after 10 answered requests",
            Policy::D,
            0,
            3,
            1,
            Expiry::Answers(10),
        ),
    ]
}

pub(super) fn scenario_d(w: &World, reps: usize, sc: &Scen<'_>, ps: &[Pol]) {
    println!("\n-- {} --", sc.title);
    for p in ps {
        let mut rr = Vec::new();
        for _ in 0..reps {
            let mut cfg = cfg_for(p);
            (sc.tune)(&mut cfg);
            rr.push(run_seq(w, sc.doc, cfg, &sc.reqs));
        }
        let r0 = &rr[0];
        let same = rr.iter().all(|r| {
            r.t == r0.t
                && r.started == r0.started
                && r.refused == r0.refused
                && r.timeouts == r0.timeouts
        });
        let times: Vec<f64> = rr.iter().map(|r| r.ms).collect();
        println!("  [{}]", p.label);
        println!(
            "    answers: ok {} / FAIL {} / MEM {} / REFUSED {} / other {}; children started {}; restarts {}; children killed and reaped {}; watchdog kills (timeouts) {}; document refused at the end: {}",
            r0.t.ok,
            r0.t.failed,
            r0.t.memory,
            r0.t.refused,
            r0.t.other,
            r0.started,
            r0.restarts,
            r0.kills,
            r0.timeouts,
            r0.refused
        );
        println!(
            "    total time ms {} ; counts equal in all {} runs: {}",
            stats(&times),
            reps,
            if same { "yes" } else { "NO" }
        );
        println!(
            "    deadline of the first attempt, requests 1 to {} (ms): {}",
            r0.deadlines.len(),
            r0.deadlines
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        );
        if let Some((a, b)) = super::d2::window() {
            println!(
                "    deadline of the first attempt, requests {} to {} (ms): {}",
                a + 1,
                b.min(r0.deadlines_all.len()),
                r0.deadlines_all
                    .iter()
                    .skip(a)
                    .take(b.saturating_sub(a))
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        println!("    in order: {}", rle(&r0.seq));
        println!(
            "    in the app's terms: {}",
            app_terms(&r0.t, r0.refused, sc.label)
        );
    }
}

pub fn run(w: &World, reps: usize) {
    println!("== RFC 051 spike S4b Part A (Linux): failure classes and a learned deadline ==");
    println!("expectations (written before the first run):");
    for e in EXPECTATIONS_S4B_A {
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
        "policies: A, B, C as in S4a2; D = B's memory and consecutive cap for crashes and protocol violations only; a timeout is never remembered and is counted apart (cap 5 in a row, reset by any answer); the deadline of a request class (kind and scale bucket; open; search each their own) = max(floor, k x the largest of the last N successful answer times of the class); before any answer: floor + c x pixels (renders; page size from the open answer) or {} ms (the others; open: the open deadline, 1000 ms); after a timeout the retry gets twice the first deadline, up to a maximum; a success updates the history. Parameters used: floor 20 ms, k 3, N 20, c 165 ns per pixel, retry maximum 2000 ms, timeout cap 5, crash cap 3. The memory of D variants: never expires; forgets after 0.2 s of wall time; forgets after 10 requests answered by a child since it was filled.",
        DCfg::default().initial_other_ms
    );
    println!("every child runs with the core guard on; repetitions per cell: {reps}");
    {
        let mut s = Sup::new(w, &doc_path(w, "text-100"), cfg_for(&pols()[3]));
        let _ = s.call(&open_req());
        println!(
            "D's initial deadline for the scale-1.0 tile of text-100: {:.1} ms",
            s.learned_deadline(&render_req(0, 100)).as_secs_f64() * 1e3
        );
    }
    let ps = pols();
    // 1 to 3: as S4a2
    let mut reqs = Vec::new();
    for _ in 0..2 {
        for pg in 0..100 {
            reqs.push(render_req(pg, 100));
        }
    }
    scenario_d(
        w,
        reps,
        &Scen {
            title: "Scenario 1: one poison page (text-100, page index 49 crashes the child every time; pages 0 to 99 twice; watchdog 1000 ms for A, B, C)",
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
    scenario_d(
        w,
        reps,
        &Scen {
            title: "Scenario 2: poison search (text-100; a search crashes the child at page index 50; render, search \"Page\", render, search \"Pag\", render, search \"ag\", render, search \"Page\", render)",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.fault = Some("search@50:abort".into());
                c.persistent = true;
            }),
            label: "answers",
        },
        &ps,
    );
    let reqs: Vec<Req> = (0..100).map(|pg| render_req(pg, 100)).collect();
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
    let reqs: Vec<Req> = (0..30).map(|_| render_req(0, 100)).collect();
    scenario_d(
        w,
        reps,
        &Scen {
            title: "Scenario 3b: all-poison document, the same tile 30 times",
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
    // 4: slow but healthy
    for (dly, name) in [(50u64, "0.5x"), (150, "1.5x"), (300, "3x")] {
        let reqs: Vec<Req> = (0..20).map(|pg| render_req(pg, 100)).collect();
        scenario_d(
            w,
            reps,
            &Scen {
                title: &format!(
                    "Scenario 4: slow but healthy (text-100; the child delays every render answer by {dly} ms = {name} of the initial deadline of about 100 ms; A, B, C have a fixed watchdog of 100 ms; 20 tiles)"
                ),
                doc: "text-100",
                reqs,
                tune: Box::new(move |c| {
                    c.watchdog = Duration::from_millis(100);
                    c.delay_render = Some(dly);
                }),
                label: "tiles",
            },
            &ps,
        );
    }
    // 4b: drift
    let reqs: Vec<Req> = (0..30).map(|pg| render_req(pg, 100)).collect();
    scenario_d(
        w,
        reps,
        &Scen {
            title: "Scenario 4 drift: the child's render delay grows with the page index: 50 ms + 10 ms x page (20 % of 50 ms per tile, 30 tiles, pages 0 to 29); A, B, C: fixed watchdog 100 ms",
            doc: "text-100",
            reqs,
            tune: Box::new(|c| {
                c.watchdog = Duration::from_millis(100);
                c.delay_ramp = Some((50, 10));
            }),
            label: "tiles",
        },
        &ps,
    );
    // 5: intermittent crash
    let reqs: Vec<Req> = (0..500).map(|i| render_req(i % 100, 100)).collect();
    for seed in [0x51A2_0001u64, 0x51A2_0002, 0x51A2_0003] {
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
    println!(
        "\n-- Scenario 6: a transient failure (text-100; the first two children crash when they render page index 10; every later child renders it; the reader asks tile 10, then 31 times: another tile (pages 20 to 29 in turn), tile 10) --"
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
        // the asks of tile 10 are the entries at even positions (0, 2, 4, ...)
        let asks: Vec<&'static str> = r.seq.iter().copied().step_by(2).collect();
        let failed_before_first_ok = asks.iter().take_while(|c| **c != "ok").count();
        let failed_all = asks.iter().filter(|c| **c != "ok").count();
        println!("  [{}]", p.label);
        println!(
            "    asks of the tile: {}; failed before the first success: {}; failed in all: {}; children started {}; document refused at the end: {}; total time ms {:.0}",
            asks.len(),
            failed_before_first_ok,
            failed_all,
            r.started,
            r.refused,
            r.ms
        );
        println!(
            "    answers to the asks of the tile, in order: {}",
            rle(&asks)
        );
        println!(
            "    in the app's terms: the tile shows \"could not be displayed\" for {failed_all} of {} asks{}",
            asks.len(),
            if r.refused {
                "; the document ends refused"
            } else {
                ""
            }
        );
    }
    let ch = my_children();
    println!(
        "\nat the end: children of the probe still present: {} (zombies {})",
        ch.len(),
        ch.iter().filter(|(_, s)| *s == 'Z').count()
    );
}
