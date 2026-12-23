---
project: PDF Tile Viewer
document_family: 2.2.0 candidate RFCs
language: English
date: 2026-12-20
status: Accepted 2026-12-21 — the four decisions of § 9 accepted as recommended; philosophy refinements in § 9a; design and spike only, no code that ships is built by this RFC
baseline: PDF Tile Viewer 2.1.1 plus RFC 042, 050 and 049 (unreleased)
priority: 2.2.0 committed item A4 (design only); the decision to build is for 2.3.0
depends_on: RFC 016, RFC 036, RFC 049
---

# RFC 051 — A damaged PDF must not take the app down or reach your files: PDFium in its own restricted process

## 1. Summary

PDFium reads files we do not control, inside the app's own process, with all the rights of the person who runs it. This RFC answers three questions in writing, for Linux, Windows and macOS, **before** anything is built:
(1) can PDFium run in a separate process so that a hang or crash does not take the app with it; (2) can that process be denied files, network and programs, and how do we know; (3) what does it cost, and what stays unprotected.
**Nothing here is claimed that has not been tried.** Section 5.5 separates what the platforms document from what the spike must prove, and § 7 pre-registers the proof. After the spike the owner decides whether to build it for 2.3.0.

## 2. What is true today (checked in the code and the changelog)

- PDFium is bound in the app process (`pdf_engine::loader::bind_from_dir`, `pdfium-render` 0.9) and runs on **one engine thread**. Every document, page, search and link extraction goes through it.
- **A page that hangs hangs the app for good**: there is no timeout and a single PDFium call cannot be interrupted from outside. **A crash in PDFium ends the whole app.** RFC 049 (cancel between units) cannot change either; it only works between calls.
- **A memory-corruption bug in PDFium runs with the rights of the user**: every file the user can read or write, the network, the settings, programs. RFC 016 § 4 lists "full sandboxing" as a non-goal and § 14 names "separate PDFium worker process" and "optional sandboxing" as future work. The 2.1.1 changelog says it plainly: "The app does not sandbox PDFium." PDFium has had memory-safety CVEs every release cycle (2.1.1 carried four).
- The app opens the file **by path** inside the engine (`open_document_with_password(&path, …)`). `pdfium-render` 0.9.1 can also open a document from any `Read + Seek` (`Pdfium::load_pdf_from_reader`, checked in the crate source), which matters for § 5.3.
- Shipped forms (from `release.yml` and the docs): Linux `tar.gz`; Windows `zip` and the Microsoft Store MSIX (built unsigned; the Store re-signs); macOS `tar.gz` for arm64 and x64, **unsigned**, not notarized. Flathub is the owner's.

## 3. Threat model (what is protected from what)

| outcome | what protects it | what this RFC adds |
|---|---|---|
| **A. A bad file hangs PDFium** | nothing today | a second process the app can kill and restart (a *process* is enough) |
| **B. A bad file crashes PDFium** | nothing today | the app survives; the document is reopened; the page that crashed it is marked failed (a *process* is enough) |
| **C. A bad file exhausts memory** | the render cache budget limits only what we keep | a limit on the child's memory (OS job/limit; a process plus an OS setting) |
| **D. A bad file runs code in PDFium** | nothing today: the code has the user's rights | the code runs in a process **denied** files, network, programs and other processes' memory, **if the OS restrictions in § 5.5 hold**. A process alone does **not** do this. |
| **E. The attacker, now inside the child, attacks the app** | — | the only road is the message channel: it must be small, strict and bounded (§ 5.4). The parent never parses PDF data. |
| **F. The attacker uses a kernel bug through the calls the child is still allowed** | the OS | not removed, only narrowed: the allowed list is the attack surface (§ 5.5) |

**Stays unprotected whatever we do here:** a bug in the parent (the web view, Dioxus, our own code); the document's own content (it can say anything; links are checked by the parent's URI policy as today); a malicious PDFium *binary* (RFC 036 pins its checksum); the user's own choices; side channels. The RFC must never claim more than the table.

## 4. Goals and non-goals

