# RFC 048 — E2: the same source build on PDFium 8206, the whole workspace on Rust 1.98, and where the render difference is

Owner-approved 2026-12-12 as the first Flathub step. No window, no product change, no commit, no push. Governing: RFC 048 (§ 4.1 is the
recipe that worked on 7920; its "Note, 2026-12-12" is why this exists).

**Do not write a Flatpak or Flathub manifest, or anything shaped like one** (RFC 048 § 3: the manifest is the owner's alone). Plain shell
commands are the method, as in E1.

## Rules

- No installs: check presence only (`org.freedesktop.Sdk//26.08`, `org.freedesktop.Sdk.Extension.llvm22//26.08`,
  `org.freedesktop.Sdk.Extension.rust-stable//26.08`; `flatpak --user info …`). If one is missing, stop and report which.
- Files stay inside the project. The only work folder is `.git-exclude/tmp/pdfium-e2/` (all sources, builds, logs and throw-away
  programs), removed at the end; the report and its raw outputs go to `.git-exclude/review-request/048-e2/`. `.git-exclude/tmp/` must be back
  to its entries from before when you finish (record them first).
- One build. The first failure is the answer: no flag trying. If a command is refused by the permission check, stop and report it.
- Reuse the recipe that passed, **verbatim**: scripts and arguments in `.git-exclude/review-request/048-e1/` (`build4.sh`, `gn-args-3.txt`,
  `README.md`). Change only what the new branch forces, and list every such change with the reason.

## Questions

**1. Does `chromium/8206` build from source as `7920` did?**
Take the branch from `ci/fetch-pdfium.sh` (now `chromium/8206`) and the revisions in **its** `DEPS` (`build_revision`, `abseil_revision`,
`simdutf_revision`, `fast_float_revision`, `dragonbox`/`highway` if present, `gn_version`). Show the new revisions next to the old ones. Same
arguments (V8 and XFA off, `is_clang=false`, the unbundle toolchain with `CC`/`CXX`/`AR`/`NM`/`BUILD_*`). Note any new third-party
directory the branch needs that the runtime does not provide. If `gn` at the new revision no longer builds with the llvm22 Clang, that is
the answer.

**2. Do the engine tests pass against it?**
`PDF_TILE_VIEWER_PDFIUM_DIR=<built dir> cargo test -p pdf_engine --test smoke --test oracle`, inside the SDK with the rust-stable extension,
as in E1. Quote the `LD_DEBUG=files` line that loads `libpdfium.so` from the built directory, the number of tests, and that no `SKIP:` line
appears. List `NEEDED` and `RUNPATH`; name every entry that is neither in the runtime nor in `out/Release`.

**3. The whole workspace on Rust 1.98.** (`rust-toolchain.toml` pins 1.99.1; the SDK's extension has 1.98.0; ignore the pin for this run
by using the SDK's `cargo` directly.)
Run `cargo check --workspace --locked` and `cargo test --workspace --locked --no-run` in the SDK with the extension. The `app` crate
needs WebKitGTK and GTK development files, which the Freedesktop SDK may not have. If it stops for that reason, **that is the answer
for `app`**: report the missing library and then run the same two commands for `-p domain -p app_services -p pdf_engine -p packaging`
separately. Do not install or vendor anything. Say which crates compile and test on 1.98, and quote any error that is about the
compiler version (an unstable feature, a `rust-version`, a changed lint) rather than a missing library.

**4. Where does the render difference come from?** (E1: page 1 at 1000 px differed from the prebuilt in every fixture, 0.18 to 0.56 % of pixels,
largest channel difference 27 to 86 of 255; never looked at.)
Compare **the same branch**: the 8206 source build against the 8206 prebuilt (`ci/.pdfium`, `bash ci/fetch-pdfium.sh`; 2.1.1 showed 7920 and
8206 prebuilt render identically, so that is the baseline). Use the page-by-page program of `.git-exclude/review-request/release-2.1.1-pdfium/`
(`step3-compare-program.rs`, reused; not committed) on the 13 fixtures of `crates/pdf_engine/tests/fixtures/`. Then, for the three
fixtures with the largest differences:
- write a difference image (differing pixels marked, the rest dimmed) and **look at it**: say in words where the differing pixels are;
- compute the share of differing pixels that lie within 1 pixel of an edge of the prebuilt rendering (a text or line edge), and within
  2 pixels. A difference that is almost entirely edge pixels is a rasteriser or FreeType difference; one that is not needs a named cause;
- say whether the extracted text, the positions and the page sizes are identical (they were not part of the E1 comparison).
Verdict in one of three words, with the evidence: **edges only** (anti-aliasing), **content** (something missing, moved or wrong), or
**unclear**. **Stop and report at once** for "content".

## Report

`.git-exclude/review-request/048-e2/README.md`: answers 1–4 in order; revisions old and new; every change from the E1 recipe and its
reason; tool versions (GCC, gn, Clang, Rust, SDK); raw logs next to it; the difference images for question 4 (three, small). Do not
paste a manifest-like block.

## After review (architect)

Findings go into RFC 048 § 4.1 and § 5. The next Flathub steps (licence notices, CI builder run, screen reader in the sandbox) wait for
the owner's manifest. Nothing is released from this handoff.

## Second build (E2b), after the first stopped in `gn`

The stop was right and the cause is read from the file (`.git-exclude/review-request/048-e2/gn-cipd-facts.txt`): `gn` at `98f6dd2b` fetches a
hermetic Clang through CIPD unless `CXX` is set, and CIPD is not in the SDK. E1's recipe said `unset CC CXX LD` for the `gn` step; that
was right for the old `gn` and is now what breaks. One change is forced, nothing else.

- Reuse the fetched sources in `.git-exclude/tmp/pdfium-e2/` if they are still there, otherwise fetch them again at the revisions in
  `fetch.log` and check each. Same work folder rule, same cleanup at the end. Same presence checks.
- **`gn` step:** `unset CC LD AR NM`, then `export CXX=clang++` (the llvm22 `bin` is on `PATH` there; print `command -v clang++` and
  `clang++ --version`). Run `python3 build/gen.py`. Print the `cxx =`, `ld =` and `ar =` lines of `gn/out/build.ninja`. Do not set
  anything else for this step. If `gen.py` now stops somewhere else, that is the answer.
- **PDFium step:** exactly as `build-e2.sh` has it (saved environment restored, `CC=gcc`, `CXX=g++`, `AR`/`NM` absolute, the four
  `BUILD_*`, `gn-args-3.txt` unchanged). Before it, place the two new sources the 8206 `DEPS` names, at their revisions, where
  `DEPS` puts them (`third_party/dragonbox/src`, `third_party/highway/src`; read the paths from `DEPS`). Use PDFium's own copy of both,
  as its `BUILD.gn` files do; do not try the SDK's highway headers instead. If either fails to build, that is the answer.
- Nothing else changes: no flags, no extra arguments, no workaround for any other failure. One build; the first failure is the answer.
- If it builds: questions 2 and 4 of this handoff as written (the 8206 prebuilt is the comparison). Question 3 is answered; do not
  repeat it.
- Report: replace `.git-exclude/review-request/048-e2/README.md`; keep this report as `README-build-1.md`. The same list of changes from the
  E1 recipe (now: `CXX` for `gn`, the two sources).

## Third build (E2c), after the second stopped in `gn gen`

Checked by the architect against PDFium's own repository: `.gn` has `script_executable = "python3"` at `chromium/7920` and
`"//third_party/cpython3/host/bin/python3"` at `chromium/8206`, a CIPD package (`DEPS`, `non_git_source`) that a plain `git clone` does
not fetch. Same kind of obstacle as `gn` itself: a helper tool that the branch now takes from CIPD, which the SDK does not have.

- Reuse the tree and the built `gn` if still present (show `gn --version` is `2612 (98f6dd2be85d)`); otherwise redo the E2b `gn` step.
  Remove `pdfium/out/Release` before `gn gen`.
- **The one change:** `gn gen` with the switch `--script-executable=/usr/bin/python3` (gn's documented override of the `.gn` value,
  `src/gn/setup.cc`). Print `/usr/bin/python3 --version` first. Everything else as in E2b.
- **Rule for what comes next, to avoid another round trip for the same kind of thing:** if the build now stops because **another tool or
  data package that `DEPS` marks `dep_type: cipd` / `non_git_source` is missing**, you may substitute the SDK's own equivalent **once per
  such tool**, only by a documented switch or variable of gn, PDFium or `build/` (not by editing build files), and you must name each in the
  report with the file that documents it. Anything else is the answer, as before: a compile error, a missing system library, a changed
  argument, a failure in highway or dragonbox, a test failure. Do not change a flag to get past those.
- A Python 3.14 against 3.11.9 difference in a build script is also an answer (quote it), not something to patch.
- Then questions 2 and 4 as written, if a library comes out. Replace the report; keep this one as `README-build-2.md`.

## Fourth build (E2d), after the third stopped on a missing git source

The stop was right. `core/fxcodec/BUILD.gn` at 8206 depends on `//third_party/libjpeg_turbo:libjpeg_headers`, a **git** dependency
(`jpeg_turbo_revision` `640f254ad0fa03f6b1f29f89b7dd9366f2f6e533`), so the CIPD rule did not apply. The architect compared the `DEPS` files and
the `//third_party/` references of `core/fxcodec/BUILD.gn`, `BUILD.gn` and `third_party/BUILD.gn` of both branches on PDFium's repository: this
is the **only** new reference to a source tree there. It is listed as a new need, like `dragonbox` and `highway`.

- Reuse the tree and `gn`, or redo the steps of E2c. Add `third_party/libjpeg_turbo` at `640f254a…`, checked out where `DEPS` puts it.
  Nothing else is added. All other rules and arguments of E2c stay, including the rule about CIPD tools and the rule that anything else is the answer.
- **Before building, record** (no gate): `JPEG_LIB_VERSION` and `LIBJPEG_TURBO_VERSION_NUMBER` from that source's `jconfig.h`/`jpeglib.h`
  and from the SDK's `/usr/include` headers and its `libjpeg.so` (the runtime has 3.2.0). PDFium will be compiled against the first and
  linked to the second library. If the numbers differ, say so in the report and go on; do not change anything because of it.
- If a library comes out: besides questions 2 and 4, **run the six throw-away JPEG and font PDFs of the 2.1.1 comparison**
  (`.git-exclude/review-request/release-2.1.1-pdfium/step3-make-extra-pdfs.py` recreates them if the files are gone; same method as there),
  including the cut-off JPEG: old prebuilt, 8206 prebuilt and the source build, records and pixels. A crash, a different error or a
  different page count on a JPEG file is a finding to report at once.
- Replace the report; keep this one as `README-build-3.md`.

## Close (owner, 2026-12-13: stop the Flatpak build test for now)

E2d is **not** resumed. The one remaining task for the dev team, with no build and no download:

1. Remove exactly `.git-exclude/tmp/pdfium-e2/` and nothing else. Check that `.git-exclude/tmp/` has the six entries of
   `.git-exclude/review-request/048-e2/tmp-before-4.txt`.
2. Write `.git-exclude/review-request/048-e2/README.md` (a few lines): the folder is removed, the six entries are back, nothing installed,
   committed or pushed. Keep the earlier reports and logs as they are.

The findings so far are in RFC 048 § 4.2. The test is repeated when the owner has a manifest.
