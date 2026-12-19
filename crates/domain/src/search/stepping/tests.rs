use std::time::SystemTime;

use crate::document::{DocumentGeneration, DocumentId, PageIndex};
use crate::geometry::PageRect;
use crate::search::*;

/// Results with the given `(page, match count)` pairs, in the given order.
fn results(pages: &[(usize, usize)]) -> SearchResultSet {
    SearchResultSet {
        document_id: DocumentId(1),
        generation: DocumentGeneration(0),
        query: SearchQuery::plain("word"),
        pages: pages
            .iter()
            .map(|&(page, match_count)| PageSearchSummary {
                page_index: PageIndex(page),
                match_count,
            })
            .collect(),
        total_matches: pages.iter().map(|&(_, count)| count).sum(),
        searched_at: SystemTime::UNIX_EPOCH,
    }
}

fn m(page: usize, index: usize) -> MatchRef {
    MatchRef {
        page: PageIndex(page),
        index,
    }
}

/// Pages 1, 5 and 8 (zero-based 0, 4, 7) with 2, 1 and 3 matches: six in all.
fn three_pages() -> SearchResultSet {
    results(&[(0, 2), (4, 1), (7, 3)])
}

const SHAPES: [&[(usize, usize)]; 6] = [
    &[(0, 1)],                         // one match
    &[(3, 5)],                         // one page
    &[(0, 2), (4, 1), (7, 3)],         // several pages
    &[(0, 1), (1, 1), (2, 1), (3, 1)], // one match per page
    &[(2, 1), (9, 4)],                 // the first match is not on page 1
    &[(0, 3), (5, 0), (6, 2)],         // a listed page without a match
];

#[test]
fn totals_and_ends_come_from_the_page_counts() {
    let r = three_pages();
    assert_eq!(match_total(&r), 6);
    assert_eq!(first_match(&r), Some(m(0, 0)));
    assert_eq!(last_match(&r), Some(m(7, 2)));
    // a page listed with no match is not a place to be: not at the start, not at the end
    let r = results(&[(0, 0), (1, 2), (3, 1), (5, 0)]);
    assert_eq!(match_total(&r), 3);
    assert_eq!(first_match(&r), Some(m(1, 0)));
    assert_eq!(last_match(&r), Some(m(3, 0)));
}

#[test]
fn the_position_counts_matches_on_earlier_pages() {
    let r = three_pages();
    assert_eq!(match_position(&r, m(0, 0)), Some((1, 6)));
    assert_eq!(match_position(&r, m(0, 1)), Some((2, 6)));
    assert_eq!(match_position(&r, m(4, 0)), Some((3, 6)));
    assert_eq!(match_position(&r, m(7, 0)), Some((4, 6)));
    assert_eq!(match_position(&r, m(7, 2)), Some((6, 6)));
}

#[test]
fn a_position_that_is_not_in_the_results_is_none() {
    let r = three_pages();
    assert_eq!(match_position(&r, m(1, 0)), None); // a page without matches
    assert_eq!(match_position(&r, m(0, 2)), None); // one past the page's count
    assert_eq!(match_position(&r, m(99, 0)), None);
    assert_eq!(match_position(&results(&[]), m(0, 0)), None);
}

#[test]
fn next_goes_on_within_a_page_and_across_pages() {
    let r = three_pages();
    let next = |from| match_step(&r, Some(from), Direction::Next);
    assert_eq!(next(m(0, 0)), Some((m(0, 1), Wrapped::No)));
    assert_eq!(next(m(0, 1)), Some((m(4, 0), Wrapped::No)));
    assert_eq!(next(m(4, 0)), Some((m(7, 0), Wrapped::No)));
    assert_eq!(next(m(7, 1)), Some((m(7, 2), Wrapped::No)));
}

