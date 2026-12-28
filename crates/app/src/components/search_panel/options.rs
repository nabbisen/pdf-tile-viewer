//! The two search options (RFC 053): what they are, what the panel's query is made of, when `Enter`
//! steps and when it searches, and how the status line names them. Pure, so each rule has a test.

use dioxus::prelude::*;

use domain::search::SearchQuery;

use crate::i18n::{Locale, MessageKey, t};
use crate::keys::search_field_keys;

/// **Match case** and **Whole word**: two booleans, off at every start of the app, never written to
/// disk (RFC 053 § 4.4).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SearchOptions {
    pub match_case: bool,
    pub whole_word: bool,
}

/// The options of this run (RFC 053 § 4.4). Held by the root component, above the viewer, like the zoom
/// view's scale ([`crate::components::zoom_overlay::ZoomScaleMemory`]): closing the panel, opening another
/// document or the zoom view must not reset them. Process memory only: **never written to the settings**,
/// and "Reset all settings" does not touch them (they are not settings).
#[derive(Clone, Copy)]
pub struct SearchOptionsMemory(pub Signal<SearchOptions>);

impl SearchOptions {
    /// The options a finished search was made under.
    pub fn of(query: &SearchQuery) -> Self {
        SearchOptions {
            match_case: query.case_sensitive,
            whole_word: query.whole_word,
        }
    }

    /// The query the panel searches for: the (already trimmed) text and both options (RFC 053 § 4.2).
    pub fn query(self, text: impl Into<String>) -> SearchQuery {
        SearchQuery {
            text: text.into(),
            case_sensitive: self.match_case,
            whole_word: self.whole_word,
        }
    }
}

/// Whether `Enter` steps through the shown result instead of searching again (RFC 050 § 5.2, RFC 053
/// § 4.2): the query is the text **and** both options; if either differs, `Enter` searches.
pub fn same_query(shown: &SearchQuery, text: &str, options: SearchOptions) -> bool {
    shown.text.trim() == text.trim() && SearchOptions::of(shown) == options
}

/// The options named for the status line, "match case, whole word"; `None` when both are off (the lines
/// are then exactly what they were before the options existed).
pub fn options_list(locale: Locale, options: SearchOptions) -> Option<String> {
    let mut names = Vec::new();
    if options.match_case {
        names.push(t(locale, MessageKey::SearchOptionMatchCaseNote));
    }
    if options.whole_word {
        names.push(t(locale, MessageKey::SearchOptionWholeWordNote));
    }
    (!names.is_empty()).then(|| names.join(t(locale, MessageKey::SearchOptionsJoin)))
}

/// The part that the summary of a finished search carries after its label ("12 matches found
/// (whole word) / 4p"); empty when both options were off.
pub fn summary_note(locale: Locale, options: SearchOptions) -> String {
    match options_list(locale, options) {
        Some(list) => t(locale, MessageKey::SearchSummaryOptionsNote).replace("{options}", &list),
        None => String::new(),
    }
}

/// The "No matches found." line for a search made under `options` (RFC 053 § 4.3).
pub fn no_matches_text(locale: Locale, options: SearchOptions) -> String {
    match options_list(locale, options) {
        Some(list) => t(locale, MessageKey::SearchNoMatchesWithOptions).replace("{options}", &list),
        None => t(locale, MessageKey::SearchNoMatches).to_string(),
    }
}

/// The two checkboxes of the panel (RFC 053 § 4.1), in a row of their own under the field.
#[component]
pub fn SearchOptionsRow(
    /// `Escape` on a checkbox: close the panel, as in the field.
    on_escape: Callback<()>,
    /// The panel's submit (`backward` for `Shift+Enter`): the keys of a checkbox are the keys of the search
    /// field (`search_field_keys`, RFC 053 follow-up): `Enter` / `Shift+Enter` search or step exactly as in the
    /// field, `F3` / `Shift+F3` bubble to the viewer, `Escape` closes the panel. A toggle itself (`Space`, a
    /// click) only sets the option and searches nothing (RFC 053 § 4.2).
    on_submit: Callback<bool>,
) -> Element {
    let locale: Memo<Locale> = use_context();
    let SearchOptionsMemory(mut options) = use_context();
    rsx! {
        // The two options (RFC 053 § 4.1): always there while the panel is open, never `disabled`
        // (a disabled control drops the focus, RFC 050 Part 0); a toggle while a search runs is
        // taken and applies to the next search.
        div { class: "search-options-row",
            label { class: "search-option", r#for: "search-match-case",
                input {
                    id: "search-match-case",
                    r#type: "checkbox",
                    checked: options.read().match_case,
                    onchange: move |e| options.with_mut(|o| o.match_case = e.checked()),
                    onkeydown: search_field_keys(on_escape, on_submit),
                }
                " " {t(locale(), MessageKey::SearchOptionMatchCase)}
            }
            label { class: "search-option", r#for: "search-whole-word", title: t(locale(), MessageKey::SearchWholeWordHelp),
                input {
                    id: "search-whole-word",
                    r#type: "checkbox",
                    "aria-describedby": "search-whole-word-help",
                    checked: options.read().whole_word,
                    onchange: move |e| options.with_mut(|o| o.whole_word = e.checked()),
                    onkeydown: search_field_keys(on_escape, on_submit),
                }
                " " {t(locale(), MessageKey::SearchOptionWholeWord)}
            }
            // What Whole word does and does not do (RFC 053 § 4.5): spoken once when the box gets
            // the focus, and also its tooltip. Out of the layout, in the accessibility tree.
            span { id: "search-whole-word-help", class: "sr-only", {t(locale(), MessageKey::SearchWholeWordHelp)} }
        }
    }
}

#[cfg(test)]
mod tests;
