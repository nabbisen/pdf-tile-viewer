//! Issue #63 / plan item B5, step 1: what PDFium does with the two search options ("match case",
//! "whole word") as our engine passes them. Engine only; the panel has no such controls yet.
//!
//! The rows are those of `rfcs/handoffs/release-2.2.0/063-search-options-engine-check.md`.
//! Every row **prints** what it observes (`OPT | …`; run with `--nocapture`). What we will promise
//! is asserted: the definition of the options for Latin text (rows 1–3), that the page-summary
//! search and the highlight search agree (row 6), and that the matches two option settings share
//! have identical rectangles (row 8). Rows 2 (the unknown part), 4, 5 and 7 (Japanese) are
//! measured and **not** asserted: they only have to return without an error.

use super::*;
use domain::search::{SearchHighlightSet, SearchQuery, SearchRequest, SearchResultSet};

/// The four option settings, in the order of the tables.
const COMBOS: [(&str, bool, bool); 4] = [
    ("default", false, false),
    ("case", true, false),
    ("word", false, true),
    ("both", true, true),
];

/// What one search found: the total and, per page (1-based), the number of matches.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Found {
    total: usize,
    pages: Vec<(usize, usize)>,
}

impl Found {
    fn of(results: &SearchResultSet) -> Self {
        Found {
            total: results.total_matches,
            pages: results
                .pages
                .iter()
                .map(|p| (p.page_index.display_number(), p.match_count))
                .collect(),
        }
    }

    /// The matches on one page (1-based); the search is over the whole document, the rows are one page each.
    fn on_page(&self, page: usize) -> usize {
        self.pages
            .iter()
            .find(|(p, _)| *p == page)
            .map_or(0, |(_, n)| *n)
    }

    /// `3` or `3 [p1:2 p3:1]`.
    fn cell(&self) -> String {
        if self.pages.is_empty() {
            return "0".to_string();
        }
        let pages: Vec<String> = self
            .pages
            .iter()
            .map(|(p, n)| format!("p{p}:{n}"))
            .collect();
        format!("{} [{}]", self.total, pages.join(" "))
    }
}

struct Opened<'a> {
    engine: &'a EngineHandle,
    session: domain::document::DocumentSession,
}

fn open<'a>(engine: &'a EngineHandle, name: &str) -> Opened<'a> {
    let session = block_on(engine.open_document(fixture(name)))
        .expect("engine reachable")
        .expect("fixture opens");
    Opened { engine, session }
}

fn request(doc: &Opened<'_>, text: &str, case: bool, word: bool) -> SearchRequest {
    SearchRequest {
        document_id: doc.session.id,
        generation: doc.session.generation,
        query: SearchQuery {
            text: text.to_string(),
            case_sensitive: case,
            whole_word: word,
        },
    }
}

/// The page-summary search (`search_document`).
fn summary(doc: &Opened<'_>, text: &str, case: bool, word: bool) -> Found {
    let results = block_on(doc.engine.search_document(request(doc, text, case, word)))
        .expect("engine reachable")
        .expect("the search runs");
    Found::of(&results)
}

/// The highlight search (`search_document_with_highlights`): the summary it carries and the rectangles.
fn with_highlights(
    doc: &Opened<'_>,
    text: &str,
    case: bool,
    word: bool,
) -> (Found, SearchHighlightSet) {
    let (results, highlights) = block_on(
        doc.engine
            .search_document_with_highlights(request(doc, text, case, word)),
    )
    .expect("engine reachable")
    .expect("the search runs");
    (Found::of(&results), highlights)
}

/// One printed row of a table: the four option settings next to each other.
fn print_row(row: &str, doc: &Opened<'_>, text: &str) -> Vec<Found> {
    let found: Vec<Found> = COMBOS
        .iter()
        .map(|(_, case, word)| summary(doc, text, *case, *word))
        .collect();
    println!(
        "OPT | row {row} | query {text:?} | default {} | case {} | word {} | both {}",
        found[0].cell(),
        found[1].cell(),
        found[2].cell(),
        found[3].cell()
    );
    found
}

// ── Rows 1–5: Latin ───────────────────────────────────────────────────────────

#[test]
fn row_1_match_case_counts_only_the_exact_case() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    let f = print_row("1  (page 1: `Word word WORD wOrd`)", &doc, "word");
    // Expected by the design: default 4 (all spellings), case on 1 (the lower-case one), on page 1.
    // (The query is searched in the whole file: the later pages hold the word too, so the row is read on its page.)
    assert_eq!(f[0].on_page(1), 4, "default finds all four spellings");
    assert_eq!(f[1].on_page(1), 1, "match case finds only `word`");
    // The two options together can only narrow the case result.
    assert!(f[3].on_page(1) <= f[1].on_page(1));
}

