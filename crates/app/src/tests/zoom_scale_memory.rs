//! Guards for the zoom view's scale of the session (RFC 029 § 7): it lives at the app root, one
//! function changes it, the settings file is never written from it, and the grid's scale is not
//! touched.

use std::path::Path;

use super::source_scan::app_sources;

fn source(name: &str) -> String {
    app_sources()
        .into_iter()
        .find(|(path, _)| path == Path::new(name))
        .map(|(_, text)| text)
        .unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn the_memory_is_provided_by_the_app_root_and_by_nothing_below_it() {
    assert_eq!(
        source("app.rs")
            .matches("use_context_provider(|| ZoomScaleMemory(")
            .count(),
        1
    );
    for (path, text) in app_sources() {
        if path != Path::new("app.rs") {
            assert!(
                !text.contains("ZoomScaleMemory(zoom")
                    && !text.contains("use_context_provider(|| ZoomScaleMemory"),
                "{}: a viewer-level value would be lost when another document is opened",
                path.display()
            );
        }
    }
}

#[test]
fn the_scale_changes_in_one_place_and_the_memory_is_written_there_only() {
    let overlay = source("components/zoom_overlay.rs");
    // `set_scale` is the only writer of the overlay's scale and of the remembered one.
    assert_eq!(overlay.matches("zoom_scale.set(").count(), 1);
    assert_eq!(overlay.matches("remembered_scale.set(").count(), 1);
    // The four ways (two keys, two buttons) go through it.
    assert_eq!(overlay.matches("set_scale(v)").count(), 4);
}

#[test]
fn the_remembered_scale_is_never_written_to_the_settings() {
    for (path, text) in app_sources() {
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !(code.contains("zoom_overlay_scale") && code.contains(" = ")),
                "{}:{}: the zoom view's scale must not be assigned to the settings",
                path.display(),
                n + 1
            );
        }
    }
}

#[test]
fn the_remembered_scale_is_read_once_at_the_start_of_the_view() {
    let overlay = source("components/zoom_overlay.rs");
    assert_eq!(overlay.matches("remembered_scale.peek()").count(), 1);
    assert!(overlay.contains("util::start_scale("));
}

#[test]
fn the_grids_scale_is_not_touched_by_the_zoom_view() {
    let overlay = source("components/zoom_overlay.rs");
    for word in ["ViewerScale", "ScaleChange", "default_scale"] {
        assert!(!overlay.contains(word), "`{word}` in the zoom view");
    }
}

#[test]
fn the_scale_buttons_at_their_limits_stay_focusable() {
    // RFC 050 § 5.6 and Part 0: a `disabled` button drops the keyboard focus (in this modal view it would
    // land on the close button, 8 presses of Zoom out away from the last useful one). B3 batch 2, U3.
    let overlay = source("components/zoom_overlay.rs");
    let blocks = super::source_scan::element_blocks(&overlay, "button");
    for (title, test, limit) in [
        (
            "ZoomOut",
            "*zoom_scale.read() <= ZOOM_SCALE_MIN",
            "*zoom_scale.peek() <= ZOOM_SCALE_MIN",
        ),
        (
            "ZoomIn",
            "*zoom_scale.read() >= ZOOM_SCALE_MAX",
            "*zoom_scale.peek() >= ZOOM_SCALE_MAX",
        ),
    ] {
        let button = blocks
            .iter()
            .find(|b| b.text.contains(&format!("MessageKey::{title}")))
            .unwrap_or_else(|| panic!("{title} button"));
        assert!(
            button
                .text
                .contains(&format!("\"aria-disabled\": if {test}"))
        );
        // the click at the limit returns before it changes anything
        assert!(button.text.contains(&format!("if {limit} {{")));
        assert!(button.text.contains("return;"));
    }
    let css = include_str!("../../assets/main.css");
    assert!(css.contains("button.icon-btn[aria-disabled=\"true\"]"));
}

#[test]
fn the_scale_is_a_live_region_with_a_hidden_prefix() {
    // B3 batch 2, U3b: pressing + or - was silent. The value is announced once per change; the visible
    // text stays "330%" (the prefix is `sr-only`), no new control, no new shortcut.
    let overlay = source("components/zoom_overlay.rs");
    let spans = super::source_scan::element_blocks(&overlay, "span");
    let label = spans
        .iter()
        .find(|b| b.text.contains("scale-label"))
        .expect("the scale label");
    assert!(label.text.contains("role: \"status\""));
    assert!(label.text.contains("class: \"sr-only\""));
    assert!(label.text.contains("MessageKey::ZoomScaleLabel"));
    assert!(
        label
            .text
            .contains("(*zoom_scale.read() * 100.0).round() as i32")
    );
    // exactly one such live region in the overlay: one announcement per change
    assert_eq!(overlay.matches("role: \"status\"").count(), 1);
}

#[test]
fn the_page_buttons_at_the_first_and_last_page_stay_focusable() {
    // B3 batch 3, V1: same mechanism as the scale buttons: a `disabled` button drops the focus out of the modal view.
    let overlay = source("components/zoom_overlay.rs");
    let blocks = super::source_scan::element_blocks(&overlay, "button");
    for (title, test, step) in [
        (
            "ZoomPrevPage",
            "if can_prev { \"false\" } else { \"true\" }",
            "if can_prev {",
        ),
        (
            "ZoomNextPage",
            "if can_next { \"false\" } else { \"true\" }",
            "if can_next {",
        ),
    ] {
        let button = blocks
            .iter()
            .find(|b| {
                b.text
                    .contains(&format!("\"aria-label\": t(locale(), MessageKey::{title})"))
            })
            .unwrap_or_else(|| panic!("{title} button"));
        assert!(
            !button
                .text
                .lines()
                .any(|l| !l.trim_start().starts_with("//")
                    && l.trim_start().starts_with("disabled:")),
            "{title} sets `disabled:`: use aria-disabled"
        );
        assert!(button.text.contains(&format!("\"aria-disabled\": {test}")));
        // the click at the limit steps nowhere
        assert!(
            button
                .text
                .contains(&format!("onclick: move |_| {{ {step} goto("))
        );
    }
    // the keys are guarded the same way, as before
    assert!(overlay.contains("if can_prev { goto(current_idx.0 - 1); }"));
    assert!(overlay.contains("if can_next { goto(current_idx.0 + 1); }"));
    let css = include_str!("../../assets/main.css");
    assert!(css.contains(".zoom-footer button[aria-disabled=\"true\"]"));
}

#[test]
fn the_visible_zoom_word_is_hidden_from_assistive_technology() {
    // B3 batch 3, V2: the live region's hidden prefix already says "Zoom"; the plain label before it (it labels no
    // control) must not be read as well.
    let overlay = source("components/zoom_overlay.rs");
    let labels = super::source_scan::element_blocks(&overlay, "label");
    let label = labels
        .iter()
        .find(|b| b.text.contains("MessageKey::ZoomScaleLabel"))
        .expect("the visible label");
    assert!(label.text.contains("\"aria-hidden\": \"true\""));
    // the prefix of the live region is the one place where the word is for the reader
    assert_eq!(overlay.matches("MessageKey::ZoomScaleLabel").count(), 2);
}
