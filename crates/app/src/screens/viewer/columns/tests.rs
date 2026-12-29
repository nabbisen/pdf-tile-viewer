//! The memo graph of the layout (RFC 041 § 5.3): an unchanged column count rebuilds nothing.
//! The harness is a `VirtualDom` with the real hook `use_layout`; `LAYOUT_REBUILDS` counts how often the
//! layout was actually computed, an effect counts what the rest of the viewer would be told.

use std::cell::{Cell, RefCell};

use domain::document::{PageDescriptor, PageIndex};
use domain::layout::{PagesPerRowMode, TileLayout};

use super::*;

type Inputs = (
    Signal<f32>,
    Signal<f32>,
    Signal<PagesPerRowMode>,
    Signal<bool>,
);

thread_local! {
    static INPUTS: RefCell<Option<Inputs>> = const { RefCell::new(None) };
    static DOWNSTREAM: Cell<usize> = const { Cell::new(0) };
    static LAST_COLUMNS: Cell<usize> = const { Cell::new(0) };
    static PAGE_COUNT: Cell<usize> = const { Cell::new(1000) };
}

fn pages(n: usize) -> Vec<PageDescriptor> {
    (0..n)
        .map(|i| PageDescriptor {
            page_index: PageIndex(i),
            display_width_points: 612.0,
            display_height_points: 792.0,
        })
        .collect()
}

#[component]
fn Harness() -> Element {
    let width = use_signal(|| 1200.0f32);
    let scale = use_signal(|| 1.0f32);
    let mode = use_signal(|| PagesPerRowMode::Auto);
    let numbers = use_signal(|| false);
    let layout = use_layout(
        pages(PAGE_COUNT.with(Cell::get)),
        width,
        scale,
        mode,
        numbers,
    );
    // what the viewer does with a layout: the grid, the scheduler, the focus rule
    use_effect(move || {
        let l = layout.read();
        LAST_COLUMNS.with(|c| c.set(columns_of(&l)));
        DOWNSTREAM.with(|n| n.set(n.get() + 1));
    });
    INPUTS.with(|i| *i.borrow_mut() = Some((width, scale, mode, numbers)));
    rsx! { div { "{layout.read().rows.len()}" } }
}

struct Graph {
    dom: VirtualDom,
}

impl Graph {
    fn new() -> Self {
        Self::of(1000)
    }

    /// A harness for a document of `page_count` pages.
    fn of(page_count: usize) -> Self {
        PAGE_COUNT.with(|n| n.set(page_count));
        LAYOUT_REBUILDS.with(|n| n.set(0));
        DOWNSTREAM.with(|n| n.set(0));
        let mut dom = VirtualDom::new(Harness);
        let _ = dom.rebuild_to_vec();
        let mut graph = Self { dom };
        graph.flush();
        graph
    }

    fn flush(&mut self) {
        for _ in 0..3 {
            let _ = self.dom.render_immediate_to_vec();
        }
    }

    fn with_inputs(&mut self, f: impl FnOnce(Inputs)) {
        let inputs = INPUTS.with(|i| i.borrow().expect("the harness rendered"));
        self.dom.in_runtime(|| f(inputs));
        self.flush();
    }

    fn width(&mut self, w: f32) {
        self.with_inputs(|(width, ..)| {
            let mut width = width;
            width.set(w);
        });
    }
    fn scale(&mut self, s: f32) {
        self.with_inputs(|(_, scale, ..)| {
            let mut scale = scale;
            scale.set(s);
        });
    }
    fn mode(&mut self, m: PagesPerRowMode) {
        self.with_inputs(|(_, _, mode, _)| {
            let mut mode = mode;
            mode.set(m);
        });
    }

    fn rebuilds(&self) -> usize {
        LAYOUT_REBUILDS.with(Cell::get)
    }
    fn downstream(&self) -> usize {
        DOWNSTREAM.with(Cell::get)
    }
    fn columns(&self) -> usize {
        LAST_COLUMNS.with(Cell::get)
    }
}