#[test]
fn row_2_whole_word_does_not_find_a_word_inside_another() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    let f = print_row(
        "2  (page 2: `art part artist art. art, art-house (art) art2 art_x`)",
        &doc,
        "art",
    );
    // Default is a substring search: nine occurrences on page 2. This is the definition we can promise.
    assert_eq!(f[0].on_page(2), 9, "default is a substring search");
    // Whole word is a restriction of default, never an extension.
    assert!(f[2].total <= f[0].total);
    // `part` and `artist` are never whole-word matches: at most 9 - 2 on page 2. What the
    // punctuation cases (`art-house`, `art2`, `art_x`) do is recorded, not asserted.
    let word_on_page_2 = f[2].on_page(2);
    assert!(
        word_on_page_2 <= 7,
        "`part` and `artist` must not be whole-word matches (found {word_on_page_2})"
    );
    println!(
        "OPT | row 2 whole word on page 2: {word_on_page_2} of 9 \
         (4 expected from `art`, `art.`, `art,`, `(art)`; `art-house`, `art2`, `art_x` unknown)"
    );
}

#[test]
fn row_3_case_and_whole_word_combine() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    let f = print_row("3  (page 3: `Art art ART`)", &doc, "art");
    let on_page_3 = |x: &Found| x.pages.iter().find(|(p, _)| *p == 3).map_or(0, |(_, n)| *n);
    assert_eq!(on_page_3(&f[0]), 3, "default: all three spellings");
    assert_eq!(on_page_3(&f[1]), 1, "case on: `art` only");
    assert_eq!(on_page_3(&f[2]), 3, "whole word does not change this page");
    assert_eq!(on_page_3(&f[3]), 1, "both on: `art` only");
}

#[test]
fn row_4_a_phrase_and_a_double_space_are_recorded() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    print_row("4  (page 4: `big dog, big  dog, BIG DOG`)", &doc, "big dog");
    print_row("4b (the same, one space typed as two)", &doc, "big  dog");
}

#[test]
fn row_5_a_query_with_spaces_around_it_is_recorded() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    // The engine uses the text it is given. The app trims before it builds the query
    // (`search_panel.rs`: `input_text.read().trim()`), so the engine never sees the spaces from the panel.
    print_row(
        "5  (page 5: `a word here, word`), untrimmed",
        &doc,
        " word ",
    );
    print_row("5b (the same, trimmed as the app sends it)", &doc, "word");
    print_row("5c (leading space only)", &doc, " word");
    print_row("5d (trailing space only)", &doc, "word ");
}

/// The tokens of page 7 of the Latin fixture, one per line (see `generate_fixtures.py`).
const TOKENS: [&str; 12] = [
    "art",
    "art.",
    "art,",
    "(art)",
    "part",
    "artist",
    "art-house",
    "art2",
    "art_x",
    "art's",
    "art:",
    "\"art\"",
];

#[test]
fn row_2b_which_tokens_whole_word_accepts_is_recorded() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-latin.pdf");
    let (_, default) = with_highlights(&doc, "art", false, false);
    let (_, word) = with_highlights(&doc, "art", false, true);
    let page = |set: &SearchHighlightSet| {
        set.pages
            .iter()
            .find(|p| p.page_index.display_number() == 7)
            .map(|p| p.highlights.clone())
            .unwrap_or_default()
    };
    let (all, accepted) = (page(&default), page(&word));
    // One match per line by default (every token holds `art` once), in line order.
    assert_eq!(all.len(), TOKENS.len(), "one default match per token line");
    let mut verdicts = Vec::new();
    for (token, line) in TOKENS.iter().zip(&all) {
        let key = rect_key(line);
        let yes = accepted.iter().any(|a| rect_key(a) == key);
        verdicts.push(format!("{token}={}", if yes { "yes" } else { "no" }));
    }
    println!(
        "OPT | row 2b | whole word accepts (query \"art\", one token per line): {}",
        verdicts.join(" ")
    );
    // What we can promise: a plain token and a word inside another word are told apart.
    let accepts = |token: &str| {
        TOKENS
            .iter()
            .position(|t| *t == token)
            .map(|i| accepted.iter().any(|a| rect_key(a) == rect_key(&all[i])))
            .unwrap()
    };
    assert!(accepts("art"));
    assert!(!accepts("part"));
    assert!(!accepts("artist"));
}

// ── Row 7: Japanese (recorded, nothing asserted) ──────────────────────────────

#[test]
fn row_7_japanese_is_recorded() {
    let engine = require_engine!();
    let doc = open(&engine, "search-options-japanese.pdf");
    println!(
        "OPT | japanese fixture: {} pages (1 running text, 2 the word alone / between marks / with a space, 3 katakana, 4 full-width and half-width Latin)",
        doc.session.pages.len()
    );
    // Before anything: does PDFium extract the text of this page without an installed font?
    let none = summary(&doc, "\u{6771}\u{4eac}", false, false);
    println!(
        "OPT | japanese text extractable (東京 found at all): {}",
        none.total > 0
    );
    for query in [
        "\u{6771}\u{4eac}",                         // 東京
        "\u{6771}\u{4eac}\u{90fd}",                 // 東京都
        "\u{30c8}\u{30a6}\u{30ad}\u{30e7}\u{30a6}", // トウキョウ
        "\u{30bf}\u{30ef}\u{30fc}",                 // タワー
        "ABC",
        "abc",
        "\u{ff21}\u{ff22}\u{ff23}", // ＡＢＣ
        "\u{ff41}\u{ff42}\u{ff43}", // ａｂｃ
    ] {
        print_row("7", &doc, query);
    }
}

