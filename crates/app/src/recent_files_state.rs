//! The list of recent files and the picker's folder, between runs (RFC 032): the decisions of the
//! app, as plain functions over a [`HistoryStore`] so that "off writes nothing" and the erasing
//! rules are tested without a window.
//!
//! The rules (RFC 032 § 5.4–§ 5.7):
//! - **Read** once at start, only with the switch on; nothing on disk is looked at for the listed
//!   files, ever.
//! - **Write** after an open, and once when the switch is turned on; **never** with the switch off
//!   (every write goes through [`HistoryStore`]'s `save_if_on`).
//! - **Erase**: switch off (the list on the dashboard stays), *Clear the list* (list, folder and
//!   file), *Reset all settings* (the file). A delete that fails is returned to the caller.

use std::path::{Path, PathBuf};

use app_services::history_service::SessionHistory;
use app_services::history_store::{HistoryStore, save_if_on};
use dioxus::prelude::*;
use domain::recent_files::RecentFiles;
use domain::settings::AppSettingsV1;

/// What the app holds for the recent files: the list of the dashboard, the picker's folder
/// (RFC 028), the settings (the switch is read from them at the moment of each write) and the
/// store. `Signal`s are `Copy`; the store is a path.
#[derive(Clone)]
pub struct RecentFilesHandles {
    pub history: Signal<SessionHistory>,
    pub last_folder: Signal<Option<PathBuf>>,
    pub settings: Signal<AppSettingsV1>,
    pub store: HistoryStore,
    /// Whether the last write of the saved list failed (a plain value, not a queue of messages):
    /// the dashboard shows one line while it is true. Cleared by the next successful write, by the
    /// switch going off, by *Clear the list* and by a reset.
    pub save_failed: Signal<bool>,
}

impl RecentFilesHandles {
    /// After an open ended in `Opened` (both places in `app.rs`): write the list and the folder if
    /// the switch is on, nothing otherwise. A failed write keeps the list in memory (the next open
    /// tries again) and is shown as one line on the dashboard while it lasts.
    pub fn write_after_open(&self) {
        let remember = self.settings.peek().privacy.remember_recent_files;
        let failed = after_open(
            &self.store,
            remember,
            &self.history.peek(),
            self.last_folder.peek().as_deref(),
        );
        // Set only on a change: a second failed open does not touch the line (no second announcement).
        let mut flag = self.save_failed;
        if *flag.peek() != failed {
            flag.set(failed);
        }
    }
}

/// The write after an open: whether it failed. With the switch off nothing is written and the
/// answer is `false` (the line is never shown then).
pub fn after_open(
    store: &HistoryStore,
    remember: bool,
    history: &SessionHistory,
    folder: Option<&Path>,
) -> bool {
    let snapshot = snapshot(history, folder);
    matches!(save_if_on(store, remember, &snapshot), Some(Err(_)))
}

/// Whether the dashboard shows the "could not be saved" line: the last write failed and the
/// switch is on.
pub fn save_failed_line_shown(remember: bool, last_write_failed: bool) -> bool {
    remember && last_write_failed
}

/// The file for what the app holds now.
pub fn snapshot(history: &SessionHistory, folder: Option<&Path>) -> RecentFiles {
    RecentFiles::from_paths(history.paths(), folder)
}

/// What is read at start: the saved list with the switch on, **nothing** (the store is not
/// touched) with it off.
pub fn startup(store: &HistoryStore, remember: bool) -> RecentFiles {
    if remember {
        store.load()
    } else {
        RecentFiles::empty()
    }
}

/// What the switch being turned on did (RFC 032 § 5.4: the list shown is saved at that moment).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SwitchedOn {
    /// The list and the folder were written.
    Saved,
    /// There is nothing to save yet (an empty list, no folder): no file is made.
    NothingToSave,
    /// The write failed; the list stays in memory.
    NotSaved,
}

pub fn switched_on(
    store: &HistoryStore,
    history: &SessionHistory,
    folder: Option<&Path>,
) -> SwitchedOn {
    let snapshot = snapshot(history, folder);
    if snapshot.is_empty() {
        return SwitchedOn::NothingToSave;
    }
    match save_if_on(store, true, &snapshot) {
        Some(Ok(())) => SwitchedOn::Saved,
        _ => SwitchedOn::NotSaved,
    }
}

/// Switch **off** (RFC 032 § 5.6): the saved file goes at once, the list on the dashboard is left
/// as it is for this run. The caller says so in the notice line.
pub fn switched_off(store: &HistoryStore) -> std::io::Result<()> {
    store.delete()
}

/// *Clear the list*: the dashboard list, the picker's folder and the file. The list and the folder
/// are emptied even when the delete fails (the user asked to forget; the failure is reported with
/// the file's location).
pub fn clear(
    store: &HistoryStore,
    history: &mut SessionHistory,
    folder: &mut Option<PathBuf>,
) -> std::io::Result<()> {
    history.clear();
    *folder = None;
    store.delete()
}

/// Whether *Clear the list* does something: there is a list on the dashboard or a saved file
/// (RFC 032 § 5.6). Works with the switch on or off.
pub fn clear_available(history: &SessionHistory, store: &HistoryStore) -> bool {
    !history.entries().is_empty() || store.exists()
}

/// *Reset all settings*: the saved file goes too.
pub fn reset(store: &HistoryStore) -> std::io::Result<()> {
    store.delete()
}

#[cfg(test)]
mod tests;
