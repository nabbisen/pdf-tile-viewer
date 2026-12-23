//! RFC 051 spikes S3, S3b and S3c: the part of the PDFium child probe that does not depend on the system.
//! Used by the Linux probe (`pdfium_linux.rs`) and by the Windows and macOS probe (`pdfium_cross.rs`): the channel's
//! frames, the requests and answers, what PDFium is asked to do, the synthetic documents and the corpus, the corpus
//! walk, the pixel comparison and the cost series. A probe, not shipped; **measure only**.

use crate::common::*;
use crate::pdfium_docs as docs;
use pdfium_render::prelude::*;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Longest edge of a render (the engine's own cap, `render.rs`).
pub const MAX_PIXEL_EDGE: i32 = 8192;
/// No frame of the channel is longer than this (an 8192 x 8192 RGBA image is 256 MiB).
pub const MAX_FRAME: usize = 300 * 1024 * 1024;
pub const REPEATS: usize = 15;
pub const SCALES: [(f32, u16); 3] = [(1.0, 100), (0.2, 20), (5.0, 500)];

/// The monotonic clock, in nanoseconds, of the whole machine (parent and child read the same clock).
#[cfg(target_os = "linux")]
pub fn mono_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Windows and macOS: the wall clock in nanoseconds since 1970 (a clock both processes can read; the differences the
/// probe prints are milliseconds, far above the clock's step).
#[cfg(not(target_os = "linux"))]
pub fn mono_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
pub fn loadavg() -> String {
    fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "?".into())
}

#[cfg(not(target_os = "linux"))]
pub fn loadavg() -> String {
    "n/a".into()
}

// ------------------------------------------------------------------------------------------------
// The channel: frames of u32 length + payload; first payload byte = tag
// ------------------------------------------------------------------------------------------------

pub fn write_frame2(w: &mut impl Write, head: &[u8], tail: &[u8]) -> io::Result<()> {
    let len = (head.len() + tail.len()) as u32;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(head)?;
    w.write_all(tail)
}

pub fn read_frame(r: &mut impl Read, max: usize) -> io::Result<Vec<u8>> {
    let mut l = [0u8; 4];
    r.read_exact(&mut l)?;
    let n = u32::from_le_bytes(l) as usize;
    if n > max {
        return Err(io::Error::other(format!(
            "frame of {n} bytes is longer than the bound {max}"
        )));
    }
    let mut v = vec![0u8; n];
    r.read_exact(&mut v)?;
    Ok(v)
}

pub struct Rd<'a> {
    pub b: &'a [u8],
    pub p: usize,
}

impl<'a> Rd<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.p..self.p + n)?;
        self.p += n;
        Some(s)
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|s| u16::from_le_bytes([s[0], s[1]]))
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|s| u32::from_le_bytes(s.try_into().unwrap_or([0; 4])))
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
    }
    pub fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }
    pub fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.p..];
        self.p = self.b.len();
        s
    }
}

// requests (parent -> child)
pub const Q_OPEN: u8 = 1;
pub const Q_RENDER: u8 = 2;
pub const Q_SEARCH: u8 = 3;
pub const Q_CLOSE: u8 = 4;
pub const Q_APPLY: u8 = 5;
pub const Q_QUIT: u8 = 6;
pub const FMT_RAW: u8 = 0;
pub const FMT_PNG: u8 = 1;
// answers (child -> parent)
pub const A_ERR: u8 = 0;
pub const A_OPENED: u8 = 1;
pub const A_IMAGE: u8 = 2;
pub const A_SEARCHED: u8 = 3;
pub const A_ACK: u8 = 4;
pub const A_INFO: u8 = 5;
pub const A_READY: u8 = 6;
pub const A_TEXT: u8 = 7;

pub enum Reply {
    Err(String),
    Opened {
        open_ns: u64,
        sizes: Vec<(f32, f32)>,
    },
    Image {
        render_ns: u64,
        encode_ns: u64,
        w: u32,
        h: u32,
        data: Vec<u8>,
    },
    Searched {
        search_ns: u64,
        total: u32,
        pages: Vec<(u32, u32)>,
    },
    Ack,
    Info(String),
    Text(String),
    Ready {
        t_main: u64,
        t_loaded: u64,
        t_applied: u64,
        t_tests: u64,
        restricted: bool,
    },
}

pub fn decode(frame: &[u8]) -> Option<Reply> {
    let mut r = Rd { b: frame, p: 0 };
    Some(match r.u8()? {
        A_ERR => Reply::Err(String::from_utf8_lossy(r.rest()).into_owned()),
        A_OPENED => {
            let open_ns = r.u64()?;
            let n = r.u32()? as usize;
            if n > 1_000_000 {
                return None;
            }
            let mut sizes = Vec::with_capacity(n);
            for _ in 0..n {
                sizes.push((r.f32()?, r.f32()?));
            }
            Reply::Opened { open_ns, sizes }
        }
        A_IMAGE => {
            let render_ns = r.u64()?;
            let encode_ns = r.u64()?;
            let w = r.u32()?;
            let h = r.u32()?;
            Reply::Image {
                render_ns,
                encode_ns,
                w,
                h,
                data: r.rest().to_vec(),
            }
        }
        A_SEARCHED => {
            let search_ns = r.u64()?;
            let total = r.u32()?;
            let n = r.u32()? as usize;
            if n > 1_000_000 {
                return None;
            }
            let mut pages = Vec::with_capacity(n);
            for _ in 0..n {
                pages.push((r.u32()?, r.u32()?));
            }
            Reply::Searched {
                search_ns,
                total,
                pages,
            }
        }
        A_ACK => Reply::Ack,
        A_INFO => Reply::Info(String::from_utf8_lossy(r.rest()).into_owned()),
        A_TEXT => Reply::Text(String::from_utf8_lossy(r.rest()).into_owned()),
        A_READY => Reply::Ready {
            t_main: r.u64()?,
            t_loaded: r.u64()?,
            t_applied: r.u64()?,
            t_tests: r.u64()?,
            restricted: r.u8()? == 1,
        },
        _ => return None,
    })
}
// ------------------------------------------------------------------------------------------------
// What PDFium is asked to do (the same code in the child and in the in-process baseline)
// ------------------------------------------------------------------------------------------------

