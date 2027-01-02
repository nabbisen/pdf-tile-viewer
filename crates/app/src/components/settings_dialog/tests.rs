//! Level 1–2 evidence for the Settings dialog (RFC 044 §§ 4.5, 7): the open logic, the Escape
//! rule, the status texts, the catalog, and the markup properties asserted on the source (there is
//! no headless renderer in this project; the same properties are then looked at once in the real
//! window).

use domain::settings::change::SettingsLocale;
use domain::shortcuts::{
    Dismissal, KeyDescriptor, Layer, ShortcutAction, ShortcutContext, resolve,
};

use super::*;
use crate::tests::source_scan::element_blocks;

const DIALOG: &str = include_str!("../settings_dialog.rs");
const DASHBOARD: &str = include_str!("../../screens/dashboard.rs");
const TOOLBAR: &str = include_str!("../../screens/viewer/toolbar.rs");
const VIEWER: &str = include_str!("../../screens/viewer.rs");
const APP: &str = include_str!("../../app.rs");

/// The keys the dialog adds to the catalog.
const NEW_KEYS: [MessageKey; 16] = [
    MessageKey::SettingsButton,
    MessageKey::SettingsDialogTitle,
    MessageKey::SettingsDialogClose,
    MessageKey::SettingsLanguageLegend,
    MessageKey::SettingsLanguageSystem,
    MessageKey::SettingsLanguageNow,
    MessageKey::SettingsLanguageHelp,
    MessageKey::SettingsTitleLegend,
    MessageKey::SettingsFullPathLabel,
    MessageKey::SettingsFullPathHelp,
    MessageKey::SettingsStoredLocally,
    MessageKey::SettingsResetButton,
    MessageKey::SettingsResetQuestion,
    MessageKey::SettingsResetConfirm,
    MessageKey::SettingsResetCancel,
    MessageKey::SettingsStatusResetDone,
];

// ── open logic ────────────────────────────────────────────────────────────────

#[test]
fn the_dialog_opens_only_when_no_other_layer_is_open() {
    assert!(may_open(OpenLayers::default()));
    for blocked in [
        OpenLayers {
            settings_dialog: true,
            ..OpenLayers::default()
        },
        OpenLayers {
            zoom_overlay: true,
            ..OpenLayers::default()
        },
        OpenLayers {
            password_prompt: true,
            ..OpenLayers::default()
        },
    ] {
        assert!(!may_open(blocked), "{blocked:?}");
    }
}

#[test]
fn escape_closes_exactly_one_thing() {
    assert_eq!(
        escape_outcome(ResetStep::Confirming),
        EscapeOutcome::CancelReset
    );
    assert_eq!(escape_outcome(ResetStep::Idle), EscapeOutcome::CloseDialog);
}

#[test]
fn no_key_opens_settings_and_no_base_shortcut_fires_with_the_dialog_open() {
    // The compiler enforces the first half: this match has no wildcard, so a new action (a
    // "settings" shortcut) cannot exist without someone deciding here.
    fn is_not_settings(action: ShortcutAction) -> bool {
        match action {
            ShortcutAction::ToggleZen
            | ShortcutAction::ScaleUp
            | ShortcutAction::ScaleDown
            | ShortcutAction::ResetScale
            | ShortcutAction::ZoomScaleUp
            | ShortcutAction::ZoomScaleDown
            | ShortcutAction::ZoomPrev
            | ShortcutAction::ZoomNext
            | ShortcutAction::ZoomFirst
            | ShortcutAction::ZoomLast
            | ShortcutAction::Scroll(_)
            | ShortcutAction::SearchNext
            | ShortcutAction::SearchPrevious
            | ShortcutAction::Dismiss(_) => true,
        }
    }
    let mut keys: Vec<KeyDescriptor> = (0x20u8..0x7f)
        .map(|b| KeyDescriptor::Character(b as char))
        .collect();
    keys.extend([
        KeyDescriptor::Escape,
        KeyDescriptor::ArrowLeft,
        KeyDescriptor::ArrowRight,
        KeyDescriptor::ArrowUp,
        KeyDescriptor::ArrowDown,
        KeyDescriptor::PageUp,
        KeyDescriptor::PageDown,
        KeyDescriptor::Home,
        KeyDescriptor::End,
        KeyDescriptor::F3 { shift: false },
        KeyDescriptor::F3 { shift: true },
        KeyDescriptor::Other,
    ]);
    for layer in [
        Layer::Base,
        Layer::Outline,
        Layer::Search,
        Layer::Zoom,
        Layer::Dialog,
    ] {
        for zen in [false, true] {
            for key in &keys {
                if let Some(action) = resolve(
                    ShortcutContext {
                        top_layer: layer,
                        zen,
                        search_running: false,
                    },
                    key,
                ) {
                    assert!(is_not_settings(action));
                    // with the dialog on top, only dismissing resolves
                    if layer == Layer::Dialog {
                        assert_eq!(action, ShortcutAction::Dismiss(Dismissal::Dialog));
                    }
                }
            }
        }
    }
}

