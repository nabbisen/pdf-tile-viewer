---
project: PDF Tile Viewer
document_family: Post-2.0 / v2.1 candidate RFCs
language: English
date: 2026-07-10
status: Accepted 2026-12-28 (owner: "Approved as suggested", 2.2.0 item B1; the design points of § 7 were decided by the architect against the owner's philosophy and are open to the owner's veto)
baseline: PDF Tile Viewer 2.1.1 plus the unreleased 2.2.0 work
priority: 2.2.0 Tier B item B1
depends_on: RFC 012, RFC 023, RFC 026
---

# RFC 029 — Zoom Overlay Scale Preservation

## 1. Summary

Preserve the zoom overlay scale while the app is running so users do not need
to reset it each time they open a page in the zoom view.

This is a small user-facing convenience improvement. It should be designed
separately from persistent settings because persistence changes privacy and
schema behavior.

## 2. Motivation

Users often inspect several pages at the same zoom level. Resetting the zoom
overlay scale on every open interrupts that workflow, especially when checking
details across multiple pages.

## 3. Goals

- Preserve the last zoom overlay scale during the current app session.
- Keep tile-grid scale and zoom-overlay scale independent.
- Preserve text-selection, search-highlight, and link-overlay geometry.
- Avoid adding persistent settings in the first slice.

## 4. Non-Goals

- Persisting zoom scale across app launches.
- Changing tile-grid scale behavior.
- Adding per-document zoom memory.
- Adding animated zoom transitions; see RFC 030.

## 5. Proposed Behavior

The app should lift zoom overlay scale state above the overlay component so the
value survives closing and reopening the overlay. The state remains
process-memory-only. Opening a different document may either keep the global
session zoom scale or reset it; the recommended first design is global
session-only because it is simple and matches the user's immediate workflow.

## 6. Acceptance / QA Checklist

- [ ] Change zoom overlay scale on one page.
- [ ] Close and reopen zoom on another page; scale is preserved.
- [ ] Tile-grid scale is unchanged.
- [ ] Search highlights stay aligned after preserved zoom scale is used.
- [ ] Text selection stays aligned after preserved zoom scale is used.
- [ ] PDF link overlays stay aligned after preserved zoom scale is used.
- [ ] App restart resets the scale unless persistence is explicitly promoted.

## 7. Design points decided 2026-12-28 (checked against the philosophy; code read first)

**What the code does today.** The zoom view's scale is a local value of the overlay component (`zoom_overlay.rs`), set from `settings.viewer.zoom_overlay_scale` (default 2.7) **every time the overlay opens**; nothing writes it back. So a change of scale is lost at close, which is the problem of § 2. The setting exists in the settings file and is read and clamped, but no screen changes it.

1. **The scale of the session lives above the overlay** (in the viewer's state) and starts from the settings value. A change in the overlay changes it; closing and reopening, and opening another page, keep it. **It is not written to the settings file** (§ 3): the file stays the *starting* value, a person who hand-edits it still gets that value at each app start.
2. **Another document keeps the session scale.** The scale is a factor (percent of the page's size), so it means the same for every document; a person comparing two documents expects the same zoom (the owner's own QA line: open A, change the zoom, open B: it opens at the last zoom). Keeping it is the rule with the fewest exceptions. *Rejected:* resetting per document (a second rule that needs explaining).
3. **Minimum and maximum are the overlay's** (0.5 to 8.0). The settings clamp (0.2 to 8.0) is wider than the overlay's; a value below 0.5 in the file is clamped when used, as today. Not changed here.
4. **No visible new control and no announcement:** the percentage that is already shown is simply the remembered one. Screen readers hear nothing new.
5. **The tile grid's scale is untouched** and independent (§ 3). Highlights, text selection and link rectangles are computed from the scale in use (existing tests); a test must show them aligned at a remembered scale other than the default.
6. **Release QA gets lines** (change the scale on one page, close, open another page: the same percentage; the grid scale unchanged; restart the app: the settings value).
7. **Reset all settings… clears the remembered scale** (added 2026-12-28 at review; the dev team's idea, accepted): after a completed reset the file holds the default and the Settings text says Reset restores the zoom; a remembered scale would make the zoom view disagree with a reset. One rule: *the zoom view starts from the settings value until you change it, and Reset takes you back there.*
