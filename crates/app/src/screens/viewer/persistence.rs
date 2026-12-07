//! Viewer effects that load or persist state (a pure move out of `viewer.rs`): the outline loader,
//! the viewport measurement, and the two settings writers (window size, scale/columns/page numbers).

use dioxus::document::eval;
use dioxus::prelude::*;

use app_services::navigation_service::{NavigationService, default_outline_request};
use app_services::settings_service::{SettingsLoadOutcome, SettingsStore};
use domain::document::{DocumentGeneration, DocumentId};
use domain::layout::PagesPerRowMode;
use domain::settings::{AppSettingsV1, PagesPerRowPreference};

use crate::components::outline_panel::OutlinePanelState;
use crate::i18n::MessageKey;
use crate::i18n::failure;
use crate::settings_notice::SettingsNotice;

/// Loads the outline when the panel is opened (RFC 026 PR2).
pub(super) fn use_outline_loader(
    navigation_service: NavigationService,
    document_id: DocumentId,
    generation: DocumentGeneration,
    show_outline: Signal<bool>,
    mut outline_state: Signal<OutlinePanelState>,
) {
    use_effect(move || {
        if !*show_outline.read() {
            return;
        }

        let request = default_outline_request(document_id, generation);
        let service = navigation_service.clone();
        outline_state.set(OutlinePanelState::Loading);
        spawn(async move {
            match service.get_or_extract_outline(request).await {
                Ok(outline)
                    if outline.document_id == request.document_id
                        && outline.generation == request.generation =>
                {
                    outline_state.set(OutlinePanelState::Ready((*outline).clone()));
                }
                Ok(_) => {
                    outline_state.set(OutlinePanelState::Unavailable(
                        MessageKey::ErrNavigationFailed,
                    ));
                }
                Err(e) => {
                    outline_state.set(OutlinePanelState::Unavailable(failure::navigation_failed(
                        &e,
                    )));
                }
            }
        });
    });
}

/// Measures the web view's inner size once on mount.
pub(super) fn use_viewport_measurement(
    mut viewport_width: Signal<f32>,
    mut viewport_height: Signal<f32>,
) {
    use_effect(move || {
        spawn(async move {
            if let Ok(w) = eval("return window.innerWidth").join::<f64>().await
                && w > 0.0
            {
                viewport_width.set(w as f32);
            }
            if let Ok(h) = eval("return window.innerHeight").join::<f64>().await
                && h > 0.0
            {
                viewport_height.set(h as f32);
            }
        });
    });
}

/// The settings as they are on disk right now, for a read-modify-write. If the file turns out to
/// be damaged at this moment (it was edited while the app runs) the load moves it aside, and the
/// user is told, as at start (RFC 031 § 3.1).
fn current_settings(
    store: &SettingsStore,
    mut notice: Signal<Option<SettingsNotice>>,
) -> AppSettingsV1 {
    let load = store.load();
    if load.outcome == SettingsLoadOutcome::DefaultsAfterBackup {
        notice.set(Some(SettingsNotice::DamagedFile));
    }
    load.settings
}

/// Save, and tell the user when it did not work (RFC 031 § 3.3): the change stays in effect until
/// the app is closed. Without a config directory the user was told at start; not again here.
fn save_or_notify(
    store: &SettingsStore,
    settings: &AppSettingsV1,
    mut notice: Signal<Option<SettingsNotice>>,
) {
    if store.save(settings).is_err() && store.path().is_some() {
        notice.set(Some(SettingsNotice::SaveFailed));
    }
}

/// Saves the window size when the viewport changes (RFC 008 window settings).
pub(super) fn use_window_size_persistence(
    store: SettingsStore,
    notice: Signal<Option<SettingsNotice>>,
    viewport_width: Signal<f32>,
    viewport_height: Signal<f32>,
) {
    use_effect(move || {
        let w = *viewport_width.read();
        let h = *viewport_height.read();
        if w > 100.0 && h > 100.0 {
            let store = store.clone();
            spawn(async move {
                let mut s = current_settings(&store, notice);
                s.window.width = Some(w.round() as u32);
                s.window.height = Some(h.round() as u32);
                save_or_notify(&store, &s, notice);
            });
        }
    });
}

/// `current` with the viewer's three saved choices replaced, or `None` when they already are those
/// values (nothing to set, nothing to re-render). Pure; only these three fields change.
fn with_viewer_choices(
    current: &AppSettingsV1,
    scale: f32,
    pages_per_row: &PagesPerRowPreference,
    show_page_numbers: bool,
) -> Option<AppSettingsV1> {
    let viewer = &current.viewer;
    if viewer.default_scale == scale
        && viewer.pages_per_row == *pages_per_row
        && viewer.show_page_numbers == show_page_numbers
    {
        return None;
    }
    let mut next = current.clone();
    next.viewer.default_scale = scale;
    next.viewer.pages_per_row = pages_per_row.clone();
    next.viewer.show_page_numbers = show_page_numbers;
    Some(next)
}

/// Saves scale, pages per row and the page-number toggle whenever they change, and keeps the
/// `settings` signal in step: the next document opened in this session starts with the last
/// choice, as `settings.md` says (found in the S1 review: the signal used to keep launch values).
pub(super) fn use_viewer_settings_persistence(
    store: SettingsStore,
    mut settings: Signal<AppSettingsV1>,
    notice: Signal<Option<SettingsNotice>>,
    scale: Signal<f32>,
    mode: Signal<PagesPerRowMode>,
    show_page_numbers: Signal<bool>,
) {
    use_effect(move || {
        let (ns, nm, nsp) = (*scale.read(), *mode.read(), *show_page_numbers.read());
        let store = store.clone();
        spawn(async move {
            let pages_per_row = match nm {
                PagesPerRowMode::Auto => PagesPerRowPreference::Auto,
                PagesPerRowMode::Fixed(n) => PagesPerRowPreference::Fixed(n),
            };
            let mut s = current_settings(&store, notice);
            s.viewer.default_scale = ns;
            s.viewer.pages_per_row = pages_per_row.clone();
            s.viewer.show_page_numbers = nsp;
            // The choices are in effect whether or not the save worked (RFC 031 § 3.3).
            save_or_notify(&store, &s, notice);
            // Read in its own statement: no guard may be alive when the signal is set (RFC 039).
            let in_memory = settings.peek().clone();
            if let Some(next) = with_viewer_choices(&in_memory, ns, &pages_per_row, nsp) {
                settings.set(next);
            }
        });
    });
}

#[cfg(test)]
mod tests;
