use super::*;
use crate::settings::PagesPerRowPreference;

/// Settings in which every field differs from the default, so that "untouched" is observable.
fn busy() -> AppSettingsV1 {
    let mut s = AppSettingsV1::default();
    s.ui.locale = Some("ja".into());
    s.viewer.default_scale = 1.6;
    s.viewer.pages_per_row = PagesPerRowPreference::Fixed(3);
    s.viewer.show_page_numbers = true;
    s.viewer.zoom_overlay_scale = 3.1;
    s.viewer.zoom_overlay_alpha = Some(0.4);
    s.window.width = Some(1280);
    s.window.height = Some(720);
    s.window.maximized = true;
    s.privacy.show_full_path_in_title = true;
    s.privacy.remember_recent_files = true;
    s.privacy.include_full_paths_in_diagnostics = true;
    s.advanced.render_cache_budget_mb = Some(64);
    s.advanced.diagnostics_enabled = true;
    s
}

const ALL_CHANGES: [SettingsChange; 8] = [
    SettingsChange::SetLocale(None),
    SettingsChange::SetLocale(Some(SettingsLocale::English)),
    SettingsChange::SetLocale(Some(SettingsLocale::Japanese)),
    SettingsChange::SetFullPathInTitle(true),
    SettingsChange::SetFullPathInTitle(false),
    SettingsChange::SetRememberRecentFiles(true),
    SettingsChange::SetRememberRecentFiles(false),
    SettingsChange::ResetAll,
];

#[test]
fn set_locale_writes_the_two_tags_and_null() {
    let s = apply(
        AppSettingsV1::default(),
        SettingsChange::SetLocale(Some(SettingsLocale::English)),
    );
    assert_eq!(s.ui.locale.as_deref(), Some("en"));
    let s = apply(s, SettingsChange::SetLocale(Some(SettingsLocale::Japanese)));
    assert_eq!(s.ui.locale.as_deref(), Some("ja"));
    let s = apply(s, SettingsChange::SetLocale(None));
    assert_eq!(s.ui.locale, None);
}

#[test]
fn set_locale_replaces_a_hand_written_value_with_a_clean_tag() {
    let mut s = AppSettingsV1::default();
    s.ui.locale = Some("ja_JP.UTF-8".into());
    let s = apply(s, SettingsChange::SetLocale(Some(SettingsLocale::Japanese)));
    assert_eq!(s.ui.locale.as_deref(), Some("ja"));
}

#[test]
fn the_title_checkbox_writes_only_its_key() {
    let s = apply(
        AppSettingsV1::default(),
        SettingsChange::SetFullPathInTitle(true),
    );
    assert!(s.privacy.show_full_path_in_title);
    let s = apply(s, SettingsChange::SetFullPathInTitle(false));
    assert_eq!(s, AppSettingsV1::default());
}

#[test]
fn the_remember_checkbox_writes_only_its_key_and_reset_turns_it_off() {
    let s = apply(
        AppSettingsV1::default(),
        SettingsChange::SetRememberRecentFiles(true),
    );
    assert!(s.privacy.remember_recent_files);
    let mut expected = AppSettingsV1::default();
    expected.privacy.remember_recent_files = true;
    assert_eq!(s, expected, "no other value changed");
    let s = apply(s, SettingsChange::ResetAll);
    assert!(
        !s.privacy.remember_recent_files,
        "Reset is back to off (RFC 032 § 5.6)"
    );
    let s = apply(s, SettingsChange::SetRememberRecentFiles(false));
    assert_eq!(s, AppSettingsV1::default());
}

#[test]
fn a_change_never_touches_another_value() {
    let before = busy();

    let after = apply(before.clone(), SettingsChange::SetLocale(None));
    let mut expected = before.clone();
    expected.ui.locale = None;
    assert_eq!(after, expected);

    let after = apply(before.clone(), SettingsChange::SetFullPathInTitle(false));
    let mut expected = before.clone();
    expected.privacy.show_full_path_in_title = false;
    assert_eq!(after, expected);
}

#[test]
fn every_change_is_idempotent() {
    for change in ALL_CHANGES {
        let once = apply(busy(), change);
        let twice = apply(once.clone(), change);
        assert_eq!(once, twice, "{change:?}");
    }
}

#[test]
fn reset_restores_every_value_the_program_knows_except_the_window() {
    let after = apply(busy(), SettingsChange::ResetAll);
    let expected = AppSettingsV1 {
        window: busy().window,
        ..AppSettingsV1::default()
    };
    assert_eq!(after, expected);
    // spelled out, so a reader sees what a user gets back
    assert_eq!(after.ui.locale, None);
    assert_eq!(after.viewer.default_scale, 1.0);
    assert_eq!(after.viewer.pages_per_row, PagesPerRowPreference::Auto);
    assert!(!after.viewer.show_page_numbers);
    assert!(!after.privacy.show_full_path_in_title);
    assert_eq!(after.window.width, Some(1280));
    assert_eq!(after.window.height, Some(720));
}

#[test]
fn reset_of_defaults_is_the_identity() {
    assert_eq!(
        apply(AppSettingsV1::default(), SettingsChange::ResetAll),
        AppSettingsV1::default()
    );
}

#[test]
fn the_selected_radio_is_the_language_in_use() {
    use SettingsLocale::*;
    assert_eq!(selected_language(None), None);
    assert_eq!(selected_language(Some("en")), Some(English));
    assert_eq!(selected_language(Some("ja")), Some(Japanese));
    // hand-written spellings select the same radio as the clean tag
    assert_eq!(selected_language(Some("ja_JP.UTF-8")), Some(Japanese));
    assert_eq!(selected_language(Some("EN-us")), Some(English));
    // a language the app does not have is shown in English, so English is what is selected
    assert_eq!(selected_language(Some("fr")), Some(English));
    // not a tag: behaves as unset
    for junk in ["", "123", "a b", "POSIX", "ja "] {
        assert_eq!(selected_language(Some(junk)), None, "{junk:?}");
    }
}

#[test]
fn what_the_dialog_writes_selects_its_own_radio() {
    for language in [SettingsLocale::English, SettingsLocale::Japanese] {
        let s = apply(
            AppSettingsV1::default(),
            SettingsChange::SetLocale(Some(language)),
        );
        assert_eq!(selected_language(s.ui.locale.as_deref()), Some(language));
    }
}
