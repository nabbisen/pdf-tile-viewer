//! Stepping through the matches of a finished search (RFC 050 § 5.1, § 5.4, § 5.5).
//!
//! Pure: the app reads the results, the scroll offset and where the matches are on screen, asks
//! these functions which match is next and where the view must go, and does it. A match is named by
//! its page and its index on that page, counted the way the engine counts: **every** match, also one
//! whose highlight rectangles could not be converted (it keeps its count and has no highlight).
//! The order is the order of `SearchResultSet::pages` (the engine reports them in page order), then
//! the index. Totals and positions come from the per-page counts only, never from the highlights.

use crate::document::PageIndex;
use crate::geometry::{PageRect, bounding_rect};

use super::{PageHighlightSet, SearchResultSet};

/// The `index`-th match on `page`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MatchRef {
    pub page: PageIndex,
    pub index: usize,
}

/// Which way a step goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Next,
    Previous,
}

/// Whether a step crossed the end of the document and continued at the other end (the message
/// "Reached the end, continued from the start" is shown for `Yes`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wrapped {
    No,
    Yes,
}

/// The pages that hold at least one match, in result order, with their counts.
fn pages_with_matches(results: &SearchResultSet) -> impl Iterator<Item = (PageIndex, usize)> + '_ {
    results
        .pages
        .iter()
        .filter(|summary| summary.match_count > 0)
        .map(|summary| (summary.page_index, summary.match_count))
}

/// Every match, in document order.
fn all_matches(results: &SearchResultSet) -> impl Iterator<Item = MatchRef> + '_ {
    pages_with_matches(results)
        .flat_map(|(page, count)| (0..count).map(move |index| MatchRef { page, index }))
}

/// How many matches the results hold (the sum of the per-page counts).
pub fn match_total(results: &SearchResultSet) -> usize {
    pages_with_matches(results).map(|(_, count)| count).sum()
}

/// The first match of the document, if there is any.
pub fn first_match(results: &SearchResultSet) -> Option<MatchRef> {
    all_matches(results).next()
}

/// The last match of the document, if there is any.
pub fn last_match(results: &SearchResultSet) -> Option<MatchRef> {
    pages_with_matches(results)
        .last()
        .map(|(page, count)| MatchRef {
            page,
            index: count - 1,
        })
}

/// `(number, total)` of `m`, the number counted from 1 ("3 of 12"). `None` when `m` is not one of
/// the matches of these results.
pub fn match_position(results: &SearchResultSet, m: MatchRef) -> Option<(usize, usize)> {
    let mut before = 0;
    for (page, count) in pages_with_matches(results) {
        if page == m.page {
            return (m.index < count).then(|| (before + m.index + 1, match_total(results)));
        }
        before += count;
    }
    None
}

/// The match after `current` in document order, if it is not the last one.
fn after(results: &SearchResultSet, current: MatchRef) -> Option<MatchRef> {
    let mut found_page = false;
    for (page, count) in pages_with_matches(results) {
        if found_page {
            return Some(MatchRef { page, index: 0 });
        }
        if page == current.page {
            if current.index + 1 < count {
                return Some(MatchRef {
                    page,
                    index: current.index + 1,
                });
            }
            found_page = true;
        }
    }
    None
}

/// The match before `current` in document order, if it is not the first one.
fn before(results: &SearchResultSet, current: MatchRef) -> Option<MatchRef> {
    let mut previous_page: Option<(PageIndex, usize)> = None;
    for (page, count) in pages_with_matches(results) {
        if page == current.page {
            if current.index > 0 {
                return Some(MatchRef {
                    page,
                    index: current.index - 1,
                });
            }
            return previous_page.map(|(page, count)| MatchRef {
                page,
                index: count - 1,
            });
        }
        previous_page = Some((page, count));
    }
    None
}

/// The match one step from `current`. At an end it continues at the other end and says so
/// (`Wrapped::Yes`); with a single match it stays on that match, also `Yes`. Without a current match
/// (`None`, or one that is not in these results) `Next` gives the first and `Previous` the last
/// match, not wrapped. `None` only when the results hold no match at all.
pub fn match_step(
    results: &SearchResultSet,
    current: Option<MatchRef>,
    direction: Direction,
) -> Option<(MatchRef, Wrapped)> {
    let first = first_match(results)?;
    let last = last_match(results)?;
    let Some(current) = current.filter(|m| match_position(results, *m).is_some()) else {
        return Some(match direction {
            Direction::Next => (first, Wrapped::No),
            Direction::Previous => (last, Wrapped::No),
        });
    };
    Some(match direction {
        Direction::Next => {
            after(results, current).map_or((first, Wrapped::Yes), |m| (m, Wrapped::No))
        }
        Direction::Previous => {
            before(results, current).map_or((last, Wrapped::Yes), |m| (m, Wrapped::No))
        }
    })
}

/// Where a **new search** starts (RFC 050 § 5.4): the first match, in document order, that is not
/// entirely above the top of the view, i.e. whose bottom edge is at or below `view_top_y`.
/// `bottom_of` gives that bottom edge for a match, in the same coordinates as `view_top_y` (for a match
/// without a rectangle: the bottom of its tile). If every match is above the view, the first match
/// of the document, `Wrapped::Yes`. A bottom edge that is not a number counts as "above". `None`
/// only when the results hold no match.
pub fn match_start(
    results: &SearchResultSet,
    view_top_y: f32,
    bottom_of: impl Fn(MatchRef) -> f32,
) -> Option<(MatchRef, Wrapped)> {
    let first = first_match(results)?;
    Some(
        all_matches(results)
            .find(|m| bottom_of(*m) >= view_top_y)
            .map_or((first, Wrapped::Yes), |m| (m, Wrapped::No)),
    )
}

/// Where `Previous` goes when there is no current match (RFC 050 § 5.4): the match just before the
/// one a new search would select. When that is the first match, the last match of the document, with
/// `Wrapped::Yes`. When **every** match is above the view, the last match is the one just before
/// the view and nothing wrapped: `Wrapped::No`.
pub fn match_before_start(
    results: &SearchResultSet,
    view_top_y: f32,
    bottom_of: impl Fn(MatchRef) -> f32,
) -> Option<(MatchRef, Wrapped)> {
    let (start, wrapped) = match_start(results, view_top_y, bottom_of)?;
    let last = last_match(results)?;
    if wrapped == Wrapped::Yes {
        return Some((last, Wrapped::No));
    }
    Some(before(results, start).map_or((last, Wrapped::Yes), |m| (m, Wrapped::No)))
}

/// The rectangle of match `index` on a page: the bounding box of its highlight rectangles (a match
/// that wraps over lines has several). `None` when the page has no highlight for it.
pub fn match_rect(highlights: &PageHighlightSet, index: usize) -> Option<PageRect> {
    let rects: Vec<PageRect> = highlights
        .highlights
        .iter()
        .filter(|highlight| highlight.match_index == index)
        .flat_map(|highlight| highlight.page_rects.iter().copied())
        .collect();
    bounding_rect(&rects)
}

/// Whether `Enter` in the search field may start (or advance) a search (RFC 050 § 5.5): not while an
/// input method owns the key. The key event's own `is_composing` flag is the signal; the other
/// signature of a key the input method has handled (`keyCode` 229, which WebKit puts on the
/// confirming `Enter`) is removed before the app sees the event (a capture-phase listener installed
/// on the field), so no state is kept between events.
pub fn should_submit(is_composing: bool) -> bool {
    !is_composing
}

#[cfg(test)]
mod tests;
