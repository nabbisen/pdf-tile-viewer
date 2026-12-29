//! `anchor_scroll` (RFC 041 § 5.4): the page that was first in view stays in view after a re-flow.

use super::*;
use crate::document::PageDescriptor;
use crate::layout::{
    LayoutGeneration, PagesPerRowMode, TileLayoutInput, ViewerScale, compute_layout,
};

const PAD: f32 = 16.0;
const GAP: f32 = 12.0;

/// `pages` pages of 612 x 792 points at scale 1, in `cols` columns (a 1000-page document is the long case).
fn layout(pages: usize, cols: u16) -> TileLayout {
    let descriptors = (0..pages)
        .map(|i| PageDescriptor {
            page_index: PageIndex(i),
            display_width_points: 612.0,
            display_height_points: 792.0,
        })
        .collect();
    compute_layout(
        &TileLayoutInput {
            pages: descriptors,
            viewport_width_px: 1200.0,
            scale: ViewerScale(1.0),
            mode: PagesPerRowMode::Fixed(cols),
            gap_px: GAP,
            padding_px: PAD,
            label_height_px: 0.0,
        },
        LayoutGeneration(0),
    )
}

/// The first page in view at `scroll_y` in `layout`.
fn first_in_view(layout: &TileLayout, scroll_y: f32) -> usize {
    first_visible_page(layout, scroll_y)
        .expect("a layout with rows")
        .0
}

/// The row of `layout` that holds `page`.
fn row_of(layout: &TileLayout, page: usize) -> usize {
    locate(&layout.rows, PageIndex(page))
        .expect("the page is in the layout")
        .0
}

#[test]
fn the_top_of_the_document_stays_the_top() {
    let (one, four) = (layout(1000, 1), layout(1000, 4));
    assert_eq!(anchor_scroll(&one, &four, 0.0), 0.0);
    assert_eq!(anchor_scroll(&four, &one, 0.0), 0.0);
}

#[test]
fn one_to_four_columns_keeps_the_first_page_of_the_first_row_in_view() {
    let (one, four) = (layout(1000, 1), layout(1000, 4));
    // Scrolled so that page 123 is cut off at the top: the first visible row is 123 (one column).
    let y_old = one.rows[123].y_px + 100.0;
    assert_eq!(first_in_view(&one, y_old), 123);
    let y_new = anchor_scroll(&one, &four, y_old);
    assert_eq!(
        y_new,
        four.rows[row_of(&four, 123)].y_px,
        "its row's new top"
    );
    let seen = first_visible_row(&four.rows, y_new);
    assert!(
        four.rows[seen].tile_indices.contains(&PageIndex(123)),
        "page 123 is in the first visible row"
    );
}

#[test]
fn there_and_back_returns_to_the_same_place() {
    let (one, four) = (layout(1000, 1), layout(1000, 4));
    for first_page in [0usize, 1, 3, 4, 5, 399, 400, 999] {
        // a view that starts exactly at the row of `first_page` in the 4-column layout
        let y4 = four.rows[row_of(&four, first_page)].y_px;
        let y1 = anchor_scroll(&four, &one, y4);
        let back = anchor_scroll(&one, &four, y1);
        let seen = &four.rows[first_visible_row(&four.rows, back)];
        assert!(
            seen.tile_indices
                .contains(&PageIndex(first_page - first_page % 4)),
            "4 -> 1 -> 4 columns from page {first_page}: first visible row is {:?}",
            seen.tile_indices
        );
        // and 4 -> 1: the first page of the old row is in the new first visible row
        assert_eq!(first_in_view(&one, y1), first_page - first_page % 4);
    }
}

#[test]
fn the_first_page_of_the_document_and_the_last_row_both_hold() {
    let (one, sixteen) = (layout(1000, 1), layout(1000, 16));
    let last = &sixteen.rows[sixteen.rows.len() - 1];
    // 1000 = 62 x 16 + 8: the last row is short (8 pages)
    assert_eq!(last.tile_indices.len(), 8);
    let y16 = last.y_px + 10.0;
    let y1 = anchor_scroll(&sixteen, &one, y16);
    assert_eq!(
        first_in_view(&one, y1),
        992,
        "the first page of the short last row"
    );
    // the other way: the last page's row in one column, to sixteen
    let y_last = one.rows[999].y_px + 5.0;
    let y16b = anchor_scroll(&one, &sixteen, y_last);
    assert_eq!(y16b, sixteen.rows[row_of(&sixteen, 999)].y_px);
    assert!(y16b <= sixteen.content_height_px);
}

#[test]
fn a_one_page_document_stays_where_it_is() {
    let (one, four) = (layout(1, 1), layout(1, 4));
    assert_eq!(anchor_scroll(&one, &four, 0.0), 0.0);
    // any offset is clamped to the new content height
    let y = anchor_scroll(&one, &four, 10_000.0);
    assert!((0.0..=four.content_height_px).contains(&y));
}

#[test]
fn the_space_above_the_row_is_kept() {
    let (one, four) = (layout(100, 1), layout(100, 4));
    // the view starts 10 px above row 10 (inside the gap above it): the same 10 px above the new row
    let y_old = one.rows[10].y_px - 10.0;
    let y_new = anchor_scroll(&one, &four, y_old);
    assert_eq!(
        first_in_view(&one, y_old),
        10,
        "the 12 px gap above row 10 holds no page"
    );
    let expected = four.rows[row_of(&four, 10)].y_px - 10.0;
    assert_eq!(y_new, expected);
}

#[test]
fn a_layout_without_rows_is_left_alone() {
    let empty = layout(0, 1);
    let four = layout(100, 4);
    assert_eq!(anchor_scroll(&empty, &four, 300.0), 300.0);
    // an empty new layout has the content height of its two paddings: the offset is clamped to it
    assert_eq!(anchor_scroll(&four, &empty, 300.0), 2.0 * PAD);
}

#[test]
fn the_result_is_never_negative_or_beyond_the_content() {
    let (one, sixteen) = (layout(200, 1), layout(200, 16));
    for y in [-50.0f32, 0.0, 5.0, 1234.5, 1.0e7] {
        for (a, b) in [(&one, &sixteen), (&sixteen, &one)] {
            let r = anchor_scroll(a, b, y);
            assert!((0.0..=b.content_height_px).contains(&r), "from {y}: {r}");
        }
    }
}