#[test]
fn the_dialog_flag_is_set_in_one_place_only() {
    // Only the Settings button opens it (the `true` below), nothing in the viewer's key handling.
    let mut files_with_flag = Vec::new();
    for (name, source) in [
        ("dialog", DIALOG),
        ("dashboard", DASHBOARD),
        ("toolbar", TOOLBAR),
        ("viewer", VIEWER),
        ("app", APP),
    ] {
        if source.contains("SettingsDialogOpen") {
            files_with_flag.push(name);
        }
    }
    assert_eq!(files_with_flag, ["dialog", "app"]);
    assert_eq!(DIALOG.matches("open.set(true)").count(), 1);
    assert!(!VIEWER.contains("SettingsDialog"));
}

// ── texts ─────────────────────────────────────────────────────────────────────

#[test]
fn every_dialog_text_exists_in_both_languages_and_differs_between_them() {
    for key in NEW_KEYS {
        let en = t(Locale::En, key);
        let ja = t(Locale::Ja, key);
        assert!(!en.is_empty() && !ja.is_empty(), "{key:?}");
        assert!(
            crate::i18n::ja::message(key).is_some(),
            "{key:?} has no Japanese text"
        );
    }
    // the words that are the same in both languages by design
    let same_in_both = [
        // "Settings" is written 設定 in Japanese, so nothing here should be equal
    ];
    for key in NEW_KEYS {
        if !same_in_both.contains(&key) {
            assert_ne!(t(Locale::En, key), t(Locale::Ja, key), "{key:?}");
        }
    }
}

#[test]
fn language_names_are_written_in_their_own_language_and_never_translated() {
    assert_eq!(Locale::En.native_name(), "English");
    assert_eq!(Locale::Ja.native_name(), "日本語");
    // not a catalog entry: it cannot differ by interface language
    for locale in [Locale::En, Locale::Ja] {
        let label = system_default_label(locale, Locale::Ja);
        assert!(label.contains("日本語"), "{label}");
        let label = system_default_label(locale, Locale::En);
        assert!(label.contains("English"), "{label}");
    }
}

#[test]
fn the_system_default_label_says_what_the_system_gives() {
    assert_eq!(
        system_default_label(Locale::En, Locale::Ja),
        "System default (now: 日本語)"
    );
    assert_eq!(
        system_default_label(Locale::Ja, Locale::En),
        "システムの設定に従う（現在：English）"
    );
    assert_eq!(
        system_default_label(Locale::Ja, Locale::Ja),
        "システムの設定に従う（現在：日本語）"
    );
}

#[test]
fn the_japanese_label_uses_no_ascii_punctuation() {
    // Japanese typography: full-width brackets and colon (owner decision, 2.1.0 release candidate).
    for system in [Locale::En, Locale::Ja] {
        let label = system_default_label(Locale::Ja, system);
        assert!(!label.contains(['(', ')', ':']), "{label}");
    }
}

#[test]
fn no_dialog_text_or_status_contains_a_path() {
    let mut keys: Vec<MessageKey> = NEW_KEYS.to_vec();
    keys.extend([
        MessageKey::SettingsNoticeSaveFailed,
        MessageKey::SettingsShowFile,
    ]);
    for locale in [Locale::En, Locale::Ja] {
        for key in &keys {
            let text = t(locale, *key);
            for forbidden in ["/", "\\", ".json", "~", "C:"] {
                assert!(!text.contains(forbidden), "{key:?} {locale:?}: {text}");
            }
        }
    }
}

#[test]
fn the_status_texts_are_keys_and_the_save_failure_is_the_one_sentence_of_rfc_031() {
    assert_eq!(
        DialogStatus::SaveFailed.message_key(),
        MessageKey::SettingsNoticeSaveFailed
    );
    assert_eq!(
        DialogStatus::ShowFileFailed(MessageKey::ErrRevealFailed).message_key(),
        MessageKey::ErrRevealFailed
    );
    assert_eq!(
        DialogStatus::ResetDone.message_key(),
        MessageKey::SettingsStatusResetDone
    );
    assert!(DialogStatus::SaveFailed.is_error());
    assert!(!DialogStatus::ResetDone.is_error());
}

