//! Packaged release artifact smoke helper (RFC 018).
//!
//! This binary validates an extracted release archive without launching the GUI:
//! it checks the expected archive layout, derives the production resource root
//! from `bin/<app>`, resolves bundled PDFium in production mode, and binds it.
//! It also checks the licence file (RFC 046) and, on Linux, the bundled `lib/libxdo.so.3` (RFC 045).

use std::path::Path;

use app_services::engine_boot::{boot_engine, loader_config, resource_root_for_exe};
use packaging::pdfium_bundle::{PdfiumLoadMode, PdfiumLoadSource, bundled_library_dir};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        eprintln!("usage: package_artifact_smoke <extracted-artifact-root>");
        std::process::exit(2);
    }

    if let Err(err) = run(Path::new(&args[1])) {
        eprintln!("package artifact smoke failed: {err}");
        std::process::exit(1);
    }
}

fn run(root: &Path) -> Result<(), String> {
    if !root.is_dir() {
        return Err(format!(
            "artifact root is not a directory: {}",
            root.display()
        ));
    }

    let bin = root.join("bin").join(app_binary_name());
    require_file(&bin)?;
    require_file(&root.join("LICENSE"))?;
    require_file(&root.join("NOTICE"))?;
    require_file(&root.join("README.md"))?;
    if !root.join("notes.txt").is_file() && !root.join("CHANGELOG.md").is_file() {
        return Err("expected notes.txt or CHANGELOG.md in artifact root".to_string());
    }
    check_third_party_licences(&root.join(THIRD_PARTY_LICENSES))?;
    #[cfg(target_os = "linux")]
    linux_libs::check_archive(root, &bin)?;

    let resource_root = resource_root_for_exe(&bin)
        .ok_or_else(|| format!("could not derive resource root from {}", bin.display()))?;
    let expected_resource_root = root.join("resources");
    if resource_root != expected_resource_root {
        return Err(format!(
            "resource root mismatch: got {}, expected {}",
            resource_root.display(),
            expected_resource_root.display()
        ));
    }

    let library_dir = bundled_library_dir(&resource_root);
    require_file(&library_dir.join(packaging::pdfium_bundle::library_file_name()))?;

    let config = loader_config(PdfiumLoadMode::ProductionBundled, resource_root);
    let resolution = packaging::pdfium_bundle::resolve(&config)
        .map_err(|err| format!("production PDFium resolve failed: {err:?}"))?;
    if resolution.source != PdfiumLoadSource::BundledResource {
        return Err(format!("unexpected PDFium source: {:?}", resolution.source));
    }

    let (engine, thread) = boot_engine(&config).map_err(|err| err.to_string())?;
    engine.shutdown();
    thread.join();

    println!(
        "package artifact smoke passed: {}",
        root.file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_else(|| root.display().to_string().into())
    );
    Ok(())
}

/// File name of the third-party licences file in every archive and in the Store package (RFC 046).
const THIRD_PARTY_LICENSES: &str = "THIRD-PARTY-LICENSES.txt";

/// Smallest size the generated file may have. The real file is about 0.4 to 0.5 MB (the Rust crates'
/// licence texts and PDFium's licence files); the PDFium part alone is about 0.1 MB. The floor is far
/// below the real size so a normal dependency change never trips it, and above what a file without the
/// crates' texts could reach: it catches an empty or truncated file, not a wrong one.
/// Keep in step with `ci/check-third-party-licenses-file.sh`.
const THIRD_PARTY_LICENSES_MIN_BYTES: u64 = 200_000;

/// The file must be there, must not be under the floor, and must have the two fixed headings.
fn check_third_party_licences(path: &Path) -> Result<(), String> {
    require_file(path)?;
    let size = std::fs::metadata(path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?
        .len();
    if size < THIRD_PARTY_LICENSES_MIN_BYTES {
        return Err(format!(
            "{} is only {size} bytes (floor {THIRD_PARTY_LICENSES_MIN_BYTES}); the generated file is incomplete",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("cannot read {} as text: {err}", path.display()))?;
    for marker in ["third-party licences: Rust crates", "PDFium "] {
        if !text.contains(marker) {
            return Err(format!("{} lacks the section '{marker}'", path.display()));
        }
    }
    Ok(())
}

fn require_file(path: &Path) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("required file is missing: {}", path.display()))
    }
}

