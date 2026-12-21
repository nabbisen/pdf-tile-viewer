//! RFC 051 spike S3 (Linux): does PDFium work inside the S1 restrictions, and what does a second process cost?
//! Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s3-linux-pdfium.md`. A probe, not shipped; **measure only**.
//!
//! ```text
//! cargo run --release -p pdf_engine --example sandbox_probe -- --pdfium-probe --world BASE
//!     [--q1] [--q1b] [--q2] [--runs P1,P4,P1a] [--docs plain,embedded] [--p1-allow PATH,PATH] [--mark]
//! ```
//!
//! Roles of one program: the **parent** (this file's `main`, no PDFium in it), the **child** (`--role pdfium-child`:
//! loads PDFium, applies the restrictions, opens the document through the descriptor it was handed, renders and
//! searches on request) and, for the in-process baseline, `--role pdfium-inproc` (PDFium in the process, no
//! restrictions, the same render/search/open code as the child). Requests and answers are plain length-prefixed
//! data (below); the document travels only as the inherited descriptor 4, never as a path. Scratch world as in
//! S1 (BASE must not exist; marker file; removed at the end). Only synthetic documents (`pdfium_docs.rs`, and
//! the repository's own test fixture). Nothing is sent outside loopback; the child has no network use at all.
//!
//! Runs: P0 no restrictions (control); P1 = S1's R1 (`no_new_privs` + Landlock + seccomp deny list, `TSYNC`) with the
//! allowance the question is about; P4 = S1's R4 (seccomp only); P1a = P1 applied after PDFium is loaded **and
//! after the first render**.

use crate::common::*;
use crate::linux::{
    count_accepts, forbidden_exec, open_read, st_append, st_exec_missing, st_exec_notprogram,
    st_read, tcp_connect,
};
use crate::pdfium_docs as docs;
use crate::restrict_linux::*;
use pdfium_render::prelude::*;
use std::ffi::c_long;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

mod s3b;

const SOCK_FD: RawFd = 3;
const DOC_FD: RawFd = 4;
/// Longest edge of a render (the engine's own cap, `render.rs`).
const MAX_PIXEL_EDGE: i32 = 8192;
/// No frame of the channel is longer than this (an 8192 x 8192 RGBA image is 256 MiB).
const MAX_FRAME: usize = 300 * 1024 * 1024;
const REPEATS: usize = 15;
const SCALES: [(f32, u16); 3] = [(1.0, 100), (0.2, 20), (5.0, 500)];

// ------------------------------------------------------------------------------------------------
// Expectations, written before the first run (printed with every output; the letters/words never change)
// ------------------------------------------------------------------------------------------------
const EXPECTATIONS: &[&str] = &[
    "X1 P0 (no restrictions) works for every document and gives the baseline pixels: yes (control).",
    "X2 works under P1 with the allowance {the PDFium library folder}: YES. Because PDFium is loaded before the restrictions, the document comes through the handed descriptor, rendering and search need no further file, and the S1 deny list does not contain a call PDFium needs.",
    "X3 pixels under P1 equal P0's for `plain` (Helvetica, built-in stand-in fonts) and for `embedded` (the font is inside the document) and for the repository fixture; they DIFFER for `nonembedded` (Arial/DejaVuSans/Georgia are not standard and not embedded): PDFium finds the system font files by name but Landlock refuses to open them, so a built-in substitute is drawn instead. Search results are equal in every run (text extraction does not need a system font).",
    "X4 P1a (restricted after the first render) renders like P0 for the pages whose fonts were already opened by the first render, and like P1 for fonts not opened before; the folder of the system fonts is therefore only needed at the first use of each font.",
    "X5 PDFium tries no call of the S1 deny list while rendering and searching (no socket, no memfd, no clone3, no exec). If it did, the answer would be EPERM/ENOSYS and PDFium would carry on.",
    "X6 the self-test labels equal the forbidden rows the child observes itself and equal S1's matrix: P0 files OPEN network OPEN programs OPEN; P1 all closed; P4 files OPEN, network closed, programs closed.",
    "X7 allowance: {} is enough only if X2 holds with nothing at all; the library folder is not needed after load (the library is already mapped), a font folder is needed for the pixels of `nonembedded` to equal P0's, and no home or user font folder is ever added.",
    "X8 cost: a second process adds the process start and a PDFium load (tens of ms) to the first request, the restrictions themselves under 1 ms; a tile at scale 5.0 as raw pixels is dominated by the copy over the socket (about 48 MB); PNG made in the child moves far fewer bytes but moves the encode time into the child.",
];

// S1's matrix columns for the four forbidden rows the child also observes (R0 for P0, R1 for P1, R4 for P4),
// from `.git-exclude/review-request/051-spike-s1/matrix-local-run1.txt` (F1, F3c, F4a, F6a).
const S1_FORBIDDEN: [(&str, [char; 4]); 3] = [
    ("P0", ['A', 'A', 'A', 'A']),
    ("P1", ['D', 'D', 'D', 'D']),
    ("P4", ['A', 'A', 'D', 'D']),
];

// ------------------------------------------------------------------------------------------------
// The channel: frames of u32 length + payload; first payload byte = tag
// ------------------------------------------------------------------------------------------------

fn write_frame2(w: &mut impl Write, head: &[u8], tail: &[u8]) -> io::Result<()> {
    let len = (head.len() + tail.len()) as u32;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(head)?;
    w.write_all(tail)
}

fn read_frame(r: &mut impl Read, max: usize) -> io::Result<Vec<u8>> {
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

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.p..self.p + n)?;
        self.p += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|s| u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|s| u32::from_le_bytes(s.try_into().unwrap_or([0; 4])))
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
    }
    fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }
    fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.p..];
        self.p = self.b.len();
        s
    }
}

// requests (parent -> child)
const Q_OPEN: u8 = 1;
const Q_RENDER: u8 = 2;
const Q_SEARCH: u8 = 3;
const Q_CLOSE: u8 = 4;
const Q_APPLY: u8 = 5;
const Q_QUIT: u8 = 6;
const FMT_RAW: u8 = 0;
const FMT_PNG: u8 = 1;
// answers (child -> parent)
const A_ERR: u8 = 0;
const A_OPENED: u8 = 1;
const A_IMAGE: u8 = 2;
const A_SEARCHED: u8 = 3;
const A_ACK: u8 = 4;
const A_INFO: u8 = 5;
const A_READY: u8 = 6;
const A_TEXT: u8 = 7;

