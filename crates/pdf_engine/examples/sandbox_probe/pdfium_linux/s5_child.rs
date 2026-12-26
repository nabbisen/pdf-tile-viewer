//! RFC 051 spike S5 (Linux), the child side: PDFium on a document the parent handed over as a descriptor, answering
//! with **numbers and fixed codes only** (never a text of the document, never an error text of PDFium). A probe, not
//! shipped. Handoff: `rfcs/handoffs/release-2.2.0/051-spike-s5-real-documents-linux.md`.
//!
//! The channel is **two pipes**, not a socket (constraint 4: the program opens no network socket): descriptor 3 =
//! requests (from the parent), descriptor 5 = answers (to the parent), descriptor 4 = the document (read-only).
//!
//! Start order, as in S3b: (1) the dump switch (core limit 0, not dumpable) before anything else; (2) PDFium is loaded;
//! (3) for the restricted child: `no_new_privs`, Landlock with read-only access to the font folders (the allowance A7),
//! and the S3b allow list as a seccomp filter in **trap** mode with a `SIGSYS` handler that records the call numbers it
//! refuses (constraint 3: from inside the probe, no tracing); (4) the READY answer; (5) the requests.

use super::*;
use std::io::{Read, Seek, SeekFrom};

pub(super) const REQ_FD: RawFd = 3;
pub(super) const ANS_FD: RawFd = 5;

// requests
pub(super) const Q5_OPEN: u8 = 1;
pub(super) const Q5_TILE: u8 = 2;
pub(super) const Q5_SEARCH: u8 = 3;
pub(super) const Q5_TEXT: u8 = 4;
pub(super) const Q5_REFUSED: u8 = 5;
/// test hook (only with `--s5-test-hooks`): the child makes one call that is not on the allow list
pub(super) const Q5_TEST_CALL: u8 = 200;
// answers
pub(super) const R5_OPEN: u8 = 10;
pub(super) const R5_FAIL: u8 = 11;
pub(super) const R5_TILE: u8 = 12;
pub(super) const R5_PROGRESS: u8 = 13;
pub(super) const R5_SEARCH: u8 = 14;
pub(super) const R5_TEXT: u8 = 15;
pub(super) const R5_REFUSED: u8 = 16;
pub(super) const R5_READY: u8 = 17;
// fixed failure codes (the parent turns them into fixed words)
pub(super) const F_NOT_PDF: u8 = 1;
pub(super) const F_EMPTY: u8 = 2;
pub(super) const F_PASSWORD: u8 = 3;
pub(super) const F_ERROR: u8 = 4;
pub(super) const F_NO_DOC: u8 = 5;

/// The restrictions of the restricted child; true when all three were applied.
fn apply_restricted(folders: &[PathBuf], calls: &[String]) -> bool {
    let nnp = no_new_privs().ends_with(": ok");
    let rules: Vec<(&Path, bool)> = folders.iter().map(|p| (p.as_path(), false)).collect();
    let ll = landlock_apply_rules(&rules, true, "font folders, read-only").ends_with(": ok");
    let sc = seccomp_apply_trap(calls).is_ok();
    nnp && ll && sc
}

fn fail(w: &mut File, code: u8) {
    let _ = write_frame2(w, &[R5_FAIL, code], &[]);
}

/// The first bytes of the file hold the PDF header (PDFium itself accepts it within the first 1024 bytes). Read with
/// `read` and `lseek`, the calls PDFium's own reader makes, so that this check adds no call of its own to the list.
fn header_state(f: &mut File) -> Option<u8> {
    let mut head = [0u8; 1024];
    let n = f.read(&mut head).ok()?;
    f.seek(SeekFrom::Start(0)).ok()?;
    if n == 0 {
        return Some(F_EMPTY);
    }
    if head[..n].windows(5).any(|w| w == b"%PDF-") {
        None
    } else {
        Some(F_NOT_PDF)
    }
}

