#!/usr/bin/env python3
"""Generate deterministic PDF test fixtures (RFC 015 §6).

Hand-built PDF 1.4 files with correct xref tables — no third-party PDF
library, so fixtures are reproducible and reviewable byte-for-byte.

Fixtures:
  single-page-basic.pdf   1 page, US Letter (612x792 pt), text "Hello tile viewer".
  multi-page-search.pdf   3 pages; the word "tile" appears on pages 1 and 3
                          (display numbering), page 2 contains unrelated text.
  navigation-links-outline.pdf
                          3 pages with outline entries, internal links, URI
                          links, and blocked action examples for RFC 026.
  not-a-pdf.pdf           wrong magic bytes, for intake-rejection tests.
  rotate-0.pdf, rotate-90.pdf, rotate-180.pdf, rotate-270.pdf
                          RFC 034 geometry fixtures: one 612x792 page each,
                          identical content, /Rotate 0/90/180/270. Text
                          "Hello tile viewer" (Helvetica 24) with its baseline
                          origin at user space (72, 700); one internal link
                          annotation /Rect [72 650 240 680] whose destination
                          is the same page, /XYZ 100 500 0.
  crop-offset.pdf         RFC 034: MediaBox [0 0 612 792], CropBox
                          [50 100 562 692] (non-zero crop origin, displayed
                          512x592). Text origin at user space (72, 600); link
                          /Rect [72 400 240 440], destination /XYZ 100 500 0.
  mixed-rotation.pdf      RFC 034: four 612x792 pages with /Rotate 0, 90,
                          180, 270 (display 612x792, 792x612, 612x792,
                          792x612). Same text and link as rotate-*.pdf; the
                          link on page N points to page (N+1) mod 4,
                          /XYZ 100 500 0.

  user-unit.pdf           RFC 034 final sync: one 612x792 page with /UserUnit 2 (each user-space
                          unit is 2/72 inch), same text and link as rotate-0.pdf. PDFium's
                          reported size and geometry for this page are recorded in the smoke
                          test `user_unit_page_opens_renders_and_never_misplaces_overlays`.

  jpeg-rgb.pdf, jpeg-progressive.pdf, jpeg-cmyk.pdf, jpeg-truncated.pdf
                          2.2.0 enablers: one 200x150 pt page each with one
                          40x30 pixel JPEG image (DCTDecode) drawn at 160x120 pt,
                          so the engine tests reach PDFium's JPEG decoder (the
                          2.1.1 update fixed a decoder flaw and no earlier
                          fixture contained a JPEG). Baseline RGB, progressive
                          RGB, CMYK (Adobe marker, inverted /Decode as PIL
                          writes it), and the baseline RGB image cut off at 60%
                          of its bytes (a damaged file). The JPEG data are the
                          literals below, made once with PIL (see there).

  search-options-latin.pdf, search-options-japanese.pdf
                          Issue #63 (search options "match case" and "whole word"):
                          one text page per case, Helvetica for the Latin file, a
                          NON-embedded CID font (HeiseiMin-W3, Adobe-Japan1,
                          UniJIS-UCS2-H) for the Japanese file, whose text PDFium
                          extracts without any font installed (the char codes are
                          Unicode). The pages are listed in the test
                          `crates/pdf_engine/tests/smoke/search_options.rs`.

Expected display-space geometry (RFC 034 section 5.3: origin top-left, y down,
points; user-space point (ux, uy) in page box (x0 y0 x1 y1)):
  r0   (ux-x0, y1-uy)    r90  (uy-y0, ux-x0)
  r180 (x1-ux, uy-y0)    r270 (y1-uy, x1-ux)
Link rect [72 650 240 680] on the 612x792 page -> display (x, y, w, h):
  rotate-0   (72, 112, 168, 30)     rotate-90  (650, 72, 30, 168)
  rotate-180 (372, 650, 168, 30)    rotate-270 (112, 372, 30, 168)
Destination (100, 500) -> display point:
  rotate-0 (100, 292)  rotate-90 (500, 100)  rotate-180 (512, 500)
  rotate-270 (292, 512)
crop-offset (r0, box 50 100 562 692): link [72 400 240 440] -> (22, 252, 168, 40);
  destination (100, 500) -> (50, 192); displayed page 512x592.
The text rectangle is whatever PDFium reports for the glyphs in user space (the
same for every rotation); the smoke tests convert it by hand with the formulas
above and compare within 0.5 pt.

Carve-out:
  password-protected.pdf  generated from single-page-basic.pdf with qpdf 12.3.2
                          for RFC 024 encrypted-PDF smoke coverage. Public
                          user password: pdf-tile-viewer-test. Public owner
                          password: pdf-tile-viewer-owner-test.
                          Uses 128-bit AES because qpdf 12.3.2 256-bit
                          encrypted output is not byte-stable across runs.
                          Regenerate after running this script with:
                          qpdf --static-id --static-aes-iv \
                            --encrypt pdf-tile-viewer-test \
                            pdf-tile-viewer-owner-test 128 --use-aes=y -- \
                            crates/pdf_engine/tests/fixtures/single-page-basic.pdf \
                            crates/pdf_engine/tests/fixtures/password-protected.pdf

Run from the repository root:
  python3 crates/pdf_engine/tests/fixtures/generate_fixtures.py
"""

