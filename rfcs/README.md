# RFC Index — PDF Tile Viewer

Implemented RFCs live in `rfcs/done/`; accepted RFCs (design settled,
implementation may start) in `rfcs/accepted/`; proposed follow-up work in
`rfcs/proposed/`; withdrawn or superseded RFCs in `rfcs/archive/`. The lifecycle policy is in
`rfcs/done/000-rfc-lifecycle-policy.md`.

---

## Policy

| ID | Title | Status |
|----|-------|--------|
| 000 | [RFC Lifecycle Policy](done/000-rfc-lifecycle-policy.md) | Implemented |

---

## Implemented — 2.0 Corrective Track (shipped in 2.0.1 and 2.0.2)

Owner-accepted 2026-10-21; moved to `done/` after the 2.0.2 release (RFC 000). RFC 033 also carries the 2.1.0
amendment (§ 12, Escape step 2), shipped in 2.1.0.
Execution order was serial and is recorded in the Developer Handoffs below.

| ID | Title | Status |
|----|-------|--------|
| 033 | [Keyboard Routing, Modal Layers, and Dismissal Model](done/033-keyboard-routing-and-dismissal-model.md) | Implemented (v2.0.2) |
| 034 | [Display-Space Page Geometry](done/034-display-space-page-geometry.md) | Implemented (v2.0.2) |
| 035 | [Document Session Lifecycle and Render Freshness](done/035-document-session-lifecycle-and-render-freshness.md) | Implemented (v2.0.2) |
| 036 | [Release Supply-Chain and Workflow Hardening](done/036-release-supply-chain-and-workflow-hardening.md) | Implemented (v2.0.2) |
| 037 | [User-Facing Error Presentation and Accessible Names](done/037-user-facing-error-presentation-and-accessible-names.md) | Implemented (v2.0.2) |
| 038 | [Corrective Documentation, Governance, and Repository Hygiene](done/038-corrective-documentation-governance-and-repository-hygiene.md) | Implemented (v2.0.2) |
| 039 | [Viewer Scale Shortcut Crash (Emergency Fix)](done/039-scale-shortcut-crash-hotfix.md) | Implemented (v2.0.1) |
| 040 | [Tile Retention Window](done/040-tile-retention-window.md) | Implemented (v2.0.2); measured acceptance partly met (§ 9) |
| 041 | [Auto columns follow the space the page grid has](accepted/041-auto-columns-follow-the-grid-area.md) | Accepted 2026-12-29 — 2.2.0 item B2 |
| 054 | [Release hygiene: PDFium pin note, source archive from the commit, build provenance, certification gate](accepted/054-release-hygiene.md) | Accepted 2026-12-29 — 2.2.0 item B4 (D1–D4 as recommended; corrections in § 9a) |
| 055 | [PDFium in Its Own Process: the Build, Its Order, and What May Be Said About It](proposed/055-pdfium-engine-process-build.md) | Proposed 2027-01-02 — 2.4.0 candidate; build design for RFC 051; owner decisions D1-D6 in § 10 |
| 043 | [System Locale Detection](done/043-system-locale-detection.md) | Implemented (v2.0.2) |

## Implemented — 2.1.0

Owner-accepted 2026-12-07; moved to `done/` after the 2.1.0 release (RFC 000). RFC 033 § 12 (Escape, step 2) shipped with them.

| ID | Title | Status |
|----|-------|--------|
| 031 | [Settings Integrity and Recovery](done/031-settings-integrity-and-recovery.md) | Implemented (v2.1.0) |
| 044 | [Settings Screen](done/044-settings-screen.md) | Implemented (v2.1.0) |
| 045 | [Linux Runtime Libraries](done/045-linux-runtime-libraries.md) | Implemented (v2.1.0) |
| 046 | [Third-Party Licences File](done/046-third-party-licences-file.md) | Implemented (v2.1.0) |
| 047 | [MSIX Validation and QA Package](done/047-msix-validation-and-qa-package.md) | Implemented (v2.1.0) |

## Accepted — not yet released

