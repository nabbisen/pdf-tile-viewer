use std::time::SystemTime;

use domain::document::{
    DocumentGeneration, DocumentId, DocumentMetadata, DocumentSession, DocumentSource,
    DocumentState, FileFingerprint,
};

use crate::history_service::SessionHistory;

fn session(id: u64, path: &str, name: &str) -> DocumentSession {
    DocumentSession {
        id: DocumentId(id),
        source: DocumentSource::LocalFile {
            path: path.into(),
            fingerprint: FileFingerprint {
                size_bytes: 123,
                modified_at: None,
            },
        },
        display_name: name.to_string(),
        metadata: DocumentMetadata {
            title: None,
            author: None,
            subject: None,
            creator: None,
            producer: None,
            page_count: 3,
            encrypted: false,
        },
        pages: Vec::new(),
        opened_at: SystemTime::now(),
        generation: DocumentGeneration(id),
        state: DocumentState::Ready,
    }
}

#[test]
fn reopening_same_file_dedupes_to_top() {
    let mut history = SessionHistory::default();
    history.record_opened(&session(1, "/tmp/a.pdf", "a.pdf"));
    history.record_opened(&session(2, "/tmp/b.pdf", "b.pdf"));
    history.record_opened(&session(3, "/tmp/a.pdf", "a.pdf"));

    let names: Vec<_> = history
        .entries()
        .iter()
        .map(|e| e.display_name.as_str())
        .collect();
    assert_eq!(names, vec!["a.pdf", "b.pdf"]);
    // The surviving a.pdf entry is the most recent open.
    assert_eq!(history.entries()[0].document_id, Some(DocumentId(3)));
}

#[test]
fn history_is_capped_at_max_entries() {
    let mut history = SessionHistory::new(2);
    history.record_opened(&session(1, "/tmp/a.pdf", "a.pdf"));
    history.record_opened(&session(2, "/tmp/b.pdf", "b.pdf"));
    history.record_opened(&session(3, "/tmp/c.pdf", "c.pdf"));
    let names: Vec<_> = history
        .entries()
        .iter()
        .map(|e| e.display_name.as_str())
        .collect();
    assert_eq!(names, vec!["c.pdf", "b.pdf"]);
}

#[test]
fn clear_empties_history() {
    let mut history = SessionHistory::default();
    history.record_opened(&session(1, "/tmp/a.pdf", "a.pdf"));
    history.clear();
    assert!(history.entries().is_empty());
}

#[test]
fn a_restored_entry_has_the_path_the_name_from_it_and_no_count_and_no_session_id() {
    // RFC 032 § 5.2: never a `0` or a stale number.
    let mut history = SessionHistory::default();
    history.restore(["/home/u/docs/a.pdf".into(), "/home/u/b.pdf".into()]);
    let entries = history.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].display_name, "a.pdf");
    assert_eq!(
        entries[0].path.as_deref(),
        Some(std::path::Path::new("/home/u/docs/a.pdf"))
    );
    assert_eq!(entries[0].page_count, None);
    assert_eq!(entries[0].document_id, None);
    assert_eq!(entries[0].key(), "/home/u/docs/a.pdf");
    assert_ne!(entries[0].key(), entries[1].key());
}

#[test]
fn opening_a_restored_file_replaces_the_entry_with_one_that_has_a_count() {
    let mut history = SessionHistory::default();
    history.restore(["/tmp/a.pdf".into(), "/tmp/b.pdf".into()]);
    history.record_opened(&session(7, "/tmp/b.pdf", "b.pdf"));
    let entries = history.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[0].page_count,
        Some(0),
        "the opened session's pages (none in this fixture)"
    );
    assert_eq!(entries[0].document_id, Some(DocumentId(7)));
    assert_eq!(
        entries[1].page_count, None,
        "the other one is still restored"
    );
}

#[test]
fn restore_cuts_to_the_maximum_and_paths_come_back_in_order() {
    let mut history = SessionHistory::default();
    history.restore((0..30).map(|i| format!("/d/{i}.pdf").into()));
    assert_eq!(
        history.entries().len(),
        crate::history_service::DEFAULT_MAX_ENTRIES
    );
    let paths: Vec<_> = history.paths().collect();
    assert_eq!(paths[0], std::path::Path::new("/d/0.pdf"));
    assert_eq!(paths.len(), 20);
}

#[test]
fn clear_empties_a_restored_list_too() {
    let mut history = SessionHistory::default();
    history.restore(["/tmp/a.pdf".into()]);
    history.clear();
    assert!(history.entries().is_empty());
}