from pathlib import Path

OUT_DIR = Path(__file__).resolve().parent


def build_pdf(pages: list[str]) -> bytes:
    """Assemble a minimal PDF: catalog, page tree, one content stream and
    one shared Helvetica font per document. Returns the full file bytes."""
    objects: list[bytes] = []  # 1-indexed object bodies, without "N 0 obj"

    page_count = len(pages)
    # Object layout:
    #   1 Catalog, 2 Pages, 3 Font,
    #   4..3+n Page objects, 4+n..3+2n content streams.
    first_page_obj = 4
    first_content_obj = first_page_obj + page_count

    kids = " ".join(f"{first_page_obj + i} 0 R" for i in range(page_count))
    objects.append(b"<< /Type /Catalog /Pages 2 0 R >>")
    objects.append(
        f"<< /Type /Pages /Kids [{kids}] /Count {page_count} >>".encode()
    )
    objects.append(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
    )

    for i in range(page_count):
        objects.append(
            (
                f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
                f"/Resources << /Font << /F1 3 0 R >> >> "
                f"/Contents {first_content_obj + i} 0 R >>"
            ).encode()
        )

    for text in pages:
        stream = f"BT /F1 24 Tf 72 700 Td ({text}) Tj ET".encode()
        objects.append(
            b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream)
        )

    out = bytearray()
    out += b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n"
    offsets = [0]  # object 0 is the free head
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"

    xref_pos = len(out)
    count = len(objects) + 1
    out += f"xref\n0 {count}\n".encode()
    out += b"0000000000 65535 f\n"
    for off in offsets[1:]:
        out += f"{off:010d} 00000 n\n".encode()
    out += (
        f"trailer\n<< /Size {count} /Root 1 0 R >>\n"
        f"startxref\n{xref_pos}\n%%EOF\n"
    ).encode()
    return bytes(out)


def pdf_string(value: str) -> str:
    return (
        value
        .replace("\\", "\\\\")
        .replace("(", "\\(")
        .replace(")", "\\)")
    )


def assemble_objects(objects: list[bytes]) -> bytes:
    out = bytearray()
    out += b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n"
    offsets = [0]
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"

    xref_pos = len(out)
    count = len(objects) + 1
    out += f"xref\n0 {count}\n".encode()
    out += b"0000000000 65535 f\n"
    for off in offsets[1:]:
        out += f"{off:010d} 00000 n\n".encode()
    out += (
        f"trailer\n<< /Size {count} /Root 1 0 R >>\n"
        f"startxref\n{xref_pos}\n%%EOF\n"
    ).encode()
    return bytes(out)


def content_stream(text: str) -> bytes:
    stream = f"BT /F1 24 Tf 72 700 Td ({pdf_string(text)}) Tj ET".encode()
    return b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream)


