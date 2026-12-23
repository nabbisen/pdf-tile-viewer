//! RFC 051 spike S4a: protocol v1 between the parent (supervisor) and the PDFium child, and the decoder the parent
//! uses to read the child's answers. **Plain data, versioned; the parent never trusts the child.**
//!
//! ```text
//! frame  = length u32 LE | version u8 | kind u8 | request id u32 LE | payload
//!          length counts everything after itself: 1 + 1 + 4 + payload bytes  (so length >= 6)
//! parent -> child kinds:  1 Open  2 Render  3 Search  4 TextLayer  5 Outline  6 Links  7 Close
//!                         8 Cancel{target id}  9 Ping  10 Quit
//! child -> parent kinds:  0x81 Ok  0x82 Error{kind u8, text}  0x83 Cancelled  0x84 Progress{done u32,total u32}
//! id 0 is the child's own first frame (Ok, text: what the start cost); every other id is chosen by the parent.
//! ```
//!
//! **Every bound is computed from the request**, never a constant (the one exception is Open, whose request carries
//! no size: it is bound by `MAX_PAGES`):
//! * Render, raw pixels: `24 + max_w * max_h * 4`, with `max_w`/`max_h` computed from the page size the parent knows
//!   (from the Open answer) and the bucket it asked for; PNG: the same plus 4096 (PNG may be a little larger than raw).
//! * Search: `24 + 8 * pages` (header + one (page, count) pair per page).
//! * TextLayer, Outline, Links: `1024 + 64 * pages` bytes of text.
//! * Open: `12 + 8 * MAX_PAGES`; Ping, Close: 0; Error: 1 + 512; Progress: 8; Cancelled: 20.
//!
//! The decoder checks the header (version, kind, id, bound) **before it stores a payload byte**, grows its buffer only
//! with the bytes that really arrived, and never allocates from the child's length field.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, Read};

pub const VERSION: u8 = 1;
pub const HEADER: usize = 10;
pub const MAX_PAGES: u32 = 100_000;
/// the biggest payload the parent ever sends (a query or a password)
pub const MAX_REQUEST: usize = 4096;
pub const HELLO_MAX: usize = 8192;
pub const ERR_MSG_MAX: usize = 512;
const MAX_EDGE: f64 = 8192.0;

pub const K_OPEN: u8 = 1;
pub const K_RENDER: u8 = 2;
pub const K_SEARCH: u8 = 3;
pub const K_TEXT: u8 = 4;
pub const K_OUTLINE: u8 = 5;
pub const K_LINKS: u8 = 6;
pub const K_CLOSE: u8 = 7;
pub const K_CANCEL: u8 = 8;
pub const K_PING: u8 = 9;
pub const K_QUIT: u8 = 10;
/// not a request: the pending entry of the child's first frame
pub const K_HELLO: u8 = 0;

pub const A_OK: u8 = 0x81;
pub const A_ERROR: u8 = 0x82;
pub const A_CANCELLED: u8 = 0x83;
pub const A_PROGRESS: u8 = 0x84;

pub const E_FAILED: u8 = 1;
pub const E_NO_DOCUMENT: u8 = 2;
pub const E_BAD_REQUEST: u8 = 3;
pub const E_PASSWORD: u8 = 4;
pub const E_FORMAT: u8 = 5;

pub fn encode(kind: u8, id: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(HEADER + payload.len());
    v.extend_from_slice(&((6 + payload.len()) as u32).to_le_bytes());
    v.push(VERSION);
    v.push(kind);
    v.extend_from_slice(&id.to_le_bytes());
    v.extend_from_slice(payload);
    v
}

/// What the child does on the parent's frames (a blocking read with its own small bound).
pub fn read_request(r: &mut impl Read) -> io::Result<(u8, u32, Vec<u8>)> {
    let mut h = [0u8; HEADER];
    r.read_exact(&mut h)?;
    let len = u32::from_le_bytes([h[0], h[1], h[2], h[3]]) as usize;
    if len < 6 || len - 6 > MAX_REQUEST || h[4] != VERSION {
        return Err(io::Error::other("bad request frame"));
    }
    let id = u32::from_le_bytes([h[6], h[7], h[8], h[9]]);
    let mut p = vec![0u8; len - 6];
    r.read_exact(&mut p)?;
    Ok((h[5], id, p))
}

