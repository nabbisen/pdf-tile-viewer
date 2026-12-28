//! Utility helpers for the zoom overlay.

use domain::document::{DocumentGeneration, DocumentId, PageDescriptor, PageIndex};
use domain::layout::{RectPx, page_rect_to_image_rect};
use domain::navigation::{NavigationTarget, PageLinkSet};
use domain::render::ScaleBucket;
use domain::search::PageHighlightSet;

use crate::components::highlight::{HighlightBox, highlight_boxes};
use domain::text::{PageTextLayer, TextLayerSegment};

/// The scale the zoom view opens at (RFC 029 § 7.1, § 7.3): the scale remembered in this run if
/// there is one, else the settings value; either way within the view's own limits. A remembered
/// value that is not a number is ignored.
pub fn start_scale(settings_value: f32, remembered: Option<f32>) -> f32 {
    remembered
        .filter(|value| value.is_finite())
        .unwrap_or(settings_value)
        .clamp(super::ZOOM_SCALE_MIN, super::ZOOM_SCALE_MAX)
}

/// Extract PNG image dimensions from the IHDR chunk without full decode.
pub fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
    Some((w, h))
}

/// Whether the image shown for `prev_*` stays visible while `next_*` renders
/// (RFC 035 § 5.5): only when the **scale** changes on the **same page**. An image of another
/// page must never be shown under a new page number, and an image of the same bucket needs
/// no replacement.
pub fn keep_previous(
    prev_page: PageIndex,
    prev_bucket: ScaleBucket,
    next_page: PageIndex,
    next_bucket: ScaleBucket,
) -> bool {
    prev_page == next_page && prev_bucket != next_bucket
}

/// Compute RFC 011 highlight overlay boxes for the zoom view (the boxes of the current match, RFC 050,
/// carry the flag: `current_index` is the index on this page of the current match, if it is here).
///
/// Returns image-space boxes ready to position as overlay `<div>`s.
pub fn zoom_highlight_rects(
    page_index: domain::document::PageIndex,
    page_descriptors: &[PageDescriptor],
    search_highlights: &[PageHighlightSet],
    current_index: Option<usize>,
    rendered_width_px: u32,
    rendered_height_px: u32,
) -> Vec<HighlightBox> {
    let Some(page_highlights) = search_highlights
        .iter()
        .find(|p| p.page_index == page_index)
    else {
        return Vec::new();
    };
    let Some(desc) = page_descriptors.iter().find(|d| d.page_index == page_index) else {
        return Vec::new();
    };
    highlight_boxes(
        desc,
        page_highlights,
        current_index,
        rendered_width_px,
        rendered_height_px,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct ZoomTextSegmentRect {
    pub segment: TextLayerSegment,
    pub rect: RectPx,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ZoomPageLinkRect {
    pub link: domain::navigation::PageLink,
    pub rect: RectPx,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ZoomLinkActivation {
    Internal(PageIndex),
    ExternalUri(String),
}

/// Compute selectable text segment rects for the zoom view using the same
/// page-space transform as search highlights.
pub fn zoom_text_segment_rects(
    page_index: domain::document::PageIndex,
    page_descriptors: &[PageDescriptor],
    text_layer: &PageTextLayer,
    rendered_width_px: u32,
    rendered_height_px: u32,
) -> Vec<ZoomTextSegmentRect> {
    if text_layer.page_index != page_index {
        return Vec::new();
    }
    let Some(desc) = page_descriptors.iter().find(|d| d.page_index == page_index) else {
        return Vec::new();
    };

    text_layer
        .segments
        .iter()
        .filter(|segment| segment.rect.width > 0.0 && segment.rect.height > 0.0)
        .map(|segment| ZoomTextSegmentRect {
            segment: segment.clone(),
            rect: page_rect_to_image_rect(
                desc,
                segment.rect,
                rendered_width_px,
                rendered_height_px,
            ),
        })
        .collect()
}

/// Compute PDF link hit-test rects for the zoom view using the same page-space
/// transform as search highlights and selectable text.
pub fn zoom_page_link_rects(
    page_index: domain::document::PageIndex,
    page_descriptors: &[PageDescriptor],
    page_links: &PageLinkSet,
    rendered_width_px: u32,
    rendered_height_px: u32,
) -> Vec<ZoomPageLinkRect> {
    if page_links.page_index != page_index {
        return Vec::new();
    }
    let Some(desc) = page_descriptors.iter().find(|d| d.page_index == page_index) else {
        return Vec::new();
    };

    page_links
        .links
        .iter()
        .filter(|link| link.rect.width > 0.0 && link.rect.height > 0.0)
        .map(|link| ZoomPageLinkRect {
            link: link.clone(),
            rect: page_rect_to_image_rect(desc, link.rect, rendered_width_px, rendered_height_px),
        })
        .collect()
}

pub fn zoom_image_result_is_current(
    current_request_id: u64,
    request_id: u64,
    active_page: Option<PageIndex>,
    requested_page: PageIndex,
    active_scale: f32,
    requested_scale_bucket: ScaleBucket,
) -> bool {
    current_request_id == request_id
        && active_page == Some(requested_page)
        && ScaleBucket::from_scale(active_scale) == requested_scale_bucket
}

pub fn zoom_text_layer_matches_overlay(
    layer: &PageTextLayer,
    document_id: DocumentId,
    generation: DocumentGeneration,
    page_index: PageIndex,
) -> bool {
    layer.document_id == document_id
        && layer.generation == generation
        && layer.page_index == page_index
}

pub fn zoom_page_links_match_overlay(
    links: &PageLinkSet,
    document_id: DocumentId,
    generation: DocumentGeneration,
    page_index: PageIndex,
) -> bool {
    links.document_id == document_id
        && links.generation == generation
        && links.page_index == page_index
}

pub fn link_activation_at(
    link_rects: &[ZoomPageLinkRect],
    x: f64,
    y: f64,
    page_count: usize,
) -> Option<ZoomLinkActivation> {
    link_rects.iter().find_map(|positioned| {
        if !rect_contains_point(positioned.rect, x as f32, y as f32) {
            return None;
        }
        match &positioned.link.target {
            NavigationTarget::InternalDestination(destination) => (destination.page_index.0
                < page_count)
                .then_some(ZoomLinkActivation::Internal(destination.page_index)),
            NavigationTarget::ExternalUri(uri) => {
                Some(ZoomLinkActivation::ExternalUri(uri.raw_uri.clone()))
            }
            NavigationTarget::Disabled(_) => None,
        }
    })
}

pub fn client_point_relative_to_rect(
    client_point: (f64, f64),
    rect_origin: (f64, f64),
) -> (f64, f64) {
    (
        client_point.0 - rect_origin.0,
        client_point.1 - rect_origin.1,
    )
}

pub fn movement_exceeds_click_threshold(
    start: (f64, f64),
    end: (f64, f64),
    threshold_px: f64,
) -> bool {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    (dx * dx + dy * dy) > threshold_px * threshold_px
}

fn rect_contains_point(rect: RectPx, x: f32, y: f32) -> bool {
    x >= rect.x && y >= rect.y && x <= rect.x + rect.width && y <= rect.y + rect.height
}

#[cfg(test)]
mod tests;
