use super::*;
use ScrollStep::*;

const VIEW: ScrollSize = ScrollSize {
    width: 1000.0,
    height: 800.0,
};

fn at(x: f32, y: f32) -> ScrollPoint {
    ScrollPoint { x, y }
}

fn content(width: f32, height: f32) -> ScrollSize {
    ScrollSize { width, height }
}

/// A tall grid that is exactly as wide as the window (the usual case).
fn tall() -> ScrollSize {
    content(1000.0, 10_000.0)
}

fn go(step: ScrollStep, from: ScrollPoint) -> ScrollPoint {
    scroll_target(step, from, VIEW, tall())
}

#[test]
fn the_constants_are_the_ones_of_the_rfc() {
    assert_eq!(LINE_STEP_PX, 80.0);
    assert_eq!(PAGE_OVERLAP, 0.10);
}

#[test]
fn a_page_is_one_viewport_minus_the_overlap() {
    // 800 px viewport, 10 % overlap: 720 px.
    assert_eq!(go(PageDown, at(0.0, 1000.0)), at(0.0, 1720.0));
    assert_eq!(go(PageUp, at(0.0, 1000.0)), at(0.0, 280.0));
}

#[test]
fn a_page_keeps_the_overlap_visible() {
    // The last 80 px shown before the key are the first 80 px shown after it.
    let before = 1000.0;
    let after = go(PageDown, at(0.0, before)).y;
    assert_eq!(before + VIEW.height - after, VIEW.height * PAGE_OVERLAP);
}

#[test]
fn a_line_is_a_fixed_step() {
    assert_eq!(go(LineDown, at(0.0, 1000.0)), at(0.0, 1080.0));
    assert_eq!(go(LineUp, at(0.0, 1000.0)), at(0.0, 920.0));
}

#[test]
fn top_and_bottom_go_to_the_ends() {
    assert_eq!(go(Top, at(0.0, 4321.0)), at(0.0, 0.0));
    assert_eq!(go(Bottom, at(0.0, 4321.0)), at(0.0, 9200.0));
}

#[test]
fn at_the_top_nothing_goes_up_and_at_the_bottom_nothing_goes_down() {
    for step in [PageUp, LineUp, Top] {
        assert_eq!(go(step, at(0.0, 0.0)), at(0.0, 0.0), "{step:?}");
    }
    for step in [PageDown, LineDown, Bottom] {
        assert_eq!(go(step, at(0.0, 9200.0)), at(0.0, 9200.0), "{step:?}");
    }
}

#[test]
fn near_an_end_a_step_stops_at_the_end() {
    assert_eq!(go(PageUp, at(0.0, 100.0)), at(0.0, 0.0));
    assert_eq!(go(LineUp, at(0.0, 30.0)), at(0.0, 0.0));
    assert_eq!(go(PageDown, at(0.0, 9000.0)), at(0.0, 9200.0));
    assert_eq!(go(LineDown, at(0.0, 9150.0)), at(0.0, 9200.0));
}

#[test]
fn in_the_middle_every_step_moves() {
    let from = at(0.0, 5000.0);
    for step in [PageUp, PageDown, LineUp, LineDown, Top, Bottom] {
        assert_ne!(go(step, from), from, "{step:?}");
    }
}

#[test]
fn content_that_fits_stays_at_zero() {
    let small = content(900.0, 500.0);
    for step in [
        PageUp, PageDown, Top, Bottom, LineUp, LineDown, LineLeft, LineRight,
    ] {
        assert_eq!(
            scroll_target(step, at(0.0, 0.0), VIEW, small),
            at(0.0, 0.0),
            "{step:?}"
        );
    }
}

#[test]
fn content_exactly_the_size_of_the_viewport_stays_at_zero() {
    for step in [PageDown, Bottom, LineDown, LineRight] {
        assert_eq!(
            scroll_target(step, at(0.0, 0.0), VIEW, VIEW),
            at(0.0, 0.0),
            "{step:?}"
        );
    }
}

#[test]
fn a_stale_offset_beyond_the_content_is_brought_back() {
    // The window grew or the scale shrank between two keys.
    let small = content(900.0, 500.0);
    assert_eq!(
        scroll_target(LineUp, at(300.0, 3000.0), VIEW, small),
        at(0.0, 0.0)
    );
}

