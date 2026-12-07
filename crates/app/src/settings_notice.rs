//! The one-line notices about the settings file (RFC 031 § 3.1, § 3.3).
//!
//! State is an enum of message **keys**, never a `String`: a path or an error text cannot reach
//! the screen through it (RFC 037 § 5.1). The `App` owns one `Signal<Option<SettingsNotice>>`
//! and one live region that shows it.

use app_services::settings_service::SettingsLoadOutcome;

use crate::i18n::MessageKey;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsNotice {
    /// The settings file could not be read; it was kept and defaults are in use.
    DamagedFile,
    /// The file was saved by a newer version; it is used as it is.
    NewerSchema,
    /// There is nowhere to save settings on this computer.
    NoConfigDir,
    /// `ui.locale` is not a language tag; the system language is used.
    LocaleUnrecognised,
    /// A save failed; the value stays in effect until the app is closed.
    SaveFailed,
}

impl SettingsNotice {
    /// Exhaustive: a new notice cannot exist without a text.
    pub fn message_key(self) -> MessageKey {
        match self {
            SettingsNotice::DamagedFile => MessageKey::SettingsNoticeDamagedFile,
            SettingsNotice::NewerSchema => MessageKey::SettingsNoticeNewerSchema,
            SettingsNotice::NoConfigDir => MessageKey::SettingsNoticeNoConfigDir,
            SettingsNotice::LocaleUnrecognised => MessageKey::SettingsNoticeLocaleUnrecognised,
            SettingsNotice::SaveFailed => MessageKey::SettingsNoticeSaveFailed,
        }
    }

    /// Whether the notice offers the "Show the settings file" button.
    pub fn offers_settings_file(self) -> bool {
        match self {
            SettingsNotice::DamagedFile => true,
            SettingsNotice::NewerSchema
            | SettingsNotice::NoConfigDir
            | SettingsNotice::LocaleUnrecognised
            | SettingsNotice::SaveFailed => false,
        }
    }
}

/// The notice to show once at start (RFC 031 § 3.1). One at a time; when two apply, the one that
/// says more about the user's data wins (a damaged file, then no place to save, then a newer file,
/// then an unrecognised language).
pub fn startup_notice(
    outcome: SettingsLoadOutcome,
    locale_unrecognised: bool,
) -> Option<SettingsNotice> {
    match outcome {
        SettingsLoadOutcome::DefaultsAfterBackup => Some(SettingsNotice::DamagedFile),
        SettingsLoadOutcome::DefaultsNoConfigDir => Some(SettingsNotice::NoConfigDir),
        SettingsLoadOutcome::NewerSchema => Some(SettingsNotice::NewerSchema),
        SettingsLoadOutcome::Loaded | SettingsLoadOutcome::DefaultsMissingFile => {
            locale_unrecognised.then_some(SettingsNotice::LocaleUnrecognised)
        }
    }
}

#[cfg(test)]
mod tests;
