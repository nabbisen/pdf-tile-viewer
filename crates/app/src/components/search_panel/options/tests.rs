//! RFC 053 § 6.1 and § 6.2: the stepping rule over text × options, the status texts for the four
//! settings in both languages, the state at the app root, and the shape of the two checkboxes.

use super::*;
use crate::components::search_panel::{status_text, tests_support};
use crate::state::SearchState;
use crate::tests::source_scan::{app_sources, element_blocks};

const PANEL: &str = include_str!("../options.rs");
const PANEL_FILE: &str = include_str!("../../search_panel.rs");

const ALL_FOUR: [SearchOptions; 4] = [
    SearchOptions {
        match_case: false,
        whole_word: false,
    },
    SearchOptions {
        match_case: true,
        whole_word: false,
    },
    SearchOptions {
        match_case: false,
        whole_word: true,
    },
    SearchOptions {
        match_case: true,
        whole_word: true,
    },
];

// ── the rule: the query is the text and the two options ──────────────────────

#[test]
fn enter_steps_only_when_the_text_and_both_options_are_the_same() {
    for shown in ALL_FOUR {
        let result = shown.query("word");
        for now in ALL_FOUR {
            // the same text, trimmed as the panel trims it
            assert_eq!(
                same_query(&result, "word", now),
                shown == now,
                "shown {shown:?}, now {now:?}"
            );
            assert_eq!(same_query(&result, "  word ", now), shown == now);
            // another text is a new search whatever the options say
            assert!(!same_query(&result, "words", now), "{shown:?} {now:?}");
            assert!(!same_query(&result, "Word", now), "{shown:?} {now:?}");
        }
    }
}

#[test]
fn the_query_carries_the_text_and_the_two_flags_into_the_engine_request() {
    let q = SearchOptions {
        match_case: true,
        whole_word: false,
    }
    .query("art");
    assert_eq!(
        q,
        SearchQuery {
            text: "art".into(),
            case_sensitive: true,
            whole_word: false,
        }
    );
    // both off is exactly the plain query of before the options existed
    assert_eq!(
        SearchOptions::default().query("art"),
        SearchQuery::plain("art")
    );
    // and the options read back from a query are the ones it was made with
    for options in ALL_FOUR {
        assert_eq!(SearchOptions::of(&options.query("x")), options);
    }
}

// ── the status lines name the options of the shown result ────────────────────

#[test]
fn nothing_is_added_when_both_options_are_off() {
    for locale in [Locale::En, Locale::Ja] {
        let off = SearchOptions::default();
        assert_eq!(options_list(locale, off), None);
        assert_eq!(summary_note(locale, off), "");
        assert_eq!(
            no_matches_text(locale, off),
            t(locale, MessageKey::SearchNoMatches)
        );
    }
}

#[test]
fn the_summary_and_the_no_matches_line_for_the_four_settings_in_english() {
    let expected = [
        ("12 matches found / 3p", "No matches found."),
        (
            "12 matches found (match case) / 3p",
            "No matches found (match case).",
        ),
        (
            "12 matches found (whole word) / 3p",
            "No matches found (whole word).",
        ),
        (
            "12 matches found (match case, whole word) / 3p",
            "No matches found (match case, whole word).",
        ),
    ];
    for (options, (summary, none)) in ALL_FOUR.into_iter().zip(expected) {
        assert_eq!(
            tests_support::summary_of(Locale::En, options, 12, 3),
            summary
        );
        assert_eq!(no_matches_text(Locale::En, options), none);
    }
}

#[test]
fn the_summary_and_the_no_matches_line_for_the_four_settings_in_japanese() {
    let expected = [
        ("12 件一致 / 3ページ", "一致するテキストが見つかりません。"),
        (
            "12 件一致（大文字と小文字を区別） / 3ページ",
            "一致するテキストが見つかりません（大文字と小文字を区別）。",
        ),
        (
            "12 件一致（単語単位） / 3ページ",
            "一致するテキストが見つかりません（単語単位）。",
        ),
        (
            "12 件一致（大文字と小文字を区別、単語単位） / 3ページ",
            "一致するテキストが見つかりません（大文字と小文字を区別、単語単位）。",
        ),
    ];
    for (options, (summary, none)) in ALL_FOUR.into_iter().zip(expected) {
        assert_eq!(
            tests_support::summary_of(Locale::Ja, options, 12, 3),
            summary
        );
        assert_eq!(no_matches_text(Locale::Ja, options), none);
    }
}

