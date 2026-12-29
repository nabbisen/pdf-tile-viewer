//! Viewer effects that load or persist state (a pure move out of `viewer.rs`): the outline loader,
//! the viewport measurement, and the two settings writers (window size, scale/columns/page numbers).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use dioxus::desktop::tao::event::Event;
use dioxus::desktop::{WindowEvent, use_wry_event_handler, window};
use dioxus::document::eval;
use dioxus::prelude::*;

use app_services::navigation_service::{NavigationService, default_outline_request};
use app_services::settings_service::{SettingsLoadOutcome, SettingsStore};
use domain::document::{DocumentGeneration, DocumentId};
use domain::layout::PagesPerRowMode;
use domain::settings::window_size::{logical_window_size, window_size_to_save};
use domain::settings::{AppSettingsV1, PagesPerRowPreference};
use domain::settle::Settle;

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

/// How long the window's size must stay the same before it is saved (RFC 041 § 5.7): a drag is
/// one write, at its end, not one per pixel. A first value; a burst of reports needs no more.
const WINDOW_SIZE_QUIET_MS: u64 = 1000;

/// What the window-size writer remembers between reports: the clock it counts time on, the pure
/// settle machine (`domain::settle`), and whether a task is already waiting for it.
struct WindowSizeWatch {
    started: Instant,
    settle: Settle<(u32, u32)>,
    waiting: bool,
}

impl WindowSizeWatch {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            settle: Settle::new(WINDOW_SIZE_QUIET_MS),
            waiting: false,
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// The window's own inner size now, in logical pixels, as the window API reports it: the quantity
/// `main.rs` applies at the next start. Not the web view's size and never the page grid's (RFC 041
/// § 5.7). `None` while the window has no usable size.
fn current_window_size() -> Option<(u32, u32)> {
    let win = window();
    let physical = win.inner_size();
    logical_window_size(physical.width, physical.height, win.scale_factor())
}

/// A timer, in the web view (the app has no other one). `false` when it could not be waited for.
async fn sleep_ms(ms: u64) -> bool {
    eval(&format!(
        "await new Promise(r => setTimeout(r, {ms})); return 0;"
    ))
    .join::<u32>()
    .await
    .is_ok()
}

/// Writes a settled window size, when it differs from the stored one: a read-modify-write of the
/// settings file, like every other writer here.
fn write_window_size(
    store: &SettingsStore,
    notice: Signal<Option<SettingsNotice>>,
    size: (u32, u32),
) {
    let mut s = current_settings(store, notice);
    if let Some((w, h)) = window_size_to_save(&s.window, size) {
        s.window.width = Some(w);
        s.window.height = Some(h);
        save_or_notify(store, &s, notice);
    }
}

/// One report of the window's size: into the settle machine, and a waiting task if none runs. The
/// task sleeps exactly until the size could be settled, then writes it (once) or waits again.
fn report_window_size(
    watch: &Rc<RefCell<WindowSizeWatch>>,
    store: &SettingsStore,
    notice: Signal<Option<SettingsNotice>>,
) {
    let Some(size) = current_window_size() else {
        return;
    };
    let start_waiter = {
        let mut w = watch.borrow_mut();
        let now = w.now_ms();
        w.settle.report(now, size);
        !std::mem::replace(&mut w.waiting, true)
    };
    if !start_waiter {
        return;
    }
    let (watch, store) = (Rc::clone(watch), store.clone());
    spawn(async move {
        loop {
            let wait = {
                let w = watch.borrow();
                w.settle.wait_ms(w.now_ms())
            };
            // Nothing pending, or the timer failed: stop waiting; the next report starts a new wait.
            let Some(ms) = wait else {
                watch.borrow_mut().waiting = false;
                return;
            };
            if !sleep_ms(ms).await {
                watch.borrow_mut().waiting = false;
                return;
            }
            let due = {
                let mut w = watch.borrow_mut();
                let now = w.now_ms();
                w.settle.due(now)
            };
            if let Some(size) = due {
                write_window_size(&store, notice, size);
            }
        }
    });
}

/// Saves the window's size (RFC 008 window settings, RFC 041 § 5.7): the window's own inner size
/// from the window API, once after it has stopped changing for [`WINDOW_SIZE_QUIET_MS`], and only
/// when it differs from the stored one. Nothing is written before the first reading of the window,
/// and nothing here depends on the web view or the page grid: opening the outline panel or
/// scrolling changes neither the window nor this.
pub(super) fn use_window_size_persistence(
    store: SettingsStore,
    notice: Signal<Option<SettingsNotice>>,
) {
    let watch = use_hook(|| Rc::new(RefCell::new(WindowSizeWatch::new())));
    // The first reading: the window as it is when the viewer opens.
    use_effect({
        let (watch, store) = (Rc::clone(&watch), store.clone());
        move || report_window_size(&watch, &store, notice)
    });
    // Every later change of the window's size.
    use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            window_id,
            event: WindowEvent::Resized(_),
            ..
        } = event
            && *window_id == window().id()
        {
            report_window_size(&watch, &store, notice);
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
