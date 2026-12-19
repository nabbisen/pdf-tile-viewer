use super::*;
use domain::document::{DocumentGeneration, DocumentId};
use domain::geometry::PageRect;
use domain::layout::{
    LayoutGeneration, PagesPerRowMode, TileLayoutInput, ViewerScale, compute_layout,
};
use domain::search::{PageSearchSummary, SearchQuery, TextHighlight};
use std::time::SystemTime;

const VIEW_H: f32 = 800.0;
const PAGES: usize = 6;

fn descriptors() -> Vec<PageDescriptor> {
    (0..PAGES)
        .map(|i| PageDescriptor {
            page_index: PageIndex(i),
            display_width_points: 612.0,
            display_height_points: 792.0,
        })
        .collect()
}

/// One column of 612 × 792 tiles: tile `n` starts at y = 16 + n × 804, and ends at 16 + n × 804 + 792.
fn layout() -> TileLayout {
    compute_layout(
        &TileLayoutInput {
            pages: descriptors(),
            viewport_width_px: 700.0,
            scale: ViewerScale::clamped(1.0),
            mode: PagesPerRowMode::Fixed(1),
            gap_px: 12.0,
            padding_px: 16.0,
            label_height_px: 0.0,
        },
        LayoutGeneration(0),
    )
}

fn tile_top(page: usize) -> f32 {
    16.0 + page as f32 * 804.0
}

fn results(pages: &[(usize, usize)]) -> SearchResultSet {
    SearchResultSet {
        document_id: DocumentId(1),
        generation: DocumentGeneration(0),
        query: SearchQuery::plain("word"),
        pages: pages
            .iter()
            .map(|&(page, match_count)| PageSearchSummary {
                page_index: PageIndex(page),
                match_count,
            })
            .collect(),
        total_matches: pages.iter().map(|&(_, count)| count).sum(),
        searched_at: SystemTime::UNIX_EPOCH,
    }
}

/// A one-line match at `y` points down the page.
fn highlight(match_index: usize, y: f32) -> TextHighlight {
    TextHighlight {
        match_index,
        page_rects: vec![PageRect {
            x: 50.0,
            y,
            width: 100.0,
            height: 12.0,
        }],
    }
}

fn m(page: usize, index: usize) -> MatchRef {
    MatchRef {
        page: PageIndex(page),
        index,
    }
}

/// Matches on pages 0 (two), 2 (one) and 5 (one); page 5's match has no highlight.
fn fixture() -> (SearchResultSet, Vec<PageHighlightSet>) {
    (
        results(&[(0, 2), (2, 1), (5, 1)]),
        vec![
            PageHighlightSet {
                page_index: PageIndex(0),
                highlights: vec![highlight(0, 100.0), highlight(1, 300.0)],
            },
            PageHighlightSet {
                page_index: PageIndex(2),
                highlights: vec![highlight(0, 500.0)],
            },
        ],
    )
}

fn plan(request: SearchMove, current: Option<MatchRef>, offset_y: f32) -> Option<MovePlan> {
    let (results, highlights) = fixture();
    plan_move(&MoveInput {
        results: &results,
        highlights: &highlights,
        descriptors: &descriptors(),
        layout: &layout(),
        current,
        request,
        offset: ScrollPoint {
            x: 0.0,
            y: offset_y,
        },
        viewport: ScrollSize {
            width: 700.0,
            height: VIEW_H,
        },
        content: ScrollSize {
            width: 700.0,
            height: layout().content_height_px,
        },
    })
}

#[test]
fn a_search_at_the_top_of_the_document_selects_the_first_match_and_does_not_scroll() {
    let got = plan(SearchMove::FromView, None, 0.0).unwrap();
    assert_eq!(got.target, m(0, 0));
    assert_eq!(got.wrapped, None);
    // the match lies at y 116 .. 128 of the grid: fully in view
    assert_eq!(got.scroll_to.y, 0.0);
}

#[test]
fn a_search_selects_the_first_match_that_is_not_entirely_above_the_view() {
    // The view starts inside page 1's tile (index 1): its first match (bottom 128) and its second
    // (at 300 pt, bottom 328) are above y 1000; page 3's match (tile 2) is the first one not above.
    let got = plan(SearchMove::FromView, None, 1000.0).unwrap();
    assert_eq!(got.target, m(2, 0));
    assert_eq!(got.wrapped, None);
}

