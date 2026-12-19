use super::*;
use domain::geometry::PageRect;
use domain::render::ScaleBucket;
use domain::search::TextHighlight;

fn descriptor() -> PageDescriptor {
    PageDescriptor {
        page_index: PageIndex(0),
        display_width_points: 612.0,
        display_height_points: 792.0,
    }
}

fn highlights() -> PageHighlightSet {
    PageHighlightSet {
        page_index: PageIndex(0),
        highlights: vec![TextHighlight {
            match_index: 0,
            page_rects: vec![PageRect {
                x: 0.0,
                y: 0.0, // display space: the top 10% of the page
                width: 612.0,
                height: 79.2,
            }],
        }],
    }
}

#[test]
fn tile_highlights_use_page_descriptor_transform() {
    let rects = tile_highlight_rects(
        PageIndex(0),
        &[descriptor()],
        Some(&highlights()),
        None,
        &TileImageState::Ready {
            uri: "data:image/png;base64,".to_string(),
            bucket: ScaleBucket(200),
        },
        1224,
        1584,
    );

    assert_eq!(rects.len(), 1);
    assert!((rects[0].rect.width - 1224.0).abs() < 1.0);
    assert!((rects[0].rect.height - 158.4).abs() < 1.0);
    assert!(rects[0].rect.y < 2.0);
}

#[test]
fn tile_highlights_do_not_fallback_to_raw_pdf_rects() {
    let rects = tile_highlight_rects(
        PageIndex(0),
        &[],
        Some(&highlights()),
        None,
        &TileImageState::Ready {
            uri: "data:image/png;base64,".to_string(),
            bucket: ScaleBucket(200),
        },
        1224,
        1584,
    );

    assert!(rects.is_empty());
}

// ── RFC 042 § 5.2: names, roles, tab stop ───────────────────────────────────────────────────

#[test]
fn a_tile_is_named_page_n_of_m_in_english_and_japanese() {
    assert_eq!(
        tile_label(Locale::En, PageIndex(11), 100, None),
        "Page 12 of 100"
    );
    assert_eq!(
        tile_label(Locale::Ja, PageIndex(11), 100, None),
        "ページ 12 / 100"
    );
}

#[test]
fn a_tile_with_matches_says_how_many() {
    assert_eq!(
        tile_label(Locale::En, PageIndex(11), 100, Some(3)),
        "Page 12 of 100, 3 matches"
    );
    assert_eq!(
        tile_label(Locale::En, PageIndex(0), 1, Some(1)),
        "Page 1 of 1, 1 match"
    );
    assert_eq!(
        tile_label(Locale::Ja, PageIndex(11), 100, Some(3)),
        "ページ 12 / 100、3 件一致"
    );
    assert_eq!(
        tile_label(Locale::Ja, PageIndex(0), 5, Some(1)),
        "ページ 1 / 5、1 件一致"
    );
}

#[test]
fn the_group_has_a_name_in_both_languages() {
    assert_eq!(t(Locale::En, MessageKey::PageGridGroupLabel), "Pages");
    assert_eq!(t(Locale::Ja, MessageKey::PageGridGroupLabel), "ページ");
}

#[test]
fn exactly_one_tile_has_tabindex_zero() {
    for stop in [
        None,
        Some(PageIndex(0)),
        Some(PageIndex(3)),
        Some(PageIndex(9)),
    ] {
        let zeros = (0..10)
            .filter(|&p| tab_index_of(PageIndex(p), stop) == "0")
            .count();
        assert_eq!(zeros, usize::from(stop.is_some()), "{stop:?}");
        let others = (0..10)
            .filter(|&p| tab_index_of(PageIndex(p), stop) == "-1")
            .count();
        assert_eq!(zeros + others, 10);
    }
}

// ── a real render of the grid (virtual DOM, no window) ──────────────────────────────────────

use dioxus::core::{AttributeValue, Mutation};
use domain::layout::{
    LayoutGeneration, PagesPerRowMode, TileLayoutInput, ViewerScale, compute_layout,
};
use domain::search::{MatchRef, PageSearchSummary};

