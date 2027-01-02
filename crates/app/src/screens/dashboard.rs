//! Dashboard screen (RFC 009 §5): open PDF card with drop zone,
//! session history list, and error recovery (RFC 002 §5.2).

use std::path::PathBuf;

use dioxus::prelude::*;

use app_services::history_service::SessionHistory;
use domain::settings::AppSettingsV1;

use crate::components::drop_zone::DropZone;
use crate::components::settings_dialog::SettingsButton;
use crate::i18n::{Locale, MessageKey, t};
use crate::recent_files_state::{RecentFilesHandles, save_failed_line_shown};

#[component]
pub fn Dashboard(
    history: Signal<SessionHistory>,
    on_open: Callback<()>,
    on_open_path: Callback<PathBuf>,
    last_error: Signal<Option<MessageKey>>,
    /// The password prompt is open (the Settings dialog does not open over it).
    password_prompt_open: bool,
) -> Element {
    let locale: Memo<Locale> = use_context();
    let settings: Signal<AppSettingsV1> = use_context();
    let recent: RecentFilesHandles = use_context();
    let history_read = history.read();
    let remember = settings.read().privacy.remember_recent_files;
    let save_failed_line = save_failed_line_shown(remember, *recent.save_failed.read());
    // "This session" is untrue once the list outlives the session: with the switch on it is
    // "Recent files" (RFC 032 § 5.8).
    let heading = if remember {
        MessageKey::RecentFilesHeading
    } else {
        MessageKey::RecentSessionsHeading
    };

    rsx! {
        main { class: "dashboard centered",
            div { class: "dashboard-header",
                h1 { {t(locale(), MessageKey::AppTitle)} }
                SettingsButton {
                    id: "dashboard-settings-button",
                    zoom_overlay: false,
                    password_prompt: password_prompt_open,
                }
            }
            // Error toast: a live region that exists before its text changes (RFC 037 § 5.6.3)
            div { role: "alert",
                if let Some(key) = *last_error.read() {
                    p { class: "toast-error", {t(locale(), key)} }
                }
            }

            DropZone {
                on_drop: move |path: PathBuf| on_open_path.call(path),
                on_error: move |key: MessageKey| {
                    let mut err = last_error;
                    err.set(Some(key));
                },
                h2 { {t(locale(), MessageKey::DashboardHeading)} }
                button {
                    id: "dashboard-open-button",
                    class: "primary",
                    "aria-label": t(locale(), MessageKey::OpenPdfButton),
                    onclick: move |_| on_open.call(()),
                    {t(locale(), MessageKey::OpenPdfButton)}
                }
            }

            section { class: "history",
                h3 { {t(locale(), heading)} }
                if history_read.entries().is_empty() {
                    p { class: "muted", {t(locale(), MessageKey::RecentSessionsEmpty)} }
                } else {
                    ul {
                        for entry in history_read.entries() {
                            {
                                let reopen_label = format!(
                                    "{} {}",
                                    t(locale(), MessageKey::ReopenDocument),
                                    entry.display_name
                                );
                                // A restored entry has no count: no suffix (RFC 032 § 5.2).
                                let page_count_label = entry.page_count.map(|count| {
                                    format!(" — {}{}", count, t(locale(), MessageKey::PageCountSuffix))
                                });
                                rsx! {
                                    li {
                                        key: "{entry.key()}",
                                        button {
                                            class: "ghost history-btn",
                                            "aria-label": "{reopen_label}",
                                            onclick: {
                                                let path = entry.path.clone();
                                                let on_open_path = on_open_path;
                                                move |_| {
                                                    if let Some(p) = &path {
                                                        on_open_path.call(p.clone());
                                                    }
                                                }
                                            },
                                            span { class: "history-name", "{entry.display_name}" }
                                            if let Some(label) = page_count_label {
                                                span { class: "muted history-pages", "{label}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // A live region that exists before its text changes (RFC 037 § 5.6.3): the line
                // appears once when the write fails and is not spoken again by a second failed open.
                div { role: "status", "aria-live": "polite",
                    if save_failed_line {
                        p { class: "toast-error", {t(locale(), MessageKey::SettingsStatusListNotSaved)} }
                    }
                }
            }
        }
    }
}
