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
