# Local Development

## Prerequisites

- [rustup](https://rustup.rs/) — installs the pinned toolchain from `rust-toolchain.toml` on first use (see [Toolchain pin](#toolchain-pin))
- Linux system packages (required by the Dioxus Desktop GUI layer):
  ```sh
  sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev pkg-config
  ```
- PDFium (fetched by `ci/fetch-pdfium.sh`):
  ```sh
  bash ci/fetch-pdfium.sh        # downloads chromium/8206 to ci/.pdfium/
  ```

## Running

```sh
PDF_TILE_VIEWER_PDFIUM_DIR="$(pwd)/ci/.pdfium" cargo run
```

## Default build set and the GUI dependency tradeoff

`crates/app` is in the workspace `default-members`, which means plain
`cargo build`, `cargo check`, and `cargo test` (without `-p` or
`--exclude`) all include the app crate.

**Consequence:** these commands require the WebKit/GTK system packages
listed above, because `dioxus-desktop` links against them.

This is intentional — PDF Tile Viewer is a GUI application, and the
default commands should build and run it without extra flags.

**If you want faster library-only iterations** (no GUI deps needed,
works on headless CI machines), exclude the app crate:

```sh
# Unit tests for all library crates — no system GUI deps required
cargo test --workspace --exclude app

# Quick type-check of library crates only
cargo check --workspace --exclude app
```

The PDFium engine smoke tests are separate and still need the env var:

```sh
PDF_TILE_VIEWER_PDFIUM_DIR="$(pwd)/ci/.pdfium" \
    cargo test -p pdf_engine --test smoke --test oracle
```

## Workspace layout

```
crates/
  domain/          Pure domain types (no I/O, no GUI, no PDFium)
  pdf_engine/      PDFium binding + serialized engine worker
                   (tests/fixtures/: hand-built test PDFs + generator)
  packaging/       App-directory policy, PDFium path resolution, BuildInfo
  app_services/    Orchestration: file intake, settings, history, platform
  app/             Dioxus Desktop binary  ← GUI deps live here
docs/
  design/          ADR, feasibility study, RFC roadmap (read-only reference)
  src/             mdbook source (this documentation)
ci/                CI helpers (fetch-pdfium.sh, archive-source.sh, package-linux.sh)
rfcs/              RFC files following the lifecycle policy
```


## Two release pathways

PDF Tile Viewer has two independent release outputs:

| Pathway | Workflow | Trigger | Output | Distribution |
|---------|----------|---------|--------|--------------|
| Executable build | `release.yml` | semver tag (`2.0.0`) | `.tar.gz` / `.zip` per OS | GitHub Release |
| Microsoft Store | `msix-build.yml` (reusable), called by `release.yml` on every run and by `msix-store.yml` (manual start only) | the same tag run as the executable build; or manual (`workflow_dispatch`) | `.msix`; with the owner's switch on, a Store **draft** (not submitted) | Partner Center (Windows) |

### Executable build (Linux, macOS, Windows)

Tag-triggered, fully automated. See the `release.yml` section above. Produces
a self-contained archive per platform with the binary, bundled PDFium,
licenses, and docs, attached to a GitHub Release.

### Microsoft Store (Windows MSIX)

The MSIX is built by the **same tag run** as the executable archives (RFC 052): `release.yml` calls the
reusable workflow `msix-build.yml` (job `msix`) for every tag, stable or pre-release, and for every manual
build-only run, so a package that cannot be built is found *before* the GitHub Release exists, and no package is
built twice. `msix-store.yml` is only the manual start (Actions tab → *Microsoft Store (MSIX)*, with the
optional `qa_package`); it has no automatic trigger any more. The build makes the Windows binary, bundles PDFium,
stages the package layout via `ci/stage-msix.sh`, and runs `makeappx` to produce a `.msix` (artifact
`pdf-tile-viewer-msix`, 14 days).

**The Store draft (RFC 052).** What happens on a tag run, in order:

1. `verify-tag` checks the tag and the version files, and decides **once** whether the Store is involved: only for
   a pushed **stable** tag (`X.Y.Z`) **and** the repository variable **`STORE_PUBLISH`** set to `true` (Settings →
   Secrets and variables → Actions → Variables; the owner sets it, and sets it back to anything else to switch
   the Store off). It writes one plain line (summary and log): `Store draft: on|off for this run: <why>.`
2. `build`, `source` and `msix` run. If the Store is on, `store-check` (environment `microsoft-store`, read-only:
   it signs in, finds the app by its Store ID and refuses when a draft is already pending; it publishes nothing)
   runs too.
3. `release` creates the GitHub Release. It needs `msix` and, when the Store is on, a passing `store-check`:
   a Store problem stops the run **before** anything is published.
4. `publish` (Store on only; environment `microsoft-store`) uploads **this run's** `pdf-tile-viewer-msix`
   into a Store draft with `msstore publish --noCommit` and reads the draft back (status, package listed, the
   draft is the app's pending submission). It does **not** submit: the owner opens Partner Center, writes the
   "What's new" text for each language, and submits.

The environment `microsoft-store` accepts **tags only** (deployment rule `[0-9]*.[0-9]*.[0-9]*`); its secrets
(`AZURE_AD_TENANT_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET`, `SELLER_ID`,
`STORE_PRODUCT_ID`) exist only there. A manual run on `main` that names it is refused by GitHub (proved once, RFC
052 R6). Manual runs never reach the Store: the Store jobs are skipped and the job `store-rehearsal` runs the
Store scripts against a fake CLI on `windows-latest`.

**The Store CLI's telemetry (what the source says, v0.4.5).** The CLI (Microsoft, MIT) sends one usage event per
command to a Microsoft Application Insights resource unless telemetry is off. Read from its source
(`MSStore.CLI/Helpers/TelemetryHelper.cs` line 35-52; `Program.cs` line 267-332): the event name is the command's
name; the properties are the exit code, the CI system it detects (`GITHUB_ACTIONS`), the **seller id from its
settings** (`TelemetryHelper.cs` line 18-33 and 43; it is empty only before `reconfigure` has run), for commands that
take a product id a number (0 or 1: whether the id is a GUID), for `reconfigure` eight True/False flags saying which
options were given (never their values), and for `publish` the kind of project; the client's user
id is a random GUID renewed every 24 hours. No tenant id, client id, secret, app/product id, file name, machine or user
name or error text appears in the CLI's own code for the commands this repository runs (`reconfigure`, `settings`,
`apps get`, `submission get`, `publish`). **Not verified from the source:** the address the events go to (the
connection string is put into the release build by Microsoft's pipeline; the repository holds only a placeholder,
`MSStore.CLI/config.json`), and what the Application Insights library itself adds (for example the sender's IP
address at the receiving end). So the seller id does leave the runner **unless telemetry is off**.

Telemetry is therefore switched off **before the first command**: `store_telemetry_off` in `ci/store-lib.sh` writes
`%LOCALAPPDATA%\Microsoft\MSStore.CLI\telemetrySettings.json` with `{"TelemetryEnabled":false}`, the file the CLI
reads at start-up (`Program.cs` line 49-54; the form: `Services/Telemetry/TelemetryConfigurations.cs`, the default
property names). The rehearsal (`ci/store-telemetry-rehearsal.sh`, manual runs) starts the **real** CLI with that file
and checks that the CLI keeps it (and, as a control, that a file of a wrong form is replaced by the CLI's default). That
no event is *sent* is not observable on the runner; it follows from the source (`Program.cs` line 307-310).
After sign-in the scripts also run the CLI's own `settings --enableTelemetry false`.

**What each failure means** (every message says whether anything was published; none of them ever has):

| Message / job | Meaning | What to do |
|---|---|---|
| `store-check`: "Not set on the environment…: NAME" | a secret of the environment is missing or empty | set it in the environment; rerun the failed job |
| `store-check`: "Signing in to the Store failed" | the Azure AD secret expired or is wrong | renew the secret in Azure/Partner Center; update the environment secret; rerun |
| `store-check`: "does not name the app" / "did not answer" | `STORE_PRODUCT_ID` is wrong, or the account has no access | correct it; rerun |
| `store-check` / `publish`: "A Store draft is still pending" | a draft exists in Partner Center; the CLI would **delete** it | submit or delete it in Partner Center; rerun the failed job |
| `publish`: "Nothing was committed… A half-made draft may exist" | the upload failed | look at Partner Center, delete the half-made draft, rerun `publish` |
| `publish`: "may have been committed although --noCommit was given. Do NOT rerun" | the CLI behaved unlike the version tested (the status is not `PendingCommit`) | look at Partner Center; report to the architect; the CLI pin may need review |
| the whole run fails at `store-check` | the GitHub Release was **not** created | fix the Store side and rerun the failed jobs; no tag change needed |

**Bumping the CLI pin.** The Store CLI (`msstore`, Microsoft, MIT) is installed by `ci/install-msstore.sh` from
the vendor's GitHub release, over https, and the SHA-256 of the archive is checked against
`ci/tool-checksums.txt` (a mismatch deletes the download and unpacks nothing). To move to a newer version: change
`ci/msstore-cli.version`, add the new line to `ci/tool-checksums.txt` (hash from your own download, compared with
the release's `.sha256.txt` and the digest GitHub shows for the asset), then start a build-only run of *Release*
(its `store-rehearsal` job starts the real CLI). Re-read the CLI's help for `publish --noCommit` first: the
whole design relies on it.

The scripts: `ci/store-lib.sh`, `ci/store-check.sh`, `ci/store-publish.sh`, `ci/store_tool.py`,
`ci/install-msstore.sh`, the fake CLI `ci/fake-msstore.sh`, and two self-tests that CI runs:
`ci/store-scripts-self-test.sh` and `ci/check-store-workflows-self-test.sh` (mutations of the workflow structure
checked by `ci/check-store-workflows.py`).

Notes:

- **Version.** The MSIX version is always `<Cargo core X.Y.Z>.0`. The Microsoft
  Store reserves the fourth segment and requires it to be `0`
  ([App package requirements for MSIX](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements)),
  and a pre-release suffix is not permitted, so `2.1.0-rc.1` becomes `2.1.0.0`.
  There is **no revision input**: re-submitting the same code means a new patch
  version. `packaging/windows/AppxManifest.xml` holds the real version;
  `ci/set-version.sh` writes it and `ci/stage-msix.sh` fails the build if it
  differs from Cargo (see [Release procedure](#release-procedure)).
- **Manifest and runtime.** The workflow bundles the Visual C++ runtime DLLs
  app-locally in the MSIX instead of declaring a Store framework package
  dependency: exactly `vcruntime140.dll`, `vcruntime140_1.dll` and `msvcp140.dll`,
  at the package root. The executable imports the first two; `pdfium.dll` imports
  none. The list is the one `ci/third-party/vc-runtime-msix.txt` names, and the
  "Verify staged MSIX" step fails if the package holds any other DLL; change all
  three together. Keep the `Identity Name`, `Publisher`, and Store assets in sync
  with the Partner Center listing.
- **Signing.** The MSIX is built unsigned by default. Partner Center re-signs
  Store submissions with the Store certificate, so unsigned is acceptable for
  Store upload. To produce a sideloadable signed package, add the
  `MSIX_CERT_BASE64` and `MSIX_CERT_PASSWORD` repository secrets; the workflow
  signs with `signtool` when they are present. Only the signing step can read
  them (the earlier steps only learn *whether* the secret exists).
- **Pre-submission checks (RFC 047).** `ci/check-msix-package.sh` (self-test `ci/check-msix-package-self-test.sh`
  in *release tooling*) is the **blocking** static check of the staged package root before packing: manifest
  identity, version `X.Y.Z.0`, the executable, every logo present with its declared pixel size
  (`Square44x44Logo` 44×44, `Square150x150Logo` 150×150, `Wide310x150Logo` 310×150, `StoreLogo` 50×50, as in
  Microsoft's *App icon construction* page), capabilities exactly `runFullTrust`, nothing outside the package
  root, no `*.pdb`, no debug runtime DLL, no stray executable or `.msix`. After packing, the built package is
  unpacked (`makeappx unpack`) and the same script runs on it, **report-only**. A probe step records in the job
  summary whether the runner has the Windows App Certification Kit; if it does, the Kit's package test runs
  and its report is uploaded (`pdf-tile-viewer-msix-kit-report`, 14 days); if not, a notice says the
  Kit check is manual (`release-qa.md`). Nothing is installed from the internet. **The report is gated
  (RFC 054):** `ci/check-kit-report.py` compares it with `ci/kit-baseline.txt` (22 tests PASS, two known:
  *Blocked executables* FAIL, *DPIAwarenessValidation* WARNING) and **blocks only on a regression** (a test that
  passed and does not, a known weak test that got worse, and a baseline test the report lacks **when the Kit is the
  baseline's own**: `ci/kit-baseline.txt` carries `# kit-version:` and the report states its Kit in its own `VERSION`
  attribute; when the two differ (or the report has none) a missing test only warns "the Kit has changed: update the baseline", because
  a newer Kit may have renamed it; a test that is present and worse blocks under any version). A test the baseline
  does not know (a newer Kit) only warns; a better result is a notice asking for the baseline to be updated; a
  Kit that left no report blocks with "the Kit did not produce a report: re-run the job" (a runner problem). The
  Kit's overall result is not used. The baseline changes only in a commit that says why. Self-test:
  `ci/check-kit-report-self-test.sh`.
- **QA package (RFC 047), manual dispatch only.** The `qa_package` input (default off) of *Microsoft Store (MSIX)*
  adds a separate job that signs a **copy** of the unsigned package with a throw-away self-signed certificate
  (Subject = the manifest's Publisher, 7 days, private key non-exportable and never written anywhere; no secret is
  used) and uploads `pdf-tile-viewer-msix-QA` (the QA `.msix` and the public `.cer`, 7 days). The `release` and
  `workflow_run` triggers cannot start it, it is never attached to a GitHub Release, and the package for Partner
  Center is always the unsigned `pdf-tile-viewer-msix`. Install steps and warnings: `release-qa.md` § 10.
- **Submission is not automated (RFC 052).** The tag run may put the package into a Store **draft** (see above),
  but it never commits or submits it: writing the "What's new" text and submitting for certification stay a
  deliberate, human step in Partner Center.


## Code style

- Rust 2024 edition, `rustfmt` enforced (`cargo fmt --check`).
- Files are split at ~300 ELOC; splitting is required above ~500.
- Unit tests live next to the module they test: `src/foo.rs` uses
  `src/foo/tests.rs` with `#[cfg(test)] mod tests;`. Avoid central
  `src/tests.rs` for ordinary module tests.
- Crate-level `tests/` remains valid for integration tests that exercise the
  public crate boundary or real external resources, such as PDFium smoke tests.
- All public items should have doc comments.
- English for all code comments and documentation.

### Signal borrow rule

Never keep a `read()` / `peek()` guard alive across a `set()` / `write()` of the
same signal. This includes **temporaries inside call arguments**: they live until
the end of the enclosing statement, so `change_scale(*scale.peek() + 0.2)` still
holds the borrow when `change_scale` calls `scale.set(..)`. The result is an
`AlreadyBorrowed` panic in an event callback, which aborts the whole application
(this shipped in 2.0.0, RFC 039). Read into a `let` first, and prefer pure
functions in `domain` for the arithmetic (see `ViewerScale::next`):

```rust
let current = *scale.peek();                 // guard dropped at the end of this statement
if let Some(next) = ViewerScale::next(current, change) {
    scale.set(next);
}
```

The reasoning and further Dioxus pitfalls are in
[Lessons for Dioxus Desktop Apps](dioxus-desktop-lessons.md). Before a release,
run the [Release QA Checklist](release-qa.md) on a release build.

## Toolchain pin

`rust-toolchain.toml` pins the compiler (exact stable version, components
`rustfmt` and `clippy`, minimal profile). Local development, CI and release builds
use the same compiler, so `main` cannot turn red because a new stable release
added lints, and a release candidate is reproducible. **No MSRV is declared.**

Bump procedure (monthly check of the upstream stable release, one commit):

1. Change `channel` in `rust-toolchain.toml` to the new version.
2. Run `cargo clippy --workspace --all-targets -- -D warnings`, fix any new lints
   (behavior-preserving), then the full gate (`cargo fmt --check`,
   `cargo check --workspace`, `cargo test --workspace`, PDFium smoke).
3. Commit the pin and the lint fixes together; CI must be green before anything else
   is committed.

## Continuous integration and releases

Four GitHub Actions workflows live in `.github/workflows/`. Every third-party action
is pinned to a **full commit SHA** (with the version in a trailing comment) and
workflows default to `permissions: contents: read`; there are no scheduled update
tasks (see *Dependency advisories and updates*). The Rust toolchain is set up by the local composite action
`.github/actions/setup-rust` (pinned version, cargo cache keyed by `Cargo.lock` and
`rust-toolchain.toml`).

### `ci.yml` — on every push to `main`, every pull request, and as a reusable workflow

| Job | What it checks | Blocking |
|-----|----------------|:--------:|
| `rustfmt` | `cargo fmt --all --check` | yes |
| `clippy` | `cargo clippy --workspace --all-targets -- -D warnings` | yes |
| `check & test (linux)` | `cargo check --workspace`, `cargo test --workspace --exclude app`, `cargo test -p app`, PDFium smoke on the checksum-verified Linux asset | yes |
| `check & test (macos-arm64, windows-x64)` | `cargo check --workspace`, `cargo test --workspace`, PDFium smoke on the verified platform asset | yes (see note) |
| `release tooling` | `shellcheck ci/*.sh`, `ci/verify-version-consistency.sh`, the self-tests of every release guard, the licence allow-lists check, and the generation of the Linux `THIRD-PARTY-LICENSES.txt` with the pinned `cargo-about` (see [Third-party licences file](#third-party-licences-file)) | yes |
| `actionlint` | pinned, checksum-verified `actionlint` over `.github/workflows` (also shellchecks `run:` scripts) | yes |
| `cargo deny` | advisories, licences, bans, sources (`deny.toml`) | yes (the only ignores are the two documented unmaintained build-time proc-macros) |

macOS Intel is covered by the release matrix only. The macOS/Windows jobs are new;
do not make them required branch checks until they have been green for a week.
`workflow_call` with the input `ref` lets *Prepare release* run the same CI on the
commit it creates (pushes made with the built-in token do not start workflows).

This mirrors the local gate in [Running Tests](testing.md).

### `release.yml` — on pushing a semver tag (no `v` prefix)

Pushing a tag is the explicit, human-initiated act that starts a release.
The workflow does **not** run on branch pushes.

The first job, `verify-tag`, blocks everything else unless (`ci/verify-release-tag.sh`
and `ci/verify-version-consistency.sh`):

1. the tag equals `[workspace.package].version` in `Cargo.toml` at the tagged commit,
2. `CHANGELOG.md` has a **dated** heading `## [<version>] - YYYY-MM-DD`,
3. Cargo, the four path-dependency versions and the MSIX manifest agree, and
4. the tagged commit is an ancestor of `origin/main`.

Then it builds the RFC 014 artifact matrix, each with its bundled PDFium:

| Tag triggers | Runner | Artifact |
|--------------|--------|----------|
| `linux-x64` | `ubuntu-24.04` (pinned, see below) | `…-linux-x64.tar.gz` |
| `windows-x64` | `windows-latest` | `…-windows-x64.zip` |
| `macos-arm64` | `macos-latest` | `…-macos-arm64.tar.gz` |
| `macos-x64` | `macos-15-intel` | `…-macos-x64.tar.gz` |

Each build fetches the pinned PDFium for its platform **and verifies its SHA-256**
against `ci/pdfium-checksums.txt` before extracting, compiles the app, runs the
engine smoke tests against that PDFium (the RFC 014 §7 package verification step),
stages the RFC 014 §6 contents (binary, PDFium library, LICENSE, NOTICE, `THIRD-PARTY-LICENSES.txt`,
CHANGELOG, README, `notes.txt` which records the bundled library's SHA-256; the Linux archive also has `lib/`,
below), compresses them
into a flat archive with `bin/` and `resources/` at archive root, then runs the
RFC 018 packaged-artifact smoke gate against the final archive. Each build uploads
exactly its own archive. A source archive (`ci/archive-source.sh`) is built in
parallel **outside the checkout**: it is `git archive` of the tagged commit (the tracked files, nothing
else; the same commit gives the same tar stream). The final `release` job — the only job with `contents: write` — refuses
to publish unless `ci/verify-release-assets.sh` finds exactly the five expected,
correctly versioned files, then creates the GitHub Release. The release notes are
the **CHANGELOG section of that version** (`ci/extract-changelog.sh`, which fails if
the dated section is missing or empty) plus a fixed footer; pre-release tags use the
same mechanism. GitHub's auto-generated notes are not used.

**Linux archive, `lib/` (RFC 045).** The Linux binary is linked by `ci/build-linux-release-binary.sh` (one script,
also used by `ci/package-linux.sh`) with `RUNPATH $ORIGIN/../lib`; only the final link gets the flags, and the script
fails unless `readelf -d` shows exactly that value. `ci/stage-linux-runtime-libs.sh` then resolves `libxdo.so.3`
**from the built binary** (`ldd`), fails unless the file's `SONAME` is exactly `libxdo.so.3`, copies it (a regular
file) to `lib/libxdo.so.3`, copies the owning Debian package's own copyright file to `lib/LICENSE-xdotool`, prints
the package, version and SHA-256 (also written to `notes.txt`), and writes the licence text as an extra section
(`--extra-dir`) of the Linux `THIRD-PARTY-LICENSES.txt`. That file is therefore generated **in the Linux build job**
(not in the central `licences` job), so the section comes from the package that job really used. The smoke runs
`ldd` on the extracted archive with `LD_LIBRARY_PATH` removed and fails unless `libxdo.so.3` resolves inside the
archive's `lib/` and no library is "not found". The Linux leg runs on the **pinned image `ubuntu-24.04`**, not
`ubuntu-latest`: the glibc the archive needs is the build image's, so the documented minimum (glibc 2.39) stays true
until someone changes the pin, which is then a documented decision (and a dry-run subject). The image must be
Debian-family; the bundled library's soname follows it (`libxdo3`), and the build fails, instead of shipping a wrong
file, if that ever changes. The actual minimum glibc symbol version of a built binary is measured from the archive:
`objdump -T bin/pdf-tile-viewer | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1`.

The packaged-artifact smoke can also be run manually after creating an archive:

```sh
bash ci/smoke-release-artifact.sh dist/pdf-tile-viewer-v<version>-linux-x64.tar.gz
```

It extracts the archive, derives the production `resources/` root from
`bin/pdf-tile-viewer`, resolves bundled PDFium in production mode, and binds
PDFium without using `PDF_TILE_VIEWER_PDFIUM_DIR`.

A tag containing `-alpha`, `-beta`, or `-rc` is published as a GitHub
**pre-release**; a clean `X.Y.Z` tag is a full release.

### `prepare-release.yml` — manual (Actions tab), input `version`

Creates the release commit on `main` so that versions and dates cannot be edited by
hand wrongly. It requires a successful CI run on the head of `main`, runs
`ci/set-version.sh`, commits as `github-actions[bot]` ("Prepare release X.Y.Z"),
pushes to `main` without force (it fails if `main` moved) and then runs CI on that
exact commit. **It never creates a tag.** Its job has `contents: write` (push) and
`actions: read` (read-only query of CI runs) and no other scope.

`main` has no branch protection today (checked 2026-10-24). If protection is ever
enabled, `github-actions[bot]` needs an explicit bypass for this push.

### Release procedure

Order of work for a release (owner: tagging and publishing; DEC-001). What a
patch, minor or major version means is defined in the
[Versioning Policy](versioning.md).


1. Write the CHANGELOG section as `## [X.Y.Z] - unreleased` (people write release
   notes) and commit it to `main`; wait for CI.
2. Run **Prepare release** with `X.Y.Z`. Wait for it and its CI job.
   If release machinery changed since the last recorded run, start a **build-only run** of
   *Release* on `main` now (see *Testing release workflows*, below), and the release-candidate QA uses its
   programs.
3. Readiness check (architect) on the printed commit.
4. The owner tags **that commit** (annotated, no `v`) and pushes the tag:
   `git tag -a X.Y.Z <commit> -m "X.Y.Z" && git push origin X.Y.Z`.
5. `release.yml` builds the archives and the `.msix` (and, with `STORE_PUBLISH` on, checks the Store), publishes
   the GitHub Release, then puts the `.msix` into a Store draft that is **not** submitted (RFC 052; see *Microsoft
   Store*, above). Open Partner Center, finish the listing, submit. Verify the published assets
   (the five names above) and read the release notes on the Release page: they are
   the CHANGELOG text plus the footer.
6. If a workflow fails: never re-tag a published name; fix forward on `main` and use
   the next patch version. A run that failed before the GitHub Release existed can
   be re-run from the Actions tab.

The version tooling: `ci/set-version.sh <X.Y.Z[-pre]>` (the only tool that changes
versions: `Cargo.toml`, `Cargo.lock`, the MSIX manifest, and it dates the CHANGELOG
heading), `ci/verify-version-consistency.sh` (CI), `ci/verify-release-tag.sh` and
`ci/verify-release-assets.sh` (release). Each has a self-test (`ci/*-self-test.sh`)
that CI runs.

### PDFium pin and checksums

The PDFium release tag (`PDFIUM_RELEASE_TAG`, currently `chromium/8206`) is pinned
in the workflows and `ci/fetch-pdfium.sh`, and **every download is verified** with
`ci/verify-sha256.sh` against `ci/pdfium-checksums.txt` (format:
`sha256␣␣release_tag␣␣asset_name`); a missing or mismatching entry fails the job
before anything is extracted. Honest limitation: a pin protects against later silent
replacement of an asset, not against a compromise that already existed when the hash
was recorded.

CI shows one line per push to `main` ("PDFium pin `chromium/8206` (date), N days old; latest
`chromium/NNNN` (date)"). A warning appears only when the pin is **older than 56 days** (two
Chrome stable cycles) **and** a newer release exists; it never fails a build, and updating
stays a deliberate, reviewed act (this procedure).

Bump procedure (one commit; tag and hashes change together):

1. Choose the new `chromium/NNNN` release of `bblanchon/pdfium-binaries` that
   matches the `pdfium-render` symbol set, and set `PDFIUM_RELEASE_TAG` in
   `ci.yml`, `release.yml`, `msix-build.yml` and `ci/fetch-pdfium.sh`, and the tag in
   `ci/package-linux.sh`. `bash ci/pdfium-pin.sh check` fails when these five places
   disagree or when `ci/pdfium-checksums.txt` lacks the five assets of the pin.
2. Download each asset (`pdfium-linux-x64`, `pdfium-linux-arm64`, `pdfium-win-x64`,
   `pdfium-mac-arm64`, `pdfium-mac-x64`) **twice, in separate invocations**, and
   confirm the two SHA-256 values are identical; also compare them with GitHub's
   release-asset digest (`gh api repos/bblanchon/pdfium-binaries/releases/tags/chromium/NNNN
   --jq '.assets[] | "\(.name) \(.digest)"'`). If the sources disagree, stop.
3. Add the lines to `ci/pdfium-checksums.txt`; run `bash ci/verify-sha256-self-test.sh`
   and `bash ci/fetch-pdfium.sh`, then the smoke tests.
4. Compare the old and new archives' licence files (`LICENSE`, `licenses/`). A new or changed GPL, LGPL or AGPL notice stops the bump
   until the maintainer or the architect has read it and recorded what it covers. A notice for build scripts that are not compiled into
   the library (for example ICU's `pkg.m4` and `config.guess`, with the Autoconf exception) is not a violation of the licence policy.

### Third-party licences file

Every program archive (Linux, Windows, macOS) and the MSIX package contain `THIRD-PARTY-LICENSES.txt` (RFC 046), generated per release
target from `Cargo.lock` and **not committed**. A source checkout generates it with:

```sh
bash ci/install-cargo-about.sh                       # once: the pinned tool, checksum-verified (Linux x86-64)
bash ci/generate-third-party-licenses.sh linux-x64 /tmp/THIRD-PARTY-LICENSES.txt
# other targets: windows-x64, windows-msix (the Store package), macos-arm64, macos-x64
```

Any platform can generate any target's file (`cargo about --target`); `release.yml` and `msix-store.yml` do it in
one Linux job each (`licences`) and hand the files to the build jobs; the one exception is the Linux archive's file, which the Linux build job generates itself, with the libxdo section (see *Linux archive, `lib/`* above). The file has the Rust crates of that target
(name, version, SPDX expression, the licence text under the acceptable alternative with the copyright notice from
the crate's licence file), then the crates without a readable licence file, then PDFium's `LICENSE` and
`licenses/*` copied in full from the pinned, checksum-verified archive (`ci/verify-sha256.sh`), then for the
Windows outputs the Visual C++ runtime notice (`ci/third-party/`), then any extra sections
(`--extra-dir DIR`, `*.txt` files in name order; used for the Linux archive's `libxdo` licence).

- **The tool.** `cargo-about` (EmbarkStudios; MIT OR Apache-2.0), version in `ci/cargo-about.version`, release
  asset and SHA-256 in `ci/tool-checksums.txt`, installed by `ci/install-cargo-about.sh` (no `cargo install`; it
  runs only in jobs with `contents: read`). It is a build-time aid and not part of the product. Pinned: **0.9.3**
  (published 2026-10-26), asset `cargo-about-0.9.3-x86_64-unknown-linux-musl.tar.gz` from
  `https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/`, SHA-256
  `3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4`: computed from our own download on
  2026-12-07 and identical to the `.sha256` file that Embark publishes next to the asset and to GitHub's
  release-asset digest. No macOS x64 build is published, which is why all targets are generated on Linux. To bump it: read
  the new release's published `.sha256` asset, download the asset yourself and compare, change the version file
  and the checksum line together, run `bash ci/generate-third-party-licenses-self-test.sh`, and look at the diff
  of a generated file.
- **Two allow-lists, one set.** `accepted` in `about.toml` and `[licenses].allow` in `deny.toml` must contain
  the same licences; `ci/check-licence-lists.sh` fails CI on any difference (its self-test shows it does). In
  `about.toml` the **order** also matters: a crate that offers several acceptable licences is listed under the
  first one of `accepted`, so the low-obligation ones come first and `r-efi`'s LGPL alternative can never be chosen.
  A new licence is a decision (licence policy), made in both files in one change.
- **Crates without a readable licence file** are listed with a written reason in
  `ci/third-party-no-licence-file.txt` (like the `ignore` reasons in `deny.toml`); the generation fails for a crate
  that is not recorded, so a new dependency without a licence file is a red CI, not a silent omission.
- **Own crates** are `publish = false` (workspace `Cargo.toml`), which is how `about.toml` (`private`) leaves them
  out.
- **Gate.** `ci/check-third-party-licenses-file.sh` (and the same check in `package_artifact_smoke`, which
  `ci/smoke-release-artifact.sh` runs on every final archive) fails when the file is missing, under the size floor,
  or lacks the fixed sections; `ci/stage-msix.sh` and the "Verify staged MSIX" step check the Store package.

### Dependency advisories and updates

`cargo deny` is a blocking CI job: a new advisory against the committed `Cargo.lock`
turns `main` red (as a new lint would), which is intended. Fix it with a
**lockfile-only** update of the named crates — `cargo update -p <crate>` (never a
bare `cargo update`, which churns the whole lockfile), no `Cargo.toml` change — then
run the full gate and a release-build smoke check (the shipped binary changes with
the lockfile). If the fix needs a manifest change or a major bump, write an RFC/handoff
instead. An advisory may be ignored in `deny.toml` only with a written reason (for
example an unmaintained build-time proc-macro without an upgrade path).

There are **no routine or scheduled update tasks** (owner decision 2026-12-02: no weekly bot
pull requests, no scheduled CI). Dependencies and pinned actions change when something
requires it, and the checks are event-driven:

- every push and pull request runs `cargo deny` (above);
- *Prepare release* runs the same CI on the release commit, and the readiness check of a
  release runs a fresh `cargo deny check` and reads the workflow runs for deprecation
  warnings (an action on an old runtime, for example);
- GitHub's Dependabot **alerts** (a repository setting, off by default) notify the owner when
  an advisory is published against `Cargo.lock`; they open no pull requests and need no
  routine.

To update an action, change its pinned SHA by hand, check the SHA against the upstream tag,
and treat it as a change to a release workflow (a build-only run, below, is
needed when `.github/workflows`, `.github/actions` or `ci/` changed since the last one).
Rules that stay: a lockfile-only update for a security fix; a manifest change or a major
version needs an RFC/handoff; `pdfium-render` is bumped only together with the PDFium pin
and checksums (DEC-012, above); `dirs >= 7` and `base64 >= 0.23` are API-changing and wait for
a reviewed change.

### Testing release workflows: the build-only run

Workflows cannot be fully tested locally, and they are tested **in this repository**, not in a copy (a copy has other
settings and secrets, so it proves less). `release.yml` has a manual start (*Actions → Release → Run workflow*,
or `gh workflow run release.yml --ref main`) that runs everything up to the publication on that ref: the version files
are checked, the licences, the four platform builds and the source archive are made, and the asset gate runs (job
*check assets (build-only run)*, which also prints the release notes the commit would get). It creates **no tag and no
release**; the `release` job runs only for a pushed tag. The results are workflow artifacts (7 days). A build-only run
builds the MSIX through the same reusable workflow (artifact `pdf-tile-viewer-msix`) and rehearses the Store scripts
(job *Store scripts rehearsal*, fake CLI plus the real pinned CLI starting); the Store jobs and the environment
`microsoft-store` are **not** reached (the decision step says `off … a manual run`). The QA copy is still started
by hand from *Microsoft Store (MSIX)* with `qa_package`.

The tag check (`verify-tag`) and the publishing job cannot run without a tag; they and *Prepare release* were last
tested in the 2.0.2 dry run on a throw-away repository (head `852b07f`, 2026-10-27/29) and are re-tested only when
they change.

**When to run it.** Whenever `.github/workflows`, `.github/actions`, `ci/` or `packaging/` changed since the last
recorded run (commit and date go into the release's readiness report), on the commit *Prepare release* made, before
the tag: then the QA uses the programs of the commit that will be tagged. Otherwise the tag run on the release commit
is the per-release pass.
