//! The page area's size (RFC 041 §§ 5.2–5.3): `main#viewer-scroll` reports its own content box through
//! `onresize` (without a vertical scrollbar: the grid has `scrollbar-gutter: stable`, so the width does
//! not depend on one). The first report is taken at once; later ones become the settled size only
//! after they have stopped changing for [`GRID_SETTLE_MS`]. While a window is dragged the grid keeps
//! the layout it has.

use std::rc::Rc;

use dioxus::prelude::*;

use super::settle_watch::{self, SettleWatch};

/// How long the page area's size must stay the same before the layout follows it. From the
/// measurement of RFC 041 § 5.3: a re-flow costs about 30 ms until the first change reaches the page
/// and 100–125 ms (largest 154 ms) until the new tile images have arrived.
pub(super) const GRID_SETTLE_MS: u64 = 200;

/// What the layout and the render scheduler start with, until the first report (as before).
pub(super) const DEFAULT_GRID_WIDTH_PX: f32 = 1200.0;
pub(super) const DEFAULT_GRID_HEIGHT_PX: f32 = 800.0;

/// A reported content box as a size worth keeping: whole pixels, both at least 1 (a hidden or
/// collapsed element reports zeros, which is not a size).
pub(super) fn usable_size(width: f64, height: f64) -> Option<(u32, u32)> {
    let (w, h) = (width.round(), height.round());
    (w.is_finite() && h.is_finite() && (1.0..=1.0e6).contains(&w) && (1.0..=1.0e6).contains(&h))
        .then_some((w as u32, h as u32))
}

/// The `onresize` handler of the page area. `width` and `height` are the settled size, which the
/// layout and the render scheduler read; a settled size that equals the current one sets nothing.
pub(super) fn use_grid_size(
    width: Signal<f32>,
    height: Signal<f32>,
) -> Callback<Event<ResizeData>> {
    let watch = use_hook(|| SettleWatch::<(u32, u32)>::shared(GRID_SETTLE_MS));
    use_callback(move |evt: Event<ResizeData>| {
        let Ok(size) = evt.get_content_box_size() else {
            return;
        };
        let Some(reported) = usable_size(size.width, size.height) else {
            return;
        };
        settle_watch::report(
            &watch,
            reported,
            true,
            Rc::new(move |(w, h): (u32, u32)| {
                let (w, h) = (w as f32, h as f32);
                let (mut width, mut height) = (width, height);
                if *width.peek() != w {
                    width.set(w);
                }
                if *height.peek() != h {
                    height.set(h);
                }
            }),
        );
    })
}

#[cfg(test)]
mod tests;
