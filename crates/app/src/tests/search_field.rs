//! Guards (RFC 050 § 5.3, § 5.5, § 5.6): the search field and the Search button are never `disabled` (a
//! disabled element drops the keyboard focus in the web view, so `Enter, Enter` could not work), the
//! field's `Enter` goes through `should_submit` and its mount installs the guard against an input
//! method's keys, nothing of the first (flag) design of that guard is left, and every status that is to
//! be heard is written through one helper.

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
fn the_fields_mount_installs_the_guard_against_an_input_methods_keys() {
    let panel = source_of("search_panel.rs");
    let inputs = element_blocks(&panel, "input");
    assert_eq!(inputs.len(), 1);
    assert!(
        inputs[0].text.contains("install_search_field_guard("),
        "the field's onmounted must run the capture-phase guard (the field is created again whenever the panel opens)"
    );
}

#[test]
fn nothing_of_the_flag_design_is_left() {
    // The first design kept a "composition just ended" flag between events and cleared it from a spawned
    // task; it was measured not to hold (RFC 050 § 5.5). The names are assembled so that this file does
    // not match itself.
    let needles = [
        ["just", "_ended"].concat(),
        ["use_", "composition"].concat(),
        ["Compos", "ition {"].concat(),
        ["oncomposition", "start"].concat(),
        ["oncomposition", "end"].concat(),
        ["composition_", "just_ended"].concat(),
    ];
    for (path, source) in app_sources() {
        for needle in &needles {
            assert!(
                !source.contains(needle.as_str()),
                "{} still mentions `{needle}`",
                path.display()
            );
        }
    }
}

#[test]
fn every_search_state_the_panel_writes_goes_through_announce_state() {
    // One path for every write, so that "which states announce" is one pure function (`announces`, tested
    // in the panel's tests): no direct `.set(SearchState::` anywhere in the panel (RFC 050 § 5.3: one
    // announcement per action).
    let panel = source_of("search_panel.rs");
    for (n, line) in panel.lines().enumerate() {
        let line = line.trim();
        if line.starts_with("//") {
            continue;
        }
        assert!(
            !line.contains(".set(SearchState::"),
            "search_panel.rs line {}: a state written without announce_state: {line}",
            n + 1
        );
    }
    assert!(
        panel.matches("announce_state(").count() >= 8,
        "the panel's writers (too short, searching, no results, results, two failures, clear) use announce_state"
    );
}

#[test]
fn a_move_and_a_step_with_nothing_to_step_through_are_announced() {
    // The viewer writes the position of a move into the state; the status paragraph is keyed by the
    // counter, so the move must count one more (RFC 050 § 5.3). Same for the hint "nothing to step
    // through" in the panel.
    let viewer = source_of("viewer.rs");
    let mover = function_text(&viewer, "move_to_match").expect("move_to_match");
    assert!(
        mover.contains("announce(status_seq)"),
        "move_to_match must announce the move"
    );
    let panel = source_of("search_panel.rs");
    let at = panel.find("step_hint.set(true);").expect("the hint is set");
    assert!(
        panel[at..]
            .lines()
            .nth(1)
            .is_some_and(|l| l.contains("announce(status_seq)")),
        "the hint must be announced each time it is set"
    );
}

#[test]
fn the_scanner_flags_a_disabled_attribute() {
    let bad = "rsx! {\n    input {\n        disabled: *running.read(),\n    }\n}\n";
    assert_eq!(disabled_attribute_lines(bad), vec![3]);
    let good = "rsx! { button { \"aria-disabled\": \"true\" } }\n        // disabled: false is a comment\n";
    assert!(disabled_attribute_lines(good).is_empty());
}