#[test]
fn previous_goes_back_within_a_page_and_across_pages() {
    let r = three_pages();
    let prev = |from| match_step(&r, Some(from), Direction::Previous);
    assert_eq!(prev(m(7, 2)), Some((m(7, 1), Wrapped::No)));
    assert_eq!(prev(m(7, 0)), Some((m(4, 0), Wrapped::No)));
    assert_eq!(prev(m(4, 0)), Some((m(0, 1), Wrapped::No)));
    assert_eq!(prev(m(0, 1)), Some((m(0, 0), Wrapped::No)));
}

#[test]
fn the_ends_wrap_and_say_so() {
    let r = three_pages();
    assert_eq!(
        match_step(&r, Some(m(7, 2)), Direction::Next),
        Some((m(0, 0), Wrapped::Yes))
    );
    assert_eq!(
        match_step(&r, Some(m(0, 0)), Direction::Previous),
        Some((m(7, 2), Wrapped::Yes))
    );
}

#[test]
fn one_match_stays_on_that_match_and_counts_as_a_wrap() {
    let r = results(&[(3, 1)]);
    for direction in [Direction::Next, Direction::Previous] {
        assert_eq!(
            match_step(&r, Some(m(3, 0)), direction),
            Some((m(3, 0), Wrapped::Yes)),
            "{direction:?}"
        );
    }
}

#[test]
fn without_a_current_match_next_is_the_first_and_previous_the_last() {
    let r = three_pages();
    assert_eq!(
        match_step(&r, None, Direction::Next),
        Some((m(0, 0), Wrapped::No))
    );
    assert_eq!(
        match_step(&r, None, Direction::Previous),
        Some((m(7, 2), Wrapped::No))
    );
}

#[test]
fn a_current_match_that_is_not_in_the_results_is_treated_as_none() {
    let r = three_pages();
    for stale in [m(1, 0), m(0, 5), m(99, 99)] {
        assert_eq!(
            match_step(&r, Some(stale), Direction::Next),
            Some((m(0, 0), Wrapped::No)),
            "{stale:?}"
        );
        assert_eq!(
            match_step(&r, Some(stale), Direction::Previous),
            Some((m(7, 2), Wrapped::No)),
            "{stale:?}"
        );
    }
}

#[test]
fn results_without_any_match_give_nothing_and_never_panic() {
    for empty in [results(&[]), results(&[(0, 0), (2, 0)])] {
        assert_eq!(match_total(&empty), 0);
        assert_eq!(first_match(&empty), None);
        assert_eq!(last_match(&empty), None);
        assert_eq!(match_step(&empty, None, Direction::Next), None);
        assert_eq!(match_step(&empty, Some(m(0, 0)), Direction::Previous), None);
        assert_eq!(match_start(&empty, 0.0, |_| 0.0), None);
        assert_eq!(match_before_start(&empty, 0.0, |_| 0.0), None);
    }
}

#[test]
fn a_page_with_matches_but_no_highlights_is_counted_and_visited() {
    // Page 4 holds three matches, but only match 1 could be turned into rectangles (RFC 050 § 2).
    let r = results(&[(0, 1), (4, 3)]);
    let only_the_middle = PageHighlightSet {
        page_index: PageIndex(4),
        highlights: vec![TextHighlight {
            match_index: 1,
            page_rects: vec![PageRect {
                x: 10.0,
                y: 20.0,
                width: 30.0,
                height: 8.0,
            }],
        }],
    };
    let mut at = m(0, 0);
    let mut seen = vec![at];
    for _ in 0..3 {
        at = match_step(&r, Some(at), Direction::Next).unwrap().0;
        seen.push(at);
    }
    assert_eq!(seen, vec![m(0, 0), m(4, 0), m(4, 1), m(4, 2)]);
    assert_eq!(match_position(&r, m(4, 2)), Some((4, 4)));
    assert!(match_rect(&only_the_middle, 0).is_none());
    assert!(match_rect(&only_the_middle, 1).is_some());
    assert!(match_rect(&only_the_middle, 2).is_none());
}

