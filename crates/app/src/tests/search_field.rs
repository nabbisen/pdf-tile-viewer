//! Guards (RFC 050 § 5.5, § 5.6): the search field and the Search button are never `disabled` (a
//! disabled element drops the keyboard focus in the web view, so `Enter, Enter` could not work), and
//! the field's `Enter` goes through `should_submit` so that an input method's `Enter` never submits.

use super::source_scan::{app_sources, element_blocks};

/// Lines (1-based) of `source` that set `disabled:` as an attribute (`"aria-disabled":` is the right
/// way and is not matched).
fn disabled_attribute_lines(source: &str) -> Vec<usize> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let line = line.trim_start();
            !line.starts_with("//") && line.starts_with("disabled:")
        })
        .map(|(n, _)| n + 1)
        .collect()
}

fn source_of(name: &str) -> String {
    app_sources()
        .into_iter()
        .find(|(path, _)| path.ends_with(name))
        .unwrap_or_else(|| panic!("{name} not found"))
        .1
}

#[test]
fn the_search_panel_never_disables_the_field_or_a_button() {
    let panel = source_of("search_panel.rs");
    assert!(
        disabled_attribute_lines(&panel).is_empty(),
        "search_panel.rs sets `disabled:` at lines {:?}: use readonly / aria-disabled",
        disabled_attribute_lines(&panel)
    );
}

#[test]
fn the_busy_field_is_readonly_and_says_it_is_busy_and_the_buttons_use_aria_disabled() {
    let panel = source_of("search_panel.rs");
    let inputs = element_blocks(&panel, "input");
    assert_eq!(
        inputs.len(),
        1,
        "expected exactly one input in the search panel"
    );
    for needle in ["readonly:", "\"aria-busy\":", "search_field_keys("] {
        assert!(inputs[0].text.contains(needle), "the field lacks {needle}");
    }
    let buttons = element_blocks(&panel, "button");
    let search_button = buttons
        .iter()
        .find(|block| block.text.contains("search-btn"))
        .expect("the Search button");
    assert!(search_button.text.contains("\"aria-disabled\":"));
    // previous / next: aria-disabled as well
    let step_buttons = buttons
        .iter()
        .filter(|block| {
            block.text.contains("SearchPreviousMatch") || block.text.contains("SearchNextMatch")
        })
        .count();
    assert_eq!(step_buttons, 2);
    for block in buttons.iter().filter(|block| {
        block.text.contains("SearchPreviousMatch") || block.text.contains("SearchNextMatch")
    }) {
        assert!(block.text.contains("\"aria-disabled\":"));
    }
}

/// The text of the function `name` in `source`: from its `fn` line to the next top-level `}`.
fn function_text<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let start = source.find(&format!("fn {name}("))?;
    let rest = &source[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |i| i + 3);
    Some(&rest[..end])
}

#[test]
fn the_search_fields_enter_goes_through_should_submit() {
    let keys = source_of("keys.rs");
    let core = function_text(&keys, "search_field_key").expect("search_field_key");
    assert!(
        core.contains("should_submit("),
        "the Enter decision must call should_submit"
    );
    let wrapper = function_text(&keys, "search_field_keys").expect("search_field_keys");
    assert!(
        wrapper.contains("search_field_key("),
        "the field's handler must use the pure decision"
    );
    assert!(
        wrapper.contains("is_composing()"),
        "the key event's is_composing flag must be read"
    );
}

#[test]
fn the_scanner_flags_a_disabled_attribute() {
    let bad = "rsx! {\n    input {\n        disabled: *running.read(),\n    }\n}\n";
    assert_eq!(disabled_attribute_lines(bad), vec![3]);
    let good = "rsx! { button { \"aria-disabled\": \"true\" } }\n        // disabled: false is a comment\n";
    assert!(disabled_attribute_lines(good).is_empty());
}
