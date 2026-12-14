use super::*;
use crate::layout::{LayoutGeneration, TileLayout};

/// `pages` pages in rows of `cols`, each row `height` tall and `pitch` apart, the first at y = 16.
fn rows(pages: usize, cols: usize, height: f32, pitch: f32) -> Vec<TileRow> {
    (0..pages.div_ceil(cols))
        .map(|r| TileRow {
            row_index: r,
            y_px: 16.0 + r as f32 * pitch,
            height_px: height,
            tile_indices: (r * cols..((r + 1) * cols).min(pages))
                .map(PageIndex)
                .collect(),
        })
        .collect()
}

fn layout_of(rows: Vec<TileRow>) -> TileLayout {
    TileLayout {
        generation: LayoutGeneration(0),
        content_width_px: 0.0,
        content_height_px: 0.0,
        rows,
        tiles: Vec::new(),
    }
}

fn mv(rows: &[TileRow], key: GridKey, from: usize, vh: f32) -> Option<usize> {
    grid_move(rows, key, PageIndex(from), vh).map(|p| p.0)
}

// ── the key mapping ─────────────────────────────────────────────────────────────────────────

#[test]
fn the_grid_keys_are_exactly_the_documented_ones() {
    use KeyDescriptor::*;
    let all = [
        Character('a'),
        Character(' '),
        Character('z'),
        Character('+'),
        Character('-'),
        Character('0'),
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
        Other,
    ];
    let ours: Vec<_> = all
        .iter()
        .filter_map(|k| grid_key(k).map(|g| (*k, g)))
        .collect();
    assert_eq!(
        ours,
        vec![
            (Character(' '), GridKey::Activate),
            (ArrowLeft, GridKey::Left),
            (ArrowRight, GridKey::Right),
            (ArrowUp, GridKey::Up),
            (ArrowDown, GridKey::Down),
            (PageUp, GridKey::PageUp),
            (PageDown, GridKey::PageDown),
            (Home, GridKey::Home),
            (End, GridKey::End),
            (Enter, GridKey::Activate),
        ]
    );
}

#[test]
fn keys_with_ctrl_alt_or_meta_are_not_ours() {
    // The app turns those into `Other` before it asks (`keys::descriptor_from`).
    assert_eq!(grid_key(&KeyDescriptor::Other), None);
}

// ── Left / Right ────────────────────────────────────────────────────────────────────────────

#[test]
fn left_and_right_walk_in_reading_order_across_rows() {
    let r = rows(7, 3, 100.0, 112.0); // 0 1 2 / 3 4 5 / 6
    assert_eq!(mv(&r, GridKey::Right, 0, 500.0), Some(1));
    assert_eq!(
        mv(&r, GridKey::Right, 2, 500.0),
        Some(3),
        "end of a row goes to the next row's first"
    );
    assert_eq!(
        mv(&r, GridKey::Left, 3, 500.0),
        Some(2),
        "start of a row goes to the previous row's last"
    );
    assert_eq!(mv(&r, GridKey::Left, 6, 500.0), Some(5));
}

#[test]
fn left_and_right_stop_at_the_ends() {
    let r = rows(7, 3, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::Left, 0, 500.0), None);
    assert_eq!(mv(&r, GridKey::Right, 6, 500.0), None);
}

// ── Up / Down ───────────────────────────────────────────────────────────────────────────────

#[test]
fn up_and_down_keep_the_column() {
    let r = rows(9, 3, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::Down, 1, 500.0), Some(4));
    assert_eq!(mv(&r, GridKey::Down, 4, 500.0), Some(7));
    assert_eq!(mv(&r, GridKey::Up, 7, 500.0), Some(4));
    assert_eq!(mv(&r, GridKey::Up, 2, 500.0), None, "first row");
    assert_eq!(mv(&r, GridKey::Down, 8, 500.0), None, "last row");
}

#[test]
fn down_into_a_shorter_last_row_lands_on_its_last_tile() {
    let r = rows(7, 3, 100.0, 112.0); // last row: only page 6
    assert_eq!(mv(&r, GridKey::Down, 5, 500.0), Some(6));
    assert_eq!(mv(&r, GridKey::Down, 4, 500.0), Some(6));
    let r = rows(8, 3, 100.0, 112.0); // last row: 6 7
    assert_eq!(mv(&r, GridKey::Down, 2, 500.0), Some(5));
    assert_eq!(
        mv(&r, GridKey::Down, 5, 500.0),
        Some(7),
        "column 2 does not exist in the last row"
    );
}

