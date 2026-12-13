//! Where a scrolling key takes the page grid (RFC 042 § 5.1).
//!
//! Pure: the app reads the scroller's offset and sizes, asks [`scroll_target`] for the new offset
//! and scrolls there. All sizes are in CSS pixels. The result is always inside the scrollable
//! range, so a key at the end of the grid does nothing instead of overshooting.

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