// ------------------------------------------------------------------------------------------------
// What PDFium is asked to do (the same code in the child and in the in-process baseline)
// ------------------------------------------------------------------------------------------------

pub type Doc<'a> = PdfDocument<'a>;
/// width and height in points of every page
pub type Sizes = Vec<(f32, f32)>;
/// (page index, matches on it)
pub type PageCounts = Vec<(u32, u32)>;

pub fn open_core<'a>(pdfium: &'a Pdfium, f: File) -> Result<(Doc<'a>, Sizes), String> {
    open_core_pw(pdfium, f, None)
}

pub fn open_core_pw<'a>(
    pdfium: &'a Pdfium,
    f: File,
    password: Option<&str>,
) -> Result<(Doc<'a>, Sizes), String> {
    let doc = pdfium
        .load_pdf_from_reader(f, password)
        .map_err(|e| e.to_string())?;
    // as the engine does: the size of every page is read at open
    let mut sizes = Vec::new();
    for page in doc.pages().iter() {
        sizes.push((page.width().value, page.height().value));
    }
    Ok((doc, sizes))
}

pub fn render_core(
    doc: &Doc<'_>,
    page: u32,
    bucket: u16,
) -> Result<(u32, u32, Vec<u8>, u64), String> {
    let p = doc.pages().get(page as i32).map_err(|e| e.to_string())?;
    let scale = f32::from(bucket) / 100.0;
    let target_w = ((p.width().value * scale).round() as i32).clamp(1, MAX_PIXEL_EDGE);
    let cfg = PdfRenderConfig::new()
        .set_target_width(target_w)
        .set_maximum_height(MAX_PIXEL_EDGE);
    let t0 = Instant::now();
    let bitmap = p.render_with_config(&cfg).map_err(|e| e.to_string())?;
    let (w, h) = (bitmap.width() as u32, bitmap.height() as u32);
    let rgba = bitmap.as_rgba_bytes();
    Ok((w, h, rgba, t0.elapsed().as_nanos() as u64))
}

pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn search_core(doc: &Doc<'_>, query: &str) -> Result<(u32, PageCounts, u64), String> {
    let t0 = Instant::now();
    let options = PdfSearchOptions::new();
    let mut pages = Vec::new();
    let mut total = 0u32;
    for (i, page) in doc.pages().iter().enumerate() {
        let text = page.text().map_err(|e| e.to_string())?;
        let s = text.search(query, &options).map_err(|e| e.to_string())?;
        let n = s.iter(PdfSearchDirection::SearchForward).count() as u32;
        if n > 0 {
            pages.push((i as u32, n));
            total += n;
        }
    }
    Ok((total, pages, t0.elapsed().as_nanos() as u64))
}
// ------------------------------------------------------------------------------------------------
// Digests (one line of text per answer)
// ------------------------------------------------------------------------------------------------

pub fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let (words, rest) = b.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(23);
    }
    for &x in rest {
        h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub struct Hasher(pub u64);

impl Hasher {
    pub fn new() -> Hasher {
        Hasher(0xcbf2_9ce4_8422_2325)
    }
    pub fn feed(&mut self, s: &str) {
        self.0 = (self.0 ^ hash_bytes(s.as_bytes()))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(17);
    }
}

pub fn text_digest(doc: &Doc<'_>, page: u32) -> Result<String, String> {
    let p = doc.pages().get(page as i32).map_err(|e| e.to_string())?;
    let text = p.text().map_err(|e| e.to_string())?;
    let mut h = Hasher::new();
    let (mut n, mut chars) = (0usize, 0usize);
    for seg in text.segments().iter() {
        let s = seg.text();
        let b = seg.bounds();
        n += 1;
        chars += s.chars().count();
        h.feed(&s);
        h.feed(&format!(
            "{:.2},{:.2},{:.2},{:.2}",
            b.left().value,
            b.bottom().value,
            b.right().value,
            b.top().value
        ));
    }
    Ok(format!("segments={n} chars={chars} hash={:016x}", h.0))
}

pub fn action_text(
    action: Option<PdfAction<'_>>,
    dest: Option<PdfDestination<'_>>,
    h: &mut Hasher,
) {
    let dest_text = |d: PdfDestination<'_>| match d.page_index() {
        Ok(i) => format!("page {i}"),
        Err(_) => "invalid destination".to_string(),
    };
    let t = match action {
        Some(PdfAction::Uri(a)) => format!("uri {}", a.uri().unwrap_or_default()),
        Some(PdfAction::LocalDestination(a)) => match a.destination() {
            Ok(d) => dest_text(d),
            Err(_) => "invalid destination".to_string(),
        },
        Some(PdfAction::RemoteDestination(_)) => "remote".to_string(),
        Some(PdfAction::EmbeddedDestination(_)) => "embedded".to_string(),
        Some(PdfAction::Launch(_)) => "launch".to_string(),
        Some(PdfAction::Unsupported(_)) => "unsupported".to_string(),
        None => dest.map_or("none".to_string(), dest_text),
    };
    h.feed(&t);
}

pub fn links_digest(doc: &Doc<'_>, page: u32) -> Result<String, String> {
    let p = doc.pages().get(page as i32).map_err(|e| e.to_string())?;
    let mut h = Hasher::new();
    let mut n = 0usize;
    for link in p.links().iter() {
        n += 1;
        if let Ok(r) = link.rect() {
            h.feed(&format!(
                "{:.2},{:.2},{:.2},{:.2}",
                r.left().value,
                r.bottom().value,
                r.right().value,
                r.top().value
            ));
        }
        action_text(link.action(), link.destination(), &mut h);
    }
    Ok(format!("links={n} hash={:016x}", h.0))
}

