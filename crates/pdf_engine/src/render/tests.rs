//! The PNG setting of `encode_png` (2.3.0 E2, part 2): lossless, and the same pixels as the setting it replaced.

use std::path::{Path, PathBuf};

use domain::render::{RenderFlags, RenderOutputFormat, RenderPageRequest, ScaleBucket};

use super::*;

/// The setting before 2.3.0: no `set_*` call besides colour and depth, the `png` crate's defaults. Kept here only as the
/// reference the new setting is compared with; the program no longer uses it.
fn old_setting_png(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(rgba).expect("image data");
    }
    out
}

/// (width, height, colour type, depth, pixels) of a PNG.
fn decode(bytes: &[u8]) -> (u32, u32, png::ColorType, png::BitDepth, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("a PNG the decoder accepts");
    let mut buf = vec![0u8; reader.output_buffer_size().expect("size")];
    let info = reader.next_frame(&mut buf).expect("one frame");
    buf.truncate(info.buffer_size());
    (
        info.width,
        info.height,
        info.color_type,
        info.bit_depth,
        buf,
    )
}

/// New bytes decode to exactly the encoded pixels, and to the same pixels as the old setting's bytes.
fn assert_same_pixels(label: &str, rgba: &[u8], w: u32, h: u32) {
    let new = encode_png(rgba, w, h).expect("encode");
    let old = old_setting_png(rgba, w, h);
    let (nw, nh, nc, nd, npx) = decode(&new);
    let (ow, oh, oc, od, opx) = decode(&old);
    assert_eq!(
        (nw, nh, nc, nd),
        (w, h, png::ColorType::Rgba, png::BitDepth::Eight),
        "{label}: header"
    );
    assert_eq!((ow, oh, oc, od), (nw, nh, nc, nd), "{label}: old header");
    assert!(
        npx == rgba,
        "{label}: decoded pixels differ from the encoded RGBA"
    );
    assert!(npx == opx, "{label}: new and old decode differently");
}

