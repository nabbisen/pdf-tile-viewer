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