// ------------------------------------------------------------------------------------------------
// Requests (parent side)
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Req {
    Open { password: Option<String> },
    Render { page: u32, bucket: u16, png: bool },
    Search { query: String },
    Text { page: u32 },
    Outline,
    Links { page: u32 },
    Close,
    Ping,
}

impl Req {
    pub fn kind(&self) -> u8 {
        match self {
            Req::Open { .. } => K_OPEN,
            Req::Render { .. } => K_RENDER,
            Req::Search { .. } => K_SEARCH,
            Req::Text { .. } => K_TEXT,
            Req::Outline => K_OUTLINE,
            Req::Links { .. } => K_LINKS,
            Req::Close => K_CLOSE,
            Req::Ping => K_PING,
        }
    }
    pub fn payload(&self) -> Vec<u8> {
        match self {
            Req::Open { password } => password.clone().unwrap_or_default().into_bytes(),
            Req::Render { page, bucket, png } => {
                let mut v = page.to_le_bytes().to_vec();
                v.extend_from_slice(&bucket.to_le_bytes());
                v.push(u8::from(*png));
                v
            }
            Req::Search { query } => query.clone().into_bytes(),
            Req::Text { page } | Req::Links { page } => page.to_le_bytes().to_vec(),
            Req::Outline | Req::Close | Req::Ping => Vec::new(),
        }
    }
}

/// the largest picture PDFium can answer for this page and bucket (same arithmetic as the engine's render call, with
/// two pixels of slack for rounding)
pub fn render_bounds(w_pt: f32, h_pt: f32, bucket: u16) -> (u32, u32) {
    let scale = f64::from(bucket) / 100.0;
    let tw = (f64::from(w_pt) * scale).round().clamp(1.0, MAX_EDGE);
    let th = (f64::from(h_pt) * tw / f64::from(w_pt).max(1e-3)).ceil() + 2.0;
    (tw as u32, th.clamp(1.0, MAX_EDGE) as u32)
}

// ------------------------------------------------------------------------------------------------
// What the parent is waiting for
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pend {
    pub req_kind: u8,
    /// the largest payload an Ok answer to this request may have
    pub ok_max: usize,
    pub cancelled: bool,
    pub progress: Option<(u32, u32)>,
    pub render: Option<(u32, u32, bool)>,
}

#[derive(Default, Clone)]
pub struct Table {
    pub pending: HashMap<u32, Pend>,
    pub done: HashSet<u32>,
    pub pages: u32,
    pub sizes: Vec<(f32, f32)>,
}

impl Table {
    pub fn new() -> Table {
        Table::default()
    }

    /// a new child: nothing is pending and every id of the old one is forgotten (the document stays)
    pub fn new_child(&mut self) {
        self.pending.clear();
        self.done.clear();
    }

    pub fn expect_hello(&mut self) {
        self.pending.insert(
            0,
            Pend {
                req_kind: K_HELLO,
                ok_max: HELLO_MAX,
                cancelled: false,
                progress: None,
                render: None,
            },
        );
    }

    /// Registers the request; `Err` = the request cannot be sent (and nothing is registered).
    pub fn expect(&mut self, id: u32, req: &Req) -> Result<(), String> {
        let pages = self.pages as usize;
        let mut render = None;
        let ok_max = match req {
            Req::Open { .. } => 12 + 8 * MAX_PAGES as usize,
            Req::Render { page, bucket, png } => {
                let Some(&(w, h)) = self.sizes.get(*page as usize) else {
                    return Err(format!("page {page} is outside the document"));
                };
                if !(1..=1000).contains(bucket) {
                    return Err(format!("bucket {bucket} is outside 1..=1000"));
                }
                let (mw, mh) = render_bounds(w, h, *bucket);
                render = Some((mw, mh, *png));
                24 + mw as usize * mh as usize * 4 + if *png { 4096 } else { 0 }
            }
            Req::Search { .. } => 24 + 8 * pages,
            Req::Text { page } | Req::Links { page } => {
                if *page as usize >= pages {
                    return Err(format!("page {page} is outside the document"));
                }
                1024 + 64 * pages
            }
            Req::Outline => 1024 + 64 * pages,
            Req::Close | Req::Ping => 0,
        };
        self.pending.insert(
            id,
            Pend {
                req_kind: req.kind(),
                ok_max,
                cancelled: false,
                progress: None,
                render,
            },
        );
        Ok(())
    }

