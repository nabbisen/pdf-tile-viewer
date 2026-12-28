//! Platform integration (RFC 002 §6, §9).
//!
//! - Native "open PDF" picker behind the `native-dialogs` feature (rfd).
//! - Reveal-in-file-manager via the platform's standard opener; we reveal
//!   the *containing directory*, never execute the document itself.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformError {
    NoParentDirectory,
    LaunchFailed(String),
}

/// Open the file manager at the document's containing directory.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), PlatformError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(PlatformError::NoParentDirectory)?;
    open_directory(dir)
}

fn open_directory(dir: &Path) -> Result<(), PlatformError> {
    let (program, args): (&str, Vec<&std::ffi::OsStr>) = if cfg!(target_os = "windows") {
        ("explorer", vec![dir.as_os_str()])
    } else if cfg!(target_os = "macos") {
        ("open", vec![dir.as_os_str()])
    } else {
        ("xdg-open", vec![dir.as_os_str()])
    };
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| PlatformError::LaunchFailed(e.to_string()))
}

/// How an attempt to open a document ended, as far as the picker's memory is concerned
/// (RFC 028 § 6, § 7.1). Cancelling the picker or the password prompt is not an end of an open:
/// nothing calls [`folder_after`] then.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenEnd {
    /// The document opened (with or without a password).
    Opened,
    /// The document asks for a password; the open is not finished.
    PasswordRequired,
    /// The open failed or the file was rejected (not a `.pdf`, not readable, engine error).
    Failed,
}

/// The folder to remember for a document at `path`: its parent. Pure: it looks at the text of
/// the path only and never at the file system (RFC 028 § 7.3: a check could block on an
/// unreachable network share). A path without a parent (a root, an empty path) or a bare file
/// name (whose parent is the empty path) gives `None`.
pub fn folder_of(path: &Path) -> Option<PathBuf> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// The remembered folder after an open attempt ended as `end` (RFC 028 § 7.1): only a document
/// that opened changes it; every other end keeps what was remembered.
pub fn folder_after(previous: Option<PathBuf>, path: &Path, end: OpenEnd) -> Option<PathBuf> {
    match end {
        OpenEnd::Opened => folder_of(path).or(previous),
        OpenEnd::PasswordRequired | OpenEnd::Failed => previous,
    }
}

/// A picker that can be told where to start. The seam between the hint and the platform picker,
/// so that a test can show the hint arrives without opening a dialog.
pub trait StartFolder: Sized {
    fn start_in(self, folder: PathBuf) -> Self;
}

/// Give the picker the folder to start in, **only when there is one** (RFC 028 § 7.3, § 7.4: the
/// folder is a hint; the platform ignores one that does not exist).
pub fn with_start_folder<D: StartFolder>(dialog: D, hint: Option<PathBuf>) -> D {
    match hint {
        Some(folder) => dialog.start_in(folder),
        None => dialog,
    }
}

#[cfg(feature = "native-dialogs")]
impl StartFolder for rfd::AsyncFileDialog {
    fn start_in(self, folder: PathBuf) -> Self {
        self.set_directory(folder)
    }
}

/// Async native file picker filtered to PDF (RFC 002 §6). `start_in` is the folder of the
/// document opened last in this run (RFC 028), `None` for the platform's own default.
#[cfg(feature = "native-dialogs")]
pub async fn pick_pdf_file(start_in: Option<PathBuf>) -> Option<PathBuf> {
    with_start_folder(
        rfd::AsyncFileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_title("Open PDF"),
        start_in,
    )
    .pick_file()
    .await
    .map(|handle| handle.path().to_path_buf())
}

#[cfg(test)]
mod tests;