/// The search of `search_core`, page by page, as S4a's child does it: a progress frame every `pages / 100` pages and
/// the largest time of one page. Answers numbers only: total time, largest page time, hits, and a digest of the
/// per-page counts that only the parent's equality check uses (never printed).
fn search_paged(doc: &Doc<'_>, query: &str, w: &mut File) -> Result<Vec<u8>, ()> {
    let pages = doc.pages().len() as u32;
    let step = (pages / 100).max(1);
    let options = PdfSearchOptions::new();
    let (mut hits, mut max_ns, t0) = (0u32, 0u64, Instant::now());
    let mut pairs: Vec<u8> = Vec::new();
    for (i, page) in doc.pages().iter().enumerate() {
        let i = i as u32;
        let tp = Instant::now();
        let n = page
            .text()
            .and_then(|t| {
                t.search(query, &options)
                    .map(|s| s.iter(PdfSearchDirection::SearchForward).count() as u32)
            })
            .map_err(|_| ())?;
        max_ns = max_ns.max(tp.elapsed().as_nanos() as u64);
        if n > 0 {
            hits += n;
            pairs.extend_from_slice(&i.to_le_bytes());
            pairs.extend_from_slice(&n.to_le_bytes());
        }
        if (i + 1).is_multiple_of(step) || i + 1 == pages {
            let mut p = vec![R5_PROGRESS];
            p.extend_from_slice(&(i + 1).to_le_bytes());
            p.extend_from_slice(&pages.to_le_bytes());
            let _ = write_frame2(w, &p, &[]);
        }
    }
    let mut a = vec![R5_SEARCH];
    a.extend_from_slice(&(t0.elapsed().as_nanos() as u64).to_le_bytes());
    a.extend_from_slice(&max_ns.to_le_bytes());
    a.extend_from_slice(&hits.to_le_bytes());
    a.extend_from_slice(&hash_bytes(&pairs).to_le_bytes());
    Ok(a)
}

