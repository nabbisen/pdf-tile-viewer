//! Guard (RFC 049, RFC 007, RFC 035 § 5.4): a scroll event does not change `render_gen`.
//!
//! `render_gen` is the layout/scale/document generation; the scheduler drops every finished render
//! whose generation is no longer the current one. The scheduling effect already depends on
//! `scroll_y` and `viewport_height`, so a scroll needs no bump. A bump in the `onscroll` handler made
//! the scheduler discard about half of the finished renders during a scroll (measured in RFC 049
//! tasks 3 and 4). There is no headless renderer here, so the handler is checked on the source: no
//! `onscroll:` handler of the app may use `render_gen` in code.

use super::source_scan::app_sources;

/// The text of every `onscroll: … { … }` handler body in `source` (braces matched, so a handler
/// comment must not contain braces).
fn onscroll_handlers(source: &str) -> Vec<&str> {
    let mut handlers = Vec::new();
    let mut from = 0;
    while let Some(found) = source[from..].find("onscroll:") {
        let start = from + found;
        from = start + "onscroll:".len();
        let Some(open) = source[from..].find('{').map(|i| from + i) else {
            break;
        };
        let mut depth = 0usize;
        let mut end = source.len();
        for (offset, byte) in source.as_bytes()[open..].iter().enumerate() {
            match byte {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + offset;
                        break;
                    }
                }
                _ => {}
            }
        }
        handlers.push(&source[open..end]);
    }
    handlers
}

/// The number of handlers of `source` that touch the render generation in code (a comment that
/// names it does not count).
fn handlers_touching_the_generation(source: &str) -> usize {
    onscroll_handlers(source)
        .into_iter()
        .filter(|body| {
            body.lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .any(|line| line.contains("render_gen"))
        })
        .count()
}

#[test]
fn a_scroll_event_does_not_change_the_render_generation() {
    let mut handlers = 0;
    let mut offenders = Vec::new();
    for (path, source) in app_sources() {
        handlers += onscroll_handlers(&source).len();
        if handlers_touching_the_generation(&source) > 0 {
            offenders.push(path.display().to_string());
        }
    }
    assert_eq!(
        handlers, 1,
        "expected exactly one onscroll handler (the grid's), found {handlers}: is the pattern still right?"
    );
    assert!(
        offenders.is_empty(),
        "an onscroll handler changes render_gen (a scroll is not a layout, scale or document change; \
         it made the scheduler drop finished renders, RFC 049): {offenders:?}"
    );
}

#[test]
fn the_generation_is_still_changed_by_the_changes_it_stands_for() {
    // Guards the other direction: the fix removes the bump from the scroll, not the generation.
    let viewer = include_str!("../screens/viewer.rs");
    assert!(
        viewer.contains("render_gen.set("),
        "the viewer no longer changes render_gen on scale, layout or document changes"
    );
}

#[test]
fn the_scanner_flags_an_onscroll_handler_that_changes_the_generation() {
    let bad = "main {\n    onscroll: move |evt| {\n        scroll_y.set(1.0);\n        let next = *render_gen.peek() + 1;\n        render_gen.set(next);\n    },\n    div {}\n}\n";
    assert_eq!(onscroll_handlers(bad).len(), 1);
    assert_eq!(handlers_touching_the_generation(bad), 1);
    let good = "main {\n    onscroll: move |evt| {\n        scroll_y.set(1.0);\n    },\n}\nfn f() { render_gen.set(2); }\n";
    assert_eq!(handlers_touching_the_generation(good), 0);
}
