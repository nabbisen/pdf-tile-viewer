use std::path::{Path, PathBuf};

use domain::settings::{AppSettingsV1, PagesPerRowPreference};
use serde_json::{Value, json};

use crate::settings_service::{
    MAX_DAMAGED_BACKUPS, SettingsLoadOutcome, SettingsStore, move_aside, write_atomic,
};

/// A fresh, empty folder per test (the process id and the tag keep parallel tests apart).
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ptv-settings-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn temp_settings_path(tag: &str) -> PathBuf {
    temp_dir(tag).join("settings.json")
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn backups(dir: &Path) -> Vec<String> {
    names(dir)
        .into_iter()
        .filter(|n| n.starts_with("settings.corrupt-"))
        .collect()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

// ── load outcomes (RFC 031 § 3.1) ─────────────────────────────────────────────

#[test]
fn missing_file_yields_defaults() {
    let store = SettingsStore::at_path(temp_settings_path("missing"));
    let load = store.load();
    assert_eq!(load.settings, AppSettingsV1::default());
    assert_eq!(load.outcome, SettingsLoadOutcome::DefaultsMissingFile);
    assert!(!load.locale_unrecognised);
}

#[test]
fn no_config_directory_yields_defaults_and_cannot_save() {
    let store = SettingsStore { path: None };
    let load = store.load();
    assert_eq!(load.outcome, SettingsLoadOutcome::DefaultsNoConfigDir);
    assert!(store.save(&AppSettingsV1::default()).is_err());
}

#[test]
fn save_then_load_round_trips() {
    let store = SettingsStore::at_path(temp_settings_path("roundtrip"));
    let mut settings = AppSettingsV1::default();
    settings.viewer.default_scale = 1.5;
    settings.ui.locale = Some("ja".to_string());
    store.save(&settings).unwrap();

    let load = store.load();
    assert_eq!(load.outcome, SettingsLoadOutcome::Loaded);
    assert_eq!(load.settings.viewer.default_scale, 1.5);
    assert_eq!(load.settings.ui.locale.as_deref(), Some("ja"));
}

#[test]
fn out_of_range_values_are_sanitized_on_load() {
    let path = temp_settings_path("sanitize");
    std::fs::write(
        &path,
        r#"{ "schema_version": 1, "viewer": { "default_scale": 99.0 } }"#,
    )
    .unwrap();
    let load = SettingsStore::at_path(path).load();
    assert_eq!(load.outcome, SettingsLoadOutcome::Loaded);
    assert_eq!(load.settings.viewer.default_scale, 5.0); // clamped to ViewerScale MAX
}

#[test]
fn unknown_and_missing_fields_fall_back_per_field() {
    // serde(default) everywhere: forward/backward compatible settings.
    let path = temp_settings_path("partial");
    std::fs::write(&path, r#"{ "schema_version": 1, "future_field": true }"#).unwrap();
    let load = SettingsStore::at_path(path).load();
    assert_eq!(load.outcome, SettingsLoadOutcome::Loaded);
    assert_eq!(load.settings, AppSettingsV1::default());
}

#[test]
fn garbage_empty_and_wrong_shape_files_are_damaged_and_kept() {
    // RFC 008 §11: invalid settings never block startup. RFC 031 § 3.1: and the file is kept.
    for (tag, content) in [
        ("garbage", "{ this is not json".to_string()),
        ("empty", String::new()),
        ("array", "[1, 2, 3]".to_string()),
        ("scalar", "42".to_string()),
        (
            "wrong-shape",
            r#"{ "viewer": "not an object" }"#.to_string(),
        ),
        (
            "wrong-field-type",
            r#"{ "viewer": { "default_scale": "big" } }"#.to_string(),
        ),
        ("bad-version", r#"{ "schema_version": "two" }"#.to_string()),
    ] {
        let path = temp_settings_path(&format!("damaged-{tag}"));
        std::fs::write(&path, &content).unwrap();
        let load = SettingsStore::at_path(path.clone()).load();
        assert_eq!(load.settings, AppSettingsV1::default(), "{tag}");
        assert_eq!(
            load.outcome,
            SettingsLoadOutcome::DefaultsAfterBackup,
            "{tag}"
        );
        assert!(!path.exists(), "{tag}: the damaged file must be moved away");
        let dir = path.parent().unwrap();
        let kept = backups(dir);
        assert_eq!(kept.len(), 1, "{tag}: {kept:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join(&kept[0])).unwrap(),
            content,
            "{tag}: the backup holds the original bytes"
        );
    }
}

#[test]
fn a_file_that_is_not_utf8_is_damaged() {
    let path = temp_settings_path("not-utf8");
    std::fs::write(&path, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let load = SettingsStore::at_path(path.clone()).load();
    assert_eq!(load.outcome, SettingsLoadOutcome::DefaultsAfterBackup);
    assert_eq!(backups(path.parent().unwrap()).len(), 1);
}

#[test]
fn a_newer_schema_is_loaded_as_it_is_and_reported() {
    let path = temp_settings_path("newer");
    std::fs::write(
        &path,
        r#"{ "schema_version": 2, "viewer": { "default_scale": 1.5, "future": 1 } }"#,
    )
    .unwrap();
    let load = SettingsStore::at_path(path.clone()).load();
    assert_eq!(load.outcome, SettingsLoadOutcome::NewerSchema);
    assert_eq!(load.settings.viewer.default_scale, 1.5);
    // loading changes nothing on disk
    assert!(path.is_file());
    assert!(backups(path.parent().unwrap()).is_empty());
}

#[test]
fn an_unrecognisable_locale_is_flagged_independently_of_the_outcome() {
    let flagged = |locale: &str, tag: &str| {
        let path = temp_settings_path(tag);
        std::fs::write(
            &path,
            json!({ "schema_version": 1, "ui": { "locale": locale } }).to_string(),
        )
        .unwrap();
        SettingsStore::at_path(path).load()
    };
    for value in ["", "123", "ja JP", "POSIX"] {
        let load = flagged(value, "loc-bad");
        assert!(load.locale_unrecognised, "{value:?}");
        assert_eq!(load.outcome, SettingsLoadOutcome::Loaded, "{value:?}");
        // the value itself is left alone (the file is not rewritten by a load)
        assert_eq!(load.settings.ui.locale.as_deref(), Some(value));
    }
    for value in ["ja", "ja_JP.UTF-8", "en-GB", "fr", "zh-CN"] {
        assert!(!flagged(value, "loc-ok").locale_unrecognised, "{value:?}");
    }
    // unset is not "unrecognised"
    let store = SettingsStore::at_path(temp_settings_path("loc-unset"));
    store.save(&AppSettingsV1::default()).unwrap();
    assert!(!store.load().locale_unrecognised);
}

// ── bounded backups (RFC 031 § 3.2) ───────────────────────────────────────────

#[test]
fn damaged_files_in_a_row_make_distinct_backups_and_the_fourth_deletes_the_oldest() {
    let dir = temp_dir("backups-bound");
    let path = dir.join("settings.json");
    for (seconds, content) in [
        (1000, "one"),
        (1001, "two"),
        (1002, "three"),
        (1003, "four"),
    ] {
        std::fs::write(&path, content).unwrap();
        move_aside(&path, seconds).unwrap();
        assert!(!path.exists());
    }
    assert_eq!(MAX_DAMAGED_BACKUPS, 3);
    assert_eq!(
        backups(&dir),
        [
            "settings.corrupt-1001.json",
            "settings.corrupt-1002.json",
            "settings.corrupt-1003.json"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("settings.corrupt-1001.json")).unwrap(),
        "two"
    );
}

#[test]
fn a_collision_in_the_same_second_never_overwrites() {
    let dir = temp_dir("backups-collision");
    let path = dir.join("settings.json");
    for content in ["a", "b", "c"] {
        std::fs::write(&path, content).unwrap();
        move_aside(&path, 5000).unwrap();
    }
    assert_eq!(
        backups(&dir),
        [
            "settings.corrupt-5000-1.json",
            "settings.corrupt-5000-2.json",
            "settings.corrupt-5000.json"
        ]
    );
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("settings.corrupt-5000.json"), "a");
    assert_eq!(read("settings.corrupt-5000-1.json"), "b");
    assert_eq!(read("settings.corrupt-5000-2.json"), "c");
}

#[test]
fn the_newest_by_time_survive_and_other_files_are_never_deleted() {
    let dir = temp_dir("backups-order");
    let path = dir.join("settings.json");
    // names that are not ours stay, even if they look similar
    for foreign in [
        "settings.corrupt-abc.json",
        "settings.corrupt-.json",
        "settings.json.bak",
        "notes.txt",
    ] {
        std::fs::write(dir.join(foreign), "x").unwrap();
    }
    for seconds in [9, 10, 100, 11] {
        std::fs::write(&path, seconds.to_string()).unwrap();
        move_aside(&path, seconds).unwrap();
    }
    // numeric, not alphabetical: 100 > 11 > 10 > 9
    assert_eq!(
        backups(&dir),
        [
            "settings.corrupt-.json",
            "settings.corrupt-10.json",
            "settings.corrupt-100.json",
            "settings.corrupt-11.json",
            "settings.corrupt-abc.json",
        ]
    );
    for foreign in ["settings.json.bak", "notes.txt"] {
        assert!(dir.join(foreign).is_file(), "{foreign}");
    }
}

#[test]
fn the_backup_just_made_is_kept_even_if_the_clock_went_backwards() {
    let dir = temp_dir("backups-clock");
    let path = dir.join("settings.json");
    for seconds in [3000, 3001, 3002] {
        std::fs::write(&path, "old").unwrap();
        move_aside(&path, seconds).unwrap();
    }
    std::fs::write(&path, "the new damaged file").unwrap();
    let kept = move_aside(&path, 1).unwrap();
    assert_eq!(
        std::fs::read_to_string(&kept).unwrap(),
        "the new damaged file"
    );
    assert_eq!(backups(&dir).len(), MAX_DAMAGED_BACKUPS);
    assert!(!dir.join("settings.corrupt-3000.json").exists());
}

#[test]
fn load_of_a_damaged_file_three_times_keeps_three_backups() {
    let dir = temp_dir("backups-load");
    let path = dir.join("settings.json");
    let store = SettingsStore::at_path(path.clone());
    for _ in 0..3 {
        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(
            store.load().outcome,
            SettingsLoadOutcome::DefaultsAfterBackup
        );
    }
    assert_eq!(backups(&dir).len(), 3);
}

// ── merge-preserving save (RFC 031 § 3.3) ─────────────────────────────────────

#[test]
fn a_newer_schema_file_round_trips_with_its_unknown_keys_and_version() {
    let path = temp_settings_path("newer-roundtrip");
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&json!({
            "schema_version": 2,
            "future_top_level": { "a": [1, 2, 3] },
            "viewer": { "default_scale": 1.0, "future_nested": "keep me" },
            "window": { "width": 1000 },
            "ui": { "locale": "ja", "theme": "dark" }
        }))
        .unwrap(),
    )
    .unwrap();
    let store = SettingsStore::at_path(path.clone());
    let mut load = store.load();
    assert_eq!(load.outcome, SettingsLoadOutcome::NewerSchema);
    load.settings.viewer.default_scale = 2.0; // the user changes one control
    store.save(&load.settings).unwrap();

    let saved = read_json(&path);
    assert_eq!(saved["schema_version"], json!(2), "never lowered");
    assert_eq!(saved["future_top_level"], json!({ "a": [1, 2, 3] }));
    assert_eq!(saved["viewer"]["future_nested"], json!("keep me"));
    assert_eq!(saved["viewer"]["default_scale"], json!(2.0));
    assert_eq!(saved["ui"]["theme"], json!("dark"));
    assert_eq!(saved["ui"]["locale"], json!("ja"));
    assert_eq!(saved["window"]["width"], json!(1000));
    // and the next start still says "newer"
    assert_eq!(store.load().outcome, SettingsLoadOutcome::NewerSchema);
}

#[test]
fn a_current_file_keeps_unknown_keys_too() {
    let path = temp_settings_path("unknown-current");
    std::fs::write(
        &path,
        r#"{ "schema_version": 1, "hand_written": true, "privacy": { "x": 1 } }"#,
    )
    .unwrap();
    let store = SettingsStore::at_path(path.clone());
    let load = store.load();
    store.save(&load.settings).unwrap();
    let saved = read_json(&path);
    assert_eq!(saved["hand_written"], json!(true));
    assert_eq!(saved["privacy"]["x"], json!(1));
    assert_eq!(saved["schema_version"], json!(1));
}

#[test]
fn the_version_is_never_lowered_and_a_first_save_writes_the_current_one() {
    let path = temp_settings_path("version");
    let store = SettingsStore::at_path(path.clone());
    store.save(&AppSettingsV1::default()).unwrap();
    assert_eq!(read_json(&path)["schema_version"], json!(1));

    std::fs::write(&path, r#"{ "schema_version": 7 }"#).unwrap();
    store.save(&AppSettingsV1::default()).unwrap();
    assert_eq!(read_json(&path)["schema_version"], json!(7));
}

#[test]
fn known_keys_always_come_from_the_struct() {
    // A value the user deleted by hand, or one that has the wrong shape, is replaced, not kept.
    let path = temp_settings_path("known-wins");
    std::fs::write(
        &path,
        r#"{ "schema_version": 1, "viewer": { "default_scale": 4.0 }, "window": "garbage" }"#,
    )
    .unwrap();
    let store = SettingsStore::at_path(path.clone());
    let mut settings = AppSettingsV1::default();
    settings.viewer.default_scale = 1.25;
    store.save(&settings).unwrap();
    let saved = read_json(&path);
    assert_eq!(saved["viewer"]["default_scale"], json!(1.25));
    assert_eq!(saved["window"]["maximized"], json!(false));
    assert_eq!(store.load().outcome, SettingsLoadOutcome::Loaded);
}

#[test]
fn switching_columns_from_fixed_to_auto_leaves_no_stale_value() {
    let path = temp_settings_path("pages-per-row");
    let store = SettingsStore::at_path(path.clone());
    let mut settings = AppSettingsV1::default();
    settings.viewer.pages_per_row = PagesPerRowPreference::Fixed(3);
    store.save(&settings).unwrap();
    assert_eq!(
        read_json(&path)["viewer"]["pages_per_row"],
        json!({ "mode": "fixed", "value": 3 })
    );
    settings.viewer.pages_per_row = PagesPerRowPreference::Auto;
    store.save(&settings).unwrap();
    assert_eq!(
        read_json(&path)["viewer"]["pages_per_row"],
        json!({ "mode": "auto" })
    );
}

#[test]
fn a_file_that_does_not_parse_at_save_time_is_moved_aside_first() {
    let dir = temp_dir("save-damaged");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{ edited by hand and broken").unwrap();
    let store = SettingsStore::at_path(path.clone());
    let mut settings = AppSettingsV1::default();
    settings.viewer.default_scale = 1.75;
    store.save(&settings).unwrap();

    let kept = backups(&dir);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join(&kept[0])).unwrap(),
        "{ edited by hand and broken"
    );
    assert_eq!(store.load().settings.viewer.default_scale, 1.75);
}

#[test]
fn save_creates_the_config_directory() {
    let dir = temp_dir("save-mkdir");
    let path = dir.join("a").join("b").join("settings.json");
    SettingsStore::at_path(path.clone())
        .save(&AppSettingsV1::default())
        .unwrap();
    assert!(path.is_file());
}

#[cfg(unix)]
#[test]
fn the_saved_file_and_its_replacement_are_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let path = temp_settings_path("mode");
    // an old file with wide-open permissions is replaced by an owner-only one
    std::fs::write(&path, r#"{ "schema_version": 1 }"#).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let store = SettingsStore::at_path(path.clone());
    store.save(&AppSettingsV1::default()).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    store.save(&AppSettingsV1::default()).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn a_successful_save_leaves_no_temp_file() {
    let path = temp_settings_path("no-temp");
    let store = SettingsStore::at_path(path.clone());
    store.save(&AppSettingsV1::default()).unwrap();
    store.save(&AppSettingsV1::default()).unwrap();
    assert_eq!(names(path.parent().unwrap()), ["settings.json"]);
}

#[test]
fn a_failed_replace_removes_the_temp_file_and_leaves_the_target() {
    // Make the final rename fail: the target is a non-empty directory.
    let dir = temp_dir("write-atomic-fails");
    let target = dir.join("settings.json");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("inside"), "x").unwrap();
    assert!(write_atomic(&target, b"{}").is_err());
    assert_eq!(names(&dir), ["settings.json"]);
    assert!(target.join("inside").is_file());
}

#[cfg(unix)]
#[test]
fn save_into_a_read_only_folder_fails_and_the_old_file_is_intact() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp_dir("read-only");
    let path = dir.join("settings.json");
    let original = r#"{ "schema_version": 1, "ui": { "locale": "ja" } }"#;
    std::fs::write(&path, original).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    // A privileged user can write anyway; the property is not testable there.
    let probe = dir.join("probe");
    if std::fs::write(&probe, "x").is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: the folder is writable although read-only (privileged user)");
        return;
    }
    let store = SettingsStore::at_path(path.clone());
    let mut settings = AppSettingsV1::default();
    settings.viewer.default_scale = 2.0;
    let result = store.save(&settings);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(names(&dir), ["settings.json"], "no temp file survives");
}