#[test]
fn the_status_names_the_options_of_the_shown_result_and_the_position_line_is_unchanged() {
    // `status_text` reads the options from the result's own query, never from the checkboxes.
    let options = SearchOptions {
        match_case: false,
        whole_word: true,
    };
    let none = SearchState::NoResults {
        query: options.query("art"),
    };
    assert_eq!(
        status_text(Locale::En, &none, false).as_deref(),
        Some("No matches found (whole word).")
    );
    // the step message of RFC 050 does not carry the options (RFC 053 § 4.3)
    let stepped = tests_support::results_state(options, Some((0, 0)));
    assert_eq!(
        status_text(Locale::En, &stepped, false).as_deref(),
        Some("Match 1 of 2 \u{2014} page 1")
    );
}

#[test]
fn the_whole_word_help_says_the_limits_in_both_languages() {
    let en = t(Locale::En, MessageKey::SearchWholeWordHelp);
    assert!(
        en.contains("digits and underscores belong to the word"),
        "{en}"
    );
    assert!(en.ends_with("It has no effect on Japanese text."), "{en}");
    let ja = t(Locale::Ja, MessageKey::SearchWholeWordHelp);
    assert!(ja.contains("日本語"), "{ja}");
    assert!(ja.contains("効果がありません"), "{ja}");
    assert!(ja.contains("数字") && ja.contains("アンダースコア"), "{ja}");
}

// ── the state lives at the app root and is never written ─────────────────────

#[test]
fn the_options_are_provided_by_the_app_root_and_by_nothing_below_it() {
    let provided = |text: &str| {
        text.matches("use_context_provider(|| SearchOptionsMemory(")
            .count()
    };
    let mut in_root = 0;
    for (path, text) in app_sources() {
        let n = provided(&text);
        if path == std::path::Path::new("app.rs") {
            in_root = n;
        } else {
            assert_eq!(
                n,
                0,
                "{}: a viewer-level value would be lost when another document is opened",
                path.display()
            );
        }
    }
    assert_eq!(in_root, 1);
    // off at every start
    let app = app_sources()
        .into_iter()
        .find(|(p, _)| p == std::path::Path::new("app.rs"))
        .unwrap()
        .1;
    assert!(app.contains("use_signal(SearchOptions::default)"));
}

#[test]
fn the_options_are_not_settings_and_reach_no_file() {
    // no settings field, no settings change, no store call mentions them
    for (path, text) in app_sources() {
        if path.starts_with("components/search_panel") || path == std::path::Path::new("app.rs") {
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                assert!(
                    !(code.contains("SearchOptions")
                        && (code.contains("settings") || code.contains("save"))),
                    "{}:{}: the options must stay out of the settings",
                    path.display(),
                    n + 1
                );
            }
        }
    }
    let domain_settings = include_str!("../../../../../domain/src/settings.rs");
    assert!(!domain_settings.contains("whole_word") && !domain_settings.contains("match_case"));
}

// ── the two checkboxes ───────────────────────────────────────────────────────

fn checkboxes() -> Vec<String> {
    element_blocks(PANEL, "input")
        .into_iter()
        .filter(|b| b.text.contains("r#type: \"checkbox\""))
        .map(|b| b.text.to_string())
        .collect()
}

#[test]
fn the_panel_has_two_checkboxes_never_disabled() {
    let boxes = checkboxes();
    assert_eq!(boxes.len(), 2, "Match case and Whole word");
    for b in &boxes {
        // a disabled control drops the focus in the web view (RFC 050 Part 0)
        assert!(!b.contains("disabled"), "{b}");
        // the keys of the search field: Escape closes the panel, Enter / Shift+Enter submit, F3 bubbles
        assert!(b.contains("search_field_keys(on_escape, on_submit)"));
    }
    // the panel puts this row in, whatever a search is doing
    assert!(PANEL_FILE.contains("SearchOptionsRow { on_escape"));
}

