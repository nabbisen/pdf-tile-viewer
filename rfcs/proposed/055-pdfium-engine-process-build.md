---
project: PDF Tile Viewer
document_family: 2.4.0 candidate RFCs
language: English
date: 2027-01-02
status: Proposed — build design for RFC 051 after its spike; owner decisions in § 10; nothing is built until they are answered
baseline: PDF Tile Viewer 2.2.0 plus the 2.3.0 line (RFC 049 search job, RFC 032, PNG level 2), unreleased
priority: 2.4.0 candidate (the release after 2.3.0); stage 1 everywhere, stage 2 on Linux only
depends_on: RFC 051 (spike results § 12), RFC 049, RFC 016, RFC 035, RFC 036
---

# RFC 055 — PDFium in its own process: how it is built, in what order, and what may be said about it

## 1. Summary

RFC 051 asked whether PDFium can run in a second process, be denied things, and what that costs. The spike (S1–S5, 2026-12-21 to 12-30) answered for Linux, Windows and macOS with numbers. This RFC turns the answers into a **build**:

- **Stage 1 — stability, all three systems.** PDFium runs in a small helper program. A page that hangs or crashes PDFium no longer freezes or closes the app; **Stop and closing a document always work**. No security claim is made for stage 1.
- **Stage 2 — restrictions, per system, only where proven.** **Linux** in this build (Landlock + seccomp, measured: files, network, programs and the parent's memory denied; PDFium answers equal). **Windows** and **macOS** are *not* in this build: each has an open question the spike could not close (§ 6). They ship stage 1 and say so.
- **No new setting, no dialog, no silent fallback.** What the app says about itself is earned by a self-test that watches refusals (RFC 051 § 9a R2).

The design is the smallest form the evidence supports. Where the spike left a choice open (allow-list or deny-list, where the PNG is made, what a deadline is) this RFC decides, with the reason beside it, and marks what the build must still measure.

## 2. What the spike established, and what it did not

Established (RFC 051 § 12 holds the evidence; only what this design stands on is repeated):

| Fact | Measured | Used for |
|---|---|---|
| A child starts in 5 ms (Linux), ~45 ms restart incl. reopen on Windows/macOS; reopen of a 5000-page file 280 ms | S3, S4a, S4b | lazy start; restart is cheap enough to be the answer to a hang |
| Open, tile, warm search equal to in-process within noise; +6–9 MB resident; helper a few MB | S3 | one helper, no pooling |
| Every injected fault (13 on Linux, 8 on Windows and macOS) detected, child reaped, retry delivered, answers equal | S4a, S4b | the supervisor shape and the protocol |
| Crash artefacts: Linux core dump holds document memory; Windows default writes a minidump with the page text; macOS `.ips` holds no document text | S4a2, S4c | the child switches dumps off as its first act (Linux, Windows) |
| PNG encode is 70–90 % of a large tile; raw pixels cost about +10 ms at scale 5.0 | S3, S3c, S5 | PNG is made in the parent (§ 4.3) |
| A fixed watchdog kills healthy work on a slow machine; a learned deadline (D2ab) does not | S4a, S4b, S4c | § 4.6 |
| Linux: Landlock + seccomp deny what the RFC 051 table lists; PDFium works under them with read access to four font folders; the allow-list filter (17 calls) works but fails silently when a call is missing | S1, S3, S3b | § 5.1 |
| Windows: AppContainer needs a registered profile and folder grants; the self-test as designed does not work; **MSIX unproven** | S2b, S3c | § 6.1 |
| macOS: Seatbelt works, is deprecated, and the profile must be derived per OS version; builds unsigned; Intel and SIP-on untried | S2, S3c | § 6.2 |

**Not established, and therefore not assumed anywhere below:** Flatpak; kernels without Landlock; other architectures and C libraries; real user documents beyond the six public ones; Windows inside an MSIX package; the web view's behaviour under memory pressure from a restarted engine; any real-window or Windows/macOS user feeling.

## 3. What is true in the code today (checked 2027-01-02)

- The app reaches PDFium only through `pdf_engine::worker::EngineHandle`: a cloneable handle whose methods send plain-data commands to one thread that runs `serve(&mut PdfiumHost(PdfEngine), &receiver, &clock)`. **That handle is the seam.** The child process is a second implementation behind the same methods (open, open with password, close, render page, start/cancel search, text layer, outline, links, shutdown). The app's screens, the cache and the scheduler do not change.
- `engine_boot::boot_engine` resolves the PDFium directory under the RFC 016 / 036 rules (bundled folder next to the executable; an environment variable only in development and test modes). The helper is found the same way (§ 4.2).
- There is **no Diagnostics screen**: RFC 051 § 5.7 wrote "Diagnostics" for a place that does not exist (my error). The only engine-related surfaces are the engine error panel (with a "Diagnostic detail" line) and the documentation. § 7 decides where the self-test's result is shown.
- RFC 049 made search a job of units of at most 50 ms (at least one page) on the engine thread; its messages are plain data (a scan test forbids `Arc`, channels, closures). PNG encoding is `pdf_engine::render::encode_png` (level 2, adaptive; 2.3.0).

## 4. Design (stage 1)

### 4.1 Two programs, one protocol crate
- **`pdf-tile-engine`** (the helper): a small executable whose dependency closure is `pdf_engine`, `domain` and the protocol crate **only**. A test asserts `cargo tree` of the helper contains no GUI crate (`dioxus*`, `wry`, `tao`, `gtk*`, `webkit*`, and the web-view libraries): the restricted process must not load what it does not need.
- **Protocol crate** (name for the build; a sixth crate, no PDFium dependency, depended on by the helper and by the parent's supervisor): message types, framing, size bounds, encoder and decoder. Plain data only: ids, enums, numbers, rectangles, text, byte vectors of a computed length.
- **Parent side:** the `EngineHandle` methods become a supervisor that talks to the child. The in-process engine code (`PdfEngine`, `serve`) is **the code the helper runs**, and the harness of the tests; the *app* has no path that runs PDFium in its own process (a source-scan guard: `app` and `app_services` do not call the in-process spawn).
- **One command builds both programs** (`cargo build --workspace` is the documented form; `cargo run -p app` must not start with a missing helper in a way that confuses a developer: the error says "build the helper: <command>"). Where the helper lives in the workspace (its own package or a second binary of an existing one) is the dev team's choice, under the closure test above.

### 4.2 Starting the helper
- **Lazily, on the first document open** (a dashboard-only session starts nothing). One child per app.
- **Only by an absolute path inside the installation** (next to the executable, the same rule as the PDFium folder); never `PATH`, working directory, setting or environment variable. In development and test modes an explicit path from the variable used for PDFium today is allowed (RFC 016 § 6 precedent). A missing, unreadable or wrong-version helper is **an engine error shown as such**, not a fallback (RFC 051 § 9a R4(b)).
- **Handshake** first: helper sends protocol version and its own build identifier; the parent refuses anything else (a zip unpacked over an older install must not run a mismatched pair).
- **The child dies with the parent**: Linux parent-death signal, with the child spawned **from a thread that lives as long as the supervisor** (S4a: the signal follows the spawning thread); Windows job object with kill-on-close; macOS kqueue watcher given the parent's pid on its command line and re-checking `getppid()` (S4c: 0 of 20 survivors). A busy child survives on every system without further help (S4c): the supervisor's own end of the channel closing is the second line; the per-request deadline is the third.
- **First acts of the child, before it reads any message:** switch off dumps of its own crash (Linux: core limit 0 and not dumpable; Windows: `SetErrorMode` flags and `WerSetFlags`); on Linux stage 2 also applies the restrictions here, before any thread exists (S1: a restriction applied to one thread leaves earlier threads unrestricted). The child prints nothing that contains document text, paths or the password (no log of requests).

### 4.3 What crosses, and in which direction
- **The file is handed over, not named.** The parent opens it read-only and gives the child the open handle (an inherited descriptor; on Windows an explicit inheritance list of exactly the handles needed); the child reads through `load_pdf_from_reader`. The path never reaches the child. The parent keeps its handle so a restart can reopen.
- **The password** is sent over the channel, lives in the child and, for a restart, in the parent; the parent already holds it when the person types it. Stated in the docs; not claimed erased.
- **Pixels: the child returns raw RGBA of exactly the requested size; the parent encodes the PNG.** Reason: a PNG made by a compromised child is attacker-chosen input to the web view's image decoder; raw pixels of a size the parent computed from the request are not. Cost (S3, S3c): about +10 ms at scale 5.0 on Linux, offset by a gain the spike did not count: with encoding in the parent the child can render the next tile while the parent encodes the last (§ 4.4). The parent allocates from its own computed size, **never from a length the child sent**.
- **Bounds.** Every message kind has a maximum size computed from the request (a tile of w×h returns exactly w×h×4 bytes; a search reply is bounded by the pages asked; text layer, outline and link replies are bounded by caps the build derives from the largest legitimate values in the six public documents and the fixtures, with the basis written next to each cap). Anything outside the schema, oversize, wrong version, unknown or duplicate request id, or invalid UTF-8 is a **protocol violation**: the parent kills the child and treats it as a crash.
- **Strings from the child are untrusted data**: displayed as text; link targets still pass `uri_policy` at click time (unchanged).

### 4.4 Where the PNG is encoded (no new design beyond one thread)
One dedicated **encode thread** in the parent takes `(rgba, w, h)` and returns the PNG bytes through the existing result path; no pool. Purpose: the supervisor never blocks on encoding, so the child is never idle waiting for it. Whether a second encode thread helps is **not claimed**; the build measures the one thread against the in-process baseline (§ 8, gate T).

### 4.5 Search across the boundary
A search job is a series of small requests: "search pages a.. within a budget of 50 ms (at least one page)"; the child answers hits and the next page; the parent owns the job, the progress (newest value, at most 10 per second) and Stop. **Cancel is a message seen between units** (cooperative, 0.24 ms in S4a); if the child does not answer within the grace the parent kills it (§ 4.6). Results must equal the in-process command bit for bit (RFC 049 kept it as the reference for this).

### 4.6 Failure policy (the proven shape, with constants re-derived)
- **Classes (S4b D):** a *crash or violation* is a fact: counted and remembered per (document, page, operation); the same request is retried **at most once on a new child**, then the tile shows the existing "could not be displayed" state and a search says so. A *timeout* is a guess: counted apart, never remembered as poison, so a slow machine does not refuse the document. A cap on **consecutive** failures, reset by any success, stops a hostile document from making a restart loop; a cumulative cap per document is **not** used (S4a: it refuses the whole document after two failed requests).
- **Deadlines are learned** (S4c D2ab): per request class and per pixel count, from answers actually seen, with a floor; learning also from timeouts. **All constants in the spike are test values.** The build re-derives them on the new answer times (now render + raw transfer, not render + PNG + transfer, so shorter than the S4 figures: at scale 5.0 S3 measured 17 ms render + about 27 ms raw transfer against 115 ms with the PNG), on the S5 documents and on the CI runners, and writes the basis next to each number. The grace after Stop or closing a document is one cooperative unit (50 ms) plus the largest healthy unit answer observed, measured, floor and reasoning written.
- **What the person sees:** one calm, specific line on the thing concerned: the tile's existing state; the search status; the open error. Proposed wording (final wording is the slice's, both languages, no counts, no dialog): search "The search could not be completed. Try again."; open "This file could not be opened. The PDF engine stopped while reading it." The Japanese is a first version until the owner reads it.
- **Invariant (RFC 051 § 9a R3):** the child holds nothing that cannot be rebuilt; a kill at any moment loses no user data. Stop and Close are tested with a deliberately hanging child.

## 5. Design (stage 2, Linux only in this build)

### 5.1 Restrictions
- Landlock (ABI probed at run time; networking rules where the ABI has them) **plus** seccomp-bpf, applied together, before any thread starts. The spike showed their gaps do not overlap and neither is enough alone (S1).
- **Files:** the allowance is the handed descriptor, plus **read access to the four font folders PDFium lists** (S3b: all 27 documents equal to unrestricted, Japanese included, +3.5 ms for the first open). Nothing in the home folder; nothing is written anywhere.
- **Seccomp: a deny list in this build; the allow list is not adopted.** Reason: the S3b allow list (17 calls, 429/429 equal) is only as complete as its corpus, per architecture and C library, and **a missing call ends in a hang or in silently wrong pixels** (a refused font-scan call draws the wrong font) for one document in the field. That violates "robust" in the way the person can least understand. The deny list cannot do that: an unforeseen call simply works as it does today. What the deny list leaves (outcome F: kernel bugs through allowed calls) is stated in the docs, not denied. The allow list stays a later hardening that needs a broad corpus and per-architecture evidence; it is never adopted as the only line.
- **Fonts are a canary:** PDFium's font folder list is hard-coded, so a font canary (a non-embedded installed font and a non-embedded Japanese font) runs on **every PDFium pin change** (to be added to the PDFium pin-change steps).
- **Degrade:** kernel without Landlock or below the needed ABI, or a policy that forbids it: no file/network denial, stage 1 only, **and the label says so, including that the parent's memory may then be readable through `/proc` where the ptrace setting allows it** (S1).

### 5.2 The self-test (labels are earned)
At start the child attempts, **harmlessly**, what it is forbidden to do and reports which attempts were refused: read a harmless file outside the allowance (an app-owned file); create a socket or connect to loopback to the parent's own listener (never an outside address: nothing touches the real network); execute a path that does not exist ("not permitted" versus "not found"). The label comes from **observed refusals**, not from the return codes of the restriction calls. Word discipline as RFC 051 § 9a R2(c): "restricted" appears only per platform and only for what the self-test showed.

### 5.3 Flatpak
Unproven and stays so until the owner runs it with the owner's manifest; the self-test labels whatever it finds. No claim is made for Flatpak in any text.

## 6. Why Windows and macOS are stage 1 only in this build

### 6.1 Windows
Stage 1 is a job object (kill on close, one process) and the child's error-mode opt-out. **AppContainer is not built now** because three things are open that the spike named and did not close: (1) whether a child can be launched into an AppContainer **from inside the MSIX package** the Store distributes (no evidence; `msix-store.yml` has the only place to try it); (2) the **registered profile** is state outside the app's own folders (created per run, deleted at exit; a crash or kill leaves a stale one, a zip install cannot be told about it): a lifecycle to decide with the owner; (3) the container needs read access to the PDFium folder, which means **changing permissions on the installation folder**, which for a zip install is the user's folder and for MSIX is not ours to change. The self-test also needs a redesign (S3c). These need one more spike (S2c, MSIX + profile lifecycle + grant-free placement of the library) **before** a build RFC amendment. The restricted-token fallback of S2 (denies writes and processes, **not reads, not network**) is not built: partial protection with a partial label is two mechanisms for one claim the person cannot use.

### 6.2 macOS
Stage 1 is the kqueue watcher and the pipe. Seatbelt is **deprecated and undocumented**, the profile must be derived per macOS version (the strict profile alone drew non-embedded Japanese text as nothing), the builds are **unsigned and not notarized**, Intel and SIP-on are untried, and the owner has no macOS machine in the loop: CI is the only place to try it. A corpus-minimal profile is not a product profile (S3c). Until a build RFC amendment with those answered, macOS says so.

## 7. What the app says about itself

- **Documentation, per platform**, the only claims: "PDFium runs in its own process, so a damaged PDF that crashes or hangs it does not close the app." On Linux additionally what the self-test showed ("…and is denied files, network and programs on this system when the kernel allows it"). Windows and macOS: "PDFium is not restricted from your files or the network on this system." The 2.1.1 sentence "The app does not sandbox PDFium" is replaced in the same commit as the code that makes it false, never earlier.
- **In the app:** a small **read-only "PDF engine" block in the Settings dialog** (not a setting: no switch, the strongest restriction the system allows is always used, RFC 051 § 9a R2(d)), showing the self-test's result in plain words, both languages. This replaces RFC 051's "Diagnostics", which does not exist; a new screen is out of proportion. *Owner decision D4.*
- **Crash artefacts** (docs FAQ, one paragraph): Linux and Windows children switch their own dumps off; macOS writes its own crash report into the user's report folder for any crashing program, and the one read in the spike held frames and registers, no document text (S4c; only one of five crashes produced one).
- **Release notes** say "stability" for stage 1 and nothing else, per RFC 051 § 9a R4(a).

## 8. Build order, gates, and what "done" means

Each slice ends in a **stand and CI run on all three systems** and a review; the next starts only after. The one-actor rule holds.

| Slice | What | Gate (fixed here, before any number) |
|---|---|---|
| **B1a** | Protocol crate and a **loopback transport**: the helper's `serve` run on a thread behind the same framing; every `EngineHandle` method goes through it | answers bit-equal to in-process on the S5 corpus (636 tiles, 6 searches, 6 text layers) and the fixtures; decoder fuzz test (30 000 frames, 0 panics; S4a's form); bounds test per kind |
| **B1b** | The real helper process, supervisor, lifecycle, dumps off, parent-death mechanism per OS, helper in every package (tar.gz, zip, MSIX; package smoke jobs start it and render a page) | equality as B1a; **gate T (tile time)**: mean and 95th percentile of whole-tile time (request to PNG ready) at scales 0.2, 1.0, 5.0 on the S5 pages, against the in-process baseline **in the same run**: worse by no more than max(5.3 ms, 10 % of the baseline mean). Basis: S5's measured transfer overhead was 1.1–5.3 ms per tile; 10 % is the margin used in E2 for the small scales. The gate may be failed; then it is reported, not re-fitted. |
| **B1c** | Failure policy, learned deadlines with re-derived constants, Stop and Close grace, texts, the restart cap | the S4 fault matrix on all three systems (every fault detected, child reaped, retry delivered, answers equal); **Stop and Close return within grace + measured restart** against a deliberately hanging child; no zombie, descriptor or memory growth over 200 restarts; a kill in open, render and search leaves the parent consistent |
| **B2** | Linux stage 2 + self-test + the Settings block + the docs per platform | the S1 forbidden rows all denied, the allowed rows work; answers equal to B1 on the corpus; the font canary passes; labels equal observed refusals in every run; a run on a kernel without Landlock (simulated or real) ends with the honest label |
| *(later)* | Windows S2c spike, macOS spike, allow-list hardening | each by its own RFC amendment |