#[test]
fn floats_are_written_as_people_write_them() {
    // `f32` values must not be widened to `f64` on the way into the merged document.
    let path = temp_settings_path("floats");
    let store = SettingsStore::at_path(path.clone());
    let mut settings = AppSettingsV1::default();
    settings.viewer.default_scale = 1.2;
    store.save(&settings).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"default_scale\": 1.2,"), "{text}");
    assert!(text.contains("\"zoom_overlay_scale\": 2.7"), "{text}");
    assert_eq!(store.load().settings.viewer.default_scale, 1.2);
}

#[test]
fn an_old_persist_recent_files_key_survives_a_save_and_switches_nothing_on() {
    // RFC 032 § 5.1, § 9b.1: a `true` written by hand under the old name must not start the saving
    // of paths, and the merge on save must not drop it (it is not a field of the program any more).
    let path = temp_settings_path("old-persist-key");
    std::fs::write(
        &path,
        r#"{"schema_version":1,"privacy":{"persist_recent_files":true,"show_full_path_in_title":true}}"#,
    )
    .unwrap();
    let store = SettingsStore::at_path(path.clone());
    let load = store.load();
    assert_eq!(load.outcome, SettingsLoadOutcome::Loaded);
    assert!(
        !load.settings.privacy.remember_recent_files,
        "the new switch is off"
    );
    assert!(
        load.settings.privacy.show_full_path_in_title,
        "the neighbours are read as before"
    );
    store.save(&load.settings).unwrap();
    let after = read_json(&path);
    assert_eq!(
        after["privacy"]["persist_recent_files"],
        json!(true),
        "kept in the file"
    );
    assert_eq!(after["privacy"]["remember_recent_files"], json!(false));
    assert!(!store.load().settings.privacy.remember_recent_files);
}

#[test]
fn the_new_switch_is_off_in_a_file_that_does_not_have_it_and_round_trips() {
    let path = temp_settings_path("remember-key");
    let store = SettingsStore::at_path(path.clone());
    assert!(!store.load().settings.privacy.remember_recent_files);
    let mut settings = AppSettingsV1::default();
    settings.privacy.remember_recent_files = true;
    store.save(&settings).unwrap();
    assert!(store.load().settings.privacy.remember_recent_files);
    assert_eq!(
        read_json(&path)["privacy"]["remember_recent_files"],
        json!(true)
    );
}
