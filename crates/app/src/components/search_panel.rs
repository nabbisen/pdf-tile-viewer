//! Search panel (RFC 010 §7, RFC 050): input, submit/clear, previous/next match, status, matched pages.
//!
//! The panel is toggled by the viewer toolbar. Search runs on the PDF engine
//! worker (non-mutating), returning `SearchResultSet` + `SearchHighlightSet`.
//! Page-level markers are shown immediately; per-tile highlight rects are
//! driven by the `highlights` signal passed back to the caller. Where a match is on screen and how
//! the grid scrolls to it is the viewer's business: the panel asks for a move (`on_move`) and shows
//! the position the viewer wrote into the state.

use dioxus::prelude::*;

use domain::search::{Direction, SearchEvent, SearchRequest, match_position};
use domain::shortcuts::{Dismissal, search_escape};
use pdf_engine::worker::EngineHandle;

use crate::i18n::failure;
use crate::i18n::{Locale, MessageKey, fill, plural, t};
use crate::keys::{install_search_field_guard, search_field_keys};
use crate::state::{SearchMove, SearchState};

pub mod options;
mod run;
use options::{
    SearchOptions, SearchOptionsMemory, SearchOptionsRow, no_matches_text, same_query, summary_note,
};
pub use run::{forget_search, request_stop, running_job, stop_search_for_zen};

