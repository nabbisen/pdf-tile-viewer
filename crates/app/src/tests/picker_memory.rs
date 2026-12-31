//! Guards for the picker's memory of the last folder (RFC 028 § 7): every successful open updates
//! it in one rule, nothing writes or logs it, and the picker gets it as a hint.
//!
//! RFC 032 § 5.7 amends "nothing writes it": with the switch *Remember recently opened files* on,
//! the folder is saved beside the list, and only so (`recent_files_state::snapshot`, through the
//! switch gate; `recent_files_guards`). The guards below still hold: no log, no format, no sink,
//! and nothing below the app crate (outside `history_store`) knows the words.

use std::fs;
use std::path::Path;

use super::source_scan::app_sources;

fn app_rs() -> String {
    app_sources()
        .into_iter()
        .find(|(path, _)| path == Path::new("app.rs"))
        .map(|(_, text)| text)
        .expect("app.rs")
}

#[test]
fn the_memory_is_updated_only_where_an_open_ends_in_opened() {
    let source = app_rs();
    let lines: Vec<&str> = source.lines().collect();
    let calls: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains("remember_opened_folder(") && !line.contains("fn "))
        .map(|(i, _)| i)
        .collect();
    // The open from the picker, the recent list or a drop, and the open after a password.
    assert_eq!(
        calls.len(),
        2,
        "the two `Opened` arms of app.rs, no other place"
    );
    for i in calls {
        assert!(
            lines[i - 1].contains("OpenDocumentOutcome::Opened("),
            "line {}: the memory is updated first thing in an `Opened` arm",
            i + 1
        );
    }
}

#[test]
fn the_picker_gets_the_memory_as_a_hint_and_nothing_else_reads_it() {
    let source = app_rs();
    assert_eq!(source.matches("pick_pdf_file(").count(), 1);
    assert!(source.contains("pick_pdf_file(start_in)"));
    // Read by the picker call only (`peek` once), written by the one helper (`set` once).
    assert_eq!(source.matches("last_folder.peek()").count(), 1);
    assert_eq!(source.matches("memory.set(next)").count(), 1);
}

#[test]
fn the_folder_is_never_logged_written_or_shown() {
    let words = [
        "last_folder",
        "remember_opened_folder",
        "folder_after",
        "start_in",
    ];
    let sinks = [
        "println!",
        "eprintln!",
        "print!(",
        "dbg!",
        "format!",
        "write!",
        "writeln!",
        "log::",
        "tracing::",
        "info!",
        "warn!",
        "error!",
        "debug!",
        "panic!",
        "expect(",
        "unwrap(",
    ];
    for (path, text) in app_sources() {
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if words.iter().any(|w| code.contains(w)) {
                for sink in sinks {
                    assert!(
                        !code.contains(sink),
                        "{}:{}: the remembered folder next to `{sink}`",
                        path.display(),
                        n + 1
                    );
                }
            }
        }
    }
}

#[test]
fn the_memory_does_not_exist_below_the_app_crate() {
    // Not in the settings, the history or any file: only `platform` (the rule) knows the words.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for dir in [
        "domain/src",
        "app_services/src/settings_service",
        "app_services/src/history_service",
    ] {
        let mut stack = vec![root.join(dir)];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).expect("readable directory").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = fs::read_to_string(&path).expect("readable source");
                    assert!(
                        !text.contains("last_folder") && !text.contains("folder_after"),
                        "{}: the picker's memory must not reach the settings or the history",
                        path.display()
                    );
                }
            }
        }
    }
}
