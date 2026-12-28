# RFC 053 follow-up — `F3` (and `Shift+Enter`) on the two checkboxes

Governing: `.git-exclude/reviewed/053-search-options-ui-review-2026-12-28.md`, RFC 050 § 5.2, RFC 053 § 4, `crates/app/src/keys.rs` (`search_field_keys`, `search_field_key`), `crates/app/src/tests/editable_fields.rs`. Standing rules (main only, no install, no tag/release action, scratch below `.git-exclude/tmp/`, `export TMPDIR=...`, fmt/clippy/tests/self-tests green, `cargo tree -p app` identical, at most **2 CI iterations**, one commit).

## Problem (found by the dev team, finding 2 of the 053 report)
`F3` with the focus on **Match case** or **Whole word** does nothing: the checkboxes use `editable_field_keys`, which stops every key but `Tab`. In every other place of the app that has the search panel's focus (the field, the grid, the toolbar) `F3` steps to the next match. A key that works next to a control and not on it is a trap.

## Decision (architect)
The two checkboxes use **`search_field_keys`** (the search field's helper), with the panel's `on_submit`. Effects, all intended: `F3` / `Shift+F3` step (bubble to the viewer); `Enter` runs the panel's submit and `Shift+Enter` the backward one, exactly as in the field (the report's reading that `Shift+Enter` equals `Enter` on a box is replaced by this: one behaviour for the panel); `Escape` closes the panel; every other key is swallowed as before; the input-method rules are inert on a checkbox (no composition) and harmless.

## Do
1. Switch both checkboxes to `search_field_keys`. Update the guard `only_the_search_field_uses_the_search_variant` to what is now true and stays strict: the helper is used **only inside `search_panel`** (the field and the two checkboxes: assert the exact count, 3, and that every user is in the search panel's files). The other guards (every input has a key helper; none disabled) must still pass unchanged.
2. Tests: a unit test or source test per behaviour that is cheap (the pure `search_field_key` already covers the keys; add the assertion that the checkboxes' `onkeydown` is the search variant). Stand (Broadway, `bw-keys.py`, each key once, never rely on the first key after focusing): with a finished search and the focus on a checkbox: `F3` → "Match 2 of N", `Shift+F3` → back, `Shift+Enter` on a checkbox after no change → previous match, `Enter` after a toggle → new search; the focus stays on the checkbox each time.
3. QA line (section 6, the `F3` line): add "or on one of the two option checkboxes". No CHANGELOG line.

## Report
`.git-exclude/review-request/053-follow-up/README.md`: what changed, the stand readings, cargo tree comparison, CI run id, closing state. End with one line: what could not be tested and why.