pub fn outline_node(b: &PdfBookmark<'_>, depth: usize, n: &mut usize, h: &mut Hasher) {
    if depth > 16 || *n >= 5000 {
        return;
    }
    *n += 1;
    h.feed(&format!("{depth}:{}", b.title().unwrap_or_default()));
    action_text(b.action(), b.destination(), h);
    for c in b.iter_direct_children() {
        outline_node(&c, depth + 1, n, h);
    }
}

pub fn outline_digest(doc: &Doc<'_>) -> Result<String, String> {
    let mut h = Hasher::new();
    let mut n = 0usize;
    let mut current = doc.bookmarks().root();
    while let Some(b) = current {
        let next = b.next_sibling();
        outline_node(&b, 1, &mut n, &mut h);
        current = next;
    }
    Ok(format!("nodes={n} hash={:016x}", h.0))
}

pub fn render_digest(doc: &Doc<'_>, page: u32, bucket: u16) -> Result<String, String> {
    let (w, h, rgba, _) = render_core(doc, page, bucket)?;
    Ok(format!("{w}x{h} hash={:016x}", hash_bytes(&rgba)))
}

// ------------------------------------------------------------------------------------------------
// Every channel peer (a started child of any system) answers the same questions the same way
// ------------------------------------------------------------------------------------------------

pub trait Peer {
    /// send a request, return the first answer that is not an Info line (those go to `infos`)
    fn ask(&mut self, req: &[u8], infos: &mut Vec<String>) -> Result<Reply, String>;

    fn open(&mut self) -> Result<(u64, Vec<(f32, f32)>), String> {
        self.open_pw(None)
    }

    /// Open with a password sent as plain data (S3b); the password is never printed.
    fn open_pw(&mut self, password: Option<&str>) -> Result<(u64, Vec<(f32, f32)>), String> {
        let mut q = vec![Q_OPEN];
        q.extend_from_slice(password.unwrap_or("").as_bytes());
        match self.ask(&q, &mut Vec::new())? {
            Reply::Opened { open_ns, sizes } => Ok((open_ns, sizes)),
            Reply::Err(e) => Err(e),
            _ => Err("unexpected answer to Open".into()),
        }
    }

    fn render(
        &mut self,
        page: u32,
        bucket: u16,
        fmt: u8,
    ) -> Result<(u64, u64, u32, u32, Vec<u8>), String> {
        let mut q = vec![Q_RENDER];
        q.extend_from_slice(&page.to_le_bytes());
        q.extend_from_slice(&bucket.to_le_bytes());
        q.push(fmt);
        match self.ask(&q, &mut Vec::new())? {
            Reply::Image {
                render_ns,
                encode_ns,
                w,
                h,
                data,
            } => Ok((render_ns, encode_ns, w, h, data)),
            Reply::Err(e) => Err(e),
            _ => Err("unexpected answer to Render".into()),
        }
    }

    fn search(&mut self, query: &str) -> Result<(u64, u32, PageCounts), String> {
        let mut q = vec![Q_SEARCH];
        q.extend_from_slice(query.as_bytes());
        match self.ask(&q, &mut Vec::new())? {
            Reply::Searched {
                search_ns,
                total,
                pages,
            } => Ok((search_ns, total, pages)),
            Reply::Err(e) => Err(e),
            _ => Err("unexpected answer to Search".into()),
        }
    }