#[component]
pub fn SearchPanel(
    engine: EngineHandle,
    session_id: domain::document::DocumentId,
    generation: domain::document::DocumentGeneration,
    search_state: Signal<SearchState>,
    /// Take the view to a match: after a search has finished, and for next / previous.
    on_move: Callback<SearchMove>,
    /// Counts the changes of the status line that are to be heard (RFC 050 § 5.3): see [`announce`].
    status_seq: Signal<u64>,
    on_close: Callback<()>,
) -> Element {
    let locale: Memo<Locale> = use_context();
    // Match case and Whole word (RFC 053): held at the app root, so they outlive this panel.
    let SearchOptionsMemory(options) = use_context();
    let mut input_text = use_signal(|| {
        // Pre-fill if there's an existing confirmed query.
        match &*search_state.read() {
            SearchState::Results { results, .. } => results.query.text.clone(),
            SearchState::NoResults { query, .. } => query.text.clone(),
            _ => String::new(),
        }
    });
    // Next / previous pressed with nothing to step through: the status line says so (RFC 050 § 5.2).
    let mut step_hint = use_signal(|| false);
    let is_running = use_memo(move || running_job(&search_state.read()).is_some());
    // How far the running search is (pages done, pages in all). Only the panel shows it: a change
    // here re-renders the panel, not the viewer (RFC 049 § 5.4: written quietly, ten times a second at most).
    let mut progress: Signal<Option<(usize, usize)>> = use_signal(|| None);

    // A search always starts anew (the Search button, and `Enter` for a changed query). While one
    // runs, a second submit is ignored: it is not queued and not repeated (RFC 050 § 5.6).
    let start_engine = engine.clone();
    let do_search = Callback::new(move |_: ()| {
        if running_job(&search_state.peek()).is_some() {
            return;
        }
        step_hint.set(false);
        let text = input_text.read().trim().to_string();
        let query = options.peek().query(text);
        if !query.is_runnable() {
            // A visible hint instead of doing nothing (RFC 037 § 5.6.6).
            announce_state(search_state, status_seq, SearchState::QueryTooShort);
            return;
        }
        let request = SearchRequest {
            document_id: session_id,
            generation,
            query,
        };
        // The job starts now and the state names it at once, so that a second press finds a running
        // search and Stop, `Escape` and Close find the job to stop (RFC 049 § 9a R1-R3).
        let mut job = start_engine.start_search(request);
        let mine = job.id;
        let ss = search_state;
        progress.set(None);
        announce_state(ss, status_seq, SearchState::Searching { job: mine });
        spawn(async move {
            loop {
                let event = job.events.next().await;
                // Something else took over (Clear, Close, Zen, a new document): this job is not shown.
                if running_job(&ss.peek()) != Some(mine) {
                    return;
                }
                match event {
                    Some(SearchEvent::Progress(p)) => {
                        progress.set(Some((p.pages_done, p.pages_total)));
                    }
                    Some(SearchEvent::Finished { result, .. }) => {
                        match result {
                            Ok(done) => {
                                let (results, highlights) = (done.results, done.highlights);
                                if results.pages.is_empty() {
                                    announce_state(
                                        ss,
                                        status_seq,
                                        SearchState::NoResults {
                                            query: results.query,
                                        },
                                    );
                                } else {
                                    announce_state(
                                        ss,
                                        status_seq,
                                        SearchState::Results {
                                            results,
                                            highlights,
                                            current: None,
                                            wrapped: None,
                                        },
                                    );
                                    // The first match that is not entirely above the view (RFC 050 § 5.4).
                                    on_move.call(SearchMove::FromView);
                                }
                            }
                            Err(e) => announce_state(
                                ss,
                                status_seq,
                                SearchState::Failed(failure::search_failed(&e)),
                            ),
                        }
                        return;
                    }
                    // Stopped (RFC 049 § 9a R4): no results, one message, never an error.
                    Some(SearchEvent::Cancelled {
                        pages_done,
                        pages_total,
                        ..
                    }) => {
                        announce_state(
                            ss,
                            status_seq,
                            SearchState::Stopped {
                                pages_done,
                                pages_total,
                            },
                        );
                        return;
                    }
                    None => {
                        announce_state(
                            ss,
                            status_seq,
                            SearchState::Failed(MessageKey::EngineUnavailableTitle),
                        );
                        return;
                    }
                }
            }
        });
    });

    // Stop: the job is cancelled; its end (`Cancelled`) writes the stopped state and the message.
    let stop_engine = engine.clone();
    let on_stop = Callback::new(move |_: ()| request_stop(&stop_engine, search_state));
    // `Escape` in the field or in the options row: one rule for every place that has focus
    // (RFC 049 § 9a R2): a running search is stopped first, the panel closes only when none runs.
    let on_escape = Callback::new(move |_: ()| {
        match search_escape(running_job(&search_state.peek()).is_some()) {
            Dismissal::StopSearch => on_stop.call(()),
            _ => on_close.call(()),
        }
    });

    let has_results = matches!(*search_state.read(), SearchState::Results { .. });
    let on_step = Callback::new(move |direction: Direction| {
        if matches!(*search_state.peek(), SearchState::Results { .. }) {
            on_move.call(SearchMove::Step(direction));
        } else if running_job(&search_state.peek()).is_some() {
            // Nothing to step through yet, and the status line is busy telling the progress: a press
            // does nothing and says nothing (RFC 049 slice 2).
        } else {
            step_hint.set(true);
            announce(status_seq);
        }
    });
    // `Enter` in the field: an unchanged query with results means next (`Shift+Enter`: previous);
    // anything else is a new search (RFC 050 § 5.2). The key helper has already dropped an `Enter`
    // that belongs to an input method.
    let on_submit = Callback::new(move |backward: bool| {
        if running_job(&search_state.peek()).is_some() {
            return;
        }
        // The query is the text and both options (RFC 053 § 4.2).
        let text = input_text.peek().trim().to_string();
        let current = *options.peek();
        let unchanged = matches!(
            &*search_state.peek(),
            SearchState::Results { results, .. } if same_query(&results.query, &text, current)
        );
        if unchanged {
            on_step.call(if backward {
                Direction::Previous
            } else {
                Direction::Next
            });
        } else {
            do_search.call(());
        }
    });

    let clear_engine = engine.clone();
    let mut do_clear = move || {
        // Clear while a search runs stops it: no work is left whose result would appear later.
        forget_search(&clear_engine, search_state);
        announce_state(search_state, status_seq, SearchState::Idle);
        input_text.set(String::new());
        step_hint.set(false);
    };

    // The status text (results, the position of the current match, no results, searching, short-query
    // hint) and the failure text are separate live regions that exist before their text changes
    // (RFC 037 § 5.6.3).
    let summary = match (&*search_state.read(), *progress.read()) {
        (SearchState::Searching { .. }, Some((done, total))) => {
            Some(progress_text(locale(), done, total))
        }
        (state, _) => status_text(locale(), state, *step_hint.read()),
    };
    let failure_text = match &*search_state.read() {
        SearchState::Failed(key) => Some(t(locale(), *key)),
        _ => None,
    };

    let matched_pages_str = match &*search_state.read() {
        SearchState::Results { results, .. } => {
            let indices: Vec<_> = results.pages.iter().map(|p| p.page_index).collect();
            Some(domain::search::format_matched_pages(&indices))
        }
        _ => None,
    };

    rsx! {
        div { class: "search-panel", role: "search",
            div { class: "search-input-row",
                // While a search runs the field is read-only and says it is busy, never `disabled`:
                // a disabled field drops the keyboard focus in the web view, so `Enter, Enter` could
                // not work (RFC 050 § 5.6).
                input {
                    r#type: "search",
                    class: "search-input",
                    placeholder: t(locale(), MessageKey::SearchPlaceholder),
                    "aria-label": t(locale(), MessageKey::SearchPlaceholder),
                    "aria-busy": if *is_running.read() { "true" } else { "false" },
                    value: "{input_text.read()}",
                    readonly: *is_running.read(),
                    oninput: move |e| input_text.set(e.value()),
                    // Opening the panel puts the cursor in the field (RFC 033 § 5.5), and installs the
                    // guard against an input method's keys on it (RFC 050 § 5.5): the field is created
                    // again whenever the panel is opened.
                    onmounted: move |evt: Event<MountedData>| {
                        install_search_field_guard();
                        spawn(async move {
                            let _ = evt.set_focus(true).await;
                        });
                    },
                    onkeydown: search_field_keys(on_escape, on_submit),
                }
                button {
                    class: "primary search-btn",
                    "aria-disabled": if *is_running.read() { "true" } else { "false" },
                    onclick: {
                        let ds = do_search;
                        move |_| ds.call(())
                    },
                    {t(locale(), MessageKey::SearchButton)}
                }
                // Its own button, always there (no layout jump when a search starts), `aria-disabled` and
                // never `disabled` while none runs: a disabled element drops the focus (RFC 049 § 9a R1).
                button {
                    class: "ghost search-stop-btn",
                    "aria-disabled": if *is_running.read() { "false" } else { "true" },
                    onclick: move |_| on_stop.call(()),
                    {t(locale(), MessageKey::SearchStop)}
                }
                button {
                    class: "ghost",
                    "aria-disabled": if has_results { "false" } else { "true" },
                    onclick: move |_| on_step.call(Direction::Previous),
                    {t(locale(), MessageKey::SearchPreviousMatch)}
                }
                button {
                    class: "ghost",
                    "aria-disabled": if has_results { "false" } else { "true" },
                    onclick: move |_| on_step.call(Direction::Next),
                    {t(locale(), MessageKey::SearchNextMatch)}
                }
                button {
                    class: "ghost",
                    onclick: move |_| do_clear(),
                    {t(locale(), MessageKey::SearchClear)}
                }
                button {
                    class: "ghost icon-btn",
                    "aria-label": t(locale(), MessageKey::CloseSearch),
                    onclick: move |_| on_close.call(()),
                    "×"
                }
            }

            SearchOptionsRow { on_escape, on_submit }

            StatusLine {
                text: summary,
                no_results: matches!(
                    *search_state.read(),
                    SearchState::NoResults { .. } | SearchState::QueryTooShort
                ),
                seq: *status_seq.read(),
            }
            div { class: "search-alert", role: "alert",
                if let Some(text) = failure_text {
                    p { class: "search-summary no-results", "{text}" }
                }
            }
            if let Some(ref pages) = matched_pages_str {
                p { class: "search-pages muted",
                    {t(locale(), MessageKey::SearchPagesPrefix)}
                    " {pages}"
                }
            }
        }
    }
}

