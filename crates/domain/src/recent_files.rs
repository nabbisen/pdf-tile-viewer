//! The saved list of recently opened files (RFC 032): what the file may hold and the limits that
//! make a hostile or damaged file harmless. Pure data: reading and writing the file is
//! `app_services::history_store`.
//!
//! **What is written:** paths only (RFC 032 § 5.2) — the list in order, most recent first, and the
//! folder the file picker starts in. No name, page count, time, position, search or password.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The only version of the file this program writes and reads. Another value is "not mine": empty.
pub const RECENT_FILES_VERSION: u32 = 1;

/// The list's length: the number the session list already has (`DEFAULT_MAX_ENTRIES`, RFC 009 § 6).
/// A longer list in a file is cut to this on load.
pub const MAX_RECENT_FILES: usize = 20;

/// The longest path of any platform the app runs on, **in the bytes it takes in the file**
/// (UTF-8 text inside a JSON string). Derived, not chosen:
/// - Linux `PATH_MAX` 4096 bytes; the worst JSON escaping of a byte is `\u00XX`, 6 bytes: 24 576;
/// - macOS `PATH_MAX` 1024 bytes, same rule: 6 144;
/// - Windows extended-length paths, 32 767 UTF-16 units; a unit takes at most 3 bytes in UTF-8 (a
///   pair of units takes 4, which is less per unit), and none of the characters Windows allows in a
///   path is escaped longer than that: 98 301.
///
/// The largest is Windows': 98 301 bytes, plus the two quotes and the comma around it in the file.
pub const MAX_PATH_FILE_BYTES: usize = 32_767 * 3 + 3;

/// What a path may hold at most **as text**: the bytes of the longest path of any platform before
/// JSON escaping (the Windows figure above, the largest). Longer strings are not paths of this
/// system: not written, dropped on load.
pub const MAX_PATH_TEXT_BYTES: usize = 32_767 * 3;

/// The strings a file can hold: the list and the picker folder.
pub const MAX_STRINGS: usize = MAX_RECENT_FILES + 1;

/// The bytes of the file's fixed structure when it is written by `to_json` (pretty printed, two
/// spaces), **not counting** the quotes and comma of each string (they are in
/// [`MAX_PATH_FILE_BYTES`]): the braces, the three key names, the version, the brackets, and per
/// string the indent and the line end. Measured on the worst case: 156; 160 here. The test
/// `app_services::history_store::tests::the_worst_file_is_inside_the_limit_and_the_structure_figure_is_not_slack`, which fails if the
/// whole limit is smaller than the worst file, or more than 16 bytes larger.
pub const STRUCTURE_BYTES: usize = 160;

/// The most a file may have in bytes: 21 strings of the longest path, plus the structure. A larger
/// file is treated as unreadable (RFC 032 § 5.4), not parsed.
pub const MAX_FILE_BYTES: usize = MAX_STRINGS * MAX_PATH_FILE_BYTES + STRUCTURE_BYTES;

/// The contents of `recent_files.json`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecentFiles {
    pub version: u32,
    /// Most recent first; at most [`MAX_RECENT_FILES`]; no duplicates.
    pub files: Vec<String>,
    /// The folder of the last document opened (RFC 028), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picker_folder: Option<String>,
}

impl RecentFiles {
    pub fn empty() -> Self {
        RecentFiles {
            version: RECENT_FILES_VERSION,
            files: Vec::new(),
            picker_folder: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.picker_folder.is_none()
    }

    /// The file for a list and a folder: paths that are not valid UTF-8 (possible on Linux), empty,
    /// too long, or hold a NUL are **not saved** (the session list still has them); duplicates keep
    /// their first place; the list is cut to [`MAX_RECENT_FILES`].
    pub fn from_paths<'a>(
        files: impl IntoIterator<Item = &'a Path>,
        picker_folder: Option<&Path>,
    ) -> Self {
        let mut out = RecentFiles::empty();
        out.files = files.into_iter().filter_map(path_text).collect();
        out.picker_folder = picker_folder.and_then(path_text);
        out.sanitized()
    }

    /// The same file with every rule applied: the version is this program's, bad strings dropped,
    /// duplicates removed, the list cut. Used on what was read as well as on what is written.
    pub fn sanitized(mut self) -> Self {
        self.version = RECENT_FILES_VERSION;
        let mut seen: Vec<String> = Vec::with_capacity(self.files.len().min(MAX_RECENT_FILES));
        for file in std::mem::take(&mut self.files) {
            if usable(&file) && !seen.contains(&file) {
                seen.push(file);
                if seen.len() == MAX_RECENT_FILES {
                    break;
                }
            }
        }
        self.files = seen;
        self.picker_folder = self.picker_folder.filter(|folder| usable(folder));
        self
    }

    pub fn file_paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(PathBuf::from).collect()
    }

    pub fn picker_folder_path(&self) -> Option<PathBuf> {
        self.picker_folder.as_deref().map(PathBuf::from)
    }
}

/// A path as the text that is written, or `None` when it must not be written.
fn path_text(path: &Path) -> Option<String> {
    path.to_str().map(str::to_owned).filter(|text| usable(text))
}

fn usable(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_PATH_TEXT_BYTES && !text.contains('\0')
}

#[cfg(test)]
mod tests;
