# RFC 042 slice 1 — verification on the real web view, without the owner's display

Slice 1 (`6363d49`) has no test of its **wiring** (`viewer.rs`: the mounted element, `scroll_grid`, `prevent_default`), and the spike found
that keys can reach the real app on Broadway. So the wiring can be proven now, on the real WebKitGTK, before the owner's own check.
Governing: `rfcs/accepted/042-grid-keyboard-navigation.md` § 5.1, § 7; report of slice 1.

Rules as in `orca-silent-test.md` and `042-slice-1-scrolling.md`: no install, no window on the owner's display (Broadway only; the stack
unsets `DISPLAY` and `WAYLAND_DISPLAY`), one app instance, **each key sent once** (never re-sent), every wait polls with a deadline,
the first anomaly is the diagnosis, scratch only in `.git-exclude/tmp/<new folder>` (removed at the end), commit nothing to the
repository, no tag or release action, a refused command is reported.

## Part A — add the key helper to the tool, and make the silence criterion honest

In `.git-exclude/tools/orca-silent/` (the approved folder; no other new folder):
1. Add the spike's helper (`bw_key.py`: one key, optional click) as a part of the tool, with a `keys` mode or function that sends a
   **sequence** of keys, one connection per key or one for all (your choice, stated), and the click that gives the window focus. Keep it
   small (the spike method was 85 lines). README: what it does, that the click is needed (Broadway has no window manager), the
   limits (no hold-down, no modifiers unless you add and test them).
2. **Attribution of sink inputs.** In the spike run, five new sink inputs on the owner's server were counted "not mine" also when the pid
   could not be read. Make the watcher print three numbers: attributed to my processes, **not mine** (pid read, marker absent), and
   **unknown** (no pid readable); a run is silent-proven when attributed is 0 **and** the isolation barriers hold (no route to the
   server); unknown streams are reported, never counted as proof of anything. Update the README's "proof of silence" paragraph.
3. One verification run on the toy window, as in Part A of enablers 1: silent, owner state equal.

## Part B — slice 1 on the real app (build of `6363d49`)

Build with `fixtures.sh add-build 6363d49…` (temporary files inside your scratch folder, as before). Private stack, the app on
Broadway, input **only** through the new helper plus AT-SPI reads. Fixtures: `.git-exclude/fixtures/corpus/wp0/text-100.pdf` and
`text-1000.pdf`. Open each by the tool's usual way (a file argument or the picker path the GUI tool uses; if neither works on Broadway, say
so and use the way that does).

**How to read the scroll position:** from AT-SPI, the extents of the tile images/tiles (`Component.get_extents`, screen or window
coordinates) before and after each key; the scroll offset change is the change of the first tile's top. If AT-SPI cannot give extents,
report that and stop (do not guess); another way you can *name* is allowed (for example the vertical scroll bar's value).

Record, for each of these, the key sent **once**, the change in pixels, and the value the pure function predicts for that viewport
(`LINE_STEP_PX = 80`, page = viewport height × 0.9; read the viewport height from the tree):

| # | State | Key | Expected |
|---|---|---|---|
| 1 | document just opened, focus in the viewer (click once) | `Page_Down` | one page: height × 0.9 down; **not twice** (a doubled scroll would mean `prevent_default` failed) |
| 2 | | `Page_Up` | back to 0 |
| 3 | | `Down` ×1, then `Up` ×1 | +80, then −80 |
| 4 | | `End` | the very bottom (`content − viewport`); `Page_Down` again: no change |
| 5 | | `Home` | 0 |
| 6 | | `Right` / `Left` | no change (the grid is not wider than the window), and no error |
| 7 | zen mode (`z`) | `Page_Down` | scrolls the same |
| 8 | search panel open, focus in its text field | `Page_Down`, `Down` | **no** scroll; text stays as typed |
| 9 | focus on a search-panel button (the Clear button, by AT-SPI focus) | `Page_Down` | scrolls the grid |
| 10 | outline panel open (use `navigation-links-outline.pdf` for this one), focus on an outline item | `Page_Down` | the **grid** does not scroll |
| 11 | zoom view open | `Page_Down`, `Home` | the zoom view changes page; the grid behind does not scroll |
| 12 | a dialog open (Settings) | `Page_Down` | nothing scrolls |
| 13 | `text-1000.pdf`, document just opened | `End`, then wait until the last tile has an image | the last page is shown and rendered (the render scheduler followed the scroll) |

Anything that differs from the expected column by more than **2 px** (rows 1–5) is a finding; give the numbers, do not retune anything.
If the first key has no effect at all, send nothing more: that is the diagnosis; check once that the click really focused the window
(AT-SPI `focused` state) and report.

## Report

`.git-exclude/review-request/042-slice-1-verify/README.md`: Part A (the tool changes, the three attribution numbers on the verification
run, the README diff summary); Part B: the table with measured values, for each row pass/fail, the raw reads next to the report, the
binary's sha256, the machine load, anomalies. End with one line: what only the owner's hands can still decide (hold-down feel,
Windows, a real mouse wheel). Close: scratch removed, `.git-exclude/tmp/` back to its entries, nothing installed.