/// Something happened that the status line is to tell again (the end of a search without results, a
/// failure, a move, a next / previous with nothing to step through). The paragraph of the status line
/// is keyed by this counter, so each announcement is a **new node** (RFC 050 § 5.3).
pub fn announce(mut seq: Signal<u64>) {
    let next = after_move(*seq.peek());
    seq.set(next);
}

/// The counter after a move (or a hint): always one more, wrapping.
pub fn after_move(seq: u64) -> u64 {
    seq.wrapping_add(1)
}

/// Whether writing `state` is an announcement of its own: **one announcement per action** (RFC 050
/// § 5.3). `Searching` is written quietly (in place), a search **with results** announces nothing itself
/// because the move to its first match, which always follows, announces the position, and `Clear`
/// (`Idle`) only empties the line. The end of a search without results, a too-short query and a
/// failure announce their message.
pub fn announces(state: &SearchState) -> bool {
    !matches!(
        state,
        SearchState::Idle | SearchState::Searching { .. } | SearchState::Results { .. }
    )
}

/// The counter after the panel wrote `state`.
pub fn after_write(seq: u64, state: &SearchState) -> u64 {
    if announces(state) {
        after_move(seq)
    } else {
        seq
    }
}

/// Sets the search state and counts it when it is an announcement ([`after_write`]): the one way the
/// panel writes a search state.
fn announce_state(mut state: Signal<SearchState>, mut seq: Signal<u64>, new: SearchState) {
    let next = after_write(*seq.peek(), &new);
    state.set(new);
    if next != *seq.peek() {
        seq.set(next);
    }
}

