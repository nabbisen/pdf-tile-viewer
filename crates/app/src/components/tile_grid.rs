//! Tile grid: renders all page tiles with search markers and highlight overlays.
//!
//! Search integration (RFC 010/011):
//! - Matched pages receive a badge showing the match count.
//! - Exact highlight rectangles from `SearchHighlightSet` are rendered as
//!   semi-transparent yellow overlays absolutely positioned over the tile image.
//!   Coordinates are transformed from PDF-space via `page_rect_to_image_rect`.
//!
//! Keyboard (RFC 042 § 5.2): the grid is a labelled group of buttons with ONE tab stop (roving
//! `tabindex`). A focused tile consumes exactly the keys of `domain::grid_focus::grid_key` and
//! reports them to the viewer, which knows the layout and the scroll position; every other key
//! bubbles to the viewer as before.

use dioxus::prelude::*;

use domain::document::{PageDescriptor, PageIndex};
use domain::grid_focus::GridKey;
use domain::layout::TileLayout;
use domain::search::{MatchRef, PageHighlightSet, PageSearchSummary};

use crate::components::highlight::{HighlightBox, highlight_boxes, overlay_class};
use crate::i18n::{Locale, MessageKey, plural, t};
use crate::keys::grid_key_of;
use crate::state::{TileImageState, TileImages};

#[component]
pub fn TileGrid(
    layout: TileLayout,
    tile_images: Signal<TileImages>,
    show_page_numbers: bool,
    /// Per-page search match summaries for badge display (RFC 010).
    search_summaries: Vec<PageSearchSummary>,
    /// Per-page highlight rectangles for overlay (RFC 011); empty = no overlays.
    search_highlights: Vec<PageHighlightSet>,
    /// The current search match (RFC 050): its overlays are drawn with the second class.
    current_match: Option<MatchRef>,
    /// Page descriptors from the active session, used to transform PDF-space
    /// highlight rectangles into rendered tile-image pixels (RFC 011).
    page_descriptors: Vec<PageDescriptor>,
    on_tile_click: Option<Callback<PageIndex>>,
    scroll_container_id: String,
    /// The one tile that is a tab stop (`tabindex="0"`); every other tile is `-1`.
    tab_stop: Option<PageIndex>,
    /// A tile received focus (Tab, a key, or a click): it becomes the current tile.
    on_tile_focus: Callback<PageIndex>,
    /// A grid key was pressed on a focused tile.
    on_tile_key: Callback<(PageIndex, GridKey)>,
) -> Element {
    let locale: Memo<Locale> = use_context();
    let images = tile_images.read();
    let page_total = layout.tiles.len();
    let group_label = t(locale(), MessageKey::PageGridGroupLabel);

    rsx! {
        div {
                class: "tile-grid-canvas",
                role: "group",
                "aria-label": "{group_label}",
                style: "position: relative; \
                        width: {layout.content_width_px}px; \
                        height: {layout.content_height_px}px;",
                for tile in &layout.tiles {
                    {
                        let idx = tile.page_index;
                        let x = tile.image_rect_px.x;
                        let y = tile.image_rect_px.y;
                        let w = tile.image_rect_px.width;
                        let h = tile.image_rect_px.height;
                        let display_num = idx.display_number();
                        let image_state = images.get(&idx).cloned()
                            .unwrap_or(TileImageState::Pending);
                        let tile_id = format!("tile-{}", idx.0);
                        let page_alt = format!(
                            "{} {display_num}",
                            t(locale(), MessageKey::PageImageAltPrefix)
                        );
                        let click_cb = on_tile_click;
                        let (focus_cb, key_cb) = (on_tile_focus, on_tile_key);

                        // Search match badge and highlights
                        let match_count = search_summaries
                            .iter()
                            .find(|s| s.page_index == idx)
                            .map(|s| s.match_count);
                        let page_highlights = search_highlights
                            .iter()
                            .find(|p| p.page_index == idx)
                            .cloned();

                        let tile_name = tile_label(locale(), idx, page_total, match_count);
                        let tab_index = tab_index_of(idx, tab_stop);

                        // Highlight rects in image-space pixels (RFC 011 §6).
                        let current_index = current_match
                            .filter(|m| m.page == idx)
                            .map(|m| m.index);
                        let highlight_rects = tile_highlight_rects(
                            idx,
                            &page_descriptors,
                            page_highlights.as_ref(),
                            current_index,
                            &image_state,
                            w.round() as u32,
                            h.round() as u32,
                        );

                        rsx! {
                            div {
                                key: "{idx.0}",
                                id: "{tile_id}",
                                class: if match_count.is_some() {
                                    "page-tile search-match"
                                } else {
                                    "page-tile"
                                },
                                role: "button",
                                tabindex: "{tab_index}",
                                "aria-label": "{tile_name}",
                                style: "position: absolute; \
                                        left: {x}px; top: {y}px; \
                                        width: {w}px; height: {h}px;",
                                onclick: move |_| {
                                    if let Some(cb) = &click_cb {
                                        cb.call(idx);
                                    }
                                },
                                onfocus: move |_| focus_cb.call(idx),
                                onkeydown: move |event: Event<KeyboardData>| {
                                    // Only the grid's own keys are consumed (the web view must not scroll
                                    // as well); anything else bubbles to the viewer's shortcuts.
                                    if let Some(key) = grid_key_of(&event.data()) {
                                        event.stop_propagation();
                                        event.prevent_default();
                                        key_cb.call((idx, key));
                                    }
                                },

                                div {
                                    class: "tile-image-area",
                                    style: "position: relative; width: {w}px; height: {h}px; overflow: hidden;",

                                    match &image_state {
                                        TileImageState::Ready { uri, .. } => rsx! {
                                            img {
                                                class: "tile-img",
                                                src: "{uri}",
                                                alt: "{page_alt}",
                                                style: "display: block; \
                                                        width: {w}px; height: {h}px; \
                                                        object-fit: contain;",
                                            }
                                            // RFC 011 highlight overlays
                                            for highlight in highlight_rects.iter().copied() {
                                                {
                                                    let (hx, hy, hw, hh) = (highlight.rect.x, highlight.rect.y, highlight.rect.width, highlight.rect.height);
                                                    rsx! {
                                                        div {
                                                            class: overlay_class(highlight.current),
                                                            style: "left:{hx}px; top:{hy}px; \
                                                                    width:{hw}px; height:{hh}px;",
                                                        }
                                                    }
                                                }
                                            }
                                        },
                                        TileImageState::Pending | TileImageState::Rendering(_) => rsx! {
                                            div {
                                                class: "tile-placeholder loading",
                                                style: "width: {w}px; height: {h}px;",
                                                span { class: "tile-loading-dot" }
                                            }
                                        },
                                        TileImageState::Failed(key) => rsx! {
                                            div {
                                                class: "tile-placeholder error",
                                                style: "width: {w}px; height: {h}px;",
                                                span { "⚠" }
                                                span { class: "muted",
                                                    {t(locale(), *key)}
                                                }
                                            }
                                        },
                                    }
                                }

                                // Match-count badge (RFC 010)
                                if let Some(count) = match_count {
                                    {
                                        let badge_label = format!(
                                            "{count} {}",
                                            plural(
                                                locale(),
                                                count,
                                                t(locale(), MessageKey::SearchMatchBadgeOne),
                                                t(locale(), MessageKey::SearchMatchBadgeSuffix),
                                            )
                                        );
                                        rsx! {
                                            div {
                                                class: "search-match-badge",
                                                "aria-label": "{badge_label}",
                                                "{count}"
                                            }
                                        }
                                    }
                                }

                                if show_page_numbers {
                                    div { class: "tile-label", "{display_num}" }
                                }
                            }
                        }
                    }
            }
        }
    }
}

