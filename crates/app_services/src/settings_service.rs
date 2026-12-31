//! Settings persistence (RFC 008 §10–§11, RFC 031).
//!
//! JSON file under the platform config dir. Failure policy: a missing file yields defaults; a file
//! that cannot be read as settings is **moved aside** (never overwritten, at most three kept) and
//! replaced by defaults — the app never refuses to start over settings, and the caller is told
//! (see [`SettingsLoadOutcome`]). A save merges into the file, so keys this program does not know
//! survive, and replaces the file only after the new bytes are on disk. All loaded values pass
//! through `AppSettingsV1::sanitized()`.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use domain::settings::{AppSettingsV1, LocaleTag, SETTINGS_SCHEMA_VERSION, normalize_locale_tag};
use serde_json::Value;

/// How the settings were obtained (RFC 031 § 3.1): what the app must tell the user about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsLoadOutcome {
    /// The file was read.
    Loaded,
    /// There is no file yet (first start): defaults, nothing to say.
    DefaultsMissingFile,
    /// The file could not be read as settings; it was moved aside and defaults are in use.
    DefaultsAfterBackup,
    /// The file was written by a newer version (`schema_version` above this program's). It is used
    /// as it is and kept intact until the user changes a setting.
    NewerSchema,
    /// The platform has no config directory: defaults, and nothing can be saved.
    DefaultsNoConfigDir,
}

/// The result of [`SettingsStore::load`].
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsLoad {
    pub settings: AppSettingsV1,
    pub outcome: SettingsLoadOutcome,
    /// `ui.locale` is set to something that is not a language tag (RFC 031 § 3.4). The value is
    /// left in the file; the app treats it as unset and says so once. Independent of `outcome`.
    pub locale_unrecognised: bool,
}

impl SettingsLoad {
    fn defaults(outcome: SettingsLoadOutcome) -> Self {
        SettingsLoad {
            settings: AppSettingsV1::default(),
            outcome,
            locale_unrecognised: false,
        }
    }
}

/// How many moved-aside damaged files are kept (RFC 031 § 3.2).
pub const MAX_DAMAGED_BACKUPS: usize = 3;

const BACKUP_PREFIX: &str = "settings.corrupt-";
const BACKUP_SUFFIX: &str = ".json";

/// Paths inside the settings that are one value, not a section: replaced as a whole on save, so
/// that switching `{"mode":"fixed","value":3}` to `{"mode":"auto"}` leaves no stale `value`.
const LEAF_PATHS: &[&str] = &["viewer.pages_per_row"];

#[derive(Clone, Debug)]
pub struct SettingsStore {
    path: Option<PathBuf>,
}

impl SettingsStore {
    /// Store at the platform default location
    /// (`<config_dir>/pdf-tile-viewer/settings.json`).
    pub fn at_default_location() -> Self {
        SettingsStore {
            path: packaging::app_dirs::settings_file(),
        }
    }

    /// Store at an explicit path (tests, portable mode).
    pub fn at_path(path: PathBuf) -> Self {
        SettingsStore { path: Some(path) }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Load settings, never failing (RFC 008 §11). A file that cannot be read, is not JSON, is not
    /// an object, or has a known key of the wrong shape is damaged: it is moved aside and the
    /// defaults are returned with [`SettingsLoadOutcome::DefaultsAfterBackup`].
    pub fn load(&self) -> SettingsLoad {
        let Some(path) = &self.path else {
            return SettingsLoad::defaults(SettingsLoadOutcome::DefaultsNoConfigDir);
        };
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return SettingsLoad::defaults(SettingsLoadOutcome::DefaultsMissingFile);
            }
            Err(_) => return self.damaged(path),
        };
        let parsed = serde_json::from_str::<Value>(&raw)
            .ok()
            .filter(Value::is_object)
            .and_then(|value| serde_json::from_value::<AppSettingsV1>(value).ok());
        let Some(parsed) = parsed else {
            return self.damaged(path);
        };
        let newer = parsed.schema_version > SETTINGS_SCHEMA_VERSION;
        let settings = parsed.sanitized();
        let locale_unrecognised = settings
            .ui
            .locale
            .as_deref()
            .is_some_and(|tag| normalize_locale_tag(tag) == LocaleTag::NotATag);
        SettingsLoad {
            settings,
            outcome: if newer {
                SettingsLoadOutcome::NewerSchema
            } else {
                SettingsLoadOutcome::Loaded
            },
            locale_unrecognised,
        }
    }

    fn damaged(&self, path: &Path) -> SettingsLoad {
        // If the move fails the file stays where it is, untouched; the defaults are still used and
        // the next save will try again and report its own failure.
        let _ = move_aside(path, unix_seconds());
        SettingsLoad::defaults(SettingsLoadOutcome::DefaultsAfterBackup)
    }

    /// Persist settings (RFC 031 § 3.3): merge into the existing file, then replace it atomically.
    ///
    /// - Every key of `settings` is written; keys the program does not know stay as they are, at
    ///   every nesting level.
    /// - `schema_version` becomes the larger of the file's and the program's; it is never lowered.
    /// - A file that cannot be read as a JSON object is moved aside first (as in [`Self::load`]).
    /// - The new bytes go to a temp file in the same folder (owner-only on Unix), are synced, then
    ///   renamed over the target. On any error the temp file is removed and the old file is intact.
    pub fn save(&self, settings: &AppSettingsV1) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no config directory available",
            ));
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }

        let mut merged = match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(value @ Value::Object(_)) => value,
                _ => {
                    move_aside(path, unix_seconds())?;
                    Value::Object(Default::default())
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Object(Default::default()),
            Err(_) => {
                move_aside(path, unix_seconds())?;
                Value::Object(Default::default())
            }
        };

        let file_version = merged.get("schema_version").and_then(Value::as_u64);
        // Through text, not `to_value`: the latter widens an `f32` to `f64` (1.2 would be written as
        // 1.2000000476837158); the text form is the shortest one that reads back as the same `f32`.
        let known = serde_json::to_string(&settings.clone().sanitized())
            .and_then(|text| serde_json::from_str::<Value>(&text))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        merge_known(&mut merged, known, "");
        let version = file_version
            .unwrap_or(0)
            .max(u64::from(settings.schema_version))
            .max(u64::from(SETTINGS_SCHEMA_VERSION));
        merged["schema_version"] = Value::from(version);

        let json = serde_json::to_string_pretty(&merged)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        write_atomic(path, json.as_bytes())
    }
}

