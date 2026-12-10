# RFC 048 — Flatpak: PDFium built from source

**Status: ACCEPTED by the owner on 2026-12-10. Not part of 2.1.0; the target release is decided with the rest of the Flathub work.**

## 1. Problem

Flathub builds everything from source, without network access, and does not accept precompiled files. Every other package of this project uses the pinned, checksum-verified prebuilt PDFium (`ci/fetch-pdfium.sh`, `chromium/7920`, the variant without V8 and XFA). Its exception for prebuilt binaries is for "well-known vendors on a case-by-case basis" and not ours to count on.

## 2. Decision

- **The Flatpak builds PDFium from source; every other package keeps the prebuilt one.** Building from source is established practice on Flathub: `flathub/com.yacreader.YACReader` does it with `gn` built from source, the runtime's GCC and the runtime's libraries, the recipe of Arch's `libpdfium-nojs`. On Windows and macOS a source build would need Chromium's toolchain and gains nothing.
- **Same PDFium, same features.** The Flatpak uses the branch pinned in `ci/fetch-pdfium.sh` (they move together), with V8 and XFA off, as the prebuilt variant. `pdfium-render` 0.9.1 binds the API of 7763 and later.
- **No application change.** The engine looks for `<exe dir>/../resources/pdfium/linux-x86_64/libpdfium.so` when the program is in a `bin/` directory (`engine_boot::resource_root_for_exe`, RFC 003 § 7). In a Flatpak that is `/app/resources/pdfium/linux-x86_64/libpdfium.so`.
- **What the build takes:** from PDFium's `DEPS` file of the branch, Chromium's `build/`, abseil, simdutf, fast_float (and dragonbox and highway on newer branches) and `gn`; from the runtime, freetype, HarfBuzz, ICU, lcms2, libjpeg, libpng, OpenJPEG and zlib.

## 3. Who writes what (Flathub's generative-AI policy)

The Flathub manifest is written by the owner alone; nothing in this repository is a source for it. A human-written model is YACReader's published manifest. The upstream side (this repository) provides only what is not the manifest: the verification below, later a CI job that builds the owner's manifest with Flathub's builder, and the licence notices. The owner discloses AI-generated upstream material at submission.

## 4. Verification

- **E1, before any manifest (handoff `rfcs/handoffs/048-flatpak-pdfium-from-source/`):** build the pinned branch from source with the Freedesktop SDK's compiler and libraries; the engine's smoke and oracle tests must pass against it. Rendering differences to the prebuilt library are recorded, not gated: no measured basis exists for a threshold, and the engine tests contain no pixel comparison.
- **After the manifest exists:** CI builds it with Flathub's builder and `flatpak-builder-lint`, and runs the engine tests against the library it built.

## 5. Open, decided later

Licence notices of the Flatpak (PDFium's `third_party` licences come from the source tree, E1 lists them); desktop file, metainfo, icon and application ID; the target release. A release-QA line: when the PDFium pin moves, the Flatpak's branch and `DEPS` revisions move with it.