| ID | Title | Status |
|----|-------|--------|
| 042 | [The Page Grid Works by Keyboard](accepted/042-grid-keyboard-navigation.md) | Accepted 2026-12-14 — 2.2.0 item A1 |
| 050 | [Search Takes You to Each Match](accepted/050-search-next-previous.md) | Accepted 2026-12-19 — 2.2.0 item A2 |
| 048 | [Flatpak: PDFium Built from Source](accepted/048-flatpak-pdfium-from-source.md) | Accepted 2026-12-10 — E1 passed 2026-12-11; release open |

## Proposed Follow-Ups

| ID | Title | Status |
|----|-------|--------|
| 027 | [Linux Dashboard Drag/Drop Reliability](proposed/027-linux-dashboard-drag-drop-reliability.md) | Proposed — post-2.0 candidate |
| 028 | [File Picker Initial Directory Memory](accepted/028-file-picker-initial-directory-memory.md) | Accepted 2026-12-28 — 2.2.0 item B1 |
| 029 | [Zoom Overlay Scale Preservation](accepted/029-zoom-overlay-scale-preservation.md) | Accepted 2026-12-28 — 2.2.0 item B1 |
| 030 | [Smooth Zoom-Scale Transition](proposed/030-smooth-zoom-scale-transition.md) | Proposed — post-2.0 candidate |
| 032 | [Persistent Recent Files, Opt-In, Visible and Erasable](accepted/032-persistent-document-history-privacy.md) | Accepted 2026-12-30 (D1–D5 as recommended after the philosophy review, § 9a/9b); 2.3.0 item H1 + H2; code waits for the 2.2.0 tag |
| 049 | [The App Never Looks Stuck: One Engine Request Model](accepted/049-engine-request-model.md) | Accepted 2026-12-19 — 2.2.0 item A3; § 9a refinements; first dev task measures only |
| 051 | [A Damaged PDF Must Not Take the App Down or Reach Your Files: PDFium in Its Own Restricted Process](accepted/051-pdfium-process-isolation.md) | Accepted 2026-12-21 — 2.2.0 item A4 (design + spike only); § 9a refinements; build decision after the spike |
| 052 | [The Tag Prepares the Store Submission, After the Checks](accepted/052-store-publication-from-the-release-workflow.md) | Accepted 2026-12-26 — release hygiene; Store jobs off until the owner switches them on |

---

## Developer Handoffs

