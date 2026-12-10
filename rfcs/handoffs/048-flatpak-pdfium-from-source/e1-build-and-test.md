# RFC 048 — E1: does the pinned PDFium build from source in the Flatpak SDK, and does the engine work on it?

No window, no product change, no commit of product files. Not part of 2.1.0. Work outside the project in a scratch directory; the only files in the project are the report and its raw outputs.

**Do not write a Flatpak or Flathub manifest, or anything shaped like one** (RFC 048 § 3: the manifest is the owner's alone). Plain shell commands are the method.

## Questions

1. Does PDFium of the branch pinned in `ci/fetch-pdfium.sh` (`chromium/7920`) build inside `org.freedesktop.Sdk//26.08` (installed here) with the SDK's GCC, `gn` built from source, V8 and XFA off, and the runtime's freetype, HarfBuzz, ICU, lcms2, libjpeg, libpng, OpenJPEG and zlib? If a library is missing from the runtime, or a flag of the YACReader recipe fails on this branch, say which and stop there: that is the answer.
2. Do the engine tests pass against it: `PDF_TILE_VIEWER_PDFIUM_DIR=<dir> cargo test -p pdf_engine --test smoke --test oracle`, run inside the same SDK (`org.freedesktop.Sdk.Extension.rust-stable//26.08`, installed)? The library must be loaded from that directory, not from `ci/.pdfium`: show it.
3. Records, no gate: build time and `libpdfium.so` size; for each fixture in `crates/pdf_engine/tests/fixtures/` that opens, page 1 rendered at 1000 px width with this library and with the prebuilt one: identical or not, and if not, the share of differing pixels and the largest channel difference; the list of `third_party/` directories compiled into the library and the licence file of each.

## Method

- Sources at the revisions in the branch's `DEPS` (`build_revision`, `abseil_revision`, `simdutf_revision`, `fast_float_revision`, and `dragonbox`/`highway` if the branch has them; `gn_version`). Fetch them on the host into the scratch directory; build inside the SDK with that directory shared (`flatpak run --filesystem=<scratch> --command=bash org.freedesktop.Sdk//26.08`). Reference recipes (read, do not copy into the project): `flathub/com.yacreader.YACReader`, AUR `libpdfium-nojs`.
- Network inside the SDK is allowed for this experiment (cargo crates); it is not the Flathub build.
- Run the PDF render comparison with a small throw-away program or script in the scratch directory; it is not committed.
- One build. If it fails, the first failure is the answer; do not try flags until it passes.

## Report

`.git-exclude/review-request/048-e1/README.md`: answers 1–3 in that order, the exact `gn` arguments used, revisions, tool versions (GCC, gn, the SDK), raw logs next to it. If a command is refused by the permission check, stop and say which.

## Second build (E1b), after the first stopped in `gn`

The first build stopped while compiling `gn` with GCC (`-Werror=comment` in `src/gn/header_checker.h`). The handoff was
wrong to say "the SDK's GCC" for everything: the reference recipe builds `gn`, a build tool, with Clang from
`org.freedesktop.Sdk.Extension.llvm22`, and only PDFium with GCC (`is_clang=false`). The compiler of `gn` does not reach
`libpdfium.so`.

- The owner installs `org.freedesktop.Sdk.Extension.llvm22//26.08` in the user installation. The dev team and the architect
  do not install, update or remove anything. Before the build, check that it is there
  (`flatpak --user info org.freedesktop.Sdk.Extension.llvm22//26.08`). If it is missing, stop and report it.
- Build `gn` at the same `DEPS` revision with that Clang: inside the SDK, `PATH=/usr/lib/sdk/llvm22/bin:$PATH` and
  `LD_LIBRARY_PATH=/usr/lib/sdk/llvm22/lib`, `python3 build/gen.py` without `CC`/`CXX` overrides and without
  `--allow-warnings`. Show `clang++ --version` in the log.
- PDFium with the SDK's GCC and the same `gn-args.txt`, sources and preparation steps as the first build.
- One command per line in the script, with `set -euo pipefail`, so the first failing command stops it.
- Reuse the fetched sources in the scratch directory if they are still there; otherwise fetch them again at the same revisions.
- Same questions, method, one-build rule and report file (replace the README; keep the first build's log as `build-1.log`).
- Question 2: run the tests with `LD_DEBUG=files` (or an equivalent) and quote the line that loads `libpdfium.so` from the
  built directory; give the number of tests run and confirm there is no `SKIP:` line.
- Before `gen.py`: `unset CC CXX LD` (gen.py's Linux default is `clang++` only when `CXX` is unset), and log the `cxx =`
  line of `gn/out/build.ninja`. Save `PATH` and `LD_LIBRARY_PATH` (set or unset) at the start of the script and restore
  the saved values before PDFium; do not write the SDK's defaults by hand.
- On the built library: list its `NEEDED` entries and `RUNPATH`. Name every one that is neither in the runtime nor in
  `out/Release`.

## Third build (E1c), after the second stopped on `ar`

The second build built `gn` with Clang and ran `gn gen`. Then ninja stopped: `'ar', needed by 'obj/third_party/abseil-cpp/libabsl.a',
missing`. At this `build/` revision (and on `build` main), `gcc_toolchain.gni` lists the archiver as an input. The x64 GCC
toolchain names it `ar`, a bare name, which ninja looks for as a file in the output directory. Upstream's route for building
with a distribution's own compiler is the unbundle toolchain (`build/toolchain/linux/unbundle/`), which takes the tools from the
environment.

- The scratch directory of builds 1–2 is gone. Fetch the sources again at the revisions in `fetch.log`, and check each revision.
  Build `gn` exactly as in build 2: Clang from the llvm22 extension, checked present, not installed.
- PDFium: the same preparation steps and `gn-args.txt`, plus two arguments:
  `custom_toolchain="//build/toolchain/linux/unbundle:default" host_toolchain="//build/toolchain/linux/unbundle:default"`.
- After the saved environment is restored, export `CC=gcc`, `CXX=g++`, `AR="$(command -v ar)"` and `NM="$(command -v nm)"`, and print them.
  `AR` and `NM` must be absolute paths: fail if either is not. Leave `CFLAGS`, `CPPFLAGS`, `CXXFLAGS` and `LDFLAGS` as the SDK has them, and print them.
- In the log, show the archiver line from the generated toolchain file:
  `grep -rn -m1 'alink' pdfium/out/Release/toolchain.ninja` and its `rspfile`/`command` lines.
- The rest as in build 2: one build, the first failure is the answer, then the same questions 2 and 3, and the same report file.
  Keep build 2's report as `README-build-2.md`.

## Fourth build (E1d), after the third stopped in `gn gen`

The unbundle file also defines a `host` toolchain from `BUILD_CC`, `BUILD_CXX`, `BUILD_AR` and `BUILD_NM`. gn evaluates it even
though both arguments name `:default`, and an empty `BUILD_AR` stops `gn gen`.

- Reuse the scratch tree as it is: preparation applied, `gn` built. Show that `./gn/out/gn --version` still prints
  `2407 (3357c4f51b1a)`. Do not apply the preparation steps a second time. If the tree is gone, fetch it again and prepare it as in E1c.
- Remove `pdfium/out/Release` before `gn gen`.
- Same as E1c, plus: export `BUILD_CC="$CC"`, `BUILD_CXX="$CXX"`, `BUILD_AR="$AR"` and `BUILD_NM="$NM"` and print them. Leave
  `BUILD_CFLAGS`, `BUILD_CPPFLAGS`, `BUILD_CXXFLAGS` and `BUILD_LDFLAGS` unset, and print them.
- Same `gn-args-3.txt`, one build, the first failure is the answer, then questions 2 and 3. Keep build 3's report as
  `README-build-3.md`.
