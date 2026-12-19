//! Taking the view to a search match (RFC 050 § 5.4): which match, and where the grid must scroll.
//!
//! Pure planning on top of the domain functions: the viewer reads the scroll offset and the sizes
//! from the scroller, asks [`plan_move`] and does what the plan says. Nothing here moves the focus.

use std::collections::HashMap;

use domain::document::{PageDescriptor, PageIndex};
use domain::layout::{PageTileLayout, RectPx, TileLayout, page_rect_to_grid_rect};
use domain::scrolling::{ScrollPoint, ScrollSize, match_scroll_target};
use domain::search::{
    Direction, MatchRef, PageHighlightSet, SearchResultSet, Wrapped, match_before_start,
    match_position, match_rect, match_start, match_step,
};

use crate::state::SearchMove;

/// Everything a move needs, read from the state and the scroller.
pub struct MoveInput<'a> {
    pub results: &'a SearchResultSet,
    pub highlights: &'a [PageHighlightSet],
    pub descriptors: &'a [PageDescriptor],
    pub layout: &'a TileLayout,
    pub current: Option<MatchRef>,
    pub request: SearchMove,
    pub offset: ScrollPoint,
    pub viewport: ScrollSize,
    pub content: ScrollSize,
}

/// What to do for a move: the match that becomes current, the end of the document it wrapped over
/// (for the end message), and the scroll offset that shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovePlan {
    pub target: MatchRef,
    pub wrapped: Option<Direction>,
    pub scroll_to: ScrollPoint,
}

/// The plan for `input.request`, or `None` when the results hold no match.
pub fn plan_move(input: &MoveInput<'_>) -> Option<MovePlan> {
    let tiles: HashMap<PageIndex, &PageTileLayout> = input
        .layout
        .tiles
        .iter()
        .map(|tile| (tile.page_index, tile))
        .collect();
    let descriptors: HashMap<PageIndex, &PageDescriptor> = input
        .descriptors
        .iter()
        .map(|page| (page.page_index, page))
        .collect();
    let sets: HashMap<PageIndex, &PageHighlightSet> = input
        .highlights
        .iter()
        .map(|set| (set.page_index, set))
        .collect();
    // The match's rectangle in grid coordinates; a match without a highlight takes its tile's.
    let grid_rect = |m: MatchRef| -> Option<RectPx> {
        let tile = tiles.get(&m.page)?;
        let rect = sets
            .get(&m.page)
            .and_then(|set| match_rect(set, m.index))
            .zip(descriptors.get(&m.page));
        Some(match rect {
            Some((rect, descriptor)) => page_rect_to_grid_rect(descriptor, rect, tile),
            None => tile.image_rect_px,
        })
    };
    // A match whose tile is unknown counts as "above": it never wins the start rule.
    let bottom_of = |m: MatchRef| grid_rect(m).map_or(f32::NAN, |rect| rect.y + rect.height);

    let current = input
        .current
        .filter(|m| match_position(input.results, *m).is_some());
    let (target, wrapped) = match (input.request, current) {
        (SearchMove::FromView | SearchMove::Step(Direction::Next), None) => {
            match_start(input.results, input.offset.y, bottom_of)?
        }
        (SearchMove::Step(Direction::Previous), None) => {
            match_before_start(input.results, input.offset.y, bottom_of)?
        }
        (SearchMove::FromView, Some(_)) => match_start(input.results, input.offset.y, bottom_of)?,
        (SearchMove::Step(direction), Some(current)) => {
            match_step(input.results, Some(current), direction)?
        }
    };
    let direction = match input.request {
        SearchMove::FromView => Direction::Next,
        SearchMove::Step(direction) => direction,
    };
    let scroll_to = grid_rect(target).map_or(input.offset, |rect| {
        match_scroll_target(
            rect,
            ScrollPoint::default(),
            input.offset,
            input.viewport,
            input.content,
        )
    });
    Some(MovePlan {
        target,
        wrapped: (wrapped == Wrapped::Yes).then_some(direction),
        scroll_to,
    })
}

#[cfg(test)]
mod tests;