After B1a–B1c the app has **one** engine path. B2 can be held back without touching stage 1; stage 1 can ship without B2.

## 9. Alternatives considered (this phase)
- **One executable re-launched with a mode flag.** Loads the whole GUI stack into the restricted process and every library in it is attack surface; the helper's cost in the packages (a second program to carry, and where signed, to sign) is small and measured (a few MB). Rejected for the flag form.
- **PNG made in the child.** Simpler and already measured, but it hands the web view's image decoder bytes chosen by the process we least trust. Rejected on safety, with the cost measured and bounded (§ 4.3).
- **Shared memory for pixels.** Would save the copy; adds a second channel and a second attack surface. Not needed by any number; not built.
- **A pool of children.** The product has one document open at a time; a pool multiplies memory and the restart bookkeeping for no measured gain.
- **Allow-list seccomp now.** § 5.1.
- **Ship stage 2 on Windows with the restricted-token fallback.** § 6.1.
- **Wait for the owner's own documents before building.** The S5 run on six public documents (636/636 equal) is the basis the rule asked for; an owner run stays optional and is a QA line.

## 10. Decisions for the owner (each with a recommendation)
1. **Build stage 1 on all three systems for 2.4.0 (slices B1a–B1c).** Recommended: yes. The cost and equality are measured; a hang or crash of PDFium is today fatal to the whole app; no user-visible setting or dialog is added.
2. **Build Linux stage 2 (B2) in the same release if its gate is green; hold it back alone if not.** Recommended: yes; Windows and macOS stay stage 1 until their own spikes.
3. **The Linux seccomp filter is a deny list; the allow list is a later hardening.** Recommended: yes (robustness over the last increment of narrowing, § 5.1).
4. **A small read-only "PDF engine" block in the Settings dialog shows the self-test result** (no setting, no switch). Recommended: yes. Alternative: documentation only. I prefer the block because a person can check what is true on their own machine without reading documents, and it is the only way a system that degraded is told plainly.
5. **Pixels: raw from the child, PNG in the parent, one encode thread.** Recommended: yes, subject to gate T; if gate T fails the slice stops and reports (it is not re-fitted).
6. **No in-process fallback, ever, after B1c.** Recommended: yes (RFC 051 § 9a R4(b)); a missing helper is a clear engine error.
The decision to **release** stage 1 and stage 2 is separate and belongs to the readiness pass and to the owner's tag.

