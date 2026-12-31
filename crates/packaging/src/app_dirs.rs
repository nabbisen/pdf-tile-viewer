//! App-specific directories (RFC 008 §7: settings live in the platform
//! config dir, not next to the executable).

use std::path::PathBuf;

pub const APP_DIR_NAME: &str = "pdf-tile-viewer";

/// `<config_dir>/pdf-tile-viewer`
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(APP_DIR_NAME))
}

/// `<config_dir>/pdf-tile-viewer/settings.json`
pub fn settings_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.json"))
}

/// `<data_local_dir>/pdf-tile-viewer` — the per-machine data directory (Linux `~/.local/share`,
/// Windows Local AppData, macOS `~/Library/Application Support`). **Not** the config directory:
/// that is where dotfiles are kept and published and, on Windows, the Roaming profile that is copied
/// to other machines (RFC 032 § 5.3, § 9b.2). Data about the user's documents belongs here.
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join(APP_DIR_NAME))
}

/// `<data_dir>/recent_files.json` — the saved list of recently opened files, written only when the
/// user has switched it on (RFC 032).
pub fn recent_files_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("recent_files.json"))
}

/// `<cache_dir>/pdf-tile-viewer` — reserved for extracted PDFium
/// (RFC 003 Stage 3) and future render caches.
pub fn cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join(APP_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recent_files_file_is_under_the_data_directory() {
        let (Some(file), Some(data)) = (recent_files_file(), data_dir()) else {
            return; // no home directory (a bare CI container): nothing to locate
        };
        assert!(file.starts_with(&data));
        assert_eq!(file.file_name().unwrap(), "recent_files.json");
    }

    /// Linux (`~/.local/share` against `~/.config`) and Windows (Local against Roaming) keep the two
    /// apart, and the file must never be in the config directory. macOS has one folder for both
    /// (`~/Library/Application Support`): there the two are the same directory by the platform's own
    /// rule, which is not a dotfile or roaming location; the test below says so instead of skipping
    /// silently.
    #[test]
    fn the_recent_files_file_is_never_under_the_config_directory() {
        let (Some(file), Some(config)) = (recent_files_file(), config_dir()) else {
            return;
        };
        if cfg!(target_os = "macos") {
            assert_eq!(
                data_dir(),
                Some(config),
                "macOS: one Application Support folder"
            );
        } else {
            assert!(!file.starts_with(&config), "{file:?} is under {config:?}");
        }
    }

    /// The function takes the data directory and nothing else: no path of the config directory.
    #[test]
    fn the_recent_files_function_names_the_data_directory_only() {
        let source = include_str!("app_dirs.rs");
        let body = source
            .split("pub fn recent_files_file()")
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .expect("the function");
        assert!(body.contains("data_dir()"));
        assert!(!body.contains("config_dir"));
    }
}
