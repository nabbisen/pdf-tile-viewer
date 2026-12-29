//! RFC 041 §§ 5.2–5.5, 7.3: the layout follows the page area, measured by the page area itself, and
//! reads the width in exactly one place. Line-based scanners (`lines()` copes with `\r\n`; no pattern
//! contains a newline).

use super::source_scan::{app_sources, element_blocks};

fn code_lines_containing<'a>(source: &'a str, needle: &str) -> Vec<&'a str> {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| line.contains(needle))
        .collect()
}

#[test]
fn nothing_reads_the_web_views_window_size_any_more() {
    let mut hits = Vec::new();
    for (path, source) in app_sources() {
        for needle in ["innerWidth", "innerHeight", "outerWidth", "outerHeight"] {
            if !code_lines_containing(&source, needle).is_empty() {
                hits.push(format!("{}: {needle}", path.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the layout's width is the page area's, reported by its `onresize` (RFC 041 § 5.2), not the window's: {hits:?}"
    );
}

#[test]
fn the_page_area_reports_its_own_size() {
    let viewer = include_str!("../screens/viewer.rs");
    let grids: Vec<_> = element_blocks(viewer, "main")
        .into_iter()
        .filter(|b| b.text.contains("id: \"viewer-scroll\""))
        .collect();
    assert_eq!(grids.len(), 1, "exactly one `main#viewer-scroll`");
    assert!(
        grids[0].text.contains("onresize:"),
        "`main#viewer-scroll` reports its size through `onresize`"
    );
}

#[test]
fn the_width_signal_is_read_in_one_place_and_never_by_the_layout_memo() {
    let columns = include_str!("../screens/viewer/columns.rs");
    // the key reads the settled width (it is the one subscriber) ...
    assert_eq!(
        code_lines_containing(columns, "settled_width.read()").len(),
        1,
        "the settled width is read by the layout key and by nothing else"
    );
    // ... and the layout memo only peeks at it (a rebuild reads it for the canvas width)
    assert_eq!(
        code_lines_containing(columns, "settled_width.peek()").len(),
        1
    );
    let viewer = include_str!("../screens/viewer.rs");
    for needle in [
        "viewport_width.read()",
        "viewport_width.peek()",
        "*viewport_width",
    ] {
        assert!(
            code_lines_containing(viewer, needle).is_empty(),
            "viewer.rs reads the page area's width itself (`{needle}`): it belongs to `columns::use_layout`"
        );
    }
}

#[test]
fn the_page_area_has_a_stable_scrollbar_gutter() {
    let css = include_str!("../../assets/main.css");
    let start = css.find(".tile-grid-scroll {").expect("the grid's rule");
    let rule = &css[start..start + css[start..].find('}').expect("its end")];
    assert!(
        rule.contains("scrollbar-gutter: stable"),
        "`.tile-grid-scroll` keeps its width whether or not a vertical scrollbar exists (RFC 041 § 5.5)"
    );
}

#[test]
fn the_scanners_flag_what_they_are_meant_to_flag() {
    let bad = "let w = eval(\"return window.innerWidth\");\r\n// innerWidth in a comment\r\n";
    assert_eq!(code_lines_containing(bad, "innerWidth").len(), 1);
}
