use super::*;
use Dismissal as D;
use KeyDescriptor::*;
use ShortcutAction as A;

const ALL_LAYERS: [Layer; 5] = [
    Layer::Base,
    Layer::Outline,
    Layer::Search,
    Layer::Zoom,
    Layer::Dialog,
];

fn ctx(top_layer: Layer, zen: bool) -> ShortcutContext {
    ShortcutContext {
        top_layer,
        zen,
        search_running: false,
    }
}

fn r(top_layer: Layer, zen: bool, key: KeyDescriptor) -> Option<ShortcutAction> {
    resolve(ctx(top_layer, zen), &key)
}

/// Every key the matrix tests cover.
fn keys() -> Vec<KeyDescriptor> {
    let mut keys = vec![
        Escape,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ArrowDown,
        PageUp,
        PageDown,
        Home,
        End,
        Enter,
        F3 { shift: false },
        F3 { shift: true },
        Other,
    ];
    keys.extend("zZ+=-0aq1 ".chars().map(Character));
    keys
}

#[test]
fn escape_with_nothing_open_never_leaves_the_document() {
    // RFC 033 § 12: the idle row. `Escape` resolves to a dismissal that does nothing; the only
    // way back to the dashboard is the Back button, so no resolver outcome can leave the document.
    assert_eq!(
        resolve(ctx(Layer::Base, false), &Escape),
        Some(A::Dismiss(D::NothingToDismiss))
    );
}

#[test]
fn base_shortcuts_resolve_in_base_search_and_outline() {
    for layer in [Layer::Base, Layer::Search, Layer::Outline] {
        for zen in [false, true] {
            assert_eq!(r(layer, zen, Character('z')), Some(A::ToggleZen));
            assert_eq!(r(layer, zen, Character('Z')), Some(A::ToggleZen));
            assert_eq!(r(layer, zen, Character('+')), Some(A::ScaleUp));
            assert_eq!(r(layer, zen, Character('=')), Some(A::ScaleUp));
            assert_eq!(r(layer, zen, Character('-')), Some(A::ScaleDown));
            assert_eq!(r(layer, zen, Character('0')), Some(A::ResetScale));
        }
    }
}

/// The scrolling keys and what they do in the base-like layers (RFC 042 § 5.1).
const SCROLL_KEYS: [(KeyDescriptor, ScrollStep); 8] = [
    (PageDown, ScrollStep::PageDown),
    (PageUp, ScrollStep::PageUp),
    (Home, ScrollStep::Top),
    (End, ScrollStep::Bottom),
    (ArrowDown, ScrollStep::LineDown),
    (ArrowUp, ScrollStep::LineUp),
    (ArrowRight, ScrollStep::LineRight),
    (ArrowLeft, ScrollStep::LineLeft),
];

#[test]
fn scrolling_keys_resolve_in_base_search_and_outline_with_and_without_zen() {
    for layer in [Layer::Base, Layer::Search, Layer::Outline] {
        for zen in [false, true] {
            for (key, step) in SCROLL_KEYS {
                assert_eq!(
                    r(layer, zen, key),
                    Some(A::Scroll(step)),
                    "{layer:?} zen={zen} {key:?}"
                );
            }
        }
    }
}

#[test]
fn scrolling_resolves_only_in_the_base_like_layers() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            for key in keys() {
                let scrolls = matches!(r(layer, zen, key), Some(A::Scroll(_)));
                let expected = matches!(layer, Layer::Base | Layer::Search | Layer::Outline)
                    && SCROLL_KEYS.iter().any(|(k, _)| *k == key);
                assert_eq!(scrolls, expected, "{layer:?} zen={zen} {key:?}");
            }
        }
    }
}

#[test]
fn the_new_arrow_keys_mean_nothing_in_the_zoom_layer_and_in_dialogs() {
    for zen in [false, true] {
        for layer in [Layer::Zoom, Layer::Dialog] {
            assert_eq!(r(layer, zen, ArrowUp), None, "{layer:?} zen={zen}");
            assert_eq!(r(layer, zen, ArrowDown), None, "{layer:?} zen={zen}");
        }
    }
}

