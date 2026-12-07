# Handoff — 2.1.0 Slice S3a: Third-Party Licences File (RFC 046)

Governing RFC: [`../../accepted/046-third-party-licences-file.md`](../../accepted/046-third-party-licences-file.md) (accepted 2026-12-07; § 3.6 amended: the archive-content gate is the packaged-artifact smoke, not `verify-release-assets.sh`). Supply-chain rules: RFC 036 (pinned actions by SHA, checksum-verified downloads, least-privilege tokens). Licence policy: `deny.toml` (Apache-2.0 product; MPL-2.0 accepted; GPL/LGPL/AGPL never). This handoff executes the RFC; it must not redefine it. If something the RFC assumed is false (for example the tool cannot do what § 3 says), stop and write the question into the review request.

Working model: directly on `main`, one actor; push with a plain `git push origin main` (separate from `git commit`), wait for CI, hand over with the commit hash. No tags, no releases (DEC-001). Version stays `2.0.2`; CHANGELOG `[Unreleased]`. **This slice changes release machinery** (`.github/workflows/release.yml`, `ci.yml`, `ci/`): the RFC-036 dry-run rule applies, but **one dry run for the whole S3 train** (046, 045, 047) will be asked of the owner after S3c; do not create a throw-away repository yourself and do not dispatch any release workflow. Everything you can prove locally and in `ci.yml` you must prove now. No GUI work in this slice (the GUI rules do not apply; the Test Optimization Rules do: cheapest level, evidence plan first).

## Evidence plan (first section of the review request)

| Question | Level | Capture |
|---|---|---|
| Does the generator produce a licence file for each target's crate set, with licence text and copyright lines, from `Cargo.lock`? | 1 — run locally for the Linux target; for the other three targets run it with `--target` (or the RFC § 3.3 fallback) and compare the crate sets with `cargo tree --target … --prefix none`, which does not need those platforms | the four generated files' crate lists (names only) in the review request, not the files |
| Do the two allow-lists agree, and does the check fail when they do not? | 1 — the script and its self-test (`ci/*-self-test.sh` style, already in CI as "release tooling") | none |
| Does the archive-content gate fail without the file, and pass with it? | 1 — `smoke-release-artifact` self-test with a fixture archive (the existing `smoke-release-artifact-self-test.sh` pattern) | none |
| Does `ci.yml` generate the file on every push? | CI itself | the green run id |
| What goes into each real archive and the MSIX? | **not provable here**: the real archives are built only by `release.yml` (dry run, later) | stated as not proven |

## Change scope (RFC 046 § 3)

