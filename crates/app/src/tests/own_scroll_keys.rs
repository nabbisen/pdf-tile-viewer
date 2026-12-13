//! Guard (RFC 042 § 5.1): the outline panel keeps the scrolling keys (`PageUp`, `PageDown`, `Home`,
//! `End`, the arrows) for itself, so that a person moving through its entries does not also scroll
//! the page grid behind it. Its root is built with `own_scroll_keys()`; a panel root without it
//! fails this test.

use super::source_scan::{app_sources, element_blocks};

/// Line numbers (1-based) of `aside { … }` elements of the outline panel (class `outline-panel`)
/// whose block does not call `own_scroll_keys(`.
fn outline_roots_without_helper(source: &str) -> Vec<usize> {
    let mut offenders: Vec<usize> = element_blocks(source, "aside")
        .into_iter()
        .filter(|block| block.text.contains("\"outline-panel\""))
        .filter(|block| !block.text.contains("own_scroll_keys("))
        .map(|block| block.line)
        .collect();
    offenders.sort_unstable();
    offenders
}

#[test]
fn the_outline_panel_root_keeps_the_scrolling_keys() {
    let mut checked = 0;
    let mut problems = Vec::new();
    for (path, source) in app_sources() {
        checked += element_blocks(&source, "aside")
            .iter()
            .filter(|block| block.text.contains("\"outline-panel\""))
            .count();
        for line in outline_roots_without_helper(&source) {
            problems.push(format!("{}:{line}", path.display()));
        }
    }
    assert_eq!(
        checked, 1,
        "expected exactly one outline panel root, found {checked}: is the pattern still right?"
    );
    assert!(
        problems.is_empty(),
        "outline panel built without own_scroll_keys(): {problems:?}"
    );
}

#[test]
fn the_scanner_flags_an_outline_root_without_the_helper() {
    let bad = "rsx! {\n    aside {\n        class: \"outline-panel\",\n        div {}\n    }\n}\n";
    assert_eq!(outline_roots_without_helper(bad), vec![2]);
}

#[test]
fn the_scanner_accepts_an_outline_root_with_the_helper_and_ignores_other_asides() {
    let good = "rsx! {\n    aside {\n        class: \"outline-panel\",\n        onkeydown: own_scroll_keys(),\n    }\n}\n";
    assert!(outline_roots_without_helper(good).is_empty());
    let other = "rsx! { aside { class: \"help-panel\" } }";
    assert!(outline_roots_without_helper(other).is_empty());
}