#[test]
fn the_zoom_and_dialog_rows_are_unchanged() {
    // Exactly the table of 2.1.1: every key of every context, spelled out.
    for zen in [false, true] {
        for key in keys() {
            let zoom = match key {
                Escape => Some(A::Dismiss(D::Zoom)),
                ArrowLeft | PageUp => Some(A::ZoomPrev),
                ArrowRight | PageDown => Some(A::ZoomNext),
                Home => Some(A::ZoomFirst),
                End => Some(A::ZoomLast),
                Character('+' | '=') => Some(A::ZoomScaleUp),
                Character('-') => Some(A::ZoomScaleDown),
                _ => None,
            };
            assert_eq!(r(Layer::Zoom, zen, key), zoom, "zoom zen={zen} {key:?}");
            let dialog = (key == Escape).then_some(A::Dismiss(D::Dialog));
            assert_eq!(
                r(Layer::Dialog, zen, key),
                dialog,
                "dialog zen={zen} {key:?}"
            );
        }
    }
}

#[test]
fn is_scroll_key_is_true_for_exactly_the_scrolling_keys() {
    for key in keys() {
        assert_eq!(
            is_scroll_key(&key),
            SCROLL_KEYS.iter().any(|(k, _)| *k == key),
            "{key:?}"
        );
    }
}