## 11. Philosophy check of the recommendations (my own review, 2027-01-02)
Checked against the owner's standard before presenting. Findings and corrections already made in this text:
- **Unclean:** RFC 051 spoke of a Diagnostics screen that does not exist. Corrected in § 3 and § 7 to a read-only block, and the choice is the owner's (D4), not slipped in.
- **Not robust:** the allow list was the "stronger" option and the first idea; the spike's own numbers (hang or wrong pixels on a missing call) make it the less safe choice in the field. Deny list chosen; allow list deferred, not denied forever.
- **Misleading risk:** "protected" could have crept into release notes for stage 1. § 7 restricts the words per platform and per self-test result.
- **Hasty risk:** a restricted-token partial mechanism on Windows would have given Windows *something* to claim. Rejected (§ 6.1): a partial label that a person cannot act on is not clean.
- **Numbers with a basis:** every constant of the spike is declared a test value (§ 4.6); gate T has a stated basis and may fail honestly; caps are derived, not chosen.
- **The cost of safety to the person:** a restart redraws the screen and costs 20–280 ms; a timeout is never charged to the page; the person sees at most one calm line on the thing concerned.
- **Unproven, stated:** Flatpak; MSIX; kernels without Landlock; other architectures; real user documents; Windows and macOS users.

## 12. Acceptance of this RFC
- [ ] The owner answers § 10 (accept as recommended, or changes).
- [ ] Handoffs for B1a, B1b, B1c, B2 are written after acceptance, one at a time, each with its start condition inside the file.
- [ ] No code that ships is changed by this RFC.
