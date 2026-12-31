//! Guards for the saved list of recent files (RFC 032 § 5.2–§ 5.8): the switch is the only gate,
//! the file is read once at start, written only where the list changes, the listed files are never
//! looked at, and the dashboard words follow the switch. Source scans; the behaviour is in
//! `recent_files_state::tests` and the stand run.
//!
//! The scans read lines (`str::lines`), never a text with a line end in it: a Windows checkout has
//! CRLF.

use std::path::Path;

use super::source_scan::app_sources;

fn source(name: &str) -> String {
    app_sources()
        .into_iter()
        .find(|(path, _)| path == Path::new(name))
        .map(|(_, text)| text)
        .unwrap_or_else(|| panic!("{name}"))
}

fn count_in_app(needle: &str) -> usize {
    app_sources()
        .iter()
        .map(|(_, text)| {
            text.lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .map(|line| line.matches(needle).count())
                .sum::<usize>()
        })
        .sum()
}

#[test]
fn the_file_is_written_only_through_the_switch_gate_and_only_by_the_state_module() {
    // `save_if_on` is the one way to write: in `write_after_open` (after an open) and in `switched_on`.
    assert_eq!(count_in_app("save_if_on("), 2);
    let state = source("recent_files_state.rs");
    assert_eq!(
        state
            .lines()
            .filter(|l| l.contains("save_if_on(") && !l.trim_start().starts_with("//"))
            .count(),
        2
    );
    // no other call writes a history file (the settings store has its own `.save(`)
    assert_eq!(
        count_in_app("history_store::"),
        2,
        "the import and the one constructor path"
    );
    assert_eq!(count_in_app("HistoryStore::at_default_location"), 1);
    // the delete is called in three places, all in the state module
    assert_eq!(count_in_app("store.delete()"), 3);
    assert_eq!(
        state
            .lines()
            .filter(|l| l.contains("store.delete()"))
            .count(),
        3
    );
}

#[test]
fn the_saved_list_is_read_once_at_start_and_only_through_startup() {
    assert_eq!(count_in_app("recent_files_state::startup("), 1);
    // (the other `store.load()` calls in the app are the settings store's)
    assert_eq!(count_in_app("history_store.load("), 0);
    let state = source("recent_files_state.rs");
    assert_eq!(
        state.lines().filter(|l| l.contains("store.load()")).count(),
        1,
        "the one read of the saved list"
    );
    let startup: Vec<&str> = state
        .lines()
        .skip_while(|l| !l.contains("pub fn startup("))
        .take(8)
        .collect();
    let joined = startup.join(" ");
    // the store is read only inside the `if remember` branch
    assert!(joined.contains("if remember"), "{joined}");
    assert!(joined.contains("store.load()"));
}

#[test]
fn a_write_follows_each_of_the_two_places_where_the_session_list_is_recorded() {
    let app = source("app.rs");
    let lines: Vec<&str> = app.lines().collect();
    let records: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("history.write().record_opened("))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(records.len(), 2);
    for i in records {
        assert!(
            lines[i + 1].contains("recent.write_after_open();"),
            "line {}: the write follows the record at once",
            i + 1
        );
    }
    assert_eq!(
        count_in_app("write_after_open()"),
        2,
        "the two calls (the definition is `fn write_after_open(&self)`)"
    );
}

#[test]
fn the_listed_files_are_never_looked_at() {
    // RFC 032 § 5.4: no stat of a listed file at start or at render (a network mount could stall).
    // The one `exists()` in the app is the data file's own (for *Clear the list*).
    assert_eq!(count_in_app(".exists()"), 1);
    assert_eq!(count_in_app("fs::metadata"), 0);
    assert_eq!(count_in_app(".is_file()"), 0);
    assert_eq!(count_in_app("try_exists"), 0);
    let state = source("recent_files_state.rs");
    assert!(state.lines().any(|l| l.contains("store.exists()")));
}

#[test]
fn the_dashboard_heading_follows_the_switch_and_the_page_suffix_follows_the_count() {
    let dashboard = source("screens/dashboard.rs");
    assert!(dashboard.contains("settings.read().privacy.remember_recent_files"));
    assert_eq!(
        dashboard.matches("MessageKey::RecentFilesHeading").count(),
        1
    );
    assert_eq!(
        dashboard
            .matches("MessageKey::RecentSessionsHeading")
            .count(),
        1
    );
    assert!(
        dashboard.contains("entry.page_count.map("),
        "no count, no suffix (RFC 032 § 5.2)"
    );
    assert!(
        !dashboard.contains("unwrap_or(0)"),
        "a missing count is never shown as 0"
    );
}

#[test]
fn the_old_key_is_read_by_nothing() {
    for (path, text) in app_sources() {
        assert!(
            !text.contains("persist_recent_files"),
            "{}: the old key is ignored (RFC 032 § 5.1)",
            path.display()
        );
    }
}
