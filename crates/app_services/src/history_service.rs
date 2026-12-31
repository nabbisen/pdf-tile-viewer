//! Session history for the dashboard (RFC 009 §6).
//!
//! Privacy-respecting by default (RFC 016 §7): the list lives in memory for the current run only.
//! Keeping it between runs is opt-in (`PrivacySettings::remember_recent_files`, RFC 032); the file
//! is read and written by [`crate::history_store`], never by this type.

use std::path::PathBuf;
use std::time::SystemTime;

use domain::document::{DocumentId, DocumentSession, DocumentSource};

pub const DEFAULT_MAX_ENTRIES: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    /// The session's id of a document **opened in this run**; `None` for an entry restored from the
    /// saved list (RFC 032 § 5.2): there is no session behind it, and the list's key is the path.
    pub document_id: Option<DocumentId>,
    pub display_name: String,
    /// Full path; shown only where privacy settings allow (RFC 016 §7).
    pub path: Option<PathBuf>,
    /// `None` for a restored entry: a count saved earlier would be stale the moment the file
    /// changes, and `0` would be a lie (RFC 032 § 5.2). Shown as nothing until the file is opened.
    pub page_count: Option<usize>,
    pub last_opened_at: SystemTime,
}

impl HistoryEntry {
    /// What identifies the entry in the list: the path (RFC 032 § 5.2), the name when there is none.
    pub fn key(&self) -> String {
        match &self.path {
            Some(path) => path.to_string_lossy().into_owned(),
            None => format!("name:{}", self.display_name),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionHistory {
    entries: Vec<HistoryEntry>,
    max_entries: usize,
}

impl Default for SessionHistory {
    fn default() -> Self {
        SessionHistory::new(DEFAULT_MAX_ENTRIES)
    }
}

impl SessionHistory {
    pub fn new(max_entries: usize) -> Self {
        SessionHistory {
            entries: Vec::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Most recent first.
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// Record an opened document. An entry for the same file (by path,
    /// falling back to display name) is deduplicated and moved to the top
    /// (RFC 009 §6 "re-open moves the entry up").
    pub fn record_opened(&mut self, session: &DocumentSession) {
        let path = match &session.source {
            DocumentSource::LocalFile { path, .. } => Some(path.clone()),
        };
        let entry = HistoryEntry {
            document_id: Some(session.id),
            display_name: session.display_name.clone(),
            path,
            page_count: Some(session.pages.len()),
            last_opened_at: SystemTime::now(),
        };
        self.entries.retain(|existing| !same_file(existing, &entry));
        self.entries.insert(0, entry);
        self.entries.truncate(self.max_entries);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Replace the list by the paths of a saved list, most recent first (RFC 032 § 5.4: read once at
    /// start, only when the switch is on). Nothing is looked at on disk: a restored entry has the file
    /// name taken from the path, no page count and no session id. The list is cut to the maximum.
    pub fn restore(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.entries = paths
            .into_iter()
            .take(self.max_entries)
            .map(|path| HistoryEntry {
                document_id: None,
                display_name: path
                    .file_name()
                    .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
                    .into_owned(),
                path: Some(path),
                page_count: None,
                last_opened_at: SystemTime::UNIX_EPOCH,
            })
            .collect();
    }

    /// The paths of the list in order, for the saved list (entries without a path have none).
    pub fn paths(&self) -> impl Iterator<Item = &std::path::Path> {
        self.entries
            .iter()
            .filter_map(|entry| entry.path.as_deref())
    }
}

fn same_file(a: &HistoryEntry, b: &HistoryEntry) -> bool {
    match (&a.path, &b.path) {
        (Some(pa), Some(pb)) => pa == pb,
        _ => a.display_name == b.display_name,
    }
}

#[cfg(test)]
mod tests;
