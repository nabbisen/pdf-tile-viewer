//! The highlight rectangles of a page and which of them belong to the current match (RFC 050 § 5.3).
//!
//! The tile grid and the zoom view place the same overlays; this is the one place that turns a page's
//! highlights into pixel boxes and marks the current match's boxes, so what is drawn strongest in the
//! grid is drawn strongest when the page is opened.

use domain::document::PageDescriptor;
use domain::layout::{RectPx, page_rect_to_image_rect};
use domain::search::PageHighlightSet;

/// One overlay box, in the pixels of the page image it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightBox {
    pub rect: RectPx,
    /// The box belongs to the current match (a match over several lines has several boxes).
    pub current: bool,
}

/// The class of an overlay: every box has the base class, the current match's boxes also the second
/// one (stronger fill, an outline that does not rely on colour, RFC 050 § 5.3).
pub fn overlay_class(current: bool) -> &'static str {
    if current {
        "highlight-overlay highlight-current"
    } else {
        "highlight-overlay"
    }
}

/// The boxes of `highlights` on a page rendered at `width × height` pixels. `current_index` is the
/// index, on this page, of the current match, when the current match is on this page.
pub fn highlight_boxes(
    page: &PageDescriptor,
    highlights: &PageHighlightSet,
    current_index: Option<usize>,
    rendered_width_px: u32,
    rendered_height_px: u32,
) -> Vec<HighlightBox> {
    highlights
        .highlights
        .iter()
        .flat_map(|highlight| {
            let current = current_index == Some(highlight.match_index);
            highlight
                .page_rects
                .iter()
                .map(move |rect| (*rect, current))
        })
        .map(|(rect, current)| HighlightBox {
            rect: page_rect_to_image_rect(page, rect, rendered_width_px, rendered_height_px),
            current,
        })
        .collect()
}

#[cfg(test)]
mod tests;
