//! How many columns the layout is built with (RFC 041 §§ 5.1, 5.3): **one derived number**.
//!
//! Auto asks the one rule ([`domain::layout::auto_columns`]) with the page area's *settled* width; Fixed
//! is the person's number. The layout memo reads one key and not the width, so a width change that
//! leaves the number as it was changes nothing downstream: no layout, no render request, no scroll.

use dioxus::prelude::*;

use domain::document::PageDescriptor;
use domain::grid_focus::anchor_scroll;
use domain::layout::{
    LayoutGeneration, PagesPerRowMode, TileLayout, TileLayoutInput, ViewerScale, auto_columns,
    compute_layout,
};

pub(super) const TILE_GAP_PX: f32 = 12.0;
pub(super) const TILE_PADDING_PX: f32 = 16.0;
pub(super) const TILE_LABEL_HEIGHT_PX: f32 = 20.0;

#[cfg(test)]
thread_local! {
    /// How often the layout was computed (a test of the memo graph reads it).
    pub(super) static LAYOUT_REBUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the layout is built from, besides the pages: all of it **one value**, so that the layout
/// memo has a single input that changes only when the layout would.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LayoutKey {
    pub(super) scale: ViewerScale,
    /// Always `Fixed(n)`: for Auto, `n` is the number of columns that fit the settled width.
    pub(super) mode: PagesPerRowMode,
    pub(super) label_height_px: f32,
}

/// The columns the grid can show: the rule's count, never more than there are pages (at least 1).
/// A document of three pages shows three columns at any width beyond that, so a width change past the
/// third column changes nothing that is shown and rebuilds nothing.
fn shown_columns(rule: usize, page_count: usize) -> u16 {
    rule.min(page_count).max(1) as u16
}

/// The layout's inputs as one memo. Auto asks the one rule with the settled width; Fixed is the person's
/// number and does not read the width. A width change that leaves the column count as it was gives an
/// **equal** key, and a memo tells its readers only about a change: the layout is not rebuilt.
fn use_layout_key(
    settled_width: Signal<f32>,
    scale: Signal<f32>,
    mode: Signal<PagesPerRowMode>,
    show_page_numbers: Signal<bool>,
    first_page_width_points: f32,
    page_count: usize,
) -> Memo<LayoutKey> {
    use_memo(move || {
        let scale = ViewerScale::clamped(*scale.read());
        let mode = match *mode.read() {
            PagesPerRowMode::Auto => PagesPerRowMode::Fixed(shown_columns(
                auto_columns(
                    first_page_width_points,
                    scale,
                    *settled_width.read(),
                    TILE_GAP_PX,
                    TILE_PADDING_PX,
                ),
                page_count,
            )),
            fixed @ PagesPerRowMode::Fixed(_) => fixed,
        };
        LayoutKey {
            scale,
            mode,
            label_height_px: if *show_page_numbers.read() {
                TILE_LABEL_HEIGHT_PX
            } else {
                0.0
            },
        }
    })
}

/// The tile layout of the document (RFC 006, RFC 041): rebuilt when the number of columns, the scale,
/// the mode or the page-number setting changes, and not when the page area's width changes without
/// changing the number of columns. The settled width is only *peeked* here: it enters the layout through
/// the column count (the key); the width itself is read at a rebuild, for the canvas width.
pub(super) fn use_layout(
    pages: Vec<PageDescriptor>,
    settled_width: Signal<f32>,
    scale: Signal<f32>,
    mode: Signal<PagesPerRowMode>,
    show_page_numbers: Signal<bool>,
) -> Memo<TileLayout> {
    let first_page_width_points = pages.first().map_or(0.0, |p| p.display_width_points);
    let key = use_layout_key(
        settled_width,
        scale,
        mode,
        show_page_numbers,
        first_page_width_points,
        pages.len(),
    );
    use_memo(move || {
        #[cfg(test)]
        LAYOUT_REBUILDS.with(|n| n.set(n.get() + 1));
        let key = *key.read();
        compute_layout(
            &TileLayoutInput {
                pages: pages.clone(),
                viewport_width_px: *settled_width.peek(),
                scale: key.scale,
                mode: key.mode,
                gap_px: TILE_GAP_PX,
                padding_px: TILE_PADDING_PX,
                label_height_px: key.label_height_px,
            },
            LayoutGeneration(0),
        )
    })
}

/// What the viewer remembers of the layout it showed before: the layout and the choices it was built with.
pub(super) struct Previous {
    pub(super) layout: TileLayout,
    pub(super) scale: f32,
    pub(super) mode: PagesPerRowMode,
}

/// The columns of the first row of a layout.
fn columns_of(layout: &TileLayout) -> usize {
    layout.rows.first().map_or(0, |row| row.tile_indices.len())
}

/// Where to scroll after the layout changed, **when the page area re-flowed it** (RFC 041 § 5.4): the
/// number of columns changed while the scale and the mode (the person's choices) did not.
/// `None` for every other change (a scale change, a Fixed number, the page-number setting, a first
/// layout): those keep the behaviour they have.
pub(super) fn reflow_scroll(before: &Previous, now: &Previous, scroll_y: f32) -> Option<f32> {
    (before.scale == now.scale
        && before.mode == now.mode
        && columns_of(&before.layout) != columns_of(&now.layout))
    .then(|| anchor_scroll(&before.layout, &now.layout, scroll_y))
}

#[cfg(test)]
mod tests;
