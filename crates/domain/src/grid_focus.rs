//! Which page a key takes the focus to in the page grid (RFC 042 § 5.2).
//!
//! Pure: the app reads the layout, the scroll offset and the viewport height, asks [`grid_move`]
//! for the page to focus and focuses its tile. Rows come from the layout (`TileRow`), so a short
//! last row, one column and many columns are the same code. A page's column is its position in
//! its row.

use crate::document::PageIndex;
use crate::layout::{TileLayout, TileRow};
use crate::scrolling::PAGE_OVERLAP;
use crate::shortcuts::KeyDescriptor;

/// The keys a focused tile handles. Exactly these are consumed by a tile; every other key bubbles
/// to the viewer (`Z`, `+`, `-`, `0`, `Escape`, `Tab`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GridKey {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// `Enter` or `Space`: open the zoom view for this page.
    Activate,
}

/// The grid key behind a key event, if it is one. Ctrl, Alt and Meta combinations arrive as
/// [`KeyDescriptor::Other`] and are never ours.
pub fn grid_key(key: &KeyDescriptor) -> Option<GridKey> {
    match key {
        KeyDescriptor::ArrowLeft => Some(GridKey::Left),
        KeyDescriptor::ArrowRight => Some(GridKey::Right),
        KeyDescriptor::ArrowUp => Some(GridKey::Up),
        KeyDescriptor::ArrowDown => Some(GridKey::Down),
        KeyDescriptor::PageUp => Some(GridKey::PageUp),
        KeyDescriptor::PageDown => Some(GridKey::PageDown),
        KeyDescriptor::Home => Some(GridKey::Home),
        KeyDescriptor::End => Some(GridKey::End),
        KeyDescriptor::Enter | KeyDescriptor::Character(' ') => Some(GridKey::Activate),
        _ => None,
    }
}

/// Row and column of `page`, if the rows hold it.
fn locate(rows: &[TileRow], page: PageIndex) -> Option<(usize, usize)> {
    rows.iter().enumerate().find_map(|(r, row)| {
        row.tile_indices
            .iter()
            .position(|&p| p == page)
            .map(|c| (r, c))
    })
}

/// The tile of `row` in `column`; a shorter row gives its last tile.
fn tile_in_row(row: &TileRow, column: usize) -> Option<PageIndex> {
    row.tile_indices
        .get(column.min(row.tile_indices.len().saturating_sub(1)))
        .copied()
}

/// The page that gets the focus when `key` is pressed on `current`, or `None` when nothing moves
/// (an edge, `Activate`, a page the rows do not hold). No wrap-around.
///
/// * `Left` / `Right`: the previous / next page in reading order (across rows).
/// * `Up` / `Down`: the same column one row up / down; a shorter row gives its last tile.
/// * `PageUp` / `PageDown`: the same column in the row whose top is nearest to
///   `current row top ∓ (1 − PAGE_OVERLAP) × viewport height`, at least one row away, inside the
///   grid (the same overlap as the scrolling keys). Ties go to the earlier row.
/// * `Home` / `End`: the first / last page.
pub fn grid_move(
    rows: &[TileRow],
    key: GridKey,
    current: PageIndex,
    viewport_height_px: f32,
) -> Option<PageIndex> {
    let (row, column) = locate(rows, current)?;
    let last = rows.len() - 1;
    let target = match key {
        GridKey::Activate => None,
        GridKey::Left => {
            if column > 0 {
                Some(rows[row].tile_indices[column - 1])
            } else if row > 0 {
                rows[row - 1].tile_indices.last().copied()
            } else {
                None
            }
        }
        GridKey::Right => {
            if column + 1 < rows[row].tile_indices.len() {
                Some(rows[row].tile_indices[column + 1])
            } else if row < last {
                rows[row + 1].tile_indices.first().copied()
            } else {
                None
            }
        }
        GridKey::Up => (row > 0)
            .then(|| tile_in_row(&rows[row - 1], column))
            .flatten(),
        GridKey::Down => (row < last)
            .then(|| tile_in_row(&rows[row + 1], column))
            .flatten(),
        GridKey::PageUp | GridKey::PageDown => {
            let down = key == GridKey::PageDown;
            let step = viewport_height_px.max(0.0) * (1.0 - PAGE_OVERLAP);
            let wanted = rows[row].y_px + if down { step } else { -step };
            let mut nearest = 0;
            for (i, r) in rows.iter().enumerate() {
                if (r.y_px - wanted).abs() < (rows[nearest].y_px - wanted).abs() {
                    nearest = i;
                }
            }
            let target_row = if down {
                nearest.max(row + 1).min(last)
            } else {
                nearest.min(row.saturating_sub(1))
            };
            (target_row != row)
                .then(|| tile_in_row(&rows[target_row], column))
                .flatten()
        }
        GridKey::Home => rows.first().and_then(|r| r.tile_indices.first().copied()),
        GridKey::End => rows.last().and_then(|r| r.tile_indices.last().copied()),
    };
    target.filter(|&page| page != current)
}

