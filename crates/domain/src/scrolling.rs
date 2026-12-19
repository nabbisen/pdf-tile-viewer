//! Where a scrolling key takes the page grid (RFC 042 § 5.1).
//!
//! Pure: the app reads the scroller's offset and sizes, asks [`scroll_target`] for the new offset
//! and scrolls there. All sizes are in CSS pixels. The result is always inside the scrollable
//! range, so a key at the end of the grid does nothing instead of overshooting.

use crate::layout::RectPx;
use crate::shortcuts::ScrollStep;

/// A fixed step of the arrow keys, in pixels. Not a row: a row of tall tiles would make the view jump.
pub const LINE_STEP_PX: f32 = 80.0;

/// Share of the viewport that stays visible after a `PageUp` / `PageDown`, so the eye keeps its place.
pub const PAGE_OVERLAP: f32 = 0.10;

/// A position or an offset, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollPoint {
    pub x: f32,
    pub y: f32,
}

/// A size, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollSize {
    pub width: f32,
    pub height: f32,
}

/// The offset after `step`, from `offset`, for a scroller that shows `viewport` of `content`.
/// Each axis is clamped to `[0, content − viewport]`; content that is not larger than the viewport
/// stays at 0. `Top` and `Bottom` change only the vertical offset, the line keys only their own axis.
pub fn scroll_target(
    step: ScrollStep,
    offset: ScrollPoint,
    viewport: ScrollSize,
    content: ScrollSize,
) -> ScrollPoint {
    let page = viewport.height * (1.0 - PAGE_OVERLAP);
    let max_y = (content.height - viewport.height).max(0.0);
    let max_x = (content.width - viewport.width).max(0.0);
    let (dx, y) = match step {
        ScrollStep::PageUp => (0.0, offset.y - page),
        ScrollStep::PageDown => (0.0, offset.y + page),
        ScrollStep::Top => (0.0, 0.0),
        ScrollStep::Bottom => (0.0, max_y),
        ScrollStep::LineUp => (0.0, offset.y - LINE_STEP_PX),
        ScrollStep::LineDown => (0.0, offset.y + LINE_STEP_PX),
        ScrollStep::LineLeft => (-LINE_STEP_PX, offset.y),
        ScrollStep::LineRight => (LINE_STEP_PX, offset.y),
    };
    ScrollPoint {
        x: clamp(offset.x + dx, max_x),
        y: clamp(y, max_y),
    }
}

/// The offset that shows a search match (RFC 050 § 5.4). `match_rect` is the match in the pixels of
/// its tile's image, `tile_origin` the position of that image in the grid (so a match without a
/// rectangle passes its whole tile as the rectangle). Vertically: **no change** when the rectangle is
/// fully inside the view; otherwise it is centred, and a rectangle as tall as the view or taller
/// is aligned to its top. Horizontally: only when the rectangle is not fully inside, the nearest
/// offset that shows it (its left edge when it is wider than the view). Each axis is clamped to
/// `[0, content − viewport]` like [`scroll_target`].
pub fn match_scroll_target(
    match_rect: RectPx,
    tile_origin: ScrollPoint,
    offset: ScrollPoint,
    viewport: ScrollSize,
    content: ScrollSize,
) -> ScrollPoint {
    let left = tile_origin.x + match_rect.x;
    let top = tile_origin.y + match_rect.y;
    let right = left + match_rect.width;
    let bottom = top + match_rect.height;
    let max_y = (content.height - viewport.height).max(0.0);
    let max_x = (content.width - viewport.width).max(0.0);

    let y = if top >= offset.y && bottom <= offset.y + viewport.height {
        offset.y
    } else if match_rect.height >= viewport.height {
        top
    } else {
        top + (match_rect.height - viewport.height) / 2.0
    };
    let x = if left >= offset.x && right <= offset.x + viewport.width {
        offset.x
    } else if left < offset.x || match_rect.width >= viewport.width {
        left
    } else {
        right - viewport.width
    };
    ScrollPoint {
        x: clamp(x, max_x),
        y: clamp(y, max_y),
    }
}

/// `value` inside `[0, max]`; anything that is not a number becomes 0.
fn clamp(value: f32, max: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, max)
    }
}

#[cfg(test)]
mod tests;