def content_stream_lines(lines: list[tuple[int, int, int, str]]) -> bytes:
    stream = "\n".join(
        f"BT /F1 {size} Tf {x} {y} Td ({pdf_string(text)}) Tj ET"
        for size, x, y, text in lines
    ).encode()
    return b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream)


def build_navigation_pdf() -> bytes:
    """Assemble a deterministic PDF with RFC 026 navigation metadata."""
    objects: list[bytes] = [
        # 1 Catalog, 2 Pages, 3 Font.
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 10 0 R /PageMode /UseOutlines >>",
        b"<< /Type /Pages /Kids [4 0 R 5 0 R 6 0 R] /Count 3 >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        # 4..6 Page objects.
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 3 0 R >> >> "
            b"/Annots [14 0 R 16 0 R] /Contents 7 0 R >>"
        ),
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 3 0 R >> >> "
            b"/Annots [17 0 R 18 0 R 19 0 R] /Contents 8 0 R >>"
        ),
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 3 0 R >> >> "
            b"/Annots [15 0 R 20 0 R 21 0 R 22 0 R] /Contents 9 0 R >>"
        ),
        # 7..9 Content streams.
        content_stream_lines(
            [
                (24, 72, 700, "Navigation page one"),
                (14, 72, 660, "Internal link to page 3"),
                (14, 72, 610, "External https link"),
            ]
        ),
        content_stream_lines(
            [
                (24, 72, 700, "Navigation page two"),
                (14, 72, 660, "Blocked file URI"),
                (14, 72, 610, "Relative URI"),
                (14, 72, 560, "Blocked launch action"),
            ]
        ),
        content_stream_lines(
            [
                (24, 72, 700, "Navigation page three"),
                (14, 72, 660, "Internal link to page 1"),
                (14, 72, 610, "Blocked remote document"),
                (14, 72, 560, "Blocked embedded document"),
                (14, 72, 510, "Blocked JavaScript action"),
            ]
        ),
        # 10..13 and 23 Outline tree.
        b"<< /Type /Outlines /First 11 0 R /Last 23 0 R /Count 4 >>",
        (
            b"<< /Title (Chapter 1) /Parent 10 0 R /Next 13 0 R "
            b"/First 12 0 R /Last 12 0 R /Count 1 "
            b"/Dest [4 0 R /XYZ 0 792 0] >>"
        ),
        b"<< /Title () /Parent 11 0 R /Dest [5 0 R /XYZ 0 792 0] >>",
        (
            b"<< /Title (Chapter 2) /Parent 10 0 R /Prev 11 0 R /Next 23 0 R "
            b"/Dest [6 0 R /XYZ 0 792 0] >>"
        ),
        # 14..22 Link annotations.
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 650 240 680] "
            b"/Border [0 0 0] /Dest [6 0 R /XYZ 0 792 0] >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 650 240 680] "
            b"/Border [0 0 0] /Dest [4 0 R /XYZ 0 792 0] >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 600 320 630] "
            b"/Border [0 0 0] "
            b"/A << /S /URI /URI (https://example.com/pdf-tile-viewer) >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 650 320 680] "
            b"/Border [0 0 0] "
            b"/A << /S /URI /URI (file:///tmp/pdf-tile-viewer-blocked) >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 600 320 630] "
            b"/Border [0 0 0] "
            b"/A << /S /URI /URI (relative/path) >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 550 320 580] "
            b"/Border [0 0 0] "
            b"/A << /S /Launch /F (blocked.exe) >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 600 320 630] "
            b"/Border [0 0 0] "
            b"/A << /S /GoToR /F (remote.pdf) /D [0 /Fit] >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 550 320 580] "
            b"/Border [0 0 0] "
            b"/A << /S /GoToE /T << /R /C /N (embedded.pdf) >> "
            b"/D [0 /Fit] >> >>"
        ),
        (
            b"<< /Type /Annot /Subtype /Link /Rect [72 500 320 530] "
            b"/Border [0 0 0] "
            b"/A << /S /JavaScript /JS (app.alert\\(1\\)) >> >>"
        ),
        (
            b"<< /Title (Empty URI) /Parent 10 0 R /Prev 13 0 R "
            b"/A << /S /URI /URI () >> >>"
        ),
    ]
    return assemble_objects(objects)


