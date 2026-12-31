//! The saved list of recently opened files (RFC 032): read, write, delete one small file.
//!
//! The file is `recent_files.json` in the per-machine **data** directory, not the config directory
//! (RFC 032 § 5.3). Policy, all of it from the RFC:
//! - **Read** ([`HistoryStore::load`]): bounded (`MAX_FILE_BYTES`, derived from the path limits).
//!   A missing file, a file that cannot be read, is too large, is not JSON, has another `version`
//!   or the wrong shape is **an empty list** — never an error, and **never moved aside** (a copy of
//!   paths the user thinks are gone would be worse than the loss of a derived list, § 5.5). The next
//!   write replaces it. Unknown extra keys are ignored.
//! - **Write** ([`HistoryStore::save`]): new bytes on disk, then replace; `0600` on Unix, like the
//!   settings file (same helper).
//! - **Delete** ([`HistoryStore::delete`]): a missing file is fine; any other failure is returned,
//!   never swallowed (§ 5.6: it is shown to the user).
//!
//! Nothing here decides *when* to read or write: that is the app's (and with the switch off it
//! never calls this module at all).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use domain::recent_files::{MAX_FILE_BYTES, RECENT_FILES_VERSION, RecentFiles};
use serde_json::Value;

use crate::settings_service::write_atomic;

#[derive(Clone, Debug)]
pub struct HistoryStore {
    path: Option<PathBuf>,
}

impl HistoryStore {
    /// The platform's data directory (`<data_local_dir>/pdf-tile-viewer/recent_files.json`).
    pub fn at_default_location() -> Self {
        HistoryStore {
            path: packaging::app_dirs::recent_files_file(),
        }
    }

    /// An explicit path (tests).
    pub fn at_path(path: PathBuf) -> Self {
        HistoryStore { path: Some(path) }
    }

    /// Where the file is (or would be): shown to the user when a delete fails (RFC 032 § 5.6).
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether the file is there now (a stat of **this** file only; the listed documents are never
    /// looked at, RFC 032 § 5.4). Used to enable "Clear the list".
    pub fn exists(&self) -> bool {
        self.path.as_deref().is_some_and(Path::exists)
    }

    /// The saved list; an empty one for anything that is not a good file (see the module text).
    pub fn load(&self) -> RecentFiles {
        let Some(path) = &self.path else {
            return RecentFiles::empty();
        };
        let Ok(file) = std::fs::File::open(path) else {
            return RecentFiles::empty();
        };
        // One byte more than the limit is read: a bigger file is then known to be too big, and no
        // more than that is ever held in memory.
        let mut bytes = Vec::new();
        let limit = MAX_FILE_BYTES as u64 + 1;
        if file.take(limit).read_to_end(&mut bytes).is_err() || bytes.len() > MAX_FILE_BYTES {
            return RecentFiles::empty();
        }
        parse(&bytes)
    }

    /// Write the list (the folder is made if it is not there).
    pub fn save(&self, list: &RecentFiles) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no data directory available",
            ));
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write_atomic(path, to_json(list).as_bytes())
    }

    /// Delete the file. Already gone is success; every other failure is returned.
    pub fn delete(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(()); // nothing can have been saved
        };
        match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// Write the list **only when the switch is on** (RFC 032 § 5.2: "off" writes nothing, ever). Returns
/// `None` when nothing was done because the switch is off; the one gate the app's write calls go
/// through, so a test can pin "off writes no file".
pub fn save_if_on(
    store: &HistoryStore,
    remember_recent_files: bool,
    list: &RecentFiles,
) -> Option<std::io::Result<()>> {
    remember_recent_files.then(|| store.save(list))
}

/// The text of the file: pretty printed (the user may open it), paths only.
pub fn to_json(list: &RecentFiles) -> String {
    let list = list.clone().sanitized();
    // A struct of strings and numbers cannot fail to serialise.
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

/// What a file's bytes mean: the sanitised list, or an empty one. The size is the caller's check.
pub fn parse(bytes: &[u8]) -> RecentFiles {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
        return RecentFiles::empty();
    };
    if map.get("version").and_then(Value::as_u64) != Some(u64::from(RECENT_FILES_VERSION)) {
        return RecentFiles::empty();
    }
    let Some(Value::Array(items)) = map.get("files") else {
        return RecentFiles::empty();
    };
    let mut files = Vec::with_capacity(items.len().min(domain::recent_files::MAX_RECENT_FILES));
    for item in items {
        match item {
            Value::String(text) => files.push(text.clone()),
            _ => return RecentFiles::empty(), // the wrong shape: the whole file is not ours
        }
    }
    let picker_folder = match map.get("picker_folder") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return RecentFiles::empty(),
    };
    RecentFiles {
        version: RECENT_FILES_VERSION,
        files,
        picker_folder,
    }
    .sanitized()
}

#[cfg(test)]
mod tests;
