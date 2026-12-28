---
project: PDF Tile Viewer
document_family: 2.2.0 RFCs
language: English
date: 2026-12-28
status: Accepted 2026-12-28 as plan item B5 (owner: "Approved as suggested"); the design points of § 5 were decided by the architect against the owner's philosophy and are open to the owner's veto
baseline: PDF Tile Viewer 2.1.1 plus the unreleased 2.2.0 work (RFC 050 search navigation)
priority: 2.2.0 Tier B item B5
depends_on: RFC 010, RFC 011, RFC 050
issue: "#63"
---

# RFC 053 — Search options: match case and whole word

## 1. Summary
The search panel offers two checkboxes, **Match case** and **Whole word**. The engine and the query type already carry both flags; nothing in the panel sets them. This RFC adds the two controls and fixes what they mean, what the status line says about them, and how they interact with the rules of RFC 050 ("same query steps, changed query searches").

## 2. What was measured first (2026-12-28; review `.git-exclude/reviewed/063-b3-batch1-review-2026-12-28.md`, report `.git-exclude/review-request/063-search-options-engine/README.md`)
All expectations written beforehand held for Latin text. **Match case**: `word` in `Word word WORD wOrd` finds 4, with the option 1. **Whole word**: `art` is not found inside `part` or `artist`; `-`, `'`, `:`, `.`, `,`, brackets and quotes are separators (`art-house`, `art's` count); **digits and the underscore belong to the word** (`art2`, `art_x` do not). Both options only narrow the default result and never find something the default does not; the two engine paths agree in all 48 tested combinations; order and highlight rectangles of shared matches are identical. **Japanese: whole word changes nothing for kanji and katakana** (running text, `東京都`, words between `、` `。`), because there are no spaces to delimit a word; it works for half-width Latin letters inside a Japanese font; full-width Latin matches full-width only and match case does distinguish full-width capitals. A run of spaces in the query behaves as one space. (Linux PDFium only; CI runs the same tests on all three systems.)

## 3. Goals and non-goals
Goals: the two options, honest about what they do; no surprise search; the status line says which conditions the shown result was made under. Non-goals: regular expressions, a "whole word" for Japanese (word segmentation is not PDFium's), accent folding, saving the options in the settings file, shortcut keys for the options, search across documents.

## 4. Design
1. **Two native checkboxes** in the search panel, labelled **Match case** and **Whole word** (ja: 大文字と小文字を区別する, 単語単位で検索). Always visible while the panel is open (a state the person cannot see is a state they will forget). Same height in English and Japanese and no layout shift when toggled (the panel's rule since the B3 T3 fix). Reached by `Tab` after the field's own controls and operated with `Space`; they are **never `disabled`** (a disabled control drops focus, RFC 050 Part 0); during a running search a toggle is accepted and applies to the **next** search.
2. **A toggle never starts a search.** `Enter` in the field and the Search button start one, as today. In RFC 050 terms the **query is the text plus the two options**: `Enter` with the same text **and** the same options as the shown result steps to the next match; if either differs, `Enter` runs a new search. (The code compares the text only today: `search_panel.rs`, the check `results.query.text.trim() == text`; it must compare the whole `SearchQuery`.) `F3` and the Previous/Next buttons step through the **shown** result, whatever the checkboxes say now, exactly as they do after the text field was edited.
3. **The result says what it was made under.** When at least one option was on for the shown result, the summary line (and the "No matches found." line) names it: *"12 matches found (match case, whole word)"*, *"No matches found (whole word)."* (ja in implementation). With both off, nothing is added: the lines are as today. Reason: an option left on from an earlier search would otherwise cut results silently and "No matches" would be unexplained. The step message ("Match 3 of 12 — page 5") is unchanged; no new announcement is added; the summary is announced once as today.
4. **Kept for the run, not in the settings.** Both start off at every start of the app; they are held at the app root (like the zoom scale of RFC 029) so closing the panel with `Escape`, another document or the zoom view do not reset them. Nothing is written to disk. **Reset all settings** does not touch them (they are not settings).
5. **Whole word is described, not hidden.** The checkbox has a description (`aria-describedby`, also shown as its tooltip): *"Matches whole words only. Words are separated by spaces and punctuation; digits and underscores belong to the word. It has no effect on Japanese text."* (ja in implementation). Spoken once, when that control gets focus. Match case needs none.
6. **The query is still trimmed** before it is checked and sent (a leading space is ignored by PDFium and a trailing one honoured; the panel hides the difference, so `word ` and `word` are the same search).
7. **Highlights, markers, the page list and the order of matches** are the engine's and unchanged; the options only decide which matches exist.

## 5. Philosophy check (clean, safe, secure, robust, never confusing)
- *No hidden state*: the checkboxes are visible; the result names the conditions; an option left on explains itself. *No surprise work*: a toggle searches nothing. *One rule*: "the query is text plus options" is the whole of RFC 050's stepping rule, nothing else changes.
- *Honest*: whole word's limits (digits, underscore, Japanese) are written where the person looks, not discovered; the measured behaviour is the documentation.
- *Safe/secure*: no file, no setting, no log line; the options are two booleans in memory.
- *Rejected*: re-running the search when a box is ticked (unrequested work, fights with the input method and with RFC 049's search-job design); resetting the options at every search (makes the feature useless); saving them in the settings (a changed settings schema for two booleans, and an option "left on" across restarts is the worst form of the trap); a hidden or disabled "Whole word" in Japanese mode (the document, not the interface language, decides what text is searched).

## 6. Verification (cheapest level first)
1. Unit tests: the "same query" rule over text × options (same → step; any difference → new search); the summary text for the four option settings in en and ja; the memory outlives the panel's close (state at the root).
2. Render tests: two checkboxes with names and descriptions; not `disabled` during a search; same panel height in both languages (the existing measurement method).
3. Stand (Broadway, keys by `bw-keys.py`): `search-options-latin.pdf`: `word` default / match case; `art` default / whole word: the **counts equal the engine test's** (`observed.txt`); `Space` toggles; `Enter` after a toggle searches again, after no toggle steps; the summary names the options; toggling during a search; focus never lost; AT-SPI: the description is attached to Whole word.
4. The owner (Windows session and Linux, with the real input method): toggle, search, a Japanese word with whole word on (it matches as without) and the help text is understood.
5. Release QA lines and `docs/src/new-users/search.md`: the two options, the digits/underscore/Japanese limits stated plainly.

## 7. Acceptance
- [ ] Two checkboxes, always visible, never disabled; a toggle searches nothing.
- [ ] `Enter` with changed text **or** changed options runs a new search; with both unchanged it steps.
- [ ] The summary and the "no matches" line name the options that were on; nothing is added when both are off.
- [ ] Options survive closing the panel and opening another document; they are not written anywhere; they are off at every start.
- [ ] The Whole word description exists, is attached, and says that it has no effect on Japanese text.
- [ ] The counts on the stand equal the engine test's counts for the same fixture and options.
- [ ] No change to results, highlights, markers, navigation or announcements when both options are off.
