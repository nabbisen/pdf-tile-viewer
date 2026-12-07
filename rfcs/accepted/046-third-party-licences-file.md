---
project: PDF Tile Viewer
document_family: 2.1 RFCs
language: English
date: 2026-12-07
status: Accepted — 2.1.0 (slice S3); not yet implemented
accepted: 2026-12-07 (owner; the owner may amend the text)
baseline: PDF Tile Viewer 2.0.2
priority: v2.1 committed
depends_on: RFC 014, RFC 016, RFC 036 (supply chain), the licence policy recorded in `deny.toml` (2026-12-02)
---

# RFC 046 — Third-Party Licences File

## 1. Summary

Every release archive and the Store package carry **one generated file with the
licence text and copyright notice of every third-party component that is in that
build**, instead of a hand-kept `NOTICE` that names only a few.

## 2. Motivation

The product is Apache-2.0. Its binary contains several hundred Rust crates (MIT,
Apache-2.0, BSD, ISC, Unicode, one MPL-2.0 crate) and a bundled PDFium (BSD-style with
its own third-party notices). Most of these licences ask that the notice and licence
text travel with binary distributions. `cargo deny` proves the *licence set is
acceptable*; it does not produce the notices. `NOTICE` today lists only some
components and says nothing of the rest. This is a compliance gap and, for users, a
question with no answer ("what is in this program?").

## 3. Design

1. **Generator.** `cargo-about`, a build-time tool that is not part of the product,
   pinned to an exact version in the workflow and installed from a **checksum-verified
   release asset** (or `cargo install --locked` at a pinned version, if no asset
   exists); the choice and the pin are recorded in `dev.md`, and the step runs with
   `contents: read` only. Configuration: `about.toml` and one template
   `ci/third-party-licenses.hbs` (plain text output).
2. **Accepted licences come from one place.** The allow-list in `about.toml` is
   **generated from or checked against** `deny.toml`'s `[licenses].allow` by a small
   script in `ci/` and a CI step, so the two cannot drift. A licence that is acceptable
   to one tool and not the other fails CI.
3. **Per target.** The file is generated for each release target (Linux, Windows,
   macOS arm64, macOS x64), because the crate set differs (for example Windows-only
   crates). If `cargo-about` cannot filter by target on the pinned version, the RFC's
   fallback is to generate from `cargo metadata --filter-platform` and feed that to the
   same template; the handoff verifies which applies.
4. **Not only crates.** The same file ends with fixed sections: the bundled **PDFium**
   licence and its third-party licence files, copied in full from the pinned PDFium
   archive; the **libxdo** (xdotool) licence (RFC 045) for the Linux archive; the
   Microsoft **Visual C++ runtime** redistribution notice for the Windows archive and
   MSIX. The licence text is taken from the artifact itself, not retyped.
5. **Placement.** `THIRD-PARTY-LICENSES.txt` at the archive root next to `LICENSE` and
   `NOTICE`; in the MSIX root (and in the staged package listing); in the source
   archive it is generated on demand and **not committed** (a committed copy goes
   stale and is huge). `NOTICE` keeps its short list of components that deserve
   individual mention (PDFium, `option-ext` under the MPL) and says where the full file is.
6. **Gate.** The archive-content gate is the packaged-artifact smoke (RFC 018:
   `ci/smoke-release-artifact.sh` and the `package_artifact_smoke` helper, with their
   self-tests), not `ci/verify-release-assets.sh` (which checks asset *names*). The smoke
   fails if an archive lacks `THIRD-PARTY-LICENSES.txt` or if it is smaller than a floor (a
   sanity check against an empty result), and `ci.yml` runs the generation on every push on
   the Linux runner, so a licence problem is found before a release, not during it.
   (Amended 2026-12-07: the original text named the wrong script.)
7. **Docs.** `installation.md` and the README name the file; the "Licences" section of the
   docs explains Apache-2.0 for the product, the permissive set, and that MPL-2.0
   applies only to `option-ext` (unmodified). No change to the licence policy.

## 4. Non-goals

SBOM formats (SPDX or CycloneDX) — a possible later RFC; licence *display* inside
the app; re-licensing; vendoring source.

## 5. Compatibility and versioning

Minor release (new file in the archive layout, which is documented public API;
additive). No behaviour change.

## 6. Risks

| Risk | Severity | Mitigation |
|---|---:|---|
| A new build tool is a new supply-chain element | Medium | Pinned, checksum-verified, build-time only, read-only token, not in the product; same rules as RFC 036 |
| Two licence allow-lists drift | Medium | One generated from or checked against the other in CI (§ 3.2) |
| A crate has a missing or odd licence file | Low | The generator reports it; the handoff records each exception with a reason, like `deny.toml` ignores |
| Release machinery change | Medium | Dry-run rule of `dev.md` |

## 7. Tests and acceptance

CI: generation succeeds on every push; the drift check passes; a deliberately added
crate with a disallowed licence (done once, on a scratch branch-less copy, not
committed) is rejected by both tools. Release: every archive contains the file; the
Linux one names `libxdo`, the Windows one the VC++ runtime, all name PDFium. The
architect reads the generated file for one target at review and checks it against
`cargo tree` for a sample of crates.
