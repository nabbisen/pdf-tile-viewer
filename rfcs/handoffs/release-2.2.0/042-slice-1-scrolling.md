# RFC 042 — slice 1: scrolling keys for the page grid (+ one spike)

Governing RFC: `rfcs/accepted/042-grid-keyboard-navigation.md` (§ 5.1 and § 7; accepted by the owner 2026-12-14). This handoff executes it and
must not redefine it. If the RFC and the code disagree in a way the RFC did not foresee, stop and write the question into the report.
Slice 2 (tile focus) is **not** part of this handoff.

Working model: directly on `main`, one actor at a time, `main` green. Forbidden on `origin`: tags, *Prepare release*, `release.yml`,
`msix-store.yml`, Release or Store actions. No new dependency, no install. Files stay inside the project; scratch only in
`.git-exclude/tmp/<new folder>` (removed at the end; record the entries first). **No window on the owner's display in this handoff** (a
real-window pass comes after review, with the owner's "go"). A command refused by the permission check: stop and report it.

## Part A — the keys (a commit)

**What.** In the base, outline and search layers, when the key is not typed into a text field, these keys scroll the grid:

| Key | Result |
|---|---|
| `PageDown` / `PageUp` | one viewport height minus a 10 % overlap, down / up |
| `Home` / `End` | to the very top / bottom |
| `↓` / `↑` | 80 px down / up |
| `→` / `←` | 80 px right / left |

Not in the zoom layer, not under a dialog, not in zen mode **differently**: zen mode scrolls the same way. Ctrl, Alt and Meta
combinations stay `Other` (the system's).

**Design (as in the RFC, made concrete).**
1. `domain::shortcuts`: add `KeyDescriptor::ArrowUp` and `ArrowDown`; add `ShortcutAction::Scroll(ScrollStep)` with
   `ScrollStep { PageUp, PageDown, Top, Bottom, LineUp, LineDown, LineLeft, LineRight }`; resolve the table above in the base-like
   layers only. The zoom layer and the dialog layer are unchanged (their tests must still pass untouched).
2. `domain` (a new small pure function, tested without a GUI): `scroll_target(step, offset, viewport, content) -> offset` with sizes in
   pixels, **clamped** to `[0, content − viewport]` on both axes; constants `LINE_STEP_PX = 80`, `PAGE_OVERLAP = 0.10` named in one place.
   Content not larger than the viewport: the offset stays 0.
3. `keys.rs`: map `Key::ArrowUp`/`ArrowDown` to the new descriptors.
4. `app`: keep the mounted element of `main#viewer-scroll` (its `onmounted` stores the `MountedData`), and on `Scroll(step)` read the
   current offset and sizes (`get_scroll_offset`, `get_scroll_size`, `get_client_rect`) and call `scroll_to`/`scroll` with **instant**
   behaviour, not `eval`. The keydown handler calls `prevent_default` **when the resolver returned an action** (so the web view does not
   scroll a second time), and for nothing else. The existing scroll handler already feeds the render scheduler; do not touch it.
5. **The outline panel keeps its own keys.** Focus inside the outline panel must not scroll the grid: give the outline panel's root an
   `onkeydown` that stops propagation of these keys (the same idea as `editable_field_keys`), and add a test of the same kind as
   `tests/editable_fields.rs` that fails when it is missing. Say in the report how the search panel's non-text controls behave
   (they are buttons: the keys scroll the grid; confirm that is what the code does).
6. Docs: `docs/src/intermediate/shortcuts.md` (a "Scrolling" table; the sentence on focus stays true), `docs/src/new-users/tile-grid.md`
   if it speaks of scrolling, `docs/src/contributors/release-qa.md` (one line per key, in the section for the viewer shortcuts), and
   the CHANGELOG under a new `## [Unreleased]` heading: **Added**, in plain words, one paragraph. (`## [2.2.0] - unreleased` is
   written when the release is prepared; use `[Unreleased]` now.)

**Tests (cheapest level first).**
- Resolver matrix (extend `crates/domain/src/shortcuts/tests.rs`): every new key in every layer, with and without zen; the zoom and
  dialog rows exactly as before.
- `scroll_target`: each step at the top, the middle, the bottom; content smaller than the viewport; sideways with a wide grid; the
  overlap; no negative or past-the-end result for any input (a small property-style loop over offsets).
- `keys` mapping: arrows up and down; Ctrl/Alt/Meta variants are `Other`.
- The outline-panel test of item 5.
- **Show each new test failing once for its own reason** before you keep it (a temporary edit, restored byte for byte), as before.
- Standard checks: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `PTV_REQUIRE_NODE=1 cargo test --workspace` (no skip), all `ci/*-self-test.sh`. One commit; `git push origin main`; wait for CI green.

## Part B — spike: can keys be injected into the silent stack? (no commit, no window on the owner's display)

Question: with `.git-exclude/tools/orca-silent/` (Broadway, private buses), can a **key press reach the real app**, so that Orca's
speech after a key can be recorded? Candidates, to be tried in this order and each stopped at its first failure: AT-SPI
`generate_keyboard_event` / the device-event API against the private bus; a key event sent to the Broadway display by its own protocol;
anything else you can name after reading `broadwayd --help` and the GTK documentation. Do not use `wtype`, `xdotool` or anything that
talks to the owner's display. Report: which way works, with a 5-line proof (a key sent, the app's reaction in the tree), or that none
does and why. At most 100 lines of method; "none works" is a valid, useful answer.

## Report

`.git-exclude/review-request/042-slice-1/README.md`: Part A: the commit, the CI run and its result, test counts, the failing-once
evidence, the outline-panel behaviour, the search-panel behaviour, what you did not do. Part B: the answer. Close: scratch removed,
`.git-exclude/tmp/` back to its earlier entries, nothing installed, no tag or release action.

## After review (architect)

A real-window pass (keys on a 100-page and a 1000-page document, Linux, then the owner's Windows check) comes next, with the owner's
"go". Slice 2 waits for this slice's review.