// ── focus on opening ──────────────────────────────────────────────────────────

#[test]
fn focus_on_opening_is_the_selected_language_radio() {
    assert_eq!(language_radio_id(None), "settings-language-system");
    assert_eq!(
        language_radio_id(Some(SettingsLocale::English)),
        "settings-language-en"
    );
    assert_eq!(
        language_radio_id(Some(SettingsLocale::Japanese)),
        "settings-language-ja"
    );
    // each id is a real radio of the markup, and the modal is told this id
    for id in [
        "settings-language-system",
        "settings-language-en",
        "settings-language-ja",
    ] {
        assert!(DIALOG.contains(&format!("id: \"{id}\"")), "{id}");
    }
    assert!(DIALOG.contains("language_radio_id(selected)"));
}

// ── markup properties (RFC 044 § 4.5), asserted on the source ─────────────────

#[test]
fn the_dialog_is_a_labelled_modal_dialog_on_the_shared_contract() {
    for needle in [
        "role: \"dialog\"",
        "\"aria-modal\": \"true\"",
        "\"aria-labelledby\": \"settings-dialog-title\"",
        "id: \"settings-dialog-title\"",
        "modal::use_modal(",
        "modal::modal_key(&e, \"settings-dialog-root\", Layer::Dialog)",
    ] {
        assert!(DIALOG.contains(needle), "missing {needle}");
    }
    // the title is the heading the dialog is labelled by
    let heading = element_blocks(DIALOG, "h2");
    assert_eq!(heading.len(), 1);
    assert!(heading[0].text.contains("settings-dialog-title"));
    // the root and the modal agree on the id
    assert_eq!(DIALOG.matches("\"settings-dialog-root\"").count(), 3);
    // fallbacks for a vanished opener: the viewer, else the dashboard's first button
    assert!(DIALOG.contains("&[\"viewer-root\", \"dashboard-open-button\"]"));
    // no Save, no Apply
    for key in ["Save", "Apply"] {
        assert!(!DIALOG.contains(&format!("MessageKey::Settings{key}")));
    }
}

#[test]
fn the_languages_are_three_native_radios_in_one_named_group() {
    let radios: Vec<_> = element_blocks(DIALOG, "input")
        .into_iter()
        .filter(|b| b.text.contains("r#type: \"radio\""))
        .collect();
    assert_eq!(radios.len(), 3);
    for radio in &radios {
        assert!(radio.text.contains("name: \"settings-language\""));
        assert!(radio.text.contains("checked:"));
        assert!(radio.text.contains("onchange:"));
    }
    // a fieldset with a legend names the one real group (the three language radios); the single check box is
    // not a group: a plain block with a caption, its help attached to the check box itself (B3 batch 2, U1)
    let fieldsets = element_blocks(DIALOG, "fieldset");
    assert_eq!(fieldsets.len(), 1);
    assert!(fieldsets[0].text.contains("legend {"));
    assert!(fieldsets[0].text.contains("SettingsLanguageLegend"));
    let checkbox = element_blocks(DIALOG, "input")
        .into_iter()
        .find(|b| b.text.contains("settings-full-path-checkbox"))
        .expect("the check box");
    assert!(
        checkbox
            .text
            .contains("\"aria-describedby\": \"settings-full-path-help\"")
    );
    assert_eq!(DIALOG.matches("id: \"settings-full-path-help\"").count(), 1);
}

