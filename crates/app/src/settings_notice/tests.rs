use app_services::settings_service::SettingsLoadOutcome as O;

use super::*;
use crate::i18n::{Locale, t};

const ALL: [SettingsNotice; 5] = [
    SettingsNotice::DamagedFile,
    SettingsNotice::NewerSchema,
    SettingsNotice::NoConfigDir,
    SettingsNotice::LocaleUnrecognised,
    SettingsNotice::SaveFailed,
];

#[test]
fn every_notice_has_a_distinct_text_in_both_languages() {
    for locale in [Locale::En, Locale::Ja] {
        let mut seen = Vec::new();
        for notice in ALL {
            let text = t(locale, notice.message_key());
            assert!(!text.is_empty(), "{notice:?} {locale:?}");
            assert!(
                !seen.contains(&text),
                "{notice:?} {locale:?} repeats a text"
            );
            seen.push(text);
        }
    }
    // the Japanese texts are real translations, not the English fallback
    for notice in ALL {
        assert!(crate::i18n::ja::message(notice.message_key()).is_some());
        assert_ne!(
            t(Locale::Ja, notice.message_key()),
            t(Locale::En, notice.message_key())
        );
    }
}

#[test]
fn no_notice_text_or_button_label_contains_a_path() {
    // RFC 037 § 5.1 / RFC 031 § 3.1: the notice never names the file or the folder.
    let mut keys: Vec<MessageKey> = ALL.iter().map(|n| n.message_key()).collect();
    keys.extend([
        MessageKey::SettingsNoticeDismiss,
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
fn the_startup_notice_follows_the_load_outcome() {
    assert_eq!(startup_notice(O::Loaded, false), None);
    assert_eq!(startup_notice(O::DefaultsMissingFile, false), None);
    assert_eq!(
        startup_notice(O::DefaultsAfterBackup, false),
        Some(SettingsNotice::DamagedFile)
    );
    assert_eq!(
        startup_notice(O::NewerSchema, false),
        Some(SettingsNotice::NewerSchema)
    );
    assert_eq!(
        startup_notice(O::DefaultsNoConfigDir, false),
        Some(SettingsNotice::NoConfigDir)
    );
    for outcome in [O::Loaded, O::DefaultsMissingFile] {
        assert_eq!(
            startup_notice(outcome, true),
            Some(SettingsNotice::LocaleUnrecognised)
        );
    }
}

#[test]
fn a_more_serious_notice_wins_over_the_language_notice() {
    for outcome in [
        O::DefaultsAfterBackup,
        O::DefaultsNoConfigDir,
        O::NewerSchema,
    ] {
        assert_ne!(
            startup_notice(outcome, true),
            Some(SettingsNotice::LocaleUnrecognised),
            "{outcome:?}"
        );
    }
}

#[test]
fn only_the_damaged_file_notice_offers_the_settings_file() {
    for notice in ALL {
        assert_eq!(
            notice.offers_settings_file(),
            notice == SettingsNotice::DamagedFile,
            "{notice:?}"
        );
    }
}

// ── the region (RFC 031 § 3.1; no headless renderer yet, so a source guard) ─────

const REGION: &str = include_str!("../components/settings_notice_region.rs");
const APP: &str = include_str!("../app.rs");

#[test]
fn the_status_region_exists_before_any_text_and_never_takes_focus() {
    // `role: "status"` opens the element; the conditional text comes after it (so the live region
    // is in the page while empty).
    let region = REGION.find("role: \"status\"").expect("a status region");
    let conditional = REGION
        .find("if let Some(current)")
        .expect("the conditional text");
    assert!(
        region < conditional,
        "the live region must wrap the conditional text"
    );
    assert_eq!(
        REGION.matches("role: \"status\"").count(),
        1,
        "one region only"
    );
    // not a modal, nothing moves the focus into it
    for forbidden in [
        "autofocus",
        "focus_by_id",
        "focus()",
        "Layer::",
        "aria-modal",
        "modal_key",
    ] {
        assert!(
            !REGION.contains(forbidden),
            "the region must not use {forbidden}"
        );
    }
}

#[test]
fn the_app_renders_the_region_unconditionally_and_owns_the_signal() {
    let line = APP
        .lines()
        .find(|line| line.trim() == "SettingsNoticeRegion {}")
        .expect("the app renders the region");
    // an unconditional element: indented like its siblings in the shell, not inside an `if`
    assert!(
        line.starts_with("            SettingsNoticeRegion"),
        "{line:?}"
    );
    assert!(APP.contains("use_context_provider(|| notice)"));
}
