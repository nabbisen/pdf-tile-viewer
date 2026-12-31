//! Page rendering (RFC 005).
//!
//! Renders one page to RGBA via PDFium, then encodes PNG with the `png`
//! crate. Output is `RenderedPageImage` carrying document id + generation
//! so stale results can be discarded by the caller.

use domain::render::{
    RenderError, RenderOutputFormat, RenderPageRequest, RenderedImagePayload, RenderedPageImage,
};
use pdfium_render::prelude::*;

use crate::engine::PdfEngine;

/// Hard cap on the longer rendered edge, bounding memory for very large
/// pages (RFC 016 §10).
const MAX_PIXEL_EDGE: i32 = 8192;

pub fn render_page(
    engine: &PdfEngine,
    request: &RenderPageRequest,
) -> Result<RenderedPageImage, RenderError> {
    let (rgba, width, height) = render_rgba(engine, request)?;

    let payload = match request.format {
        RenderOutputFormat::Png => RenderedImagePayload::Bytes(encode_png(&rgba, width, height)?),
    };

    Ok(RenderedPageImage {
        document_id: request.document_id,
        generation: request.generation,
        page_index: request.page_index,
        pixel_width: width,
        pixel_height: height,
        scale_bucket: request.scale_bucket,
        payload,
    })
}

/// The page as raw RGBA (`width * height * 4` bytes), before any encoding.
pub(crate) fn render_rgba(
    engine: &PdfEngine,
    request: &RenderPageRequest,
) -> Result<(Vec<u8>, u32, u32), RenderError> {
    let session = engine
        .session(request.document_id)
        .ok_or(RenderError::DocumentNotOpen)?;
    if session.generation != request.generation {
        return Err(RenderError::DocumentNotOpen);
    }
    let descriptor = session
        .pages
        .get(request.page_index.0)
        .copied()
        .ok_or(RenderError::PageIndexOutOfRange)?;

    let document = engine
        .native(request.document_id)
        .ok_or(RenderError::DocumentNotOpen)?;
    let page = document
        .pages()
        .get(request.page_index.0 as i32)
        .map_err(|e| RenderError::RenderFailed(e.to_string()))?;

    let scale = request.scale_bucket.as_scale();
    let target_w =
        ((descriptor.display_width_points * scale).round() as i32).clamp(1, MAX_PIXEL_EDGE);
    let target_h =
        ((descriptor.display_height_points * scale).round() as i32).clamp(1, MAX_PIXEL_EDGE);

    let config = PdfRenderConfig::new()
        .set_target_width(target_w)
        .set_maximum_height(MAX_PIXEL_EDGE);
    let _ = target_h; // height follows aspect ratio; kept for clarity

    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| RenderError::RenderFailed(e.to_string()))?;
    let width = bitmap.width() as u32;
    let height = bitmap.height() as u32;
    let rgba = bitmap.as_rgba_bytes();
    Ok((rgba, width, height))
}

/// Encodes RGBA (8 bit) as PNG, lossless.
///
/// Setting: deflate compression level 2 with the adaptive filter. Chosen in 2.3.0 from a measurement of every
/// compression and filter the `png` 0.18 crate offers, on the six public documents of S5 at scales 0.2, 1.0 and 5.0
/// (harness `examples/png_settings.rs`, candidate "b: L2 + Adaptive"; report `e2-png-measure`): at scale 5.0 the
/// mean encode time is about half of the crate's default (level 6) for files about 4 % larger. File size matters
/// beyond transfer because ready tiles are kept as `data:` URLs in the web view, so a faster but much larger setting
/// was not taken. Public so the harness example can check that it and the program use the same setting.
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_deflate_compression(png::DeflateCompression::Level(2));
        encoder.set_filter(png::Filter::Adaptive);
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderError::EncodingFailed(e.to_string()))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| RenderError::EncodingFailed(e.to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