#[test]
fn the_new_setting_is_lossless_on_synthetic_images() {
    let (w, h) = (67u32, 41u32);
    let mut gradient = Vec::new();
    for y in 0..h {
        for x in 0..w {
            gradient.extend([
                (x * 255 / w) as u8,
                (y * 255 / h) as u8,
                ((x + y) * 255 / (w + h)) as u8,
                255,
            ]);
        }
    }
    assert_same_pixels("gradient", &gradient, w, h);
    assert_same_pixels("flat", &[200u8, 30, 90, 255].repeat((w * h) as usize), w, h);
    let mut seed = 0x1234_5678u32;
    let noise: Vec<u8> = (0..w * h * 4)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    assert_same_pixels("noise", &noise, w, h);
    let mut text = [255u8, 255, 255, 255].repeat((w * h) as usize);
    for y in (4..h - 4).step_by(6) {
        for x in 3..w - 3 {
            if (x / 3 + y) % 4 != 0 {
                let i = ((y * w + x) * 4) as usize;
                text[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    assert_same_pixels("text-like", &text, w, h);
    // half-transparent pixels: the alpha channel is carried as it is
    let alpha: Vec<u8> = (0..w * h)
        .flat_map(|i| [i as u8, 7, 9, (i * 3) as u8])
        .collect();
    assert_same_pixels("alpha", &alpha, w, h);
    assert_same_pixels("one pixel", &[1, 2, 3, 4], 1, 1);
    assert_same_pixels("one row", &(0..64u8).collect::<Vec<_>>(), 16, 1);
}

#[test]
fn a_wrong_buffer_length_is_an_encoding_error_not_a_panic() {
    assert!(matches!(
        encode_png(&[0u8; 7], 2, 2),
        Err(RenderError::EncodingFailed(_))
    ));
}

fn pdfium_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR") {
        return Some(PathBuf::from(dir));
    }
    let repo_default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/.pdfium");
    repo_default.is_dir().then_some(repo_default)
}

/// The PDFium folder, or `None` when the test is to be skipped (no PDFium here and `PTV_REQUIRE_PDFIUM` not set).
/// With the switch set a missing PDFium is a failure: libtest prints `ok` for a test that returns early, so CI (which
/// sets the switch in the step that runs after the fetch) could not otherwise tell a run from a skip.
fn pdfium_or_skip(found: Option<PathBuf>, required: bool) -> Option<PathBuf> {
    if found.is_none() {
        assert!(
            !required,
            "PTV_REQUIRE_PDFIUM is set but no PDFium was found (PDF_TILE_VIEWER_PDFIUM_DIR, or ci/.pdfium from ci/fetch-pdfium.sh)"
        );
        eprintln!(
            "SKIP: set PDF_TILE_VIEWER_PDFIUM_DIR (or run ci/fetch-pdfium.sh) to run this test; PTV_REQUIRE_PDFIUM=1 makes a missing PDFium a failure"
        );
    }
    found
}

#[test]
fn a_missing_pdfium_skips_only_when_it_is_not_required() {
    assert_eq!(pdfium_or_skip(None, false), None);
    assert_eq!(
        pdfium_or_skip(Some(PathBuf::from("/x")), true),
        Some(PathBuf::from("/x"))
    );
    assert_eq!(
        pdfium_or_skip(Some(PathBuf::from("/x")), false),
        Some(PathBuf::from("/x"))
    );
}

#[test]
#[should_panic(expected = "PTV_REQUIRE_PDFIUM is set but no PDFium was found")]
fn a_missing_pdfium_is_a_failure_when_it_is_required() {
    let _ = pdfium_or_skip(None, true);
}

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("fixtures folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "pdf"))
        .collect();
    v.sort();
    v
}

/// Every test PDF that opens, first page, at scales 0.2, 1.0 and 5.0 (the buckets 20, 100, 500): the PNG the program
/// makes decodes to exactly the RGBA PDFium produced, and to the same pixels as the old setting's PNG.
///
/// One test only binds PDFium in this test process (PDFium is initialised once per process).
#[test]
fn the_new_setting_keeps_every_pixel_of_every_test_page() {
    let Some(dir) = pdfium_or_skip(
        pdfium_dir(),
        std::env::var_os("PTV_REQUIRE_PDFIUM").is_some(),
    ) else {
        return;
    };
    let (pdfium, _) = crate::loader::bind_from_dir(&dir).expect("PDFium bind failed");
    let mut engine = PdfEngine::new(pdfium);
    let (mut opened, mut images) = (0usize, 0usize);
    for path in fixtures() {
        let Ok(session) = engine.open_document(&path) else {
            continue; // not-a-pdf, password-protected: nothing to render
        };
        opened += 1;
        for scale in [0.2f32, 1.0, 5.0] {
            let request = RenderPageRequest {
                document_id: session.id,
                generation: session.generation,
                page_index: domain::document::PageIndex(0),
                scale_bucket: ScaleBucket::from_scale(scale),
                flags: RenderFlags::default(),
                format: RenderOutputFormat::Png,
            };
            let Ok((rgba, w, h)) = render_rgba(&engine, &request) else {
                continue;
            };
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert_same_pixels(&format!("{name} at {scale}"), &rgba, w, h);
            // the page image the program hands out is the bytes `encode_png` makes (checked at the two small scales:
            // the large one only repeats the cost)
            if scale < 2.0 {
                let image = render_page(&engine, &request).expect("render_page");
                let RenderedImagePayload::Bytes(bytes) = image.payload;
                assert_eq!(
                    bytes,
                    encode_png(&rgba, w, h).unwrap(),
                    "{name} at {scale}: render_page bytes"
                );
            }
            images += 1;
        }
    }
    eprintln!("compared {images} images from {opened} test PDFs");
    // The test proves it ran: some fixtures opened, and every one of them gave its three images (a change of the
    // fixtures or a render that fails cannot turn this into a loop over nothing).
    assert!(opened >= 10, "the fixtures that open: {opened}");
    assert_eq!(
        images,
        3 * opened,
        "images compared must be 3 scales x the test PDFs that opened ({opened})"
    );
}