#[test]
fn stepping_next_total_times_visits_every_match_once_and_returns_to_the_start() {
    for shape in SHAPES {
        let r = results(shape);
        let total = match_total(&r);
        let mut every_start: Vec<MatchRef> = Vec::new();
        for &(page, count) in shape {
            every_start.extend((0..count).map(|index| m(page, index)));
        }
        for start in every_start {
            let mut at = start;
            let mut numbers = Vec::new();
            for step in 1..=total {
                let (next, wrapped) = match_step(&r, Some(at), Direction::Next).unwrap();
                let (number, of) = match_position(&r, next).unwrap();
                assert_eq!(of, total);
                numbers.push(number);
                // a wrap happens exactly when the step goes from the last match to the first
                let from_last = match_position(&r, at).unwrap().0 == total;
                assert_eq!(
                    wrapped == Wrapped::Yes,
                    from_last,
                    "{shape:?} {start:?} step {step}"
                );
                at = next;
            }
            assert_eq!(at, start, "{shape:?} from {start:?}");
            numbers.sort_unstable();
            assert_eq!(
                numbers,
                (1..=total).collect::<Vec<_>>(),
                "{shape:?} from {start:?}"
            );
        }
    }
}

#[test]
fn stepping_previous_total_times_visits_every_match_once_and_returns_to_the_start() {
    for shape in SHAPES {
        let r = results(shape);
        let total = match_total(&r);
        let start = last_match(&r).unwrap();
        let mut at = start;
        let mut numbers = Vec::new();
        for _ in 0..total {
            let (prev, wrapped) = match_step(&r, Some(at), Direction::Previous).unwrap();
            numbers.push(match_position(&r, prev).unwrap().0);
            let from_first = match_position(&r, at).unwrap().0 == 1;
            assert_eq!(wrapped == Wrapped::Yes, from_first, "{shape:?}");
            at = prev;
        }
        assert_eq!(at, start, "{shape:?}");
        numbers.sort_unstable();
        assert_eq!(numbers, (1..=total).collect::<Vec<_>>(), "{shape:?}");
    }
}

#[test]
fn next_then_previous_is_the_identity_everywhere() {
    for shape in SHAPES {
        let r = results(shape);
        for &(page, count) in shape {
            for index in 0..count {
                let here = m(page, index);
                let (next, _) = match_step(&r, Some(here), Direction::Next).unwrap();
                let (back, _) = match_step(&r, Some(next), Direction::Previous).unwrap();
                assert_eq!(back, here, "{shape:?} {here:?}");
            }
        }
    }
}

// ── the start of a new search (RFC 050 § 5.4) ────────────────────────────────

/// The bottom edge of match `n` (document order, from 0) is `100 × (n + 1)`: 100, 200, … 600.
fn bottoms(r: &SearchResultSet) -> impl Fn(MatchRef) -> f32 + '_ {
    move |m| 100.0 * match_position(r, m).unwrap().0 as f32
}

#[test]
fn a_new_search_starts_at_the_first_match_that_is_not_entirely_above_the_view() {
    let r = three_pages();
    // view top 0: the first match; 250: the third (bottom 300); a match ending exactly at the top counts
    assert_eq!(
        match_start(&r, 0.0, bottoms(&r)),
        Some((m(0, 0), Wrapped::No))
    );
    assert_eq!(
        match_start(&r, 100.0, bottoms(&r)),
        Some((m(0, 0), Wrapped::No))
    );
    assert_eq!(
        match_start(&r, 100.5, bottoms(&r)),
        Some((m(0, 1), Wrapped::No))
    );
    assert_eq!(
        match_start(&r, 250.0, bottoms(&r)),
        Some((m(4, 0), Wrapped::No))
    );
    assert_eq!(
        match_start(&r, 600.0, bottoms(&r)),
        Some((m(7, 2), Wrapped::No))
    );
}