fn app_binary_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "pdf-tile-viewer.exe"
    } else {
        "pdf-tile-viewer"
    }
}

/// The Linux archive bundles `lib/libxdo.so.3` and the binary must resolve it there (RFC 045 § 4.4).
/// Linux only: the other archives have no `lib/`, and `ldd` is a Linux tool. The pure part,
/// `check_ldd_output`, takes the text of `ldd` so every case is a unit test without a process.
#[cfg(target_os = "linux")]
mod linux_libs {
    use std::path::{Component, Path, PathBuf};
    use std::process::Command;

    /// The library the archive carries, by its soname.
    pub const LIBXDO: &str = "libxdo.so.3";

    /// Run the whole check on an extracted archive: the file is there, and with `LD_LIBRARY_PATH`
    /// removed from the environment `ldd` resolves it inside the archive's `lib/`.
    pub fn check_archive(root: &Path, bin: &Path) -> Result<(), String> {
        // `$ORIGIN` is expanded from the real location of the binary, so compare real paths.
        let root = root
            .canonicalize()
            .map_err(|err| format!("cannot resolve {}: {err}", root.display()))?;
        let lib_dir = root.join("lib");
        let bundled = lib_dir.join(LIBXDO);
        if !bundled.is_file() {
            return Err(format!(
                "the Linux archive must contain lib/{LIBXDO}: required file is missing: {}",
                bundled.display()
            ));
        }
        let bin = root.join("bin").join(bin.file_name().unwrap_or_default());
        let output = Command::new("ldd")
            .arg(&bin)
            .env_remove("LD_LIBRARY_PATH")
            .output()
            .map_err(|err| format!("cannot run ldd on {}: {err}", bin.display()))?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        check_ldd_output(&text, &lib_dir)
    }

