# RFC 042 — is the one-press focus gap after the grid new? (small read-only check)

Context: slice 2b, Part C: after the last tab stop (the grid) the second `Tab` leaves **nothing** focused and keys are dead for that one press
(`.git-exclude/review-request/042-slice-2b/README.md`). I need to know whether that is **new with slice 2** (the grid is now a tab stop) or
**older** (the same gap after the last toolbar control in 2.1.1). Nothing is changed in the code by this task.
Rules as before (main only, no install, no tag/release/Store action, Broadway only, each key once, nothing outside the project, scratch only in a new
`.git-exclude/tmp/<name>/` removed at the end, a refused command is reported).

1. **Build under test:** the existing baseline build of 2.1.1 (`45dfb04eecee`, in `.git-exclude/fixtures/builds/`). Use `app-doc` on `text-100.pdf`.
2. **Forward:** one click on the empty grid area, then `Tab` repeatedly until focus reaches the last tab stop of that build, and **one more `Tab`**.
   After each `Tab` report the AT-SPI focused node (role, name, or "nothing") and whether a following `+` still changes the scale (send it once per
   state; restore with `0`). Continue until the focus is back on a control. State how many `Tab` presses the gap took.
3. **Backward (Shift+Tab):** extend `bw-keys.py` so a key can be sent with Shift held (down before, up after the key; the same one connection; keep it
   small and tested on the toy window by typing a capital letter), then on **both** builds (2.1.1 and `0c635de3b30c`): from the viewer root, `Shift+Tab` repeatedly:
   what is focused after each, and is there a "nothing" state.
4. **Same forward series on `0c635de3b30c`** once more (it is in the 2b report; repeat it in the same session so both builds are measured by the same driver).
5. Say clearly: **gap in 2.1.1: yes/no**; **gap in `0c635de`: yes/no**; number of presses; whether the gap is in the same place (after the last control).
   Do not look for a cause and do not change code; if a gap exists in both, one sentence on whether the app or the web view hands the focus away is enough
   *only if you can show it from the AT-SPI tree*, otherwise say "not examined".

**Report:** `.git-exclude/review-request/042-tab-gap/README.md` (the two tables, raw reads next to it, the stand's three silence numbers and owner-state line per run).
Close: scratch removed, `.git-exclude/tmp/` back to its entries, nothing installed.