#[test]
fn every_control_has_a_label_or_a_text_name() {
    // each input has an id with a `label for` pointing at it
    let inputs = element_blocks(DIALOG, "input");
    assert_eq!(
        inputs.len(),
        5,
        "three radios and two checkboxes (RFC 032 adds one)"
    );
    for input in &inputs {
        let id = input
            .text
            .split("id: \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("an id");
        assert!(
            DIALOG.contains(&format!("r#for: \"{id}\"")),
            "no label for {id}"
        );
    }
    assert!(DIALOG.contains("r#type: \"checkbox\""));
    // each button has a text name from the catalog (no glyph-only button)
    let buttons = element_blocks(DIALOG, "button");
    assert_eq!(
        buttons.len(),
        7,
        "settings, close, clear the list, show file, reset, cancel, confirm"
    );
    for button in &buttons {
        assert!(button.text.contains("{t(locale()"), "{}", button.text);
    }
}

#[test]
fn the_status_region_exists_before_its_text() {
    // one region; the conditional text is inside the region element, so the live region is in the
    // page while it is empty (RFC 037 § 5.6.3)
    assert_eq!(DIALOG.matches("role: \"status\"").count(), 1);
    let region = element_blocks(DIALOG, "div")
        .into_iter()
        .find(|b| b.text.contains("role: \"status\""))
        .expect("the region element");
    assert!(
        region
            .text
            .contains("if let Some(current) = *status.read()")
    );
    assert!(
        region.text.find("role: \"status\"") < region.text.find("if let Some(current)"),
        "the region opens before its conditional text"
    );
}

#[test]
fn every_input_keeps_its_keys_out_of_the_viewer() {
    // (the crate-wide guard also checks this; here, the radios and the checkbox in particular)
    for input in element_blocks(DIALOG, "input") {
        assert!(input.text.contains("editable_field_keys(escape, None)"));
    }
}

#[test]
fn no_text_is_hard_coded_in_the_dialog() {
    // a quoted literal on a line of its own is a text child; only the gear glyph is allowed
    for line in DIALOG.lines() {
        let line = line.trim();
        if line.starts_with('"') && line.ends_with('"') && line.len() > 2 {
            assert_eq!(line, "\"⚙ \"", "hard-coded text: {line}");
        }
    }
}

#[test]
fn the_reset_is_two_steps_with_focus_on_cancel() {
    assert!(DIALOG.contains("modal::focus_by_id(\"settings-reset-cancel-button\")"));
    // after Reset and after Cancel the first state's button gets the focus back
    assert_eq!(
        DIALOG
            .matches("modal::focus_by_id(\"settings-reset-button\")")
            .count(),
        2
    );
    // an open viewer is told about a completed reset
    assert!(DIALOG.contains("epoch.set(next_epoch)"));
    assert!(VIEWER.contains("SettingsResetEpoch"));
}

/// A screen reader speaks a focused button's name and description, not the paragraph beside it. Focus lands on Cancel, so
/// both buttons carry the question as their description.
#[test]
fn the_reset_question_is_the_description_of_both_of_its_buttons() {
    let paragraphs = element_blocks(DIALOG, "p");
    let question = paragraphs
        .iter()
        .find(|p| p.text.contains("MessageKey::SettingsResetQuestion"))
        .expect("the reset question");
    assert!(question.text.contains("id: \"settings-reset-question\""));
    assert_eq!(DIALOG.matches("id: \"settings-reset-question\"").count(), 1);
    let buttons = element_blocks(DIALOG, "button");
    for id in [
        "settings-reset-cancel-button",
        "settings-reset-confirm-button",
    ] {
        let button = buttons
            .iter()
            .find(|b| b.text.contains(&format!("id: \"{id}\"")))
            .unwrap_or_else(|| panic!("no button {id}"));
        assert!(
            button
                .text
                .contains("\"aria-describedby\": \"settings-reset-question\""),
            "{id} is not described by the question"
        );
    }
}

// ── the two entry points ──────────────────────────────────────────────────────

#[test]
fn settings_is_offered_on_the_dashboard_and_the_toolbar_only() {
    assert!(DASHBOARD.contains("id: \"dashboard-settings-button\""));
    assert!(TOOLBAR.contains("id: \"viewer-settings-button\""));
    assert_eq!(DASHBOARD.matches("SettingsButton {").count(), 1);
    assert_eq!(TOOLBAR.matches("SettingsButton {").count(), 1);
    // not in zen mode: the toolbar is not rendered there
    // (a Windows checkout may have CRLF line ends: compare with LF)
    assert!(
        VIEWER
            .replace("\r\n", "\n")
            .contains("if !in_zen {\n                ViewerToolbar {")
    );
}

#[test]
fn the_button_has_a_visible_text_and_the_same_accessible_name() {
    let buttons = element_blocks(DIALOG, "button");
    let open = buttons
        .iter()
        .find(|b| b.text.contains("settings-open-btn"))
        .expect("the Settings button");
    assert!(
        open.text
            .contains("\"aria-label\": t(locale(), MessageKey::SettingsButton)")
    );
    assert!(
        open.text
            .contains("{t(locale(), MessageKey::SettingsButton)}")
    );
    // the gear is decoration
    assert!(open.text.contains("\"aria-hidden\": \"true\""));
}

#[test]
fn the_app_renders_the_dialog_only_while_open() {
    assert!(
        APP.replace("\r\n", "\n")
            .contains("if *settings_dialog_open.read() {\n                SettingsDialog {}")
    );
}

// ── the viewer follows the settings (RFC 044 handoff item 2) ──────────────────

#[test]
fn the_zero_key_targets_the_one_default_scale_and_nothing_else() {
    // The default is the named constant, which `ViewerSettings::default()` also uses (one literal).
    assert_eq!(
        domain::settings::ViewerSettings::default().default_scale,
        domain::settings::DEFAULT_SCALE
    );
    assert_eq!(domain::settings::DEFAULT_SCALE, 1.0);
    // The handler's target is exactly that constant ...
    assert!(
        VIEWER
            .contains("ShortcutAction::ResetScale => change_scale(ScaleChange::To(DEFAULT_SCALE))")
    );
    // ... and cannot be the live settings signal, a value kept per document, or a literal.
    let handler = VIEWER
        .lines()
        .find(|line| line.contains("ShortcutAction::ResetScale"))
        .expect("the handler");
    for forbidden in ["settings", "peek()", "read()", "default_scale", "1.0"] {
        assert!(
            !handler.contains(forbidden),
            "`0` must not use {forbidden}: {handler}"
        );
    }
    // no "opened with" signal kept alongside; the only readers of `default_scale` are the scale
    // at mount and the reset effect
    assert_eq!(VIEWER.matches("default_scale").count(), 2);
    assert!(!VIEWER.contains("let mut default_scale"));
    assert!(!VIEWER.contains("let default_scale = settings.read()"));
}

// ── recent files (RFC 032) ───────────────────────────────────────────────────

use crate::i18n::{Locale, t};

#[test]
fn the_remember_checkbox_has_its_help_as_a_description_and_the_clear_button_keeps_focus_when_unavailable()
 {
    let checkbox = element_blocks(DIALOG, "input")
        .into_iter()
        .find(|b| b.text.contains("settings-remember-checkbox"))
        .expect("the remember check box");
    assert!(
        checkbox
            .text
            .contains("\"aria-describedby\": \"settings-remember-help\"")
    );
    assert_eq!(DIALOG.matches("id: \"settings-remember-help\"").count(), 1);
    let button = element_blocks(DIALOG, "button")
        .into_iter()
        .find(|b| b.text.contains("settings-clear-list-button"))
        .expect("the Clear button");
    // `aria-disabled`, never `disabled`: the focus must stay on the button after it empties the list
    assert!(button.text.contains("\"aria-disabled\""));
    assert!(!button.text.contains("disabled:"));
    assert!(button.text.contains("SettingsClearListButton"));
}

#[test]
fn the_help_says_paths_folder_this_computer_and_erases_in_both_languages() {
    // RFC 032 § 5.1: the sentence must say all four; the label alone would not tell that the folder is kept.
    let en = t(Locale::En, MessageKey::SettingsRememberHelp);
    for word in ["paths", "folder", "this computer", "erases"] {
        assert!(en.contains(word), "{word} missing in: {en}");
    }
    let ja = t(Locale::Ja, MessageKey::SettingsRememberHelp);
    for word in ["パス", "フォルダー", "このコンピューター", "消去"] {
        assert!(ja.contains(word), "{word} missing in: {ja}");
    }
    assert_ne!(en, ja);
}

#[test]
fn the_texts_of_the_recent_files_controls_exist_in_both_languages() {
    for key in [
        MessageKey::RecentFilesHeading,
        MessageKey::SettingsRecentLegend,
        MessageKey::SettingsRememberLabel,
        MessageKey::SettingsRememberHelp,
        MessageKey::SettingsClearListButton,
        MessageKey::SettingsStatusSavedListErased,
        MessageKey::SettingsStatusSavedListErasedShort,
        MessageKey::SettingsStatusListCleared,
        MessageKey::SettingsStatusEraseFailed,
        MessageKey::SettingsStatusListNotSaved,
        MessageKey::SettingsResetQuestion,
    ] {
        assert!(
            crate::i18n::ja::message(key).is_some(),
            "{key:?} has no Japanese text"
        );
        assert_ne!(t(Locale::Ja, key), t(Locale::En, key), "{key:?}");
    }
    assert_eq!(
        t(Locale::En, MessageKey::SettingsRememberLabel),
        "Remember recently opened files between runs"
    );
    assert_eq!(
        t(Locale::En, MessageKey::SettingsClearListButton),
        "Clear the list"
    );
    assert_eq!(
        t(Locale::En, MessageKey::SettingsStatusSavedListErased),
        "Saved list erased. The list on the dashboard stays until you close the app."
    );
}

#[test]
fn the_notice_after_erasing_is_the_short_one_when_the_dashboard_list_is_empty() {
    use DialogStatus as S;
    // a list shown: the whole sentence; no list: its first half only
    assert_eq!(saved_list_erased_status(false), S::SavedListErased);
    assert_eq!(saved_list_erased_status(true), S::SavedListErasedNoList);
    assert!(!S::SavedListErasedNoList.is_error());
    let en = t(Locale::En, S::SavedListErasedNoList.message_key());
    assert_eq!(en, "Saved list erased.");
    let ja = t(Locale::Ja, S::SavedListErasedNoList.message_key());
    assert_eq!(ja, "保存した一覧を消去しました。");
    // the short text is the first half of the long one, in both languages
    let long_en = t(Locale::En, S::SavedListErased.message_key());
    let long_ja = t(Locale::Ja, S::SavedListErased.message_key());
    assert!(long_en.starts_with(en) && long_en.len() > en.len());
    assert!(long_ja.starts_with(ja) && long_ja.len() > ja.len());
}

#[test]
fn the_failed_save_line_on_the_dashboard_has_both_languages_and_a_polite_status_region() {
    assert_eq!(
        t(Locale::En, MessageKey::SettingsStatusListNotSaved),
        "The list could not be saved on this computer. It is kept until you close the app."
    );
    assert_eq!(
        t(Locale::Ja, MessageKey::SettingsStatusListNotSaved),
        "一覧をこのコンピューターに保存できませんでした。アプリを閉じるまでは保持されます。"
    );
    let dashboard = include_str!("../../screens/dashboard.rs");
    assert_eq!(
        dashboard
            .matches("MessageKey::SettingsStatusListNotSaved")
            .count(),
        1
    );
    // the region exists before its text does, and is polite
    let region = dashboard
        .lines()
        .skip_while(|l| !l.contains("role: \"status\""))
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(region.contains("\"aria-live\": \"polite\""), "{region}");
    assert!(region.contains("if save_failed_line"), "{region}");
}

#[test]
fn the_reset_question_names_the_saved_list_in_both_languages() {
    assert!(
        t(Locale::En, MessageKey::SettingsResetQuestion).contains("saved list of recent files")
    );
    assert!(t(Locale::Ja, MessageKey::SettingsResetQuestion).contains("最近のファイル"));
    // the RFC 031 wording is kept as the start of the sentence
    assert!(
        t(Locale::En, MessageKey::SettingsResetQuestion)
            .starts_with("Reset all settings, including zoom and column choices?")
    );
}

#[test]
fn the_new_statuses_are_errors_only_where_something_failed_and_no_status_text_has_a_path() {
    use DialogStatus as S;
    assert!(S::EraseFailed.is_error() && S::ListNotSaved.is_error());
    assert!(!S::SavedListErased.is_error() && !S::ListCleared.is_error());
    for status in [
        S::SavedListErased,
        S::SavedListErasedNoList,
        S::ListCleared,
        S::EraseFailed,
        S::ListNotSaved,
    ] {
        for locale in [Locale::En, Locale::Ja] {
            let text = t(locale, status.message_key());
            assert!(
                !text.contains('/') && !text.contains('\\'),
                "{status:?}: {text}"
            );
        }
    }
    // the file's location is added in one place, only for the failed erase, from the data file's own store
    assert_eq!(DIALOG.matches("erase_failed_location").count(), 2);
    assert!(DIALOG.contains("if current == DialogStatus::EraseFailed"));
}

#[test]
fn the_dialog_goes_through_the_one_gate_for_every_change_of_the_saved_list() {
    // The dialog never builds a file itself: it calls `recent_files_state`, which writes only through `save_if_on`.
    assert!(!DIALOG.contains(".save("));
    assert!(!DIALOG.contains("domain::recent_files"));
    for call in ["switched_on(", "switched_off(", "clear(", "reset("] {
        assert_eq!(
            DIALOG
                .matches(&format!("recent_files_state::{call}"))
                .count(),
            1,
            "{call}"
        );
    }
}
