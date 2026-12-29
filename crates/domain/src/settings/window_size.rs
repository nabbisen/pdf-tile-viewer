//! The window size that is saved (RFC 041 § 5.7): the window's own inner size, in logical pixels, the
//! quantity `main.rs` applies at the next start with `with_inner_size(LogicalSize)`.
//!
//! Pure. The window API reports **physical** pixels; the settings and `with_inner_size` use
//! **logical** ones, so the conversion divides by the scale factor exactly once (here, and nowhere
//! else).

use super::WindowSettings;

/// A window smaller than this (in either direction) is not a size worth saving: a minimised or not
/// yet laid-out window reports tiny or zero sizes.
pub const MIN_SAVED_WINDOW_PX: u32 = 100;

/// The window's inner size in logical pixels, from the physical size the window API reports and
/// the window's scale factor. `None` for a size that must not be saved (smaller than
/// [`MIN_SAVED_WINDOW_PX`] in either direction) or a scale factor that is not a positive number.
pub fn logical_window_size(
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
) -> Option<(u32, u32)> {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return None;
    }
    let width = (f64::from(physical_width) / scale_factor).round();
    let height = (f64::from(physical_height) / scale_factor).round();
    // Both are at most `u32::MAX` / a scale factor > 0, so the casts cannot wrap; reject absurd sizes.
    if !(f64::from(MIN_SAVED_WINDOW_PX)..=f64::from(u32::MAX)).contains(&width)
        || !(f64::from(MIN_SAVED_WINDOW_PX)..=f64::from(u32::MAX)).contains(&height)
    {
        return None;
    }
    Some((width as u32, height as u32))
}

/// What to write for a settled window size: `Some` only when it differs from what is stored.
pub fn window_size_to_save(stored: &WindowSettings, size: (u32, u32)) -> Option<(u32, u32)> {
    (stored.width != Some(size.0) || stored.height != Some(size.1)).then_some(size)
}

#[cfg(test)]
mod tests;
