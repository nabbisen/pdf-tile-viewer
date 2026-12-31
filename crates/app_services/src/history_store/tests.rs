use std::path::{Path, PathBuf};

use domain::recent_files::{
    MAX_FILE_BYTES, MAX_PATH_TEXT_BYTES, MAX_RECENT_FILES, MAX_STRINGS, RecentFiles,
};
use serde_json::json;

use crate::history_store::{HistoryStore, parse, save_if_on, to_json};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ptv-history-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn list(files: &[&str], folder: Option<&str>) -> RecentFiles {
    RecentFiles {
        version: 1,
        files: files.iter().map(|s| s.to_string()).collect(),
        picker_folder: folder.map(str::to_string),
    }
}

fn store(tag: &str) -> (HistoryStore, PathBuf) {
    let dir = temp_dir(tag);
    (HistoryStore::at_path(dir.join("recent_files.json")), dir)
}

#[test]
fn a_list_and_a_folder_round_trip_in_order() {
    let (store, _dir) = store("round-trip");
    let saved = list(&["/a/1.pdf", "/b/2.pdf", "/c/3 ä.pdf"], Some("/c"));
    store.save(&saved).unwrap();
    assert_eq!(store.load(), saved);
}

#[test]
fn the_file_holds_paths_and_nothing_else() {
    let (store, dir) = store("paths-only");
    store.save(&list(&["/a/1.pdf"], Some("/a"))).unwrap();
    let text = std::fs::read_to_string(dir.join("recent_files.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, ["files", "picker_folder", "version"]);
    assert_eq!(value["files"], json!(["/a/1.pdf"]));
    // no name, page count, time, id, position, query or password
    for word in [
        "name", "page", "time", "id", "position", "query", "password",
    ] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

#[test]
fn no_folder_means_no_key() {
    let (store, dir) = store("no-folder");
    store.save(&list(&["/a.pdf"], None)).unwrap();
    let text = std::fs::read_to_string(dir.join("recent_files.json")).unwrap();
    assert!(!text.contains("picker_folder"), "{text}");
}

#[test]
fn twenty_one_files_in_a_file_are_cut_to_twenty_on_load() {
    let (store, dir) = store("cut");
    let items: Vec<String> = (0..30).map(|i| format!("/d/{i}.pdf")).collect();
    std::fs::write(
        dir.join("recent_files.json"),
        json!({"version": 1, "files": items}).to_string(),
    )
    .unwrap();
    let loaded = store.load();
    assert_eq!(loaded.files.len(), MAX_RECENT_FILES);
    assert_eq!(loaded.files[0], "/d/0.pdf");
}

#[test]
fn duplicates_in_a_file_keep_their_first_place() {
    let p = parse(br#"{"version":1,"files":["/a","/b","/a"]}"#);
    assert_eq!(p.files, ["/a", "/b"]);
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_not_written() {
    use std::os::unix::ffi::OsStrExt as _;
    let bad = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff.pdf"));
    let file = RecentFiles::from_paths([bad, Path::new("/tmp/ok.pdf")], None);
    let (store, _dir) = store("non-utf8");
    store.save(&file).unwrap();
    assert_eq!(store.load().files, ["/tmp/ok.pdf"]);
}

#[test]
fn a_missing_empty_garbage_wrong_version_or_wrong_shape_file_is_an_empty_list() {
    let (store, dir) = store("hostile");
    let file = dir.join("recent_files.json");
    assert_eq!(store.load(), RecentFiles::empty(), "missing");
    let cases: [&[u8]; 12] = [
        b"",
        b"not json at all",
        b"\xff\xfe\x00garbage",
        b"[]",
        b"null",
        br#"{"files":["/a.pdf"]}"#,                // no version
        br#"{"version":2,"files":["/a.pdf"]}"#,    // a version this program does not know
        br#"{"version":"1","files":["/a.pdf"]}"#,  // the version is not a number
        br#"{"version":1,"files":"/a.pdf"}"#,      // files is not a list
        br#"{"version":1,"files":["/a.pdf", 7]}"#, // an item is not a string
        br#"{"version":1,"files":["/a.pdf"],"picker_folder":3}"#, // the folder is not a string
        br#"{"version":1,"files":["/a.pdf"#,       // truncated
    ];
    for bytes in cases {
        std::fs::write(&file, bytes).unwrap();
        assert_eq!(
            store.load(),
            RecentFiles::empty(),
            "{:?}",
            String::from_utf8_lossy(bytes)
        );
        assert_eq!(
            names(&dir),
            ["recent_files.json"],
            "nothing moved aside, nothing made"
        );
    }
}

#[test]
fn unknown_extra_keys_are_ignored() {
    let p = parse(br#"{"version":1,"files":["/a.pdf"],"future":{"x":1},"picker_folder":"/a"}"#);
    assert_eq!(p, list(&["/a.pdf"], Some("/a")));
}

#[test]
fn a_file_over_the_limit_is_empty_without_being_parsed_and_the_next_write_replaces_it() {
    let (store, dir) = store("oversize");
    let file = dir.join("recent_files.json");
    // a valid list followed by blanks up to one byte over the limit
    let mut bytes = br#"{"version":1,"files":["/a.pdf"]}"#.to_vec();
    bytes.resize(MAX_FILE_BYTES + 1, b' ');
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(store.load(), RecentFiles::empty());
    // exactly at the limit it is read
    bytes.truncate(MAX_FILE_BYTES);
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(store.load().files, ["/a.pdf"]);
    // replaced at the next write, no copy anywhere
    std::fs::write(&file, vec![b' '; MAX_FILE_BYTES + 10]).unwrap();
    store.save(&list(&["/new.pdf"], None)).unwrap();
    assert_eq!(store.load().files, ["/new.pdf"]);
    assert_eq!(names(&dir), ["recent_files.json"]);
}

#[test]
fn an_unreadable_file_is_an_empty_list_for_this_run_and_is_replaced_by_the_next_write() {
    // A folder where the file should be: opening works on Unix, reading fails; on Windows opening
    // fails. Either way: empty, no panic.
    let (store, dir) = store("unreadable");
    std::fs::create_dir(dir.join("recent_files.json")).unwrap();
    assert_eq!(store.load(), RecentFiles::empty());
    std::fs::remove_dir(dir.join("recent_files.json")).unwrap();
    store.save(&list(&["/a.pdf"], None)).unwrap();
    assert_eq!(store.load().files, ["/a.pdf"]);
}

#[cfg(unix)]
#[test]
fn a_file_with_no_read_permission_is_empty_and_the_write_replaces_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let (store, dir) = store("no-read");
    let file = dir.join("recent_files.json");
    store.save(&list(&["/a.pdf"], None)).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&file).is_ok() {
        eprintln!("skipped: readable although mode 000 (privileged user)");
        return;
    }
    assert_eq!(store.load(), RecentFiles::empty());
    store.save(&list(&["/b.pdf"], None)).unwrap();
    assert_eq!(store.load().files, ["/b.pdf"]);
    assert_eq!(
        names(&dir),
        ["recent_files.json"],
        "no copy of the unreadable file"
    );
}

#[cfg(unix)]
#[test]
fn the_file_is_user_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let (store, dir) = store("mode");
    store.save(&list(&["/a.pdf"], None)).unwrap();
    let mode = std::fs::metadata(dir.join("recent_files.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_save_makes_the_folder_and_leaves_no_temp_file() {
    let dir = temp_dir("mkdir");
    let store = HistoryStore::at_path(dir.join("deeper").join("recent_files.json"));
    store.save(&list(&["/a.pdf"], None)).unwrap();
    assert_eq!(names(&dir.join("deeper")), ["recent_files.json"]);
}

#[test]
fn delete_removes_the_file_and_a_missing_file_is_fine() {
    let (store, dir) = store("delete");
    store.save(&list(&["/a.pdf"], None)).unwrap();
    assert!(store.exists());
    store.delete().unwrap();
    assert!(!store.exists());
    assert!(names(&dir).is_empty());
    store.delete().unwrap();
}

#[test]
fn a_delete_that_fails_is_returned_not_swallowed() {
    // A folder where the file should be cannot be removed as a file.
    let (store, dir) = store("delete-fails");
    std::fs::create_dir(dir.join("recent_files.json")).unwrap();
    assert!(store.delete().is_err());
}

#[test]
fn a_store_without_a_directory_loads_empty_deletes_fine_and_cannot_save() {
    let store = HistoryStore { path: None };
    assert_eq!(store.load(), RecentFiles::empty());
    assert!(!store.exists());
    store.delete().unwrap();
    assert!(store.save(&list(&["/a.pdf"], None)).is_err());
}

#[test]
fn with_the_switch_off_nothing_is_written_and_no_file_appears() {
    let (store, dir) = store("off");
    assert!(save_if_on(&store, false, &list(&["/a.pdf"], Some("/a"))).is_none());
    assert!(
        names(&dir).is_empty(),
        "a file appeared with the switch off: {:?}",
        names(&dir)
    );
    assert!(!store.exists());
    // on: written
    assert!(
        save_if_on(&store, true, &list(&["/a.pdf"], None))
            .unwrap()
            .is_ok()
    );
    assert!(store.exists());
}

#[test]
fn the_old_key_true_and_the_new_key_absent_writes_nothing() {
    // The upgrade case (RFC 032 § 9b.1): settings from 2.2.0 or by hand with the old key only.
    let dir = temp_dir("old-key");
    let settings_path = dir.join("settings.json");
    std::fs::write(
        &settings_path,
        r#"{"privacy":{"persist_recent_files":true}}"#,
    )
    .unwrap();
    let settings = crate::settings_service::SettingsStore::at_path(settings_path)
        .load()
        .settings;
    let store = HistoryStore::at_path(dir.join("recent_files.json"));
    assert!(
        save_if_on(
            &store,
            settings.privacy.remember_recent_files,
            &list(&["/a.pdf"], None)
        )
        .is_none()
    );
    assert!(!store.exists());
}

/// The limit is derived (`domain::recent_files`); this is the check that the derivation and the
/// writer agree: the worst file the writer can make is inside the limit, and the structure figure is
/// the measured one with at most 16 bytes of room (not slack to hide behind).
#[test]
fn the_worst_file_is_inside_the_limit_and_the_structure_figure_is_not_slack() {
    // 3-byte characters: the largest per-unit UTF-8 size of a Windows path; the list and the folder.
    let longest: String = "世".repeat(MAX_PATH_TEXT_BYTES / 3);
    assert_eq!(longest.len(), MAX_PATH_TEXT_BYTES);
    // Distinct, the same length: the first character differs (another 3-byte character).
    let files: Vec<String> = (0..MAX_RECENT_FILES as u32)
        .map(|i| {
            let first = char::from_u32(0x4e00 + i).unwrap();
            format!("{first}{}", &longest[3..])
        })
        .collect();
    let worst = RecentFiles {
        version: 1,
        files,
        picker_folder: Some(longest),
    }
    .sanitized();
    assert_eq!(
        worst.files.len(),
        MAX_RECENT_FILES,
        "all twenty survive the rules"
    );
    let text = to_json(&worst);
    let strings_bytes = MAX_STRINGS * MAX_PATH_TEXT_BYTES;
    let structure = text.len() - strings_bytes;
    assert!(
        text.len() <= MAX_FILE_BYTES,
        "{} > {MAX_FILE_BYTES}",
        text.len()
    );
    let room = MAX_FILE_BYTES - text.len();
    assert!(
        room <= 16,
        "the limit has {room} bytes of room (structure {structure})"
    );
    // and the writer's worst file is read back whole
    let parsed = parse(text.as_bytes());
    assert_eq!(parsed, worst);
}
