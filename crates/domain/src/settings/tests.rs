use crate::settings::*;

#[test]
fn defaults_match_rfc_008_and_rfc_016_privacy_defaults() {
    let s = AppSettingsV1::default();
    assert_eq!(s.schema_version, SETTINGS_SCHEMA_VERSION);
    assert_eq!(s.viewer.default_scale, 1.0);
    assert_eq!(s.viewer.default_scale, DEFAULT_SCALE);
    assert_eq!(s.viewer.pages_per_row, PagesPerRowPreference::Auto);
    assert!(!s.viewer.show_page_numbers);
    assert_eq!(s.viewer.zoom_overlay_scale, 2.7);
    // RFC 016 §7: safe-by-default privacy.
    assert!(!s.privacy.show_full_path_in_title);
    assert!(!s.privacy.remember_recent_files);
    // RFC 017 §7: locale follows system by default.
    assert!(s.ui.locale.is_none());
}

#[test]
fn unknown_or_missing_fields_fall_back_safely() {
    // RFC 008 §11: invalid settings file falls back safely.
    let parsed: AppSettingsV1 = serde_json::from_str(r#"{"schema_version": 1}"#).unwrap();
    assert_eq!(parsed, AppSettingsV1::default());
}

#[test]
fn out_of_range_values_are_clamped_by_sanitize() {
    let mut s = AppSettingsV1::default();
    s.viewer.default_scale = 99.0;
    s.viewer.pages_per_row = PagesPerRowPreference::Fixed(200);
    s.viewer.zoom_overlay_alpha = Some(7.0);
    let s = s.sanitized();
    assert_eq!(s.viewer.default_scale, 5.0);
    assert_eq!(s.viewer.pages_per_row, PagesPerRowPreference::Fixed(24));
    assert_eq!(s.viewer.zoom_overlay_alpha, Some(1.0));
}

#[test]
fn settings_round_trip_through_json() {
    let s = AppSettingsV1::default();
    let json = serde_json::to_string_pretty(&s).unwrap();
    let back: AppSettingsV1 = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
}

// ── RFC 031 § 3.4: ui.locale ──────────────────────────────────────────────────

#[test]
fn locale_tags_in_every_spelling_people_write() {
    use LocaleTag::*;
    for tag in [
        "ja",
        "JA",
        "Ja",
        "ja-JP",
        "ja_JP",
        "ja_JP.UTF-8",
        "ja_JP.utf8@euro",
        "ja-Jpan-JP",
        "ja.UTF-8",
    ] {
        assert_eq!(normalize_locale_tag(tag), Japanese, "{tag:?}");
    }
    for tag in ["en", "EN", "en-US", "en_US", "en_GB.UTF-8", "en-GB"] {
        assert_eq!(normalize_locale_tag(tag), English, "{tag:?}");
    }
}

#[test]
fn another_well_formed_language_is_english_by_documented_rule() {
    for tag in ["fr", "zh-CN", "zh_CN.UTF-8", "pt-BR", "deu", "fil"] {
        assert_eq!(
            normalize_locale_tag(tag),
            LocaleTag::OtherLanguage,
            "{tag:?}"
        );
    }
}

#[test]
fn a_value_that_is_not_a_language_tag_is_reported_as_such() {
    let thirty_six = "a".repeat(36);
    let thirty_five =
        "a".repeat(8) + "-" + &"b".repeat(8) + "-" + &"c".repeat(8) + "-" + &"d".repeat(8);
    assert_eq!(thirty_five.len(), 35);
    for tag in [
        "",
        "123",
        "j",
        " ja",
        "ja ",
        "j a",
        "ja JP",
        "ja--JP",
        "ja_",
        "-ja",
        ".UTF-8",
        "C",
        "POSIX",
        "ja-日本",
        "日本語",
        "ja-toolongsubtag",
        "abcdefghi", // nine letters: no language subtag is that long
        thirty_six.as_str(),
    ] {
        assert_eq!(normalize_locale_tag(tag), LocaleTag::NotATag, "{tag:?}");
    }
    // exactly 35 characters is still allowed
    assert_eq!(normalize_locale_tag(&thirty_five), LocaleTag::OtherLanguage);
}