#[derive(Clone, PartialEq, Props)]
struct HarnessProps {
    locale: Locale,
    layout: TileLayout,
    summaries: Vec<PageSearchSummary>,
    tab_stop: Option<PageIndex>,
    /// Pages with an image (state `Ready`) and highlights on them, for the overlays (RFC 050).
    highlights: Vec<PageHighlightSet>,
    current: Option<MatchRef>,
}

#[component]
fn Harness(props: HarnessProps) -> Element {
    let locale = props.locale;
    let memo = use_memo(move || locale);
    use_context_provider(move || memo);
    let ready = !props.highlights.is_empty();
    let images = use_signal(move || {
        if ready {
            (0..3)
                .map(|i| {
                    (
                        PageIndex(i),
                        TileImageState::Ready {
                            uri: "data:image/png;base64,".to_string(),
                            bucket: ScaleBucket(100),
                        },
                    )
                })
                .collect()
        } else {
            TileImages::new()
        }
    });
    rsx! {
        TileGrid {
            layout: props.layout.clone(),
            tile_images: images,
            show_page_numbers: false,
            search_summaries: props.summaries.clone(),
            search_highlights: props.highlights.clone(),
            current_match: props.current,
            page_descriptors: if ready { three_pages() } else { Vec::new() },
            on_tile_click: None,
            scroll_container_id: "x".to_string(),
            tab_stop: props.tab_stop,
            on_tile_focus: Callback::new(|_| {}),
            on_tile_key: Callback::new(|_| {}),
        }
    }
}

fn three_pages() -> Vec<PageDescriptor> {
    (0..3)
        .map(|i| PageDescriptor {
            page_index: PageIndex(i),
            display_width_points: 612.0,
            display_height_points: 792.0,
        })
        .collect()
}

fn three_page_layout() -> TileLayout {
    compute_layout(
        &TileLayoutInput {
            pages: three_pages(),
            viewport_width_px: 1000.0,
            scale: ViewerScale::clamped(1.0),
            mode: PagesPerRowMode::Auto,
            gap_px: 12.0,
            padding_px: 16.0,
            label_height_px: 0.0,
        },
        LayoutGeneration(0),
    )
}

/// The text values the render set for the attribute `name`, in document order.
fn rendered_attribute(props: HarnessProps, name: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(Harness, props);
    dom.rebuild_to_vec()
        .edits
        .into_iter()
        .filter_map(|edit| match edit {
            Mutation::SetAttribute {
                name: n,
                value: AttributeValue::Text(text),
                ..
            } if n == name => Some(text),
            _ => None,
        })
        .collect()
}

fn harness(
    locale: Locale,
    summaries: Vec<PageSearchSummary>,
    tab_stop: Option<PageIndex>,
) -> HarnessProps {
    HarnessProps {
        locale,
        layout: three_page_layout(),
        summaries,
        tab_stop,
        highlights: Vec::new(),
        current: None,
    }
}

#[test]
fn the_rendered_grid_has_exactly_one_tab_stop() {
    for stop in [Some(PageIndex(0)), Some(PageIndex(2))] {
        let tabindex = rendered_attribute(harness(Locale::En, Vec::new(), stop), "tabindex");
        assert_eq!(tabindex.len(), 3, "one tabindex per tile: {tabindex:?}");
        assert_eq!(
            tabindex.iter().filter(|v| *v == "0").count(),
            1,
            "{tabindex:?}"
        );
        assert_eq!(
            tabindex.iter().filter(|v| *v == "-1").count(),
            2,
            "{tabindex:?}"
        );
        let at = tabindex.iter().position(|v| v == "0").unwrap();
        assert_eq!(
            Some(PageIndex(at)),
            stop,
            "the tab stop is the requested tile"
        );
    }
}

