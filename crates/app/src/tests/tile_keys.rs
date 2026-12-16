//! Guard (RFC 042 § 5.2): a page tile is a button with a name, one tab stop and a key handler that
//! stops only the grid's keys. The tile's element in `tile_grid.rs` is built with `role: "button"`,
//! `tabindex`, an `aria-label`, `onfocus` and an `onkeydown` that asks `grid_key_of(` and stops the
//! event only inside that `if let`. A tile built without them fails this test.

use super::source_scan::{app_sources, element_blocks};

/// What is missing from the tile element block `text` (empty when it is complete).
fn tile_problems(text: &str) -> Vec<&'static str> {
    let mut missing = Vec::new();
    for (needle, what) in [
        ("role: \"button\"", "role: \"button\""),
        ("tabindex:", "tabindex"),
        ("\"aria-label\":", "aria-label"),
        ("onfocus:", "onfocus"),
        ("onkeydown:", "onkeydown"),
        ("grid_key_of(", "grid_key_of("),
    ] {
        if !text.contains(needle) {
            missing.push(what);
        }
    }
    // The event is stopped only for a grid key: every `stop_propagation` of the handler sits after the `if let`.
    if let (Some(handler), Some(guard)) = (text.find("onkeydown:"), text.find("grid_key_of(")) {
        let stop = text[handler..].find("stop_propagation");
        if stop.is_none_or(|s| handler + s < guard) {
            missing.push("stop_propagation only after the grid_key_of( check");
        }
    }
    missing
}

/// The innermost `div` blocks that carry the tile id (`id: "{tile_id}"`): the canvas around them
/// contains the `tile-grid-canvas` class, the tile itself does not.
fn tile_blocks(source: &str) -> Vec<(usize, String)> {
    element_blocks(source, "div")
        .into_iter()
        .filter(|b| b.text.contains("id: \"{tile_id}\"") && !b.text.contains("tile-grid-canvas"))
        .map(|b| (b.line, b.text.to_string()))
        .collect()
}

#[test]
fn the_page_tile_is_a_named_button_with_a_grid_key_handler() {
    let mut found = 0;
    let mut problems = Vec::new();
    for (path, source) in app_sources() {
        for (line, text) in tile_blocks(&source) {
            found += 1;
            let missing = tile_problems(&text);
            if !missing.is_empty() {
                problems.push(format!("{}:{line} lacks {missing:?}", path.display()));
            }
        }
    }
    assert_eq!(
        found, 1,
        "expected exactly one page tile element, found {found}: is the pattern still right?"
    );
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn the_group_that_holds_the_tiles_has_a_role_and_a_name() {
    let mut found = 0;
    for (path, source) in app_sources() {
        for block in element_blocks(&source, "div") {
            if block.text.contains("class: \"tile-grid-canvas\"") {
                found += 1;
                let head = &block.text[..block.text.find("style:").unwrap_or(block.text.len())];
                assert!(
                    head.contains("role: \"group\""),
                    "{}:{} has no role",
                    path.display(),
                    block.line
                );
                assert!(
                    head.contains("\"aria-label\":"),
                    "{}:{} has no name",
                    path.display(),
                    block.line
                );
            }
        }
    }
    assert_eq!(
        found, 1,
        "expected exactly one tile grid canvas, found {found}"
    );
}

#[test]
fn the_scanner_flags_a_tile_without_its_parts() {
    let bad = "id: \"{tile_id}\", class: \"page-tile\", onclick: move |_| {},";
    assert_eq!(
        tile_problems(bad),
        vec![
            "role: \"button\"",
            "tabindex",
            "aria-label",
            "onfocus",
            "onkeydown",
            "grid_key_of("
        ]
    );
}

#[test]
fn the_scanner_flags_a_handler_that_stops_every_key() {
    let bad = "role: \"button\", tabindex: \"0\", \"aria-label\": \"x\", onfocus: f,\n\
               onkeydown: move |e| { e.stop_propagation(); if let Some(k) = grid_key_of(&e.data()) { go(k); } },";
    assert_eq!(
        tile_problems(bad),
        vec!["stop_propagation only after the grid_key_of( check"]
    );
}

#[test]
fn the_scanner_accepts_a_complete_tile() {
    let good = "role: \"button\", tabindex: \"0\", \"aria-label\": \"x\", onfocus: f,\n\
                onkeydown: move |e| { if let Some(k) = grid_key_of(&e.data()) { e.stop_propagation(); go(k); } },";
    assert!(tile_problems(good).is_empty());
}

/// Zen mode keeps the grid (RFC 042 § 5.2): the effect that moves the focus when Zen is entered or left
/// must be the one that leaves a focused tile alone. A plain `focus_by_id` there would take the focus
/// away from the tile again.
#[test]
fn the_zen_focus_move_leaves_a_focused_tile_alone() {
    let mut zen_calls = Vec::new();
    for (path, source) in app_sources() {
        for (n, line) in source.lines().enumerate() {
            if line.trim() == "\"viewer-zen-button\"" {
                // the id is an argument of the call a few lines above it (`if zen_now { .. } else { .. }`)
                let before: Vec<&str> = source.lines().skip(n.saturating_sub(5)).take(6).collect();
                zen_calls.push((path.clone(), n + 1, before.join("\n")));
            }
        }
    }
    assert!(
        !zen_calls.is_empty(),
        "the Zen focus effect was not found: update this guard"
    );
    for (path, line, text) in zen_calls {
        if text.contains("focus_by_id") {
            assert!(
                text.contains("focus_by_id_unless_tile"),
                "{}:{line}: the Zen focus move must be `focus_by_id_unless_tile`, not `focus_by_id`",
                path.display()
            );
        }
    }
}
