//! The changes the Settings dialog can make (RFC 044 § 4.3), as one pure function.
//!
//! The dialog builds a [`SettingsChange`]; [`apply`] returns the new settings; the component does
//! the I/O. Nothing here reads or writes a file: what stays in the file (unknown keys) is the
//! business of `SettingsStore::save` (RFC 031 § 3.3).

use super::{AppSettingsV1, LocaleTag, normalize_locale_tag};

/// The interface languages the dialog offers. "System default" is `None` where an
/// `Option<SettingsLocale>` is used. The dialog never writes any other value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsLocale {
    English,
    Japanese,
}

impl SettingsLocale {
    /// The `ui.locale` value that is written for this language.
    pub fn tag(self) -> &'static str {
        match self {
            SettingsLocale::English => "en",
            SettingsLocale::Japanese => "ja",
        }
    }
}

/// One change made in the dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsChange {
    /// `None` follows the system language (`ui.locale` = `null`).
    SetLocale(Option<SettingsLocale>),
    SetFullPathInTitle(bool),
    /// `privacy.remember_recent_files` (RFC 032): the checkbox. Writing and erasing the saved list
    /// are the app's business; this is the one value.
    SetRememberRecentFiles(bool),
    /// Everything the program knows goes back to its default, except the window's size. Unknown
    /// keys are not part of [`AppSettingsV1`]; they stay in the file through the merge on save.
    ResetAll,
}

/// The settings after `change`. Pure; changing one value never touches another.
pub fn apply(settings: AppSettingsV1, change: SettingsChange) -> AppSettingsV1 {
    match change {
        SettingsChange::SetLocale(language) => {
            let mut next = settings;
            next.ui.locale = language.map(|language| language.tag().to_string());
            next
        }
        SettingsChange::SetFullPathInTitle(show) => {
            let mut next = settings;
            next.privacy.show_full_path_in_title = show;
            next
        }
        SettingsChange::SetRememberRecentFiles(remember) => {
            let mut next = settings;
            next.privacy.remember_recent_files = remember;
            next
        }
        SettingsChange::ResetAll => AppSettingsV1 {
            window: settings.window,
            ..AppSettingsV1::default()
        },
    }
}

/// Which radio of the language group is selected for a stored `ui.locale`: the one that matches
/// the language actually in use. `None` is "System default" (no value, or a value that is not a
/// language tag and so behaves as unset, RFC 031 § 3.4). A well-formed tag of a language the app
/// does not have (`fr`) uses English, so English is the selected radio.
pub fn selected_language(stored: Option<&str>) -> Option<SettingsLocale> {
    match normalize_locale_tag(stored?) {
        LocaleTag::Japanese => Some(SettingsLocale::Japanese),
        LocaleTag::English | LocaleTag::OtherLanguage => Some(SettingsLocale::English),
        LocaleTag::NotATag => None,
    }
}

#[cfg(test)]
mod tests;