    /// S3b: a request whose answer is one line of text (digest of a render, the text layer, the outline, the links)
    fn ask_text(&mut self, req: &[u8]) -> Result<String, String> {
        match self.ask(req, &mut Vec::new())? {
            Reply::Text(t) => Ok(t),
            Reply::Err(e) => Err(e),
            _ => Err("unexpected answer".into()),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// The child's request handling that does not depend on the system
// ------------------------------------------------------------------------------------------------

pub fn send_err(w: &mut impl Write, m: &str) {
    let mut h = vec![A_ERR];
    h.extend_from_slice(clean(m).as_bytes());
    let _ = write_frame2(w, &h, &[]);
}

pub fn send_info(w: &mut impl Write, text: &str) {
    let mut h = vec![A_INFO];
    h.extend_from_slice(text.replace(['\n', '\r'], " ").as_bytes());
    let _ = write_frame2(w, &h, &[]);
}

pub enum Served {
    /// the request was answered (also with an error answer)
    Done,
    /// not a request of the common set (Quit, Apply or unknown): the caller decides
    Other,
}

/// Open, render, search, close and the four digest requests. `open_file` hands over the document the parent gave this
/// process (a descriptor or a handle, never a path); the password travels as plain data after the tag.
pub fn serve_common<'a, W: Write>(
    tag: u8,
    rd: &mut Rd<'_>,
    pdfium: &'a Pdfium,
    doc: &mut Option<Doc<'a>>,
    w: &mut W,
    open_file: &mut dyn FnMut() -> Result<File, String>,
) -> Served {
    match tag {
        Q_OPEN => {
            let f = match open_file() {
                Ok(f) => f,
                Err(e) => {
                    send_err(w, &e);
                    return Served::Done;
                }
            };
            let t0 = Instant::now();
            // a password travels as plain data after the tag (never logged); empty = none
            let pw = String::from_utf8_lossy(rd.rest()).into_owned();
            let pw = if pw.is_empty() { None } else { Some(pw) };
            match open_core_pw(pdfium, f, pw.as_deref()) {
                Ok((d, sizes)) => {
                    let open_ns = t0.elapsed().as_nanos() as u64;
                    *doc = Some(d);
                    let mut h = vec![A_OPENED];
                    h.extend_from_slice(&open_ns.to_le_bytes());
                    h.extend_from_slice(&(sizes.len() as u32).to_le_bytes());
                    for (a, b) in sizes {
                        h.extend_from_slice(&a.to_bits().to_le_bytes());
                        h.extend_from_slice(&b.to_bits().to_le_bytes());
                    }
                    let _ = write_frame2(w, &h, &[]);
                }
                Err(e) => send_err(w, &format!("open failed: {e}")),
            }
        }
        Q_RENDER => {
            let (Some(page), Some(bucket), Some(fmt)) = (rd.u32(), rd.u16(), rd.u8()) else {
                send_err(w, "bad render request");
                return Served::Done;
            };
            let Some(d) = doc.as_ref() else {
                send_err(w, "no document open");
                return Served::Done;
            };
            match render_core(d, page, bucket) {
                Ok((iw, ih, rgba, render_ns)) => {
                    let (data, encode_ns) = if fmt == FMT_PNG {
                        let t0 = Instant::now();
                        match encode_png(&rgba, iw, ih) {
                            Ok(p) => (p, t0.elapsed().as_nanos() as u64),
                            Err(e) => {
                                send_err(w, &format!("encode failed: {e}"));
                                return Served::Done;
                            }
                        }
                    } else {
                        (rgba, 0)
                    };
                    let mut h = vec![A_IMAGE];
                    h.extend_from_slice(&render_ns.to_le_bytes());
                    h.extend_from_slice(&encode_ns.to_le_bytes());
                    h.extend_from_slice(&iw.to_le_bytes());
                    h.extend_from_slice(&ih.to_le_bytes());
                    let _ = write_frame2(w, &h, &data);
                }
                Err(e) => send_err(w, &format!("render failed: {e}")),
            }
        }
        Q_SEARCH => {
            let q = String::from_utf8_lossy(rd.rest()).into_owned();
            let Some(d) = doc.as_ref() else {
                send_err(w, "no document open");
                return Served::Done;
            };
            match search_core(d, &q) {
                Ok((total, pages, ns)) => {
                    let mut h = vec![A_SEARCHED];
                    h.extend_from_slice(&ns.to_le_bytes());
                    h.extend_from_slice(&total.to_le_bytes());
                    h.extend_from_slice(&(pages.len() as u32).to_le_bytes());
                    for (p, n) in pages {
                        h.extend_from_slice(&p.to_le_bytes());
                        h.extend_from_slice(&n.to_le_bytes());
                    }
                    let _ = write_frame2(w, &h, &[]);
                }
                Err(e) => send_err(w, &format!("search failed: {e}")),
            }
        }
        Q_CLOSE => {
            *doc = None;
            let _ = write_frame2(w, &[A_ACK], &[]);
        }
        7..=10 => child_request(tag, rd, doc.as_ref(), w),
        _ => return Served::Other,
    }
    Served::Done
}

/// Requests 7..=10 of the child: render digest, text layer, outline, links; the answer is one line of text.
pub fn child_request(tag: u8, rd: &mut Rd<'_>, doc: Option<&Doc<'_>>, w: &mut impl Write) {
    let answer = (|| -> Result<String, String> {
        let d = doc.ok_or("no document open")?;
        match tag {
            7 => {
                let (Some(page), Some(bucket)) = (rd.u32(), rd.u16()) else {
                    return Err("bad request".into());
                };
                render_digest(d, page, bucket)
            }
            8 => text_digest(d, rd.u32().ok_or("bad request")?),
            9 => outline_digest(d),
            10 => links_digest(d, rd.u32().ok_or("bad request")?),
            _ => Err("unknown request".into()),
        }
    })();
    let _ = match answer {
        Ok(t) => write_frame2(w, &[A_TEXT], t.as_bytes()),
        Err(e) => {
            let mut h = vec![A_ERR];
            h.extend_from_slice(clean(&e).as_bytes());
            write_frame2(w, &h, &[])
        }
    };
}

// ------------------------------------------------------------------------------------------------
// The synthetic documents and the corpus (the same on every system; only the font names differ)
// ------------------------------------------------------------------------------------------------

/// The fonts a system offers to the synthetic documents.
pub struct FontPlan {
    /// (document name, PDF name of the non-embedded font; `#20` is a space)
    pub nonembedded: Vec<(String, String)>,
    /// system font files that may be embedded; the first that exists is used. Never a home folder.
    pub embed_candidates: Vec<String>,
}

pub type DocList = Vec<(String, PathBuf)>;

/// Writes the synthetic documents and the repository's own fixture into `dd`; returns (list, skipped).
pub fn make_docs(dd: &Path, plan: &FontPlan) -> io::Result<(DocList, Vec<(String, String)>)> {
    let mut list: DocList = Vec::new();
    let mut skipped = Vec::new();
    let mut put = |name: &str, bytes: Vec<u8>| -> io::Result<()> {
        let p = dd.join(format!("{name}.pdf"));
        fs::write(&p, bytes)?;
        list.push((name.to_string(), p));
        Ok(())
    };
    put("plain", docs::plain(6))?;
    for (doc, font) in &plan.nonembedded {
        put(doc, docs::nonembedded(6, font))?;
    }
    put("ne-cjk", docs::cjk_nonembedded(6))?;
    let font = plan
        .embed_candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file());
    match font.and_then(|f| docs::embedded(6, &f)) {
        Some(b) => put("embedded", b)?,
        None => skipped.push((
            "embedded".to_string(),
            "no TrueType file at the candidate system paths".to_string(),
        )),
    }
    // the repository's own synthetic fixture
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/multi-page-search.pdf");
    match fs::read(&fx) {
        Ok(b) => put("fixture-search", b)?,
        Err(e) => skipped.push(("fixture-search".to_string(), e.to_string())),
    }
    put("text-100", docs::plain(100))?;
    put("text-1000", docs::plain(1000))?;
    Ok((list, skipped))
}

/// The password of the repository fixture `password-protected.pdf` (a documented test value, see
/// `crates/pdf_engine/tests/fixtures/generate_fixtures.py`); it is never printed or logged.
pub const FIXTURE_PASSWORD: &str = "pdf-tile-viewer-test";

pub struct CorpusDoc {
    pub name: String,
    pub path: PathBuf,
    pub password: Option<&'static str>,
}

pub fn corpus_from(docs: &[(String, PathBuf)], quick: bool) -> (Vec<CorpusDoc>, Vec<String>) {
    let mut v = Vec::new();
    let mut notes = Vec::new();
    for (n, p) in docs {
        if n == "text-1000" {
            continue;
        }
        v.push(CorpusDoc {
            name: n.clone(),
            path: p.clone(),
            password: None,
        });
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut fx: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "pdf"))
                .collect()
        })
        .unwrap_or_default();
    fx.sort();
    for p in fx {
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem == "multi-page-search" || (quick && stem == "fifty-pages-benchmark") {
            continue; // the first is `fixture-search` already
        }
        v.push(CorpusDoc {
            name: format!("fx-{stem}"),
            password: (stem == "password-protected").then_some(FIXTURE_PASSWORD),
            path: p,
        });
    }
    let wp0 = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.git-exclude/fixtures/corpus/wp0/image-100.pdf");
    if quick {
        notes.push("quick: the image document and the 50-page fixture are left out".to_string());
    } else if wp0.is_file() {
        v.push(CorpusDoc {
            name: "wp0-image-100".into(),
            path: wp0,
            password: None,
        });
    } else {
        notes.push(
            "the image document of the owner's corpus (.git-exclude/fixtures/corpus/wp0/image-100.pdf) does not exist on this machine"
                .to_string(),
        );
    }
    (v, notes)
}