def build_geometry_pdf(pages: list[dict]) -> bytes:
    """Assemble RFC 034 geometry fixtures. Each page dict has: rotate (int),
    crop (optional [x0, y0, x1, y1]), text_xy (x, y), link_rect (4 numbers),
    dest (target page index, x, y). Objects: 1 Catalog, 2 Pages, 3 Font,
    4..3+n Pages, 4+n..3+2n contents, 4+2n..3+3n link annotations."""
    n = len(pages)
    first_page, first_content, first_annot = 4, 4 + n, 4 + 2 * n
    kids = " ".join(f"{first_page + i} 0 R" for i in range(n))
    objects: list[bytes] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Kids [{kids}] /Count {n} >>".encode(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for i, page in enumerate(pages):
        crop = ""
        if page.get("crop"):
            crop = "/CropBox [%s] " % " ".join(str(v) for v in page["crop"])
        unit = f"/UserUnit {page['user_unit']} " if page.get("user_unit") else ""
        objects.append(
            (
                f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] {crop}{unit}"
                f"/Rotate {page['rotate']} "
                f"/Resources << /Font << /F1 3 0 R >> >> "
                f"/Annots [{first_annot + i} 0 R] "
                f"/Contents {first_content + i} 0 R >>"
            ).encode()
        )
    for page in pages:
        x, y = page["text_xy"]
        stream = f"BT /F1 24 Tf {x} {y} Td (Hello tile viewer) Tj ET".encode()
        objects.append(
            b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream)
        )
    for page in pages:
        target, dx, dy = page["dest"]
        rect = " ".join(str(v) for v in page["link_rect"])
        objects.append(
            (
                f"<< /Type /Annot /Subtype /Link /Rect [{rect}] /Border [0 0 0] "
                f"/Dest [{first_page + target} 0 R /XYZ {dx} {dy} 0] >>"
            ).encode()
        )
    return assemble_objects(objects)


def standard_page(rotate: int, target: int = 0) -> dict:
    return {
        "rotate": rotate,
        "text_xy": (72, 700),
        "link_rect": [72, 650, 240, 680],
        "dest": (target, 100, 500),
    }


