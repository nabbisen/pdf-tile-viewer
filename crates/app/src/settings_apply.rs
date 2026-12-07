//! Making one change from the Settings dialog (RFC 044 § 4.3): read the file, apply the pure
//! [`SettingsChange`], save, and hand back what the dialog and the app need to show.
//!
//! The file is the base, not the in-memory value: two copies of the app, or a hand edit, are
//! respected (RFC 031 § 3.3). Only when the file cannot give settings (missing, just moved aside as
//! damaged, no place to keep it) the in-memory value is the base, so that a language switch never
//! sends the session's scale back to the default.

use app_services::settings_service::{SettingsLoadOutcome, SettingsStore};
use domain::settings::AppSettingsV1;
use domain::settings::change::{SettingsChange, apply};

/// The result of one change. The change is **in effect** whether or not it could be saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub next: AppSettingsV1,
    /// The save failed although there is a place to save (the user is told, once, in the dialog).
    /// Without a config directory the user was told at start and this stays `false`.
    pub save_failed: bool,
    /// The file turned out to be damaged just now and was moved aside (RFC 031 § 3.1).
    pub damaged: bool,
}

/// The settings a change starts from. Exhaustive: a new load outcome must decide.
pub fn base_settings(
    outcome: SettingsLoadOutcome,
    from_file: AppSettingsV1,
    in_session: &AppSettingsV1,
) -> AppSettingsV1 {
    match outcome {
        SettingsLoadOutcome::Loaded | SettingsLoadOutcome::NewerSchema => from_file,
        SettingsLoadOutcome::DefaultsMissingFile
        | SettingsLoadOutcome::DefaultsAfterBackup
        | SettingsLoadOutcome::DefaultsNoConfigDir => in_session.clone(),
    }
}

/// Read, apply, save. Never fails: a failed save is reported in [`Applied::save_failed`].
pub fn apply_change(
    store: &SettingsStore,
    in_session: &AppSettingsV1,
    change: SettingsChange,
) -> Applied {
    let load = store.load();
    let damaged = load.outcome == SettingsLoadOutcome::DefaultsAfterBackup;
    let base = base_settings(load.outcome, load.settings, in_session);
    let next = apply(base, change);
    let save_failed = store.save(&next).is_err() && store.path().is_some();
    Applied {
        next,
        save_failed,
        damaged,
    }
}

#[cfg(test)]
mod tests;