pub(super) fn child(args: &[String]) -> ! {
    // the parent started this process with posix_spawn, which cannot set this: the child ends if the parent does
    // SAFETY: a plain prctl
    unsafe {
        libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGKILL as c_long,
            0 as c_long,
            0 as c_long,
            0 as c_long,
        )
    };
    // 1. the dump switch, before anything else (the crash gate: every child this mode starts has it on)
    if !flag(args, "--s5-test-no-dump-switch") {
        let _ = s4a::core_guard();
    }
    let restrict = opt(args, "--restrict").as_deref() != Some("0");
    let hooks = flag(args, "--s5-test-hooks");
    let lib = PathBuf::from(opt(args, "--lib").unwrap_or_default());
    let folders: Vec<PathBuf> = args
        .windows(2)
        .filter(|p| p[0] == "--allow")
        .map(|p| PathBuf::from(&p[1]))
        .collect();
    let calls: Vec<String> = opt(args, "--calls")
        .unwrap_or_default()
        .split(',')
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect();
    // SAFETY: the parent put these descriptors there before the exec
    let mut req = unsafe { File::from_raw_fd(REQ_FD) };
    let mut ans = unsafe { File::from_raw_fd(ANS_FD) };
    // 2. PDFium is loaded before anything is restricted
    let t0 = Instant::now();
    let pdfium = match pdf_engine::loader::bind_from_dir(&lib) {
        Ok((p, _)) => p,
        Err(_) => std::process::exit(6),
    };
    let load_ns = t0.elapsed().as_nanos() as u64;
    // asked before the restrictions: `getrlimit` and `prctl` are not on the allow list
    let dumps_possible = crate::crashgate::dumps_possible_here();
    // 3. the restrictions
    let restricted_ok = if restrict {
        apply_restricted(&folders, &calls)
    } else {
        true
    };
    // 4. ready: whether the restrictions are on, whether a dump could still be written
    let mut ready = vec![R5_READY, u8::from(restricted_ok), u8::from(dumps_possible)];
    ready.extend_from_slice(&load_ns.to_le_bytes());
    let _ = write_frame2(&mut ans, &ready, &[]);
    // 5. serve
    let mut doc: Option<Doc<'_>> = None;
    loop {
        let frame = match read_frame(&mut req, 4096) {
            Ok(f) => f,
            Err(_) => std::process::exit(0),
        };
        let mut rd = Rd { b: &frame, p: 0 };
        match rd.u8() {
            Some(Q5_OPEN) => {
                // SAFETY: descriptor 4 is the document, handed over by the parent
                let dup = unsafe { libc::fcntl(DOC_FD, libc::F_DUPFD_CLOEXEC, 10 as c_long) };
                if dup < 0 {
                    fail(&mut ans, F_ERROR);
                    continue;
                }
                let mut f = unsafe { File::from_raw_fd(dup) };
                if let Some(code) = header_state(&mut f) {
                    fail(&mut ans, code);
                    continue;
                }
                let t = Instant::now();
                match open_core_pw(&pdfium, f, None) {
                    Ok((d, sizes)) => {
                        let mut a = vec![R5_OPEN];
                        a.extend_from_slice(&(t.elapsed().as_nanos() as u64).to_le_bytes());
                        a.extend_from_slice(&(sizes.len() as u32).to_le_bytes());
                        doc = Some(d);
                        let _ = write_frame2(&mut ans, &a, &[]);
                    }
                    Err(e) => fail(
                        &mut ans,
                        if e.contains("assword") {
                            F_PASSWORD
                        } else {
                            F_ERROR
                        },
                    ),
                }
            }
            Some(Q5_TILE) => {
                let (Some(page), Some(bucket)) = (rd.u32(), rd.u16()) else {
                    fail(&mut ans, F_ERROR);
                    continue;
                };
                let Some(d) = doc.as_ref() else {
                    fail(&mut ans, F_NO_DOC);
                    continue;
                };
                match render_core(d, page, bucket).and_then(|(w, h, rgba, render_ns)| {
                    let t = Instant::now();
                    let png = encode_png(&rgba, w, h)?;
                    Ok((w, h, render_ns, t.elapsed().as_nanos() as u64, png))
                }) {
                    Ok((w, h, render_ns, encode_ns, png)) => {
                        let mut a = vec![R5_TILE];
                        a.extend_from_slice(&render_ns.to_le_bytes());
                        a.extend_from_slice(&encode_ns.to_le_bytes());
                        a.extend_from_slice(&w.to_le_bytes());
                        a.extend_from_slice(&h.to_le_bytes());
                        a.extend_from_slice(&hash_bytes(&png).to_le_bytes());
                        let _ = write_frame2(&mut ans, &a, &png);
                    }
                    Err(_) => fail(&mut ans, F_ERROR),
                }
            }
            Some(Q5_SEARCH) => {
                let q = String::from_utf8_lossy(rd.rest()).into_owned();
                let Some(d) = doc.as_ref() else {
                    fail(&mut ans, F_NO_DOC);
                    continue;
                };
                match search_paged(d, &q, &mut ans) {
                    Ok(a) => {
                        let _ = write_frame2(&mut ans, &a, &[]);
                    }
                    Err(()) => fail(&mut ans, F_ERROR),
                }
            }
            Some(Q5_TEXT) => {
                let Some(page) = rd.u32() else {
                    fail(&mut ans, F_ERROR);
                    continue;
                };
                let Some(d) = doc.as_ref() else {
                    fail(&mut ans, F_NO_DOC);
                    continue;
                };
                let t = Instant::now();
                match text_digest(d, page) {
                    Ok(digest) => {
                        let mut a = vec![R5_TEXT];
                        a.extend_from_slice(&(t.elapsed().as_nanos() as u64).to_le_bytes());
                        a.extend_from_slice(&hash_bytes(digest.as_bytes()).to_le_bytes());
                        let _ = write_frame2(&mut ans, &a, &[]);
                    }
                    Err(_) => fail(&mut ans, F_ERROR),
                }
            }
            Some(Q5_REFUSED) => {
                let v = refused_numbers();
                let mut a = vec![R5_REFUSED];
                a.extend_from_slice(&(v.len() as u32).to_le_bytes());
                for n in v {
                    a.extend_from_slice(&n.to_le_bytes());
                }
                let _ = write_frame2(&mut ans, &a, &[]);
            }
            Some(Q5_TEST_CALL) if hooks => {
                // SAFETY: a plain call that is not on the allow list; under the trap it returns -1 (EPERM)
                let r = unsafe { libc::syscall(libc::SYS_getpid) };
                let mut a = vec![R5_TEXT];
                a.extend_from_slice(&0u64.to_le_bytes());
                a.extend_from_slice(&(r as u64).to_le_bytes());
                let _ = write_frame2(&mut ans, &a, &[]);
            }
            _ => fail(&mut ans, F_ERROR),
        }
    }
}