    pub fn mark_cancelled(&mut self, id: u32) {
        if let Some(p) = self.pending.get_mut(&id) {
            p.cancelled = true;
        }
    }

    /// the largest frame body the decoder could be asked to hold (for the tests)
    pub fn max_bound(&self) -> usize {
        self.pending
            .values()
            .map(|p| p.ok_max.max(1 + ERR_MSG_MAX))
            .max()
            .unwrap_or(0)
    }
}

// ------------------------------------------------------------------------------------------------
// The decoder
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Violation {
    TooShort(u32),
    Version(u8),
    UnknownKind(u8),
    UnknownId(u32),
    DuplicateId(u32),
    WrongKind { kind: u8, req_kind: u8 },
    TooLarge { declared: u64, bound: u64 },
    BadPayload(&'static str),
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::TooShort(n) => write!(f, "length field {n} is shorter than a header"),
            Violation::Version(v) => write!(f, "protocol version {v}"),
            Violation::UnknownKind(k) => write!(f, "unknown answer kind {k:#x}"),
            Violation::UnknownId(i) => {
                write!(f, "answer for request id {i} that is not outstanding")
            }
            Violation::DuplicateId(i) => write!(f, "second final answer for request id {i}"),
            Violation::WrongKind { kind, req_kind } => {
                write!(
                    f,
                    "answer kind {kind:#x} is not allowed for request kind {req_kind}"
                )
            }
            Violation::TooLarge { declared, bound } => {
                write!(
                    f,
                    "declared payload of {declared} bytes is over the bound of {bound}"
                )
            }
            Violation::BadPayload(w) => write!(f, "payload does not hold: {w}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub kind: u8,
    pub id: u32,
    pub payload: Vec<u8>,
}

struct Cur {
    kind: u8,
    id: u32,
    want: usize,
}

pub struct Decoder {
    hdr: [u8; HEADER],
    hn: usize,
    cur: Option<Cur>,
    body: Vec<u8>,
    poisoned: Option<Violation>,
    /// the most bytes the decoder ever held for a payload, and the capacity of that buffer (for the tests)
    pub peak_len: usize,
    pub peak_cap: usize,
}

impl Decoder {
    pub fn new() -> Decoder {
        Decoder {
            hdr: [0; HEADER],
            hn: 0,
            cur: None,
            body: Vec::new(),
            poisoned: None,
            peak_len: 0,
            peak_cap: 0,
        }
    }

    /// Feeds bytes read from the child. Returns the complete frames that passed every check, or the first violation
    /// (after which the decoder refuses everything: the child is to be killed).
    pub fn feed(&mut self, mut data: &[u8], t: &mut Table) -> Result<Vec<Frame>, Violation> {
        if let Some(v) = &self.poisoned {
            return Err(v.clone());
        }
        let mut out = Vec::new();
        while !data.is_empty() {
            if self.cur.is_none() {
                let n = (HEADER - self.hn).min(data.len());
                self.hdr[self.hn..self.hn + n].copy_from_slice(&data[..n]);
                self.hn += n;
                data = &data[n..];
                if self.hn < HEADER {
                    break;
                }
                self.hn = 0;
                match self.header(t) {
                    Ok(c) => {
                        if c.want == 0 {
                            if let Err(v) = t.accept(c.kind, c.id, &[]) {
                                return Err(self.poison(v));
                            }
                            out.push(Frame {
                                kind: c.kind,
                                id: c.id,
                                payload: Vec::new(),
                            });
                        } else {
                            self.body.clear();
                            self.cur = Some(c);
                        }
                    }
                    Err(v) => return Err(self.poison(v)),
                }
            } else {
                let Some(c) = self.cur.as_ref() else { break };
                let n = (c.want - self.body.len()).min(data.len());
                self.body.reserve_exact(n);
                self.body.extend_from_slice(&data[..n]);
                data = &data[n..];
                self.peak_len = self.peak_len.max(self.body.len());
                self.peak_cap = self.peak_cap.max(self.body.capacity());
                if self.body.len() == c.want {
                    let (kind, id) = (c.kind, c.id);
                    self.cur = None;
                    let payload = std::mem::take(&mut self.body);
                    if let Err(v) = t.accept(kind, id, &payload) {
                        return Err(self.poison(v));
                    }
                    out.push(Frame { kind, id, payload });
                }
            }
        }
        Ok(out)
    }

    fn poison(&mut self, v: Violation) -> Violation {
        self.cur = None;
        self.body = Vec::new();
        self.poisoned = Some(v.clone());
        v
    }

    fn header(&self, t: &Table) -> Result<Cur, Violation> {
        let h = &self.hdr;
        let len = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
        let (ver, kind) = (h[4], h[5]);
        let id = u32::from_le_bytes([h[6], h[7], h[8], h[9]]);
        if len < 6 {
            return Err(Violation::TooShort(len));
        }
        if ver != VERSION {
            return Err(Violation::Version(ver));
        }
        if !matches!(kind, A_OK | A_ERROR | A_CANCELLED | A_PROGRESS) {
            return Err(Violation::UnknownKind(kind));
        }
        if t.done.contains(&id) {
            return Err(Violation::DuplicateId(id));
        }
        let Some(p) = t.pending.get(&id) else {
            return Err(Violation::UnknownId(id));
        };
        let legal = match kind {
            A_OK | A_ERROR => true,
            A_CANCELLED => p.cancelled,
            _ => p.req_kind == K_SEARCH,
        };
        if !legal || (p.req_kind == K_HELLO && kind != A_OK) {
            return Err(Violation::WrongKind {
                kind,
                req_kind: p.req_kind,
            });
        }
        let bound = match kind {
            A_OK => p.ok_max,
            A_ERROR => 1 + ERR_MSG_MAX,
            A_CANCELLED => 20,
            _ => 8,
        };
        let declared = u64::from(len - 6);
        if declared > bound as u64 {
            return Err(Violation::TooLarge {
                declared,
                bound: bound as u64,
            });
        }
        Ok(Cur {
            kind,
            id,
            want: declared as usize,
        })
    }
}

fn u32_at(p: &[u8], at: usize) -> Option<u32> {
    p.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

impl Table {
    /// The checks on a complete payload, and the state change a final answer brings.
    fn accept(&mut self, kind: u8, id: u32, p: &[u8]) -> Result<(), Violation> {
        let Some(pend) = self.pending.get(&id).cloned() else {
            return Err(Violation::UnknownId(id));
        };
        match kind {
            A_PROGRESS => {
                let (Some(done), Some(total)) = (u32_at(p, 0), u32_at(p, 4)) else {
                    return Err(Violation::BadPayload("progress needs 8 bytes"));
                };
                if p.len() != 8 || total != self.pages || done > total {
                    return Err(Violation::BadPayload("progress outside the document"));
                }
                if let Some((d0, _)) = pend.progress
                    && done < d0
                {
                    return Err(Violation::BadPayload("progress went backwards"));
                }
                if let Some(e) = self.pending.get_mut(&id) {
                    e.progress = Some((done, total));
                }
                return Ok(());
            }
            A_ERROR => {
                let Some(&k) = p.first() else {
                    return Err(Violation::BadPayload("error without a kind"));
                };
                if !(E_FAILED..=E_FORMAT).contains(&k) || std::str::from_utf8(&p[1..]).is_err() {
                    return Err(Violation::BadPayload("error kind or text"));
                }
            }
            A_CANCELLED => {
                if p.len() != 20 {
                    return Err(Violation::BadPayload("cancelled needs 20 bytes"));
                }
            }
            _ => self.check_ok(&pend, p)?,
        }
        // a final answer
        self.pending.remove(&id);
        self.done.insert(id);
        if kind == A_OK && pend.req_kind == K_OPEN {
            let n = u32_at(p, 8).unwrap_or(0) as usize;
            self.pages = n as u32;
            self.sizes = (0..n)
                .map(|i| {
                    let a = f32::from_bits(u32_at(p, 12 + 8 * i).unwrap_or(0));
                    let b = f32::from_bits(u32_at(p, 16 + 8 * i).unwrap_or(0));
                    (a, b)
                })
                .collect();
        }
        Ok(())
    }

    fn check_ok(&self, pend: &Pend, p: &[u8]) -> Result<(), Violation> {
        let bad = |w: &'static str| Err(Violation::BadPayload(w));
        match pend.req_kind {
            K_HELLO => {
                if std::str::from_utf8(p).is_err() {
                    return bad("hello is not text");
                }
            }
            K_OPEN => {
                let Some(n) = u32_at(p, 8) else {
                    return bad("open answer is too short");
                };
                if n > MAX_PAGES || p.len() != 12 + 8 * n as usize {
                    return bad("open answer: page count and length disagree");
                }
                for i in 0..n as usize {
                    let a = f32::from_bits(u32_at(p, 12 + 8 * i).unwrap_or(0));
                    let b = f32::from_bits(u32_at(p, 16 + 8 * i).unwrap_or(0));
                    if !(a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0) {
                        return bad("open answer: a page size is not a positive number");
                    }
                }
            }
            K_RENDER => {
                let Some((mw, mh, png)) = pend.render else {
                    return bad("render answer without a bound");
                };
                let (Some(w), Some(h)) = (u32_at(p, 16), u32_at(p, 20)) else {
                    return bad("render answer is too short");
                };
                if w == 0 || h == 0 || w > mw || h > mh {
                    return bad("render answer: picture bigger than the request allows");
                }
                let data = &p[24..];
                if png {
                    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
                        return bad("render answer: not a PNG");
                    }
                } else if data.len() != w as usize * h as usize * 4 {
                    return bad("render answer: raw size disagrees with the dimensions");
                }
            }
            K_SEARCH => {
                let (Some(total), Some(n)) = (u32_at(p, 16), u32_at(p, 20)) else {
                    return bad("search answer is too short");
                };
                if n > self.pages || p.len() != 24 + 8 * n as usize {
                    return bad("search answer: pair count and length disagree");
                }
                let (mut sum, mut last) = (0u64, None::<u32>);
                for i in 0..n as usize {
                    let (Some(pg), Some(c)) = (u32_at(p, 24 + 8 * i), u32_at(p, 28 + 8 * i)) else {
                        return bad("search answer is too short");
                    };
                    if pg >= self.pages || last.is_some_and(|l| pg <= l) || c == 0 {
                        return bad("search answer: pages out of order or outside the document");
                    }
                    last = Some(pg);
                    sum += u64::from(c);
                }
                if sum != u64::from(total) {
                    return bad("search answer: total disagrees with the pairs");
                }
            }
            K_TEXT | K_OUTLINE | K_LINKS => {
                if std::str::from_utf8(p).is_err() {
                    return bad("text answer is not UTF-8");
                }
            }
            K_PING | K_CLOSE => {
                if !p.is_empty() {
                    return bad("this answer has no payload");
                }
            }
            _ => return bad("answer to a request that takes none"),
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// The seeded random test (also run by the probe, with the seed printed)
// ------------------------------------------------------------------------------------------------

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

#[derive(Default, Debug)]
pub struct FuzzReport {
    #[allow(dead_code)] // read by the Debug print of the test
    pub seed: u64,
    pub random_frames: usize,
    pub mutations: usize,
    pub accepted_frames: usize,
    pub rejected: usize,
    pub panics: usize,
    /// accepted frames that break an independent invariant (id not pending, kind illegal, payload over its bound)
    pub invariant_breaks: usize,
    /// the largest buffer capacity any decoder reached and the largest bound of its table
    pub peak_cap: usize,
    pub max_bound: usize,
    pub over_bound: usize,
    /// constructed violations (one class each) and how many were refused
    pub violations_tried: usize,
    pub violations_refused: usize,
}

fn fuzz_table() -> Table {
    let mut t = Table::new();
    t.pages = 10;
    t.sizes = vec![(612.0, 792.0); 10];
    t.expect_hello();
    let reqs = [
        (
            1,
            Req::Search {
                query: "alpha".into(),
            },
        ),
        (
            2,
            Req::Render {
                page: 0,
                bucket: 20,
                png: false,
            },
        ),
        (
            3,
            Req::Render {
                page: 1,
                bucket: 20,
                png: true,
            },
        ),
        (4, Req::Open { password: None }),
        (5, Req::Text { page: 2 }),
        (6, Req::Ping),
        (7, Req::Outline),
        (8, Req::Links { page: 3 }),
    ];
    for (id, r) in &reqs {
        let _ = t.expect(*id, r);
    }
    t.mark_cancelled(1);
    t
}

/// valid frames for the table of `fuzz_table`
fn valid_frames() -> Vec<Vec<u8>> {
    let mut f = Vec::new();
    f.push(encode(A_OK, 0, b"LOAD\t1\n"));
    f.push(encode(A_PROGRESS, 1, &[3, 0, 0, 0, 10, 0, 0, 0]));
    let mut s = vec![0u8; 16];
    s.extend_from_slice(&3u32.to_le_bytes());
    s.extend_from_slice(&2u32.to_le_bytes());
    for (p, c) in [(1u32, 1u32), (4, 2)] {
        s.extend_from_slice(&p.to_le_bytes());
        s.extend_from_slice(&c.to_le_bytes());
    }
    f.push(encode(A_OK, 1, &s));
    f.push(encode(A_CANCELLED, 1, &[0u8; 20]));
    let (mw, mh) = render_bounds(612.0, 792.0, 20);
    let mut r = vec![0u8; 16];
    r.extend_from_slice(&mw.to_le_bytes());
    r.extend_from_slice(&mh.to_le_bytes());
    r.extend(std::iter::repeat_n(7u8, mw as usize * mh as usize * 4));
    f.push(encode(A_OK, 2, &r));
    let mut r = vec![0u8; 16];
    r.extend_from_slice(&4u32.to_le_bytes());
    r.extend_from_slice(&4u32.to_le_bytes());
    r.extend_from_slice(b"\x89PNG\r\n\x1a\nxxxx");
    f.push(encode(A_OK, 3, &r));
    let mut o = vec![0u8; 8];
    o.extend_from_slice(&2u32.to_le_bytes());
    for _ in 0..2 {
        o.extend_from_slice(&612f32.to_bits().to_le_bytes());
        o.extend_from_slice(&792f32.to_bits().to_le_bytes());
    }
    f.push(encode(A_OK, 4, &o));
    f.push(encode(A_OK, 5, b"text layer digest"));
    f.push(encode(A_OK, 6, b""));
    f.push(encode(A_ERROR, 7, &[E_FAILED, b'x']));
    f.push(encode(A_OK, 8, b"links digest"));
    f
}

fn run_decoder(frames: &[u8], chunks: &mut Rng, rep: &mut FuzzReport, expect_error: bool) -> bool {
    let mut t = fuzz_table();
    let before = t.clone();
    let bound = t.max_bound();
    let mut d = Decoder::new();
    let mut errored = false;
    let mut accepted = Vec::new();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut at = 0;
        while at < frames.len() {
            let n = (1 + chunks.below(48) as usize).min(frames.len() - at);
            match d.feed(&frames[at..at + n], &mut t) {
                Ok(v) => accepted.extend(v),
                Err(_) => return Err(()),
            }
            at += n;
        }
        Ok(())
    }));
    match res {
        Err(_) => rep.panics += 1,
        Ok(Err(())) => {
            errored = true;
            rep.rejected += 1;
        }
        Ok(Ok(())) => {}
    }
    for f in &accepted {
        rep.accepted_frames += 1;
        let ok = before.pending.get(&f.id).is_some_and(|p| {
            f.payload.len() <= p.ok_max.max(1 + ERR_MSG_MAX)
                && (matches!(f.kind, A_OK | A_ERROR)
                    || (f.kind == A_CANCELLED && p.cancelled)
                    || (f.kind == A_PROGRESS && p.req_kind == K_SEARCH))
        });
        if !ok {
            rep.invariant_breaks += 1;
        }
    }
    rep.peak_cap = rep.peak_cap.max(d.peak_cap);
    rep.max_bound = rep.max_bound.max(bound);
    if d.peak_cap > bound || d.peak_len > bound {
        rep.over_bound += 1;
    }
    if expect_error {
        rep.violations_tried += 1;
        if errored {
            rep.violations_refused += 1;
        }
    }
    errored
}

/// `n` random byte strings, `n` random headers with a chosen length field, `n` mutations of valid frames, and one
/// constructed violation per class and frame; deterministic for a seed.
pub fn fuzz_run(seed: u64, n: usize) -> FuzzReport {
    let mut rng = Rng(seed | 1);
    let mut chunks = Rng(seed.rotate_left(17) | 1);
    let mut rep = FuzzReport {
        seed,
        ..FuzzReport::default()
    };
    // 1. random bytes of random length
    for _ in 0..n {
        let len = rng.below(300) as usize;
        let b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        rep.random_frames += 1;
        run_decoder(&b, &mut chunks, &mut rep, false);
    }
    // 2. a plausible header (valid version, a kind, an id) with a length field from the interesting values
    for _ in 0..n {
        let kind = [A_OK, A_ERROR, A_CANCELLED, A_PROGRESS, 0, 0x7f, 0xff][rng.below(7) as usize];
        let id = if rng.below(4) == 0 {
            rng.next() as u32
        } else {
            rng.below(10) as u32
        };
        let len: u32 = match rng.below(6) {
            0 => 0,
            1 => 6 + rng.below(64) as u32,
            2 => 6 + rng.below(2_000_000) as u32,
            3 => u32::MAX,
            4 => u32::MAX - rng.below(100) as u32,
            _ => rng.next() as u32,
        };
        let mut b = len.to_le_bytes().to_vec();
        b.push(if rng.below(8) == 0 {
            rng.next() as u8
        } else {
            VERSION
        });
        b.push(kind);
        b.extend_from_slice(&id.to_le_bytes());
        let fill = rng.below(400) as usize;
        b.extend((0..fill).map(|_| rng.next() as u8));
        rep.random_frames += 1;
        run_decoder(&b, &mut chunks, &mut rep, false);
    }
    // 3. mutations of valid frames
    let valid = valid_frames();
    for _ in 0..n {
        let mut b = valid[rng.below(valid.len() as u64) as usize].clone();
        for _ in 0..1 + rng.below(3) {
            match rng.below(5) {
                0 if !b.is_empty() => {
                    let i = rng.below(b.len() as u64) as usize;
                    b[i] ^= 1 << rng.below(8);
                }
                1 if !b.is_empty() => {
                    let i = rng.below(b.len() as u64) as usize;
                    b[i] = rng.next() as u8;
                }
                2 => {
                    let k = rng.below(b.len() as u64 + 1) as usize;
                    b.truncate(k);
                }
                3 => b.extend((0..rng.below(40)).map(|_| rng.next() as u8)),
                _ if b.len() >= 4 => {
                    let l = (rng.next() as u32).to_le_bytes();
                    b[..4].copy_from_slice(&l);
                }
                _ => {}
            }
        }
        rep.mutations += 1;
        run_decoder(&b, &mut chunks, &mut rep, false);
    }
    // 4. constructed violations: each must be refused
    for good in &valid {
        let mut variants: Vec<Vec<u8>> = Vec::new();
        let mut v = good.clone();
        v[4] = 2;
        variants.push(v); // wrong version
        let mut v = good.clone();
        v[5] = 0x55;
        variants.push(v); // unknown kind
        let mut v = good.clone();
        v[6..10].copy_from_slice(&999u32.to_le_bytes());
        variants.push(v); // unknown id
        let mut v = good.clone();
        v[..4].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        variants.push(v); // a length field of nearly 4 GB
        let mut v = good.clone();
        v[..4].copy_from_slice(&3u32.to_le_bytes());
        variants.push(v); // a length field shorter than a header
        let mut twice = good.clone(); // the same final answer twice (does not apply to Progress)
        twice.extend_from_slice(good);
        if good[5] != A_PROGRESS {
            variants.push(twice);
        }
        for v in variants {
            run_decoder(&v, &mut chunks, &mut rep, true);
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_with_search(pages: u32) -> Table {
        let mut t = Table::new();
        t.pages = pages;
        t.sizes = vec![(612.0, 792.0); pages as usize];
        t.expect(1, &Req::Search { query: "a".into() }).unwrap();
        t
    }

    #[test]
    fn a_valid_search_answer_in_one_byte_pieces() {
        let mut t = table_with_search(5);
        let mut s = vec![0u8; 16];
        s.extend_from_slice(&2u32.to_le_bytes());
        s.extend_from_slice(&1u32.to_le_bytes());
        s.extend_from_slice(&3u32.to_le_bytes());
        s.extend_from_slice(&2u32.to_le_bytes());
        let f = encode(A_OK, 1, &s);
        let mut d = Decoder::new();
        let mut got = 0;
        for b in &f {
            got += d.feed(&[*b], &mut t).unwrap().len();
        }
        assert_eq!(got, 1);
        assert!(t.pending.is_empty() && t.done.contains(&1));
    }

    #[test]
    fn the_length_field_is_checked_before_any_payload_is_stored() {
        let mut t = table_with_search(5);
        let mut d = Decoder::new();
        let mut h = 0xFFFF_FFF0u32.to_le_bytes().to_vec();
        h.extend_from_slice(&[VERSION, A_OK]);
        h.extend_from_slice(&1u32.to_le_bytes());
        let e = d.feed(&h, &mut t).unwrap_err();
        assert!(matches!(e, Violation::TooLarge { .. }));
        assert_eq!(d.peak_cap, 0, "no payload buffer was ever grown");
        // and the decoder stays refused
        assert!(d.feed(&[0], &mut t).is_err());
    }

    #[test]
    fn a_duplicate_and_an_unknown_id_are_violations() {
        let mut t = table_with_search(5);
        let ok = encode(A_OK, 1, &{
            let mut s = vec![0u8; 16];
            s.extend_from_slice(&[0; 8]);
            s
        });
        let mut d = Decoder::new();
        assert!(d.feed(&ok, &mut t).is_ok());
        assert_eq!(d.feed(&ok, &mut t).unwrap_err(), Violation::DuplicateId(1));
        let mut d = Decoder::new();
        assert_eq!(
            d.feed(&encode(A_OK, 77, b""), &mut t).unwrap_err(),
            Violation::UnknownId(77)
        );
    }

    #[test]
    fn cancelled_is_legal_only_after_a_cancel() {
        let mut t = table_with_search(5);
        let mut d = Decoder::new();
        let f = encode(A_CANCELLED, 1, &[0u8; 20]);
        assert!(matches!(
            d.feed(&f, &mut t).unwrap_err(),
            Violation::WrongKind { .. }
        ));
        let mut t = table_with_search(5);
        t.mark_cancelled(1);
        assert_eq!(Decoder::new().feed(&f, &mut t).unwrap().len(), 1);
    }

    #[test]
    fn the_render_bound_follows_the_request() {
        let mut t = Table::new();
        t.pages = 1;
        t.sizes = vec![(612.0, 792.0)];
        t.expect(
            1,
            &Req::Render {
                page: 0,
                bucket: 100,
                png: false,
            },
        )
        .unwrap();
        let (w, h) = render_bounds(612.0, 792.0, 100);
        assert_eq!((w, h <= 795), (612, true));
        assert!(t.pending[&1].ok_max >= 24 + 612 * 792 * 4);
        assert!(t.pending[&1].ok_max <= 24 + 612 * 795 * 4);
        assert!(
            t.expect(
                2,
                &Req::Render {
                    page: 1,
                    bucket: 100,
                    png: false
                }
            )
            .is_err()
        );
    }

    #[test]
    fn seeded_random_frames_never_break_the_decoder() {
        let seed = 0x0051_5441_0000_0001;
        let r = fuzz_run(seed, 10_000);
        eprintln!("S4A fuzz seed {seed:#x}: {r:?}");
        assert_eq!(r.panics, 0);
        assert_eq!(r.invariant_breaks, 0);
        assert_eq!(r.over_bound, 0, "a decoder held more than its bound");
        assert_eq!(
            r.violations_tried, r.violations_refused,
            "a violation was accepted"
        );
        assert!(r.random_frames >= 20_000 && r.mutations == 10_000);
    }
}
