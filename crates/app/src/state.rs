//! UI-facing state (RFC 001 §7: Rust-first state, no JS state stores).
//!
//! `BootState` is produced in `main` before the Dioxus runtime exists and
//! handed over through a `OnceLock`; reactive state lives in signals owned
//! by the root component.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use app_services::settings_service::SettingsLoad;
use domain::document::{DocumentSession, PageIndex};
use domain::render::ScaleBucket;

use crate::i18n::MessageKey;
use pdf_engine::worker::EngineHandle;

/// Result of pre-UI engine boot. `Err` carries a user-presentable
/// diagnostic (RFC 003 §9 — never panic on a missing/broken PDFium).
pub type EngineBoot = Result<EngineHandle, String>;

static BOOT: OnceLock<EngineBoot> = OnceLock::new();

pub fn install_boot_state(engine: EngineBoot) {
    let _ = BOOT.set(engine);
}

static SETTINGS_LOAD: OnceLock<SettingsLoad> = OnceLock::new();

/// The settings as loaded at start. `main` loads once (the load can move a damaged file aside) and
/// `App` reads the same result, so the user is told about it.
pub fn install_settings_load(load: SettingsLoad) {
    let _ = SETTINGS_LOAD.set(load);
}

pub fn startup_settings_load() -> Option<SettingsLoad> {
    SETTINGS_LOAD.get().cloned()
}

pub fn engine() -> Option<EngineHandle> {
    BOOT.get().and_then(|b| b.as_ref().ok()).cloned()
}

pub fn engine_boot_error() -> Option<String> {
    BOOT.get().and_then(|b| b.as_ref().err()).cloned()
}

/// Render state of a single page tile (RFC 007 §11, RFC 035 § 5.4).
///
/// `Rendering(gen)` carries the layout-generation at the time the render was
/// requested; stale completions (wrong gen) are silently dropped.
///
/// `Ready` records the [`ScaleBucket`] the image was rendered at: after a scale change
/// the old image stays on screen until a render for the new bucket replaces it.
#[derive(Clone, Debug, PartialEq)]
pub enum TileImageState {
    Pending,
    Rendering(u64),
    Ready {
        /// `data:image/png;base64,…` — provisional M4 transport (RFC 005 §7).
        uri: String,
        bucket: ScaleBucket,
    },
    /// Why the render failed, as a catalog key: no formatted error ever reaches the UI (RFC 037).
    Failed(MessageKey),
}

/// Per-document tile-image map: page index → render state.
pub type TileImages = HashMap<PageIndex, TileImageState>;

/// What the viewer screen shows for the vertical slice (RFC 005 §6):
/// the opened session plus the provisional page-1 preview.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenDocumentView {
    pub session: DocumentSession,
}

/// Top-level UI phase: dashboard or viewer (router deferred; the vertical
/// slice switches on state per RFC 005 §5 "minimal shell").
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Phase {
    #[default]
    Dashboard,
    Opening,
    Viewer(OpenDocumentView),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PasswordPromptState {
    pub path: PathBuf,
    pub rejected: bool,
    pub submitting: bool,
}

// ── Search state (RFC 010/011) ────────────────────────────────────────────────

use domain::search::{
    Direction, MatchRef, SearchHighlightSet, SearchJobId, SearchQuery, SearchResultSet,
};

/// Top-level search lifecycle (RFC 010 §8).
#[derive(Clone, Debug, Default)]
pub enum SearchState {
    #[default]
    Idle,
    /// A search job runs (RFC 049). The job's id is here so that whoever closes the panel, presses
    /// `Escape` or leaves Zen can stop it; the progress is **not** here (it changes ten times a second and
    /// only the panel shows it).
    Searching {
        job: SearchJobId,
    },
    /// A search was stopped (RFC 049 § 9a R4): no results, no highlights, no current match; the query text
    /// stays in the field. The status line tells how far it had got. Never shown as an error.
    Stopped {
        pages_done: usize,
        pages_total: usize,
    },
    Results {
        results: SearchResultSet,
        highlights: SearchHighlightSet,
        /// The match the view was last taken to (RFC 050 § 5.1); `None` until the first move.
        /// Closing the panel keeps it; `Clear`, a new search and a new document reset it.
        current: Option<MatchRef>,
        /// Which way the last move crossed an end of the document, if it did (the end message).
        wrapped: Option<Direction>,
    },
    NoResults {
        query: SearchQuery,
    },
    /// A submitted query was shorter than `MIN_QUERY_CHARS`: shown as a hint, nothing was searched.
    QueryTooShort,
    Failed(MessageKey),
}

/// A request to take the view to a match (RFC 050 § 5.2, § 5.4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchMove {
    /// A search has just finished: the first match that is not entirely above the top of the view.
    FromView,
    /// One match on from the current one (from the view, when there is no current match).
    Step(Direction),
}