/// The status line: a live region that exists before its content changes, holding one paragraph that
/// exists from the moment the panel opens (empty), so that its first text creates no node by itself.
/// The web view emits an accessibility event when a node **appears** and none when the text of an
/// existing node is replaced (measured, RFC 050 follow-up report, Part 3), so the paragraph is keyed
/// by `seq` and is re-created for every announcement, also when the text is the same as before. A
/// re-render with the same `seq` keeps the node (nothing is announced twice); text written without a
/// new `seq` replaces the text quietly.
#[component]
pub fn StatusLine(text: Option<String>, no_results: bool, seq: u64) -> Element {
    let msg = text.unwrap_or_default();
    // A dynamic child of the region, not a part of its template: only then the renderer looks at the
    // key and replaces the node when the key changes.
    let paragraph = rsx! {
        p {
            key: "{seq}",
            class: if no_results { "search-summary no-results" } else { "search-summary" },
            "{msg}"
        }
    };
    rsx! {
        div { class: "search-status", role: "status", "aria-live": "polite", {paragraph} }
    }
}

/// The text of the status line for a state (RFC 037 § 5.6.3, RFC 050 § 5.3): the summary of a finished
/// search ("12 matches found / 4p"), or, once the view has been taken to a match, its position.
/// `step_hint` is set when next / previous was pressed with nothing to step through. `None` = empty.
pub fn status_text(locale: Locale, state: &SearchState, step_hint: bool) -> Option<String> {
    match state {
        SearchState::Idle | SearchState::Failed(_) => {
            step_hint.then(|| t(locale, MessageKey::SearchNothingToStep).to_string())
        }
        SearchState::Searching { .. } => Some(t(locale, MessageKey::Searching).to_string()),
        SearchState::Stopped {
            pages_done,
            pages_total,
        } => Some(stopped_text(locale, *pages_done, *pages_total)),
        SearchState::Results {
            results,
            current,
            wrapped,
            ..
        } => Some(
            match current.and_then(|m| match_position(results, m).map(|position| (m, position))) {
                Some((m, (number, total))) => {
                    position_status(locale, number, total, m.page.display_number(), *wrapped)
                }
                None => {
                    let n = results.total_matches;
                    let p = results.pages.len();
                    let label = plural(
                        locale,
                        n,
                        t(locale, MessageKey::SearchSummaryMatchOne),
                        t(locale, MessageKey::SearchSummaryMatches),
                    );
                    format!(
                        "{n} {label}{} / {p}{}",
                        summary_note(locale, SearchOptions::of(&results.query)),
                        t(locale, MessageKey::PageCountSuffix)
                    )
                }
            },
        ),
        SearchState::NoResults { query } => Some(no_matches_text(locale, SearchOptions::of(query))),
        SearchState::QueryTooShort => Some(t(locale, MessageKey::SearchQueryTooShort).to_string()),
    }
}

