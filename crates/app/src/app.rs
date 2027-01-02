//! Root component (RFC 001 shell, M5: settings persistence + drag-drop).

use std::path::{Path, PathBuf};

use dioxus::document::{self, Title};
use dioxus::prelude::*;

use app_services::document_service::{self, OpenDocumentOutcome};
use app_services::history_service::SessionHistory;
use app_services::history_store::HistoryStore;
use app_services::navigation_service::NavigationService;
use app_services::render_service::RenderService;
use app_services::session_service::SessionService;
use app_services::settings_service::SettingsStore;
use app_services::text_service::{DEFAULT_TEXT_LAYER_CACHE_BUDGET_BYTES, TextLayerService};
use domain::document::DocumentPassword;

use crate::components::error_panel::ErrorPanel;
use crate::components::password_prompt::PasswordPrompt;
use crate::components::search_panel::options::{SearchOptions, SearchOptionsMemory};
use crate::components::settings_dialog::{SettingsDialog, SettingsDialogOpen, SettingsResetEpoch};
use crate::components::settings_notice_region::SettingsNoticeRegion;
use crate::components::zoom_overlay::ZoomScaleMemory;
use crate::i18n::{self, Locale, MessageKey, t};
use crate::page_meta;
use crate::recent_files_state::{self, RecentFilesHandles};
use crate::screens::dashboard::Dashboard;
use crate::screens::viewer::Viewer;
use crate::settings_notice::{SettingsNotice, startup_notice};
use crate::state::{self, OpenDocumentView, PasswordPromptState, Phase};

const STYLE: &str = include_str!("../assets/main.css");