/// Whether any part of `row` lies inside the viewport that starts at `scroll_y`.
fn row_in_view(row: &TileRow, scroll_y: f32, viewport_height_px: f32) -> bool {
    row.y_px + row.height_px > scroll_y && row.y_px < scroll_y + viewport_height_px
}

/// The first row that is (at least partly) in view; the last row when the offset is beyond the
/// content; 0 for no rows.
pub fn first_visible_row(rows: &[TileRow], scroll_y: f32) -> usize {
    rows.iter()
        .position(|row| row.y_px + row.height_px > scroll_y)
        .unwrap_or(rows.len().saturating_sub(1))
}

/// The first tile in view: the first tile of the first row that is at least partly visible.
/// `None` only for a layout without rows (a document without pages shows no tile to focus).
pub fn first_visible_page(layout: &TileLayout, scroll_y: f32) -> Option<PageIndex> {
    layout
        .rows
        .get(first_visible_row(&layout.rows, scroll_y))
        .and_then(|row| row.tile_indices.first().copied())
}

/// Where to scroll after the layout was re-flowed (RFC 041 § 5.4): the page that was the first of the
/// first visible row of `old` stays in view, in the first visible row of `new`.
///
/// If the old view started above that row (the padding above the first row, the gap between rows) the
/// same distance is kept above the row's new position; if the row was cut off at the top of the view, its
/// new top is the scroll position. Clamped to `0..=new.content_height_px` (the scroller clamps the end
/// itself). A layout without rows, or an old row without a page, leaves the offset where it is (clamped).
pub fn anchor_scroll(old: &TileLayout, new: &TileLayout, old_scroll_y: f32) -> f32 {
    let clamp = |y: f32| y.clamp(0.0, new.content_height_px.max(0.0));
    let Some(old_row) = old.rows.get(first_visible_row(&old.rows, old_scroll_y)) else {
        return clamp(old_scroll_y);
    };
    let Some(&page) = old_row.tile_indices.first() else {
        return clamp(old_scroll_y);
    };
    let Some((new_row, _)) = locate(&new.rows, page) else {
        return clamp(old_scroll_y);
    };
    let above = (old_row.y_px - old_scroll_y).max(0.0);
    clamp(new.rows[new_row].y_px - above)
}

/// The one tile that is the grid's tab stop (RFC 042 § 5.2): the tile that last had focus while it
/// is still in the layout, otherwise the first tile of the row at `scroll_row` (the first row in
/// view, see [`first_visible_row`]; clamped). `None` only for a layout without rows.
pub fn tab_stop_page(
    layout: &TileLayout,
    focused: Option<PageIndex>,
    scroll_row: usize,
) -> Option<PageIndex> {
    if let Some(page) = focused.filter(|&p| locate(&layout.rows, p).is_some()) {
        return Some(page);
    }
    let row = scroll_row.min(layout.rows.len().saturating_sub(1));
    layout
        .rows
        .get(row)
        .and_then(|row| row.tile_indices.first().copied())
}

/// The page a key moves **from** (the visible-anchor rule, RFC 042 § 5.2): `current` while any part
/// of its row is in view, otherwise the first tile in view, so that after the wheel has scrolled
/// the grid away from the focused tile the view does not jump back to it.
pub fn anchor_page(
    layout: &TileLayout,
    current: PageIndex,
    scroll_y: f32,
    viewport_height_px: f32,
) -> PageIndex {
    match locate(&layout.rows, current) {
        Some((row, _)) if row_in_view(&layout.rows[row], scroll_y, viewport_height_px) => current,
        _ => first_visible_page(layout, scroll_y).unwrap_or(current),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod anchor_tests;