pub fn channel_dead(v: &str) -> bool {
    v.starts_with("ERR channel") || v.starts_with("ERR send")
}

// ------------------------------------------------------------------------------------------------
// The corpus walk: every operation of the app on one document
// ------------------------------------------------------------------------------------------------

/// Every operation of the app on one document, one child; each answer is a short line.
pub fn walk(cp: &mut impl Peer, d: &CorpusDoc, quick: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    macro_rules! put {
        ($k:expr, $v:expr) => {{
            let k: String = $k;
            let v: Result<String, String> = $v;
            let v = match v {
                Ok(s) => s,
                Err(e) => format!("ERR {e}"),
            };
            let dead = channel_dead(&v);
            out.push((k, v));
            if dead {
                return out;
            }
        }};
    }
    if d.password.is_some() {
        put!(
            "open without the password".into(),
            cp.open().map(|(_, s)| format!("opened, {} pages", s.len()))
        );
        put!(
            "open with a wrong password".into(),
            cp.open_pw(Some("this-is-not-the-password"))
                .map(|(_, s)| format!("opened, {} pages", s.len()))
        );
    }
    let sizes = match cp.open_pw(d.password) {
        Ok((_, s)) => {
            let mut h = Hasher::new();
            for (a, b) in &s {
                h.feed(&format!("{a:.2}x{b:.2}"));
            }
            put!(
                "open".into(),
                Ok(format!("{} pages, sizes hash={:016x}", s.len(), h.0))
            );
            s
        }
        Err(e) => {
            put!("open".into(), Err(e));
            return out;
        }
    };
    let mut pages: Vec<u32> = pick_pages(sizes.len()).to_vec();
    pages.dedup();
    for &pg in &pages {
        let scales: &[(f32, u16)] = if quick { &SCALES[..2] } else { &SCALES };
        for &(s, bucket) in scales {
            let mut q = vec![7u8];
            q.extend_from_slice(&pg.to_le_bytes());
            q.extend_from_slice(&bucket.to_le_bytes());
            put!(format!("render p{} @{s}", pg + 1), cp.ask_text(&q));
        }
        let mut q = vec![8u8];
        q.extend_from_slice(&pg.to_le_bytes());
        put!(format!("text layer p{}", pg + 1), cp.ask_text(&q));
        let mut q = vec![10u8];
        q.extend_from_slice(&pg.to_le_bytes());
        put!(format!("links p{}", pg + 1), cp.ask_text(&q));
    }
    put!("outline".into(), cp.ask_text(&[9u8]));
    for q in ["alpha", "tile", "Page"] {
        put!(
            format!("search \"{q}\""),
            cp.search(q).map(|(_, t, p)| format!(
                "{t} matches on {} pages {:?}",
                p.len(),
                &p[..p.len().min(8)]
            ))
        );
    }
    put!(
        "close".into(),
        cp.ask(&[Q_CLOSE], &mut Vec::new())
            .map(|r| matches!(r, Reply::Ack).to_string())
    );
    out
}

// ------------------------------------------------------------------------------------------------
// The corpus walk of a configuration against the control: equal answer by answer
// ------------------------------------------------------------------------------------------------

pub type Walked = Vec<(String, String)>;

pub struct WalkResult {
    pub equal: usize,
    pub total: usize,
    pub diffs: Vec<String>,
    pub start_error: Option<String>,
}

pub fn short(s: &str) -> String {
    let t: String = s.chars().take(90).collect();
    if s.chars().count() > 90 {
        format!("{t}...")
    } else {
        t
    }
}