#[test]
fn sideways_steps_work_only_when_the_grid_is_wider_than_the_window() {
    let wide = content(1500.0, 10_000.0);
    let right = |from| scroll_target(LineRight, from, VIEW, wide);
    let left = |from| scroll_target(LineLeft, from, VIEW, wide);
    assert_eq!(right(at(0.0, 300.0)), at(80.0, 300.0));
    assert_eq!(right(at(80.0, 300.0)), at(160.0, 300.0));
    assert_eq!(left(at(160.0, 300.0)), at(80.0, 300.0));
    // the end is content − viewport = 500
    assert_eq!(right(at(460.0, 300.0)), at(500.0, 300.0));
    assert_eq!(right(at(500.0, 300.0)), at(500.0, 300.0));
    assert_eq!(left(at(30.0, 300.0)), at(0.0, 300.0));
    // a grid exactly as wide as the window does not move sideways
    assert_eq!(go(LineRight, at(0.0, 300.0)), at(0.0, 300.0));
    assert_eq!(go(LineLeft, at(0.0, 300.0)), at(0.0, 300.0));
}

#[test]
fn vertical_steps_keep_the_horizontal_offset_and_the_other_way_round() {
    let wide = content(1500.0, 10_000.0);
    assert_eq!(
        scroll_target(PageDown, at(200.0, 0.0), VIEW, wide),
        at(200.0, 720.0)
    );
    assert_eq!(
        scroll_target(Top, at(200.0, 900.0), VIEW, wide),
        at(200.0, 0.0)
    );
    assert_eq!(
        scroll_target(Bottom, at(200.0, 0.0), VIEW, wide),
        at(200.0, 9200.0)
    );
    assert_eq!(
        scroll_target(LineRight, at(0.0, 900.0), VIEW, wide),
        at(80.0, 900.0)
    );
}