#[test]
fn when_every_match_is_above_the_view_a_new_search_wraps_to_the_first() {
    let r = three_pages();
    assert_eq!(
        match_start(&r, 600.5, bottoms(&r)),
        Some((m(0, 0), Wrapped::Yes))
    );
    assert_eq!(
        match_start(&r, f32::NAN, bottoms(&r)),
        Some((m(0, 0), Wrapped::Yes))
    );
}

#[test]
fn the_start_rule_walks_the_matches_in_document_order_not_by_position() {
    // Two columns: match 2 (page 5) lies right of match 1 (page 1) at the same height. A later match
    // that is higher on screen than an earlier one does not win: the order of the document does.
    let r = results(&[(0, 1), (1, 1), (2, 1)]);
    let bottom = |m: MatchRef| match m.page.0 {
        0 => 900.0,
        1 => 100.0, // above the view, but after the first in document order
        _ => 500.0,
    };
    assert_eq!(match_start(&r, 400.0, bottom), Some((m(0, 0), Wrapped::No)));
    assert_eq!(
        match_start(&r, 950.0, bottom),
        Some((m(0, 0), Wrapped::Yes))
    );
}

#[test]
fn previous_without_a_current_match_goes_to_the_match_just_before_the_start() {
    let r = three_pages();
    // the start is the third match (view top 250): the one before it is the second
    assert_eq!(
        match_before_start(&r, 250.0, bottoms(&r)),
        Some((m(0, 1), Wrapped::No))
    );
    // across a page edge
    assert_eq!(
        match_before_start(&r, 350.0, bottoms(&r)),
        Some((m(4, 0), Wrapped::No))
    );
}

#[test]
fn previous_when_the_start_is_the_first_match_wraps_to_the_last() {
    let r = three_pages();
    assert_eq!(
        match_before_start(&r, 0.0, bottoms(&r)),
        Some((m(7, 2), Wrapped::Yes))
    );
}

#[test]
fn previous_when_every_match_is_above_the_view_is_the_last_match_and_no_wrap() {
    let r = three_pages();
    assert_eq!(
        match_before_start(&r, 1000.0, bottoms(&r)),
        Some((m(7, 2), Wrapped::No))
    );
}

#[test]
fn one_match_start_and_before_start_are_that_match() {
    let r = results(&[(2, 1)]);
    assert_eq!(match_start(&r, 0.0, |_| 50.0), Some((m(2, 0), Wrapped::No)));
    assert_eq!(
        match_start(&r, 80.0, |_| 50.0),
        Some((m(2, 0), Wrapped::Yes))
    );
    assert_eq!(
        match_before_start(&r, 0.0, |_| 50.0),
        Some((m(2, 0), Wrapped::Yes))
    );
}

// ── the rectangle of a match ─────────────────────────────────────────────────

fn rect(x: f32, y: f32, width: f32, height: f32) -> PageRect {
    PageRect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn a_match_over_two_lines_is_one_bounding_rectangle() {
    let set = PageHighlightSet {
        page_index: PageIndex(0),
        highlights: vec![
            TextHighlight {
                match_index: 0,
                page_rects: vec![rect(10.0, 10.0, 20.0, 5.0)],
            },
            TextHighlight {
                match_index: 1,
                page_rects: vec![rect(400.0, 100.0, 50.0, 6.0), rect(50.0, 112.0, 30.0, 6.0)],
            },
        ],
    };
    assert_eq!(match_rect(&set, 0), Some(rect(10.0, 10.0, 20.0, 5.0)));
    assert_eq!(match_rect(&set, 1), Some(rect(50.0, 100.0, 400.0, 18.0)));
    assert_eq!(match_rect(&set, 2), None);
}

// ── the submit guard (RFC 050 § 5.5) ─────────────────────────────────────────

#[test]
fn enter_submits_only_when_no_composition_is_running_or_has_just_ended() {
    assert!(should_submit(false, false));
    assert!(!should_submit(true, false), "composing");
    assert!(
        !should_submit(false, true),
        "the composition ended in this turn"
    );
    assert!(!should_submit(true, true));
}