#[test]
fn a_toggle_only_sets_the_option_and_searches_nothing() {
    for b in checkboxes() {
        let change = b
            .lines()
            .find(|l| l.contains("onchange"))
            .expect("an onchange");
        assert!(change.contains("options.with_mut("), "{change}");
        assert!(
            !change.contains("do_search")
                && !change.contains("on_submit")
                && !change.contains("spawn")
        );
    }
}

#[test]
fn whole_word_has_its_description_attached_and_as_its_tooltip() {
    let boxes = checkboxes();
    let whole = boxes
        .iter()
        .find(|b| b.contains("search-whole-word"))
        .unwrap();
    assert!(whole.contains("\"aria-describedby\": \"search-whole-word-help\""));
    // the element it points at exists once, holds the help text and is out of the layout
    assert_eq!(PANEL.matches("id: \"search-whole-word-help\"").count(), 1);
    let helps = element_blocks(PANEL, "span");
    let help = helps
        .iter()
        .find(|b| b.text.contains("search-whole-word-help"))
        .unwrap();
    assert!(help.text.contains("MessageKey::SearchWholeWordHelp"));
    assert!(help.text.contains("class: \"sr-only\""));
    // the same text as the tooltip of its label; Match case has no description
    let labels = element_blocks(PANEL, "label");
    let whole_label = labels
        .iter()
        .find(|b| b.text.contains("search-whole-word"))
        .unwrap();
    assert!(
        whole_label
            .text
            .contains("title: t(locale(), MessageKey::SearchWholeWordHelp)")
    );
    assert!(
        !boxes
            .iter()
            .find(|b| b.contains("search-match-case"))
            .unwrap()
            .contains("describedby")
    );
}

#[test]
fn both_checkboxes_have_their_label_in_the_catalog() {
    let labels = element_blocks(PANEL, "label");
    assert_eq!(labels.len(), 2);
    assert!(
        labels
            .iter()
            .any(|b| b.text.contains("MessageKey::SearchOptionMatchCase)"))
    );
    assert!(
        labels
            .iter()
            .any(|b| b.text.contains("MessageKey::SearchOptionWholeWord)"))
    );
}

#[test]
fn the_options_row_has_no_width_and_no_language_dependent_rule() {
    let css = include_str!("../../../../assets/main.css");
    let rule = |name: &str| {
        css.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name}"))
    };
    for name in [".search-options-row", ".search-option "] {
        let line = rule(name);
        assert!(!line.contains("width"), "{line}");
        assert!(!line.contains(":lang"), "{line}");
    }
    assert!(rule(".search-option ").contains("line-height"));
}

// ── the row, rendered (RFC 053 § 6.2) ────────────────────────────────────────

use dioxus::core::AttributeValue;

#[component]
fn RowHarness() -> Element {
    let locale = use_memo(|| Locale::En);
    use_context_provider(|| locale);
    let memory = use_signal(SearchOptions::default);
    use_context_provider(|| SearchOptionsMemory(memory));
    rsx! { SearchOptionsRow { on_escape: Callback::new(|_| {}), on_submit: Callback::new(|_| {}) } }
}

/// What the first render of the row puts on the page: every attribute as `(name, value)` (static ones from
/// the templates, dynamic ones from the renderer's edits) and every text.
#[derive(Default)]
struct Page {
    attributes: Vec<(String, String)>,
    texts: Vec<String>,
    templates_seen: Vec<usize>,
}

impl Page {
    fn walk(&mut self, node: &dioxus::core::TemplateNode) {
        use dioxus::core::{TemplateAttribute, TemplateNode};
        match node {
            TemplateNode::Element {
                attrs, children, ..
            } => {
                for attr in *attrs {
                    if let TemplateAttribute::Static { name, value, .. } = attr {
                        self.attributes.push((name.to_string(), value.to_string()));
                    }
                }
                for child in *children {
                    self.walk(child);
                }
            }
            TemplateNode::Text { text } => self.texts.push(text.to_string()),
            TemplateNode::Dynamic { .. } => {}
        }
    }
}

