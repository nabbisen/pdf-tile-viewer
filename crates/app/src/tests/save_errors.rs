//! Guard (RFC 031 § 3.3): a settings save is never thrown away. `let _ = store.save(…)` is how a
//! failed save used to look like a kept choice; every save result is handled (the viewer shows the
//! "could not be saved" notice). A new discarded save fails this test.

use super::source_scan::app_sources;

/// 1-based lines where a statement that starts with `let _ =` (or ends in `.ok();`) discards the
/// result of a `.save(` call. Statements are read up to their `;`, so a call that rustfmt split
/// over several lines is found too. Comments are ignored.
fn discarded_saves(source: &str) -> Vec<usize> {
    let code: String = source
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find(".save(") {
        let call = from + at;
        from = call + ".save(".len();
        let start = code[..call].rfind([';', '{', '}']).map_or(0, |i| i + 1);
        let end = code[call..].find(';').map_or(code.len(), |i| call + i + 1);
        let statement = code[start..end].trim_start();
        let discarded = statement.starts_with("let _ =") || statement.ends_with(".ok();");
        if discarded {
            found.push(code[..call].matches('\n').count() + 1);
        }
    }
    found
}

#[test]
fn no_settings_save_result_is_discarded() {
    let mut problems = Vec::new();
    for (path, source) in app_sources() {
        for line in discarded_saves(&source) {
            problems.push(format!("{}:{line}", path.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "the result of a settings save is discarded (RFC 031 § 3.3): {problems:?}"
    );
}

#[test]
fn the_scanner_flags_what_it_should() {
    assert_eq!(discarded_saves("let _ = store.save(&s);"), vec![1]);
    assert_eq!(
        discarded_saves("    let _ = store\n        .save(&s);\n"),
        vec![2]
    );
    assert_eq!(
        discarded_saves("fn f() {\n    store.save(&s).ok();\n}"),
        vec![2]
    );
    assert_eq!(
        discarded_saves("let _ = self.store.save(&settings.clone());"),
        vec![1]
    );
    // handled results and comments are fine
    assert!(discarded_saves("if store.save(&s).is_err() { notify(); }").is_empty());
    assert!(discarded_saves("let result = store.save(&s);").is_empty());
    assert!(discarded_saves("match store.save(&s) { Ok(()) => (), Err(_) => () }").is_empty());
    assert!(discarded_saves("// let _ = store.save(&s);").is_empty());
    assert!(discarded_saves("let _ = other(1); store.save(&s)?;").is_empty());
}
