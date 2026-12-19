use std::time::SystemTime;

use super::*;
use domain::document::{DocumentGeneration, DocumentId, PageIndex};
use domain::search::{
    MatchRef, PageSearchSummary, SearchHighlightSet, SearchQuery, SearchResultSet,
};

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

fn state(
    pages: &[(usize, usize)],
    current: Option<MatchRef>,
    wrapped: Option<Direction>,
) -> SearchState {
    SearchState::Results {
        results: results(pages),
        highlights: SearchHighlightSet {
            document_id: DocumentId(1),
            generation: DocumentGeneration(0),
            query: SearchQuery::plain("word"),
            pages: Vec::new(),
        },
        current,
        wrapped,
    }
}

fn at(page: usize, index: usize) -> Option<MatchRef> {
    Some(MatchRef {
        page: PageIndex(page),
        index,
    })
}

#[test]
fn the_position_status_is_match_n_of_m_and_the_page() {
    assert_eq!(
        position_status(Locale::En, 3, 12, 5, None),
        "Match 3 of 12 \u{2014} page 5"
    );
    assert_eq!(
        position_status(Locale::Ja, 3, 12, 5, None),
        "12 件中 3 件目 \u{2014} ページ 5"
    );
}

#[test]
fn at_an_end_the_status_says_where_the_search_continued() {
    assert_eq!(
        position_status(Locale::En, 1, 12, 1, Some(Direction::Next)),
        "Match 1 of 12 \u{2014} page 1. Reached the end, continued from the start."
    );
    assert_eq!(
        position_status(Locale::En, 12, 12, 9, Some(Direction::Previous)),
        "Match 12 of 12 \u{2014} page 9. Reached the start, continued from the end."
    );
    assert_eq!(
        position_status(Locale::Ja, 1, 12, 1, Some(Direction::Next)),
        "12 件中 1 件目 \u{2014} ページ 1。最後まで到達したため、先頭から続けます。"
    );
    assert_eq!(
        position_status(Locale::Ja, 12, 12, 9, Some(Direction::Previous)),
        "12 件中 12 件目 \u{2014} ページ 9。先頭まで到達したため、最後から続けます。"
    );
}

#[test]
fn before_any_move_the_status_is_the_summary_with_its_plural() {
    let one = state(&[(0, 1)], None, None);
    let many = state(&[(0, 5), (3, 7)], None, None);
    assert_eq!(
        status_text(Locale::En, &one, false).as_deref(),
        Some("1 match found / 1p")
    );
    assert_eq!(
        status_text(Locale::En, &many, false).as_deref(),
        Some("12 matches found / 2p")
    );
    assert_eq!(
        status_text(Locale::Ja, &one, false).as_deref(),
        Some("1 件一致 / 1ページ")
    );
    assert_eq!(
        status_text(Locale::Ja, &many, false).as_deref(),
        Some("12 件一致 / 2ページ")
    );
}

#[test]
fn after_a_move_the_status_is_the_position_of_the_current_match() {
    // pages 1 (5 matches) and 4 (7 matches): the third match of page 4 is number 8 of 12
    let moved = state(&[(0, 5), (3, 7)], at(3, 2), None);
    assert_eq!(
        status_text(Locale::En, &moved, false).as_deref(),
        Some("Match 8 of 12 \u{2014} page 4")
    );
    assert_eq!(
        status_text(Locale::Ja, &moved, false).as_deref(),
        Some("12 件中 8 件目 \u{2014} ページ 4")
    );
    let wrapped = state(&[(0, 5), (3, 7)], at(0, 0), Some(Direction::Next));
    assert!(
        status_text(Locale::En, &wrapped, false)
            .unwrap()
            .ends_with("continued from the start.")
    );
}

#[test]
fn a_current_match_that_is_not_in_the_results_shows_the_summary() {
    let stale = state(&[(0, 5)], at(8, 0), None);
    assert_eq!(
        status_text(Locale::En, &stale, false).as_deref(),
        Some("5 matches found / 1p")
    );
}

#[test]
fn the_other_states_keep_their_status_texts() {
    let q = SearchQuery::plain("word");
    assert_eq!(status_text(Locale::En, &SearchState::Idle, false), None);
    assert_eq!(
        status_text(Locale::En, &SearchState::Searching, false).as_deref(),
        Some("Searching\u{2026}")
    );
    assert_eq!(
        status_text(Locale::En, &SearchState::NoResults { query: q }, false).as_deref(),
        Some("No matches found.")
    );
    assert_eq!(
        status_text(Locale::En, &SearchState::QueryTooShort, false).as_deref(),
        Some("Enter at least 2 characters.")
    );
    assert_eq!(
        status_text(Locale::Ja, &SearchState::Searching, false).as_deref(),
        Some("検索中…")
    );
}

#[test]
fn next_without_results_says_there_is_nothing_to_move_through() {
    assert_eq!(
        status_text(Locale::En, &SearchState::Idle, true).as_deref(),
        Some("There are no search results to move through yet.")
    );
    assert_eq!(
        status_text(Locale::Ja, &SearchState::Idle, true).as_deref(),
        Some("移動できる検索結果がまだありません。")
    );
    // with a state that already says so, the hint adds nothing
    assert_eq!(
        status_text(
            Locale::En,
            &SearchState::NoResults {
                query: SearchQuery::plain("word")
            },
            true
        )
        .as_deref(),
        Some("No matches found.")
    );
}