impl dioxus::core::WriteMutations for Page {
    fn append_children(&mut self, _: dioxus::core::ElementId, _: usize) {}
    fn assign_node_id(&mut self, _: &'static [u8], _: dioxus::core::ElementId) {}
    fn create_placeholder(&mut self, _: dioxus::core::ElementId) {}
    fn create_text_node(&mut self, value: &str, _: dioxus::core::ElementId) {
        self.texts.push(value.to_string());
    }
    fn load_template(
        &mut self,
        template: dioxus::core::Template,
        _: usize,
        _: dioxus::core::ElementId,
    ) {
        // a template is loaded once per root; read each only once
        let key = template.roots.as_ptr() as usize;
        if !self.templates_seen.contains(&key) {
            self.templates_seen.push(key);
            for root in template.roots {
                self.walk(root);
            }
        }
    }
    fn replace_node_with(&mut self, _: dioxus::core::ElementId, _: usize) {}
    fn replace_placeholder_with_nodes(&mut self, _: &'static [u8], _: usize) {}
    fn insert_nodes_after(&mut self, _: dioxus::core::ElementId, _: usize) {}
    fn insert_nodes_before(&mut self, _: dioxus::core::ElementId, _: usize) {}
    fn set_attribute(
        &mut self,
        name: &'static str,
        _: Option<&'static str>,
        value: &AttributeValue,
        _: dioxus::core::ElementId,
    ) {
        let text = match value {
            AttributeValue::Text(t) => t.clone(),
            AttributeValue::Bool(b) => b.to_string(),
            other => format!("{other:?}"),
        };
        self.attributes.push((name.to_string(), text));
    }
    fn set_node_text(&mut self, _: &str, _: dioxus::core::ElementId) {}
    fn create_event_listener(&mut self, _: &'static str, _: dioxus::core::ElementId) {}
    fn remove_event_listener(&mut self, _: &'static str, _: dioxus::core::ElementId) {}
    fn remove_node(&mut self, _: dioxus::core::ElementId) {}
    fn push_root(&mut self, _: dioxus::core::ElementId) {}
}

fn rendered_row() -> (Vec<(String, String)>, Vec<String>) {
    let mut dom = VirtualDom::new(RowHarness);
    let mut page = Page::default();
    dom.rebuild(&mut page);
    (page.attributes, page.texts)
}

#[test]
fn the_row_renders_two_checkboxes_with_names_the_description_and_no_disabled() {
    let (attributes, texts) = rendered_row();
    let has = |name: &str, value: &str| attributes.iter().any(|(n, v)| n == name && v == value);
    assert_eq!(
        attributes
            .iter()
            .filter(|(n, v)| n == "type" && v == "checkbox")
            .count(),
        2
    );
    assert!(has("id", "search-match-case") && has("id", "search-whole-word"));
    assert!(has("for", "search-match-case") && has("for", "search-whole-word"));
    // the description is attached, exists, and holds the help text; the tooltip is the same text
    assert!(has("aria-describedby", "search-whole-word-help"));
    assert!(has("id", "search-whole-word-help"));
    let help = t(Locale::En, MessageKey::SearchWholeWordHelp);
    assert!(
        texts.iter().any(|t| t == help),
        "the description text is not in the page: {texts:?}"
    );
    assert!(has("title", help));
    // the two names are the catalog's
    assert!(texts.iter().any(|t| t.contains("Match case")));
    assert!(texts.iter().any(|t| t.contains("Whole word")));
    // never disabled; both start unchecked
    assert!(
        !attributes
            .iter()
            .any(|(n, _)| n == "disabled" || n == "readonly"),
        "{attributes:?}"
    );
    assert!(
        attributes
            .iter()
            .filter(|(n, _)| n == "checked")
            .all(|(_, v)| v == "false")
    );
}
