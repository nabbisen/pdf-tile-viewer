# Follow-up — a radio group is one Tab stop (found by the real-window pass, 2026-12-08)

Governing: `rfcs/accepted/044-settings-screen.md` (§ 7: "Tab cycles within the dialog"; radios in a named group), the modal contract in `crates/app/src/components/modal.rs`. Source of the finding: `.git-exclude/review-request/2.1.0-real-ui-pass/README.md` § 3 (the second run aborted at S2-1).

## The defect

`modal.rs` handles every `Tab` itself (`TRAP_SCRIPT`): it takes the list from `focusable(root)` and moves to the next element. That list contains **all three language radios**, so Tab visits each of them. A native radio group is **one tab stop** (Tab enters on the checked radio and leaves to the next control; the arrow keys move inside the group and select). With the trap as it is, focus can sit on "English" while "日本語" is still the selected language, and a keyboard user needs three extra Tab presses to get past a three-item group. It is not wrong in the sense of losing focus; it is the kind of small surprise the owner's UX principle excludes, and the modal contract is shared by every dialog.

Arrow keys are not affected: `modal_key` calls `prevent_default` only for `Tab`.

## Change (small)

1. In the `focusable` function of the modal script (`modal.rs`, the `HELPER` string): a radio input that is **not checked** is not a tab stop when another radio of the same `name` **in the same root** is checked. (If no radio of the group is checked, only the first of the group is a tab stop, as in browsers.) Nothing else about the list changes; do not touch the trap logic, `open`/`close` scripts or the `inert` isolation.
2. **Level-1 proof, no window:** the filter is a pure function of the DOM nodes it is given. Add a test that runs the HELPER's `focusable` under `node` against plain JavaScript objects standing in for the elements (the repository already runs `node --check` on page scripts; if `node` is not available in CI for Rust tests, make it a script in `ci/` run in "release tooling" with a self-test, like the other shell checks — say which in the review request). Cases: three radios, one checked → only the checked one in the list; the checked one is the second → the second; none checked → the first; two groups with different names; a disabled checked radio; radios outside the root are ignored; a non-radio input is always kept.
3. Keep the existing structural tests of `modal.rs` green; run the existing `node --check` of the dumped scripts.
4. The scripts `.git-exclude/tools/gui-session/examples/s2_settings_pass.sh` (step D): the allow-list for "Tab stayed inside" must list **every control of the dialog**, including all three radios, and the Tab sequence must be **printed as it goes**; the expected sequence from the selected radio is checkbox → Show the settings file → Reset → Close → back to the selected radio (the unselected radios are no longer visited). Add one ArrowDown/ArrowUp step in S2-2 only if the script already has a step that changes the language by keyboard; otherwise do not add steps.

## Not in this follow-up

Any change to RFC 044's text (it already says "radios in a named group"); the pass itself (the architect asks the owner for it separately); other dialogs' markup.

## Acceptance / review request

Gate green and CI green on the pushed head. `.git-exclude/review-request/2.1.0-s2-radio-tab-stop/README.md`: the change, the test cases and their output, the `node` check, what is NOT proven (the real window), and the script change.
