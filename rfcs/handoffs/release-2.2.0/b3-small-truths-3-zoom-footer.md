# B3 small truths, batch 3 — two leftovers of the zoom view

Governing: `.git-exclude/reviewed/b3-batch2-review-2026-12-29.md`, `.git-exclude/review-request/b3-small-truths-2/README.md` (U3), RFC 050 § 5.6 (the `aria-disabled` pattern), the standing rules (main only, no install, no tag/release action, scratch below `.git-exclude/tmp/`, `export TMPDIR=...`, fmt/clippy/tests/self-tests green, `cargo tree -p app` identical, no new dependency, at most **2 CI iterations**, one commit per item, one push). Stand as in batch 2. **Measure first, then change.**

## V1 — the page buttons of the zoom view at the first and last page
The footer buttons *← Previous* and *Next →* (`zoom_overlay.rs`, `disabled: !can_prev`, `disabled: !can_next`, around lines 392 and 399) have the same mechanism as the scale buttons of batch 2: a disabled button should drop the keyboard focus out of the modal view. **Pre-registered expectation:** opening the zoom view on page 2, pressing `Enter` on the focused *← Previous* until page 1 is reached moves the focus out of that button (the same for *Next →* at the last page; use a short document). Measure with AT-SPI focus and Orca's focus speech, as in batch 2.
If confirmed: the same fix as U3a (`aria-disabled`, the click and the key paths return at the limit, the `[aria-disabled="true"]` look already in the CSS for `.icon-btn`: check that the footer buttons have it too, same look as today) with a guard test like `the_scale_buttons_at_their_limits_stay_focusable`. Take care of the existing page-step **keys** (arrows in the zoom view): they must behave exactly as today at the first and last page. If not confirmed: change nothing and report the readings.

## V2 — the visible label "Zoom" is read twice
Since U3b the live region says "Zoom 270%", and the visible `label` "Zoom" before it is read as well ("Zoom", then "Zoom 270%"). Decision (architect): the plain `label` (it labels no control) gets `aria-hidden="true"`; the live region's prefix stays; nothing else changes. **Check** with the tree and Orca's reading of the header (focus path and the read of the region): "Zoom" appears once before the percentage. If `aria-hidden` changes the name of any button or what Orca says on focus, report and revert.

## Report
`.git-exclude/review-request/b3-small-truths-3/README.md`: the readings before and after per item, files and rules changed, tests, cargo tree comparison, CI run id, closing state. End with one line: what could not be tested and why.