# ---- JPEG fixtures (2.2.0 enablers 1, Part C) --------------------------------------------------------------------
# The three JPEG streams below are SYNTHETIC: a 40x30 pixel gradient (red rises left to right, green rises top to bottom, blue falls left
# to right), no photograph, no third-party material. They were made ONCE, on 2026-12-14 on the maintainer's machine, with Pillow 13.0.0
# (libjpeg-turbo 3.2.0, Python 3), by this program run in an empty folder; the hexadecimal text is the file's bytes:
#
#     import io
#     from PIL import Image
#     W, H = 40, 30
#     im = Image.new("RGB", (W, H))
#     im.putdata([(x * 255 // (W - 1), y * 255 // (H - 1), 255 - x * 255 // (W - 1)) for y in range(H) for x in range(W)])
#     def jpeg(img, **kw):
#         b = io.BytesIO(); img.save(b, "JPEG", quality=75, **kw); return b.getvalue()
#     rgb         = jpeg(im, optimize=True)                      # 424 bytes
#     progressive = jpeg(im, progressive=True, optimize=True)    # 657 bytes
#     cmyk        = jpeg(im.convert("CMYK"), optimize=True)      # 353 bytes  (PIL writes Adobe CMYK inverted: hence /Decode [1 0 ...] below)
#
# This script does NOT need Pillow: the bytes are the literals. The truncated file is computed here from the RGB bytes.
JPEG_RGB = bytes.fromhex(
    "ffd8ffe000104a46494600010100000100010000ffdb00430008060607060508"
    "0707070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720"
    "222c231c1c2837292c30313434341f27393d38323c2e333432ffdb0043010909"
    "090c0b0c180d0d1832211c213232323232323232323232323232323232323232"
    "323232323232323232323232323232323232323232323232323232323232ffc0"
    "001108001e002803012200021101031101ffc400190000030101010000000000"
    "000000000000000405060207ffc4001a10000202030000000000000000000000"
    "0000030561020462ffc400170101010101000000000000000000000000060705"
    "08ffc4001c1100020202030000000000000000000000000401210531031222ff"
    "da000c03010002110311003f00f325c7d0d2e3e8beb8fa1a5c7d141c939b3350"
    "7f5667d71f434b8fa340b8fa195c7d00724e6c6c83fab202e3e80d4ae3e8012c"
    "39ec5fc0ff008d9dae3f9195c7f25e5e9e3434bd3c68a5e49b9b399d07a6882b"
    "8fe46971fc9757a78d0d2f4b1a00e49b9b1b20f4d10571fc81a85e9e3400961b"
    "9ee2ee07a7a1ffd9"
)
JPEG_PROGRESSIVE = bytes.fromhex(
    "ffd8ffe000104a46494600010100000100010000ffdb00430008060607060508"
    "0707070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720"
    "222c231c1c2837292c30313434341f27393d38323c2e333432ffdb0043010909"
    "090c0b0c180d0d1832211c213232323232323232323232323232323232323232"
    "323232323232323232323232323232323232323232323232323232323232ffc2"
    "001108001e002803012200021101031101ffc400190000030101010000000000"
    "000000000000030405000206ffc4001701010101010000000000000000000000"
    "0005060407ffda000c03010002100310000001f305a05a0cd3cb40803686a984"
    "5fa23e5a6e66815f280da1aa6117ffc400171000030100000000000000000000"
    "00000000010302ffda00080101000105025314c5314c5314c5314c5314c5314c"
    "5314c531605816058160ffc40017110101010100000000000000000000000003"
    "000221ffda0008010301013f010781ec3f20781ec3f2ffc40017110101010100"
    "000000000000000000000003000421ffda0008010201013f01d2d69691bb695b"
    "4ac8bdbfffc40014100100000000000000000000000000000040ffda00080101"
    "00063f0227ffc40017100101010100000000000000000000000000016130ffda"
    "0008010100013f21e40000183060c1820820820fffda000c0301000200030000"
    "0010c863ddc41fffc40018110003010100000000000000000000000000012131"
    "51ffda0008010301013f10ce99d3bc741d071fffc40018110003010100000000"
    "00000000000000000001213110ffda0008010201013f10d0d385b46d1a7fffc4"
    "00161001010100000000000000000000000000610020ffda0008010100013f10"
    "08208208208208340000102042817fffd9"
)
JPEG_CMYK = bytes.fromhex(
    "ffd8ffee000e41646f626500640000000000ffdb004300080606070605080707"
    "070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720222c"
    "231c1c2837292c30313434341f27393d38323c2e333432ffc0001408001e0028"
    "044311004d11005911004b1100ffc40017000101010100000000000000000000"
    "000000060708ffc4001b10010003010101010000000000000000000005154262"
    "410361ffda000e0443004d0059004b00003f00c562f2c769396d329a6feb58bf"
    "0a4e51529e8b48bc949ca2e5342d22f252728b94d0b58bc949ca2a53438b62f2"
    "d1e9397694a685ac5f852728a94f45a45e4a4e51729a169179293945ca685ac5"
    "e4a4e51529a1c5b17968d49c3b4a5342d62fc2938454a7a2d22f252708b94d0b"
    "48bc949c22e5342d62f252708a94d0e2d8bcb43aaf9fe3b4a5342d62fc2abe7f"
    "88a94f45a45e4aaf9fe22e5342d22f2557cff11729a16b1792abe7f88a94d0ff"
    "d9"
)


