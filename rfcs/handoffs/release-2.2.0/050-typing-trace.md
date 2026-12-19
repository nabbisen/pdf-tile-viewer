# RFC 050 — one announcement per action, and the lost first key: trace it

Governing: `rfcs/accepted/050-search-next-previous.md` § 5.3 as amended 2026-12-19 ("one announcement per action"); review: `.git-exclude/reviewed/050-ime-and-status-review-2026-12-19.md`.
Rules as in `rfcs/handoffs/release-2.2.0/050-ime-and-status-fixes.md` (`TMPDIR` inside the scratch folder first; main only; no install; Broadway only; each key once; deadlines on every wait; read the driver's start-state lines before calling
anything an app defect; no tag or release action). Order: **A** (code, one commit, CI green) → **B** (the trace, scratch-only instrumented builds; independent of A, may run first).

## Part A — one announcement per action (code, one commit)

1. The status paragraph exists from the moment the panel opens, **empty**, keyed by the counter (so its first text creates no node by itself). Today it is rendered only when there is text.
2. `Searching…` is written **in place and never announces** (no counter bump): as now, plus the paragraph already existing.
3. The end of a search with **results** does **not** bump the counter (the move to the first match that follows bumps it once and writes the position). The end of a search with **no results**, a **too-short query**, a **failure**, a next/previous with nothing to step through, each step and each wrap: one bump each, as now.
   `Clear` writes an empty text and does not need a bump (say what you did).
4. Tests: render tests for the sequence a new search produces (`Searching…`, results, move) = exactly **one** new paragraph node; no-results = one; step = one; wrap = one. Update the source guard of `announce_state` accordingly (which states announce). Each new or changed test failing once.
5. Standard checks, one commit, push, CI green on all jobs. **Do not start the verification of A before CI is green.**
6. Verification on the stand with the AT-SPI listener of the last task (stock build of the commit): a first search and a later new search each raise **one** `children-changed` remove+add pair on the status node (not two or three); a step raises one; the one-match repeats raise one each. Report the tables; do not claim speech.

## Part B — trace the lost first key (diagnose; do not fix)

Known: the bare WebKit view with one `<input>` never loses the first key (10 of 10 runs: `abc`); the app's search field does: after the panel was opened by its button 5 of 5 runs lost the first key of `a b c`; after a click into the field 6 of 15; independent of the delay (0.25–4 s);
in the earlier typings of a 13-key word the first **two** characters were lost in 12 of 14 first typings; every lost key had reached the app's Rust `onkeydown` handler. So the browser saw the key; the character did not stay in the field.
The question this task answers: **what happens to the first character between the key and the field's value?** Evidence only; no fix, no cause hunt beyond reading your own trace.

1. A scratch-only instrumented build (source restored and sha256-compared afterwards, binary deleted, patch kept as text in the report folder, as in the last tasks). For every `.search-input` the page installs, in the **capture** phase on the field, listeners for
   `keydown`, `keypress`, `beforeinput`, `input`, `keyup`, `focus`, `blur`, and a wrapper of the **`value` setter** of `HTMLInputElement.prototype` (`Object.getOwnPropertyDescriptor`), plus a `MutationObserver` on the field's `value` attribute.
   Each record carries `performance.now()`, the event type, `event.key`/`event.data`/`inputType` where they exist, and the field's current `.value`; each setter call also the value written (tag it `SET`). The records go to Rust (`dioxus.send` on the `eval` channel) and are printed with `eprintln!` into the app log.
   Do not log anything else; keep the instrumentation under 60 lines.
2. **B1 (the app as it is):** ten fresh apps, `text-100.pdf`; five with the panel opened by its button and `a b c` sent after 0.5 s (one `bw-keys.py` call), five with the click series at D = 0.5 s. Per run: the read-back text and the full record list from 0.2 s before the first key until 1.5 s after the last. **Mark each run lost/kept.**
3. Report, for each **lost** run, the record of the **first key** only, in order, in a table (time, type, key/data, `.value` after): did `keydown`, `keypress`, `beforeinput`, `input` occur for it; was the value ever set by script (`SET`) afterwards and to what; did a `blur`/`focus` happen
   in between. For each **kept** run the same for comparison (one is enough). Then one paragraph in plain words: what the records show. **If the records show a script write that removes the character, say where it comes from only as far as the records show it** (no source hunt).
4. **B2 (one change, scratch only):** the same ten runs with the field's `type` changed from `search` to `text` (the only edit, in the instrumented source). Report lost/kept counts. If B1 and B2 differ, say so; if not, say so.
5. Both builds are scratch-only. Nothing from B is committed.

## Report

`.git-exclude/review-request/050-typing-trace/README.md`: A (commit, CI run, test counts, failing-once table, the AT-SPI event tables); B1 (ten runs: lost/kept, the first-key tables, the paragraph), B2 (counts); silence numbers and owner-state line per run.
Close: scratch removed (`TMPDIR` too), `.git-exclude/tmp/` back to its entries, nothing installed, `git status` clean, no tag or release action. End with one line: what only the owner's hands can decide.