**Goals.** G1: a hang or crash of PDFium never freezes or ends the app, and **Stop and closing a document always work**: after a short grace the child is killed and restarted (the grace has a measured basis, § 8). G2: where the OS allows it, the child cannot read other files, write any file, use the network, or start programs; **where it cannot, the app says so truthfully** (§ 5.7). G3: no new setting, no new dialog; the person sees at most a calm message on the one tile or document concerned. G4: the messages are the plain data of RFC 049. G5: the cost is measured, not guessed (§ 8).
**Non-goals.** Protecting the parent; DRM; scanning for malware; replacing the Flatpak or Store sandboxes (we work inside them); a configurable sandbox; Windows-on-ARM specifics (the spike reports what it meets).

## 5. Design

### 5.1 Two processes
The **parent** is the app as today minus PDFium: window, web view, settings, the render cache, the scheduler of RFC 049. The **engine child** binds PDFium, opens documents, renders, searches, extracts text, outline and links, and does nothing else. **The parent does not load PDFium and never parses a PDF**; it also stops needing the PDFium library to start (its absence becomes an engine error, not an app that cannot start).
*One executable or two?* A **separate small helper executable** (`pdf_engine` + `domain` only, no GUI libraries) is the recommendation in principle: less code and fewer libraries inside the restricted process, and its own manifest or entitlements where an OS wants them. The price is that every package (Linux and macOS archives, Windows zip, MSIX) must carry and, where signed, sign a second program. The alternative, the same executable re-launched with a mode flag, is simpler to ship but loads the whole GUI stack into the restricted process. **Decided after the spike** with measured sizes and with what each OS actually accepts (§ 7).

### 5.2 Lifecycle
The parent starts the child on the first document open (not at app start: a dashboard-only session pays nothing). The child dies when the parent dies (Linux: parent-death signal; Windows: job object with kill-on-close; macOS: end of the pipe, to be proven) so a crashed app leaves no engine behind. One child per app; one document open at a time is today's model.

### 5.3 The file is handed over, not named
A restricted child cannot be allowed to open arbitrary paths, so the parent opens the file **read-only** and gives the child **the open handle** (inherited descriptor on Unix; duplicated handle on Windows). The child reads it through `load_pdf_from_reader`. The path never reaches the child (also good for privacy, RFC 016 § 7). A password-protected document's password is sent over the channel and lives in the child; stated, not hidden. The parent keeps its own handle so that a restart can reopen the same document.

### 5.4 The channel (what the parent must assume)
Plain-data messages of RFC 049 (ids, enums, numbers, rectangles, text), over a pipe or socket pair, **length-prefixed, versioned, with a maximum size per message kind computed from the request** (a tile of w×h pixels may not return more than w×h×4 bytes; a search reply is bounded by the page count). Anything outside the schema, an oversize length or invalid UTF-8 is a protocol violation: the parent **kills the child** and treats it as a crash. No general-purpose object serialiser with open-ended types; a small fixed format, fuzzed in tests. Strings from the child (page text, outline titles, link targets) are **untrusted data**: they are displayed as text and link targets still pass the parent's `uri_policy` at click time.
**Pixels.** Today the engine encodes a PNG and the web view decodes it. A compromised child could send bytes meant to attack the image decoder of the web view. The recommendation is that the child returns **raw pixels** (size checked) and the **parent encodes the PNG** (a safe direction); the extra CPU in the parent is measured in the spike (§ 8) and the choice is made on that number.

### 5.5 What each OS offers — and what is proven
Everything in the "documented" column was found in the vendor's or Chromium's documentation on 2026-12-20 (§ 11); **nothing in this table has been tried in this project**. "Spike must prove" is the pre-registered claim.