/// `start_ref` starts the control child, `start_run` the child under test; both are handed the document at start.
/// The control's walk is made once per document and kept in `cache`.
pub fn walk_compare<P: Peer>(
    ctl: &str,
    d: &CorpusDoc,
    quick: bool,
    start_ref: &dyn Fn(&Path) -> Result<P, String>,
    start_run: &dyn Fn(&Path) -> Result<P, String>,
    cache: &mut std::collections::HashMap<String, Walked>,
) -> WalkResult {
    let refr = match cache.get(&d.name) {
        Some(r) => Ok(r.clone()),
        None => start_ref(&d.path).map(|mut cp| {
            let r = walk(&mut cp, d, quick);
            cache.insert(d.name.clone(), r.clone());
            r
        }),
    };
    let refr = match refr {
        Ok(r) => r,
        Err(e) => {
            return WalkResult {
                equal: 0,
                total: 0,
                diffs: vec![],
                start_error: Some(format!("the {ctl} reference could not be made: {e}")),
            };
        }
    };
    let total = refr.len();
    let mut cp = match start_run(&d.path) {
        Ok(x) => x,
        Err(e) => {
            return WalkResult {
                equal: 0,
                total,
                diffs: vec![],
                start_error: Some(e),
            };
        }
    };
    let got = walk(&mut cp, d, quick);
    let got: std::collections::BTreeMap<&str, &str> =
        got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut equal = 0;
    let mut diffs = Vec::new();
    for (k, v) in &refr {
        match got.get(k.as_str()) {
            Some(g) if g == v => equal += 1,
            Some(g) => diffs.push(format!("{k}: {ctl} [{}] / run [{}]", short(v), short(g))),
            None => diffs.push(format!(
                "{k}: {ctl} [{}] / run [no answer: the walk ended earlier]",
                short(v)
            )),
        }
    }
    WalkResult {
        equal,
        total,
        diffs,
        start_error: None,
    }
}

/// Classify what a refusal did, from a walk result.
pub fn classify(r: &WalkResult) -> String {
    if let Some(e) = &r.start_error {
        return format!("START FAILED: {}", short(e));
    }
    if r.diffs.is_empty() {
        return "no effect on the corpus".into();
    }
    let dead = r
        .diffs
        .iter()
        .find(|d| d.contains("ERR channel") || d.contains("ERR send"));
    if let Some(d) = dead {
        let hang = d.contains("still running")
            || d.contains("temporarily unavailable")
            || d.contains("no answer within");
        return format!(
            "{}: {}",
            if hang {
                "HANG (no answer before the timeout)"
            } else {
                "CRASH or EXIT"
            },
            short(d)
        );
    }
    let errs = r.diffs.iter().filter(|d| d.contains("run [ERR")).count();
    format!(
        "{} of {} answers differ ({} are error answers); first: {}",
        r.diffs.len(),
        r.total,
        errs,
        short(&r.diffs[0])
    )
}

// ------------------------------------------------------------------------------------------------
// Pixel comparison and series
// ------------------------------------------------------------------------------------------------

pub fn diff_measure(a: &[u8], b: &[u8], wa: (u32, u32), wb: (u32, u32), base: &str) -> String {
    if wa != wb {
        return format!("SIZE {}x{} vs {}x{}", wa.0, wa.1, wb.0, wb.1);
    }
    if a == b {
        return "=".to_string();
    }
    let mut px = 0usize;
    let mut maxd = 0u8;
    for (ca, cb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut d = false;
        for k in 0..4 {
            let dd = ca[k].abs_diff(cb[k]);
            if dd > 0 {
                d = true;
                maxd = maxd.max(dd);
            }
        }
        if d {
            px += 1;
        }
    }
    let ink = |v: &[u8]| {
        v.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] != 255 || p[1] != 255 || p[2] != 255)
            .count()
    };
    format!(
        "DIFF {px}/{} px, max {maxd}; non-white px: {base} {} vs this run {}",
        a.len() / 4,
        ink(a),
        ink(b)
    )
}

pub fn pick_pages(n: usize) -> [u32; 3] {
    [0, (n / 2) as u32, (n.saturating_sub(1)) as u32]
}

pub struct Cmp {
    /// (page label, scale, result)
    pub cells: Vec<(String, f32, String)>,
    pub search: Vec<(String, String)>,
    pub error: Option<String>,
}

/// Two children get the same requests on the same document; the parent compares what comes back.
pub struct CmpOpts<'a> {
    pub scales: &'a [(f32, u16)],
    pub queries: &'a [&'a str],
    pub mark: bool,
    pub dump: Option<&'a Path>,
}

/// `a` is the control child (named `base` in the output), `b` the child of `run`; `after_open` runs on `b` after both
/// documents are open and before the first render (Linux: P1a's first render and restrictions).
pub fn compare_peers<P: Peer>(
    a: &mut P,
    b: &mut P,
    doc: &Path,
    base: &str,
    run: &str,
    o: &CmpOpts<'_>,
    after_open: &mut dyn FnMut(&mut P) -> Result<(), String>,
) -> Cmp {
    let (scales, queries, dump) = (o.scales, o.queries, o.dump);
    let mut out = Cmp {
        cells: Vec::new(),
        search: Vec::new(),
        error: None,
    };
    let mut go = || -> Result<(), String> {
        let (_, sizes) = a.open()?;
        let (_, sizes_b) = b.open()?;
        if sizes != sizes_b {
            out.search
                .push(("page sizes".into(), "DIFFER between the runs".into()));
        }
        after_open(b)?;
        for (pi, label) in pick_pages(sizes.len())
            .into_iter()
            .zip(["first", "middle", "last"])
        {
            for &(s, bucket) in scales {
                let (_, _, wa, ha, da) = a.render(pi, bucket, FMT_RAW)?;
                let (_, _, wb, hb, db) = b.render(pi, bucket, FMT_RAW)?;
                if let Some(dir) = dump
                    && pi == 0
                    && bucket == 100
                {
                    let stem = doc
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    for (who, wd, ht, d) in [(base, wa, ha, &da), (run, wb, hb, &db)] {
                        if let Ok(png) = encode_png(d, wd, ht) {
                            let _ =
                                fs::write(dir.join(format!("{stem}-{who}-first-page.png")), png);
                        }
                    }
                }
                out.cells.push((
                    format!("{label} (p{})", pi + 1),
                    s,
                    diff_measure(&da, &db, (wa, ha), (wb, hb), base),
                ));
            }
        }
        for q in queries {
            let (_, ta, pa) = a.search(q)?;
            let (_, tb, pb) = b.search(q)?;
            out.search.push((
                format!("search \"{q}\""),
                if (ta, &pa) == (tb, &pb) {
                    format!("equal ({ta} matches on {} pages)", pa.len())
                } else {
                    format!(
                        "DIFFER: {base} {ta} on {} pages, {run} {tb} on {} pages",
                        pa.len(),
                        pb.len()
                    )
                },
            ));
        }
        Ok(())
    };
    if let Err(e) = go() {
        out.error = Some(e);
    }
    out
}