#[test]
fn one_column_up_and_down_are_the_previous_and_next_page() {
    let r = rows(5, 1, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::Down, 0, 500.0), Some(1));
    assert_eq!(mv(&r, GridKey::Up, 4, 500.0), Some(3));
    assert_eq!(mv(&r, GridKey::Up, 0, 500.0), None);
    assert_eq!(mv(&r, GridKey::Down, 4, 500.0), None);
}

// ── Home / End ──────────────────────────────────────────────────────────────────────────────

#[test]
fn home_and_end_go_to_the_first_and_last_page() {
    let r = rows(7, 3, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::Home, 4, 500.0), Some(0));
    assert_eq!(mv(&r, GridKey::End, 4, 500.0), Some(6));
    assert_eq!(mv(&r, GridKey::Home, 0, 500.0), None);
    assert_eq!(mv(&r, GridKey::End, 6, 500.0), None);
}

// ── PageUp / PageDown ───────────────────────────────────────────────────────────────────────

#[test]
fn page_down_takes_the_row_nearest_to_one_screen_further() {
    // Rows 100 tall, 112 apart; viewport 500 → step 450 → 4.02 rows → 4 rows further.
    let r = rows(100, 1, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::PageDown, 0, 500.0), Some(4));
    assert_eq!(mv(&r, GridKey::PageUp, 10, 500.0), Some(6));
}

#[test]
fn page_keys_move_at_least_one_row_even_in_a_tiny_or_zero_viewport() {
    let r = rows(100, 1, 100.0, 112.0);
    for vh in [0.0, 1.0, 50.0, 100.0] {
        assert_eq!(mv(&r, GridKey::PageDown, 5, vh), Some(6), "viewport {vh}");
        assert_eq!(mv(&r, GridKey::PageUp, 5, vh), Some(4), "viewport {vh}");
    }
}

#[test]
fn page_keys_with_tall_tiles_move_one_row_not_zero() {
    // The slice-1 case: a tile (793) is taller than the screen (567 → step 510): the nearest row is still one away.
    let r = rows(100, 1, 793.0, 804.0);
    for vh in [300.0, 567.0] {
        // At 300 the nearest row top to "one screen further" is the row itself: it must still move one row.
        assert_eq!(mv(&r, GridKey::PageDown, 0, vh), Some(1), "viewport {vh}");
        assert_eq!(mv(&r, GridKey::PageUp, 99, vh), Some(98), "viewport {vh}");
    }
}

#[test]
fn page_keys_are_clamped_to_the_grid() {
    let r = rows(10, 1, 100.0, 112.0);
    assert_eq!(
        mv(&r, GridKey::PageDown, 8, 2000.0),
        Some(9),
        "beyond the end goes to the last row"
    );
    assert_eq!(mv(&r, GridKey::PageDown, 9, 500.0), None);
    assert_eq!(mv(&r, GridKey::PageUp, 1, 2000.0), Some(0));
    assert_eq!(mv(&r, GridKey::PageUp, 0, 500.0), None);
}

#[test]
fn page_keys_keep_the_column_and_use_the_short_last_row() {
    let r = rows(14, 3, 100.0, 112.0); // rows 0..4, last row: 12 13
    assert_eq!(
        mv(&r, GridKey::PageDown, 1, 500.0),
        Some(13),
        "4 rows down is the short last row: column 1 exists"
    );
    assert_eq!(
        mv(&r, GridKey::PageDown, 2, 500.0),
        Some(13),
        "column 2 does not exist there: its last tile"
    );
    assert_eq!(
        mv(&r, GridKey::PageUp, 13, 500.0),
        Some(1),
        "back to column 1"
    );
}

#[test]
fn page_keys_follow_the_real_row_tops_not_the_row_count() {
    // Rows of different heights: the nearest top decides.
    let mut r = rows(5, 1, 100.0, 112.0);
    r[1].y_px = 116.0;
    r[2].y_px = 300.0;
    r[3].y_px = 460.0; // wanted from row 0 with viewport 500: 16 + 450 = 466 → row 3
    r[4].y_px = 900.0;
    assert_eq!(mv(&r, GridKey::PageDown, 0, 500.0), Some(3));
}

// ── general properties ──────────────────────────────────────────────────────────────────────

#[test]
fn activate_and_unknown_pages_do_not_move() {
    let r = rows(7, 3, 100.0, 112.0);
    assert_eq!(mv(&r, GridKey::Activate, 2, 500.0), None);
    assert_eq!(
        mv(&r, GridKey::Down, 99, 500.0),
        None,
        "a page the rows do not hold"
    );
    assert_eq!(grid_move(&[], GridKey::Down, PageIndex(0), 500.0), None);
}

