//! The Settings dialog (RFC 044): the interface language, whether the window title shows the full
//! path, "Show the settings file", and a two-step "Reset all settings…".
//!
//! A modal layer built only on the shared contract of [`modal`]: focus moves to the selected
//! language radio, `Tab` stays inside, the background is inert, `Escape` closes exactly this layer
//! (through the resolver's `Dialog` layer), and focus returns to the button that opened it.
//! A change applies the moment it is made; there is no Save or Apply button.
//!
//! The dialog has **its own** `role="status"` region: the app's notice region is outside it and is
//! inert while the dialog is open, so a failure raised here would not be announced there.

use dioxus::prelude::*;

use app_services::platform::{PlatformError, reveal_in_file_manager};
use app_services::settings_service::SettingsStore;
use domain::settings::AppSettingsV1;
use domain::settings::change::{SettingsChange, SettingsLocale, selected_language};
use domain::shortcuts::{Layer, ShortcutAction};

use crate::components::modal;
use crate::i18n::failure;
use crate::i18n::{Locale, MessageKey, t};
use crate::keys::editable_field_keys;
use crate::settings_apply::apply_change;
use crate::settings_notice::SettingsNotice;

/// Whether the dialog is open. Owned by `App`; the two **Settings** buttons set it.
#[derive(Clone, Copy)]
pub struct SettingsDialogOpen(pub Signal<bool>);

/// Counts completed "Reset all settings": an open viewer takes its scale, columns and page-number
/// choice from the (reset) settings when the count changes. A counter, not the values themselves,
/// so a viewer never has its own newer choices overwritten by an older saved value.
#[derive(Clone, Copy)]
pub struct SettingsResetEpoch(pub Signal<u64>);

/// What must be closed before the dialog may open (RFC 044 § 4.1). The buttons are behind these
/// layers' inert background anyway; this is the check at the one place that opens the dialog.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OpenLayers {
    pub settings_dialog: bool,
    pub zoom_overlay: bool,
    pub password_prompt: bool,
}

pub fn may_open(layers: OpenLayers) -> bool {
    let OpenLayers {
        settings_dialog,
        zoom_overlay,
        password_prompt,
    } = layers;
    !(settings_dialog || zoom_overlay || password_prompt)
}

/// The two steps of "Reset all settings…".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResetStep {
    Idle,
    /// The question is shown, with focus on Cancel.
    Confirming,
}

/// What `Escape` does in the dialog (RFC 044 § 4.2): it closes exactly one thing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EscapeOutcome {
    /// Back to the first state of the reset row; the dialog stays open.
    CancelReset,
    CloseDialog,
}

pub fn escape_outcome(step: ResetStep) -> EscapeOutcome {
    match step {
        ResetStep::Confirming => EscapeOutcome::CancelReset,
        ResetStep::Idle => EscapeOutcome::CloseDialog,
    }
}

/// What the dialog's status region says. Message keys only: a path or an error text cannot reach
/// the screen through this type (RFC 037 § 5.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DialogStatus {
    /// A save failed; the change stays in effect until the app is closed (RFC 031 § 3.3).
    SaveFailed,
    /// The settings folder could not be shown (the key comes from the platform failure mapping).
    ShowFileFailed(MessageKey),
    ResetDone,
}

impl DialogStatus {
    /// Exhaustive: a new status cannot exist without a text.
    pub fn message_key(self) -> MessageKey {
        match self {
            DialogStatus::SaveFailed => MessageKey::SettingsNoticeSaveFailed,
            DialogStatus::ShowFileFailed(key) => key,
            DialogStatus::ResetDone => MessageKey::SettingsStatusResetDone,
        }
    }

    /// Failures are drawn as errors; a completed reset is not.
    pub fn is_error(self) -> bool {
        match self {
            DialogStatus::SaveFailed | DialogStatus::ShowFileFailed(_) => true,
            DialogStatus::ResetDone => false,
        }
    }
}

/// The element that takes focus when the dialog opens: the selected language radio.
pub fn language_radio_id(selected: Option<SettingsLocale>) -> &'static str {
    match selected {
        None => "settings-language-system",
        Some(SettingsLocale::English) => "settings-language-en",
        Some(SettingsLocale::Japanese) => "settings-language-ja",
    }
}

/// "System default (now: 日本語)": a localized word plus the language's own name.
///
/// The punctuation belongs to the interface language: Japanese text takes full-width brackets and colon
/// (`システムの設定に従う（現在：English）`), English the ASCII ones. The match is exhaustive so that a new
/// language must choose its own.
pub fn system_default_label(locale: Locale, system: Locale) -> String {
    let word = t(locale, MessageKey::SettingsLanguageSystem);
    let now = t(locale, MessageKey::SettingsLanguageNow);
    let name = system.native_name();
    match locale {
        Locale::En => format!("{word} ({now}: {name})"),
        Locale::Ja => format!("{word}（{now}：{name}）"),
    }
}

