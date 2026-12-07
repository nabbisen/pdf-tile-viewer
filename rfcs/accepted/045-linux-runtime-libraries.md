---
project: PDF Tile Viewer
document_family: 2.1 RFCs
language: English
date: 2026-12-07
status: Accepted — 2.1.0 (slice S3); not yet implemented
accepted: 2026-12-07 (owner; the owner may amend the text)
baseline: PDF Tile Viewer 2.0.2
priority: v2.1 committed
depends_on: RFC 003, RFC 014, RFC 018, RFC 036
origin: Documented defect in 2.0.1 and 2.0.2: the Linux archive does not start on a distribution whose `libxdo` has another soname (Arch: `libxdo.so.4`)
---

# RFC 045 — Linux Runtime Libraries

## 1. Summary

Make the Linux release archive start on more than the distribution it was built on, by
shipping the one library whose name differs between distributions (`libxdo`) inside
the archive, and say plainly which system libraries remain the user's.

## 2. Motivation (verified)

The Linux archive is built on Ubuntu and its binary records `NEEDED libxdo.so.3`.
Arch Linux ships `libxdo.so.4`; there the program stops with *error while loading
shared libraries*. The README and `installation.md` document this, and the only
remedy offered is to build from source: a poor result for a "download and run" archive.

The dependency chain: `dioxus-desktop` → `muda` (default features) → `libxdo` →
`libxdo-sys`, a dynamic link. In muda's GTK backend, `libxdo` is used only to
**send key sequences for the predefined Edit-menu items** (cut, copy, paste, select all).
`dioxus-desktop` enables muda's default features, and Cargo features only add, so this
project cannot switch the feature off.

## 3. Options (spike result)

| Option | What | Verdict |
|---|---|---|
| a | **Bundle `libxdo.so.3`** (taken from the Ubuntu package the build already installs) in the archive at `lib/` and set the binary's `RUNPATH` to `$ORIGIN/../lib`. | **Chosen.** Smallest change, no source patching, the library is BSD-3-Clause, the binary then finds *its* `libxdo` on any distribution. |
| b | `[patch.crates-io]` muda without the `libxdo` feature. | Rejected: a permanent fork of a transitive dependency, re-checked at every Dioxus update, to avoid shipping one small library. |
| c | Keep documenting. | Rejected: leaves the archive broken on a common distribution. |
| d | Build the archive on an older or different base to match more distributions. | Rejected: does not remove the soname difference, and glibc compatibility is a separate matter (§ 6). |

## 4. Design

1. **Archive layout** (additive, so a minor change): `lib/libxdo.so.3` and
   `lib/LICENSE-xdotool` (the BSD-3-Clause text and copyright line of the packaged
   version) next to `bin/` and `resources/`. `versioning.md` lists the layout as
   public API; its text gains `lib/`.
2. **`RUNPATH`.** The Linux release build passes `-C link-arg=-Wl,-rpath,$ORIGIN/../lib`
   (and `--enable-new-dtags`) for the **release archive only**, not for development
   or test builds. `$ORIGIN` is escaped correctly in the workflow (an actionlint-checked
   `RUSTFLAGS` value).
3. **Provenance.** The copy comes from the package installed on the runner image
   (`libxdo3`), resolved from the binary's own `ldd` output, and its SHA-256 is
   printed in the build log and recorded in the archive's `MANIFEST` text next to the
   package name and version. If the file's `SONAME` is not `libxdo.so.3` the build fails.
4. **Gate.** The packaged-artifact smoke (RFC 018: `ci/smoke-release-artifact.sh` and the
   `package_artifact_smoke` helper, with their self-tests; `ci/verify-release-assets.sh`
   only checks asset names) runs the **extracted archive** with `LD_LIBRARY_PATH` unset and
   asserts that `ldd bin/pdf-tile-viewer` resolves `libxdo.so.3` to the archive's `lib/` and
   that no `NEEDED` entry is "not found" other than the documented system libraries; it fails
   if `lib/libxdo.so.3` is missing from the Linux archive. (Amended 2026-12-07: the original
   text named the wrong script.)
5. **What stays the user's** (documented in `installation.md`, README, FAQ): GTK 3,
   WebKitGTK 4.1, and the X libraries that `libxdo` itself needs (`libX11`, `libXtst`,
   `libXinerama`, `libxkbcommon`). The text lists package names for Debian/Ubuntu,
   Fedora and Arch, and the "libxdo ... build from source" paragraph is removed.
6. **`NOTICE`** gains the xdotool entry (also listed by RFC 046's file).

## 5. Linux packaging files (owner-written)

A `.desktop` file, an AppStream `metainfo.xml` and a 512×512 icon under
`packaging/linux/` are needed by any Linux packaging (including a possible Flathub
submission, whose policy forbids AI-generated or AI-assisted manifests and metadata).
**These files are written by the owner**, not by the architect or the dev team. This
RFC only fixes the paths and the checklist: ID `io.github.nabbisen.PDFTileViewer`,
`Exec=pdf-tile-viewer`, `MimeType=application/pdf`, categories, licence
`Apache-2.0`, screenshot URLs pinned to a tag, release entries. The dev team adds no
content to these files and the review checks that they validate
(`desktop-file-validate`, `appstreamcli validate`) when they arrive. If the owner
decides against Flathub, the files may be left out of 2.1.0.

## 6. Non-goals

Flathub, Snap, AppImage or distribution packages; static linking of GTK or WebKit;
glibc compatibility (the archive still needs a glibc at least as new as the build
runner's; the minimum is stated in the docs); an installer; aarch64 Linux.

## 7. Risks

| Risk | Severity | Mitigation |
|---|---:|---|
| `RUNPATH` ignored or mangled by the build | Medium | The smoke test runs the extracted archive and reads `ldd`; the build fails otherwise |
| The bundled `libxdo` needs libraries a user lacks | Low | They are the ones listed in § 4.5, which GTK desktops almost always have; the message from the loader names the missing file |
| A second copy of a distribution library goes stale | Low | Rebuilt from the runner image at every release; the hash is in `MANIFEST` |
| Release machinery change | Medium | The dry-run rule of `dev.md` applies: a dry run on a throw-away repository before the release, authorized by the owner |

## 8. Tests and acceptance

Build-level: the gate and smoke assertions of § 4.4 (CI, every release build). Real
check on a host with a different `libxdo` soname (the owner's Arch machine): extract
the archive, run `bin/pdf-tile-viewer`; it starts and opens a PDF. Docs and
CHANGELOG updated.
