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
        .find(|l| {
            let l = l.trim_start();
            // `pub(super) const …` counts too (the tile constants live in `viewer/columns.rs`).
            l.strip_prefix("pub(super) ")
                .unwrap_or(l)
                .starts_with(&needle)
        })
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
        ("TILE_GAP_PX", "screens/viewer/columns.rs"),
        ("TILE_PADDING_PX", "screens/viewer/columns.rs"),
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

/// The part of the example that handles the files a person names (`--file`): between its two markers.
fn custom_section(example: &str) -> &str {
    let start = example.find("// BEGIN CUSTOM-FILES").expect("begin marker");
    let end = example.find("// END CUSTOM-FILES").expect("end marker");
    &example[start..end]
}

/// For every `println!(…)` / `format!(…)` in `section`: its string literal and its other arguments.
fn print_calls(section: &str) -> Vec<(String, String)> {
    let bytes = section.as_bytes();
    let mut calls = Vec::new();
    for macro_start in ["println!(", "format!("] {
        let mut from = 0;
        while let Some(found) = section[from..].find(macro_start) {
            let open = from + found + macro_start.len();
            from = open;
            let (mut depth, mut i, mut in_str) = (1usize, open, false);
            let (mut literal, mut args) = (String::new(), String::new());
            while i < bytes.len() && depth > 0 {
                let c = bytes[i] as char;
                if in_str {
                    if c == '\\' {
                        literal.push(c);
                        i += 1;
                        literal.push(bytes[i] as char);
                    } else if c == '"' {
                        in_str = false;
                    } else {
                        literal.push(c);
                    }
                } else {
                    match c {
                        '"' => in_str = true,
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 && !in_str && c != '"' {
                        args.push(c);
                    }
                }
                i += 1;
            }
            calls.push((literal, args));
        }
    }
    calls
}

#[test]
fn the_file_mode_of_the_example_prints_no_name_path_or_text_of_a_file() {
    let example = example();
    let section = custom_section(&example);
    // Nothing that could name or quote a file, or print an error text (an error may contain a path).
    for forbidden in [
        "display(",
        "file_name",
        "to_string_lossy",
        "eprintln!",
        "dbg!",
        "{:?}",
        "{e",
        "{err",
        "{file",
        "{word",
        "{path",
        "{other",
        "{query",
        "{text",
        ".text",
    ] {
        assert!(
            !section.contains(forbidden),
            "the file mode contains `{forbidden}`"
        );
    }
    // Every placeholder is a number the harness made, and the other arguments never name the file or the query.
    let calls = print_calls(section);
    assert!(
        calls.len() >= 8,
        "the file mode has few print calls: {}",
        calls.len()
    );
    for (literal, args) in calls {
        let mut rest = literal.as_str();
        while let Some(open) = rest.find('{') {
            let close = rest[open..].find('}').expect("closed placeholder") + open;
            let name = &rest[open + 1..close];
            assert!(
                matches!(name, "" | "n" | "q" | "pages" | "label"),
                "placeholder `{{{name}}}` in `{literal}`"
            );
            rest = &rest[close + 1..];
        }
        for ident in ["file", "files", "word", "words", "path", "query"] {
            let found = args
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|token| token == ident);
            assert!(!found, "argument `{ident}` in the print call `{literal}`");
        }
    }
}
