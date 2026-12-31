use std::path::Path;

use super::*;

fn paths(list: &[&str]) -> Vec<std::path::PathBuf> {
    list.iter().map(std::path::PathBuf::from).collect()
}

#[test]
fn from_paths_keeps_the_order_and_the_folder() {
    let p = paths(&["/a/1.pdf", "/b/2.pdf"]);
    let file = RecentFiles::from_paths(p.iter().map(|p| p.as_path()), Some(Path::new("/b")));
    assert_eq!(file.version, RECENT_FILES_VERSION);
    assert_eq!(file.files, vec!["/a/1.pdf", "/b/2.pdf"]);
    assert_eq!(file.picker_folder.as_deref(), Some("/b"));
}

#[test]
fn twenty_one_files_are_cut_to_twenty_and_the_first_twenty_stay() {
    let p: Vec<_> = (0..25)
        .map(|i| std::path::PathBuf::from(format!("/d/{i}.pdf")))
        .collect();
    let file = RecentFiles::from_paths(p.iter().map(|p| p.as_path()), None);
    assert_eq!(file.files.len(), MAX_RECENT_FILES);
    assert_eq!(file.files[0], "/d/0.pdf");
    assert_eq!(file.files[19], "/d/19.pdf");
}

#[test]
fn duplicates_keep_their_first_place() {
    let p = paths(&["/a.pdf", "/b.pdf", "/a.pdf", "/c.pdf", "/b.pdf"]);
    let file = RecentFiles::from_paths(p.iter().map(|p| p.as_path()), None);
    assert_eq!(file.files, vec!["/a.pdf", "/b.pdf", "/c.pdf"]);
}

#[test]
fn strings_that_are_not_paths_of_this_system_are_not_kept() {
    let long = "x".repeat(MAX_PATH_TEXT_BYTES + 1);
    let file = RecentFiles {
        version: 99,
        files: vec![String::new(), "/ok.pdf".into(), long.clone(), "a\0b".into()],
        picker_folder: Some(long),
    }
    .sanitized();
    assert_eq!(file.version, RECENT_FILES_VERSION);
    assert_eq!(file.files, vec!["/ok.pdf"]);
    assert_eq!(file.picker_folder, None);
    let at_limit = "y".repeat(MAX_PATH_TEXT_BYTES);
    let kept = RecentFiles {
        files: vec![at_limit.clone()],
        ..RecentFiles::empty()
    }
    .sanitized();
    assert_eq!(
        kept.files,
        vec![at_limit],
        "a path of exactly the limit is kept"
    );
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_not_written() {
    use std::os::unix::ffi::OsStrExt as _;
    let bad = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff\xfe.pdf"));
    let good = Path::new("/tmp/ok.pdf");
    let file = RecentFiles::from_paths([bad, good], Some(bad));
    assert_eq!(file.files, vec!["/tmp/ok.pdf"]);
    assert_eq!(file.picker_folder, None);
}

#[test]
fn the_limit_is_derived_from_the_path_limits() {
    assert_eq!(MAX_PATH_TEXT_BYTES, 98_301);
    assert_eq!(MAX_PATH_FILE_BYTES, 98_304);
    assert_eq!(MAX_STRINGS, 21);
    assert_eq!(MAX_FILE_BYTES, 21 * 98_304 + STRUCTURE_BYTES);
    // The Linux and macOS worst cases (every byte escaped as \u00XX) are inside the Windows figure.
    const _: () = assert!(4096 * 6 <= MAX_PATH_TEXT_BYTES && 1024 * 6 <= MAX_PATH_TEXT_BYTES);
}

#[test]
fn an_empty_file_is_empty() {
    assert!(RecentFiles::empty().is_empty());
    let with_folder = RecentFiles {
        picker_folder: Some("/x".into()),
        ..RecentFiles::empty()
    };
    assert!(!with_folder.is_empty());
}