1. **The tool and its pin.** Decide between `cargo-about` and the RFC's fallback (a `cargo metadata --filter-platform` script feeding the same template). Research the current `cargo-about` release yourself (the README and docs of the project, the release page): its licence, whether it supports `--target`/per-target filtering, how it takes configuration, how to obtain it with a **checksum verified against the project's published checksums or computed and recorded by you** (state which; a checksum you computed from a download is a *record*, not a verification: say so). Record the choice, the exact version, the URL and the SHA-256 in `docs/src/contributors/dev.md` and in one place the workflows read (`ci/tool-checksums.txt` or the existing `ci/pdfium-checksums.txt` pattern; follow `ci/verify-sha256.sh`). Prefer a downloaded release asset over `cargo install`; if only `cargo install --locked` is possible, pin the version and say why. The tool runs with `contents: read` only and is **not** part of the product.
2. **Configuration and template.** `about.toml` and one template (`ci/third-party-licenses.hbs` or the tool's format; plain text output). The output lists, for every shipped crate: name, version, SPDX expression, the licence text(s) under the **acceptable alternative** the policy chooses (a dual-licensed crate such as `r-efi` is listed under MIT/Apache, never LGPL), and the copyright notice found in the crate's licence file. Crates with **no licence file**: the generator must report them; record each one with a reason (like the `deny.toml` ignores), do not hide it.
3. **One allow-list.** A script `ci/check-licence-lists.sh` (+ self-test) compares `about.toml`'s accepted licences with `deny.toml`'s `[licenses].allow` and fails on any difference; `ci.yml` runs it (job "release tooling" is the natural place; its name is a required check, keep it).
4. **Per target.** One generated file per release target (the four archives of `release.yml`'s matrix: linux-x64, macos-arm64, macos-x64, windows-x64) plus the MSIX stage. If the tool cannot filter by target, use the fallback and say so in the review request.
5. **Fixed sections** appended after the crates (RFC § 3.4): PDFium (take the licence files from the **pinned archive** that `ci/fetch-pdfium.sh` already downloads and verifies; copy them in full, do not retype); for Linux, a placeholder section that **S3b (RFC 045)** fills with xdotool/libxdo (leave an explicit, tested hook: the generator takes an optional extra-sections directory); for Windows and the MSIX, the Microsoft Visual C++ runtime redistribution notice (find the correct text from Microsoft's published redistribution terms; quote the source URL in the file; if you cannot establish the exact required wording, say so in the review request instead of inventing it).
6. **Wiring.** `release.yml`: generate per target before staging and copy `THIRD-PARTY-LICENSES.txt` to the archive root next to `LICENSE` and `NOTICE`; `msix-store.yml` / `ci/stage-msix.sh`: add it to the package root (keep the existing manifest/runtime checks; extend the "verify staged MSIX" step to require the file). `ci/archive-source.sh`: no committed copy; the source archive says in `NOTICE` how to generate it.
7. **Gate.** `ci/smoke-release-artifact.sh` and the `package_artifact_smoke` helper (self-tests included): fail if `THIRD-PARTY-LICENSES.txt` is missing or smaller than a floor you justify; extend `smoke-release-artifact-self-test.sh` with both cases. `ci.yml` generates the Linux file on every push (a failure there is a red CI).
8. **`NOTICE` and docs.** `NOTICE` keeps its short list and says where the full file is; `docs/src/contributors/dev.md` (how to generate locally, the pinned tool, the two allow-lists rule); `docs/src/new-users/installation.md` and `README.md` (one sentence naming the file); the "Licences" docs page if one exists. `CHANGELOG.md` `[Unreleased]` **Added**: "Every archive and the Store package include `THIRD-PARTY-LICENSES.txt` …".
9. Gate green: `cargo fmt --check`, `cargo check --workspace` (0 warnings), clippy as CI runs it, `cargo test --workspace`, `actionlint` clean on every changed workflow (it runs in CI; also run it locally if installed), `ci/verify-version-consistency.sh`, `mdbook build`, all `ci/*-self-test.sh`.

## Non-change scope

SBOM formats; licence display inside the app; the archive layout other than the new file (RFC 045 adds `lib/`); `deny.toml`'s allow-list and ignores (read-only here; if the two lists differ, report it, do not "fix" `deny.toml` without the architect); the product code; any dependency of the product.

## Prohibited shortcuts

A committed copy of the generated file; the licence text retyped from memory; an unpinned or unchecked tool download; `curl | sh`; a floating action tag; `permissions: write-all` or any new secret; weakening or deleting an existing check to make room; hiding a crate with no licence file; dispatching `release.yml` or creating a repository; claiming the real archives contain the file before the dry run proves it.

## Acceptance criteria

RFC 046 § 7 as far as it is provable without a release: generation succeeds in CI on every push; the drift check passes and its self-test shows it fails on a difference; the smoke fails without the file and passes with it; the four target crate sets are listed; the exceptions are recorded; docs and CHANGELOG match; gate green on the pushed head with CI green. The architect reads the generated Linux file against `cargo tree` for a sample of crates.

## Review request

`.git-exclude/review-request/2.1.0-s3a-third-party-licences/README.md` (single entry point): the evidence plan with answers; the tool decision with the pin and how the checksum was obtained; the list of crates without a licence file and the reason for each; the VC++ runtime wording and its source; what is **not** proven until the dry run; deviations; questions.
