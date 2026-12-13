//! Engine smoke tests: JPEG images (DCTDecode) inside a PDF.
//!
//! WHY: the 2.1.1 PDFium update fixed a flaw in the library's JPEG decoder (CVE-2026-121113), and none of the earlier fixtures contained
//! a JPEG, so the engine tests could not tell us anything about it. These tests make the decoder run: a baseline RGB, a progressive RGB,
//! a CMYK and a damaged (truncated) JPEG, each in a one-page PDF built by `fixtures/generate_fixtures.py`.
//!
//! WHAT THEY DO NOT PROVE: nothing here asserts anything about the vulnerability. The tests show that the decoder path runs, that the
//! page opens and renders at the expected size, that the picture is present, and that the app survives a damaged file; they do not show
//! that a flaw is fixed.
//!
//! EXPECTED VALUES were derived by rendering the fixtures with two PDFium builds (page 1, scale 1.0, PNG, decoded with the `png` crate),
//! on 2026-12-14: the OLD library `chromium/7920` (the one of 2.0.x and of 2.1.0) and the CURRENT `chromium/8206` (2.1.1). Both gave the
//! SAME numbers (width x height in pixels, number of distinct RGBA values in the PNG):
//!
//! | fixture | size | distinct | note |
//! |---|---|---|---|
//! | `jpeg-rgb.pdf` | 200 x 150 | 1201 | the page is 200 x 150 pt at scale 1.0; 1200 = the 40 x 30 source pixels, all different (a gradient), + 1 = the white page |
//! | `jpeg-progressive.pdf` | 200 x 150 | 1201 | same picture, progressive coding |
//! | `jpeg-cmyk.pdf` | 200 x 150 | 1201 | same picture, CMYK coding |
//! | `jpeg-truncated.pdf` | 200 x 150 | 1 | cut off at 60%: the page renders WITHOUT error but uniform (the damaged image is not drawn at all) |
//!
//! The picture checks use a lower bound (`MIN_DISTINCT`, half of the source pixels) so that a different scaling filter in a later PDFium
//! does not break them; a missing picture gives 1. The size is exact. For the truncated file only "opens, renders, no hang, right size" is
//! asserted: the colours of the damaged part are not.

use super::*;
use domain::document::PageIndex;
use domain::render::{
    RenderFlags, RenderOutputFormat, RenderPageRequest, RenderedImagePayload, ScaleBucket,
};
use std::collections::HashSet;
use std::io::Cursor;
use std::sync::mpsc;
use std::time::Duration;

/// A damaged or hostile file must not hang the engine: every test in this module gives up after this long.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// Page size of every JPEG fixture: 200 x 150 pt, drawn at scale 1.0 (one pixel per point).
const PAGE_WIDTH_PX: u32 = 200;
const PAGE_HEIGHT_PX: u32 = 150;

/// A rendered picture must show at least this many distinct colours (see the table: 1201 derived; a missing picture gives 1).
const MIN_DISTINCT: usize = 600;

struct Picture {
    width: u32,
    height: u32,
    /// Number of distinct RGBA values: 1 would mean a uniform page, i.e. no picture.
    distinct: usize,
}

/// Opens `name`, renders page 1 as PNG, decodes the PNG. Runs on its own thread so that a hang fails the test instead of the run.
fn open_and_render(engine: &LockedEngine, name: &str) -> Picture {
    let handle = engine.handle;
    let path = fixture(name);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| -> Result<Picture, String> {
            let session = block_on(handle.open_document(path))
                .map_err(|e| format!("engine gone: {e:?}"))?
                .map_err(|e| format!("open failed: {e:?}"))?;
            if session.pages.len() != 1 {
                return Err(format!("expected 1 page, got {}", session.pages.len()));
            }
            let request = RenderPageRequest {
                document_id: session.id,
                generation: session.generation,
                page_index: PageIndex(0),
                scale_bucket: ScaleBucket::from_scale(1.0),
                flags: RenderFlags::default(),
                format: RenderOutputFormat::Png,
            };
            let image = block_on(handle.render_page(request))
                .map_err(|e| format!("engine gone: {e:?}"))?
                .map_err(|e| format!("render failed: {e:?}"))?;
            let RenderedImagePayload::Bytes(png_bytes) = &image.payload;
            let mut reader = png::Decoder::new(Cursor::new(png_bytes.as_slice()))
                .read_info()
                .map_err(|e| format!("PNG header: {e}"))?;
            let mut pixels = vec![0u8; reader.output_buffer_size().ok_or("PNG too large")?];
            let frame = reader
                .next_frame(&mut pixels)
                .map_err(|e| format!("PNG data: {e}"))?;
            if frame.color_type != png::ColorType::Rgba || frame.bit_depth != png::BitDepth::Eight {
                return Err(format!("unexpected PNG format {:?}", frame.color_type));
            }
            let distinct: HashSet<&[u8; 4]> = pixels[..frame.buffer_size()]
                .as_chunks::<4>()
                .0
                .iter()
                .collect();
            let _ = block_on(handle.close_document(session.id));
            Ok(Picture {
                width: frame.width,
                height: frame.height,
                distinct: distinct.len(),
            })
        })();
        let _ = tx.send(result);
    });
    match rx.recv_timeout(TIME_LIMIT) {
        Ok(Ok(picture)) => picture,
        Ok(Err(why)) => panic!("{name}: {why}"),
        Err(_) => panic!("{name}: no result within {TIME_LIMIT:?} (the engine hangs on this file)"),
    }
}

fn assert_page_size(name: &str, p: &Picture) {
    assert_eq!(
        (p.width, p.height),
        (PAGE_WIDTH_PX, PAGE_HEIGHT_PX),
        "{name}: rendered size in pixels"
    );
}

fn assert_picture(name: &str, p: &Picture) {
    assert!(
        p.distinct >= MIN_DISTINCT,
        "{name}: {} distinct colours, expected at least {MIN_DISTINCT} (1 = uniform page: the picture is missing)",
        p.distinct
    );
}

#[test]
fn jpeg_rgb_opens_and_renders_the_picture() {
    let engine = require_engine!();
    let p = open_and_render(&engine, "jpeg-rgb.pdf");
    assert_page_size("jpeg-rgb.pdf", &p);
    assert_picture("jpeg-rgb.pdf", &p);
}

#[test]
fn jpeg_progressive_opens_and_renders_the_picture() {
    let engine = require_engine!();
    let p = open_and_render(&engine, "jpeg-progressive.pdf");
    assert_page_size("jpeg-progressive.pdf", &p);
    assert_picture("jpeg-progressive.pdf", &p);
}

#[test]
fn jpeg_cmyk_opens_and_renders_the_picture() {
    let engine = require_engine!();
    let p = open_and_render(&engine, "jpeg-cmyk.pdf");
    assert_page_size("jpeg-cmyk.pdf", &p);
    assert_picture("jpeg-cmyk.pdf", &p);
}

#[test]
fn jpeg_truncated_opens_and_renders_without_error_and_without_hanging() {
    let engine = require_engine!();
    let p = open_and_render(&engine, "jpeg-truncated.pdf");
    assert_page_size("jpeg-truncated.pdf", &p);
}
