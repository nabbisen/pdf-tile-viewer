use std::path::{Path, PathBuf};

use app_services::history_service::SessionHistory;
use app_services::history_store::HistoryStore;
use domain::recent_files::RecentFiles;

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ptv-recent-state-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn store(tag: &str) -> (HistoryStore, PathBuf) {
    let dir = temp_dir(tag);
    (HistoryStore::at_path(dir.join("recent_files.json")), dir)
}

fn list(paths: &[&str]) -> SessionHistory {
    let mut history = SessionHistory::default();
    history.restore(paths.iter().map(PathBuf::from));
    history
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn start_with_the_switch_off_does_not_read_the_file() {
    let (store, dir) = store("start-off");
    std::fs::write(
        dir.join("recent_files.json"),
        r#"{"version":1,"files":["/a.pdf"]}"#,
    )
    .unwrap();
    assert_eq!(startup(&store, false), RecentFiles::empty());
    assert_eq!(startup(&store, true).files, ["/a.pdf"]);
}

#[test]
fn start_with_the_switch_on_and_no_file_is_empty() {
    let (store, _dir) = store("start-none");
    assert_eq!(startup(&store, true), RecentFiles::empty());
}

#[test]
fn turning_the_switch_on_saves_the_list_shown_and_the_folder() {
    let (store, _dir) = store("on");
    let history = list(&["/a/1.pdf", "/b/2.pdf"]);
    let outcome = switched_on(&store, &history, Some(Path::new("/b")));
    assert_eq!(outcome, SwitchedOn::Saved);
    let saved = store.load();
    assert_eq!(
        saved.files,
        ["/a/1.pdf", "/b/2.pdf"],
        "in the order of the list"
    );
    assert_eq!(saved.picker_folder.as_deref(), Some("/b"));
}

#[test]
fn turning_the_switch_on_with_nothing_to_save_makes_no_file() {
    let (store, dir) = store("on-empty");
    assert_eq!(
        switched_on(&store, &SessionHistory::default(), None),
        SwitchedOn::NothingToSave
    );
    assert!(files_in(&dir).is_empty());
}

#[test]
fn turning_the_switch_on_where_nothing_can_be_written_says_so() {
    let (store, dir) = store("on-fails");
    // a folder where the file's own folder should be
    std::fs::write(dir.join("blocker"), "x").unwrap();
    let blocked = HistoryStore::at_path(dir.join("blocker").join("recent_files.json"));
    assert_eq!(
        switched_on(&blocked, &list(&["/a.pdf"]), None),
        SwitchedOn::NotSaved
    );
    drop(store);
}

#[test]
fn a_failed_write_after_an_open_is_reported_and_the_next_success_clears_it() {
    let (store, dir) = store("after-open");
    let history = list(&["/a.pdf"]);
    // a file where the file's own folder should be: the write fails by itself
    std::fs::write(dir.join("blocker"), "x").unwrap();
    let blocked = HistoryStore::at_path(dir.join("blocker").join("recent_files.json"));
    assert!(
        after_open(&blocked, true, &history, None),
        "failed write: flag set"
    );
    assert!(
        !after_open(&store, true, &history, None),
        "a later success: flag cleared"
    );
    assert!(store.exists());
    // the switch off: nothing is written, nothing failed, whatever the store is
    assert!(!after_open(&blocked, false, &history, None));
    assert!(!dir.join("blocker").join("recent_files.json").exists());
}

#[test]
fn the_failed_save_line_is_shown_only_with_the_switch_on_and_a_failed_write() {
    assert!(save_failed_line_shown(true, true));
    assert!(!save_failed_line_shown(true, false));
    assert!(
        !save_failed_line_shown(false, true),
        "never with the switch off"
    );
    assert!(!save_failed_line_shown(false, false));
}

#[test]
fn turning_the_switch_off_erases_the_file_and_leaves_the_list() {
    let (store, dir) = store("off");
    let history = list(&["/a.pdf"]);
    switched_on(&store, &history, None);
    assert!(store.exists());
    switched_off(&store).unwrap();
    assert!(!store.exists());
    assert!(files_in(&dir).is_empty());
    assert_eq!(
        history.entries().len(),
        1,
        "the dashboard list stays for the run"
    );
}

#[test]
fn turning_the_switch_off_when_there_is_no_file_is_fine() {
    let (store, _dir) = store("off-none");
    switched_off(&store).unwrap();
}

#[test]
fn clear_empties_the_list_the_folder_and_the_file_with_the_switch_on() {
    let (store, _dir) = store("clear-on");
    let mut history = list(&["/a.pdf", "/b.pdf"]);
    let mut folder = Some(PathBuf::from("/b"));
    switched_on(&store, &history, folder.as_deref());
    assert!(clear_available(&history, &store));
    clear(&store, &mut history, &mut folder).unwrap();
    assert!(history.entries().is_empty());
    assert_eq!(folder, None);
    assert!(!store.exists());
    assert!(!clear_available(&history, &store), "nothing left to clear");
}

#[test]
fn clear_works_with_the_switch_off_it_empties_the_run_list() {
    let (store, dir) = store("clear-off");
    let mut history = list(&["/a.pdf"]);
    let mut folder = Some(PathBuf::from("/a"));
    assert!(clear_available(&history, &store), "a list is shown");
    clear(&store, &mut history, &mut folder).unwrap();
    assert!(history.entries().is_empty());
    assert!(files_in(&dir).is_empty(), "no file appeared");
}

#[test]
fn clear_is_available_for_a_file_with_an_empty_list() {
    let (store, _dir) = store("clear-file-only");
    switched_on(&store, &list(&["/a.pdf"]), None);
    let empty = SessionHistory::default();
    assert!(clear_available(&empty, &store), "the saved file counts");
}

#[test]
fn a_failed_delete_is_returned_and_the_list_is_still_emptied() {
    let (store, dir) = store("clear-fails");
    std::fs::create_dir(dir.join("recent_files.json")).unwrap(); // cannot be removed as a file
    let mut history = list(&["/a.pdf"]);
    let mut folder = Some(PathBuf::from("/a"));
    assert!(clear(&store, &mut history, &mut folder).is_err());
    assert!(history.entries().is_empty());
    assert_eq!(folder, None);
    assert!(switched_off(&store).is_err());
    assert!(reset(&store).is_err());
}

#[test]
fn reset_erases_the_file() {
    let (store, _dir) = store("reset");
    switched_on(&store, &list(&["/a.pdf"]), None);
    reset(&store).unwrap();
    assert!(!store.exists());
}

#[test]
fn the_snapshot_is_paths_in_order_and_the_folder() {
    let history = list(&["/z.pdf", "/y.pdf"]);
    let snap = snapshot(&history, Some(Path::new("/y")));
    assert_eq!(snap.files, ["/z.pdf", "/y.pdf"]);
    assert_eq!(snap.picker_folder.as_deref(), Some("/y"));
}
