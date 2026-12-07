use std::path::{Path, PathBuf};

use domain::settings::change::SettingsLocale;
use domain::settings::{AppSettingsV1, PagesPerRowPreference};
use serde_json::{Value, json};

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ptv-apply-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn session_settings() -> AppSettingsV1 {
    let mut s = AppSettingsV1::default();
    s.viewer.default_scale = 1.5;
    s
}

#[test]
fn a_language_change_is_written_and_returned() {
    let path = temp_dir("lang").join("settings.json");
    let store = SettingsStore::at_path(path.clone());
    let done = apply_change(
        &store,
        &session_settings(),
        SettingsChange::SetLocale(Some(SettingsLocale::Japanese)),
    );
    assert_eq!(done.next.ui.locale.as_deref(), Some("ja"));
    assert!(!done.save_failed && !done.damaged);
    assert_eq!(read_json(&path)["ui"]["locale"], json!("ja"));
    assert_eq!(store.load().settings.ui.locale.as_deref(), Some("ja"));
}

#[test]
fn the_file_is_the_base_not_the_session() {
    // The viewer saved scale 2.0 to the file; the session value is older.
    let path = temp_dir("base").join("settings.json");
    let store = SettingsStore::at_path(path.clone());
    let mut on_disk = AppSettingsV1::default();
    on_disk.viewer.default_scale = 2.0;
    on_disk.viewer.pages_per_row = PagesPerRowPreference::Fixed(4);
    store.save(&on_disk).unwrap();

    let done = apply_change(
        &store,
        &session_settings(),
        SettingsChange::SetFullPathInTitle(true),
    );
    assert_eq!(done.next.viewer.default_scale, 2.0);
    assert_eq!(
        done.next.viewer.pages_per_row,
        PagesPerRowPreference::Fixed(4)
    );
    assert!(done.next.privacy.show_full_path_in_title);
    assert_eq!(
        read_json(&path)["privacy"]["show_full_path_in_title"],
        json!(true)
    );
}

#[test]
fn a_change_keeps_unknown_keys_in_the_file() {
    let path = temp_dir("unknown").join("settings.json");
    std::fs::write(
        &path,
        r#"{"schema_version":1,"future":{"a":1},"ui":{"locale":"en","extra":true}}"#,
    )
    .unwrap();
    let store = SettingsStore::at_path(path.clone());
    apply_change(
        &store,
        &AppSettingsV1::default(),
        SettingsChange::SetLocale(Some(SettingsLocale::Japanese)),
    );
    let file = read_json(&path);
    assert_eq!(file["future"], json!({"a": 1}));
    assert_eq!(file["ui"]["extra"], json!(true));
    assert_eq!(file["ui"]["locale"], json!("ja"));
}

#[test]
fn reset_defaults_what_the_program_knows_and_keeps_the_rest_on_disk() {
    let path = temp_dir("reset").join("settings.json");
    let store = SettingsStore::at_path(path.clone());
    let mut busy = AppSettingsV1::default();
    busy.ui.locale = Some("ja".into());
    busy.viewer.default_scale = 1.6;
    busy.viewer.show_page_numbers = true;
    busy.privacy.show_full_path_in_title = true;
    busy.window.width = Some(1280);
    busy.window.height = Some(720);
    store.save(&busy).unwrap();
    // an unknown key written by hand, after the app's own save
    let mut raw = read_json(&path);
    raw["future_key"] = json!("keep me");
    std::fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();

    let done = apply_change(&store, &busy, SettingsChange::ResetAll);

    assert_eq!(done.next.ui.locale, None);
    assert_eq!(done.next.viewer.default_scale, 1.0);
    assert!(!done.next.viewer.show_page_numbers);
    assert!(!done.next.privacy.show_full_path_in_title);
    assert_eq!(done.next.window.width, Some(1280));
    assert_eq!(done.next.window.height, Some(720));
    let file = read_json(&path);
    assert_eq!(file["future_key"], json!("keep me"));
    assert_eq!(file["ui"]["locale"], Value::Null);
    assert_eq!(file["viewer"]["default_scale"], json!(1.0));
    assert_eq!(file["window"]["width"], json!(1280));
}

#[test]
fn a_missing_file_starts_from_the_session_and_is_created() {
    let path = temp_dir("missing").join("settings.json");
    let store = SettingsStore::at_path(path.clone());
    let done = apply_change(
        &store,
        &session_settings(),
        SettingsChange::SetLocale(Some(SettingsLocale::English)),
    );
    assert_eq!(
        done.next.viewer.default_scale, 1.5,
        "the session's scale stays"
    );
    assert!(path.exists());
}

#[test]
fn a_file_that_is_damaged_now_is_kept_and_reported() {
    let dir = temp_dir("damaged");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{ not json").unwrap();
    let store = SettingsStore::at_path(path.clone());
    let done = apply_change(
        &store,
        &session_settings(),
        SettingsChange::SetFullPathInTitle(true),
    );
    assert!(done.damaged);
    assert!(!done.save_failed);
    assert_eq!(done.next.viewer.default_scale, 1.5);
    let kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("settings.corrupt-"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join(&kept[0])).unwrap(),
        "{ not json"
    );
}

#[test]
fn a_failed_save_still_leaves_the_change_in_effect() {
    // The settings folder is a plain file: the folder can never be created, on any platform.
    let dir = temp_dir("fail");
    let blocker = dir.join("not-a-folder");
    std::fs::write(&blocker, "x").unwrap();
    let store = SettingsStore::at_path(blocker.join("settings.json"));
    let done = apply_change(
        &store,
        &session_settings(),
        SettingsChange::SetLocale(Some(SettingsLocale::Japanese)),
    );
    assert!(done.save_failed);
    assert_eq!(done.next.ui.locale.as_deref(), Some("ja"));
    assert_eq!(done.next.viewer.default_scale, 1.5);
}

#[test]
fn the_session_is_the_base_when_the_file_cannot_give_settings() {
    use SettingsLoadOutcome::*;
    let session = session_settings();
    let from_file = AppSettingsV1::default();
    for outcome in [
        DefaultsMissingFile,
        DefaultsAfterBackup,
        DefaultsNoConfigDir,
    ] {
        assert_eq!(
            base_settings(outcome, from_file.clone(), &session),
            session,
            "{outcome:?}"
        );
    }
    let mut file = AppSettingsV1::default();
    file.viewer.default_scale = 2.5;
    for outcome in [Loaded, NewerSchema] {
        assert_eq!(
            base_settings(outcome, file.clone(), &session),
            file,
            "{outcome:?}"
        );
    }
}
