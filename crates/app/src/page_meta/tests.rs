use super::*;

#[test]
fn language_follows_the_locale() {
    assert_eq!(lang_tag(Locale::En), "en");
    assert_eq!(lang_tag(Locale::Ja), "ja");
}

#[test]
fn title_is_the_app_title_or_file_and_app_title() {
    assert_eq!(title_text("PDF Tile Viewer", None), "PDF Tile Viewer");
    assert_eq!(
        title_text("PDF Tile Viewer", Some("report.pdf")),
        "report.pdf — PDF Tile Viewer"
    );
    assert_eq!(
        title_text("PDF タイルビューア", Some("報告書.pdf")),
        "報告書.pdf — PDF タイルビューア"
    );
}

#[test]
fn the_script_quotes_both_values() {
    let script = meta_script("ja", "a\"b\\c</script>.pdf — App");
    assert!(script.starts_with("document.documentElement.lang = \"ja\";"));
    assert!(script.contains("document.title = \"a\\\"b\\\\c</script>.pdf — App\";"));
}

#[test]
fn the_script_has_no_logic_only_two_assignments() {
    let script = meta_script("en", "T");
    assert_eq!(script.matches('=').count(), 2);
    for word in ["if", "function", "=>", "for ", "while"] {
        assert!(!script.contains(word), "{word}");
    }
}

#[test]
fn the_first_title_follows_the_settings_language() {
    assert_eq!(first_window_title(Some("ja")), "PDF タイルビューア");
    assert_eq!(first_window_title(Some("ja-JP")), "PDF タイルビューア");
    assert_eq!(first_window_title(Some("en")), "PDF Tile Viewer");
    // Another language is English, as documented (RFC 031 § 3.4).
    assert_eq!(first_window_title(Some("fr")), "PDF Tile Viewer");
}

#[test]
fn the_first_title_is_the_title_the_app_sets_itself() {
    // The same rule and the same catalog as `app.rs`: whatever the preference, the window is not
    // re-titled to a different text when the page starts.
    for preference in [None, Some("ja"), Some("en"), Some("de"), Some("not a tag!")] {
        assert_eq!(
            first_window_title(preference),
            t(Locale::resolve(preference), MessageKey::AppTitle),
            "{preference:?}"
        );
    }
}

#[test]
fn the_window_is_created_with_that_title_and_the_rule_is_not_copied() {
    // `main.rs` calls the one function with the settings value; it holds no copy of the language rule.
    let main = include_str!("../main.rs");
    assert!(main.contains("page_meta::first_window_title("));
    assert!(main.contains("settings.ui.locale.as_deref()"));
    assert!(
        !main.contains("en::message"),
        "the first title must not be the English catalog text"
    );
    for word in ["from_tag", "from_system", "choose_locale", "get_locales"] {
        assert!(
            !main.contains(word),
            "`{word}` in main.rs: a second copy of the language rule"
        );
    }
}