/// The progress of a running search: "Searching… 340 of 1000 pages" (RFC 049 § 5.4).
pub fn progress_text(locale: Locale, done: usize, total: usize) -> String {
    fill(
        t(locale, MessageKey::SearchingProgress),
        &[("done", done), ("total", total)],
    )
}

/// "Search stopped at page 340 of 1000" (RFC 049 § 9a R4); "Search stopped" when it had not done a page.
pub fn stopped_text(locale: Locale, done: usize, total: usize) -> String {
    if done == 0 {
        return t(locale, MessageKey::SearchStoppedAtStart).to_string();
    }
    fill(
        t(locale, MessageKey::SearchStopped),
        &[("done", done), ("total", total)],
    )
}

/// The status line after a move (RFC 050 § 5.3): "Match 3 of 12 — page 5", and at an end of the
/// document the same with the notice that the search continued from the other end. `wrapped` is the
/// way the move crossed an end, if it did.
pub fn position_status(
    locale: Locale,
    number: usize,
    total: usize,
    page: usize,
    wrapped: Option<Direction>,
) -> String {
    let key = match wrapped {
        None => MessageKey::SearchPositionStatus,
        Some(Direction::Next) => MessageKey::SearchWrappedForward,
        Some(Direction::Previous) => MessageKey::SearchWrappedBackward,
    };
    fill(
        t(locale, key),
        &[("number", number), ("total", total), ("page", page)],
    )
}

#[cfg(test)]
mod tests;

/// Builders of states and texts for the tests of the options (`options/tests.rs`).
#[cfg(test)]
mod tests_support {
    use super::*;
    use domain::search::{SearchHighlightSet, SearchResultSet};

    /// The summary line of a finished search of `matches` matches on `pages` pages made under `options`.
    pub fn summary_of(
        locale: Locale,
        options: SearchOptions,
        matches: usize,
        pages: usize,
    ) -> String {
        let state = SearchState::Results {
            results: results_for(options, matches, pages),
            highlights: highlights_for(options),
            current: None,
            wrapped: None,
        };
        status_text(locale, &state, false).unwrap()
    }

    /// A result of two matches on page 1 with the first (or the given) one current.
    pub fn results_state(options: SearchOptions, current: Option<(usize, usize)>) -> SearchState {
        SearchState::Results {
            results: results_for(options, 2, 1),
            highlights: highlights_for(options),
            current: current.map(|(page, index)| domain::search::MatchRef {
                page: domain::document::PageIndex(page),
                index,
            }),
            wrapped: None,
        }
    }

    fn results_for(options: SearchOptions, matches: usize, pages: usize) -> SearchResultSet {
        let per_page = matches / pages.max(1);
        let rest = matches - per_page * pages;
        SearchResultSet {
            document_id: domain::document::DocumentId(1),
            generation: domain::document::DocumentGeneration(0),
            query: options.query("word"),
            pages: (0..pages)
                .map(|i| domain::search::PageSearchSummary {
                    page_index: domain::document::PageIndex(i),
                    match_count: per_page + if i == 0 { rest } else { 0 },
                })
                .collect(),
            total_matches: matches,
            searched_at: std::time::SystemTime::UNIX_EPOCH,
        }
    }

    fn highlights_for(options: SearchOptions) -> SearchHighlightSet {
        SearchHighlightSet {
            document_id: domain::document::DocumentId(1),
            generation: domain::document::DocumentGeneration(0),
            query: options.query("word"),
            pages: Vec::new(),
        }
    }
}
