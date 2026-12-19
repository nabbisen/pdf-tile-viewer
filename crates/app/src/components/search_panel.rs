//! Search panel (RFC 010 §7, RFC 050): input, submit/clear, previous/next match, status, matched pages.
//!
//! The panel is toggled by the viewer toolbar. Search runs on the PDF engine
//! worker (non-mutating), returning `SearchResultSet` + `SearchHighlightSet`.
//! Page-level markers are shown immediately; per-tile highlight rects are
//! driven by the `highlights` signal passed back to the caller. Where a match is on screen and how
//! the grid scrolls to it is the viewer's business: the panel asks for a move (`on_move`) and shows
//! the position the viewer wrote into the state.

use dioxus::prelude::*;

use domain::search::{Direction, SearchQuery, SearchRequest, match_position};
use pdf_engine::worker::EngineHandle;

use crate::i18n::failure;
use crate::i18n::{Locale, MessageKey, fill, plural, t};
use crate::keys::{search_field_keys, use_composition};
use crate::state::{SearchMove, SearchState};

#[component]
pub fn SearchPanel(
    engine: EngineHandle,
    session_id: domain::document::DocumentId,
    generation: domain::document::DocumentGeneration,
    search_state: Signal<SearchState>,
    /// Take the view to a match: after a search has finished, and for next / previous.
    on_move: Callback<SearchMove>,
    on_close: Callback<()>,
) -> Element {
    let locale: Memo<Locale> = use_context();
    let mut input_text = use_signal(|| {
        // Pre-fill if there's an existing confirmed query.
        match &*search_state.read() {
            SearchState::Results { results, .. } => results.query.text.clone(),
            SearchState::NoResults { query, .. } => query.text.clone(),
            _ => String::new(),
        }
    });
    let composition = use_composition();
    // Next / previous pressed with nothing to step through: the status line says so (RFC 050 § 5.2).
    let mut step_hint = use_signal(|| false);
    let is_running = use_memo(move || matches!(*search_state.read(), SearchState::Searching));

    // A search always starts anew (the Search button, and `Enter` for a changed query). While one
    // runs, a second submit is ignored: it is not queued and not repeated (RFC 050 § 5.6).
    let do_search = Callback::new(move |_: ()| {
        if matches!(*search_state.peek(), SearchState::Searching) {
            return;
        }
        step_hint.set(false);
        let text = input_text.read().trim().to_string();
        let query = SearchQuery::plain(text);
        if !query.is_runnable() {
            // A visible hint instead of doing nothing (RFC 037 § 5.6.6).
            search_state.set(SearchState::QueryTooShort);
            return;
        }
        let request = SearchRequest {
            document_id: session_id,
            generation,
            query,
        };
        let engine = engine.clone();
        let mut ss = search_state;
        spawn(async move {
            ss.set(SearchState::Searching);
            match engine.search_document_with_highlights(request).await {
                Ok(Ok((results, highlights))) => {
                    if results.pages.is_empty() {
                        ss.set(SearchState::NoResults {
                            query: results.query,
                        });
                    } else {
                        ss.set(SearchState::Results {
                            results,
                            highlights,
                            current: None,
                            wrapped: None,
                        });
                        // The first match that is not entirely above the view (RFC 050 § 5.4).
                        on_move.call(SearchMove::FromView);
                    }
                }
                Ok(Err(e)) => ss.set(SearchState::Failed(failure::search_failed(&e))),
                Err(_) => ss.set(SearchState::Failed(MessageKey::EngineUnavailableTitle)),
            }
        });
    });

    let has_results = matches!(*search_state.read(), SearchState::Results { .. });
    let on_step = Callback::new(move |direction: Direction| {
        if matches!(*search_state.peek(), SearchState::Results { .. }) {
            on_move.call(SearchMove::Step(direction));
        } else {
            step_hint.set(true);
        }
    });
    // `Enter` in the field: an unchanged query with results means next (`Shift+Enter`: previous);
    // anything else is a new search (RFC 050 § 5.2). The key helper has already dropped an `Enter`
    // that belongs to an input method.
    let on_submit = Callback::new(move |backward: bool| {
        if matches!(*search_state.peek(), SearchState::Searching) {
            return;
        }
        let text = input_text.peek().trim().to_string();
        let unchanged = matches!(
            &*search_state.peek(),
            SearchState::Results { results, .. } if results.query.text.trim() == text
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

    let mut do_clear = move || {
        search_state.set(SearchState::Idle);
        input_text.set(String::new());
        step_hint.set(false);
    };

    // The status text (results, the position of the current match, no results, searching, short-query
    // hint) and the failure text are separate live regions that exist before their text changes
    // (RFC 037 § 5.6.3).
    let summary = status_text(locale(), &search_state.read(), *step_hint.read());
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
                    oncompositionstart: move |_| composition.started(),
                    oncompositionend: move |_| composition.ended(),
                    // Opening the panel puts the cursor in the field (RFC 033 § 5.5).
                    onmounted: move |evt: Event<MountedData>| {
                        spawn(async move {
                            let _ = evt.set_focus(true).await;
                        });
                    },
                    onkeydown: search_field_keys(on_close, on_submit, composition),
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

            div { class: "search-status", role: "status", "aria-live": "polite",
                if let Some(ref msg) = summary {
                    p { class: if matches!(*search_state.read(), SearchState::NoResults { .. } | SearchState::QueryTooShort) { "search-summary no-results" } else { "search-summary" },
                        "{msg}"
                    }
                }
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

/// The text of the status line for a state (RFC 037 § 5.6.3, RFC 050 § 5.3): the summary of a finished
/// search ("12 matches found / 4p"), or, once the view has been taken to a match, its position.
/// `step_hint` is set when next / previous was pressed with nothing to step through. `None` = empty.
pub fn status_text(locale: Locale, state: &SearchState, step_hint: bool) -> Option<String> {
    match state {
        SearchState::Idle | SearchState::Failed(_) => {
            step_hint.then(|| t(locale, MessageKey::SearchNothingToStep).to_string())
        }
        SearchState::Searching => Some(t(locale, MessageKey::Searching).to_string()),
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
                        "{n} {label} / {p}{}",
                        t(locale, MessageKey::PageCountSuffix)
                    )
                }
            },
        ),
        SearchState::NoResults { .. } => Some(t(locale, MessageKey::SearchNoMatches).to_string()),
        SearchState::QueryTooShort => Some(t(locale, MessageKey::SearchQueryTooShort).to_string()),
    }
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