#[test]
fn a_search_does_not_send_a_reader_back_one_page_for_a_sliver() {
    // The view's top is 3 px above the end of page 1's second match: that match still counts.
    let bottom = tile_top(0) + 312.0;
    let got = plan(SearchMove::FromView, None, bottom - 3.0).unwrap();
    assert_eq!(got.target, m(0, 1));
    let got = plan(SearchMove::FromView, None, bottom + 3.0).unwrap();
    assert_eq!(got.target, m(2, 0));
}

#[test]
fn a_match_that_is_centred_when_it_is_out_of_view() {
    // page 3's match: 500 pt down tile 2 → grid y 16 + 1608 + 500 = 2124 .. 2136; its centre goes to the middle
    let got = plan(SearchMove::FromView, None, 1000.0).unwrap();
    assert_eq!(got.scroll_to.y, 2124.0 + 6.0 - VIEW_H / 2.0);
}

#[test]
fn a_match_that_is_in_view_does_not_scroll() {
    let got = plan(SearchMove::Step(Direction::Next), Some(m(0, 0)), 0.0).unwrap();
    assert_eq!(got.target, m(0, 1));
    assert_eq!(
        got.scroll_to.y, 0.0,
        "116..128 and 316..328 are both inside 0..800"
    );
}

#[test]
fn when_every_match_is_above_the_view_a_search_goes_back_to_the_first_and_says_so() {
    let got = plan(SearchMove::FromView, None, tile_top(5) + 790.0 + 400.0).unwrap();
    assert_eq!(got.target, m(0, 0));
    assert_eq!(got.wrapped, Some(Direction::Next));
}

#[test]
fn next_wraps_from_the_last_match_to_the_first() {
    let got = plan(SearchMove::Step(Direction::Next), Some(m(5, 0)), 4000.0).unwrap();
    assert_eq!(got.target, m(0, 0));
    assert_eq!(got.wrapped, Some(Direction::Next));
    assert!(got.scroll_to.y < 4000.0);
}

#[test]
fn previous_wraps_from_the_first_match_to_the_last() {
    let got = plan(SearchMove::Step(Direction::Previous), Some(m(0, 0)), 0.0).unwrap();
    assert_eq!(got.target, m(5, 0));
    assert_eq!(got.wrapped, Some(Direction::Previous));
}

#[test]
fn a_match_without_a_highlight_takes_the_view_to_its_tile() {
    let got = plan(SearchMove::Step(Direction::Next), Some(m(2, 0)), 0.0).unwrap();
    assert_eq!(got.target, m(5, 0));
    assert_eq!(got.wrapped, None);
    // the tile (792 px, shorter than the 800 px view) is centred
    assert_eq!(got.scroll_to.y, tile_top(5) + 396.0 - VIEW_H / 2.0);
}

#[test]
fn previous_without_a_current_match_goes_to_the_match_before_the_start() {
    // the start for a view at y 1000 is page 3's match (0-based 2); the one before it is page 1's second
    let got = plan(SearchMove::Step(Direction::Previous), None, 1000.0).unwrap();
    assert_eq!(got.target, m(0, 1));
    assert_eq!(got.wrapped, None);
}

#[test]
fn next_without_a_current_match_starts_from_the_view() {
    let got = plan(SearchMove::Step(Direction::Next), None, 1000.0).unwrap();
    assert_eq!(got.target, m(2, 0));
}

#[test]
fn a_current_match_that_is_not_in_the_results_is_ignored() {
    let got = plan(SearchMove::Step(Direction::Next), Some(m(1, 0)), 1000.0).unwrap();
    assert_eq!(got.target, m(2, 0));
}

#[test]
fn results_without_a_match_give_no_plan() {
    let empty = results(&[]);
    let got = plan_move(&MoveInput {
        results: &empty,
        highlights: &[],
        descriptors: &descriptors(),
        layout: &layout(),
        current: None,
        request: SearchMove::FromView,
        offset: ScrollPoint::default(),
        viewport: ScrollSize {
            width: 700.0,
            height: VIEW_H,
        },
        content: ScrollSize::default(),
    });
    assert_eq!(got, None);
}