#[test]
fn the_first_layout_is_built_once() {
    let g = Graph::new();
    assert_eq!(g.rebuilds(), 1);
    assert_eq!(g.downstream(), 1);
    assert_eq!(
        g.columns(),
        1,
        "1200 px wide, 612 pt pages at scale 1.0: one column"
    );
}

#[test]
fn a_width_change_that_leaves_the_column_count_rebuilds_nothing() {
    let mut g = Graph::new();
    let (rebuilds, downstream) = (g.rebuilds(), g.downstream());
    for w in [1201.0, 1230.0, 1267.0, 1100.0, 800.0, 400.0, 1250.0] {
        g.width(w);
        assert_eq!(g.columns(), 1, "width {w}");
    }
    assert_eq!(g.rebuilds(), rebuilds, "no layout was computed");
    assert_eq!(g.downstream(), downstream, "nothing downstream was told");
}

#[test]
fn a_width_change_that_crosses_a_threshold_rebuilds_once() {
    let mut g = Graph::new();
    let (rebuilds, downstream) = (g.rebuilds(), g.downstream());
    g.width(1268.0); // the measured threshold: 1 -> 2 columns at scale 1.0
    assert_eq!(g.columns(), 2);
    assert_eq!(
        (g.rebuilds(), g.downstream()),
        (rebuilds + 1, downstream + 1)
    );
    g.width(1300.0); // still 2
    g.width(1400.0);
    assert_eq!(
        (g.rebuilds(), g.downstream()),
        (rebuilds + 1, downstream + 1)
    );
    g.width(1267.0); // and back
    assert_eq!(g.columns(), 1);
    assert_eq!(
        (g.rebuilds(), g.downstream()),
        (rebuilds + 2, downstream + 2)
    );
}

#[test]
fn a_sweep_across_one_threshold_changes_the_layout_exactly_once_per_crossing() {
    let mut g = Graph::new();
    let before = g.rebuilds();
    for w in 1250..=1290 {
        g.width(w as f32); // up, in 1 px steps
    }
    assert_eq!(g.rebuilds(), before + 1, "up: one change");
    for w in (1250..=1290).rev() {
        g.width(w as f32); // and down
    }
    assert_eq!(g.rebuilds(), before + 2, "down: one more change");
    assert_eq!(g.columns(), 1);
}

#[test]
fn fixed_mode_does_not_follow_the_width_at_all() {
    let mut g = Graph::new();
    g.mode(PagesPerRowMode::Fixed(3));
    assert_eq!(g.columns(), 3);
    let (rebuilds, downstream) = (g.rebuilds(), g.downstream());
    for w in [300.0, 1268.0, 2000.0, 4000.0, 900.0] {
        g.width(w);
    }
    assert_eq!(g.columns(), 3);
    assert_eq!((g.rebuilds(), g.downstream()), (rebuilds, downstream));
}

#[test]
fn a_scale_change_still_rebuilds_the_layout() {
    let mut g = Graph::new();
    let before = g.rebuilds();
    g.scale(0.4); // 1152 px wide at the start width: more columns fit
    assert_eq!(g.rebuilds(), before + 1);
    assert_eq!(g.columns(), 4);
}

#[test]
fn auto_shows_what_the_rule_gives_for_the_settled_width() {
    let mut g = Graph::new();
    g.scale(0.4);
    for (w, want) in [
        (1200.0, 4),
        (900.0, 3),
        (700.0, 2),
        (400.0, 1),
        (3000.0, 11),
    ] {
        g.width(w);
        assert_eq!(g.columns(), want, "width {w}");
    }
}

// ── what the viewer does with a re-flow ─────────────────────────────────────────────────────────

fn layout_of(pages: usize, columns: u16) -> TileLayout {
    compute_layout(
        &TileLayoutInput {
            pages: self::pages(pages),
            viewport_width_px: 1200.0,
            scale: ViewerScale(1.0),
            mode: PagesPerRowMode::Fixed(columns),
            gap_px: TILE_GAP_PX,
            padding_px: TILE_PADDING_PX,
            label_height_px: 0.0,
        },
        LayoutGeneration(0),
    )
}

