//! The synthetic documents of the S3 PDFium probe, made by this program (nothing is downloaded, nothing from a
//! user): text pages like the WP0 corpus (`gen_pdfs.py`), with three kinds of fonts.
//!
//! * `plain`: Helvetica, one of the 14 standard fonts, **not embedded** (PDFium has built-in stand-ins).
//! * `ne-*`: one TrueType font per document that is **not embedded and not standard** (`Arial`, `Georgia`, `DejaVuSans`,
//!   `DejaVu Sans`, `Liberation Serif`): PDFium has to choose a substitute, and on Linux it looks at the system
//!   font folders for that. `ne-cjk`: Japanese text in a non-embedded CID font (needs a system font with the glyphs).
//! * `embedded`: a TrueType file **inside the document** (`FontFile2`). The font file is read from a fixed list of
//!   system font paths below (never a home or user font folder); when none exists the document is not made.
//! * `text-100` / `text-1000`: the same Helvetica pages, 100 and 1000 of them (the cost series).

use std::fs;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// System font files that may be embedded; the first that exists is used. Never a home folder.
#[cfg(target_os = "linux")]
pub const EMBED_CANDIDATES: [&str; 8] = [
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-fonts/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    "/usr/share/fonts/gnu-free/FreeSans.ttf",
];

const WORDS: [&str; 13] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
    "lambda", "mu", "common",
];

struct Builder {
    objs: Vec<Vec<u8>>,
}

impl Builder {
    fn new() -> Self {
        // 1 = catalog, 2 = page tree (filled at the end)
        Builder {
            objs: vec![Vec::new(), Vec::new()],
        }
    }

    fn add(&mut self, body: Vec<u8>) -> usize {
        self.objs.push(body);
        self.objs.len()
    }

    fn finish(self, kids: &[usize]) -> Vec<u8> {
        self.finish_with(kids, "")
    }

    fn finish_with(mut self, kids: &[usize], catalog_extra: &str) -> Vec<u8> {
        self.objs[0] = format!("<< /Type /Catalog /Pages 2 0 R {catalog_extra} >>").into_bytes();
        let k: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
        self.objs[1] = format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            k.join(" "),
            kids.len()
        )
        .into_bytes();
        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offs = Vec::new();
        for (i, body) in self.objs.iter().enumerate() {
            offs.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let x = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", self.objs.len() + 1).as_bytes(),
        );
        for o in offs {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n",
                self.objs.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    v.extend_from_slice(data);
    v.extend_from_slice(b"\nendstream");
    v
}

/// `pages` pages of 40 lines; line `l` of page `p` uses font `/F{(p+l) % fonts + 1}`.
fn text_pdf(pages: usize, mut b: Builder, fonts: &[usize]) -> Vec<u8> {
    let res: Vec<String> = fonts
        .iter()
        .enumerate()
        .map(|(i, id)| format!("/F{} {id} 0 R", i + 1))
        .collect();
    let mut kids = Vec::new();
    for p in 0..pages {
        let mut c = String::new();
        for l in 0..40 {
            let words: Vec<&str> = (0..9)
                .map(|k| WORDS[(p * 7 + l * 3 + k) % WORDS.len()])
                .collect();
            c.push_str(&format!(
                "BT /F{} 11 Tf 50 {} Td (Page {} line {}: {}) Tj ET\n",
                (p + l) % fonts.len() + 1,
                750 - l * 17,
                p + 1,
                l,
                words.join(" ")
            ));
        }
        let ci = b.add(stream("", c.as_bytes()));
        let pi = b.add(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << {} >> >> /Contents {ci} 0 R >>",
                res.join(" ")
            )
            .into_bytes(),
        );
        kids.push(pi);
    }
    b.finish(&kids)
}

/// S4c: pages of different sizes (points), each with 40 lines of Helvetica text like `plain`; `sizes[p]` = (width, height).
#[cfg(target_os = "linux")]
pub fn sized(sizes: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Builder::new();
    let f = b.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    let mut kids = Vec::new();
    for (p, (w, h)) in sizes.iter().enumerate() {
        let mut c = String::new();
        for l in 0..40usize {
            let words: Vec<&str> = (0..9)
                .map(|k| WORDS[(p * 7 + l * 3 + k) % WORDS.len()])
                .collect();
            c.push_str(&format!(
                "BT /F1 11 Tf 20 {} Td (Page {} line {}: {}) Tj ET\n",
                (*h as usize).saturating_sub(40 + l * 17),
                p + 1,
                l,
                words.join(" ")
            ));
        }
        let ci = b.add(stream("", c.as_bytes()));
        let pi = b.add(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 {f} 0 R >> >> /Contents {ci} 0 R >>"
            )
            .into_bytes(),
        );
        kids.push(pi);
    }
    b.finish(&kids)
}

