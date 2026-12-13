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

## 4.1 E1 result (2026-12-11)

PDFium `chromium/7920` builds from source in `org.freedesktop.Sdk//26.08`, and the engine's smoke and oracle tests (23) pass against it. `LD_DEBUG` shows the built library was the one loaded. Every `NEEDED` entry resolves in `org.freedesktop.Platform//26.08`. The library is 6.3 MB, against 7.6 MB for the prebuilt one. It took the fourth build, so 7920 needs these differences from YACReader's recipe (facts for the owner's manifest, not manifest text):

- `gn` is built with Clang from `org.freedesktop.Sdk.Extension.llvm22`. With GCC, `gn`'s own `-Werror` stops on `-Wcomment`. PDFium itself stays on GCC (`is_clang=false`).
- PDFium is built with Chromium's toolchain for distributions, `custom_toolchain` and `host_toolchain` = `//build/toolchain/linux/unbundle:default`. The reason: from this `build/` revision on (and on `build` main), the GCC toolchain lists the archiver as an input file, and the default x64 GCC toolchain names it by bare name (`ar`).
- That toolchain takes its tools from the environment: `CC`/`CXX` = `gcc`/`g++` and `AR`/`NM` as absolute paths. It also takes the same four as `BUILD_CC`, `BUILD_CXX`, `BUILD_AR` and `BUILD_NM`, because gn evaluates the file's `host` toolchain too, and an empty `BUILD_AR` stops `gn gen`.

Rendering, recorded and not gated (§ 4): page 1 at 1000 px differs from the prebuilt in every fixture. Between 0.18 % and 0.56 % of pixels differ, and the largest channel difference is 27 to 86 of 255. Where these pixels are and why they differ has not been looked at.

Code compiled into the library from PDFium's `third_party/`: abseil (Apache-2.0), agg23, fast_float headers (MIT), and single headers of freetype (FTL), lcms and OpenJPEG. agg23's licence is in its `copying` file. The bundled `lcms2.h` is the runtime's version (2.19). The two defines it adds, `CMS_DONT_USE_FAST_FLOOR` and `CMS_NO_REGISTER_KEYWORD`, change no type and no function signature.

## 4.2 E2: the same recipe on `chromium/8206` (2026-12-12/13), stopped by the owner

Four build attempts, none reached ninja. Each stop was a need of the new branch that the 7920 recipe did not have (reports
`.git-exclude/review-request/048-e2/README-build-1.md` to `-3.md`):

1. `gn` (`gn_version` 2612) fetches a hermetic Clang through CIPD unless `CXX` is set: set `CXX=clang++` for the `gn` step instead of unsetting it.
2. The branch's `.gn` names `//third_party/cpython3/host/bin/python3` (a CIPD package) as `script_executable` (7920: `python3`): pass `gn gen
   --script-executable=/usr/bin/python3`. Worked.
3. New source trees: `dragonbox`, `highway` (PDFium's own copies) and `libjpeg_turbo` (headers only, compiled against while linking the
   runtime's libjpeg). A comparison of both branches' `DEPS` and the `//third_party/` references of the three relevant `BUILD.gn` files
   found no other new source-tree reference; the build itself was not proven past `gn gen`.
4. Rust 1.98 (SDK extension): `domain`, `app_services`, `pdf_engine`, `packaging` check and build their tests, with no error about the compiler
   version. `app` was not checked: the Freedesktop SDK has no WebKitGTK (JavaScriptCore); that belongs to the runtime the manifest chooses.

**Not answered:** the engine tests on the source build, the rendering difference to the prebuilt (E1: 0.18 to 0.56 % of pixels), and
whether the header/library mismatch for JPEG matters. **Consequence:** a Flatpak recipe is reviewed at each engine bump, not only edited.
The fourth attempt was paused at the owner's declining of a command and stopped by the owner's decision; repeat when a manifest exists.

## 5. Open, decided later

Licence notices of the Flatpak (PDFium's `third_party` licences come from the source tree, E1 lists them); desktop file, metainfo, icon and application ID; the target release. A release-QA line: when the PDFium pin moves, the Flatpak's branch and `DEPS` revisions move with it.

Added by E1:
- **The Rust compiler of the Flatpak build.** `org.freedesktop.Sdk.Extension.rust-stable//26.08` has Rust 1.98.0; `rust-toolchain.toml` pins 1.99.1. The engine crate builds and passes with 1.98.0. The whole workspace has not been tried.
- **Where the rendering differs**, before the first Flatpak release: whether it is only glyph edges (runtime FreeType 26.7.20 against the prebuilt's own), or something a user would see.

## Note, 2026-12-12: the pin moves

2.1.1 moves the pin from `chromium/7920` to `chromium/8206` for security fixes. The E1 result and the recipe changes in § 4.1 were
verified on 7920 only. Before any Flatpak submission the recipe must be rebuilt and tested on the pinned branch of that time.
