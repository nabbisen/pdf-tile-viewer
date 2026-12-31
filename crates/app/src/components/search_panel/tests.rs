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

fn searching() -> SearchState {
    SearchState::Searching {
        job: domain::search::SearchJobId(1),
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
        status_text(Locale::En, &searching(), false).as_deref(),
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
        status_text(Locale::Ja, &searching(), false).as_deref(),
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

// ---- the status paragraph is a new node per announcement (RFC 050 § 5.3) ---------------------------------
//
// The web view tells assistive technology when a node appears, not when the text of an existing node is
// replaced. The status line's paragraph is keyed by a counter; these tests render `StatusLine` and look at
// the edits the renderer makes.

use dioxus::core::Mutation;
use std::cell::{Cell, RefCell};

thread_local! {
    static SEQ: Cell<u64> = const { Cell::new(1) };
    static TEXT: RefCell<Option<String>> = const { RefCell::new(None) };
    static NO_RESULTS: Cell<bool> = const { Cell::new(false) };
}

#[component]
fn StatusHarness() -> Element {
    let seq = SEQ.with(Cell::get);
    let text = TEXT.with(|t| t.borrow().clone());
    let no_results = NO_RESULTS.with(Cell::get);
    rsx! { StatusLine { text, no_results, seq } }
}

/// A rendered status line, and what the renderer does when it is rendered again.
struct Rendered {
    dom: VirtualDom,
}

impl Rendered {
    fn new(seq: u64, text: &str) -> Self {
        SEQ.with(|s| s.set(seq));
        TEXT.with(|t| *t.borrow_mut() = Some(text.to_string()));
        let mut dom = VirtualDom::new(StatusHarness);
        let _ = dom.rebuild_to_vec();
        Self { dom }
    }

    /// Renders again with `seq` and `text`; the edits that followed.
    fn render(&mut self, seq: u64, text: &str) -> Vec<Mutation> {
        self.render_styled(seq, text, false)
    }

    /// The same, with the paragraph's `no_results` styling chosen.
    fn render_styled(&mut self, seq: u64, text: &str, no_results: bool) -> Vec<Mutation> {
        NO_RESULTS.with(|n| n.set(no_results));
        SEQ.with(|s| s.set(seq));
        TEXT.with(|t| *t.borrow_mut() = Some(text.to_string()));
        self.dom.mark_dirty(ScopeId::APP);
        self.dom.render_immediate_to_vec().edits
    }
}

fn creates_a_node(edits: &[Mutation]) -> bool {
    edits.iter().any(|edit| {
        matches!(
            edit,
            Mutation::LoadTemplate { .. } | Mutation::ReplaceWith { .. }
        )
    })
}

fn replaces_text(edits: &[Mutation]) -> bool {
    edits
        .iter()
        .any(|edit| matches!(edit, Mutation::SetText { .. }))
}

#[test]
fn two_moves_with_identical_text_give_a_new_paragraph_each() {
    let mut line = Rendered::new(1, "Match 1 of 1 \u{2014} page 7");
    let edits = line.render(2, "Match 1 of 1 \u{2014} page 7");
    assert!(
        creates_a_node(&edits),
        "a new paragraph is created: {edits:?}"
    );
    assert!(
        !replaces_text(&edits),
        "the text of the old node must not just be replaced: {edits:?}"
    );
    let again = line.render(3, "Match 1 of 1 \u{2014} page 7");
    assert!(
        creates_a_node(&again) && !replaces_text(&again),
        "{again:?}"
    );
}

#[test]
fn a_render_without_a_move_keeps_the_paragraph_and_says_nothing_again() {
    let mut line = Rendered::new(4, "Match 2 of 5 \u{2014} page 7");
    let edits = line.render(4, "Match 2 of 5 \u{2014} page 7");
    assert!(
        !creates_a_node(&edits) && !replaces_text(&edits),
        "same counter, same text: nothing changes in the page: {edits:?}"
    );
    // A re-render that changes something else about the paragraph (its styling) keeps the node too:
    // only a move (a new counter) makes a new one.
    let styled = line.render_styled(4, "Match 2 of 5 \u{2014} page 7", true);
    assert!(
        !creates_a_node(&styled) && !replaces_text(&styled),
        "the same paragraph, restyled: {styled:?}"
    );
}

#[test]
fn text_that_changes_without_an_announcement_stays_in_the_same_node() {
    // "Searching…" is written without a new counter: it replaces the text quietly (as before).
    let mut line = Rendered::new(5, "Match 2 of 5 \u{2014} page 7");
    let edits = line.render(5, "Searching\u{2026}");
    assert!(
        replaces_text(&edits) && !creates_a_node(&edits),
        "{edits:?}"
    );
}

#[test]
fn each_announcement_counts_one_more() {
    let mut dom = VirtualDom::new(|| rsx! {});
    let _ = dom.rebuild_to_vec();
    let counted = dom.in_scope(ScopeId::APP, || {
        let seq = Signal::new(7u64);
        announce(seq);
        announce(seq);
        *seq.peek()
    });
    assert_eq!(counted, 9);
    let wrapped = dom.in_scope(ScopeId::APP, || {
        let seq = Signal::new(u64::MAX);
        announce(seq);
        *seq.peek()
    });
    assert_eq!(wrapped, 0, "the counter wraps instead of panicking");
}

// ---- one announcement per action (RFC 050 § 5.3) ---------------------------------------------------------
//
// The writes an action makes, replayed through the panel's own rule (`announces` for a state write, one more
// for the move that follows a search or a step), rendered one after another: the number of NEW paragraph
// nodes is the number of announcements a screen reader can get (the web view tells it when a node appears).

enum Write {
    /// The panel writes a search state.
    State(SearchState),
    /// The viewer took the view to a match and wrote the position (always announced).
    Move(SearchState),
    /// The progress of a running search, written quietly in place: `(done, total)` (RFC 049).
    Progress(usize, usize),
}

/// Replays `writes` from a status line that shows `start_text` with counter 5; the new nodes it created.
fn new_nodes(start_text: &str, step_hint: bool, writes: Vec<Write>) -> usize {
    let mut seq = 5u64;
    let mut line = Rendered::new(seq, start_text);
    let mut created = 0;
    if step_hint {
        seq = after_move(seq);
        let edits = line.render(
            seq,
            &status_text(Locale::En, &SearchState::Idle, true).unwrap_or_default(),
        );
        created += edits
            .iter()
            .filter(|e| matches!(e, Mutation::LoadTemplate { .. }))
            .count();
    }
    for write in writes {
        let state = match write {
            Write::State(state) => {
                seq = after_write(seq, &state);
                state
            }
            Write::Move(state) => {
                seq = after_move(seq);
                state
            }
            Write::Progress(done, total) => {
                let edits = line.render(seq, &progress_text(Locale::En, done, total));
                created += edits
                    .iter()
                    .filter(|e| matches!(e, Mutation::LoadTemplate { .. }))
                    .count();
                continue;
            }
        };
        let text = status_text(Locale::En, &state, false).unwrap_or_default();
        let edits = line.render(seq, &text);
        created += edits
            .iter()
            .filter(|e| matches!(e, Mutation::LoadTemplate { .. }))
            .count();
    }
    created
}

fn no_matches() -> SearchState {
    SearchState::NoResults {
        query: SearchQuery::plain("word"),
    }
}

#[test]
fn which_state_writes_announce() {
    assert!(
        !announces(&SearchState::Idle),
        "Clear only empties the line"
    );
    assert!(!announces(&searching()), "Searching is quiet");
    assert!(
        !announces(&state(&[(6, 11)], None, None)),
        "a search with results: the move after it announces"
    );
    assert!(announces(&no_matches()));
    assert!(announces(&SearchState::QueryTooShort));
    assert!(announces(&SearchState::Failed(
        MessageKey::EngineUnavailableTitle
    )));
}

#[test]
fn a_new_search_with_results_makes_exactly_one_new_paragraph() {
    for start in ["", "Match 3 of 12 \u{2014} page 5"] {
        let sequence = vec![
            Write::State(searching()),
            Write::State(state(&[(6, 11)], None, None)),
            Write::Move(state(&[(6, 11)], at(6, 0), None)),
        ];
        assert_eq!(new_nodes(start, false, sequence), 1, "from '{start}'");
    }
}

#[test]
fn a_search_without_results_a_short_query_and_a_failure_make_one_paragraph_each() {
    assert_eq!(
        new_nodes(
            "",
            false,
            vec![Write::State(searching()), Write::State(no_matches())]
        ),
        1
    );
    assert_eq!(
        new_nodes("", false, vec![Write::State(SearchState::QueryTooShort)]),
        1
    );
    assert_eq!(
        new_nodes(
            "",
            false,
            vec![
                Write::State(searching()),
                Write::State(SearchState::Failed(MessageKey::EngineUnavailableTitle)),
            ]
        ),
        1
    );
}

#[test]
fn a_step_a_wrap_and_a_hint_make_one_paragraph_each_and_clear_makes_none() {
    let shown = "Match 1 of 11 \u{2014} page 7";
    assert_eq!(
        new_nodes(
            shown,
            false,
            vec![Write::Move(state(&[(6, 11)], at(6, 1), None))]
        ),
        1,
        "a step"
    );
    assert_eq!(
        new_nodes(
            shown,
            false,
            vec![Write::Move(state(
                &[(6, 11)],
                at(6, 0),
                Some(Direction::Next)
            ))]
        ),
        1,
        "a wrap"
    );
    assert_eq!(
        new_nodes("", true, vec![]),
        1,
        "next with nothing to step through"
    );
    assert_eq!(
        new_nodes(shown, false, vec![Write::State(SearchState::Idle)]),
        0,
        "Clear only empties the line"
    );
}

#[test]
fn the_paragraph_exists_before_its_first_text() {
    // The status line with no text still has its paragraph (empty): the first text replaces text in a
    // node that is already there instead of creating the node, which would announce by itself.
    SEQ.with(|s| s.set(1));
    TEXT.with(|t| *t.borrow_mut() = None);
    NO_RESULTS.with(|n| n.set(false));
    let mut dom = VirtualDom::new(StatusHarness);
    let _ = dom.rebuild_to_vec();
    TEXT.with(|t| *t.borrow_mut() = Some("11 matches found / 1p".to_string()));
    dom.mark_dirty(ScopeId::APP);
    let edits = dom.render_immediate_to_vec().edits;
    assert!(
        replaces_text(&edits) && !creates_a_node(&edits),
        "the first text goes into the existing paragraph: {edits:?}"
    );
}

// ── RFC 049: progress, Stop, the stopped message ─────────────────────────────────────────────────────────

fn stopped(done: usize, total: usize) -> SearchState {
    SearchState::Stopped {
        pages_done: done,
        pages_total: total,
    }
}

#[test]
fn the_progress_and_the_stopped_texts_are_the_words_of_the_rfc() {
    assert_eq!(
        progress_text(Locale::En, 340, 1000),
        "Searching\u{2026} 340 of 1000 pages"
    );
    assert_eq!(
        progress_text(Locale::Ja, 340, 1000),
        "検索中… 1000 ページ中 340 ページ"
    );
    assert_eq!(
        stopped_text(Locale::En, 340, 1000),
        "Search stopped at page 340 of 1000"
    );
    assert_eq!(
        stopped_text(Locale::Ja, 340, 1000),
        "検索を停止しました（1000 ページ中 340 ページ目まで）"
    );
    // stopped before one page was done: no "page 0 of 1000"
    assert_eq!(stopped_text(Locale::En, 0, 1000), "Search stopped");
    assert_eq!(stopped_text(Locale::Ja, 0, 1000), "検索を停止しました");
    assert_eq!(t(Locale::En, MessageKey::SearchStop), "Stop");
    assert_eq!(t(Locale::Ja, MessageKey::SearchStop), "停止");
}

#[test]
fn a_stopped_search_has_a_status_text_and_no_results() {
    let state = stopped(340, 1000);
    assert_eq!(
        status_text(Locale::En, &state, false).as_deref(),
        Some("Search stopped at page 340 of 1000")
    );
    assert!(!matches!(state, SearchState::Results { .. }), "no results");
    assert!(
        running_job(&state).is_none(),
        "a stopped search is not running"
    );
    assert!(running_job(&searching()).is_some());
    assert!(running_job(&SearchState::Idle).is_none());
}

#[test]
fn only_the_stopped_message_is_an_announcement_of_the_running_search() {
    assert!(!announces(&searching()), "starting is quiet");
    assert!(announces(&stopped(5, 10)), "the stop is announced");
}

#[test]
fn progress_is_written_quietly_and_the_end_is_announced_once() {
    // A search that runs through twenty progress updates and ends with its results: one paragraph, from
    // the move to the first match (as before), none from the progress.
    let mut writes = vec![Write::State(searching())];
    writes.extend((1..=20).map(|n| Write::Progress(n * 50, 1000)));
    writes.push(Write::State(state(&[(6, 11)], None, None)));
    writes.push(Write::Move(state(&[(6, 11)], at(6, 0), None)));
    assert_eq!(new_nodes("", false, writes), 1);
}

#[test]
fn a_stopped_search_makes_exactly_one_new_paragraph_whatever_the_progress_did() {
    for ticks in [0usize, 1, 7, 30] {
        for start in ["", "12 matches found / 2p"] {
            let mut writes = vec![Write::State(searching())];
            writes.extend((1..=ticks).map(|n| Write::Progress(n * 10, 1000)));
            writes.push(Write::State(stopped(ticks * 10, 1000)));
            assert_eq!(
                new_nodes(start, false, writes),
                1,
                "{ticks} ticks from '{start}'"
            );
        }
    }
}

#[test]
fn a_progress_line_never_claims_more_than_the_total() {
    // The engine's numbers are honest (tested there); the text only prints them. A line for the last
    // unit of a job that is not finished reads below 100 %.
    assert_eq!(
        progress_text(Locale::En, 999, 1000),
        "Searching\u{2026} 999 of 1000 pages"
    );
}

// ── RFC 049 follow-up: Zen stops a running search with a message ────────────────────────────────────────

#[test]
fn zen_mid_search_yields_the_stopped_state_with_no_numbers_and_names_the_job() {
    let (job, next) = run::zen_stop(&searching()).expect("a running search is stopped by Zen");
    assert_eq!(job, domain::search::SearchJobId(1), "the job to cancel");
    assert!(
        matches!(
            next,
            SearchState::Stopped {
                pages_done: 0,
                pages_total: 0
            }
        ),
        "Stopped, not Idle and not Searching"
    );
    assert!(
        running_job(&next).is_none(),
        "nothing is waiting for a job any more"
    );
    assert_eq!(
        status_text(Locale::En, &next, false).as_deref(),
        Some("Search stopped"),
        "the line the panel shows when it returns: no page numbers (the viewer does not know them)"
    );
    assert_eq!(
        status_text(Locale::Ja, &next, false).as_deref(),
        Some("検索を停止しました")
    );
}

#[test]
fn zen_leaves_everything_that_is_not_a_running_search_alone() {
    for state in [
        SearchState::Idle,
        state(&[(0, 2)], None, None),
        no_matches(),
        stopped(340, 1000),
        SearchState::QueryTooShort,
        SearchState::Failed(MessageKey::EngineUnavailableTitle),
    ] {
        assert!(
            run::zen_stop(&state).is_none(),
            "Zen must not touch {state:?}"
        );
    }
}

#[test]
fn the_zen_stop_is_not_an_announcement_of_its_own_and_a_return_does_not_repeat_it() {
    // The viewer writes the state without the panel's counter (the panel is not on screen). When the panel is
    // mounted again its status paragraph is keyed by the unchanged counter and mounts with its text: a
    // live region that appears with content is not announced; nothing bumps the counter on a return.
    let (_, next) = run::zen_stop(&searching()).unwrap();
    assert!(
        announces(&next),
        "the panel's own Stop announces; the Zen path simply never calls it"
    );
    assert_eq!(after_write(7, &SearchState::Idle), 7);
}