pub fn pct(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    let med = if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    };
    (med, v[0], v[n - 1])
}

/// One uncounted warm-up, then up to REPEATS timed runs (3 if a single run takes over 2 s); one line per metric.
/// `f(i)` returns one value per metric name; names ending `_bytes` are sizes, all others milliseconds.
pub fn run_series(
    label: &str,
    names: &[&str],
    mut f: impl FnMut(usize) -> Result<Vec<f64>, String>,
) {
    let l0 = loadavg();
    let t = Instant::now();
    if let Err(e) = f(usize::MAX) {
        println!("{label}: ERROR in the warm-up: {e}");
        return;
    }
    let one = t.elapsed().as_secs_f64();
    let n = if one > 2.0 { 3 } else { REPEATS };
    let mut cols: Vec<Vec<f64>> = vec![Vec::new(); names.len()];
    for i in 0..n {
        match f(i) {
            Ok(v) => {
                for (c, x) in cols.iter_mut().zip(v) {
                    c.push(x);
                }
            }
            Err(e) => {
                println!("{label}: ERROR in run {i}: {e}");
                return;
            }
        }
    }
    for (name, col) in names.iter().zip(cols.iter_mut()) {
        let (med, lo, hi) = pct(col);
        if name.ends_with("_bytes") {
            println!("{label} / {name}, n={n}, median {med:.0}, min {lo:.0}, max {hi:.0}");
        } else {
            println!("{label} / {name}, n={n}, median_ms {med:.2}, min_ms {lo:.2}, max_ms {hi:.2}");
        }
    }
    println!("{label} / load average {l0} -> {}", loadavg());
}

pub fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

/// The cost series for one configuration of a child, same series and labels on every system. `start` starts a fresh
/// child that has been handed the document; `mem` prints the memory line of the system.
pub fn cost_series<P: Peer>(
    tag: &str,
    d100: &Path,
    d1000: &Path,
    start: &dyn Fn(&Path) -> Result<P, String>,
    mem: &dyn Fn(&mut P, &str),
) {
    // document open: a fresh child per sample (the document is handed at start); only Open -> answer is timed
    for (name, doc) in [("text-100", d100), ("text-1000", d1000)] {
        run_series(
            &format!("open {name} {tag}"),
            &["open_request_to_answer_ms", "open_inside_child_ms"],
            |_| {
                let mut cp = start(doc)?;
                let t = Instant::now();
                let (ns, _) = cp.open()?;
                Ok(vec![t.elapsed().as_secs_f64() * 1e3, ms(ns)])
            },
        );
    }
    // per-tile round trip: text-100, pages cycled so that no page is rendered twice in a row
    let mut cp = match start(d100) {
        Ok(x) => x,
        Err(e) => {
            println!("{tag}: ERROR {e}");
            return;
        }
    };
    let pages = match cp.open() {
        Ok((_, s)) => s.len() as u32,
        Err(e) => {
            println!("{tag}: ERROR {e}");
            return;
        }
    };
    for &(s, bucket) in &SCALES {
        for (fmt_name, fmt) in [
            ("raw pixels", FMT_RAW),
            ("PNG made in the child", FMT_PNG),
            ("PNG made in the parent", FMT_RAW),
        ] {
            let parent_png = fmt_name.contains("parent");
            run_series(
                &format!("tile scale {s} {tag}, {fmt_name}"),
                &[
                    "request_to_usable_ms",
                    "render_in_child_ms",
                    "encode_ms",
                    "channel_bytes",
                ],
                |i| {
                    let page = if i == usize::MAX {
                        0
                    } else {
                        ((i * 7 + 3) as u32) % pages
                    };
                    let t = Instant::now();
                    let (rn, en, iw, ih, data) = cp.render(page, bucket, fmt)?;
                    let mut enc = ms(en);
                    let bytes = data.len();
                    if parent_png {
                        let t2 = Instant::now();
                        let p = encode_png(&data, iw, ih)?;
                        enc = t2.elapsed().as_secs_f64() * 1e3;
                        let _ = p.len();
                    }
                    Ok(vec![
                        t.elapsed().as_secs_f64() * 1e3,
                        ms(rn),
                        enc,
                        bytes as f64,
                    ])
                },
            );
        }
    }
    // search on the same child after the tile series (a warm process), then on fresh children
    run_series(
        &format!(
            "search text-100 {tag} after the tile series, same child (one reply with all pages)"
        ),
        &["request_to_answer_ms", "search_inside_child_ms"],
        |_| {
            let t = Instant::now();
            let (ns, _, _) = cp.search("alpha")?;
            Ok(vec![t.elapsed().as_secs_f64() * 1e3, ms(ns)])
        },
    );
    drop(cp);
    for (name, doc) in [("text-100", d100), ("text-1000", d1000)] {
        if let Ok(mut cp) = start(doc) {
            if cp.open().is_err() {
                continue;
            }
            run_series(
                &format!("search {name} {tag} (one reply with all pages)"),
                &["request_to_answer_ms", "search_inside_child_ms"],
                |_| {
                    let t = Instant::now();
                    let (ns, _, _) = cp.search("alpha")?;
                    Ok(vec![t.elapsed().as_secs_f64() * 1e3, ms(ns)])
                },
            );
        }
    }
    // memory after open and after 20 renders
    if let Ok(mut cp) = start(d100) {
        mem(&mut cp, "after start");
        if cp.open().is_ok() {
            mem(&mut cp, "after open (text-100)");
            for i in 0..20u32 {
                let _ = cp.render((i * 7 + 3) % 100, 100, FMT_RAW);
            }
            mem(&mut cp, "after 20 renders at scale 1.0");
        }
    }
}

