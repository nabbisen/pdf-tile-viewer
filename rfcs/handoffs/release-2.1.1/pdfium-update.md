# 2.1.1 — update the bundled PDF engine (PDFium)

Owner-approved 2026-12-12: 2.1.1 contains **only the engine update**. Governing rules: RFC 036 (pinned, checksum-verified downloads) and
the bump procedure in `docs/src/contributors/dev.md` ("PDFium pin and checksums").

## Why

The pin is `chromium/7920` (2026-06-29). Fixes published since are missing from it. The one that clearly reaches this app:
**CVE-2026-121113** (rated High): a buffer overflow while repairing damaged JPEG data, triggered by a crafted PDF. Rendering a page
is enough, and nothing sandboxes PDFium here.

## Target: `chromium/8206`

Checked by the architect in PDFium's history (820 commits in 8206 and not in 7920):

| CVE | Fix commit | Code |
|---|---|---|
| CVE-2026-121113 | `4150fb564e0d` | JPEG decoder (**reachable: rendering**) |
| CVE-2026-121179 | `0a21f66dd0c6` | form-field focus (we send PDFium no input events) |
| CVE-2026-147964 | `02829e813fdc` | XFA (not in our build) |
| CVE-2026-147995 | `1799c8d533c8` | object traversal (likely save paths; we never save) |

Use 8206 even if a newer build has appeared: it is the one that was checked. `pdfium-render` stays at its current version.

## Scope

Only the pin, its checksums, the texts that name it, and the CHANGELOG. **No dependency updates, no code changes, no cleanup.** If the
new engine needs a code change, stop and report.

## Rules

Directly on `main`, one actor at a time. **Forbidden on `origin`:** tags, *Prepare release*, `release.yml`, `msix-store.yml`, any
Release or Store action, repository settings. No installs (check presence only). No GUI window. Files stay inside the project; the
only work folder is `.git-exclude/tmp/pdfium-2.1.1/`, removed at the end. A command refused by the permission check is reported, not
worked around.

## Steps

**0. Keep the old engine for comparison.** Before any edit: `bash ci/fetch-pdfium.sh`, then copy the library and the downloaded
archive's licence files (`LICENSE`, `licenses/`) into the work folder, under `old/`.

**1. Bump**, as `dev.md` describes (all places it names; two separate downloads and the GitHub asset digest must agree, for all five
assets). Replace the 7920 checksum lines and their comment. Then `git grep -n 7920`: update every statement about the *current* pin
(docs, self-test strings). Leave history alone (CHANGELOG past entries, `rfcs/`).

**2. Build and test.** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`PTV_REQUIRE_NODE=1 PDF_TILE_VIEWER_PDFIUM_DIR="$(pwd)/ci/.pdfium" cargo test --workspace`, all `ci/*-self-test.sh`, the package smoke.
Confirm that **no engine test skipped itself** for lack of the library.

**Stop and report, do not adjust anything**, if: the library does not bind; a symbol is missing; any test fails; a recorded geometry
value changes.

**3. Compare old and new** with a small program in the work folder (not committed), for **every page** of every PDF in
`crates/pdf_engine/tests/fixtures/` and `.git-exclude/fixtures/corpus/` (the password fixture with its test password):

- opens or fails, with the same error;
- page count, page sizes, outline and link counts;
- extracted text per page (search and selection depend on it);
- the page rendered at 1000 px width: identical, or the share of differing pixels and the largest channel difference.

Look at the worst differing pages and say what differs. **Stop** for: missing or moved content, different text, different geometry,
or a page or file that worked before and does not now.

**4. Licences.** Compare the old and new archives' licence files. List components added, removed or with a changed licence. Any GPL,
LGPL or AGPL text: **stop**. Check that the generated `THIRD-PARTY-LICENSES.txt` still contains PDFium's licences (if `cargo-about`
is not present, say so and compare the archive files only).

**5. CHANGELOG.** Add above `[2.1.0]`, unchanged unless a step shows it is wrong:

```markdown
## [Unreleased]

### Security

- **The bundled PDF engine (PDFium) is updated from `chromium/7920` to `chromium/8206`. Please update.** The old build lacked
  security fixes published after it, among them CVE-2026-121113: a crafted PDF could corrupt memory while a page was drawn. The app
  does not sandbox PDFium. The update also carries the fixes for CVE-2026-121179, CVE-2026-147964 and CVE-2026-147995, which, as far
  as we can tell, this app cannot reach.
```

**6. Commit and push** (`git push origin main`), wait for CI.

## Report

`.git-exclude/review-request/release-2.1.1-pdfium/README.md`: per step the command, expected and actual; the checksums and how they
were confirmed; the comparison table; the licence differences; anything that surprised you. Raw outputs beside it.

## After review (architect)

*Prepare release* (2.1.1), build-only and Store runs, readiness including the engine check in `release-qa.md`. The tag waits for the
owner's own go-ahead.

## Gate log (architect)

- 2026-12-12: report reviewed and **accepted**. The step 4 stop was right: "any GPL text" was written too broadly. The notice is ICU's
  appendix for build scripts (`pkg.m4`, `config.guess`, Autoconf exception), not code in the library, identical in 7920 and already
  shipped in 2.1.0. The architect committed the bump from the working tree. Nothing further for the dev team.
- **Closed.** 2.1.1 is released: tag `2.1.1` on `45dfb04`, on the owner's go-ahead. Release run 48961908241 and the automatic Store run
  48962995445 succeeded. The Store upload is the owner's.
