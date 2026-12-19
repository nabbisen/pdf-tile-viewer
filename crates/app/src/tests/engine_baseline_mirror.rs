//! Guard (RFC 049 task 1): the engine baseline example (`crates/pdf_engine/examples/engine_baseline.rs`)
//! cannot see the app crate, so it mirrors the numbers the viewer's scheduling pass depends on. This test
//! fails when a mirror and the app differ, so the harness cannot silently measure another viewer.

use std::fs;
use std::path::Path;

use super::source_scan::app_sources;

fn example() -> String {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../pdf_engine/examples/engine_baseline.rs");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn app_source(name: &str) -> String {
    app_sources()
        .into_iter()
        .find(|(path, _)| path.ends_with(name))
        .unwrap_or_else(|| panic!("{name} not found"))
        .1
}

/// The text of `const NAME: TYPE = VALUE;` in `source`.
fn const_value(source: &str, name: &str) -> String {
    let needle = format!("const {name}:");
    let line = source
        .lines()
        .find(|l| l.trim_start().starts_with(&needle))
        .unwrap_or_else(|| panic!("`const {name}` not found"));
    line.split('=')
        .nth(1)
        .expect("a value")
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_string()
}

#[test]
fn the_example_mirrors_the_scheduling_constants_of_the_viewer() {
    let example = example();
    for (name, file) in [
        ("PREFETCH_MARGIN_PX", "screens/viewer/render.rs"),
        ("TILE_GAP_PX", "screens/viewer.rs"),
        ("TILE_PADDING_PX", "screens/viewer.rs"),
    ] {
        assert_eq!(
            const_value(&example, name),
            const_value(&app_source(file), name),
            "{name} of the example differs from the app ({file})"
        );
    }
}

#[test]
fn the_example_mirrors_the_default_window_and_the_default_label() {
    let example = example();
    let main = app_source("main.rs");
    assert!(
        main.contains("settings.window.width.unwrap_or(1200)"),
        "default window width changed"
    );
    assert!(
        main.contains("settings.window.height.unwrap_or(800)"),
        "default window height changed"
    );
    assert_eq!(const_value(&example, "WINDOW_W_PX"), "1200.0");
    assert_eq!(const_value(&example, "WINDOW_H_PX"), "800.0");
    // No label row while `show_page_numbers` is off (its default).
    assert!(
        !domain::settings::AppSettingsV1::default()
            .viewer
            .show_page_numbers
    );
    assert_eq!(const_value(&example, "TILE_LABEL_HEIGHT_PX"), "0.0");
}