fn shown(columns: u16, scale: f32, mode: PagesPerRowMode) -> Previous {
    Previous {
        layout: layout_of(100, columns),
        scale,
        mode,
    }
}

#[test]
fn a_reflow_by_the_page_area_is_anchored() {
    let before = shown(1, 1.0, PagesPerRowMode::Auto);
    let now = shown(4, 1.0, PagesPerRowMode::Auto);
    let y = before.layout.rows[40].y_px + 30.0;
    let target =
        reflow_scroll(&before, &now, y).expect("the count changed at the same scale and mode");
    let row = &now.layout.rows[domain::grid_focus::first_visible_row(&now.layout.rows, target)];
    assert!(
        row.tile_indices.contains(&PageIndex(40)),
        "page 40 is still first in view's row"
    );
}

#[test]
fn every_other_change_keeps_the_behaviour_it_has() {
    let a = shown(1, 1.0, PagesPerRowMode::Auto);
    // the same count: nothing to anchor
    assert_eq!(
        reflow_scroll(&a, &shown(1, 1.0, PagesPerRowMode::Auto), 500.0),
        None
    );
    // a scale change (even one that changes the count)
    assert_eq!(
        reflow_scroll(&a, &shown(4, 0.4, PagesPerRowMode::Auto), 500.0),
        None
    );
    // a change of the mode: the person asked for it
    assert_eq!(
        reflow_scroll(&a, &shown(3, 1.0, PagesPerRowMode::Fixed(3)), 500.0),
        None
    );
    assert_eq!(
        reflow_scroll(
            &shown(2, 1.0, PagesPerRowMode::Fixed(2)),
            &shown(3, 1.0, PagesPerRowMode::Fixed(3)),
            500.0
        ),
        None
    );
}

#[test]
fn the_columns_are_the_rules_count_but_never_more_than_the_pages() {
    assert_eq!(shown_columns(4, 1000), 4);
    assert_eq!(shown_columns(4, 3), 3);
    assert_eq!(shown_columns(4, 1), 1);
    assert_eq!(shown_columns(1, 3), 1);
    assert_eq!(shown_columns(3, 3), 3);
    assert_eq!(shown_columns(5, 0), 1, "no pages: still one column");
}

#[test]
fn a_one_page_document_is_never_rebuilt_by_a_width_change() {
    let mut g = Graph::of(1);
    let (rebuilds, downstream) = (g.rebuilds(), g.downstream());
    for w in 1250..=1290 {
        g.width(w as f32); // up across the 1 -> 2 threshold (1268), in 1 px steps
    }
    for w in (1250..=1290).rev() {
        g.width(w as f32); // and down
    }
    for w in [400.0, 3000.0, 1316.0, 800.0] {
        g.width(w);
    }
    assert_eq!(g.columns(), 1);
    assert_eq!(g.rebuilds(), rebuilds, "no layout was computed");
    assert_eq!(g.downstream(), downstream, "nothing downstream was told");
}

#[test]
fn a_three_page_document_is_capped_at_three_columns() {
    // 612 pt pages at scale 0.4: a tile is about 245 px, so the rule gives 1, 2, 3 ... 11 columns over this range
    let mut g = Graph::of(3);
    g.scale(0.4);
    g.width(400.0); // the narrowest end first, so that the sweep starts from what it measures
    let before = g.rebuilds();
    let mut seen = Vec::new();
    for w in (400..=6000).step_by(4) {
        g.width(w as f32);
        seen.push(g.columns());
    }
    assert_eq!(*seen.iter().max().unwrap(), 3, "never more than the pages");
    assert!(seen.windows(2).all(|p| p[1] >= p[0]), "monotonic");
    let changes = seen.windows(2).filter(|p| p[0] != p[1]).count();
    assert_eq!(
        g.rebuilds() - before,
        changes,
        "one rebuild per change of what is shown (1 -> 2, 2 -> 3), none beyond the third column"
    );
    assert!(changes <= 2, "at most two crossings: {changes}");
}