#[test]
fn no_base_shortcut_resolves_while_a_dialog_or_zoom_is_on_top() {
    let base = [
        A::ToggleZen,
        A::ScaleUp,
        A::ScaleDown,
        A::ResetScale,
        A::SearchNext,
        A::SearchPrevious,
    ];
    for layer in [Layer::Zoom, Layer::Dialog] {
        for zen in [false, true] {
            for key in keys() {
                if let Some(action) = r(layer, zen, key) {
                    assert!(
                        !base.contains(&action),
                        "{layer:?} zen={zen} {key:?} resolved to base action {action:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn only_dismiss_resolves_while_a_dialog_is_on_top() {
    for zen in [false, true] {
        for key in keys() {
            let got = r(Layer::Dialog, zen, key);
            if key == Escape {
                assert_eq!(got, Some(A::Dismiss(D::Dialog)));
            } else {
                assert_eq!(got, None, "{key:?} must not resolve inside a dialog");
            }
        }
    }
}

#[test]
fn zoom_layer_keys() {
    let z = |key| r(Layer::Zoom, false, key);
    assert_eq!(z(ArrowLeft), Some(A::ZoomPrev));
    assert_eq!(z(PageUp), Some(A::ZoomPrev));
    assert_eq!(z(ArrowRight), Some(A::ZoomNext));
    assert_eq!(z(PageDown), Some(A::ZoomNext));
    assert_eq!(z(Home), Some(A::ZoomFirst));
    assert_eq!(z(End), Some(A::ZoomLast));
    assert_eq!(z(Character('+')), Some(A::ZoomScaleUp));
    assert_eq!(z(Character('=')), Some(A::ZoomScaleUp));
    assert_eq!(z(Character('-')), Some(A::ZoomScaleDown));
    assert_eq!(z(Escape), Some(A::Dismiss(D::Zoom)));
    // keys that mean something in the grid mean nothing here
    assert_eq!(z(Character('z')), None);
    assert_eq!(z(Character('0')), None);
}

#[test]
fn zoom_layer_actions_never_resolve_outside_the_zoom_layer() {
    let zoom_only = [
        A::ZoomScaleUp,
        A::ZoomScaleDown,
        A::ZoomPrev,
        A::ZoomNext,
        A::ZoomFirst,
        A::ZoomLast,
    ];
    for layer in [Layer::Base, Layer::Outline, Layer::Search, Layer::Dialog] {
        for zen in [false, true] {
            for key in keys() {
                if let Some(action) = r(layer, zen, key) {
                    assert!(
                        !zoom_only.contains(&action),
                        "{layer:?} {key:?} resolved to zoom action {action:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn escape_closes_the_top_most_layer_in_the_documented_order() {
    // Dialog → Zoom → Search → Outline → Zen → (idle).
    assert_eq!(r(Layer::Dialog, false, Escape), Some(A::Dismiss(D::Dialog)));
    assert_eq!(r(Layer::Zoom, false, Escape), Some(A::Dismiss(D::Zoom)));
    assert_eq!(r(Layer::Search, false, Escape), Some(A::Dismiss(D::Search)));
    assert_eq!(
        r(Layer::Outline, false, Escape),
        Some(A::Dismiss(D::Outline))
    );
    assert_eq!(r(Layer::Base, true, Escape), Some(A::Dismiss(D::Zen)));
    assert_eq!(
        r(Layer::Base, false, Escape),
        Some(A::Dismiss(D::NothingToDismiss))
    );
}

#[test]
fn layers_are_ordered_from_base_to_dialog() {
    let mut sorted = ALL_LAYERS;
    sorted.sort();
    assert_eq!(sorted, ALL_LAYERS);
}

#[test]
fn panels_are_not_dismissal_candidates_in_zen_mode() {
    // "Zen with the search flag set": the panels are not rendered, so Escape leaves Zen first.
    assert_eq!(r(Layer::Search, true, Escape), Some(A::Dismiss(D::Zen)));
    assert_eq!(r(Layer::Outline, true, Escape), Some(A::Dismiss(D::Zen)));
    assert_eq!(ctx(Layer::Search, true).effective_layer(), Layer::Base);
    // but zoom and dialog stay on top of zen
    assert_eq!(r(Layer::Zoom, true, Escape), Some(A::Dismiss(D::Zoom)));
    assert_eq!(r(Layer::Dialog, true, Escape), Some(A::Dismiss(D::Dialog)));
}

#[test]
fn one_press_resolves_to_exactly_one_dismissal_per_context() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            assert!(
                matches!(r(layer, zen, Escape), Some(A::Dismiss(_))),
                "{layer:?} zen={zen}"
            );
        }
    }
}

#[test]
fn unrelated_keys_resolve_to_nothing_everywhere() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            for key in [
                Character('a'),
                Character('q'),
                Character('1'),
                Character(' '),
                Enter,
                Other,
            ] {
                assert_eq!(r(layer, zen, key), None, "{layer:?} zen={zen} {key:?}");
            }
        }
    }
}

// ── Search next / previous (RFC 050 § 5.2, § 5.7) ────────────────────────────

#[test]
fn f3_steps_the_search_in_the_base_outline_and_search_layers() {
    for layer in [Layer::Base, Layer::Outline, Layer::Search] {
        assert_eq!(
            r(layer, false, F3 { shift: false }),
            Some(A::SearchNext),
            "{layer:?}"
        );
        assert_eq!(
            r(layer, false, F3 { shift: true }),
            Some(A::SearchPrevious),
            "{layer:?}"
        );
    }
}

#[test]
fn f3_means_nothing_in_zen_mode() {
    // the panel and its status line do not exist in zen mode, so a move would have no sign
    for layer in ALL_LAYERS {
        for shift in [false, true] {
            assert_eq!(
                r(layer, true, F3 { shift }),
                None,
                "{layer:?} shift={shift}"
            );
        }
    }
}

#[test]
fn f3_means_nothing_in_the_zoom_layer_and_in_dialogs() {
    for zen in [false, true] {
        for layer in [Layer::Zoom, Layer::Dialog] {
            for shift in [false, true] {
                assert_eq!(
                    r(layer, zen, F3 { shift }),
                    None,
                    "{layer:?} zen={zen} shift={shift}"
                );
            }
        }
    }
}

#[test]
fn the_search_actions_come_from_f3_only() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            for key in keys() {
                if matches!(r(layer, zen, key), Some(A::SearchNext | A::SearchPrevious)) {
                    assert!(matches!(key, F3 { .. }), "{layer:?} zen={zen} {key:?}");
                }
            }
        }
    }
}

#[test]
fn f3_is_not_a_scrolling_key() {
    assert!(!is_scroll_key(&F3 { shift: false }));
    assert!(!is_scroll_key(&F3 { shift: true }));
}

// ── Resolver ↔ documentation (docs/src/intermediate/shortcuts.md) ────────────

/// The documented shortcut table, mirrored: `label` is the exact first cell of the row in
/// `shortcuts.md`; `probes` are the (context, key, expected action) triples the row promises.
struct Row {
    section: &'static str,
    label: &'static str,
    probes: &'static [(Layer, bool, KeyDescriptor, ShortcutAction)],
}

const DOCUMENTED: &[Row] = &[
    Row {
        section: "Scrolling",
        label: "`PageDown` / `PageUp`",
        probes: &[
            (
                Layer::Base,
                false,
                PageDown,
                A::Scroll(ScrollStep::PageDown),
            ),
            (Layer::Base, true, PageDown, A::Scroll(ScrollStep::PageDown)),
            (Layer::Outline, false, PageUp, A::Scroll(ScrollStep::PageUp)),
            (Layer::Search, false, PageUp, A::Scroll(ScrollStep::PageUp)),
        ],
    },
    Row {
        section: "Scrolling",
        label: "`Home` / `End`",
        probes: &[
            (Layer::Base, false, Home, A::Scroll(ScrollStep::Top)),
            (Layer::Base, true, End, A::Scroll(ScrollStep::Bottom)),
            (Layer::Outline, false, Home, A::Scroll(ScrollStep::Top)),
            (Layer::Search, false, End, A::Scroll(ScrollStep::Bottom)),
        ],
    },
    Row {
        section: "Scrolling",
        label: "`↓` / `↑`",
        probes: &[
            (
                Layer::Base,
                false,
                ArrowDown,
                A::Scroll(ScrollStep::LineDown),
            ),
            (Layer::Base, true, ArrowUp, A::Scroll(ScrollStep::LineUp)),
            (
                Layer::Outline,
                false,
                ArrowDown,
                A::Scroll(ScrollStep::LineDown),
            ),
            (Layer::Search, false, ArrowUp, A::Scroll(ScrollStep::LineUp)),
        ],
    },
    Row {
        section: "Scrolling",
        label: "`→` / `←`",
        probes: &[
            (
                Layer::Base,
                false,
                ArrowRight,
                A::Scroll(ScrollStep::LineRight),
            ),
            (
                Layer::Base,
                true,
                ArrowLeft,
                A::Scroll(ScrollStep::LineLeft),
            ),
            (
                Layer::Outline,
                false,
                ArrowRight,
                A::Scroll(ScrollStep::LineRight),
            ),
            (
                Layer::Search,
                false,
                ArrowLeft,
                A::Scroll(ScrollStep::LineLeft),
            ),
        ],
    },
    Row {
        section: "Tile grid",
        label: "`Z`",
        probes: &[(Layer::Base, false, Character('z'), A::ToggleZen)],
    },
    Row {
        section: "Tile grid",
        label: "`+` or `=`",
        probes: &[
            (Layer::Base, false, Character('+'), A::ScaleUp),
            (Layer::Base, false, Character('='), A::ScaleUp),
        ],
    },
    Row {
        section: "Tile grid",
        label: "`-`",
        probes: &[(Layer::Base, false, Character('-'), A::ScaleDown)],
    },
    Row {
        section: "Tile grid",
        label: "`0`",
        probes: &[(Layer::Base, false, Character('0'), A::ResetScale)],
    },
    Row {
        section: "Tile grid",
        label: "`Ctrl + Scroll`",
        probes: &[], // a pointer gesture, handled by the wheel handler, not the resolver
    },
    Row {
        section: "Search results",
        label: "`F3`",
        probes: &[
            (Layer::Base, false, F3 { shift: false }, A::SearchNext),
            (Layer::Outline, false, F3 { shift: false }, A::SearchNext),
            (Layer::Search, false, F3 { shift: false }, A::SearchNext),
        ],
    },
    Row {
        section: "Search results",
        label: "`Shift + F3`",
        probes: &[
            (Layer::Base, false, F3 { shift: true }, A::SearchPrevious),
            (Layer::Outline, false, F3 { shift: true }, A::SearchPrevious),
            (Layer::Search, false, F3 { shift: true }, A::SearchPrevious),
        ],
    },
    Row {
        section: "Zoom overlay",
        label: "`←` / `PageUp`",
        probes: &[
            (Layer::Zoom, false, ArrowLeft, A::ZoomPrev),
            (Layer::Zoom, false, PageUp, A::ZoomPrev),
        ],
    },
    Row {
        section: "Zoom overlay",
        label: "`→` / `PageDown`",
        probes: &[
            (Layer::Zoom, false, ArrowRight, A::ZoomNext),
            (Layer::Zoom, false, PageDown, A::ZoomNext),
        ],
    },
    Row {
        section: "Zoom overlay",
        label: "`Home`",
        probes: &[(Layer::Zoom, false, Home, A::ZoomFirst)],
    },
    Row {
        section: "Zoom overlay",
        label: "`End`",
        probes: &[(Layer::Zoom, false, End, A::ZoomLast)],
    },
    Row {
        section: "Zoom overlay",
        label: "`+` / `=`",
        probes: &[
            (Layer::Zoom, false, Character('+'), A::ZoomScaleUp),
            (Layer::Zoom, false, Character('='), A::ZoomScaleUp),
        ],
    },
    Row {
        section: "Zoom overlay",
        label: "`-`",
        probes: &[(Layer::Zoom, false, Character('-'), A::ZoomScaleDown)],
    },
    Row {
        section: "Escape closes one layer",
        label: "External-link dialog or password prompt",
        probes: &[(Layer::Dialog, false, Escape, A::Dismiss(D::Dialog))],
    },
    Row {
        section: "Escape closes one layer",
        label: "Zoom overlay",
        probes: &[(Layer::Zoom, false, Escape, A::Dismiss(D::Zoom))],
    },
    Row {
        section: "Escape closes one layer",
        label: "Search panel",
        probes: &[(Layer::Search, false, Escape, A::Dismiss(D::Search))],
    },
    Row {
        section: "Escape closes one layer",
        label: "Outline panel",
        probes: &[(Layer::Outline, false, Escape, A::Dismiss(D::Outline))],
    },
    Row {
        section: "Escape closes one layer",
        label: "Zen mode",
        probes: &[
            (Layer::Base, true, Escape, A::Dismiss(D::Zen)),
            (Layer::Search, true, Escape, A::Dismiss(D::Zen)),
        ],
    },
];

const SHORTCUTS_MD: &str = include_str!("../../../../docs/src/intermediate/shortcuts.md");

/// `(section, first cell)` of every table row of the document (header and separator rows skipped).
fn documented_rows() -> Vec<(String, String)> {
    let mut section = String::new();
    let mut rows = Vec::new();
    let mut table_line = 0;
    for line in SHORTCUTS_MD.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            section = title.trim().to_string();
            table_line = 0;
        } else if line.starts_with('|') {
            table_line += 1;
            if table_line > 2 {
                let first = line.trim_start_matches('|').split('|').next().unwrap_or("");
                rows.push((section.clone(), first.trim().to_string()));
            }
        } else {
            table_line = 0;
        }
    }
    rows
}

