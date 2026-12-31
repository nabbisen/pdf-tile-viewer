//! Versioned settings schema (RFC 008), privacy defaults (RFC 016 §7),
//! and UI locale preference (RFC 017 §7).
//!
//! Serialization lives here; file I/O lives in `app_services`.

use serde::{Deserialize, Serialize};

pub mod change;
pub mod window_size;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettingsV1 {
    pub schema_version: u32,
    pub ui: UiSettings,
    pub viewer: ViewerSettings,
    pub window: WindowSettings,
    pub privacy: PrivacySettings,
    pub advanced: AdvancedSettings,
}

impl Default for AppSettingsV1 {
    fn default() -> Self {
        AppSettingsV1 {
            schema_version: SETTINGS_SCHEMA_VERSION,
            ui: UiSettings::default(),
            viewer: ViewerSettings::default(),
            window: WindowSettings::default(),
            privacy: PrivacySettings::default(),
            advanced: AdvancedSettings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UiSettings {
    /// BCP 47-ish tag such as "en" or "ja". `None` follows the system locale.
    pub locale: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewerSettings {
    pub default_scale: f32,
    pub pages_per_row: PagesPerRowPreference,
    pub show_page_numbers: bool,
    pub zoom_overlay_scale: f32,
    pub zoom_overlay_alpha: Option<f32>,
}

/// The scale `0` returns to and the scale a fresh profile starts with: one fixed value, never the
/// last-used one (`viewer.default_scale` in the file is overwritten by every toolbar change).
pub const DEFAULT_SCALE: f32 = 1.0;

impl Default for ViewerSettings {
    fn default() -> Self {
        ViewerSettings {
            default_scale: DEFAULT_SCALE,
            pages_per_row: PagesPerRowPreference::Auto,
            show_page_numbers: false,
            zoom_overlay_scale: 2.7,
            zoom_overlay_alpha: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum PagesPerRowPreference {
    #[default]
    Auto,
    Fixed(u16),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowSettings {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub maximized: bool,
}

/// Privacy is safe by default (RFC 016 §7): no full paths in the title,
/// no remembered recent files.
///
/// The old key `privacy.persist_recent_files` is **not a field any more** (RFC 032 § 5.1, § 9b.1):
/// nothing ever read it, and it is replaced by `remember_recent_files`, so that a `true` written by
/// hand long ago cannot switch the saving on when the program that saves is installed. A file that
/// still has the old key keeps it: `SettingsStore::save` merges into the file and never drops keys
/// it does not know (test `an_old_persist_recent_files_key_survives_a_save_and_switches_nothing_on`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PrivacySettings {
    pub show_full_path_in_title: bool,
    /// Keep the list of recently opened files, and the picker's folder, between runs (RFC 032).
    /// Off by default; only an act of the user in Settings turns it on.
    pub remember_recent_files: bool,
    pub include_full_paths_in_diagnostics: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AdvancedSettings {
    pub render_cache_budget_mb: Option<u32>,
    pub diagnostics_enabled: bool,
}

/// What a `ui.locale` value means (RFC 031 § 3.4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocaleTag {
    Japanese,
    English,
    /// A well-formed language tag of a language the app does not have (`fr`, `zh-CN`): the
    /// documented behavior is English.
    OtherLanguage,
    /// Not a language tag at all (empty, digits, spaces, too long, …): treated as unset, so the
    /// system language is used, and the user is told once.
    NotATag,
}

/// The longest well-formed tag the settings accept (RFC 5646 recommends supporting 35 characters).
const MAX_LOCALE_TAG_LEN: usize = 35;

/// Interpret a `ui.locale` value (RFC 031 § 3.4). Pure.
///
/// Case-insensitive; `_` and `-` are equivalent; a `.encoding` or `@modifier` suffix is ignored
/// (`ja_JP.UTF-8`). The language is the first part: 2–8 ASCII letters. The other parts must be
/// 1–8 ASCII letters or digits. No whitespace is trimmed: a value with a space is not a tag.
pub fn normalize_locale_tag(tag: &str) -> LocaleTag {
    if tag.is_empty() || tag.len() > MAX_LOCALE_TAG_LEN || !tag.is_ascii() {
        return LocaleTag::NotATag;
    }
    let body = tag.split(['.', '@']).next().unwrap_or("");
    let mut parts = body.split(['-', '_']);
    let language = parts.next().unwrap_or("");
    let language_ok =
        (2..=8).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_alphabetic());
    let rest_ok = parts.all(|part| {
        (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    if !language_ok || !rest_ok {
        return LocaleTag::NotATag;
    }
    match language.to_ascii_lowercase().as_str() {
        "ja" => LocaleTag::Japanese,
        "en" => LocaleTag::English,
        // POSIX spells "no locale" this way (the single letter `C` is already too short).
        "posix" => LocaleTag::NotATag,
        _ => LocaleTag::OtherLanguage,
    }
}

impl AppSettingsV1 {
    /// Clamp out-of-range values instead of failing (RFC 008 §11:
    /// "Invalid settings file falls back safely").
    ///
    /// `schema_version` is set to the program's version **in memory only**: the file's version is
    /// decided by `SettingsStore::save`, which never lowers it (RFC 031 § 3.3).
    pub fn sanitized(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.viewer.default_scale = self.viewer.default_scale.clamp(0.2, 5.0);
        self.viewer.zoom_overlay_scale = self.viewer.zoom_overlay_scale.clamp(0.2, 8.0);
        if let Some(alpha) = self.viewer.zoom_overlay_alpha {
            self.viewer.zoom_overlay_alpha = Some(alpha.clamp(0.0, 1.0));
        }
        if let PagesPerRowPreference::Fixed(n) = self.viewer.pages_per_row {
            self.viewer.pages_per_row = PagesPerRowPreference::Fixed(n.clamp(1, 24));
        }
        self
    }
}

#[cfg(test)]
mod tests;