#[component]
pub fn App() -> Element {
    let settings_store = use_hook(SettingsStore::at_default_location);
    // The load happened in `main` (it can move a damaged file aside); the same result feeds the
    // settings and the one startup notice (RFC 031 § 3.1).
    let initial =
        use_hook(|| state::startup_settings_load().unwrap_or_else(|| settings_store.load()));
    let settings = use_signal(|| initial.settings.clone());
    let notice: Signal<Option<SettingsNotice>> =
        use_signal(|| startup_notice(initial.outcome, initial.locale_unrecognised));
    let locale = use_memo(move || Locale::resolve(settings.read().ui.locale.as_deref()));
    let phase = use_signal(Phase::default);
    // The saved list of recent files (RFC 032): read once, here, and only with the switch on; with
    // it off the store is not touched at all. The list seeds the session list and the folder seeds
    // the picker's memory below.
    let history_store = use_hook(HistoryStore::at_default_location);
    let saved_at_start = use_hook(|| {
        recent_files_state::startup(
            &history_store,
            initial.settings.privacy.remember_recent_files,
        )
    });
    let history = use_signal(|| {
        let mut list = SessionHistory::default();
        list.restore(saved_at_start.file_paths());
        list
    });
    let last_error: Signal<Option<MessageKey>> = use_signal(|| None);
    let password_prompt: Signal<Option<PasswordPromptState>> = use_signal(|| None);
    // The folder of the document opened last in this run (RFC 028): process memory only, never
    // written, never logged, and not shown. The next `Open PDF…` starts there.
    // With the switch on it is also saved beside the list (RFC 032 § 5.7, amending RFC 028 § 4).
    let last_folder: Signal<Option<PathBuf>> = use_signal(|| saved_at_start.picker_folder_path());
    let recent = RecentFilesHandles {
        history,
        last_folder,
        settings,
        store: history_store.clone(),
        save_failed: use_signal(|| false),
    };
    use_context_provider(|| recent.clone());

    use_context_provider(|| settings);
    use_context_provider(|| locale);
    use_context_provider(|| notice);
    // The Settings dialog (RFC 044): opened by the two Settings buttons, rendered below.
    let settings_dialog_open = use_signal(|| false);
    let settings_reset_epoch = use_signal(|| 0u64);
    use_context_provider(|| SettingsDialogOpen(settings_dialog_open));
    use_context_provider(|| SettingsResetEpoch(settings_reset_epoch));
    // The zoom view's scale of this run (RFC 029): above the viewer, so it survives going Back and
    // opening another document. Memory only; the settings file keeps the starting value.
    let zoom_scale_memory = use_signal(|| None::<f32>);
    use_context_provider(|| ZoomScaleMemory(zoom_scale_memory));
    // Match case / Whole word (RFC 053): off at every start, kept for the run above the viewer, never written.
    let search_options = use_signal(SearchOptions::default);
    use_context_provider(|| SearchOptionsMemory(search_options));
    // A completed "Reset all settings" gives the zoom view the settings value again (the file now
    // holds the default), like the grid's scale: only the counter changes it, not other edits.
    let mut zoom_reset_seen = use_signal(|| *settings_reset_epoch.peek());
    use_effect(move || {
        let epoch_now = *settings_reset_epoch.read();
        if epoch_now == *zoom_reset_seen.peek() {
            return;
        }
        zoom_reset_seen.set(epoch_now);
        let mut memory = zoom_scale_memory;
        memory.set(None);
    });

    // The services share one engine; `SessionService` owns the session lifecycle (RFC 035).
    let session_service: Option<SessionService> = state::engine().map(|engine| {
        let budget_bytes = settings
            .peek()
            .advanced
            .render_cache_budget_mb
            .map(|mb| (mb as usize) * 1024 * 1024)
            .unwrap_or(app_services::render_service::DEFAULT_CACHE_BUDGET_BYTES);
        let render = use_hook(|| RenderService::new(engine.clone(), budget_bytes));
        let navigation = use_hook(|| NavigationService::new(engine.clone()));
        let text = use_hook(|| {
            TextLayerService::new(engine.clone(), DEFAULT_TEXT_LAYER_CACHE_BUDGET_BYTES)
        });
        let session = use_hook(|| {
            SessionService::new(
                engine.clone(),
                render.clone(),
                text.clone(),
                navigation.clone(),
            )
        });
        use_context_provider(|| render);
        use_context_provider(|| navigation);
        use_context_provider(|| text);
        use_context_provider(|| session.clone());
        session
    });

    // Provide settings store for downstream save callbacks.
    use_context_provider(|| settings_store);

    // One title for the window and for the web document (RFC 016 § 7: full path only when opted in).
    let window_title = use_memo(move || {
        let app_title = t(locale(), MessageKey::AppTitle);
        match &*phase.read() {
            Phase::Viewer(view) => {
                let name = if settings.read().privacy.show_full_path_in_title {
                    match &view.session.source {
                        domain::document::DocumentSource::LocalFile { path, .. } => {
                            path.display().to_string()
                        }
                    }
                } else {
                    view.session.display_name.clone()
                };
                page_meta::title_text(app_title, Some(&name))
            }
            _ => page_meta::title_text(app_title, None),
        }
    });
    // `<html lang>` and `document.title` follow the locale and the open document.
    use_effect(move || {
        let script = page_meta::meta_script(page_meta::lang_tag(locale()), &window_title.read());
        let _ = document::eval(&script);
        // Debug builds read the values back from the page, so the result can be verified from the
        // real DOM (the accessibility tree of this web view does not expose `lang`).
        if cfg!(debug_assertions) {
            spawn(async move {
                let read = document::eval(
                    "return document.documentElement.lang + ' | ' + document.title;",
                )
                .join::<String>()
                .await;
                if let Ok(read) = read {
                    eprintln!("[page-meta] lang | title = {read}");
                }
            });
        }
    });

    let body = match &*phase.read() {
        Phase::Dashboard => {
            let open_picker = open_action(
                phase,
                recent.clone(),
                last_error,
                password_prompt,
                session_service.clone(),
                None,
            );
            let last_error_clone = last_error;
            rsx! {
                Dashboard {
                    history,
                    password_prompt_open: password_prompt.read().is_some(),
                    last_error: last_error_clone,
                    on_open: open_picker,
                    on_open_path: {
                        let phase2 = phase;
                        let recent2 = recent.clone();
                        let last_error2 = last_error;
                        let password_prompt2 = password_prompt;
                        let session_service2 = session_service.clone();
                        Callback::new(move |path: PathBuf| {
                            open_action(
                                phase2,
                                recent2.clone(),
                                last_error2,
                                password_prompt2,
                                session_service2.clone(),
                                Some(path),
                            ).call(());
                        })
                    },
                }
            }
        }
        Phase::Opening => rsx! {
            main { class: "centered",
                p { class: "muted", {t(locale(), MessageKey::OpeningDocument)} }
            }
        },
        Phase::Viewer(view) => rsx! {
            Viewer { view: view.clone(), phase }
        },
    };

    rsx! {
        style { {STYLE} }
        // Window title: privacy.show_full_path_in_title controls the path (RFC 016 §7).
        Title { "{window_title.read()}" }
        div { class: "app-shell",
            if let Some(boot_error) = state::engine_boot_error() {
                {
                    let body = if cfg!(debug_assertions) {
                        format!(
                            "{}\n\n{}\n\n{}: {boot_error}",
                            t(locale(), MessageKey::EngineUnavailableBody),
                            t(locale(), MessageKey::EngineUnavailableDevelopmentHelp),
                            t(locale(), MessageKey::DiagnosticDetailsLabel),
                        )
                    } else {
                        format!(
                            "{}\n\n{}",
                            t(locale(), MessageKey::EngineUnavailableBody),
                            t(locale(), MessageKey::EngineUnavailablePackagedHelp),
                        )
                    };
                    rsx! {
                        ErrorPanel {
                            title: t(locale(), MessageKey::EngineUnavailableTitle).to_string(),
                            body,
                        }
                    }
                }
            }
            {body}
            // After the screens, so it is found after the document in reading order.
            SettingsNoticeRegion {}
            if *settings_dialog_open.read() {
                SettingsDialog {}
            }
            if let Some(prompt) = password_prompt.read().clone() {
                PasswordPrompt {
                    rejected: prompt.rejected,
                    submitting: prompt.submitting,
                    on_cancel: {
                        let mut password_prompt = password_prompt;
                        Callback::new(move |_| {
                            password_prompt.set(None);
                        })
                    },
                    on_submit: {
                        let mut phase = phase;
                        let recent = recent.clone();
                        let mut last_error = last_error;
                        let mut password_prompt = password_prompt;
                        let session_service = session_service.clone();
                        Callback::new(move |password: String| {
                            let Some(current) = password_prompt.peek().clone() else {
                                return;
                            };
                            let path = current.path.clone();
                            password_prompt.set(Some(PasswordPromptState {
                                path: path.clone(),
                                rejected: false,
                                submitting: true,
                            }));
                            let session_service = session_service.clone();
                            let recent = recent.clone();
                            spawn(async move {
                                let Some(engine) = state::engine() else {
                                    last_error.set(Some(MessageKey::EngineUnavailableTitle));
                                    password_prompt.set(None);
                                    return;
                                };
                                let result = document_service::open_document_with_password(
                                    &engine,
                                    &path,
                                    DocumentPassword::new(password),
                                )
                                .await;
                                let still_current = password_prompt
                                    .peek()
                                    .as_ref()
                                    .is_some_and(|state| state.path == path);
                                if !still_current {
                                    // The prompt was cancelled or replaced meanwhile: a document
                                    // that did open must not stay open in the engine.
                                    if let (Ok(OpenDocumentOutcome::Opened(session)), Some(service)) =
                                        (&result, &session_service)
                                    {
                                        service.close(session.id, session.generation);
                                    }
                                    return;
                                }
                                match result {
                                    Ok(OpenDocumentOutcome::Opened(session)) => {
                                        remember_opened_folder(recent.last_folder, &path);
                                        if let Some(service) = &session_service {
                                            service.opened(&session);
                                        }
                                        let mut history = recent.history;
                                        history.write().record_opened(&session);
                                        recent.write_after_open();
                                        phase.set(Phase::Viewer(OpenDocumentView { session }));
                                        last_error.set(None);
                                        password_prompt.set(None);
                                    }
                                    Ok(OpenDocumentOutcome::PasswordRequired(ctx)) => {
                                        password_prompt.set(Some(PasswordPromptState {
                                            path: ctx.path,
                                            rejected: true,
                                            submitting: false,
                                        }));
                                    }
                                    Err(e) => {
                                        last_error.set(Some(i18n::open_error_key(&e)));
                                        password_prompt.set(None);
                                    }
                                }
                            });
                        })
                    },
                }
            }
        }
    }
}