/// A **Settings** button: gear icon and visible text, accessible name "Settings".
#[component]
pub fn SettingsButton(id: &'static str, zoom_overlay: bool, password_prompt: bool) -> Element {
    let locale: Memo<Locale> = use_context();
    let SettingsDialogOpen(mut open) = use_context();
    rsx! {
        button {
            id,
            class: "ghost settings-open-btn",
            "aria-label": t(locale(), MessageKey::SettingsButton),
            onclick: move |_| {
                let layers = OpenLayers {
                    settings_dialog: *open.peek(),
                    zoom_overlay,
                    password_prompt,
                };
                if may_open(layers) {
                    open.set(true);
                }
            },
            span { "aria-hidden": "true", "⚙ " }
            {t(locale(), MessageKey::SettingsButton)}
        }
    }
}

#[component]
pub fn SettingsDialog() -> Element {
    let locale: Memo<Locale> = use_context();
    let mut settings: Signal<AppSettingsV1> = use_context();
    let store: SettingsStore = use_context();
    let mut notice: Signal<Option<SettingsNotice>> = use_context();
    let SettingsDialogOpen(mut open) = use_context();
    let SettingsResetEpoch(mut epoch) = use_context();
    let mut step = use_signal(|| ResetStep::Idle);
    let mut status: Signal<Option<DialogStatus>> = use_signal(|| None);

    let selected = selected_language(settings.read().ui.locale.as_deref());
    let show_full_path = settings.read().privacy.show_full_path_in_title;

    // The shared modal contract: first focus = the selected radio, Tab trap, inert background,
    // focus back to the opener (or, if it is gone, the first fallback that exists).
    modal::use_modal(
        "settings-dialog-root",
        language_radio_id(selected),
        &["viewer-root", "dashboard-open-button"],
    );

    // One change: read the file, apply, save, then set the signal (no guard alive across the set).
    let apply = Callback::new({
        let store = store.clone();
        move |change: SettingsChange| {
            let in_session = settings.peek().clone();
            let done = apply_change(&store, &in_session, change);
            if done.damaged {
                notice.set(Some(SettingsNotice::DamagedFile));
            }
            status.set(done.save_failed.then_some(DialogStatus::SaveFailed));
            settings.set(done.next);
        }
    });

    // "Reset": defaults for everything the program knows (the window's size stays), saved; an
    // open viewer is told through the epoch counter and takes the defaults.
    let reset_now = Callback::new({
        let store = store.clone();
        move |_: ()| {
            let in_session = settings.peek().clone();
            let done = apply_change(&store, &in_session, SettingsChange::ResetAll);
            if done.damaged {
                notice.set(Some(SettingsNotice::DamagedFile));
            }
            status.set(Some(if done.save_failed {
                DialogStatus::SaveFailed
            } else {
                DialogStatus::ResetDone
            }));
            settings.set(done.next);
            let next_epoch = *epoch.peek() + 1;
            epoch.set(next_epoch);
            step.set(ResetStep::Idle);
            modal::focus_by_id("settings-reset-button");
        }
    });
    let cancel_reset = Callback::new(move |_: ()| {
        step.set(ResetStep::Idle);
        modal::focus_by_id("settings-reset-button");
    });
    let escape = Callback::new(move |_: ()| {
        let current = *step.peek();
        match escape_outcome(current) {
            EscapeOutcome::CancelReset => cancel_reset.call(()),
            EscapeOutcome::CloseDialog => open.set(false),
        }
    });
    let close = Callback::new(move |_: ()| open.set(false));

    let system_label = system_default_label(locale(), Locale::from_system());

    rsx! {
        div {
            id: "settings-dialog-root",
            class: "modal-backdrop",
            role: "presentation",
            // The dialog owns the keyboard: nothing it receives reaches the page behind it.
            onkeydown: move |e: Event<KeyboardData>| {
                if let Some(ShortcutAction::Dismiss(_)) =
                    modal::modal_key(&e, "settings-dialog-root", Layer::Dialog)
                {
                    escape.call(());
                }
            },
            section {
                class: "settings-dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "settings-dialog-title",
                div { class: "settings-dialog-header",
                    h2 {
                        id: "settings-dialog-title",
                        {t(locale(), MessageKey::SettingsDialogTitle)}
                    }
                    button {
                        id: "settings-close-button",
                        class: "ghost",
                        onclick: move |_| close.call(()),
                        {t(locale(), MessageKey::SettingsDialogClose)}
                    }
                }

                fieldset {
                    class: "settings-group",
                    "aria-describedby": "settings-language-help",
                    legend { {t(locale(), MessageKey::SettingsLanguageLegend)} }
                    div { class: "settings-option",
                        input {
                            id: "settings-language-system",
                            r#type: "radio",
                            name: "settings-language",
                            checked: selected.is_none(),
                            onchange: move |_| apply.call(SettingsChange::SetLocale(None)),
                            onkeydown: editable_field_keys(escape, None),
                        }
                        label { r#for: "settings-language-system", "{system_label}" }
                    }
                    div { class: "settings-option",
                        input {
                            id: "settings-language-en",
                            r#type: "radio",
                            name: "settings-language",
                            checked: selected == Some(SettingsLocale::English),
                            onchange: move |_| {
                                apply.call(SettingsChange::SetLocale(Some(SettingsLocale::English)))
                            },
                            onkeydown: editable_field_keys(escape, None),
                        }
                        label { r#for: "settings-language-en", {Locale::En.native_name()} }
                    }
                    div { class: "settings-option",
                        input {
                            id: "settings-language-ja",
                            r#type: "radio",
                            name: "settings-language",
                            checked: selected == Some(SettingsLocale::Japanese),
                            onchange: move |_| {
                                apply.call(SettingsChange::SetLocale(Some(SettingsLocale::Japanese)))
                            },
                            onkeydown: editable_field_keys(escape, None),
                        }
                        label { r#for: "settings-language-ja", {Locale::Ja.native_name()} }
                    }
                    p { id: "settings-language-help", class: "muted settings-help",
                        {t(locale(), MessageKey::SettingsLanguageHelp)}
                    }
                }

                // One checkbox is not a group: a plain block with a caption (a fieldset made the screen reader
                // say "Window title, panel" before the checkbox), and the help is the checkbox's own description.
                div { class: "settings-block",
                    div { class: "settings-block-title",
                        span { {t(locale(), MessageKey::SettingsTitleLegend)} }
                    }
                    div { class: "settings-block-body",
                        div { class: "settings-option",
                            input {
                                id: "settings-full-path-checkbox",
                                r#type: "checkbox",
                                "aria-describedby": "settings-full-path-help",
                                checked: show_full_path,
                                onchange: move |e| apply.call(SettingsChange::SetFullPathInTitle(e.checked())),
                                onkeydown: editable_field_keys(escape, None),
                            }
                            label { r#for: "settings-full-path-checkbox",
                                {t(locale(), MessageKey::SettingsFullPathLabel)}
                            }
                        }
                        p { id: "settings-full-path-help", class: "muted settings-help",
                            {t(locale(), MessageKey::SettingsFullPathHelp)}
                        }
                    }
                }

                p { class: "muted settings-help", {t(locale(), MessageKey::SettingsStoredLocally)} }

                // A live region that exists before its text changes (RFC 037 § 5.6.3).
                div { class: "settings-dialog-status", role: "status",
                    if let Some(current) = *status.read() {
                        p {
                            class: if current.is_error() { "toast-error" } else { "settings-done" },
                            {t(locale(), current.message_key())}
                        }
                    }
                }

                if *step.read() == ResetStep::Idle {
                    div { class: "settings-actions",
                        button {
                            id: "settings-show-file-button",
                            class: "ghost",
                            onclick: {
                                let store = store.clone();
                                move |_| {
                                    let result = store
                                        .path()
                                        .map(reveal_in_file_manager)
                                        .unwrap_or(Err(PlatformError::NoParentDirectory));
                                    status.set(
                                        result
                                            .err()
                                            .map(|e| DialogStatus::ShowFileFailed(failure::platform_failed(&e))),
                                    );
                                }
                            },
                            {t(locale(), MessageKey::SettingsShowFile)}
                        }
                        button {
                            id: "settings-reset-button",
                            class: "ghost",
                            onclick: move |_| {
                                status.set(None);
                                step.set(ResetStep::Confirming);
                                modal::focus_by_id("settings-reset-cancel-button");
                            },
                            {t(locale(), MessageKey::SettingsResetButton)}
                        }
                    }
                } else {
                    div { class: "settings-reset-confirm",
                        // Focus moves to Cancel, and a screen reader speaks a button's description, not the text beside it: both
                        // buttons are described by the question.
                        p { id: "settings-reset-question", {t(locale(), MessageKey::SettingsResetQuestion)} }
                        div { class: "settings-actions",
                            button {
                                id: "settings-reset-cancel-button",
                                "aria-describedby": "settings-reset-question",
                                class: "ghost",
                                onclick: move |_| cancel_reset.call(()),
                                {t(locale(), MessageKey::SettingsResetCancel)}
                            }
                            button {
                                id: "settings-reset-confirm-button",
                                "aria-describedby": "settings-reset-question",
                                class: "primary",
                                onclick: move |_| reset_now.call(()),
                                {t(locale(), MessageKey::SettingsResetConfirm)}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