def build_jpeg_pdf(data: bytes, colorspace: str, decode: str = "") -> bytes:
    """One page (200x150 pt) that draws one 40x30 pixel DCTDecode image at 160x120 pt, 20 pt from the left and 15 pt from the bottom.
    Objects: 1 Catalog, 2 Pages, 3 Page, 4 content stream, 5 image."""
    content = b"q 160 0 0 120 20 15 cm /Im0 Do Q"
    image = (
        f"<< /Type /XObject /Subtype /Image /Width 40 /Height 30 /ColorSpace /{colorspace} {decode}"
        f"/BitsPerComponent 8 /Filter /DCTDecode /Length {len(data)} >>\nstream\n"
    ).encode() + data + b"\nendstream"
    return assemble_objects(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            (
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 150] "
                b"/Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
            ),
            b"<< /Length %d >>\nstream\n%s\nendstream" % (len(content), content),
            image,
        ]
    )


SEARCH_OPTIONS_LATIN_PAGES = [
    ["Word word WORD wOrd"],  # 1: case
    ["art part artist art. art, art-house (art) art2 art_x"],  # 2: whole word
    ["Art art ART"],  # 3: both
    ["big dog, big  dog, BIG DOG"],  # 4: a phrase, a double space
    ["a word here, word"],  # 5: a query with spaces around it
    ["the Tile and the tile", "TILE again", "tiles and a tile"],  # 6: lines, geometry
    # 7: one token per line, so that the matches of "art" tell which tokens whole word accepts
    ["art", "art.", "art,", "(art)", "part", "artist", "art-house", "art2", "art_x", "art's", "art:", "\"art\""],
]

SEARCH_OPTIONS_JAPANESE_PAGES = [
    ["\u4eca\u65e5\u306f\u6771\u4eac\u90fd\u3067\u4f1a\u8b70\u304c\u3042\u308a\u307e\u3059\u3002"],  # 1: running text with a word
    ["\u6771\u4eac", "\u6771\u4eac\u3001\u5927\u962a\u3002", "\u6771\u4eac \u5927\u962a"],  # 2: the word alone, between marks, with a space
    ["\u30c8\u30a6\u30ad\u30e7\u30a6 \u30bf\u30ef\u30fc", "\u30e9\u30b8\u30aa"],  # 3: katakana
    ["\uff21\uff22\uff23 \uff41\uff42\uff43", "ABC abc", "ABCabc ABC"],  # 4: full-width and half-width Latin
]