    /// Decide from the text of `ldd <binary>` (run without `LD_LIBRARY_PATH`) whether the binary
    /// finds `libxdo.so.3` inside `lib_dir` and no library is "not found".
    pub fn check_ldd_output(text: &str, lib_dir: &Path) -> Result<(), String> {
        let mut resolved: Option<PathBuf> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.contains("statically linked") || line.contains("not a dynamic executable") {
                return Err(format!(
                    "ldd reports a binary without shared libraries; expected one that needs {LIBXDO}: {line}"
                ));
            }
            let Some((name, rest)) = line.split_once("=>") else {
                continue;
            };
            let name = name.trim();
            let rest = rest.trim();
            if rest.starts_with("not found") {
                return Err(if name == LIBXDO {
                    format!(
                        "{LIBXDO} is not found: the binary does not look in the archive's lib/ (RUNPATH $ORIGIN/../lib missing?)"
                    )
                } else {
                    format!(
                        "required system library not found: {name} (install it; see the installation guide)"
                    )
                });
            }
            if name == LIBXDO {
                let path = rest.split(" (0x").next().unwrap_or(rest).trim();
                resolved = Some(normalize(Path::new(path)));
            }
        }
        let Some(resolved) = resolved else {
            return Err(format!("ldd shows no {LIBXDO} for the binary"));
        };
        if resolved.starts_with(lib_dir) {
            Ok(())
        } else {
            Err(format!(
                "{LIBXDO} resolves outside the archive: {} (expected inside {})",
                resolved.display(),
                lib_dir.display()
            ))
        }
    }

    /// `.` and `..` removed without touching the file system (`ldd` prints `<root>/bin/../lib/x`).
    fn normalize(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other.as_os_str()),
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const LIB: &str = "/tmp/x/lib";

        fn check(text: &str) -> Result<(), String> {
            check_ldd_output(text, Path::new(LIB))
        }

        #[test]
        fn resolved_inside_the_archive_passes_even_with_dotdot() {
            let text = "\tlinux-vdso.so.1 (0x00007ffc)\n\tlibxdo.so.3 => /tmp/x/bin/../lib/libxdo.so.3 (0x00007f1)\n\tlibc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f2)\n";
            assert_eq!(check(text), Ok(()));
        }

        #[test]
        fn resolved_outside_the_archive_fails() {
            let text = "\tlibxdo.so.3 => /usr/lib/x86_64-linux-gnu/libxdo.so.3 (0x00007f1)\n";
            assert!(
                check(text)
                    .unwrap_err()
                    .contains("resolves outside the archive")
            );
        }

        #[test]
        fn a_sibling_directory_with_the_same_prefix_is_outside() {
            let text = "\tlibxdo.so.3 => /tmp/x/lib2/libxdo.so.3 (0x00007f1)\n";
            assert!(check(text).unwrap_err().contains("outside"));
        }

        #[test]
        fn libxdo_not_found_fails_and_names_the_runpath() {
            let text = "\tlibxdo.so.3 => not found\n\tlibc.so.6 => /lib/libc.so.6 (0x1)\n";
            let err = check(text).unwrap_err();
            assert!(
                err.contains("libxdo.so.3") && err.contains("RUNPATH"),
                "{err}"
            );
        }

        #[test]
        fn another_library_not_found_is_named() {
            let text =
                "\tlibxdo.so.3 => /tmp/x/lib/libxdo.so.3 (0x1)\n\tlibgtk-3.so.0 => not found\n";
            let err = check(text).unwrap_err();
            assert!(err.contains("libgtk-3.so.0"), "{err}");
        }

        #[test]
        fn line_absent_fails() {
            let text = "\tlibc.so.6 => /lib/libc.so.6 (0x1)\n";
            assert!(check(text).unwrap_err().contains("shows no libxdo.so.3"));
        }

        #[test]
        fn statically_linked_and_garbage_fail() {
            assert!(check("\tstatically linked\n").is_err());
            assert!(check("\tnot a dynamic executable\n").is_err());
            assert!(check("").is_err());
            assert!(check("complete nonsense\n=> => =>\n").is_err());
        }

        #[test]
        fn a_similar_name_is_not_libxdo() {
            let text = "\tlibxdo.so.4 => /tmp/x/lib/libxdo.so.4 (0x1)\n";
            assert!(check(text).unwrap_err().contains("shows no libxdo.so.3"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, content: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ptv-smoke-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(THIRD_PARTY_LICENSES);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn big_text() -> String {
        let mut text = String::from("third-party licences: Rust crates\nPDFium chromium/8206\n");
        text.push_str(&"x".repeat(THIRD_PARTY_LICENSES_MIN_BYTES as usize));
        text
    }

    #[test]
    fn third_party_file_must_exist() {
        let missing = std::env::temp_dir()
            .join("ptv-smoke-test-missing")
            .join(THIRD_PARTY_LICENSES);
        assert!(
            check_third_party_licences(&missing)
                .unwrap_err()
                .contains("missing")
        );
    }

    #[test]
    fn third_party_file_under_the_floor_fails() {
        let path = temp_file("small", "third-party licences: Rust crates PDFium ");
        assert!(
            check_third_party_licences(&path)
                .unwrap_err()
                .contains("incomplete")
        );
    }

    #[test]
    fn third_party_file_without_the_fixed_sections_fails() {
        let path = temp_file(
            "nosections",
            &"x".repeat(THIRD_PARTY_LICENSES_MIN_BYTES as usize + 10),
        );
        assert!(
            check_third_party_licences(&path)
                .unwrap_err()
                .contains("lacks the section")
        );
    }

    #[test]
    fn third_party_file_of_the_expected_shape_passes() {
        let path = temp_file("ok", &big_text());
        assert_eq!(check_third_party_licences(&path), Ok(()));
    }
}