#[test]
fn a_move_never_leaves_the_grid_and_never_stays_put() {
    let keys = [
        GridKey::Left,
        GridKey::Right,
        GridKey::Up,
        GridKey::Down,
        GridKey::PageUp,
        GridKey::PageDown,
        GridKey::Home,
        GridKey::End,
        GridKey::Activate,
    ];
    for (pages, cols) in [
        (1, 1),
        (2, 1),
        (5, 1),
        (5, 2),
        (7, 3),
        (12, 4),
        (13, 4),
        (100, 7),
    ] {
        let r = rows(pages, cols, 100.0, 112.0);
        for vh in [0.0, 120.0, 500.0, 5000.0] {
            for from in 0..pages {
                for key in keys {
                    if let Some(to) = mv(&r, key, from, vh) {
                        assert!(
                            to < pages,
                            "{pages}x{cols} vh {vh}: {key:?} from {from} -> {to}"
                        );
                        assert_ne!(
                            to, from,
                            "{pages}x{cols} vh {vh}: {key:?} from {from} stays"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn left_then_right_and_up_then_down_return_when_both_moved() {
    for (pages, cols) in [(5, 1), (7, 3), (12, 4), (13, 4)] {
        let r = rows(pages, cols, 100.0, 112.0);
        for from in 0..pages {
            if let Some(a) = mv(&r, GridKey::Left, from, 500.0) {
                assert_eq!(
                    mv(&r, GridKey::Right, a, 500.0),
                    Some(from),
                    "{pages}x{cols} left/right from {from}"
                );
            }
            if let Some(a) = mv(&r, GridKey::Right, from, 500.0) {
                assert_eq!(
                    mv(&r, GridKey::Left, a, 500.0),
                    Some(from),
                    "{pages}x{cols} right/left from {from}"
                );
            }
        }
    }
    // Up then Down returns in full rows (a short last row loses the column, by design).
    let r = rows(12, 4, 100.0, 112.0);
    for from in 4..12 {
        let up = mv(&r, GridKey::Up, from, 500.0).unwrap();
        assert_eq!(mv(&r, GridKey::Down, up, 500.0), Some(from));
    }
}

#[test]
fn repeated_right_visits_every_page_once() {
    let r = rows(13, 4, 100.0, 112.0);
    let mut at = 0;
    let mut seen = vec![0];
    while let Some(next) = mv(&r, GridKey::Right, at, 500.0) {
        seen.push(next);
        at = next;
    }
    assert_eq!(seen, (0..13).collect::<Vec<_>>());
}

// ── first_visible_page / anchor_page ────────────────────────────────────────────────────────

#[test]
fn the_first_visible_page_follows_the_offset() {
    let l = layout_of(rows(30, 3, 100.0, 112.0)); // rows at 16, 128, 240, …; bottoms at 116, 228, …
    assert_eq!(first_visible_page(&l, 0.0), Some(PageIndex(0)), "top");
    assert_eq!(
        first_visible_page(&l, 100.0),
        Some(PageIndex(0)),
        "the first row still shows its last 16 px"
    );
    assert_eq!(
        first_visible_page(&l, 116.0),
        Some(PageIndex(3)),
        "the first row is just gone"
    );
    assert_eq!(
        first_visible_page(&l, 500.0),
        Some(PageIndex(12)),
        "middle: row 4 (y 464..564)"
    );
    assert_eq!(
        first_visible_page(&l, 120.0),
        Some(PageIndex(3)),
        "in the gap between rows 0 and 1: the next row"
    );
    assert_eq!(
        first_visible_page(&l, 1_000_000.0),
        Some(PageIndex(27)),
        "beyond the content: the last row"
    );
}

#[test]
fn an_empty_layout_has_no_first_visible_page() {
    // The engine does not reject a document without pages, so this is handled here, not excluded:
    // no tile exists, so the viewer gives no tile the tab stop.
    assert_eq!(first_visible_page(&layout_of(Vec::new()), 0.0), None);
    assert_eq!(first_visible_row(&[], 0.0), 0);
}

#[test]
fn the_anchor_is_the_current_page_while_its_row_is_in_view() {
    let l = layout_of(rows(30, 3, 100.0, 112.0));
    assert_eq!(
        anchor_page(&l, PageIndex(4), 100.0, 300.0),
        PageIndex(4),
        "row 1 (128..228) is inside 100..400"
    );
    assert_eq!(
        anchor_page(&l, PageIndex(4), 220.0, 300.0),
        PageIndex(4),
        "its last 8 px are in view"
    );
}

#[test]
fn the_anchor_is_the_first_tile_in_view_when_the_current_row_is_out_of_view() {
    let l = layout_of(rows(30, 3, 100.0, 112.0));
    assert_eq!(
        anchor_page(&l, PageIndex(1), 500.0, 300.0),
        PageIndex(12),
        "scrolled down past it"
    );
    assert_eq!(
        anchor_page(&l, PageIndex(29), 0.0, 300.0),
        PageIndex(0),
        "scrolled up away from it"
    );
    assert_eq!(
        anchor_page(&l, PageIndex(99), 0.0, 300.0),
        PageIndex(0),
        "a page the layout does not hold"
    );
}

// ── documentation (docs/src/intermediate/shortcuts.md, section "Page grid") ─────────────────

const SHORTCUTS_MD: &str = include_str!("../../../../docs/src/intermediate/shortcuts.md");

/// The first cell of every table row of the "Page grid" section.
fn documented_grid_rows() -> Vec<String> {
    let mut in_section = false;
    let mut table_line = 0;
    let mut rows = Vec::new();
    for line in SHORTCUTS_MD.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            in_section = title.trim() == "Page grid";
            table_line = 0;
        } else if in_section && line.starts_with('|') {
            table_line += 1;
            if table_line > 2 {
                rows.push(
                    line.trim_start_matches('|')
                        .split('|')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                );
            }
        } else {
            table_line = 0;
        }
    }
    rows
}

#[test]
fn the_page_grid_table_is_mirrored() {
    use KeyDescriptor::*;
    // (the exact first cell in shortcuts.md, the keys the row promises)
    let promised: [(&str, &[(KeyDescriptor, GridKey)]); 6] = [
        ("`Tab`", &[]), // focus movement, not a grid key: `Tab` is `Other` and bubbles
        (
            "`←` / `→`",
            &[(ArrowLeft, GridKey::Left), (ArrowRight, GridKey::Right)],
        ),
        (
            "`↑` / `↓`",
            &[(ArrowUp, GridKey::Up), (ArrowDown, GridKey::Down)],
        ),
        (
            "`PageUp` / `PageDown`",
            &[(PageUp, GridKey::PageUp), (PageDown, GridKey::PageDown)],
        ),
        (
            "`Home` / `End`",
            &[(Home, GridKey::Home), (End, GridKey::End)],
        ),
        (
            "`Enter` / `Space`",
            &[
                (Enter, GridKey::Activate),
                (Character(' '), GridKey::Activate),
            ],
        ),
    ];
    let documented = documented_grid_rows();
    assert_eq!(
        documented,
        promised
            .iter()
            .map(|(l, _)| l.to_string())
            .collect::<Vec<_>>()
    );
    for (label, keys) in promised {
        for (key, expected) in keys {
            assert_eq!(grid_key(key), Some(*expected), "row {label}");
        }
    }
    assert_eq!(grid_key(&Other), None, "`Tab` is not a grid key");
}

// ── tab_stop_page ───────────────────────────────────────────────────────────────────────────

#[test]
fn the_tab_stop_is_the_last_focused_tile_else_the_first_one_in_view() {
    let l = layout_of(rows(30, 3, 100.0, 112.0));
    assert_eq!(
        tab_stop_page(&l, Some(PageIndex(7)), 0),
        Some(PageIndex(7)),
        "focus wins over the scroll row"
    );
    assert_eq!(tab_stop_page(&l, None, 0), Some(PageIndex(0)));
    assert_eq!(tab_stop_page(&l, None, 4), Some(PageIndex(12)));
    assert_eq!(
        tab_stop_page(&l, None, 999),
        Some(PageIndex(27)),
        "a stale row is clamped"
    );
    assert_eq!(
        tab_stop_page(&l, Some(PageIndex(99)), 2),
        Some(PageIndex(6)),
        "a page the layout no longer holds"
    );
    assert_eq!(tab_stop_page(&layout_of(Vec::new()), None, 0), None);
}

#[test]
fn exactly_one_tile_is_the_tab_stop() {
    for (pages, cols) in [(1, 1), (5, 1), (7, 3), (100, 7)] {
        let l = layout_of(rows(pages, cols, 100.0, 112.0));
        for focused in [
            None,
            Some(PageIndex(0)),
            Some(PageIndex(pages - 1)),
            Some(PageIndex(pages + 5)),
        ] {
            let stop = tab_stop_page(&l, focused, 1);
            let stops = (0..pages).filter(|&p| stop == Some(PageIndex(p))).count();
            assert_eq!(stops, 1, "{pages}x{cols} focused {focused:?}");
        }
    }
}
