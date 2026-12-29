# RFC 041 follow-up — the column count is capped by the page count (one small change)

Governing: `rfcs/accepted/041-auto-columns-follow-the-grid-area.md` § 5.3 ("an unchanged count rebuilds nothing"), `.git-exclude/review-request/041-implementation/README.md` finding 2, the review `.git-exclude/reviewed/041-implementation-review-2026-12-29.md`. Standing rules (main only, no install, no tag/release, scratch below `.git-exclude/tmp/`, fmt/clippy/tests/self-tests green, `cargo tree -p app` identical, one commit, one push, at most 2 CI iterations, **not at the same time as** any owner session on the stand).

**Why:** for a document with fewer pages than the rule's column count, the layout is rebuilt at every threshold crossing although the grid shows the same one row. The RFC's promise is "if what is shown does not change, nothing is rebuilt".
**Change:** in `use_layout_key` (`crates/app/src/screens/viewer/columns.rs`) the column count in the key is `min(rule's count, page count)` (at least 1). One pure helper if it keeps the code clearer.
**Tests:** (1) the memo-graph test of the one-page document: a 1-px sweep over the threshold causes **0** layout rebuilds; (2) a 3-page document: the count is capped at 3 at any width, one rebuild when crossing from 2 to 3 columns, none beyond; (3) a long document is unchanged (the existing tests stay green); (4) the existing source guards stay green.
**Stand:** none needed (no visible change); say so.
**Report:** `.git-exclude/review-request/041-follow-up-cap/README.md`, short: the change (file, function), the tests, CI run id. No CHANGELOG line, no doc change.