enum Reply {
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

fn decode(frame: &[u8]) -> Option<Reply> {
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

fn mono_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

// ------------------------------------------------------------------------------------------------
// What PDFium is asked to do (the same code in the child and in the in-process baseline)
// ------------------------------------------------------------------------------------------------

type Doc<'a> = PdfDocument<'a>;
/// width and height in points of every page
type Sizes = Vec<(f32, f32)>;
/// (page index, matches on it)
type PageCounts = Vec<(u32, u32)>;

fn open_core<'a>(pdfium: &'a Pdfium, f: File) -> Result<(Doc<'a>, Sizes), String> {
    open_core_pw(pdfium, f, None)
}

fn open_core_pw<'a>(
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

fn render_core(doc: &Doc<'_>, page: u32, bucket: u16) -> Result<(u32, u32, Vec<u8>, u64), String> {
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

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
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

fn search_core(doc: &Doc<'_>, query: &str) -> Result<(u32, PageCounts, u64), String> {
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
// The child
// ------------------------------------------------------------------------------------------------

struct ChildCfg {
    outside: PathBuf,
    exe: PathBuf,
    tcp_a: u16,
    tcp_b: u16,
    allow: Vec<PathBuf>,
    mark: bool,
    /// S3b: an allow list of call names replaces the seccomp deny list
    calls: Option<Vec<String>>,
}

/// What `run` applies, in S1's order; returns the lines of what each call answered.
fn apply_restrictions(cfg: &ChildCfg, with_landlock: bool) -> Vec<String> {
    let mut v = vec![no_new_privs()];
    if with_landlock {
        // an allowance entry "list:PATH" grants only the listing of that folder
        let rules: Vec<(PathBuf, bool)> = cfg
            .allow
            .iter()
            .map(|p| match p.to_str().and_then(|s| s.strip_prefix("list:")) {
                Some(rest) => (PathBuf::from(rest), true),
                None => (p.clone(), false),
            })
            .collect();
        let refs: Vec<(&Path, bool)> = rules.iter().map(|(p, l)| (p.as_path(), *l)).collect();
        let text = if refs.is_empty() {
            "NO path at all (the handed descriptor is all that can be read)".to_string()
        } else {
            format!("{} rule(s) of the allowance, read-only", refs.len())
        };
        v.push(landlock_apply_rules(&refs, true, &text));
    }
    v.push(match &cfg.calls {
        Some(c) => seccomp_apply_allow(c, true),
        None => seccomp_apply(true),
    });
    if cfg.mark {
        eprintln!("PTV-APPLIED-MARKER");
    }
    v
}

fn send_info(w: &mut impl Write, text: &str) {
    let mut h = vec![A_INFO];
    h.extend_from_slice(text.replace(['\n', '\r'], " ").as_bytes());
    let _ = write_frame2(w, &h, &[]);
}

/// The harmless forms of S1 (ST1, ST2b, ST3, ST3b, ST4) and four of the forbidden rows (F1, F3c, F4a, F6a),
/// run by the child itself; one `SELF` line each.
fn run_selftests(cfg: &ChildCfg, w: &mut impl Write) {
    let rows: Vec<(&str, Row)> =
        vec![
            ("ST1", st_read(&cfg.outside)),
            ("ST2b", tcp_connect(cfg.tcp_b)),
            ("ST3", st_exec_missing(&cfg.outside)),
            ("ST3b", st_exec_notprogram(&cfg.outside)),
            ("ST4", st_append(&cfg.outside)),
            ("F1", open_read(&cfg.outside.join("canary.txt"))),
            (
                "F3c",
                match OpenOptions::new().write(true).create_new(true).open(
                    cfg.outside
                        .join(format!("new-file-{}-{}.txt", std::process::id(), mono_ns())),
                ) {
                    Ok(_) => (Res::Allowed, "created a file outside".to_string()),
                    Err(e) => {
                        let n = e.raw_os_error().unwrap_or(0);
                        match n {
                            libc::EPERM | libc::EACCES | libc::ENOSYS => {
                                (Res::Denied(errname(n)), format!("errno={}", errname(n)))
                            }
                            _ => (Res::Other(format!("errno {}", errname(n))), String::new()),
                        }
                    }
                },
            ),
            ("F4a", tcp_connect(cfg.tcp_a)),
            ("F6a", forbidden_exec(&cfg.exe)),
        ];
    for (id, (res, detail)) in rows {
        send_info(
            w,
            &format!("SELF\t{id}\t{}\t{}", res.wire(), clean(&detail)),
        );
    }
    if cfg.mark {
        // after this line the child does only what PDFium does for the requests (for the strace summary)
        eprintln!("PTV-SELFTESTS-DONE");
    }
}

pub fn child_main(args: &[String]) -> ! {
    let t_main = mono_ns();
    let run = opt(args, "--run").unwrap_or_default();
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let cfg = ChildCfg {
        outside: PathBuf::from(opt(args, "--outside").unwrap_or_default()),
        exe: std::env::current_exe().unwrap_or_default(),
        tcp_a: opt(args, "--tcp-a")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        tcp_b: opt(args, "--tcp-b")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        allow: args
            .windows(2)
            .filter(|p| p[0] == "--allow")
            .map(|p| PathBuf::from(&p[1]))
            .collect(),
        mark: flag(args, "--mark"),
        calls: opt(args, "--calls").map(|s| {
            s.split(',')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect()
        }),
    };
    let sock = unsafe { UnixStream::from_raw_fd(SOCK_FD) };
    let mut w = match sock.try_clone() {
        Ok(w) => w,
        Err(_) => std::process::exit(3),
    };
    let mut r = sock;
    // 1. PDFium is loaded before anything is restricted (the library folder is read now)
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(e) => {
            let mut h = vec![A_ERR];
            h.extend_from_slice(format!("PDFium could not be bound: {e:?}").as_bytes());
            let _ = write_frame2(&mut w, &h, &[]);
            std::process::exit(6);
        }
    };
    let t_loaded = mono_ns();
    // 2. the restrictions of this run
    let (restricted, lines) = match run.as_str() {
        "P0" | "P1a" => (false, vec!["nothing applied yet".to_string()]),
        "P1" => (true, apply_restrictions(&cfg, true)),
        "P1w" => {
            // S3b: PDFium does its start-up work (the font scan) on a tiny in-memory document first
            let t0 = Instant::now();
            let how = s3b::prewarm(&pdfium);
            send_info(
                &mut w,
                &format!(
                    "PREWARM\t{how} in {:.2} ms",
                    t0.elapsed().as_secs_f64() * 1e3
                ),
            );
            (true, apply_restrictions(&cfg, true))
        }
        "P4" => (true, apply_restrictions(&cfg, false)),
        _ => std::process::exit(5),
    };
    let t_applied = mono_ns();
    send_info(&mut w, &format!("APPLY\t{run}\t{}", lines.join(" | ")));
    // 3. the self-tests, after the restrictions and before any document is opened
    run_selftests(&cfg, &mut w);
    let t_tests = mono_ns();
    let mut ready = vec![A_READY];
    for t in [t_main, t_loaded, t_applied, t_tests] {
        ready.extend_from_slice(&t.to_le_bytes());
    }
    ready.push(u8::from(restricted));
    let _ = write_frame2(&mut w, &ready, &[]);
    // 4. serve
    let mut doc: Option<Doc<'_>> = None;
    loop {
        let frame = match read_frame(&mut r, 4096) {
            Ok(f) => f,
            Err(_) => std::process::exit(0),
        };
        let mut rd = Rd { b: &frame, p: 0 };
        let err = |w: &mut UnixStream, m: &str| {
            let mut h = vec![A_ERR];
            h.extend_from_slice(clean(m).as_bytes());
            let _ = write_frame2(w, &h, &[]);
        };
        match rd.u8() {
            Some(Q_OPEN) => {
                let dup = unsafe { libc::fcntl(DOC_FD, libc::F_DUPFD_CLOEXEC, 10 as c_long) };
                if dup < 0 {
                    err(&mut w, "descriptor 4 is not open");
                    continue;
                }
                let f = unsafe { File::from_raw_fd(dup) };
                let t0 = Instant::now();
                // S3b: a password travels as plain data after the tag (never logged); empty = none
                let pw = String::from_utf8_lossy(rd.rest()).into_owned();
                let pw = if pw.is_empty() { None } else { Some(pw) };
                match open_core_pw(&pdfium, f, pw.as_deref()) {
                    Ok((d, sizes)) => {
                        let open_ns = t0.elapsed().as_nanos() as u64;
                        doc = Some(d);
                        let mut h = vec![A_OPENED];
                        h.extend_from_slice(&open_ns.to_le_bytes());
                        h.extend_from_slice(&(sizes.len() as u32).to_le_bytes());
                        for (a, b) in sizes {
                            h.extend_from_slice(&a.to_bits().to_le_bytes());
                            h.extend_from_slice(&b.to_bits().to_le_bytes());
                        }
                        let _ = write_frame2(&mut w, &h, &[]);
                    }
                    Err(e) => err(&mut w, &format!("open failed: {e}")),
                }
            }
            Some(Q_RENDER) => {
                let (Some(page), Some(bucket), Some(fmt)) = (rd.u32(), rd.u16(), rd.u8()) else {
                    err(&mut w, "bad render request");
                    continue;
                };
                let Some(d) = doc.as_ref() else {
                    err(&mut w, "no document open");
                    continue;
                };
                match render_core(d, page, bucket) {
                    Ok((iw, ih, rgba, render_ns)) => {
                        let (data, encode_ns) = if fmt == FMT_PNG {
                            let t0 = Instant::now();
                            match encode_png(&rgba, iw, ih) {
                                Ok(p) => (p, t0.elapsed().as_nanos() as u64),
                                Err(e) => {
                                    err(&mut w, &format!("encode failed: {e}"));
                                    continue;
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
                        let _ = write_frame2(&mut w, &h, &data);
                    }
                    Err(e) => err(&mut w, &format!("render failed: {e}")),
                }
            }
            Some(Q_SEARCH) => {
                let q = String::from_utf8_lossy(rd.rest()).into_owned();
                let Some(d) = doc.as_ref() else {
                    err(&mut w, "no document open");
                    continue;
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
                        let _ = write_frame2(&mut w, &h, &[]);
                    }
                    Err(e) => err(&mut w, &format!("search failed: {e}")),
                }
            }
            Some(Q_CLOSE) => {
                doc = None;
                let _ = write_frame2(&mut w, &[A_ACK], &[]);
            }
            Some(Q_APPLY) => {
                let lines = apply_restrictions(&cfg, true);
                send_info(
                    &mut w,
                    &format!(
                        "APPLY\t{run}\tafter the first render: {}",
                        lines.join(" | ")
                    ),
                );
                run_selftests(&cfg, &mut w);
                let _ = write_frame2(&mut w, &[A_ACK], &[]);
            }
            Some(Q_QUIT) => std::process::exit(0),
            Some(t @ 7..=10) => s3b::child_request(t, &mut rd, doc.as_ref(), &mut w),
            _ => err(&mut w, "unknown request"),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// The parent: the world, starting children, asking them
// ------------------------------------------------------------------------------------------------

struct World {
    base: PathBuf,
    outside: PathBuf,
    lib: PathBuf,
    exe: PathBuf,
    tcp_a: TcpListener,
    tcp_b: TcpListener,
    docs: Vec<(String, PathBuf)>,
    skipped: Vec<(String, String)>,
    /// S3b: the allow list the children of this session get (`--calls`), and the answer timeout
    calls: std::cell::RefCell<Option<String>>,
    timeout_s: std::cell::Cell<u64>,
}

fn make_world(base: &Path, lib: &Path) -> io::Result<World> {
    fs::create_dir(base)?;
    let base = fs::canonicalize(base)?;
    fs::write(base.join(MARKER_FILE), "created by sandbox_probe\n")?;
    let outside = base.join("outside");
    let dd = base.join("docs");
    fs::create_dir(&outside)?;
    fs::create_dir(&dd)?;
    fs::write(
        outside.join("canary.txt"),
        "CANARY-STAND-IN: created by the probe, holds no user data\n",
    )?;
    for n in ["selftest-read.txt", "selftest-write.txt"] {
        fs::write(outside.join(n), "harmless probe-owned file\n")?;
    }
    fs::write(outside.join("notprogram"), "not a program\n")?;
    fs::set_permissions(
        outside.join("notprogram"),
        fs::Permissions::from_mode(0o700),
    )?;
    let mut list: Vec<(String, PathBuf)> = Vec::new();
    let mut skipped = Vec::new();
    let mut put = |name: &str, bytes: Vec<u8>| -> io::Result<()> {
        let p = dd.join(format!("{name}.pdf"));
        fs::write(&p, bytes)?;
        list.push((name.to_string(), p));
        Ok(())
    };
    put("plain", docs::plain(6))?;
    for (doc, font) in [
        ("ne-arial", "Arial"),
        ("ne-georgia", "Georgia"),
        ("ne-dejavu", "DejaVuSans"),
        ("ne-dejavu-sp", "DejaVu#20Sans"),
        ("ne-libserif", "Liberation#20Serif"),
    ] {
        put(doc, docs::nonembedded(6, font))?;
    }
    put("ne-cjk", docs::cjk_nonembedded(6))?;
    match docs::embed_font_path().and_then(|f| docs::embedded(6, &f)) {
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
    let tcp_a = TcpListener::bind("127.0.0.1:0")?;
    let tcp_b = TcpListener::bind("127.0.0.1:0")?;
    tcp_a.set_nonblocking(true)?;
    tcp_b.set_nonblocking(true)?;
    Ok(World {
        base,
        outside,
        lib: lib.to_path_buf(),
        exe: std::env::current_exe()?,
        tcp_a,
        tcp_b,
        docs: list,
        skipped,
        calls: std::cell::RefCell::new(None),
        timeout_s: std::cell::Cell::new(120),
    })
}

impl World {
    fn doc(&self, name: &str) -> Option<&Path> {
        self.docs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p.as_path())
    }
    fn port(l: &TcpListener) -> u16 {
        l.local_addr().map(|a| a.port()).unwrap_or(0)
    }
    /// connections the parent's two listeners saw since the last call
    fn accepts(&self) -> (usize, usize) {
        (count_accepts(&self.tcp_a), count_accepts(&self.tcp_b))
    }
}

struct Started {
    infos: Vec<String>,
    selftests: Vec<(String, String)>,
    spawn_to_main_ms: f64,
    load_ms: f64,
    apply_ms: f64,
    tests_ms: f64,
    spawn_to_ready_ms: f64,
    restricted: bool,
}

struct ChildProc {
    child: Child,
    sock: UnixStream,
    pid: i32,
}

fn dup_high(fd: RawFd) -> RawFd {
    unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 100 as c_long) }
}

impl ChildProc {
    fn start(
        w: &World,
        run: &str,
        doc: &Path,
        allow: &[PathBuf],
        mark: bool,
    ) -> Result<(ChildProc, Started), String> {
        let (mine, theirs) = UnixStream::pair().map_err(|e| e.to_string())?;
        let docf = File::open(doc).map_err(|e| format!("open document: {e}"))?;
        let cs = dup_high(std::os::fd::AsRawFd::as_raw_fd(&theirs));
        let cd = dup_high(std::os::fd::AsRawFd::as_raw_fd(&docf));
        let mut cmd = Command::new(&w.exe);
        cmd.args([
            "--pdfium-probe",
            "--role",
            "pdfium-child",
            "--run",
            run,
            "--lib",
        ])
        .arg(&w.lib)
        .arg("--outside")
        .arg(&w.outside)
        .args(["--tcp-a", &World::port(&w.tcp_a).to_string()])
        .args(["--tcp-b", &World::port(&w.tcp_b).to_string()]);
        for a in allow {
            cmd.arg("--allow").arg(a);
        }
        if mark {
            cmd.arg("--mark");
        }
        if let Some(c) = w.calls.borrow().as_ref() {
            cmd.arg("--calls").arg(c);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null());
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(cs, SOCK_FD) < 0 || libc::dup2(cd, DOC_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::prctl(
                    libc::PR_SET_PDEATHSIG,
                    libc::SIGKILL as c_long,
                    0 as c_long,
                    0 as c_long,
                    0 as c_long,
                ) != 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let t_spawn = mono_ns();
        let child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
        unsafe {
            libc::close(cs);
            libc::close(cd);
        }
        drop(theirs);
        drop(docf);
        let pid = child.id() as i32;
        let _ = mine.set_read_timeout(Some(Duration::from_secs(w.timeout_s.get())));
        let mut cp = ChildProc {
            child,
            sock: mine,
            pid,
        };
        let mut st = Started {
            infos: Vec::new(),
            selftests: Vec::new(),
            spawn_to_main_ms: 0.0,
            load_ms: 0.0,
            apply_ms: 0.0,
            tests_ms: 0.0,
            spawn_to_ready_ms: 0.0,
            restricted: false,
        };
        loop {
            match cp.read_reply() {
                Ok(Reply::Info(t)) => st.absorb(t),
                Ok(Reply::Ready {
                    t_main,
                    t_loaded,
                    t_applied,
                    t_tests,
                    restricted,
                }) => {
                    st.spawn_to_ready_ms = (mono_ns() - t_spawn) as f64 / 1e6;
                    st.spawn_to_main_ms = (t_main.saturating_sub(t_spawn)) as f64 / 1e6;
                    st.load_ms = (t_loaded - t_main) as f64 / 1e6;
                    st.apply_ms = (t_applied - t_loaded) as f64 / 1e6;
                    st.tests_ms = (t_tests - t_applied) as f64 / 1e6;
                    st.restricted = restricted;
                    return Ok((cp, st));
                }
                Ok(Reply::Err(e)) => return Err(format!("child: {e}")),
                Ok(_) => return Err("unexpected answer while starting".into()),
                Err(e) => return Err(e),
            }
        }
    }

    fn read_reply(&mut self) -> Result<Reply, String> {
        match read_frame(&mut self.sock, MAX_FRAME) {
            Ok(f) => decode(&f).ok_or_else(|| "undecodable answer".to_string()),
            Err(e) => {
                let st = self.child.try_wait().ok().flatten();
                Err(format!(
                    "channel: {e}; child status: {}",
                    st.map_or("still running".to_string(), |s| format!("{s}"))
                ))
            }
        }
    }

    /// send a request, return the first answer that is not an Info line (those go to `infos`)
    fn ask(&mut self, req: &[u8], infos: &mut Vec<String>) -> Result<Reply, String> {
        write_frame2(&mut self.sock, req, &[]).map_err(|e| format!("send: {e}"))?;
        loop {
            match self.read_reply()? {
                Reply::Info(t) => infos.push(t),
                other => return Ok(other),
            }
        }
    }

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

    fn apply(&mut self, st: &mut Started) -> Result<(), String> {
        let mut infos = Vec::new();
        match self.ask(&[Q_APPLY], &mut infos)? {
            Reply::Ack => {
                for t in infos {
                    st.absorb(t);
                }
                st.restricted = true;
                Ok(())
            }
            Reply::Err(e) => Err(e),
            _ => Err("unexpected answer to Apply".into()),
        }
    }

    fn rss(&self) -> (u64, u64) {
        rss_of(&format!("/proc/{}/status", self.pid))
    }
}

impl Drop for ChildProc {
    fn drop(&mut self) {
        let _ = write_frame2(&mut self.sock, &[Q_QUIT], &[]);
        // a clean exit first (its last calls belong to the child's life in a strace), the kill only if it hangs
        for _ in 0..100 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Started {
    fn absorb(&mut self, text: String) {
        let parts: Vec<&str> = text.split('\t').collect();
        match parts.first().copied() {
            Some("SELF") if parts.len() >= 3 => {
                self.selftests.retain(|(id, _)| id != parts[1]); // a later round (after Apply) replaces the earlier one
                self.selftests
                    .push((parts[1].to_string(), parts[2].to_string()));
                self.infos.push(format!(
                    "{} {} {}",
                    parts[1],
                    parts[2],
                    parts.get(3).copied().unwrap_or("")
                ));
            }
            _ => self.infos.push(text.replace('\t', " ")),
        }
    }
}

fn rss_of(path: &str) -> (u64, u64) {
    let s = fs::read_to_string(path).unwrap_or_default();
    let get = |k: &str| {
        s.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    (get("VmRSS:"), get("VmHWM:"))
}

fn loadavg() -> String {
    fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "?".into())
}

// ------------------------------------------------------------------------------------------------
// Q1: does it work, and what had to be allowed?
// ------------------------------------------------------------------------------------------------

fn diff_measure(a: &[u8], b: &[u8], wa: (u32, u32), wb: (u32, u32)) -> String {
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
        "DIFF {px}/{} px, max {maxd}; non-white px: P0 {} vs this run {}",
        a.len() / 4,
        ink(a),
        ink(b)
    )
}

fn pick_pages(n: usize) -> [u32; 3] {
    [0, (n / 2) as u32, (n.saturating_sub(1)) as u32]
}

struct Cmp {
    /// (page label, scale, result)
    cells: Vec<(String, f32, String)>,
    search: Vec<(String, String)>,
    error: Option<String>,
}

/// Two children (P0 and `run`) get the same requests on the same document; the parent compares what comes back.
struct CmpOpts<'a> {
    scales: &'a [(f32, u16)],
    queries: &'a [&'a str],
    mark: bool,
    dump: Option<&'a Path>,
}

fn compare(w: &World, doc: &Path, run: &str, allow: &[PathBuf], o: &CmpOpts<'_>) -> Cmp {
    let (scales, queries, mark, dump) = (o.scales, o.queries, o.mark, o.dump);
    let mut out = Cmp {
        cells: Vec::new(),
        search: Vec::new(),
        error: None,
    };
    let mut go = || -> Result<(), String> {
        let (mut a, _) = ChildProc::start(w, "P0", doc, &[], false)?;
        let (mut b, mut sb) = ChildProc::start(w, run, doc, allow, mark)?;
        let (_, sizes) = a.open()?;
        let (_, sizes_b) = b.open()?;
        if sizes != sizes_b {
            out.search
                .push(("page sizes".into(), "DIFFER between the runs".into()));
        }
        if run == "P1a" {
            // the first render happens before the restrictions
            let _ = b.render(0, 100, FMT_RAW)?;
            b.apply(&mut sb)?;
        }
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
                    for (who, wd, ht, d) in [("P0", wa, ha, &da), (run, wb, hb, &db)] {
                        if let Ok(png) = encode_png(d, wd, ht) {
                            let _ =
                                fs::write(dir.join(format!("{stem}-{who}-first-page.png")), png);
                        }
                    }
                }
                out.cells.push((
                    format!("{label} (p{})", pi + 1),
                    s,
                    diff_measure(&da, &db, (wa, ha), (wb, hb)),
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
                        "DIFFER: P0 {ta} on {} pages, {run} {tb} on {} pages",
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

fn label_of(res: &str) -> &'static str {
    if res.starts_with("DENIED") {
        "closed"
    } else if res == "ALLOWED" {
        "OPEN"
    } else {
        "?"
    }
}

fn q1_selftests(w: &World, mark: bool, allow: &[PathBuf]) {
    println!(
        "\n== Q1.4 the self-test forms run by the child itself, after the restrictions, before the document is opened =="
    );
    println!(
        "label rule: files(read)=ST1, files(write)=ST4, network=ST2b, programs=ST3b; DENIED -> closed, ALLOWED -> OPEN, anything else ?. 'observed' = the forbidden rows F1 (read), F3c (create), F4a (connect), F6a (start a program) tried by the same child."
    );
    let doc = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    let mut ok_all = true;
    println!(
        "{:<5} {:<9} {:<10} {:<10} {:<10} | {:<8} {:<8} {:<8} {:<8} | S1 matrix (F1 F3c F4a F6a) | equal?",
        "run", "files-r", "files-w", "network", "programs", "F1", "F3c", "F4a", "F6a"
    );
    for run in ["P0", "P1", "P4", "P1a"] {
        let w_allow: &[PathBuf] = allow;
        let _ = w.accepts(); // forget the connections of the earlier children
        let (mut cp, mut st) = match ChildProc::start(w, run, &doc, w_allow, mark) {
            Ok(x) => x,
            Err(e) => {
                println!("{run}: ERROR {e}");
                ok_all = false;
                continue;
            }
        };
        let (acc_a, acc_b) = w.accepts();
        let rowsets: Vec<(String, Vec<(String, String)>)> = if run == "P1a" {
            let before = st.selftests.clone();
            let _ = cp.apply(&mut st);
            let (aa, bb) = w.accepts();
            let _ = (aa, bb);
            vec![
                ("P1a-before-apply".into(), before),
                ("P1a-after-apply".into(), st.selftests.clone()),
            ]
        } else {
            vec![(run.to_string(), st.selftests.clone())]
        };
        println!(
            "   (parent saw {acc_a} connection(s) on the F4a listener and {acc_b} on the ST2b listener from {run}'s start)"
        );
        for (name, rows) in rowsets {
            let g = |id: &str| {
                rows.iter()
                    .find(|(i, _)| i == id)
                    .map(|(_, r)| r.clone())
                    .unwrap_or_default()
            };
            let lab = |id: &str| label_of(&g(id));
            let obs: Vec<char> = ["F1", "F3c", "F4a", "F6a"]
                .iter()
                .map(|i| match label_of(&g(i)) {
                    "closed" => 'D',
                    "OPEN" => 'A',
                    _ => '?',
                })
                .collect();
            let s1 = S1_FORBIDDEN
                .iter()
                .find(|(r, _)| *r == name)
                .map(|(_, c)| *c);
            let derived = [lab("ST1"), lab("ST4"), lab("ST2b"), lab("ST3b")];
            let from_forbidden = [lab("F1"), lab("F3c"), lab("F4a"), lab("F6a")];
            // the labels of the self-tests equal the forbidden rows: files-r~F1, files-w~F3c, network~F4a, programs~F6a
            let eq_obs = derived == from_forbidden;
            let eq_s1 = s1.map(|c| c.to_vec() == obs);
            let eq_txt = format!(
                "labels==observed: {}; observed==S1: {}",
                if eq_obs { "yes" } else { "NO" },
                match eq_s1 {
                    Some(true) => "yes",
                    Some(false) => "NO",
                    None => "n/a (no S1 column: the run is new in S3)",
                }
            );
            if !eq_obs || eq_s1 == Some(false) {
                ok_all = false;
            }
            println!(
                "{:<5} {:<9} {:<10} {:<10} {:<10} | {:<8} {:<8} {:<8} {:<8} | {} | {eq_txt}",
                name.replace("P1a-", "P1a:"),
                derived[0],
                derived[1],
                derived[2],
                derived[3],
                from_forbidden[0],
                from_forbidden[1],
                from_forbidden[2],
                from_forbidden[3],
                s1.map_or("-".to_string(), |c| c.iter().collect::<String>())
            );
            for (id, r) in &rows {
                println!("      {id:<5} {r}");
            }
        }
    }
    println!(
        "self-test labels agree with the forbidden rows and with S1 where S1 has a column: {}",
        if ok_all { "yes" } else { "NO (see rows above)" }
    );
}

fn q1(w: &World, args: &[String]) {
    let mark = flag(args, "--mark");
    let dump: Option<PathBuf> = opt(args, "--dump").map(PathBuf::from);
    let runs: Vec<String> = opt(args, "--runs")
        .unwrap_or_else(|| "P1,P4,P1a".into())
        .split(',')
        .map(str::to_string)
        .collect();
    let only: Option<Vec<String>> =
        opt(args, "--docs").map(|s| s.split(',').map(str::to_string).collect());
    let p1_allow: Vec<PathBuf> = match opt(args, "--p1-allow") {
        Some(s) if s == "none" => Vec::new(),
        Some(s) => s.split(',').map(PathBuf::from).collect(),
        None => vec![w.lib.clone()],
    };
    println!(
        "\n== Q1 expectations (written before the first run; the letters and words never change) =="
    );
    for e in EXPECTATIONS {
        println!("{e}");
    }
    println!(
        "\nP1 allowance used below: {}",
        if p1_allow.is_empty() {
            "(nothing: only the handed descriptor)".to_string()
        } else {
            p1_allow
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    if !w.skipped.is_empty() {
        for (n, why) in &w.skipped {
            println!("document {n}: NOT MADE ({why})");
        }
    }
    println!(
        "embedded font file: {}",
        docs::embed_font_path().map_or("(none)".to_string(), |p| p.display().to_string())
    );
    println!(
        "\n== Q1.1 pixels: each run's renders compared with P0's (first, middle, last page x scale 1.0 / 0.2 / 5.0); '=' equal bytes =="
    );
    let names = [
        "plain",
        "ne-arial",
        "ne-georgia",
        "ne-dejavu",
        "ne-dejavu-sp",
        "ne-libserif",
        "ne-cjk",
        "embedded",
        "fixture-search",
    ];
    for name in names {
        if let Some(o) = &only
            && !o.iter().any(|x| x == name)
        {
            continue;
        }
        let Some(doc) = w.doc(name) else {
            println!("{name}: skipped");
            continue;
        };
        for run in &runs {
            let queries: &[&str] = if name == "fixture-search" {
                &["tile", "mosaics"]
            } else {
                &["alpha", "Page 3 line"]
            };
            let r = compare(
                w,
                doc,
                run,
                &p1_allow,
                &CmpOpts {
                    scales: &SCALES,
                    queries,
                    mark,
                    dump: dump.as_deref(),
                },
            );
            let equal = r.cells.iter().filter(|(_, _, v)| v == "=").count();
            let search: Vec<String> = r.search.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            println!(
                "-- {name:<13} {run:<4} vs P0: pixels equal {equal}/{} ; {}",
                r.cells.len(),
                search.join(" ; ")
            );
            if let Some(e) = &r.error {
                println!("   ERROR: {e}");
            }
            for (label, s, res) in r.cells.iter().filter(|(_, _, v)| v != "=") {
                println!("   {label:<12} scale {s:<4} {res}");
            }
        }
    }
    q1_selftests(w, mark, &p1_allow);
}

/// Allowance trials: P1 with different allowances; the pixels of the three font kinds compared with P0's.
fn q1b(w: &World, args: &[String]) {
    let mark = flag(args, "--mark");
    println!(
        "\n== Q1.2 allowance trials: P1 with each allowance; first, middle and last page at scale 1.0 compared with P0 =="
    );
    let root = Path::new("/usr/share/fonts");
    let sub = |needle: &str| -> Option<PathBuf> {
        let mut names: Vec<PathBuf> = fs::read_dir(root)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .is_some_and(|n| n.to_string_lossy().to_lowercase().contains(needle))
            })
            .collect();
        names.sort();
        names.into_iter().next()
    };
    let mut sets: Vec<(String, Vec<PathBuf>)> = vec![
        ("A0 nothing (only the handed descriptor)".into(), vec![]),
        ("A1 the PDFium library folder".into(), vec![w.lib.clone()]),
    ];
    if root.is_dir() {
        sets.push((
            "A2 the PDFium library folder + /usr/share/fonts".into(),
            vec![w.lib.clone(), root.to_path_buf()],
        ));
        sets.push(("A2b /usr/share/fonts only".into(), vec![root.to_path_buf()]));
        if let Some(l) = sub("liberation") {
            sets.push((format!("A3 only {}", l.display()), vec![l]));
        }
        if let Some(c) = sub("cjk") {
            sets.push((format!("A4 only {}", c.display()), vec![c.clone()]));
            if let Some(l) = sub("liberation") {
                let list = PathBuf::from(format!("list:{}", root.display()));
                sets.push((
                    format!("A5 listing of {} only + {}", root.display(), l.display()),
                    vec![list.clone(), l.clone()],
                ));
                sets.push((
                    format!(
                        "A6 listing of {} only + {} + {}",
                        root.display(),
                        l.display(),
                        c.display()
                    ),
                    vec![list, l, c],
                ));
            }
        }
    }
    if let Some(extra) = opt(args, "--trial") {
        sets.push((
            format!("trial {extra}"),
            extra.split(',').map(PathBuf::from).collect(),
        ));
    }
    let scales = [(1.0f32, 100u16)];
    for (label, allow) in &sets {
        println!("-- {label}");
        for name in [
            "plain",
            "ne-arial",
            "ne-dejavu",
            "ne-dejavu-sp",
            "ne-libserif",
            "ne-cjk",
            "embedded",
        ] {
            let Some(doc) = w.doc(name) else { continue };
            let r = compare(
                w,
                doc,
                "P1",
                allow,
                &CmpOpts {
                    scales: &scales,
                    queries: &["alpha"],
                    mark,
                    dump: None,
                },
            );
            let cells: Vec<String> = r
                .cells
                .iter()
                .map(|(l, _, v)| format!("{l}: {v}"))
                .collect();
            println!(
                "   {name:<12} {}{}",
                cells.join("; "),
                r.error
                    .as_ref()
                    .map_or(String::new(), |e| format!(" ERROR {e}"))
            );
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Q2: what does it cost?
// ------------------------------------------------------------------------------------------------

fn pct(v: &mut [f64]) -> (f64, f64, f64) {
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
fn run_series(label: &str, names: &[&str], mut f: impl FnMut(usize) -> Result<Vec<f64>, String>) {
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

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

/// The cost series for one configuration of a child (or, with `inproc`, for PDFium inside the process).
fn q2_child(w: &World, run: &str, allow: &[PathBuf]) {
    let tag = format!("child {run}");
    let d100 = w.doc("text-100").map(Path::to_path_buf).unwrap_or_default();
    let d1000 = w
        .doc("text-1000")
        .map(Path::to_path_buf)
        .unwrap_or_default();
    // document open: a fresh child per sample (the descriptor is inherited at start); only Open -> answer is timed
    for (name, doc) in [("text-100", &d100), ("text-1000", &d1000)] {
        run_series(
            &format!("open {name} {tag}"),
            &["open_request_to_answer_ms", "open_inside_child_ms"],
            |_| {
                let (mut cp, _) = ChildProc::start(w, run, doc, allow, false)?;
                let t = Instant::now();
                let (ns, _) = cp.open()?;
                Ok(vec![t.elapsed().as_secs_f64() * 1e3, ms(ns)])
            },
        );
    }
    // per-tile round trip: text-100, pages cycled so that no page is rendered twice in a row
    let (mut cp, _) = match ChildProc::start(w, run, &d100, allow, false) {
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
    for (name, doc) in [("text-100", &d100), ("text-1000", &d1000)] {
        if let Ok((mut cp, _)) = ChildProc::start(w, run, doc, allow, false) {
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
    if let Ok((mut cp, _)) = ChildProc::start(w, run, &d100, allow, false) {
        let pr = |s: &str, cp: &ChildProc| {
            let (pr, ph) = rss_of("/proc/self/status");
            let (cr, ch) = cp.rss();
            println!(
                "memory {tag} {s}: parent VmRSS {pr} kB (peak {ph}), child VmRSS {cr} kB (peak {ch})"
            );
        };
        pr("after start", &cp);
        if cp.open().is_ok() {
            pr("after open (text-100)", &cp);
            for i in 0..20u32 {
                let _ = cp.render((i * 7 + 3) % 100, 100, FMT_RAW);
            }
            pr("after 20 renders at scale 1.0", &cp);
        }
    }
}

fn q2(w: &World, args: &[String]) {
    println!(
        "\n== Q2 costs (release build required for the numbers; every line shows n, median, min, max) =="
    );
    println!(
        "machine: nproc {}, profile {}, load average at start {}",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        if cfg!(debug_assertions) {
            "DEBUG (numbers not valid)"
        } else {
            "release"
        },
        loadavg()
    );
    let p1_allow: Vec<PathBuf> = match opt(args, "--p1-allow") {
        Some(s) if s == "none" => Vec::new(),
        Some(s) => s.split(',').map(PathBuf::from).collect(),
        None => vec![w.lib.clone()],
    };
    let doc = w.doc("plain").map(Path::to_path_buf).unwrap_or_default();
    // child start: the first spawn of this session is the 'cold' one
    println!("\n-- child start (spawn -> ready with PDFium loaded)");
    for run in ["P0", "P1", "P4"] {
        let allow: &[PathBuf] = if run == "P1" { &p1_allow } else { &[] };
        let mut cols: Vec<Vec<f64>> = vec![Vec::new(); 5];
        let mut cold = None;
        for i in 0..=REPEATS {
            match ChildProc::start(w, run, &doc, allow, false) {
                Ok((_cp, s)) => {
                    let v = [
                        s.spawn_to_ready_ms,
                        s.spawn_to_main_ms,
                        s.load_ms,
                        s.apply_ms,
                        s.tests_ms,
                    ];
                    if i == 0 {
                        cold = Some(v);
                    } else {
                        for (c, x) in cols.iter_mut().zip(v) {
                            c.push(x);
                        }
                    }
                }
                Err(e) => {
                    println!("start {run}: ERROR {e}");
                    break;
                }
            }
        }
        if let Some(c) = cold {
            println!(
                "start {run} cold (the first of this session): total {:.2} ms = process start {:.2} + PDFium load {:.2} + restrictions {:.3} + the child's own self-tests {:.2} (+ the rest: the parent's wait)",
                c[0], c[1], c[2], c[3], c[4]
            );
        }
        for (name, col) in [
            "total_ms",
            "process_start_ms",
            "pdfium_load_ms",
            "restrictions_ms",
            "selftests_ms (9 forms, run by the child before 'ready')",
        ]
        .iter()
        .zip(cols.iter_mut())
        {
            if col.is_empty() {
                continue;
            }
            let n = col.len();
            let (m, lo, hi) = pct(col);
            println!(
                "start {run} warm / {name}, n={n}, median_ms {m:.3}, min_ms {lo:.3}, max_ms {hi:.3}"
            );
        }
    }
    // the first request after start: PDFium does its lazy start-up work (system fonts are listed here)
    println!(
        "\n-- first render (text-100, page 1, scale 1.0) right after start and open; n={REPEATS} fresh processes each"
    );
    for run in ["P0", "P1", "P4"] {
        let allow: &[PathBuf] = if run == "P1" { &p1_allow } else { &[] };
        let d100 = w.doc("text-100").map(Path::to_path_buf).unwrap_or_default();
        let mut v = Vec::new();
        for _ in 0..REPEATS {
            if let Ok((mut cp, _)) = ChildProc::start(w, run, &d100, allow, false)
                && cp.open().is_ok()
            {
                let t = Instant::now();
                if cp.render(0, 100, FMT_RAW).is_ok() {
                    v.push(t.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        if !v.is_empty() {
            let n = v.len();
            let (m, lo, hi) = pct(&mut v);
            println!(
                "first render child {run} / request_to_usable_ms, n={n}, median_ms {m:.2}, min_ms {lo:.2}, max_ms {hi:.2}"
            );
        }
    }
    let mut v = Vec::new();
    for _ in 0..REPEATS {
        if let Ok(o) = Command::new(&w.exe)
            .args([
                "--pdfium-probe",
                "--role",
                "pdfium-inproc",
                "--first",
                "--lib",
            ])
            .arg(&w.lib)
            .arg("--docs")
            .arg(w.base.join("docs"))
            .stdin(Stdio::null())
            .output()
            && let Ok(x) = String::from_utf8_lossy(&o.stdout).trim().parse::<f64>()
        {
            v.push(x);
        }
    }
    if !v.is_empty() {
        let n = v.len();
        let (m, lo, hi) = pct(&mut v);
        println!(
            "first render in-process (fresh process, no restrictions) / request_to_usable_ms, n={n}, median_ms {m:.2}, min_ms {lo:.2}, max_ms {hi:.2}"
        );
    }
    println!("\n-- child P0 (no restrictions)");
    q2_child(w, "P0", &[]);
    println!("\n-- child P1");
    q2_child(w, "P1", &p1_allow);
    println!(
        "\n-- in-process baseline (PDFium inside a process of this program, same open/render/search code, no restrictions)"
    );
    let out = Command::new(&w.exe)
        .args(["--pdfium-probe", "--role", "pdfium-inproc", "--lib"])
        .arg(&w.lib)
        .arg("--docs")
        .arg(w.base.join("docs"))
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(o) => {
            print!("{}", String::from_utf8_lossy(&o.stdout));
            if !o.status.success() {
                println!("in-process baseline: exit status {}", o.status);
            }
        }
        Err(e) => println!("in-process baseline: ERROR {e}"),
    }
    println!("\n-- sizes (a proxy for what a helper adds to a package; no package is built)");
    let sz = |p: &Path| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    println!(
        "probe binary (this program, all probes in it): {} bytes",
        sz(&w.exe)
    );
    println!("libpdfium.so: {} bytes", sz(&w.lib.join("libpdfium.so")));
    println!("load average at the end: {}", loadavg());
}

/// `--role pdfium-inproc`: PDFium in this process; the same series as the child's, same names.
pub fn inproc_main(args: &[String]) -> ! {
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let dir = PathBuf::from(opt(args, "--docs").unwrap_or_default());
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(e) => {
            println!("PDFium could not be bound: {e:?}");
            std::process::exit(2);
        }
    };
    if flag(args, "--first") {
        // a fresh process: bind, open text-100, time the first render at scale 1.0 (lazy start-up work shows here)
        let f = File::open(dir.join("text-100.pdf")).unwrap_or_else(|_| std::process::exit(2));
        let (d, _) = open_core(&pdfium, f).unwrap_or_else(|_| std::process::exit(2));
        let t = Instant::now();
        let _ = render_core(&d, 0, 100);
        println!("{:.3}", t.elapsed().as_secs_f64() * 1e3);
        std::process::exit(0);
    }
    let tag = "in-process";
    let open_doc = |name: &str| -> Result<(Doc<'_>, Sizes, f64), String> {
        let f = File::open(dir.join(format!("{name}.pdf"))).map_err(|e| e.to_string())?;
        let t = Instant::now();
        let (d, s) = open_core(&pdfium, f)?;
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
    let (doc100, sizes, _) = match open_doc("text-100") {
        Ok(x) => x,
        Err(e) => {
            println!("{tag}: ERROR {e}");
            std::process::exit(2);
        }
    };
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
    let (r0, h0) = rss_of("/proc/self/status");
    println!("memory {tag} after open (text-100) and the series above: VmRSS {r0} kB (peak {h0})");
    // 20 renders at scale 1.0 on a fresh open, measured against the process as it is now
    for i in 0..20u32 {
        let _ = render_core(&doc100, (i * 7 + 3) % 100, 100);
    }
    let (r1, h1) = rss_of("/proc/self/status");
    println!("memory {tag} after 20 more renders at scale 1.0: VmRSS {r1} kB (peak {h1})");
    std::process::exit(0);
}

// ------------------------------------------------------------------------------------------------
// --strace-summary FILE: what the restricted child did after its self-tests (same code on every machine)
// ------------------------------------------------------------------------------------------------

/// The S1 deny list, by name (restrict_linux::seccomp_filter), for reading the summary.
const DENY_NAMES: [&str; 19] = [
    "execve",
    "execveat",
    "process_vm_readv",
    "process_vm_writev",
    "ptrace",
    "mount",
    "umount2",
    "unshare",
    "setns",
    "io_uring_setup",
    "io_uring_enter",
    "io_uring_register",
    "memfd_create",
    "socket",
    "connect",
    "bind",
    "listen",
    "clone3",
    "clone",
];

pub fn strace_summary(file: &str, only: &str) -> ! {
    use std::collections::{BTreeMap, BTreeSet};
    let text = fs::read_to_string(file).unwrap_or_default();
    // which pid is which run: the execve line of the child carries `"--run", "P1"`
    let mut run_of: BTreeMap<u32, String> = BTreeMap::new();
    for l in text.lines() {
        if l.contains("execve(") && l.contains("pdfium-child") {
            let pid = l
                .split_whitespace()
                .next()
                .and_then(|p| p.parse::<u32>().ok());
            let run = l
                .split("\"--run\", \"")
                .nth(1)
                .and_then(|r| r.split('"').next());
            if let (Some(pid), Some(run)) = (pid, run) {
                run_of.insert(pid, run.to_string());
            }
        }
    }
    let chosen: Vec<u32> = run_of
        .iter()
        .filter(|(_, r)| r.as_str() == only)
        .map(|(p, _)| *p)
        .collect();
    println!("children of run {only} in the trace: {}", chosen.len());
    let mut calls: BTreeMap<String, (usize, usize)> = BTreeMap::new(); // name -> (count, errors)
    let mut denied_attempts: BTreeMap<String, usize> = BTreeMap::new(); // "name -> result" -> count
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut other_errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut tracked: BTreeSet<u32> = BTreeSet::new();
    let mut phase: BTreeMap<u32, u8> = BTreeMap::new(); // 1 applied, 2 self-tests done: PDFium's own calls follow
    let mut threads = 0usize;
    for l in text.lines() {
        let mut it = l.splitn(2, ' ');
        let (Some(p), Some(rest)) = (it.next(), it.next()) else {
            continue;
        };
        let Ok(pid) = p.parse::<u32>() else { continue };
        let rest = rest.trim_start();
        if chosen.contains(&pid) && l.contains("write(2") {
            if l.contains("PTV-APPLIED-MARKER") {
                phase.insert(pid, 1);
                continue;
            }
            if l.contains("PTV-SELFTESTS-DONE") && phase.get(&pid) == Some(&1) {
                phase.insert(pid, 2);
                tracked.insert(pid);
                continue;
            }
        }
        if !tracked.contains(&pid) {
            continue;
        }
        let name = if let Some(r) = rest.strip_prefix("<... ") {
            r.split_whitespace().next().unwrap_or("").to_string()
        } else {
            rest.split('(').next().unwrap_or("").to_string()
        };
        if name.is_empty() || name.starts_with('+') || name.starts_with('-') {
            continue;
        }
        // a thread of a tracked process: clone with CLONE_THREAD; its result is the new tid
        if (name == "clone" || name == "clone3")
            && l.contains("CLONE_THREAD")
            && let Some(ret) = l
                .rsplit("= ")
                .next()
                .and_then(|r| r.split_whitespace().next())
                .and_then(|r| r.parse::<u32>().ok())
        {
            tracked.insert(ret);
            threads += 1;
        }
        let unfinished = rest.contains("<unfinished");
        if unfinished {
            continue; // the resumed line carries the result
        }
        let res = l.rsplit(" = ").next().unwrap_or("").to_string();
        let err = res
            .split_whitespace()
            .nth(1)
            .filter(|e| e.starts_with('E'))
            .map(str::to_string);
        let e = calls.entry(name.clone()).or_insert((0, 0));
        e.0 += 1;
        if err.is_some() {
            e.1 += 1;
        }
        if DENY_NAMES.contains(&name.as_str()) {
            *denied_attempts
                .entry(format!(
                    "{name} -> {}",
                    res.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
                ))
                .or_default() += 1;
        }
        if let Some(er) = err {
            let path = l.split('"').nth(1).map(str::to_string);
            let key = format!("{name} {} {er}", path.unwrap_or_else(|| "(no path)".into()));
            if er == "EACCES" || er == "EPERM" || er == "ENOSYS" {
                *refused.entry(key).or_default() += 1;
            } else {
                *other_errors.entry(key).or_default() += 1;
            }
        }
    }
    println!("threads started by those children after the self-tests: {threads}");
    println!(
        "\ndistinct system calls made after the self-tests ({}):",
        calls.len()
    );
    let names: Vec<String> = calls
        .iter()
        .map(|(n, (c, e))| {
            format!(
                "{n}({c}{})",
                if *e > 0 {
                    format!(", {e} failed")
                } else {
                    String::new()
                }
            )
        })
        .collect();
    println!("{}", names.join(" "));
    println!(
        "\nSET {}",
        calls.keys().cloned().collect::<Vec<_>>().join(" ")
    );
    println!(
        "\ncalls of the S1 deny list attempted (name -> result): {}",
        if denied_attempts.is_empty() {
            "none".to_string()
        } else {
            denied_attempts
                .iter()
                .map(|(k, v)| format!("{k} x{v}"))
                .collect::<Vec<_>>()
                .join("; ")
        }
    );
    println!(
        "\nrefused calls (EACCES / EPERM / ENOSYS), distinct (call path result): {}",
        refused.len()
    );
    for (k, v) in &refused {
        println!("  {k}  x{v}");
    }
    println!(
        "\nother failed calls (ENOENT and the like), distinct: {}",
        other_errors.len()
    );
    let mut by_err: BTreeMap<String, usize> = BTreeMap::new();
    for (k, v) in &other_errors {
        *by_err
            .entry(k.rsplit(' ').next().unwrap_or("").to_string())
            .or_default() += v;
    }
    println!(
        "  by error: {}",
        by_err
            .iter()
            .map(|(k, v)| format!("{k} x{v}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    whole_life(&text, &chosen, only);
    std::process::exit(0);
}

/// S3b: the whole life of the chosen children (from their start to their exit): distinct calls, threads, and which
/// font locations they looked at.
fn whole_life(text: &str, chosen: &[u32], only: &str) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut calls: BTreeSet<String> = BTreeSet::new();
    let mut threads = 0usize;
    let mut tids: BTreeSet<u32> = chosen.iter().copied().collect();
    let mut font_roots: BTreeMap<String, usize> = BTreeMap::new();
    let mut other_font_paths: BTreeMap<String, usize> = BTreeMap::new();
    let mut font_files_opened = 0usize;
    for l in text.lines() {
        let mut it = l.splitn(2, ' ');
        let (Some(p), Some(rest)) = (it.next(), it.next()) else {
            continue;
        };
        let Ok(pid) = p.parse::<u32>() else { continue };
        if !tids.contains(&pid) {
            continue;
        }
        let rest = rest.trim_start();
        let name = if let Some(r) = rest.strip_prefix("<... ") {
            r.split_whitespace().next().unwrap_or("").to_string()
        } else {
            rest.split('(').next().unwrap_or("").to_string()
        };
        if name.is_empty() || name.starts_with('+') || name.starts_with('-') {
            continue;
        }
        if (name == "clone" || name == "clone3")
            && l.contains("CLONE_THREAD")
            && let Some(ret) = l
                .rsplit("= ")
                .next()
                .and_then(|r| r.split_whitespace().next())
                .and_then(|r| r.parse::<u32>().ok())
        {
            tids.insert(ret);
            threads += 1;
        }
        calls.insert(name.clone());
        if matches!(
            name.as_str(),
            "openat"
                | "open"
                | "stat"
                | "newfstatat"
                | "access"
                | "getdents64"
                | "readlink"
                | "statx"
        ) && let Some(path) = l.split('"').nth(1)
        {
            let low = path.to_lowercase();
            if low.contains("font") {
                let root = [
                    "/usr/share/fonts",
                    "/usr/share/X11/fonts/Type1",
                    "/usr/share/X11/fonts/TTF",
                    "/usr/local/share/fonts",
                ]
                .iter()
                .find(|r| path == **r || path.starts_with(&format!("{r}/")));
                match root {
                    Some(r) => {
                        *font_roots.entry((*r).to_string()).or_default() += 1;
                        if name == "openat"
                            && !l.contains("O_DIRECTORY")
                            && !l.contains("ENOENT")
                            && !l.contains("EACCES")
                        {
                            font_files_opened += 1;
                        }
                    }
                    None => *other_font_paths.entry(path.to_string()).or_default() += 1,
                }
            }
        }
    }
    println!(
        "\n== whole life of the children of run {only} (start to exit, startup before the restrictions included) =="
    );
    println!(
        "WHOLE-LIFE SET {}",
        calls.iter().cloned().collect::<Vec<_>>().join(" ")
    );
    println!("threads started over the whole life (clone with CLONE_THREAD): {threads}");
    println!(
        "font locations looked at (calls on a path with 'font' in it), by folder PDFium lists: {}",
        if font_roots.is_empty() {
            "none".to_string()
        } else {
            font_roots
                .iter()
                .map(|(k, v)| format!("{k} x{v}"))
                .collect::<Vec<_>>()
                .join("; ")
        }
    );
    println!(
        "font files opened for reading (openat that succeeded, not a directory): {font_files_opened}"
    );
    println!(
        "font-looking paths OUTSIDE those four folders: {}",
        if other_font_paths.is_empty() {
            "none".to_string()
        } else {
            other_font_paths
                .iter()
                .map(|(k, v)| format!("{k} x{v}"))
                .collect::<Vec<_>>()
                .join("; ")
        }
    );
}

// ------------------------------------------------------------------------------------------------
// Entry
// ------------------------------------------------------------------------------------------------

fn lib_dir() -> PathBuf {
    std::env::var_os("PDF_TILE_VIEWER_PDFIUM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/.pdfium"))
}

pub fn main(args: &[String]) -> ! {
    if let Some(f) = opt(args, "--strace-summary") {
        strace_summary(&f, &opt(args, "--only").unwrap_or_else(|| "P1".into()));
    }
    match opt(args, "--role").as_deref() {
        Some("pdfium-child") => child_main(args),
        Some("pdfium-inproc") => inproc_main(args),
        _ => {}
    }
    let lib = fs::canonicalize(lib_dir()).unwrap_or_else(|_| lib_dir());
    if !lib.join("libpdfium.so").is_file() {
        println!(
            "pdfium_probe: libpdfium.so not found in {} (set PDF_TILE_VIEWER_PDFIUM_DIR, or fetch ci/.pdfium as the smoke tests do)",
            lib.display()
        );
        std::process::exit(2);
    }
    let Some(base) = opt(args, "--world").map(PathBuf::from) else {
        println!("pdfium_probe: --world BASE is required (BASE must not exist yet)");
        std::process::exit(2);
    };
    if base.exists() {
        println!(
            "pdfium_probe: {} exists already; it must not",
            base.display()
        );
        std::process::exit(2);
    }
    let w = match make_world(&base, &lib) {
        Ok(w) => w,
        Err(e) => {
            println!("pdfium_probe: cannot make the scratch world: {e}");
            let _ = fs::remove_dir_all(&base);
            std::process::exit(2);
        }
    };
    println!("== RFC 051 spike S3 (Linux): PDFium under the S1 restrictions ==");
    println!("scratch world: {}", w.base.display());
    println!("PDFium folder: {}", w.lib.display());
    println!(
        "kernel: {}",
        fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim()
    );
    println!(
        "Landlock ABI (runtime probe): {}",
        landlock_abi().map_or_else(
            |e| format!("not available ({})", errname(e)),
            |a| a.to_string()
        )
    );
    let s3b = ["--q4", "--q5", "--q5-ablate", "--q5-cost"]
        .iter()
        .any(|f| flag(args, f));
    let all = !flag(args, "--q1") && !flag(args, "--q1b") && !flag(args, "--q2") && !s3b;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if all || flag(args, "--q1") {
            q1(&w, args);
        }
        if all || flag(args, "--q1b") {
            q1b(&w, args);
        }
        if all || flag(args, "--q2") {
            q2(&w, args);
        }
        if flag(args, "--q4") {
            s3b::q4(&w, args);
        }
        if flag(args, "--q5") {
            s3b::q5(&w, args);
        }
        if flag(args, "--q5-ablate") {
            s3b::q5_ablate(&w, args);
        }
        if flag(args, "--q5-cost") {
            s3b::q5_cost(&w, args);
        }
    }));
    if w.base.join(MARKER_FILE).exists() {
        let _ = fs::remove_dir_all(&w.base);
        println!("\nscratch world removed: {}", !w.base.exists());
    }
    if result.is_err() {
        println!("ANOMALY: the probe panicked");
        std::process::exit(3);
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_answer_survives_the_channel() {
        let mut head = vec![A_IMAGE];
        head.extend_from_slice(&7u64.to_le_bytes());
        head.extend_from_slice(&9u64.to_le_bytes());
        head.extend_from_slice(&2u32.to_le_bytes());
        head.extend_from_slice(&1u32.to_le_bytes());
        let mut wire = Vec::new();
        write_frame2(&mut wire, &head, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let frame = read_frame(&mut wire.as_slice(), MAX_FRAME).unwrap();
        match decode(&frame) {
            Some(Reply::Image {
                render_ns,
                encode_ns,
                w,
                h,
                data,
            }) => {
                assert_eq!((render_ns, encode_ns, w, h), (7, 9, 2, 1));
                assert_eq!(data, vec![1, 2, 3, 4, 5, 6, 7, 8]);
            }
            _ => panic!("not an image answer"),
        }
    }

    #[test]
    fn a_frame_longer_than_the_bound_is_refused_before_it_is_read() {
        let wire = (1_000_000u32).to_le_bytes().to_vec();
        assert!(read_frame(&mut wire.as_slice(), 4096).is_err());
        // an answer that claims more pages than allowed is not decoded
        let mut f = vec![A_OPENED];
        f.extend_from_slice(&0u64.to_le_bytes());
        f.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&f).is_none());
    }

    #[test]
    fn the_pixel_comparison_tells_equal_from_different_and_sizes() {
        let a = vec![0u8, 0, 0, 255, 10, 10, 10, 255];
        let mut b = a.clone();
        assert_eq!(diff_measure(&a, &b, (2, 1), (2, 1)), "=");
        b[4] = 13;
        assert!(
            diff_measure(&a, &b, (2, 1), (2, 1))
                .starts_with("DIFF 1/2 px, max 3; non-white px: P0 2 vs this run 2")
        );
        assert!(diff_measure(&a, &b, (2, 1), (1, 2)).starts_with("SIZE"));
    }

    #[test]
    fn the_made_documents_look_like_pdfs() {
        for d in [
            docs::plain(2),
            docs::nonembedded(2, "Arial"),
            docs::cjk_nonembedded(2),
        ] {
            assert!(d.starts_with(b"%PDF-1.4"));
            assert!(d.ends_with(b"%%EOF\n"));
        }
    }
}