#[test]
fn every_documented_shortcut_row_is_mirrored_and_every_mirrored_row_is_documented() {
    let documented = documented_rows();
    for (section, label) in &documented {
        if section == "Text fields" {
            continue; // fields are not resolver contexts; covered by the editable-field helper tests
        }
        if section == "Page grid" {
            continue; // a focused tile is not a resolver layer; its keys are mirrored in `grid_focus` (`the_page_grid_table_is_mirrored`)
        }
        assert!(
            DOCUMENTED
                .iter()
                .any(|row| row.section == section && row.label == label),
            "documented row [{section}] {label} has no probe in the resolver test table"
        );
    }
    for row in DOCUMENTED {
        assert!(
            documented
                .iter()
                .any(|(s, l)| s == row.section && l == row.label),
            "probe row [{}] {} is not in shortcuts.md",
            row.section,
            row.label
        );
    }
}

#[test]
fn every_documented_shortcut_resolves_to_its_documented_action() {
    for row in DOCUMENTED {
        for (layer, zen, key, expected) in row.probes {
            assert_eq!(
                r(*layer, *zen, *key),
                Some(*expected),
                "[{}] {}: {layer:?} zen={zen} {key:?}",
                row.section,
                row.label
            );
        }
    }
}

// ── RFC 049 § 9a R2: a running search is stopped first; the panel closes only when none runs ──────────────