/// The accessible name of a tile (RFC 042 § 5.2): "Page 12 of 100", with a search active and
/// matches on the page "Page 12 of 100, 3 matches". The words come from the catalog (en and ja).
fn tile_label(
    locale: Locale,
    page: PageIndex,
    page_total: usize,
    match_count: Option<usize>,
) -> String {
    let mut label = format!(
        "{} {} {} {page_total}",
        t(locale, MessageKey::PageImageAltPrefix),
        page.display_number(),
        t(locale, MessageKey::PageTileOf),
    );
    if let Some(count) = match_count {
        label.push_str(t(locale, MessageKey::PageTileSeparator));
        label.push_str(&format!(
            "{count} {}",
            plural(
                locale,
                count,
                t(locale, MessageKey::SearchMatchBadgeOne),
                t(locale, MessageKey::SearchMatchBadgeSuffix),
            )
        ));
    }
    label
}

/// The `tabindex` of a tile: `0` for the one tab stop, `-1` for the others (roving tabindex).
fn tab_index_of(page: PageIndex, tab_stop: Option<PageIndex>) -> &'static str {
    if tab_stop == Some(page) { "0" } else { "-1" }
}

fn tile_highlight_rects(
    page_index: PageIndex,
    page_descriptors: &[PageDescriptor],
    page_highlights: Option<&PageHighlightSet>,
    current_index: Option<usize>,
    image_state: &TileImageState,
    rendered_width_px: u32,
    rendered_height_px: u32,
) -> Vec<HighlightBox> {
    if !matches!(image_state, TileImageState::Ready { .. }) {
        return Vec::new();
    }
    let Some(highlights) = page_highlights else {
        return Vec::new();
    };
    let Some(descriptor) = page_descriptors
        .iter()
        .find(|page| page.page_index == page_index)
    else {
        return Vec::new();
    };

    highlight_boxes(
        descriptor,
        highlights,
        current_index,
        rendered_width_px,
        rendered_height_px,
    )
}

#[cfg(test)]
mod tests;