/// Write every key of `known` into `target`: objects are merged key by key (so unknown keys in
/// `target` stay), everything else — including the [`LEAF_PATHS`] — replaces what is there.
fn merge_known(target: &mut Value, known: Value, path: &str) {
    match (target, known) {
        (Value::Object(into), Value::Object(from)) if !LEAF_PATHS.contains(&path) => {
            for (key, value) in from {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                match into.get_mut(&key) {
                    Some(existing) => merge_known(existing, value, &child),
                    None => {
                        into.insert(key, value);
                    }
                }
            }
        }
        (target, known) => *target = known,
    }
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Move the damaged file next to itself as `settings.corrupt-<seconds>.json` (`-<n>` appended on a
/// collision) without ever overwriting an existing file, then delete the oldest backups beyond
/// [`MAX_DAMAGED_BACKUPS`]. Returns the new path.
fn move_aside(path: &Path, seconds: u64) -> std::io::Result<PathBuf> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut counter = 0u32;
    let target = loop {
        let name = if counter == 0 {
            format!("{BACKUP_PREFIX}{seconds}{BACKUP_SUFFIX}")
        } else {
            format!("{BACKUP_PREFIX}{seconds}-{counter}{BACKUP_SUFFIX}")
        };
        let candidate = dir.join(name);
        // `create_new` reserves the name atomically; the rename then replaces the empty placeholder.
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && counter < 10_000 => {
                counter += 1;
            }
            Err(e) => return Err(e),
        }
    };
    if let Err(e) = std::fs::rename(path, &target) {
        let _ = std::fs::remove_file(&target);
        return Err(e);
    }
    prune_backups(dir, &target);
    Ok(target)
}

/// `(seconds, counter)` of a backup file name, `None` for any other name (never touched).
fn backup_order(name: &str) -> Option<(u64, u32)> {
    let middle = name
        .strip_prefix(BACKUP_PREFIX)?
        .strip_suffix(BACKUP_SUFFIX)?;
    match middle.split_once('-') {
        None => Some((middle.parse().ok()?, 0)),
        Some((seconds, counter)) => Some((seconds.parse().ok()?, counter.parse().ok()?)),
    }
}

/// Keep the newest [`MAX_DAMAGED_BACKUPS`] backups. The one just made (`keep`) always stays, even
/// if the clock went backwards and its name sorts oldest.
fn prune_backups(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut others: Vec<((u64, u32), PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let order = backup_order(path.file_name()?.to_str()?)?;
            (path != keep).then_some((order, path))
        })
        .collect();
    others.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    for (_, old) in others.into_iter().skip(MAX_DAMAGED_BACKUPS - 1) {
        let _ = std::fs::remove_file(old);
    }
}

/// Create `file` exclusively, owner-only on Unix.
pub(crate) fn create_new_private(file: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(file)
}

/// Temp file in the same folder, `sync_all`, `rename` over `path`. The temp file never survives a
/// failure.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let mut attempt = 0u32;
    let (tmp, mut file) = loop {
        let tmp = dir.join(format!(".{stem}.{}-{attempt}.tmp", std::process::id()));
        match create_new_private(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    };
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            std::fs::rename(&tmp, path)
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests;
