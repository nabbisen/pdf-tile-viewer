# RFC 050 — one last cut at the lost first key: was `keydown` default-prevented?

Governing: the trace in `.git-exclude/review-request/050-typing-trace/README.md` (Part B) and its review `.git-exclude/reviewed/050-typing-trace-review-2026-12-19.md`.
Rules as before (`TMPDIR` inside the scratch folder first; main only; no install; Broadway only; each key once; deadlines on every wait; scratch-only instrumented build restored by sha256 and its binary deleted; no tag or release action; no fix, no source hunt).
Nothing is committed by this task.

## Why
In every lost run the page got `keydown` and `keyup` for the first key and **no `keypress`, no `beforeinput`, no `input`**; no script wrote the value. Two readings remain, and they point in opposite directions:
- **(1) the keydown's default action was prevented** (by something in our page or in Dioxus' event layer): then WebKit never produces `keypress`/`beforeinput`, and **our code is involved**;
- **(2) the toolkit swallowed the key before WebKit produced text** (the GTK input-method layer on this stand): then the page sees `keydown` and nothing more, **and `defaultPrevented` is false**.
One bit tells them apart: `event.defaultPrevented` of that `keydown` after all handlers have run.

## What to do
1. Take the instrumented build of the trace (B1, `type=search`; the patch is in your report folder) and add **one more record**: for every `keydown` on the field, a `setTimeout(…, 0)` scheduled from the capture listener reads `event.defaultPrevented`
   and writes it into the same record list (`DP=true|false`, with the key). In the same record, also read `event.cancelable`.
2. Ten fresh apps as in B1 (five by the panel button + 0.5 s, five by a click, `a b c` in one `bw-keys.py` call). Per run: lost or kept, and the `DP` value for the keydown of `a`, `b` and `c`.
3. Report one table (ten rows: read-back, lost/kept, DP(a), DP(b), DP(c)) and the sentence: **in the lost runs DP(a) was true / false**. If DP(a) is true in lost runs and false in kept runs: say so, stop (the next step is mine). If DP(a) is false everywhere: say so, stop.
4. Restore the source (sha256), delete the binary, rebuild `target/release/pdf-tile-viewer` from the restored source, close as before.

**Report:** `.git-exclude/review-request/050-key-swallow/README.md`. End with one line: what only the owner's hands can decide.