| RFC | Handoff |
|-----|---------|
| 023 | [Single-Page PDF Text Selection Layer](handoffs/023-pdf-text-selection-layer/implementation-handoff.md) (historical) |
| 026 | [PDF Link and Outline Navigation](handoffs/026-pdf-link-outline-navigation/implementation-handoff.md) (historical) |
| 039 | [Viewer Scale Shortcut Crash (Emergency Fix)](handoffs/039-scale-shortcut-crash-hotfix/implementation-handoff.md) · [release preparation](handoffs/039-scale-shortcut-crash-hotfix/release-preparation.md) |
| 034 | [Display-Space Page Geometry](handoffs/034-display-space-page-geometry/implementation-handoff.md) |
| 035 | [Document Session Lifecycle and Render Freshness](handoffs/035-document-session-lifecycle-and-render-freshness/implementation-handoff.md) |
| 033 | [Keyboard Routing, Modal Layers, and Dismissal Model](handoffs/033-keyboard-routing-and-dismissal-model/implementation-handoff.md) (evidence run: [evidence-run.md](handoffs/033-keyboard-routing-and-dismissal-model/evidence-run.md)) |
| 036 | [Release Supply-Chain and Workflow Hardening](handoffs/036-release-supply-chain-and-workflow-hardening/implementation-handoff.md) ([follow-up](handoffs/036-release-supply-chain-and-workflow-hardening/dependency-and-release-notes.md)) |
| 037 | [User-Facing Error Presentation and Accessible Names](handoffs/037-user-facing-error-presentation-and-accessible-names/implementation-handoff.md) ([listening session](handoffs/037-user-facing-error-presentation-and-accessible-names/screen-reader-listening-session.md)) |
| 038 | [Corrective Documentation, Governance, and Repository Hygiene](handoffs/038-corrective-documentation-governance-and-repository-hygiene/implementation-handoff.md) (slices A and B′; [final sync](handoffs/038-corrective-documentation-governance-and-repository-hygiene/final-sync.md)) |
| 040 | [Tile Retention Window](handoffs/040-tile-retention-window/implementation-handoff.md) |
| 043 | [System Locale Detection](handoffs/043-system-locale-detection/implementation-handoff.md) |
| — | [2.1.1: bundled PDFium update](handoffs/release-2.1.1/pdfium-update.md) |
| 048 | [Flatpak E2: rebuild on 8206, Rust 1.98, render difference](handoffs/048-flatpak-pdfium-from-source/e2-rebuild-on-8206.md) |
| — | [2.2.0 first task: silent Orca test](handoffs/release-2.2.0/orca-silent-test.md) |
| — | [2.2.0 enablers 1: Orca tool, scoped press, JPEG test files](handoffs/release-2.2.0/enablers-1.md) |
| 042 | [RFC 042 slice 1: scrolling keys + key-injection spike](handoffs/release-2.2.0/042-slice-1-scrolling.md) |
| 042 | [RFC 042 slice 1: verification on the real web view (Broadway)](handoffs/release-2.2.0/042-slice-1-verify.md) |
| 042 | [RFC 042 slice 2: tile focus (+ stand merge, + verification)](handoffs/release-2.2.0/042-slice-2-tile-focus.md) |
| 042 | [RFC 042 slice 2b: focus fixes (scale key, zen, Tab exit, lost character)](handoffs/release-2.2.0/042-slice-2b-focus-fixes.md) |
| 042 | [RFC 042: is the focus gap after the grid new? (read-only check)](handoffs/release-2.2.0/042-tab-gap-check.md) |
| 050 | [RFC 050: search takes you to each match (premise check, model, app, verification)](handoffs/release-2.2.0/050-search-navigation.md) |
| 050 | [RFC 050 follow-ups: IME guard path, typing-delay sweep, status events](handoffs/release-2.2.0/050-follow-ups.md) |
| 050 | [RFC 050 fixes: stateless IME guard, status node per move, typing-loss experiment](handoffs/release-2.2.0/050-ime-and-status-fixes.md) |
| 050 | [RFC 050: one announcement per action; trace the lost first key](handoffs/release-2.2.0/050-typing-trace.md) |
| 050 | [RFC 050: was the lost first key default-prevented? (one bit)](handoffs/release-2.2.0/050-key-swallow-check.md) |
| 049 | [RFC 049 task 1: measure — engine harness, stand baseline, two tool fixes](handoffs/release-2.2.0/049-baseline.md) |
| 049 | [RFC 049 task 2: render duplicates, in-app search time, harness for any PDF](handoffs/release-2.2.0/049-measure-2.md) |
| 049 | [RFC 049 task 3: the same questions at the rate of real input (scroll, held F3/Enter, results, awaits)](handoffs/release-2.2.0/049-measure-3.md) |
| 049, 007 | [RFC 049 task 4: a scroll event is not a layout change (experiment, then the fix)](handoffs/release-2.2.0/049-scroll-generation.md) |
| 049, 007 | [RFC 049 task 5: commit the scroll-generation fix (a scroll is not a layout change)](handoffs/release-2.2.0/049-scroll-generation-commit.md) |
| 051 | [RFC 051 spike S1: what can a Linux child be denied? (probe, no PDFium; spike approved 2026-12-21)](handoffs/release-2.2.0/051-spike-s1-linux.md) |
| 051 | [RFC 051 spike S2: what can a Windows or a macOS child be denied? (probe on CI, no PDFium)](handoffs/release-2.2.0/051-spike-s2-windows-macos.md) |
| 051 | [RFC 051 spike S2b: does an AppContainer start with a registered profile? (Windows, CI only) + the CI-only guard](handoffs/release-2.2.0/051-spike-s2b-appcontainer.md) |
| 051 | [RFC 051 spike S3 (Linux): does PDFium work inside Landlock + seccomp, and what does a second process cost?](handoffs/release-2.2.0/051-spike-s3-linux-pdfium.md) |
| 051 | [RFC 051 spike S3 amendment (Linux): the font allowance, a pre-warmed child, an allow-list seccomp filter on a broad corpus](handoffs/release-2.2.0/051-spike-s3b-linux-allowlist-fonts.md) |
| 051 | [RFC 051 spike S3c: PDFium inside the Windows and macOS restrictions, and the cost there (CI only)](handoffs/release-2.2.0/051-spike-s3c-windows-macos-pdfium.md) |
| 051 | [RFC 051 spike S4a (Linux): failure behaviour of the parent — supervisor prototype, fault-injecting child, protocol bounds](handoffs/release-2.2.0/051-spike-s4a-supervisor-linux.md) |
| 051 | [RFC 051 spike S4a2 (Linux): a restart policy that keeps a document readable, deadlines that follow the request, no core dumps from the child](handoffs/release-2.2.0/051-spike-s4a2-supervisor-policy.md) |
| 051 | [RFC 051 spike S4b: failure classes and a learned deadline (Linux), then the supervisor on Windows and macOS (CI)](handoffs/release-2.2.0/051-spike-s4b-supervisor-windows-macos.md) |
| 051 | [RFC 051 spike S4c: crash artefacts with a marker string, parent death with a stuck child, a deadline that learns from timeouts and pixels, the 58 dumps](handoffs/release-2.2.0/051-spike-s4c-open-items.md) |
| 051 | [RFC 051 spike S5 (Linux): a run on the owner's real documents — numbers only, nothing copied](handoffs/release-2.2.0/051-spike-s5-real-documents-linux.md) |
| 052 | [RFC 052: the tag prepares the Store draft (workflow, scripts, fakes, tests, documents)](handoffs/release-2.2.0/052-store-draft-from-the-tag.md) |
| 053 | [Search options: match case and whole word](accepted/053-search-options-match-case-whole-word.md) | Accepted 2026-12-28 — 2.2.0 item B5 |
| 052 | [RFC 052 follow-ups: the Windows rehearsal, the CLI's telemetry from its source; S5: dump switch before kill filters, progress on stderr](handoffs/release-2.2.0/052-follow-ups-and-s5-dump-switch.md) |
| 051 | [Spike S5: the run on the owner's documents, by the dev team](handoffs/release-2.2.0/051-s5-run-on-the-owners-documents.md) |
| 028/029 | [Session memory: the picker's last folder, the zoom view's scale](handoffs/release-2.2.0/028-029-session-memory.md) |
| 063 | [Search options (#63), step 1: what PDFium does with match case and whole word — engine only](handoffs/release-2.2.0/063-search-options-engine-check.md) |
| B3 | [Small truths, first batch (button rule, window title, panel shift, macOS wording, a comment) and stand hygiene](handoffs/release-2.2.0/b3-small-truths-1.md) |
| 053 | [RFC 053: the two search options in the panel](handoffs/release-2.2.0/053-search-options-ui.md) |
| 053 | [RFC 053 follow-up: F3 and Shift+Enter on the option checkboxes](handoffs/release-2.2.0/053-follow-up-f3-on-checkboxes.md) |
| B3 | [Small truths, batch 2: what the screen reader is told (Settings, zoom view)](handoffs/release-2.2.0/b3-small-truths-2-screen-reader.md) |
| B3 | [Small truths, batch 3: the zoom view's page buttons and a repeated label](handoffs/release-2.2.0/b3-small-truths-3-zoom-footer.md) |
| 041 | [RFC 041 task 1: measure the grid area, the rebuild cost and the scrollbar (no code change)](handoffs/release-2.2.0/041-measure-viewport.md) |
| 041 | [RFC 041 implementation: slice 1 the saved window size, slice 2 Auto follows the page area](handoffs/release-2.2.0/041-implementation.md) |
| 041 | [RFC 041 follow-up: the column count is capped by the page count](handoffs/release-2.2.0/041-follow-up-key-capped-by-pages.md) |
| 054 | [RFC 054 release hygiene: archive from the commit, PDFium pin check and note, certification gate, provenance code](handoffs/release-2.2.0/054-release-hygiene.md) |
| 055 | [PDFium in Its Own Process: the Build, Its Order, and What May Be Said About It](proposed/055-pdfium-engine-process-build.md) | Proposed 2027-01-02 — 2.4.0 candidate; build design for RFC 051; owner decisions D1-D6 in § 10 |
| 054 | [RFC 054 follow-up: verify inside `attest`; the Kit gate knows the Kit's version](handoffs/release-2.2.0/054-follow-up-verify-in-attest-and-kit-version.md) |
| 055 | [PDFium in Its Own Process: the Build, Its Order, and What May Be Said About It](proposed/055-pdfium-engine-process-build.md) | Proposed 2027-01-02 — 2.4.0 candidate; build design for RFC 051; owner decisions D1-D6 in § 10 |
| 054 | [RFC 054 follow-up 2: the gate reads the Kit's version from the report itself](handoffs/release-2.2.0/054-follow-up-2-kit-version-from-the-report.md) |
| 055 | [PDFium in Its Own Process: the Build, Its Order, and What May Be Said About It](proposed/055-pdfium-engine-process-build.md) | Proposed 2027-01-02 — 2.4.0 candidate; build design for RFC 051; owner decisions D1-D6 in § 10 |
| 032 | [RFC 032 persistent recent files, opt-in (2.3.0; starts after the 2.2.0 tag)](handoffs/release-2.3.0/032-persistent-recent-files.md) |
| 049 | [RFC 049 the search as a job: progress, Stop, Escape, yield (2.3.0 E1; starts now)](handoffs/release-2.3.0/049-search-job.md) |
| 049 | [RFC 049 follow-up: entering Zen mid-search stops the search with the message](handoffs/release-2.3.0/049-follow-up-zen-stops-with-a-message.md) |
| E2 | [2.3.0 E2 PNG encoder settings: measure first (rule fixed beforehand; no program change)](handoffs/release-2.3.0/e2-png-encoder-settings-measure.md) |
| E2 | [2.3.0 E2 part 2: adopt compression level 2 + adaptive filter (the measured elbow)](handoffs/release-2.3.0/e2-png-encoder-adopt-level-2.md) |
| RFC 032 | [2.3.0 RFC 032 follow-up: privacy sentence, visible failed save, shorter notice](handoffs/release-2.3.0/032-follow-up-words-and-failed-save.md) |
| 220 | [2.2.0 CHANGELOG and QA lines for what is already built](handoffs/release-2.2.0/220-changelog-and-qa-lines.md) |
| 220 | [2.2.0 release-candidate text: heading, resolved sentence, architecture tree (starts on the architect's word: "window-size result: equal" or "window-size: not checked")](handoffs/release-2.2.0/220-release-candidate-prep.md) |
| 031, 033 § 12 | [2.1.0 Slice S1 — Settings Integrity and Escape Step 2](handoffs/release-2.1.0-s1-settings-integrity-and-escape/implementation-handoff.md) |
| 044 | [2.1.0 Slice S2 — Settings Screen](handoffs/release-2.1.0-s2-settings-screen/implementation-handoff.md) · [follow-up: `0` key](handoffs/release-2.1.0-s2-settings-screen/follow-up-reset-key.md) · [follow-up: radio group = one Tab stop](handoffs/release-2.1.0-s2-settings-screen/follow-up-radio-tab-stop.md) |
| 046 | [2.1.0 Slice S3a — Third-Party Licences File](handoffs/release-2.1.0-s3a-third-party-licences/implementation-handoff.md) |
| 045 | [2.1.0 Slice S3b — Linux Runtime Libraries](handoffs/release-2.1.0-s3b-linux-runtime-libraries/implementation-handoff.md) |
| 047, 045 pin | [2.1.0 Slice S3c — MSIX Validation and QA Package](handoffs/release-2.1.0-s3c-msix-validation-and-qa-package/implementation-handoff.md) |
| 031, 033 § 12, 044–047 | [Release Candidate 2.1.0 (preparation; no release)](handoffs/release-2.1.0/release-candidate.md) |
| 044 (B6 of the RC) | [Settings dialog: what a screen reader receives](handoffs/release-2.1.0/settings-accessibility-check.md) |
| 048 | [Flatpak PDFium — E1: build in the Freedesktop SDK, engine tests on it](handoffs/048-flatpak-pdfium-from-source/e1-build-and-test.md) |
| 031, 044, 033 § 12 | [2.1.0 combined real-window pass (S1 + S2)](handoffs/release-2.1.0-real-ui-pass/implementation-handoff.md) · [pass v3 work order (approved)](handoffs/release-2.1.0-real-ui-pass/pass-v3-design.md) |

---

## Archive

Withdrawn or superseded RFCs live in [`archive/`](archive/README.md) (RFC 000). None yet.

---

## Migration RFCs — all implemented

| ID | Title | Milestone |
|----|-------|-----------|
| 001 | [Dioxus Application Shell and Workspace Layout](done/001-dioxus-application-shell-and-workspace-layout.md) | M2 (alpha.1) |
| 002 | [Platform File Picker, Drag-Drop, File Manager](done/002-platform-file-picker-drag-drop-and-file-manager-integration.md) | M5 (alpha.3) |
| 003 | [PDFium Loader and Bundled Dynamic Distribution](done/003-pdfium-loader-and-bundled-dynamic-distribution.md) | M0 (alpha.1) |
| 004 | [Document Session Model](done/004-document-session-model.md) | M1 (alpha.1) |
| 005 | [Single-Page Render Vertical Slice](done/005-single-page-render-vertical-slice.md) | M3 (alpha.1) |
| 006 | [Tile Layout Engine](done/006-tile-layout-engine.md) | M4 (alpha.2) |
| 007 | [Lazy Render Queue and Cache](done/007-lazy-render-queue-and-cache.md) | M4 / M9 (alpha.2 / beta.2) |
| 008 | [Viewer Controls and Persistent Settings](done/008-viewer-controls-and-persistent-settings.md) | M5 (alpha.2/3) |
| 009 | [Dashboard and Session History UX](done/009-dashboard-and-session-history-ux.md) | M2/M5 (alpha.1/3) |
| 010 | [Search Result Model and Page Markers](done/010-search-result-model-and-page-markers.md) | M6 (alpha.4) |
| 011 | [Search Highlight Coordinates and Rendering](done/011-search-highlight-coordinates-and-rendering.md) | M6 (alpha.4) |
| 012 | [Zoom Overlay](done/012-zoom-overlay.md) | M7 (beta.1) |
| 013 | [Zen Mode and Keyboard Accessibility](done/013-zen-mode-and-keyboard-accessibility.md) | M5/M7 (alpha.3/beta.1) |
| 014 | [Cross-Platform Packaging and Release Artifacts](done/014-cross-platform-packaging-and-release-artifacts.md) | M8 (beta.1) |
| 015 | [CI Smoke Tests for Rendering and Search](done/015-ci-smoke-tests-for-rendering-and-search.md) | M0/M9 (alpha.1/beta.2) |
| 016 | [Security and Privacy Hardening](done/016-security-and-privacy-hardening.md) | M5/M9 (alpha.3/beta.2) |
| 017 | [Internationalization and Language Resources](done/017-internationalization-and-language-resources.md) | M2 (alpha.1) |
| 018 | [Package Artifact Smoke Test](done/018-package-artifact-smoke-test.md) | 2.0.0-beta.9 |
| 019 | [FAQ Correction for Full-Path Window Title Setting](done/019-faq-title-path-setting-doc-correction.md) | 2.0.0-beta.9 |
| 020 | [Release PDFium Bundling Documentation Correction](done/020-release-pdfium-bundling-doc-correction.md) | 2.0.0-beta.9 |
| 021 | [Hardcoded UI String i18n Sweep](done/021-i18n-hardcoded-ui-string-sweep.md) | 2.0.0-beta.9 |
| 022 | [Contributor Test Layout Documentation Correction](done/022-contributor-test-layout-doc-correction.md) | 2.0.0-beta.9 |
| 023 | [Single-Page PDF Text Selection Layer](done/023-pdf-text-selection-layer.md) | 2.0.0-beta.8 |
| 024 | [Encrypted PDF Detection Hardening](done/024-encrypted-pdf-detection-hardening.md) | 2.0.0-beta.10 |
| 025 | [Password-Protected PDF Opening Workflow](done/025-password-protected-pdf-opening.md) | 2.0.0-beta.11 |
| 026 | [PDF Link and Outline Navigation](done/026-pdf-link-outline-navigation.md) | 2.0.0-beta.11 follow-up |

---

## Future themes

See `docs/design/RFC-FUTURE-notes.md` for deferred candidates, including
post-2.0 ideas and possible v2.1 themes.