/// Build an open-document action.  If `path` is given, skip the picker.
fn open_action(
    mut phase: Signal<Phase>,
    recent: RecentFilesHandles,
    mut last_error: Signal<Option<MessageKey>>,
    mut password_prompt: Signal<Option<PasswordPromptState>>,
    session_service: Option<SessionService>,
    path: Option<PathBuf>,
) -> Callback<()> {
    Callback::new(move |_| {
        let path_opt = path.clone();
        let recent = recent.clone();
        let session_service = session_service.clone();
        spawn(async move {
            let resolved = match path_opt {
                Some(p) => Some(p),
                // The folder is a hint, passed as it is: no check that it exists (RFC 028 § 7.3).
                None => {
                    let start_in = recent.last_folder.peek().clone();
                    app_services::platform::pick_pdf_file(start_in).await
                }
            };
            let Some(resolved_path) = resolved else {
                return; // cancelled
            };
            let Some(engine) = state::engine() else {
                last_error.set(Some(MessageKey::EngineUnavailableTitle));
                return;
            };

            last_error.set(None);
            password_prompt.set(None);
            let previous_phase = phase.peek().clone();
            phase.set(Phase::Opening);

            match document_service::open_document(&engine, &resolved_path).await {
                Ok(OpenDocumentOutcome::Opened(session)) => {
                    remember_opened_folder(recent.last_folder, &resolved_path);
                    if let Some(service) = &session_service {
                        service.opened(&session);
                    }
                    let mut history = recent.history;
                    history.write().record_opened(&session);
                    recent.write_after_open();
                    phase.set(Phase::Viewer(OpenDocumentView { session }));
                }
                Ok(OpenDocumentOutcome::PasswordRequired(ctx)) => {
                    phase.set(previous_phase);
                    password_prompt.set(Some(PasswordPromptState {
                        path: ctx.path,
                        rejected: false,
                        submitting: false,
                    }));
                }
                Err(e) => {
                    last_error.set(Some(i18n::open_error_key(&e)));
                    phase.set(previous_phase);
                }
            }
        });
    })
}

/// Remember the folder of a document that has just opened, whatever the way it was opened
/// (picker, drop, the recent list, a password given): called from the two places where an open
/// ends in `Opened`, and nowhere else (RFC 028 § 7.1).
fn remember_opened_folder(mut memory: Signal<Option<PathBuf>>, opened: &Path) {
    let next = app_services::platform::folder_after(
        memory.peek().clone(),
        opened,
        app_services::platform::OpenEnd::Opened,
    );
    memory.set(next);
}
