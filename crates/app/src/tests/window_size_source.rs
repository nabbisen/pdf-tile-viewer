//! RFC 041 § 5.7, § 5.10.2: the saved window size is the window's own inner size, and nothing else
//! writes it. The defect this guards: the scroll handler's `clientHeight` (the page grid's height)
//! reached the settings file as the window's height, and the app started a smaller window each
//! session. The scanners are line-based (`lines()` copes with `\r\n`; no pattern contains a newline).

use super::source_scan::app_sources;

/// The non-comment lines of `source` that contain `needle`.
fn code_lines_containing<'a>(source: &'a str, needle: &str) -> Vec<&'a str> {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| line.contains(needle))
        .collect()
}

/// The text of the body of `fn name`, from its opening brace to the matching one.
fn function_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let at = source.find(&format!("fn {name}("))?;
    let open = at + source[at..].find('{')?;
    let mut depth = 0usize;
    for (offset, byte) in source.as_bytes()[open..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&source[open..=open + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

const PERSISTENCE: &str = "screens/viewer/persistence.rs";

#[test]
fn only_the_window_size_writer_assigns_the_saved_window_size() {
    let mut writers = Vec::new();
    for (path, source) in app_sources() {
        for needle in [".window.width =", ".window.height ="] {
            for line in code_lines_containing(&source, needle) {
                writers.push((
                    path.display().to_string().replace('\\', "/"),
                    line.trim().to_string(),
                ));
            }
        }
    }
    assert_eq!(
        writers.len(),
        2,
        "the saved window width and height are assigned in exactly one place (the writer in {PERSISTENCE}): {writers:?}"
    );
    assert!(
        writers.iter().all(|(path, _)| path == PERSISTENCE),
        "something other than the window-size writer assigns the saved window size: {writers:?}"
    );
}

#[test]
fn the_window_size_writer_reads_nothing_of_the_web_view_or_the_page_grid() {
    let source = include_str!("../screens/viewer/persistence.rs");
    for name in [
        "current_window_size",
        "write_window_size",
        "report_window_size",
        "use_window_size_persistence",
    ] {
        let body = function_body(source, name)
            .unwrap_or_else(|| panic!("fn {name} not found in {PERSISTENCE}: was it renamed?"));
        for forbidden in [
            "viewport_width",
            "viewport_height",
            "client_height",
            "clientHeight",
            "clientWidth",
            "innerWidth",
            "innerHeight",
            "scroll",
        ] {
            let hits = code_lines_containing(body, forbidden);
            assert!(
                hits.is_empty(),
                "fn {name} uses `{forbidden}`; the saved window size is the window's own inner size \
                 from the window API, not the web view's or the page grid's: {hits:?}"
            );
        }
    }
}

#[test]
fn the_window_size_comes_from_the_window_api_and_is_converted_once() {
    let source = include_str!("../screens/viewer/persistence.rs");
    let body = function_body(source, "current_window_size").expect("fn current_window_size");
    assert!(
        body.contains("inner_size()"),
        "the window's inner size from the window API"
    );
    assert!(
        body.contains("scale_factor()"),
        "the scale factor is passed to the conversion"
    );
    assert!(
        body.contains("logical_window_size("),
        "the one conversion lives in the domain"
    );
    // no second division by the scale factor anywhere in the app
    for (path, source) in app_sources() {
        assert!(
            code_lines_containing(&source, "/ win.scale_factor()").is_empty()
                && code_lines_containing(&source, "/ scale_factor").is_empty(),
            "{}: a conversion by the scale factor outside domain::settings::window_size",
            path.display()
        );
    }
}

#[test]
fn the_scanners_flag_what_they_are_meant_to_flag() {
    let bad =
        "fn f() {\n    s.window.height = Some(client_height as u32);\n}\n// s.window.width = 1\n";
    assert_eq!(code_lines_containing(bad, ".window.height =").len(), 1);
    assert_eq!(
        code_lines_containing(bad, ".window.width =").len(),
        0,
        "a comment is not code"
    );
    assert_eq!(code_lines_containing(bad, "client_height").len(), 1);
    let crlf = "fn g() {\r\n    let a = viewport_height;\r\n}\r\n";
    assert_eq!(
        function_body(crlf, "g").map(|b| b.contains("viewport_height")),
        Some(true)
    );
    assert_eq!(function_body(bad, "missing"), None);
}