#[test]
fn the_rendered_tiles_are_named_and_the_group_has_a_name() {
    let en = rendered_attribute(harness(Locale::En, Vec::new(), None), "aria-label");
    assert_eq!(en, ["Pages", "Page 1 of 3", "Page 2 of 3", "Page 3 of 3"]);
    let ja = rendered_attribute(harness(Locale::Ja, Vec::new(), None), "aria-label");
    assert_eq!(
        ja,
        ["ページ", "ページ 1 / 3", "ページ 2 / 3", "ページ 3 / 3"]
    );
}

#[test]
fn the_rendered_name_of_a_page_with_matches_says_how_many() {
    let summaries = vec![PageSearchSummary {
        page_index: PageIndex(1),
        match_count: 3,
    }];
    let en = rendered_attribute(harness(Locale::En, summaries.clone(), None), "aria-label");
    assert_eq!(
        en,
        [
            "Pages",
            "Page 1 of 3",
            "Page 2 of 3, 3 matches",
            "3 matches",
            "Page 3 of 3"
        ],
        "the badge keeps its own label"
    );
    let ja = rendered_attribute(harness(Locale::Ja, summaries, None), "aria-label");
    assert_eq!(
        ja,
        [
            "ページ",
            "ページ 1 / 3",
            "ページ 2 / 3、3 件一致",
            "3 件一致",
            "ページ 3 / 3"
        ]
    );
}

// ── RFC 050 § 5.3: the current match is drawn with a second class ───────────────────────────

fn line_rect(y: f32) -> PageRect {
    PageRect {
        x: 50.0,
        y,
        width: 100.0,
        height: 12.0,
    }
}

/// Page 1 holds two matches (the second over two lines), page 2 one.
fn page_highlights() -> Vec<PageHighlightSet> {
    vec![
        PageHighlightSet {
            page_index: PageIndex(0),
            highlights: vec![
                TextHighlight {
                    match_index: 0,
                    page_rects: vec![line_rect(100.0)],
                },
                TextHighlight {
                    match_index: 1,
                    page_rects: vec![line_rect(200.0), line_rect(212.0)],
                },
            ],
        },
        PageHighlightSet {
            page_index: PageIndex(1),
            highlights: vec![TextHighlight {
                match_index: 0,
                page_rects: vec![line_rect(300.0)],
            }],
        },
    ]
}

fn overlay_classes(current: Option<MatchRef>) -> Vec<String> {
    let props = HarnessProps {
        highlights: page_highlights(),
        current,
        ..harness(Locale::En, Vec::new(), None)
    };
    rendered_attribute(props, "class")
        .into_iter()
        .filter(|class| class.starts_with("highlight-overlay"))
        .collect()
}

fn current_count(classes: &[String]) -> usize {
    classes
        .iter()
        .filter(|class| class.contains("highlight-current"))
        .count()
}

#[test]
fn without_a_current_match_no_overlay_is_marked() {
    let classes = overlay_classes(None);
    assert_eq!(classes.len(), 4, "{classes:?}");
    assert_eq!(current_count(&classes), 0, "{classes:?}");
}

#[test]
fn the_current_class_is_on_exactly_the_boxes_of_one_match() {
    let on = |page, index| {
        let classes = overlay_classes(Some(MatchRef {
            page: PageIndex(page),
            index,
        }));
        assert_eq!(classes.len(), 4, "{classes:?}");
        current_count(&classes)
    };
    assert_eq!(on(0, 0), 1);
    assert_eq!(
        on(0, 1),
        2,
        "a match over two lines has two boxes, both marked"
    );
    assert_eq!(on(1, 0), 1);
    assert_eq!(on(2, 0), 0, "a page without overlays");
    assert_eq!(on(0, 9), 0, "a match without a highlight");
}

#[test]
fn the_marked_box_is_the_one_of_the_current_match() {
    // document order of the overlays: page 1 match 0, page 1 match 1 (two boxes), page 2 match 0
    let classes = overlay_classes(Some(MatchRef {
        page: PageIndex(0),
        index: 1,
    }));
    let marked: Vec<bool> = classes
        .iter()
        .map(|class| class.contains("highlight-current"))
        .collect();
    assert_eq!(marked, vec![false, true, true, false]);
}
