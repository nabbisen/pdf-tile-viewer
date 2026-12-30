# Installation

> Latest release artifacts are available for `2.0.2`.
> Building from source is also supported; a packaging script for Linux is provided.

## Build from source

See [Local Development](../contributors/dev.md) for the full guide.

**Quick start (Linux):**

```sh
# System dependencies
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev pkg-config

# Fetch PDFium (development) and run
bash ci/fetch-pdfium.sh
PDF_TILE_VIEWER_PDFIUM_DIR="$(pwd)/ci/.pdfium" cargo run
```

## Package for Linux (x86-64)

`ci/package-linux.sh` produces a `.tar.gz` artifact with the binary and
bundled PDFium library:

```sh
bash ci/fetch-pdfium.sh          # populate ci/.pdfium/
bash ci/package-linux.sh         # writes dist/pdf-tile-viewer-v<version>-linux-x64.tar.gz
```

The artifact layout:

```
bin/pdf-tile-viewer
resources/pdfium/linux-x86_64/libpdfium.so
lib/libxdo.so.3                  (Linux archive only; see below)
lib/LICENSE-xdotool
LICENSE
NOTICE
THIRD-PARTY-LICENSES.txt
CHANGELOG.md
README.md
notes.txt
```

**Running the prebuilt Linux package.** The archive carries the one library whose name
differs between distributions, `libxdo.so.3` (in `lib/`, next to `bin/`; the program finds it
there by itself, so it starts on distributions that ship another `libxdo` version). What stays
yours to install is the desktop's own libraries: GTK 3, WebKitGTK 4.1, and the X libraries
that the bundled `libxdo` uses (`libX11`, `libXtst`, `libXinerama`, `libxkbcommon`). Most GTK
desktops have all of them already; if one is missing, the loader names the file.

| Distribution | Install |
|---|---|
| Debian 13, Ubuntu 24.04 and newer | `sudo apt-get install libgtk-3-0t64 libwebkit2gtk-4.1-0 libx11-6 libxtst6 libxinerama1 libxkbcommon0` |
| Fedora | `sudo dnf install gtk3 webkit2gtk4.1 libX11 libXtst libXinerama libxkbcommon` |
| Arch Linux | `sudo pacman -S gtk3 webkit2gtk-4.1 libx11 libxtst libxinerama libxkbcommon` |

The archive is built on **Ubuntu 24.04 (glibc 2.39)** and needs a glibc at least as new as that of
the machine that built it. On an older system (for example Debian 12) the program may refuse to
start with a message about `GLIBC_2.xx`; build from source (above) there.

Launch from the artifact directory:

```sh
./bin/pdf-tile-viewer
```

Keep the extracted contents together. The application expects the bundled
`resources/` directory, including PDFium, to remain next to `bin/` in the
extraction directory.

## Security note

The `2.0.2` release is **unsigned**. On macOS or Windows the OS may show a security
prompt the first time you run the executable. See `NOTICE` for PDFium
provenance and version information.

The macOS builds are built and tested by the project's continuous integration; nobody on the project has tried them by hand.

## Checking a download

From the first release that has them on, every file of a GitHub Release (the four program archives and the source
archive) comes with a **build provenance attestation**: a statement made by GitHub, when the release was built, that this file
was produced by this project's release workflow, from this repository, at this commit. You can check it with the
[GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify pdf-tile-viewer-v<version>-linux-x64.tar.gz --repo nabbisen/pdf-tile-viewer
```

If the check succeeds, the file is the one the project's workflow built. If it fails, do not run the file, and tell the project.

When `gh`'s output is not a terminal (a script, a pipe), it prints nothing at all on success, so the **exit code** is the answer: `0` means success. Read it right after the command (`echo $?` in a Linux or macOS shell; `$LASTEXITCODE` in PowerShell).

What this is **not**:

- It is **not a signature in the operating system's sense.** The macOS and Windows warnings described above stay as they are;
  the Microsoft Store package is signed by Microsoft.
- It says **nothing about whether the code is free of defects**: only where the file came from.
- It helps **only people who check**. Nothing happens, and nothing is shown, if you do not.

The statements are kept in a public log (the repository is public): each entry names this repository, the workflow, the commit and the
file's checksum, and cannot be deleted. Releases made before this was introduced have no attestation.

## Licences of the included libraries

Every program archive (Linux, Windows, macOS) and the Microsoft Store package contain `THIRD-PARTY-LICENSES.txt` next to `LICENSE` and
`NOTICE`: the name, version and licence of each open-source Rust library in that build, the full licence texts
with their copyright notices, and PDFium's licence files. PDF Tile Viewer itself is under the Apache License 2.0
(`LICENSE`). The file belongs to the build it comes with; a source checkout does not contain it (generate it as
described in [Local Development](../contributors/dev.md#third-party-licences-file)).