// ── Rows 6 and 8: what we will promise ────────────────────────────────────────

/// The queries of every row above, with the fixture each belongs to.
fn all_queries() -> Vec<(&'static str, &'static str)> {
    let latin = "search-options-latin.pdf";
    let japanese = "search-options-japanese.pdf";
    vec![
        (latin, "word"),
        (latin, "art"),
        (latin, "big dog"),
        (latin, "big  dog"),
        (latin, " word "),
        (latin, "tile"),
        (latin, "Tile"),
        (japanese, "\u{6771}\u{4eac}"),
        (japanese, "\u{30bf}\u{30ef}\u{30fc}"),
        (japanese, "ABC"),
        (japanese, "abc"),
        (japanese, "\u{ff21}\u{ff22}\u{ff23}"),
    ]
}

#[test]
fn row_6_the_two_search_paths_agree_for_every_query_and_option() {
    let engine = require_engine!();
    let mut compared = 0;
    for (file, text) in all_queries() {
        let doc = open(&engine, file);
        for (name, case, word) in COMBOS {
            let by_summary = summary(&doc, text, case, word);
            let (by_highlights, _) = with_highlights(&doc, text, case, word);
            assert_eq!(
                by_summary, by_highlights,
                "{file} {text:?} {name}: the two paths must give the same totals and pages"
            );
            compared += 1;
        }
    }
    println!("OPT | row 6: {compared} (query, option) combinations, both paths identical");
}

#[test]
fn row_6_every_option_only_narrows_the_default_result() {
    let engine = require_engine!();
    for (file, text) in all_queries() {
        let doc = open(&engine, file);
        let default = summary(&doc, text, false, false).total;
        for (name, case, word) in COMBOS {
            let found = summary(&doc, text, case, word).total;
            assert!(
                found <= default,
                "{file} {text:?} {name}: {found} matches is more than the default's {default}"
            );
        }
        // Both on can never find more than either alone.
        let both = summary(&doc, text, true, true).total;
        assert!(
            both <= summary(&doc, text, true, false).total,
            "{file} {text:?}"
        );
        assert!(
            both <= summary(&doc, text, false, true).total,
            "{file} {text:?}"
        );
    }
}

/// The rectangles of a match, as comparable numbers (bit patterns: the same PDFium call gives the same floats).
fn rect_key(highlight: &domain::search::TextHighlight) -> Vec<[u32; 4]> {
    highlight
        .page_rects
        .iter()
        .map(|r| {
            [
                r.x.to_bits(),
                r.y.to_bits(),
                r.width.to_bits(),
                r.height.to_bits(),
            ]
        })
        .collect()
}

#[test]
fn row_8_shared_matches_have_identical_rectangles_and_stay_in_page_order() {
    let engine = require_engine!();
    let mut shared_matches = 0;
    for (file, text) in all_queries() {
        let doc = open(&engine, file);
        let (_, default) = with_highlights(&doc, text, false, false);
        for (name, case, word) in COMBOS {
            let (_, set) = with_highlights(&doc, text, case, word);
            // Pages come in ascending order, and so do the matches on a page.
            let pages: Vec<usize> = set.pages.iter().map(|p| p.page_index.0).collect();
            assert!(
                pages.windows(2).all(|w| w[0] < w[1]),
                "{file} {text:?} {name}: pages {pages:?}"
            );
            for page in &set.pages {
                let order: Vec<usize> = page.highlights.iter().map(|h| h.match_index).collect();
                assert!(
                    order.windows(2).all(|w| w[0] < w[1]),
                    "{file} {text:?} {name}: {order:?}"
                );
                // Every match of this setting is also a match of the default, with the same rectangles.
                let in_default = default
                    .pages
                    .iter()
                    .find(|p| p.page_index == page.page_index)
                    .unwrap_or_else(|| {
                        panic!("{file} {text:?} {name}: page missing from the default")
                    });
                for highlight in &page.highlights {
                    let key = rect_key(highlight);
                    assert!(
                        in_default.highlights.iter().any(|d| rect_key(d) == key),
                        "{file} {text:?} {name}: a match without its rectangles in the default result"
                    );
                    shared_matches += 1;
                }
            }
        }
    }
    println!(
        "OPT | row 8: {shared_matches} (match, setting) pairs checked against the default's rectangles"
    );
}