/// S4c: one page whose text and whose text form field (`/V`, no image) both hold `marker` (ASCII, no parentheses).
pub fn marker(marker: &str) -> Vec<u8> {
    let mut b = Builder::new();
    let f = b.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    let c = format!(
        "BT /F1 11 Tf 50 700 Td ({marker}) Tj ET\nBT /F1 11 Tf 50 680 Td (a second line) Tj ET\n"
    );
    let ci = b.add(stream("", c.as_bytes()));
    // object numbers: the page will be the next object after the field, so the field is added first
    let page_no = b.objs.len() + 2; // field = len+1, page = len+2
    let field = b.add(
        format!(
            "<< /Type /Annot /Subtype /Widget /FT /Tx /T (field1) /V ({marker}) /Rect [50 600 500 640] /DA (/F1 12 Tf 0 g) /F 4 /P {page_no} 0 R >>"
        )
        .into_bytes(),
    );
    let pi = b.add(
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {f} 0 R >> >> /Contents {ci} 0 R /Annots [{field} 0 R] >>"
        )
        .into_bytes(),
    );
    assert_eq!(pi, page_no);
    b.finish_with(
        &[pi],
        &format!("/AcroForm << /Fields [{field} 0 R] /DA (/F1 12 Tf 0 g) /DR << /Font << /F1 {f} 0 R >> >> >>"),
    )
}

pub fn plain(pages: usize) -> Vec<u8> {
    let mut b = Builder::new();
    let f = b.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    text_pdf(pages, b, &[f])
}

/// Not standard and not embedded: PDFium has to choose; `name` is the PDF name of the font (`#20` is a space).
pub fn nonembedded(pages: usize, name: &str) -> Vec<u8> {
    let mut b = Builder::new();
    let f = b.add(
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
        )
        .into_bytes(),
    );
    text_pdf(pages, b, &[f])
}

/// Japanese text in a CID font that is **not embedded** (`MS-Mincho`, code page 932): PDFium can only draw it with a
/// system font that has the glyphs. The text is three characters, "nihongo" (0x93FA 0x967B 0x8CEA), repeated.
pub fn cjk_nonembedded(pages: usize) -> Vec<u8> {
    let mut b = Builder::new();
    let desc = b.add(
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /MS-Mincho /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 2 >> /DW 1000 >>"
            .to_vec(),
    );
    let f = b.add(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /MS-Mincho /Encoding /90ms-RKSJ-H /DescendantFonts [{desc} 0 R] >>"
        )
        .into_bytes(),
    );
    let mut kids = Vec::new();
    for p in 0..pages {
        let mut c: Vec<u8> = Vec::new();
        for l in 0..30 {
            c.extend_from_slice(format!("BT /F1 18 Tf 50 {} Td <", 740 - l * 24).as_bytes());
            for _ in 0..(8 + (p + l) % 4) {
                c.extend_from_slice(b"93FA967B8CEA");
            }
            c.extend_from_slice(b"> Tj ET\n");
        }
        let ci = b.add(stream("", &c));
        let pi = b.add(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {f} 0 R >> >> /Contents {ci} 0 R >>"
            )
            .into_bytes(),
        );
        kids.push(pi);
    }
    b.finish(&kids)
}

/// The font file used for `embedded`, if the machine has one of the candidates.
#[cfg(target_os = "linux")]
pub fn embed_font_path() -> Option<PathBuf> {
    EMBED_CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

pub fn embedded(pages: usize, font_file: &Path) -> Option<Vec<u8>> {
    let data = fs::read(font_file).ok()?;
    let mut b = Builder::new();
    let ff = b.add(stream(&format!("/Length1 {}", data.len()), &data));
    let fd = b.add(
        format!(
            "<< /Type /FontDescriptor /FontName /PTVEmbedded /Flags 32 /FontBBox [-1000 -300 2000 1000] /ItalicAngle 0 /Ascent 900 /Descent -200 /CapHeight 700 /StemV 80 /FontFile2 {ff} 0 R >>"
        )
        .into_bytes(),
    );
    let f = b.add(
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /PTVEmbedded /Encoding /WinAnsiEncoding /FontDescriptor {fd} 0 R >>"
        )
        .into_bytes(),
    );
    Some(text_pdf(pages, b, &[f]))
}
