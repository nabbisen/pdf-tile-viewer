//! Packaged release artifact smoke helper (RFC 018).
//!
//! This binary validates an extracted release archive without launching the GUI:
//! it checks the expected archive layout, derives the production resource root
//! from `bin/<app>`, resolves bundled PDFium in production mode, and binds it.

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
        let mut text = String::from("third-party licences: Rust crates\nPDFium chromium/7920\n");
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