#[test]
fn no_input_gives_a_result_outside_the_scrollable_range() {
    let steps = [
        PageUp, PageDown, Top, Bottom, LineUp, LineDown, LineLeft, LineRight,
    ];
    let sizes = [0.0_f32, 1.0, 79.0, 800.0, 1000.0, 1001.0, 5000.0, 123_456.0];
    let offsets = [
        -500.0_f32,
        -0.5,
        0.0,
        0.5,
        79.0,
        720.0,
        4999.5,
        9200.0,
        1.0e6,
        f32::NAN,
    ];
    let mut checked = 0;
    for step in steps {
        for &vw in &sizes {
            for &vh in &sizes {
                for &cw in &sizes {
                    for &ch in &sizes {
                        for &ox in &offsets {
                            for &oy in &offsets {
                                let viewport = ScrollSize {
                                    width: vw,
                                    height: vh,
                                };
                                let content = ScrollSize {
                                    width: cw,
                                    height: ch,
                                };
                                let got = scroll_target(step, at(ox, oy), viewport, content);
                                let (max_x, max_y) = ((cw - vw).max(0.0), (ch - vh).max(0.0));
                                assert!(
                                    (0.0..=max_x).contains(&got.x)
                                        && (0.0..=max_y).contains(&got.y),
                                    "{step:?} from ({ox},{oy}) in {vw}x{vh} of {cw}x{ch}: {got:?}"
                                );
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 8 * 8 * 8 * 8 * 8 * 10 * 10);
}

// ── a search match (RFC 050 § 5.4) ───────────────────────────────────────────

use crate::layout::RectPx;

fn px(x: f32, y: f32, width: f32, height: f32) -> RectPx {
    RectPx {
        x,
        y,
        width,
        height,
    }
}

const ORIGIN: ScrollPoint = ScrollPoint { x: 0.0, y: 0.0 };

fn to_match(rect: RectPx, tile: ScrollPoint, from: ScrollPoint) -> ScrollPoint {
    match_scroll_target(rect, tile, from, VIEW, tall())
}

#[test]
fn a_match_that_is_fully_in_view_does_not_scroll() {
    let from = at(0.0, 3000.0);
    // tile at y 2900, match 150 px into it: 3050 .. 3070, inside 3000 .. 3800
    assert_eq!(
        to_match(px(10.0, 150.0, 60.0, 20.0), at(0.0, 2900.0), from),
        from
    );
    // exactly touching the top edge, or the bottom edge, still counts as inside
    assert_eq!(
        to_match(px(0.0, 0.0, 50.0, 20.0), at(0.0, 3000.0), from),
        from
    );
    assert_eq!(
        to_match(px(0.0, 780.0, 50.0, 20.0), at(0.0, 3000.0), from),
        from
    );
    // and a rectangle exactly as tall as the view, filling it
    assert_eq!(
        to_match(px(0.0, 0.0, 100.0, 800.0), at(0.0, 3000.0), from),
        from
    );
}

#[test]
fn a_match_below_the_view_is_centred() {
    // match 5000 .. 5020: its centre 5010 goes to the middle of the 800 px view: offset 4610
    let got = to_match(px(0.0, 100.0, 50.0, 20.0), at(0.0, 4900.0), at(0.0, 0.0));
    assert_eq!(got, at(0.0, 4610.0));
}

#[test]
fn a_match_above_the_view_is_centred() {
    let got = to_match(px(0.0, 100.0, 50.0, 20.0), at(0.0, 1000.0), at(0.0, 5000.0));
    assert_eq!(got, at(0.0, 710.0));
}

#[test]
fn a_match_partly_in_view_is_still_brought_fully_in() {
    // 2990 .. 3010 is cut by the top edge of the view (offset 3000)
    let got = to_match(px(0.0, 90.0, 50.0, 20.0), at(0.0, 2900.0), at(0.0, 3000.0));
    assert_eq!(got, at(0.0, 2600.0));
}

#[test]
fn a_rectangle_as_tall_as_the_view_or_taller_is_aligned_to_its_top() {
    // a whole tile as the rectangle (a match without highlight rectangles), 1000 px tall; it is
    // inside the view horizontally (16 .. 816 of 1000), so the horizontal offset stays
    assert_eq!(
        to_match(px(0.0, 0.0, 800.0, 1000.0), at(16.0, 2000.0), at(0.0, 0.0)),
        at(0.0, 2000.0)
    );
    // exactly the view's height, not in view: also aligned to its top
    assert_eq!(
        to_match(px(0.0, 0.0, 400.0, 800.0), at(0.0, 3000.0), at(0.0, 0.0)),
        at(0.0, 3000.0)
    );
}

#[test]
fn the_target_is_clamped_at_both_ends_of_the_content() {
    // near the top: centring would be negative
    assert_eq!(
        to_match(px(0.0, 100.0, 50.0, 20.0), ORIGIN, at(0.0, 5000.0)),
        at(0.0, 0.0)
    );
    // near the bottom: centring would pass the end (content 10 000, max offset 9200)
    assert_eq!(
        to_match(px(0.0, 9900.0, 50.0, 20.0), ORIGIN, at(0.0, 0.0)),
        at(0.0, 9200.0)
    );
}

#[test]
fn a_match_outside_horizontally_gets_the_nearest_horizontal_offset_only() {
    let wide = content(3000.0, 10_000.0);
    let go = |rect, from| match_scroll_target(rect, ORIGIN, from, VIEW, wide);
    // vertically in view, horizontally in view: nothing moves
    assert_eq!(go(px(100.0, 100.0, 50.0, 20.0), at(0.0, 0.0)), at(0.0, 0.0));
    // right of the view (1000 wide): the right edge goes to the right edge of the view
    assert_eq!(
        go(px(1500.0, 100.0, 100.0, 20.0), at(0.0, 0.0)),
        at(600.0, 0.0)
    );
    // left of the view: the left edge goes to the left edge
    assert_eq!(
        go(px(100.0, 100.0, 50.0, 20.0), at(800.0, 0.0)),
        at(100.0, 0.0)
    );
    // wider than the view: its left edge
    assert_eq!(
        go(px(1200.0, 100.0, 1500.0, 20.0), at(0.0, 0.0)),
        at(1200.0, 0.0)
    );
}

#[test]
fn content_that_is_not_larger_than_the_view_stays_at_zero() {
    let small = content(900.0, 700.0);
    assert_eq!(
        match_scroll_target(
            px(0.0, 600.0, 50.0, 20.0),
            ORIGIN,
            at(0.0, 0.0),
            VIEW,
            small
        ),
        at(0.0, 0.0)
    );
}

#[test]
fn a_target_that_is_not_a_number_becomes_zero() {
    let got = to_match(px(f32::NAN, f32::NAN, 5.0, 5.0), ORIGIN, at(0.0, 400.0));
    assert_eq!(got, at(0.0, 0.0));
}
