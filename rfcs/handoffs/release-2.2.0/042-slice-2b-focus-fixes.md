# RFC 042 — slice 2b: focus fixes found in the slice 2 verification

Governing RFC: `rfcs/accepted/042-grid-keyboard-navigation.md` § 5.2 ("the focused tile keeps focus when the layout changes"; "Zen mode keeps the grid").
Review that led here: `.git-exclude/reviewed/042-slice-2-review-2026-12-16.md`. Rules as in the slice 2 handoff (`rfcs/handoffs/release-2.2.0/042-slice-2-tile-focus.md`):
main only, one actor, no install, no tag/release/Store action, nothing on the owner's display (Broadway only), each key sent once, first anomaly is
the diagnosis, scratch only in a new `.git-exclude/tmp/<name>/` (removed at the end; record the entries first), nothing outside the project (no `/tmp`),
a refused command is reported, not worked around. Use `.git-exclude/tools/orca-silent/` (`app-doc`).

## Part A — `-` moves the focus to tile 1 (defect)

Observed (slice 2 report, anomaly 1): tile 5 focused, scale 1.0; after `-` the focused tile is "Page 1 of 100", and stays so at 0.6 and 0.4.
`+` (1.2) and `0` keep tile 5. The `-` key is not a grid key: it bubbles from the tile to the viewer.
1. **Reproduce first**, on the build of `aa1486d`, in as few runs as possible, and write down the exact sequence (start scale, key, what AT-SPI says
   before and after). Does it also happen with `-` from 1.2, with Ctrl+wheel scale-down (use the viewer's own scale command if no wheel is
   available), with the Settings default scale changed? Only what is needed to bound the cause.
2. **Find the cause** by reading the code and, if needed, by a **scratch-only** instrumented build (a temporary `console`/log line, never committed;
   remove it and say so). Candidate causes, none assumed: the tile element is re-created or moved by the keyed diff when the layout changes
   (a focused node that is removed from the DOM and re-inserted loses focus); something else calls `focus` on tile 1 (the tab-stop attribute, the
   focus-return path of the zoom or modal code, `keep_focused_tile_in_view`); the scroll position clamps and the browser moves focus.
3. **Fix it at the cause**, not with a script that re-focuses afterwards unless the cause is shown to be the DOM re-insertion and no cleaner way exists
   (then say so in the report).
4. **Test at the cheapest level that can fail for the right reason** (a render test that the tile node keeps its key/identity across a scale change, a
   guard, or a unit test; if none is possible at that level, say why and rely on the Broadway rows below). Show each new test failing once.
5. Rows (Broadway, each key once): tile 5 focused → `-` ×3 → still tile 5 and in view; `+` ×2 → still tile 5; `0`; the same with the focus on tile 40 of
   `text-100.pdf`; and once with a 3-column state (scale 0.4) pressing `+`. Report positions.

## Part B — zen keeps the tile focus

Decision (architect): while a **page tile has focus**, entering and leaving zen leaves the focus on that tile. If a tile does not have focus, the
existing rule (RFC 033 § 5.5: entering zen focuses the viewer root, leaving it focuses the Zen button) is unchanged.
1. Implement in the existing zen effect in `viewer.rs`: the focus move happens only if the active element is not a `.page-tile`. Keep it small.
2. Docs: one sentence in `docs/src/intermediate/shortcuts.md` (zen) and the matching line in `release-qa.md`; the CHANGELOG `[Unreleased]` entry for slice 2 gets
   no new paragraph (same feature).
3. Tests: as cheap as possible (the decision is a pure function of "is a tile focused" if you extract it; test that). Show failing once.
4. Rows (Broadway): tile 5 focused → `z` → focus still tile 5, toolbar hidden; `Escape` (leaves zen) → focus still tile 5; with **no** tile focused (focus on the
   viewer root) `z` → root, `Escape` → the Zen button, as before.

## Part C — where does the focus go after the second `Tab`? (read-only)

On a fresh app, document open: click, `Tab` (tile), `Tab` again, `Tab` a third time. After each, report what AT-SPI says is focused anywhere in the app
(role, name; "nothing" is an answer, then also report the active-window state and whether the next key still reaches the app). Shift+Tab is not supported
by `bw-keys.py` (no modifiers): say so, or add a tested modifier send and report it. No code change unless it shows a trap (focus lost for good, or Tab cycling inside the
grid); a trap is a finding for the report, not something to fix silently.

## Part D — the lost first character, the way a person does it

Three fresh apps, one each: open the search panel by its button, **click** the text field (Broadway click at the field's extents, not AT-SPI `grab_focus`), wait
the time a person needs (~0.5 s), send `a` then `b` in one call, read the field. Report the three texts. If any loses a character, stop and report
(no cause hunting); otherwise the earlier result stays classified as the stand.

## Part E — one commit, CI, verification

Parts A and B in one or two commits (your choice), `git push origin main`, CI green on all jobs, then rows of A and B on the CI-green build. Standard
checks: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `PTV_REQUIRE_NODE=1 cargo test --workspace`, all `ci/*-self-test.sh`.

## Report

`.git-exclude/review-request/042-slice-2b/README.md`: A (the cause, with evidence; the fix; tests failing once; rows), B, C, D, commits and CI runs, binary sha256,
machine load, anomalies, what you did not do. Close: scratch removed, `.git-exclude/tmp/` back to its entries, nothing installed, no tag or release action.
