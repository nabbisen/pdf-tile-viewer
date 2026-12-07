//! The single live region for settings notices (RFC 031 § 3.1, § 3.3).
//!
//! It is not a modal and never takes focus. The `role="status"` element is in the page before any
//! text appears in it, so a screen reader announces the text when it arrives (RFC 037 § 5.6.3).

use dioxus::prelude::*;

use app_services::platform::reveal_in_file_manager;
use app_services::settings_service::SettingsStore;

use crate::i18n::failure;
use crate::i18n::{Locale, MessageKey, t};
use crate::settings_notice::SettingsNotice;

#[component]
pub fn SettingsNoticeRegion() -> Element {
    let locale: Memo<Locale> = use_context();
    let mut notice: Signal<Option<SettingsNotice>> = use_context();
    let store: SettingsStore = use_context();
    // The folder could not be shown: a message key, never a path.
    let mut show_error: Signal<Option<MessageKey>> = use_signal(|| None);

    let current = *notice.read();
    rsx! {
        div { class: "settings-notice-region", role: "status",
            if let Some(current) = current {
                div { class: "settings-notice",
                    p { {t(locale(), current.message_key())} }
                    if current.offers_settings_file()
                        && let Some(key) = *show_error.read()
                    {
                        p { class: "toast-error", {t(locale(), key)} }
                    }
                    div { class: "settings-notice-actions",
                        if current.offers_settings_file() {
                            button {
                                class: "ghost",
                                onclick: {
                                    let store = store.clone();
                                    move |_| {
                                        let result = store
                                            .path()
                                            .map(reveal_in_file_manager)
                                            .unwrap_or(Err(app_services::platform::PlatformError::NoParentDirectory));
                                        show_error.set(result.err().map(|e| failure::platform_failed(&e)));
                                    }
                                },
                                {t(locale(), MessageKey::SettingsShowFile)}
                            }
                        }
                        button {
                            class: "ghost",
                            onclick: move |_| {
                                notice.set(None);
                                show_error.set(None);
                            },
                            {t(locale(), MessageKey::SettingsNoticeDismiss)}
                        }
                    }
                }
            }
        }
    }
}