fn running(top_layer: Layer, zen: bool, key: KeyDescriptor) -> Option<ShortcutAction> {
    resolve(
        ShortcutContext {
            top_layer,
            zen,
            search_running: true,
        },
        &key,
    )
}

#[test]
fn escape_in_the_search_layer_stops_a_running_search_and_closes_the_panel_only_when_none_runs() {
    assert_eq!(
        running(Layer::Search, false, Escape),
        Some(A::Dismiss(D::StopSearch)),
        "running: stop, the panel stays"
    );
    assert_eq!(
        r(Layer::Search, false, Escape),
        Some(A::Dismiss(D::Search)),
        "none running: close the panel"
    );
    // the two presses in order: stop, then close
    assert_eq!(search_escape(true), D::StopSearch);
    assert_eq!(search_escape(false), D::Search);
}

#[test]
fn every_layer_pair_with_a_running_search_keeps_the_priority_of_the_layers_above() {
    // The search layer is below the zoom view and the dialogs: they keep `Escape`, running or not.
    assert_eq!(
        running(Layer::Zoom, false, Escape),
        Some(A::Dismiss(D::Zoom))
    );
    assert_eq!(
        running(Layer::Dialog, false, Escape),
        Some(A::Dismiss(D::Dialog))
    );
    assert_eq!(
        running(Layer::Zoom, true, Escape),
        Some(A::Dismiss(D::Zoom))
    );
    assert_eq!(
        running(Layer::Dialog, true, Escape),
        Some(A::Dismiss(D::Dialog))
    );
    // The layers below the search layer (outline, base) never see a search stop: the panel is the only
    // place where a search runs and where it is stopped.
    assert_eq!(
        running(Layer::Outline, false, Escape),
        Some(A::Dismiss(D::Outline))
    );
    assert_eq!(
        running(Layer::Base, false, Escape),
        Some(A::Dismiss(D::NothingToDismiss))
    );
    // Zen hides the panel (and the job is dropped with it): `Escape` leaves Zen, it does not stop.
    assert_eq!(
        running(Layer::Search, true, Escape),
        Some(A::Dismiss(D::Zen))
    );
    assert_eq!(running(Layer::Base, true, Escape), Some(A::Dismiss(D::Zen)));
}

#[test]
fn a_running_search_changes_nothing_but_escape_in_the_search_layer() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            for key in keys() {
                let expected = match (layer, zen, key) {
                    (Layer::Search, false, Escape) => Some(A::Dismiss(D::StopSearch)),
                    _ => r(layer, zen, key),
                };
                assert_eq!(
                    running(layer, zen, key),
                    expected,
                    "{layer:?} zen={zen} {key:?}"
                );
            }
        }
    }
}

#[test]
fn one_press_is_one_dismissal_also_while_a_search_runs() {
    for layer in ALL_LAYERS {
        for zen in [false, true] {
            assert!(
                matches!(running(layer, zen, Escape), Some(A::Dismiss(_))),
                "{layer:?} zen={zen}"
            );
        }
    }
}
