# RFC 050 — fixes after the follow-up measurements (guard design, status node, typing loss)

Governing: `rfcs/accepted/050-search-next-previous.md` **§ 5.5 and § 5.3 as amended 2026-12-19**; review: `.git-exclude/reviewed/050-follow-ups-review-2026-12-19.md`.
Rules as in `rfcs/handoffs/release-2.2.0/050-follow-ups.md` (including `TMPDIR` inside the scratch folder first; main only; no install; Broadway only; each key once; deadlines on every wait; read the driver's start-state lines
before calling anything an app defect; no tag or release action). Order: **A** (code, one commit, CI green) → **B** (the status node, may be the same commit; say) → **C** (verify on the stand) → **D** (the typing-loss experiment, independent of A–C and may run first, in any case before the report).

## Part A — replace the composition guard (RFC § 5.5)

1. **Remove** the `just_ended` flag, the `spawn`ed clearing task, `oncompositionstart/-end` handlers and `use_composition`/`Composition` (everything that implements the flag design), and the `just_ended` parameter of `should_submit`
   and `search_field_key`. Nothing else is to be left that implies the old design (comments, docs, tests, `release-qa.md`).
2. **Add the stateless guard.** A constant script (in the style of `FOCUS_SCRIPT` in `modal.rs`, with a `node` test using fake elements) that, for the element with the search field's class, once per element (a `dataset` mark),
   registers `keydown` in the **capture** phase: `if (e.keyCode === 229) e.stopPropagation();`. It is run by the field's `onmounted` (the field is re-created whenever the panel is re-opened). A keydown that is hidden this way never
   reaches `search_field_keys`; so neither `Enter` nor `Escape` nor `F3` acts while an input method owns the key.
3. **Rust side keeps** `event.is_composing()` as an independent second signal: `Enter`, `Escape` **and** `F3` with `is_composing()` true do nothing (stop propagation, no action, no `prevent_default`). `should_submit(is_composing)` stays the pure core;
   add the same pure rule for `Escape` and `F3` (`SearchFieldKey::Ignore` for all three while composing). Update the tests accordingly.
4. **Tests, cheapest first:** the node test (a fake element: an event with `keyCode 229` is stopped; `keyCode 13`, `27`, `114` (F3) are not; installed once per element even if the script runs twice; two elements each get one);
   the pure rows for `Enter`/`Escape`/`F3` × composing; the guard test that the field's `onmounted` runs the script and that no `just_ended`/`Composition` remains (a source guard in the style of `tests/search_field.rs`);
   the documented-table and `release-qa.md` lines (the owner's real-input-method steps of RFC § 5.5, both keys: `Enter` and `Escape`). **Show each new test failing once.** Standard checks; one commit; push; CI green on all jobs.
5. List in the report which other text fields in the app use `editable_field_keys` and whether each accepts free text (password prompt: yes; settings numeric fields: no). **No change** to them.

## Part B — the status paragraph is a new node on every move (RFC § 5.3)

The follow-up measurement (Part 3) showed no AT-SPI event when the text of the existing status paragraph changes, and `children-changed` events only when the paragraph is created or replaced. Give the paragraph a `key` that changes with every move
(a counter in the search state, incremented by each step, each wrap, each new search, `Clear`), so that Dioxus removes the old node and inserts a new one. Keep the region itself (`role=status`, `aria-live=polite`) as it is: it must exist before its content changes.
Test: a render test that two consecutive moves with identical text yield different keys; the counter does not change on re-renders without a move (a re-render must not re-announce). Show failing once.

## Part C — verify on the stand (Broadway; build of the commit after CI is green; **do not start before CI is green**)

1. **Guard, with synthetic events** (scratch-only instrumented build as in the follow-up, the page dispatches in one JS task; restore the source and delete the binary as before). On the new build, with a finished search ("step" state) and without ("new" state):

| # | The page dispatches on the field | Expected |
|---|---|---|
| a | `compositionend`, then `keydown Enter {keyCode:13, isComposing:false}` at once | the `Enter` **acts** (no flag any more; the old (a) is now a normal `Enter` after a `compositionend`: say so in the report) |
| b | `keydown Enter {keyCode:229, isComposing:false}` (the WebKit confirming `Enter`) | ignored |
| c | `keydown Enter {isComposing:true}` (Chromium) | ignored |
| d | `keydown Escape {keyCode:229}` with the panel open | ignored: the panel stays open |
| e | `keydown Escape {keyCode:27}` | the panel closes (normal) |
| f | `keydown F3 {keyCode:229}` | ignored; `keydown F3 {keyCode:114}` steps |
| g | `compositionend`, 1 s, `keydown Enter {keyCode:13}` | acts |

   First check in the page that `new KeyboardEvent('keydown', {keyCode:229}).keyCode` really is 229 in this web view (log it); if the init dictionary does not set `keyCode` here, say so and use `Object.defineProperty` on the event; state which.
2. **Status events:** the Part 3 listener again on the new build: first search, `Enter` 2→3, the wrap, and a one-match query with `Enter` four times (identical texts). Expect a `children-changed` pair at **each** move now. Report the tables; **do not** claim speech.
3. The usual silence numbers and owner-state line for each run.

## Part D — the typing loss: is it the stand or the app? (one discriminating experiment)

Facts so far: after focusing the search field (by the panel button: 5 of 5 runs; by a click: 6 of 15) exactly the **first** key of a `bw-keys` call is lost, independent of the delay (0.25–4 s); every lost key had reached the Rust key handler.
The question is whether a plain web view on the same stand does the same. Use the bare WebKit view of the DPI probe (the one that reported `innerWidth × innerHeight`; recreate it in the scratch folder with the existing toolkit, no install): a page with one `<input autofocus>`,
under the same private stack, Broadway, DPI module, one fresh view per run. Send `a b c` with `bw-keys.py` after a click into the input, D = 0.5 s and 2 s, **five runs each**, read the value back (from the page's own title or an AT-SPI read, state which).
Report the ten read-back strings. Rules for the conclusion: if the bare view also loses the first key (any run), it is **the stand** (WebKitGTK on Broadway): write one line into the tool README's limits and stop. If the bare view never loses it in ten runs, the app is suspect: stop and report, no cause hunt.

## Report

`.git-exclude/review-request/050-ime-and-status/README.md`: A (commit, CI run, test counts, failing-once table, what was removed, the list of fields), B (the test, the counter), C (the three tables), D (the ten strings and the conclusion). Close: scratch removed (`TMPDIR` too), `.git-exclude/tmp/` back to its entries,
nothing installed, `git status` clean, no tag or release action. End with one line: what only the owner's hands can decide (the real input method, `Enter` and `Escape`; a real Orca reading the status).