def build_search_options_pdf(pages: list[list[str]], japanese: bool) -> bytes:
    """One page per entry, one line of text per list item (24 pt, 40 pt apart from y=700 down).
    Latin: Helvetica. Japanese: a Type0 font with a standard CMap and no embedded font program."""
    if japanese:
        font = (
            b"<< /Type /Font /Subtype /Type0 /BaseFont /HeiseiMin-W3 /Encoding /UniJIS-UCS2-H "
            b"/DescendantFonts [4 0 R] >>"
        )
        descendant = (
            b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /HeiseiMin-W3 "
            b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 2 >> "
            b"/FontDescriptor 5 0 R /DW 1000 >>"
        )
        descriptor = (
            b"<< /Type /FontDescriptor /FontName /HeiseiMin-W3 /Flags 6 "
            b"/FontBBox [-123 -257 1001 910] /ItalicAngle 0 /Ascent 859 /Descent -140 "
            b"/CapHeight 709 /StemV 69 >>"
        )
    else:
        font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
        descendant = b"<< >>"
        descriptor = b"<< >>"
    n = len(pages)
    first_page, first_content = 6, 6 + n
    kids = " ".join(f"{first_page + i} 0 R" for i in range(n))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Kids [{kids}] /Count {n} >>".encode(),
        font,
        descendant,
        descriptor,
    ]
    for i in range(n):
        objects.append(
            (
                f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
                f"/Resources << /Font << /F1 3 0 R >> >> /Contents {first_content + i} 0 R >>"
            ).encode()
        )
    for lines in pages:
        ops = []
        for k, line in enumerate(lines):
            y = 700 - 40 * k
            if japanese:
                shown = "<" + line.encode("utf-16-be").hex().upper() + ">"
            else:
                shown = f"({pdf_string(line)})"
            ops.append(f"BT /F1 24 Tf 72 {y} Td {shown} Tj ET")
        stream = "\n".join(ops).encode()
        objects.append(b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream))
    return assemble_objects(objects)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    (OUT_DIR / "single-page-basic.pdf").write_bytes(
        build_pdf(["Hello tile viewer"])
    )

    (OUT_DIR / "multi-page-search.pdf").write_bytes(
        build_pdf(
            [
                "First page mentions a tile here",  # page 1: match
                "Second page talks about mosaics only",  # page 2: no match
                "Third page lays another tile down",  # page 3: match
            ]
        )
    )

    pages_50 = [
        f"Page {i}: benchmark text for tile render performance testing"
        for i in range(1, 51)
    ]
    (OUT_DIR / "fifty-pages-benchmark.pdf").write_bytes(build_pdf(pages_50))

    (OUT_DIR / "navigation-links-outline.pdf").write_bytes(build_navigation_pdf())

    (OUT_DIR / "not-a-pdf.pdf").write_bytes(b"GIF89a this is not a pdf\n")

    for rotate in (0, 90, 180, 270):
        (OUT_DIR / f"rotate-{rotate}.pdf").write_bytes(
            build_geometry_pdf([standard_page(rotate)])
        )
    (OUT_DIR / "crop-offset.pdf").write_bytes(
        build_geometry_pdf(
            [
                {
                    "rotate": 0,
                    "crop": [50, 100, 562, 692],
                    "text_xy": (72, 600),
                    "link_rect": [72, 400, 240, 440],
                    "dest": (0, 100, 500),
                }
            ]
        )
    )
    user_unit_page = standard_page(0)
    user_unit_page["user_unit"] = 2
    (OUT_DIR / "user-unit.pdf").write_bytes(build_geometry_pdf([user_unit_page]))
    (OUT_DIR / "mixed-rotation.pdf").write_bytes(
        build_geometry_pdf(
            [standard_page(r, (i + 1) % 4) for i, r in enumerate((0, 90, 180, 270))]
        )
    )

    (OUT_DIR / "jpeg-rgb.pdf").write_bytes(build_jpeg_pdf(JPEG_RGB, "DeviceRGB"))
    (OUT_DIR / "jpeg-progressive.pdf").write_bytes(
        build_jpeg_pdf(JPEG_PROGRESSIVE, "DeviceRGB")
    )
    (OUT_DIR / "jpeg-cmyk.pdf").write_bytes(
        build_jpeg_pdf(JPEG_CMYK, "DeviceCMYK", "/Decode [1 0 1 0 1 0 1 0] ")
    )
    # the same image cut off at 60% of its bytes: before its end, no EOI marker
    (OUT_DIR / "jpeg-truncated.pdf").write_bytes(
        build_jpeg_pdf(JPEG_RGB[: len(JPEG_RGB) * 6 // 10], "DeviceRGB")
    )

    (OUT_DIR / "search-options-latin.pdf").write_bytes(
        build_search_options_pdf(SEARCH_OPTIONS_LATIN_PAGES, japanese=False)
    )
    (OUT_DIR / "search-options-japanese.pdf").write_bytes(
        build_search_options_pdf(SEARCH_OPTIONS_JAPANESE_PAGES, japanese=True)
    )

    for name in (
        "single-page-basic.pdf",
        "multi-page-search.pdf",
        "fifty-pages-benchmark.pdf",
        "navigation-links-outline.pdf",
        "not-a-pdf.pdf",
        "rotate-0.pdf",
        "rotate-90.pdf",
        "rotate-180.pdf",
        "rotate-270.pdf",
        "crop-offset.pdf",
        "mixed-rotation.pdf",
        "user-unit.pdf",
        "jpeg-rgb.pdf",
        "jpeg-progressive.pdf",
        "jpeg-cmyk.pdf",
        "jpeg-truncated.pdf",
        "search-options-latin.pdf",
        "search-options-japanese.pdf",
    ):
        print(f"wrote {OUT_DIR / name}")


if __name__ == "__main__":
    main()