/// The in-process baseline: PDFium inside the calling process, same open/render/search code, same series and labels
/// as the child's. `mem` prints one memory line of the system.
pub fn inproc_series(pdfium: &Pdfium, dir: &Path, mem: &dyn Fn(&str)) -> Result<(), String> {
    let tag = "in-process";
    let open_doc = |name: &str| -> Result<(Doc<'_>, Sizes, f64), String> {
        let f = File::open(dir.join(format!("{name}.pdf"))).map_err(|e| e.to_string())?;
        let t = Instant::now();
        let (d, s) = open_core(pdfium, f)?;
        Ok((d, s, t.elapsed().as_secs_f64() * 1e3))
    };
    for name in ["text-100", "text-1000"] {
        run_series(
            &format!("open {name} {tag}"),
            &["open_request_to_answer_ms", "open_inside_child_ms"],
            |_| {
                let (_d, _s, t) = open_doc(name)?;
                Ok(vec![t, t])
            },
        );
    }
    let (doc100, sizes, _) = open_doc("text-100")?;
    let pages = sizes.len() as u32;
    for &(s, bucket) in &SCALES {
        run_series(
            &format!("tile scale {s} {tag}, PNG made in the process"),
            &[
                "request_to_usable_ms",
                "render_in_child_ms",
                "encode_ms",
                "channel_bytes",
            ],
            |i| {
                let page = if i == usize::MAX {
                    0
                } else {
                    ((i * 7 + 3) as u32) % pages
                };
                let t = Instant::now();
                let (iw, ih, rgba, rn) = render_core(&doc100, page, bucket)?;
                let t2 = Instant::now();
                let p = encode_png(&rgba, iw, ih)?;
                let enc = t2.elapsed().as_secs_f64() * 1e3;
                Ok(vec![
                    t.elapsed().as_secs_f64() * 1e3,
                    ms(rn),
                    enc,
                    p.len() as f64,
                ])
            },
        );
    }
    for name in ["text-100", "text-1000"] {
        if let Ok((d, _, _)) = open_doc(name) {
            run_series(
                &format!("search {name} {tag} (one reply with all pages)"),
                &["request_to_answer_ms", "search_inside_child_ms"],
                |_| {
                    let t = Instant::now();
                    let (_, _, ns) = search_core(&d, "alpha")?;
                    Ok(vec![t.elapsed().as_secs_f64() * 1e3, ms(ns)])
                },
            );
        }
    }
    mem("after open (text-100) and the series above");
    // 20 renders at scale 1.0 on a fresh open, measured against the process as it is now
    for i in 0..20u32 {
        let _ = render_core(&doc100, (i * 7 + 3) % 100, 100);
    }
    mem("after 20 more renders at scale 1.0");
    Ok(())
}

/// A copy of a font file in which every occurrence of the name `from` (ASCII, and UTF-16 big endian as the name table
/// holds it) is replaced by `to` of the same length: a font that exists nowhere else on the machine. None when the
/// names differ in length or the name does not occur.
pub fn patch_font_name(bytes: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    if from.is_empty() || from.len() != to.len() {
        return None;
    }
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let mut out = bytes.to_vec();
    let mut hits = 0usize;
    for (f, t) in [
        (from.as_bytes().to_vec(), to.as_bytes().to_vec()),
        (utf16(from), utf16(to)),
    ] {
        let mut i = 0;
        while i + f.len() <= out.len() {
            if out[i..i + f.len()] == f[..] {
                out[i..i + f.len()].copy_from_slice(&t);
                hits += 1;
                i += f.len();
            } else {
                i += 1;
            }
        }
    }
    (hits > 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_name_patch_replaces_ascii_and_utf16() {
        let mut b = b"xxArialyy".to_vec();
        b.extend_from_slice(&[0, b'A', 0, b'r', 0, b'i', 0, b'a', 0, b'l']);
        let p = patch_font_name(&b, "Arial", "Arzal").unwrap();
        assert_eq!(&p[..9], b"xxArzalyy");
        assert_eq!(&p[9..], &[0, b'A', 0, b'r', 0, b'z', 0, b'a', 0, b'l']);
        assert_eq!(p.len(), b.len());
    }

    #[test]
    fn font_name_patch_refuses_other_lengths_and_missing_names() {
        assert!(patch_font_name(b"Arial", "Arial", "Ari").is_none());
        assert!(patch_font_name(b"nothing", "Arial", "Arzal").is_none());
        assert!(patch_font_name(b"Arial", "", "").is_none());
    }

    #[test]
    fn frames_round_trip() {
        let mut v = Vec::new();
        write_frame2(&mut v, &[A_TEXT, b'h'], b"i").unwrap();
        let f = read_frame(&mut &v[..], 100).unwrap();
        assert!(matches!(decode(&f), Some(Reply::Text(t)) if t == "hi"));
        assert!(
            read_frame(&mut &v[..], 2).is_err(),
            "a frame over the bound is refused"
        );
    }

    #[test]
    fn password_fixture_value_is_the_documented_one() {
        assert_eq!(FIXTURE_PASSWORD, "pdf-tile-viewer-test");
    }
}
