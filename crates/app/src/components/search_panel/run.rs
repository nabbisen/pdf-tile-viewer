//! The running search as the panel and the viewer see it (RFC 049): which job runs, how it is stopped, how
//! it is dropped. Kept apart from the panel's own source because these are the only writes of the search
//! state that announce nothing (`Idle`), which the panel's single-writer guard would otherwise flag.

use dioxus::prelude::*;

use pdf_engine::worker::EngineHandle;

use crate::state::SearchState;

/// The job of the running search, if one runs.
pub fn running_job(state: &SearchState) -> Option<domain::search::SearchJobId> {
    match state {
        SearchState::Searching { job } => Some(*job),
        _ => None,
    }
}

/// Stops the running search: the engine cancels the job and the panel's reader writes the stopped state
/// (so the message is written once, by one place). Does nothing when none runs.
pub fn request_stop(engine: &EngineHandle, state: Signal<SearchState>) {
    // Read in its own statement: no guard may be alive when the engine is called.
    let job = running_job(&state.peek());
    if let Some(job) = job {
        engine.cancel_search(job);
    }
}

/// Drops the running search without a message: the job is cancelled and the state goes back to idle (the
/// panel is closed, Zen is entered, or the search is cleared). A late event of the job is not shown.
pub fn forget_search(engine: &EngineHandle, mut state: Signal<SearchState>) {
    let job = running_job(&state.peek());
    if let Some(job) = job {
        engine.cancel_search(job);
        state.set(SearchState::Idle);
    }
}

/// What entering Zen does to a **running** search (RFC 049 follow-up): the job to cancel and the state to
/// write, or `None` when no search runs (results, a stopped or failed search, idle are untouched by Zen).
/// The panel is not rendered in Zen, so its reader cannot write the stopped state; the viewer does, and
/// without page numbers (they live in the panel's own progress signal, which the viewer must not see).
pub fn zen_stop(state: &SearchState) -> Option<(domain::search::SearchJobId, SearchState)> {
    running_job(state).map(|job| {
        (
            job,
            SearchState::Stopped {
                pages_done: 0,
                pages_total: 0,
            },
        )
    })
}

/// Applies [`zen_stop`]: the engine cancels the job and the state becomes `Stopped` ("Search stopped"),
/// never `Searching`, never `Idle`. Nothing is announced here (no counter is touched): the panel is not
/// on screen, and when it returns it shows the line without saying it again.
pub fn stop_search_for_zen(engine: &EngineHandle, mut state: Signal<SearchState>) {
    let step = zen_stop(&state.peek());
    if let Some((job, stopped)) = step {
        engine.cancel_search(job);
        state.set(stopped);
    }
}
