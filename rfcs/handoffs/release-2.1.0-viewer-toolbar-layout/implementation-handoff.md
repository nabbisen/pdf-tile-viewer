# 2.1.0 — viewer toolbar: language-independent height, complete focus ring

**Start only when the owner sends this to you. That message also permits the one real-window run of Step 3.** Work on `main`, commit locally, do not push.

## What was found (real-window pass v3, run 3)

1. **R2 FAIL:** switching Japanese → English moved both page tiles up by 3 px (sizes unchanged). The criterion "the tile rectangles are identical" stays as written. Reading: the top toolbar is taller with Japanese text, because its height follows font metrics (`.viewer-header { align-items: baseline }`, no explicit button height). Not yet measured.
2. **Focus ring cut off:** the ring of a focused button in the top toolbar has no bottom edge. The ring reaches 4 px below the button (`outline` 2 px at `outline-offset` 2 px); `.viewer-controls` follows the header with no space and paints over it. The same styles are in 2.0.2.

## Step 1 — confirm both causes without a window

A small script under `.git-exclude/tools/` (not shipped): WebKitGTK 4.1 in a `Gtk.OffscreenWindow` (`python3`, `gi`), loading a static copy of the markup of the top toolbar and the control bar (`screens/viewer/toolbar.rs`, `components/viewer_controls.rs`) with the real `crates/app/assets/main.css`, 1042 px wide, with the real `en` and `ja` strings. Read `getBoundingClientRect()` and record, for each language and with "More controls" closed and open: header height, control bar height, and the space between the lowest header button and the control bar.

Expected before any change: Japanese header about 3 px taller than English; space below 4 px. **If the script does not reproduce this, stop and report**: the reading is wrong and the fix would be a guess.

## Step 2 — fix (`crates/app/assets/main.css`)

Required, measured with the same script:

- at the same width, header height and control bar height are **equal** in English and Japanese, with "More controls" closed and open;
- at least **4 px** between every header button and whatever follows the header (control bar; also the search bar when it is open).

A likely way: `align-items: center` and at least 4 px bottom padding on the header, and an explicit height for the text buttons of both bars. Choose what the measurements support. No change of fonts, font sizes, wording or markup order. Header wrapping at narrow widths may differ between languages; that is outside this task.

Also: a `CHANGELOG.md` line under `[Unreleased]` → `Fixed` (plain words: focus ring of the viewer's top toolbar; the page no longer shifts when the language changes), and one line in `docs/src/contributors/release-qa.md` next to the Settings checks (tab through the top toolbar, every ring is complete; switching language does not move the page).

`cargo fmt --check`, `clippy -D warnings`, `PTV_REQUIRE_NODE=1 cargo test --workspace`, `mdbook build docs`.

## Step 3 — R2 once

Build the committed head first (no build of this project during the run), then:

```
bash .git-exclude/tools/gui-session/fixtures.sh add-build HEAD
OUT=.git-exclude/review-request/2.1.0-real-ui-pass-v3/run4 GS_SCRATCH=<scratch outside the project> \
  bash .git-exclude/tools/gui-session/examples/s2_r2_language_switch.sh .git-exclude/fixtures/builds/<head>/bin/pdf-tile-viewer
```

On a PASS the row saves `viewer-after.png`: the focus is on `⚙ Settings`; say whether its ring is complete on all four sides. One run only: a FAIL or an anomaly is reported, not repeated, and nothing is changed after it.

## Report

`.git-exclude/review-request/2.1.0-viewer-toolbar-layout/README.md`: the measurements before and after (a small table), the diff summary, the test results, the R2 verdict with its artefacts. If a command is refused by the permission check, stop and say which.
