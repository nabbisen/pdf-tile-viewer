use super::*;

fn p(text: &str) -> PathBuf {
    PathBuf::from(text)
}

// ── The folder to remember (RFC 028 § 7.1) ────────────────────────────────────

#[test]
fn the_folder_is_the_parent_of_the_document() {
    assert_eq!(
        folder_of(Path::new("/home/a/docs/x.pdf")),
        Some(p("/home/a/docs"))
    );
}

#[test]
fn a_file_at_the_root_remembers_the_root() {
    assert_eq!(folder_of(Path::new("/x.pdf")), Some(p("/")));
}

#[test]
fn a_path_without_a_parent_gives_no_folder() {
    assert_eq!(folder_of(Path::new("/")), None);
    assert_eq!(folder_of(Path::new("")), None);
}

#[test]
fn a_bare_file_name_gives_no_folder() {
    // Its parent is the empty path, which is not a folder to start a picker in.
    assert_eq!(folder_of(Path::new("x.pdf")), None);
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_keeps_its_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(OsStr::from_bytes(b"/home/\xff\xfe/docs/x.pdf"));
    let folder = folder_of(path).expect("a folder");
    assert_eq!(folder.as_os_str().as_bytes(), b"/home/\xff\xfe/docs");
}

#[cfg(windows)]
#[test]
fn a_windows_path_gives_its_folder() {
    assert_eq!(
        folder_of(Path::new(r"C:\Users\a\Documents\x.pdf")),
        Some(p(r"C:\Users\a\Documents"))
    );
    assert_eq!(folder_of(Path::new(r"C:\x.pdf")), Some(p(r"C:\")));
    assert_eq!(
        folder_of(Path::new(r"\\server\share\x.pdf")),
        Some(p(r"\\server\share\"))
    );
}

#[test]
fn the_folder_is_the_same_for_a_path_that_cannot_exist() {
    // A rule that looked at the disk would answer differently for a folder that is not there.
    let here = std::env::current_dir().expect("current directory");
    let real = here.join("x.pdf");
    let unreal = here.join("a-folder-that-is-not-there-0f3a").join("x.pdf");
    assert_eq!(folder_of(&real), Some(here.clone()));
    assert_eq!(
        folder_of(&unreal),
        Some(here.join("a-folder-that-is-not-there-0f3a"))
    );
}

#[test]
fn nothing_in_the_rule_or_the_hint_touches_the_file_system() {
    // The functions above the tests, read as text: no existence check, no metadata, no `fs`.
    let source = include_str!("../platform.rs");
    let production = source.split("#[cfg(test)]").next().expect("source text");
    let code: String = production
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let from = code.find("pub fn folder_of").expect("folder_of");
    let rule = &code[from..];
    for token in [
        "std::fs",
        ".exists(",
        ".is_dir(",
        ".is_file(",
        "canonicalize",
        "metadata(",
        "read_dir",
    ] {
        assert!(!rule.contains(token), "`{token}` in the picker memory code");
    }
}

// ── The update rule over the ends of an open (RFC 028 § 6) ────────────────────

#[test]
fn a_document_that_opened_sets_the_folder() {
    assert_eq!(
        folder_after(None, Path::new("/a/b/x.pdf"), OpenEnd::Opened),
        Some(p("/a/b"))
    );
    assert_eq!(
        folder_after(Some(p("/old")), Path::new("/a/b/x.pdf"), OpenEnd::Opened),
        Some(p("/a/b"))
    );
}

#[test]
fn a_document_that_opened_without_a_usable_folder_keeps_the_old_one() {
    assert_eq!(
        folder_after(Some(p("/old")), Path::new("x.pdf"), OpenEnd::Opened),
        Some(p("/old"))
    );
}

#[test]
fn a_failed_open_does_not_move_the_folder() {
    assert_eq!(
        folder_after(None, Path::new("/a/x.pdf"), OpenEnd::Failed),
        None
    );
    assert_eq!(
        folder_after(Some(p("/old")), Path::new("/a/x.pdf"), OpenEnd::Failed),
        Some(p("/old"))
    );
}

#[test]
fn a_document_that_asks_for_a_password_does_not_move_the_folder_yet() {
    assert_eq!(
        folder_after(
            Some(p("/old")),
            Path::new("/a/x.pdf"),
            OpenEnd::PasswordRequired
        ),
        Some(p("/old"))
    );
    // It moves when the open ends with the password given (the second call is an `Opened`).
    assert_eq!(
        folder_after(Some(p("/old")), Path::new("/a/x.pdf"), OpenEnd::Opened),
        Some(p("/a"))
    );
}

// ── The hint reaches the picker (RFC 028 § 7.3, § 7.4) ────────────────────────

#[derive(Debug, Default, PartialEq)]
struct RecordingPicker {
    started_in: Vec<PathBuf>,
}

impl StartFolder for RecordingPicker {
    fn start_in(mut self, folder: PathBuf) -> Self {
        self.started_in.push(folder);
        self
    }
}

#[test]
fn a_hint_is_handed_to_the_picker_once() {
    let picker = with_start_folder(RecordingPicker::default(), Some(p("/a/b")));
    assert_eq!(picker.started_in, vec![p("/a/b")]);
}

#[test]
fn no_hint_leaves_the_picker_alone() {
    let picker = with_start_folder(RecordingPicker::default(), None);
    assert_eq!(picker, RecordingPicker::default());
}

#[test]
fn a_hint_for_a_folder_that_is_not_there_is_still_handed_over() {
    // Not checked on our side; the platform picker ignores it.
    let picker = with_start_folder(RecordingPicker::default(), Some(p("/no/such/folder")));
    assert_eq!(picker.started_in, vec![p("/no/such/folder")]);
}