| | Linux | Windows | macOS |
|---|---|---|---|
| **Files denied** | Landlock (unprivileged; kernel documentation says a runtime ABI probe is the way to use it) plus `no_new_privs`; seccomp-bpf for what Landlock does not cover (Chromium's Linux sandbox uses seccomp-bpf in layers) | AppContainer: a process created with a `SECURITY_CAPABILITIES` attribute (Windows 8.1 and later) is denied objects whose access lists do not name it | a Seatbelt profile applied with `sandbox_init` (public but **deprecated**; the profile language is **undocumented**; Apple support says it does not support custom sandboxes) |
| **Network denied** | Landlock TCP rules exist from ABI 4 (documented); seccomp can refuse `socket` for the families we do not need | AppContainer without the network capabilities | Seatbelt profile |
| **No new programs** | seccomp: refuse `execve` | `PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY`; job object active-process limit of 1 | Seatbelt profile |
| **No access to other processes** | seccomp (`ptrace`, `process_vm_*`); `/proc` of the parent unreachable under Landlock | AppContainer; job object | Seatbelt profile; (the same-user rule `task_for_pid` needs a check) |
| **Memory limit, kill on parent death** | `RLIMIT_AS` or cgroup; parent-death signal | job object (memory limit; kill-on-close) | `setrlimit` (weak); pipe end |
| **Known problem to test** | **Inside Flatpak**: nested user namespaces are blocked there (so `bwrap`-style sandboxing is not an option); a forum answer says nested seccomp and Landlock raise no problem, **not authoritative**. Also distributions that restrict user namespaces. Landlock needs the LSM enabled in the running kernel. | **A child of a packaged (MSIX) app**: does AppContainer launch work, and can the helper and PDFium library be read by the container? System fonts through GDI inside AppContainer. | The deprecated API may change; **the project's macOS builds are unsigned**, and App Sandbox entitlements (the supported route for a helper) need signing: whether that works unsigned or ad hoc is unknown. The owner has no macOS machine in the loop: **CI is the only place to try it.** |
| **Degrades when missing** | older kernel or LSM off → no file or network denial: process containment only | older Windows or launch refused → process containment only | profile refused → process containment only |

*What no table row can show:* the **allowed** list. PDFium needs to read fonts, allocate memory, run threads and write to the channel; each allowed call is attack surface for outcome F. The spike lists them (the probe records what had to be allowed for PDFium to work) and the build RFC owns the list.

### 5.6 Failure behaviour (the user's side)
- **Hang.** PDFium cannot be interrupted, so the child is killed. *When* is a policy with a basis, not a guess: the grace after **Stop or closing a document** (the person asked; the child gets a short moment to finish the unit, then dies) and a longer **watchdog** for work nobody asked to stop. Both numbers are derived from the measured unit times on real documents (RFC 049 baseline, § 8) with the reasoning written next to them; neither is set in this RFC.
- **Crash or kill.** The parent starts a new child, reopens the document from its own handle, and the scheduler re-requests what the screen needs. **The request that was running when the child died is not repeated blindly**: the same (document, page, operation) is retried **never more than once**, then the page's tile shows the existing "could not be displayed" state and a failed search says so. A document that kills the child while opening is an open error, not a loop. A cap on restarts per document stops a ping-pong.
- **Message.** One calm, specific line on the thing concerned (the tile; the search status; the open error), never a dialog, never a count of restarts. The wording, in English and Japanese, is the build RFC's.

### 5.7 Honesty about what holds (the rule that matters most)
At start the child **tries to do what it is forbidden to do** (open a canary file outside its allowance, make a network connection, start a program) and reports which attempts were refused. The app shows **exactly that** in Diagnostics ("PDF engine: separate process; files denied; network denied; programs denied" or "…; file and network restrictions are not available on this system"). **Documentation and release notes claim only what the self-test shows on that platform.** If the restrictions cannot be applied, the app **keeps opening PDFs** (a viewer that refuses to work on an older system is worse) and says so truthfully; it never reports "protected" it has not verified. (Decision 2, § 9.)

### 5.8 Where RFC 049 fits
The parent owns the queue, the priorities and the search job; the child is a thin "run this one unit" executor. A search job of RFC 049 is a series of small requests (a few pages each) that the child answers one by one, which is exactly what crosses a process boundary well, and a cancel that must be immediate is a kill. RFC 049's search half is therefore **designed as units on a boundary** whether or not 051 is built.

## 6. Alternatives considered
- **Threads and timeouts in-process.** A hung PDFium call cannot be interrupted; killing a thread is unsafe. Rejected.
- **Process without restrictions.** Contains hangs and crashes (A, B, C) at a lower cost, and is a valid **first stage**; it does **nothing** for D. If the spike shows an OS cannot deliver D, that OS ships this stage, labelled as such (§ 5.7).
- **`bwrap`/user namespaces as the Linux sandbox.** Blocked inside Flatpak and restricted on some distributions; not relied on.
- **Rewriting the engine in a memory-safe language.** Not a near-term option (the "native renderer" theme).
- **Relying on the Flatpak or Store sandbox alone.** They protect the app from the system, not the app's files from PDFium: the app legitimately holds the user's open documents and settings. Layered inside them is better, not instead.

## 7. The spike (time-boxed by number of tasks, not by dates)

At most **four** dev-team tasks, each measure-only, each answering a pre-registered question; **stop on the first task that shows a platform cannot do it** and report that platform as "process containment only". No new dependency is added without `cargo deny` passing and the owner informed; nothing is installed.
- **S1 Linux probe** (no PDFium): a probe program applies the restrictions, then **attempts a fixed list of forbidden and allowed actions** and prints a matrix of allowed/denied against the **expected matrix written in the handoff before the run**. Runs on the owner's machine (developer tools; no root, no install) and on the CI Linux runner. Records kernel, Landlock ABI, LSM list.
- **S2 Windows and macOS probes** on the CI runners (the only hardware in the loop for macOS), the same matrix rows. For Windows: plain process, AppContainer, AppContainer inside an installed MSIX if the Store-package smoke job allows it.
- **S3 PDFium inside the restrictions** (a helper that loads PDFium, gets the file handle, renders and searches): does PDFium **work** under the restrictions on each OS (fonts!), what had to be allowed, and **the cost against the in-process baseline** of RFC 049 (§ 8).
- **S4 Failure behaviour**: kill the child during a render, a search and an open; hang it; time to detect, kill and have the app drawing again; no zombie; the child dies with the parent; the parent rejects oversize and malformed messages (protocol tests).
**Flatpak** cannot be tried by the dev team (no installs); the owner can, with the owner's manifest, when the owner chooses. Until then Flatpak is **"unproven"** in every table.

## 8. What the spike must measure (no thresholds are set here)
Child start time (cold, with the PDFium load); document-open latency against in-process; per-page overhead of the channel at the three scale buckets of the RFC 049 baseline, with PNG made in the child and made in the parent; memory of a second process; size of the helper and of each package; time to kill and recover; the longest unit times on **real documents** (the owner's run of the RFC 049 harness) as the basis for the grace and the watchdog. The build RFC states every threshold **with its measured basis next to it**.

## 9. Decisions for the owner

1. **Approve the spike as § 7 (four measure-only tasks; the cut rule; Linux on your machine, Windows and macOS on CI; Flatpak left to you).** Recommended: yes.
2. **The honesty rule of § 5.7:** where restrictions cannot be applied the app keeps working and says so truthfully in Diagnostics; documentation claims only what the self-test shows. (The alternative, refusing to open PDFs without the restrictions, is rejected above.) Recommended: yes.
3. **"Stop always works" as a goal (G1):** after a short, measured grace the engine is killed and restarted rather than waited for. Recommended: yes.
4. **Two stages are acceptable:** process containment first everywhere (A, B, C), the OS restrictions (D) per platform as the spike proves them, never promised before. Recommended: yes.
The decision whether to **build** it, and in which stages, comes after the spike, with its numbers.

## 9a. Philosophy review of the four decisions (2026-12-21)

The owner accepted the four decisions as recommended and asked that each be checked against the standing philosophy (clean, safe, secure, robust, sophisticated; nothing that confuses a user; no hasty way; numbers with a real basis). **All four stand.** The check found places where the text of this RFC would have let something unsafe, dishonest or unclean through; each is fixed here and is part of what is accepted.

- **Decision 1 (the spike) — stands; R1 added: the spike is safe by construction.**
  - (a) Every action of the probe happens **inside its own scratch world**. The canaries are files the probe creates. **Never** a real user file, the real home folder, the real settings, keys or credentials, even "for realism".
  - (b) The probe's "parent" is the probe's own parent role; actions aimed at the parent (reading its memory, `ptrace`, `/proc/<pid>/…`) are aimed at **that** process only, after checking that it is the probe. **What such an action would have read is never printed, stored or logged**: only ALLOWED or DENIED. (In the control run without restrictions they succeed; their content, which may include environment variables, must not leave the process.)
  - (c) Network rows use loopback listeners **the probe created**; nothing is ever sent to any other address.
  - (d) **Nothing that ships changes.** New crates only as dev-dependencies of an example; after the spike `cargo tree` of the shipped app is identical to before; `cargo deny` passes; the only CI change is one informational step with no new action, no new permission and no secret; `crates/app`, `app_services`, `domain` and `packaging` are untouched by the spike.
- **Decision 2 (the honesty rule) — stands; R2 added: the label must be earned, and the test must be harmless.**
  - (a) The label comes from **observed refusals**, not from the return codes of the restriction calls (a call that says "applied" while the canary is still readable is the dangerous case, and it must show as unrestricted).
  - (b) **The self-test is harmless by construction.** This project's first goal is "no network" and the user docs say "files never leave your machine": a connection attempt to any outside address would put a packet on the wire, so the self-test **never touches the real network** (it uses loopback to the parent's own socket, or shows that creating the socket is refused). It reads **no user data** (a harmless file the app itself owns). It **runs no program**: it asks to execute a path that does not exist, and "not permitted" against "not found" tells restricted from unrestricted without anything starting. The spike proves that these harmless forms really tell the two apart (rows ST1–ST4 of S1); if one does not, it is replaced before the build.
  - (c) **Word discipline.** "Sandbox", "protected" or "secure" appear in any text a person can read (documentation, release notes, Diagnostics, the changelog) **only per platform and only for what that platform's self-test showed**. The 2.1.1 sentence "The app does not sandbox PDFium" stays true until then.
  - (d) The state is visible where a person looks for it (Diagnostics) and in the documentation per platform; **no dialog and no setting**: the app always runs the strongest restriction its system allows, and there is no switch to weaken it.
- **Decision 3 ("Stop always works") — stands; R3 added: a kill is safe, and the promise is tested.**
  - (a) **Invariant:** the child holds nothing that cannot be rebuilt (documents are read-only; settings, cache and history are the parent's). Killing it at any moment loses no user data. S4 tests this: a kill during open, render and search leaves the parent consistent.
  - (b) The grace exists to avoid **needless** restarts (a restart costs a child start, a reopen and a redraw of what is on screen: measured in S3/S4), so it is not zero; its number comes from measured unit times, with the reasoning beside it.
  - (c) The promise is **tested, not asserted**: S4 uses a deliberately hanging child and shows that Stop and closing a document return within the grace plus the measured restart time.
  - (d) The cap on restarts per document (§ 5.6) stands, so a hostile file cannot make a restart loop that looks like a working app.
- **Decision 4 (two stages) — stands; R4 added: stage 1 is never sold as security, and there is one engine path.**
  - (a) Stage 1 is described as **stability** ("a damaged PDF no longer freezes or closes the app"), never as security; R2(c) applies to every text.
  - (b) **One engine path.** After the build the app has exactly one way to run PDFium: the child. **No silent in-process fallback**: two paths forever is not clean, and a silent fallback to the unisolated path is exactly the dishonest case Decision 2 forbids. If the helper cannot start, that is a clear engine error. The in-process engine stays as the code the child runs and as the test harness.
  - (c) The parent starts the helper **only by an absolute path inside the installation**, never through `PATH`, the working directory, a setting or an environment variable (the rule of RFC 016 § 6 and RFC 036 for the PDFium library); a missing helper is an engine error.
  - (d) A platform where stage 2 is unproven stays labelled as stage 1 in the documentation, per platform (R2(c)).

## 10. Acceptance of this phase
- [ ] The probe matrices exist for Linux, Windows and macOS, each with its pre-registered expectation and the result beside it.
- [ ] Every row of § 5.5 is marked *proven*, *not available* or *unproven* with the evidence, and Flatpak is *unproven* unless the owner has run it.
- [ ] The cost table of § 8 exists with real numbers.
- [ ] The harmless self-test of § 9a R2(b) is shown, on each platform tried, to tell the restricted child from the unrestricted control (rows ST1–ST4).
- [ ] After the spike nothing that ships has changed: the dependency tree of the app is identical, and the shipped crates are untouched (§ 9a R1(d)).
- [ ] A recommendation to build (which stages, which helper form) or not, in this RFC, for the owner.

## 11. Sources (found 2026-12-20; the summaries were read, not every page in full)
- Linux Landlock, kernel documentation: https://docs.kernel.org/6.11/userspace-api/landlock.html (network rules from ABI 4; probe the ABI at run time). *The kernel version for each ABI is from memory and is not claimed here: the probe reports it.*
- Chromium Linux sandbox (layered seccomp-bpf): https://chromium.googlesource.com/chromium/src/+/refs/heads/main/sandbox/linux/README.md
- Flatpak security model and nested namespaces: https://blogs.gnome.org/alexl/?p=682 and https://discussion.fedoraproject.org/t/are-nested-namespaces-a-security-concern/147945 (the nested-Landlock statement there is a user's, not authoritative).
- Windows `UpdateProcThreadAttribute` (security capabilities, child-process policy, mitigation flags): https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute ; `SECURITY_CAPABILITIES`: https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-security_capabilities ; AppContainer: https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer
- macOS Seatbelt in Chromium: https://chromium.googlesource.com/chromium/src/+/HEAD/sandbox/mac/seatbelt_sandbox_design.md ; Apple developer forum threads on `sandbox_init` and child-process sandboxes: https://developer.apple.com/forums/thread/747880 and https://developer.apple.com/forums/thread/678819

## 12. Spike results so far (updated after each task; the review records hold the evidence)

**S1, Linux (2026-12-21; `.git-exclude/reviewed/051-spike-s1-review-2026-12-21.md`).** Tried on kernel 7.3 (Landlock ABI 11) and the CI runner's kernel 7.0 (ABI 8); no root, nothing installed; control run and negative controls valid; 0 deviations from the expectations written before the first run.
- **Proven for these two kernels:** Landlock + seccomp together deny reading and writing outside the allowance, listing directories, TCP/UDP, Unix sockets (pathname and abstract), starting programs, reading the parent's memory, `ptrace`, `unshare`/`mount`, `io_uring`, `memfd`; while reading the handed descriptor and the fonts directory, memory, threads and the parent channel keep working. The child dies with its parent (0–5 ms). The harmless self-test forms tell restricted from unrestricted.
- **Neither mechanism is enough alone, their gaps do not overlap.** Landlock alone leaves UDP, namespaces, `io_uring`, `memfd` open (and pathname Unix sockets at ABI 8); seccomp alone leaves every file row open, including the parent's `/proc/<pid>/mem` and `environ`.
- **A restriction call that returns "ok" can leave an earlier thread unrestricted** (applied to the calling thread only). Confirms § 9a R2(a): label from observation. Rule for the build: apply before any thread starts, or thread-wide.
- **Without Landlock the child may be able to read the parent's memory** through `/proc` on systems whose ptrace setting allows it (both test machines had Yama scope 1; scope 0 not tried): "process containment only" can mean no protection of the parent. The Diagnostics label must say so plainly (§ 5.7).
- **The self-test is a set of probes, one per category and mechanism.** ST3 (execute a path that does not exist) is seccomp-only; ST1, ST2b and ST4 are Landlock; ST3b (an existing non-program file) is both.
- **Open for the build RFC:** the probed seccomp program is a deny list and narrows outcome F only a little; an allow list narrows it but breaks per architecture and C-library version (a missing call kills the child). The decision needs S3's measurements of PDFium itself.
- **To try in S4:** the parent-death signal is tied to the *thread* that spawned the child (from the manual, not tried here).
- **Not tried:** kernels without Landlock or below ABI 8 (only simulated), Flatpak and other containers, distribution policies. **Flatpak: unproven.**

**S2, Windows and macOS (2026-12-21; `.git-exclude/reviewed/051-spike-s2-review-2026-12-21.md`).** Measured on the CI runners only (macOS 26.7 arm64, SIP off, admin user; Windows Server 2025 build 26100, elevated administrator); five CI iterations; every row pre-registered, controls and negative controls valid.
- **macOS:** a Seatbelt profile applied by the child to itself denied every forbidden row and let the probe's own child work with one rule. **`(deny default)` alone left the parent's command line and environment readable** (`sysctl KERN_PROCARGS2`); only an explicit `(deny process-info*)` stopped it. Each profile must be checked against the rows, not read off its text. Resource limits alone deny only starting programs. There is no parent-death signal; a kqueue watcher does it (one thread and one descriptor). `task_for_pid` is refused to a normal user even in the control, so reading the parent's memory is untested there. Seatbelt is deprecated; it worked on this version. Intel, SIP on, signed/notarised builds: not tried.
- **Windows:** AppContainer could not be started on the runner (`ERROR_FILE_NOT_FOUND` in six variants; cause unknown). The fallback (restricted token, Low integrity, job) denies writes, reaching the parent, the named pipe and starting programs, and kills the child with its parent, **but does not stop reading files or any network access**. On this evidence Windows cannot yet claim to contain outcomes A and B (reading and exfiltration) — the label there would be "process containment and write protection only". One bounded further try (a registered profile, CI-only) is handed off as S2b. MSIX (packaged-app child) is unproven and needs `msix-store.yml`.

**S2b, Windows AppContainer (2026-12-21; `.git-exclude/reviewed/051-spike-s2b-review-2026-12-21.md`).** One CI iteration.
- **An AppContainer starts once its profile is registered** (a profile created and deleted by the probe, CI only; the same call failed in six variants without it). It then denies reading files outside the allowance, all writes, the parent process, the registry, starting programs; the allowed rows work; the child dies with the parent (2 ms). The loopback rows show that **nothing reached the parent's socket**, but as a missing arrival (timeout) and a UDP send that "succeeded", **not as a refusal**; real outward network was never touched (§ 9a R2(b)), so it is not claimed.
- **The self-test on Windows is a pair, not one probe:** ST1+ST4 tell the fallback, the job-only run and the container apart; nothing harmless separates "no containment" from "job only" (that shows only in the forbidden row of starting a program).
- **Build requirements, not conclusions:** the registered profile is state outside the app's own folders (creation, deletion, zip installs, damage must be decided and told); the helper and PDFium library must be readable by the container (the probe used `icacls` grants; whether they were needed is unmeasured); a timeout must not be reported as "refused".
- **CI-only guard:** the Windows and macOS probes now refuse to run unless `GITHUB_ACTIONS=true`, tested and mutation-checked.

**S3, Linux: PDFium inside the restrictions (2026-12-21; `.git-exclude/reviewed/051-spike-s3-linux-review-2026-12-21.md`).** This machine and the CI runner; synthetic documents; release builds; one CI iteration.
- **PDFium works under Landlock + seccomp (S1's R1) with the allowance "nothing"** (only the handed descriptor) for documents with standard or embedded fonts: pixels byte-identical to the unrestricted run, search equal; it attempts none of the deny list and uses **12 distinct calls after the restrictions, the same 12 on both machines**, no threads. The self-test labels equal the observed refusals in every run.
- **Fonts are the visible risk.** PDFium finds system fonts by listing four fixed folders (`/usr/share/fonts`, `/usr/share/X11/fonts/Type1`, `/usr/share/X11/fonts/TTF`, `/usr/local/share/fonts`). With the listing refused: a non-embedded font that maps to an installed font is drawn with another stand-in, and **non-embedded Japanese text is not drawn at all, silently**. A chosen subfolder is not enough; reading `/usr/share/fonts`, or listing it and reading chosen subfolders, works. It touches no home or user font folder even unrestricted. Open for the build RFC; three ways are tried in the amendment.
- **Cost:** child start 0.4 ms process + 0.16 ms PDFium load + 0.06 ms restrictions; open, tile and warm search equal in-process within noise; a second process adds about 6–9 MB resident; a helper is a few MB beside an 8.6 MB library. At scale 5.0 raw pixels cost 27 ms vs 17 ms of render; PNG made in the parent adds about 11 ms (the copy of 48 MB).
- **The engine thread spends 85–90 % of a render request on PNG encoding**, not on PDFium (scale 5.0: render 17 ms, encode 98 ms; scale 1.0: 1.0 + 6.3 ms). Lead for RFC 049's re-scope, not a decision here.

**S3b, Linux: fonts and an allow-list filter (2026-12-23; `.git-exclude/reviewed/051-spike-s3b-linux-review-2026-12-23.md`).** This machine and the CI runner; 27 documents here, 26 there; one CI iteration; all jobs green.
- **Fonts:** read-only access to the four font folders PDFium lists (A7) gives pixels, text layer and search **equal to the unrestricted run for every document**, Japanese included, at about 3.5 ms more for the first open (the scan). PDFium looks at no home or user font folder, even unrestricted. **A "pre-warmed" child is worse than allowing nothing:** PDFium re-opens each font file by path when a glyph needs it, the refused open is not reported, and the page shows black blots instead of text, with an empty text layer and no search hits. The font folder list is hard-coded in PDFium, so a font canary (a non-embedded installed font and a non-embedded Japanese font) must run on every PDFium pin change.
- **Allow-list seccomp filter:** 17 calls, **identical on both machines**, 429/429 corpus answers equal to the unrestricted run, no thread ever started by PDFium, application and cost within noise of the deny list; no forbidden row of S1 became allowed. Refusing a needed call ends **more often in a hang than a crash** (a refused font-scan call gives silently wrong pixels; `exit_group` gives a core dump), and `futex` is reached by only 2 of the 27 documents. So the list is only as complete as its corpus, per architecture and C library (x86-64 and glibc tried), partly the probe's own calls, and a missing call in the field is one document that hangs or crashes. The choice between allow list and deny list is the build RFC's, on a broader corpus; the parent needs a per-request timeout regardless.

**S3c, Windows and macOS: PDFium inside the restrictions (2026-12-23; `.git-exclude/reviewed/051-spike-s3c-review-2026-12-23.md`).** CI runners only (Windows Server 2025 build 26100, elevated administrator; macOS 26.7 arm64, SIP off); four iterations; all jobs green.
- **Windows:** PDFium runs inside the AppContainer (registered profile) with the **whole corpus answer-equal to the unrestricted run (429/429)**; loading PDFium changed none of S2's forbidden rows. The container needed read+execute on **the PDFium folder** (without it the library load fails with access denied); system fonts needed no grant (`ALL APPLICATION PACKAGES` can read the system font folder). Profile creation 15.7 ms, deletion 4.3 ms, job 0.02 ms, process creation 1.8 ms. **The self-test as designed does not work there:** a loopback connect waits out two 2 s timeouts (a child took 4.03 s to be ready, and its network label is "unknown"), and the permission-only program form is not stopped by the child-process policy (label OPEN while the real start is refused). Labels must come from the parent's count, from a query of the job/policy, and slow forms once per session. Build requirements: library-folder readability for the container (zip installs), the registered profile as state outside the app's folders. Per-user fonts, MSIX: untested.
- **macOS:** the system's own sandbox denial log is a working way to derive the profile. S2's strict profile plus read of `/System/Library/Fonts`, metadata of `/System/Library` and `(deny process-info*)` gives 429/429 equal answers with every forbidden row still denied; the strict profile alone loses installed-font documents and draws non-embedded Japanese text not at all. A corpus-minimal profile is not a product profile (`/Library/Fonts` was dropped only because the corpus never used it): re-derive on each OS and PDFium change. PDFium did not use `~/Library/Fonts` even unrestricted. `sandbox_init` costs 5.8–7.5 ms per child; the font scan costs about 15 ms in an unrestricted fresh child.
- **PNG encoding is about 70 % of a large tile on all three systems** (scale 5.0: Windows 93 vs 327 ms raw vs PNG-in-child; macOS 45–66 vs 185–200; Linux 27 vs 115).
- A deviation was accepted once: a macOS experiment wrote a copy of a font into the runner user's font folder (outside the scratch world); from now on any write outside the scratch world needs the architect's explicit OK in the handoff.

**S4a, Linux: the parent's failure behaviour (2026-12-23; `.git-exclude/reviewed/051-spike-s4a-review-2026-12-23.md`).** Local machine and the CI runner (about twice as slow); one iteration; all jobs green.
- **A supervisor prototype with protocol v1** (every size bound computed from the request; a decoder that never allocates from the child's length field; version, kind and request-id checks) **detected every fault tried** — crash by signal, `exit(0)`, hang, busy loop, half frame, one byte per 50 ms, oversize, wrong version or kind, unknown or duplicate id, a 4 GB length, garbage — **killed and reaped the child, retried the request once and delivered it**; the answers after recovery equal an undisturbed run at all 13 fault points. A child start takes 5.2 ms and a reopen of 100 pages about 6 ms; 200 kill-and-restart cycles take 20 ms each with no growth, no leaked descriptor, no memory growth, no zombie. A seeded decoder test (30 000 frames, 0 panics) runs in `cargo test`.
- **Stop on a running search:** cooperative 0.24 ms; kill after a grace costs the grace plus a child start plus the reopen (about 62 ms for 1000 pages, 280 ms for 5000 pages) and does not count toward the cap.
- **The parent-death signal is tied to the spawning thread:** a child spawned from a thread that later exits is killed at that moment (2.1 ms) although the process continues; spawn from a thread that lives as long as the supervisor.
- **Found by the spike:** (1) **a crashing child writes a core dump containing the document's memory**; it also delays detection by 15–20 ms; the child must disable its own dumps; (2) **a fixed watchdog kills healthy work on a slower machine** (a 245 ms tile was killed at 200 ms on the runner, and its retry was killed too, 20 of 20) — deadlines must follow the request and the machine; (3) **a cumulative per-document restart cap refuses the whole document after two failed requests** — it needs a memory of the failed request and a cap on consecutive failures reset by success. (2) and (3) and the dump switch are tried in S4a2.

