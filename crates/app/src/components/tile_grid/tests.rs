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
        &TileImageState::Ready {
            uri: "data:image/png;base64,".to_string(),
            bucket: ScaleBucket(200),
        },
        1224,
        1584,
    );

    assert_eq!(rects.len(), 1);
    assert!((rects[0].width - 1224.0).abs() < 1.0);
    assert!((rects[0].height - 158.4).abs() < 1.0);
    assert!(rects[0].y < 2.0);
}

#[test]
fn tile_highlights_do_not_fallback_to_raw_pdf_rects() {
    let rects = tile_highlight_rects(
        PageIndex(0),
        &[],
        Some(&highlights()),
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
use domain::search::PageSearchSummary;

#[derive(Clone, PartialEq, Props)]
struct HarnessProps {
    locale: Locale,
    layout: TileLayout,
    summaries: Vec<PageSearchSummary>,
    tab_stop: Option<PageIndex>,
}

#[component]
fn Harness(props: HarnessProps) -> Element {
    let locale = props.locale;
    let memo = use_memo(move || locale);
    use_context_provider(move || memo);
    let images = use_signal(TileImages::new);
    rsx! {
        TileGrid {
            layout: props.layout.clone(),
            tile_images: images,
            show_page_numbers: false,
            search_summaries: props.summaries.clone(),
            search_highlights: Vec::new(),
            page_descriptors: Vec::new(),
            on_tile_click: None,
            scroll_container_id: "x".to_string(),
            tab_stop: props.tab_stop,
            on_tile_focus: Callback::new(|_| {}),
            on_tile_key: Callback::new(|_| {}),
        }
    }
}

fn three_page_layout() -> TileLayout {
    compute_layout(
        &TileLayoutInput {
            pages: (0..3)
                .map(|i| PageDescriptor {
                    page_index: PageIndex(i),
                    display_width_points: 612.0,
                    display_height_points: 792.0,
                })
                .collect(),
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
