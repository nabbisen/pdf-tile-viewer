use super::*;

#[test]
fn ids_are_quoted_as_json_strings() {
    assert_eq!(js_str("zoom-overlay-root"), "\"zoom-overlay-root\"");
    assert_eq!(js_str("a\"b"), "\"a\\\"b\"");
    assert_eq!(js_str("</script>"), "\"</script>\"");
}

#[test]
fn helper_defines_the_contract_functions() {
    for needle in [
        "window.__ptvModal",
        "isolate",
        "release",
        "focusable",
        "'inert' in",
        "aria-hidden",
        "focusin",
    ] {
        assert!(HELPER.contains(needle), "helper script lacks {needle}");
    }
}

/// Every script the module sends to the page, with typical ids.
fn all_scripts() -> Vec<(&'static str, String)> {
    vec![
        ("helper", HELPER.to_string()),
        ("focus", focus_script("some-id", false)),
        ("focus keeping a tile", focus_script("some-id", true)),
        ("trap forward", trap_script("root", false)),
        ("trap backward", trap_script("root", true)),
        ("open", open_script("root", "first")),
        ("close", close_script("root", &["first", "second"])),
    ]
}

#[test]
fn placeholders_are_all_replaced() {
    for (name, script) in all_scripts() {
        for placeholder in [
            "__ID__",
            "__KEEP_TILE__",
            "__ROOT__",
            "__FIRST__",
            "__FALLBACK__",
            "__BACKWARD__",
        ] {
            assert!(
                !script.contains(placeholder),
                "{name} still has {placeholder}"
            );
        }
    }
}

#[test]
fn brackets_are_balanced_in_every_script() {
    for (name, script) in all_scripts() {
        for (open, close) in [('{', '}'), ('(', ')'), ('[', ']')] {
            let o = script.matches(open).count();
            let c = script.matches(close).count();
            assert_eq!(o, c, "{name}: {o} '{open}' vs {c} '{close}'");
        }
    }
}

#[test]
fn scripts_keep_their_line_structure() {
    // A `\` line continuation in a Rust string would join the lines, and a `//` comment would then
    // comment out the rest of the script (this broke the first version of the focus rescue).
    for (name, script) in all_scripts() {
        let lines = script.lines().filter(|l| !l.trim().is_empty()).count();
        assert!(lines >= 3, "{name} was collapsed into {lines} line(s)");
        for line in script.lines() {
            if let Some(at) = line.find("//") {
                assert!(
                    line[..at].trim().is_empty(),
                    "{name}: a `//` comment follows code on one line: {line}"
                );
            }
        }
    }
}

#[test]
fn the_open_script_installs_the_focus_rescue_and_the_isolation() {
    let open = open_script("zoom-overlay-root", "zoom-close-button");
    for needle in [
        "MutationObserver",
        "attributeFilter",
        "isolate(root)",
        "\"zoom-close-button\"",
        "stacks[\"zoom-overlay-root\"]",
    ] {
        assert!(open.contains(needle), "open script lacks {needle}");
    }
    assert!(close_script("a", &["b"]).contains("watch.disconnect()"));
}

/// Not a check by itself: `PTV_DUMP_JS_DIR=<dir> cargo test -p app dump_scripts` writes every script
/// to a file so that `node --check` can parse it (syntax errors in a script fail silently in the page).
#[test]
fn dump_scripts() {
    let Some(dir) = std::env::var_os("PTV_DUMP_JS_DIR") else {
        return;
    };
    for (name, script) in all_scripts() {
        let file = std::path::Path::new(&dir).join(format!("{}.js", name.replace(' ', "-")));
        // wrapped in a function: the scripts use top-level `const` and `return`
        std::fs::write(file, format!("(function () {{\n{script}\n}})();\n")).unwrap();
    }
}

#[test]
fn the_close_script_lists_the_fallback_ids_in_order() {
    let script = close_script(
        "password-dialog-root",
        &["viewer-root", "dashboard-open-button"],
    );
    let first = script.find("\"viewer-root\"").expect("first id");
    let second = script.find("\"dashboard-open-button\"").expect("second id");
    assert!(
        first < second,
        "order matters: the first id that exists wins"
    );
    assert!(script.contains("[\"viewer-root\", \"dashboard-open-button\"]"));
}

#[test]
fn an_empty_fallback_list_is_a_valid_array() {
    assert!(close_script("r", &[]).contains("of []"));
}

#[test]
fn the_page_body_is_never_a_focus_target_on_close() {
    // Regression (final sync 7a): a prompt opened by an action that did not focus a control records the
    // body as its opener; `body.focus()` is a no-op, so the fallback list must be used instead.
    let script = close_script(
        "password-dialog-root",
        &["viewer-root", "dashboard-open-button"],
    );
    assert!(script.contains("e !== document.body"));
    assert!(script.contains("e !== document.documentElement"));
}

// ---- the radio-group tab stop, run against the real HELPER under `node` ----------------------------
//
// `focusable` is a pure function of the elements it is given, so it is run here against plain objects
// that stand in for them. No window is involved; what a real WebView does with the result is NOT
// covered. `node` must be on the PATH: when it is not, the test is skipped unless `PTV_REQUIRE_NODE`
// is set (CI sets it, so a missing `node` there is a failure, not a silent skip).

/// The browser globals the HELPER touches when it is defined.
const NODE_PRELUDE_JS: &str = r#"
const window = {};
const document = { documentElement: {}, addEventListener() {}, body: {} };
"#;

/// Elements are `radio(id, name, {checked, disabled})` or `other(id, tag, type)`; each case lists the
/// children of its root, so a radio that is "outside" simply is not in the list.
const RADIO_CASES_JS: &str = r#"
const base = { tabIndex: 0, disabled: false, checked: false, getClientRects() { return [1]; }, closest() { return null; } };
const radio = (id, name, o = {}) => Object.assign({}, base, { id, tagName: 'INPUT', type: 'radio', name }, o);
const other = (id, tagName, type = '') => Object.assign({}, base, { id, tagName, type, name: '' });
const root = (kids) => ({ querySelectorAll: () => kids });
const ids = (kids) => window.__ptvModal.focusable(root(kids)).map((e) => e.id);
const out = {};
out.checked_is_first = ids([radio('a', 'g', { checked: true }), radio('b', 'g'), radio('c', 'g')]);
out.checked_is_second_of_three = ids([radio('a', 'g'), radio('b', 'g', { checked: true }), radio('c', 'g')]);
out.checked_is_last = ids([radio('a', 'g'), radio('b', 'g'), radio('c', 'g', { checked: true })]);
out.none_checked = ids([radio('a', 'g'), radio('b', 'g'), radio('c', 'g')]);
out.two_groups = ids([radio('a1', 'g1'), radio('a2', 'g1', { checked: true }), radio('b1', 'g2', { checked: true }), radio('b2', 'g2'), radio('c1', 'g3'), radio('c2', 'g3')]);
out.disabled_checked = ids([radio('a', 'g'), radio('b', 'g', { checked: true, disabled: true }), radio('c', 'g')]);
// A checked radio of the same name that is NOT in the root must not make the root's group "satisfied".
const outside = radio('x', 'g', { checked: true });
out.outside_ignored = ids([radio('a', 'g'), radio('b', 'g')]);
out.outside_exists = outside.checked;
out.non_radio_kept = ids([other('btn', 'BUTTON'), other('cb', 'INPUT', 'checkbox'), radio('a', 'g'), radio('b', 'g', { checked: true }), other('link', 'A')]);
out.unnamed_radios_are_own_groups = ids([radio('a', ''), radio('b', '', { checked: true }), radio('c', '')]);
out.settings_dialog_shape = ids([radio('sys', 'lang'), radio('en', 'lang'), radio('ja', 'lang', { checked: true }), other('title', 'INPUT', 'checkbox'), other('show', 'BUTTON'), other('reset', 'BUTTON'), other('close', 'BUTTON')]);
console.log(JSON.stringify(out));
"#;

fn node_available() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn a_radio_group_is_one_tab_stop() {
    if !node_available() {
        assert!(
            std::env::var_os("PTV_REQUIRE_NODE").is_none(),
            "PTV_REQUIRE_NODE is set but `node` is not on the PATH"
        );
        eprintln!(
            "skipped: `node` is not on the PATH (set PTV_REQUIRE_NODE=1 to make this a failure)"
        );
        return;
    }
    use std::io::Write;
    let program = format!("{NODE_PRELUDE_JS}\n{HELPER}\n{RADIO_CASES_JS}");
    let mut child = std::process::Command::new("node")
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn node");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(program.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let got: serde_json::Value = serde_json::from_str(text.trim()).expect("node printed JSON");
    let ids = |key: &str| -> Vec<String> {
        got[key]
            .as_array()
            .unwrap_or_else(|| panic!("no case {key} in {text}"))
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    // Printed so that `cargo test -- --nocapture` shows the evidence.
    println!("{text}");

    // three radios, one checked -> only that one
    assert_eq!(ids("checked_is_first"), ["a"]);
    assert_eq!(ids("checked_is_second_of_three"), ["b"]);
    assert_eq!(ids("checked_is_last"), ["c"]);
    assert_eq!(ids("none_checked"), ["a"]);
    assert_eq!(ids("two_groups"), ["a2", "b1", "c1"]);
    // A disabled checked radio is not a candidate: the group falls back to its first enabled radio.
    assert_eq!(ids("disabled_checked"), ["a"]);
    // The checked radio outside the root does not count.
    assert_eq!(got["outside_exists"], true);
    assert_eq!(ids("outside_ignored"), ["a"]);
    // Non-radio inputs and other controls are always kept, in document order.
    assert_eq!(ids("non_radio_kept"), ["btn", "cb", "b", "link"]);
    // A radio without a name is not in a group: every one is a tab stop.
    assert_eq!(ids("unnamed_radios_are_own_groups"), ["a", "b", "c"]);
    // The settings dialog: the selected language, then the other controls, in order.
    assert_eq!(
        ids("settings_dialog_shape"),
        ["ja", "title", "show", "reset", "close"]
    );
}

// ---- Zen keeps the grid: the focus script run against fake elements under `node` ------------------------
//
// The decision "a page tile has focus, so leave it" is made in the page, by the script. It is run here
// with a fake `document` whose `activeElement` is a tile, another element, or nothing.

/// A fake page: `getElementById` knows `target`; `focus()` makes an element the active one.
const FOCUS_PRELUDE_JS: &str = r#"
const window = {};
const requestAnimationFrame = (f) => setTimeout(f, 0);
const mk = (id, classes) => ({ id, classList: { contains: (c) => classes.includes(c) }, focus() { document.activeElement = this; } });
const target = mk('viewer-root', []);
const document = { documentElement: {}, addEventListener() {}, body: mk('body', []), activeElement: null,
                   getElementById: (id) => (id === 'viewer-root' ? target : null) };
"#;

/// Runs `script` (a focus script) with `active` as the active element and prints who has focus afterwards.
fn focus_outcome(script: &str, active: &str) -> Option<String> {
    use std::io::Write;
    let program = format!(
        "{FOCUS_PRELUDE_JS}\n{HELPER}\ndocument.activeElement = {active};\n{script}\n\
         setTimeout(() => console.log(JSON.stringify(document.activeElement && document.activeElement.id)), 50);"
    );
    let mut child = std::process::Command::new("node")
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn node");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(program.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    serde_json::from_str::<Option<String>>(text.trim()).expect("node printed JSON")
}

#[test]
fn a_focused_page_tile_keeps_focus_when_the_caller_asks_for_it_and_nothing_else_does() {
    if !node_available() {
        assert!(
            std::env::var_os("PTV_REQUIRE_NODE").is_none(),
            "PTV_REQUIRE_NODE is set but `node` is not on the PATH"
        );
        eprintln!(
            "skipped: `node` is not on the PATH (set PTV_REQUIRE_NODE=1 to make this a failure)"
        );
        return;
    }
    let keep = focus_script("viewer-root", true);
    let plain = focus_script("viewer-root", false);
    let tile = "mk('tile-5', ['page-tile'])";
    let button = "mk('viewer-zen-button', ['toolbar-button'])";
    // Zen keeps the grid: a focused tile stays focused.
    assert_eq!(focus_outcome(&keep, tile).as_deref(), Some("tile-5"));
    // Any other focused element, or none, moves to the target as before (RFC 033 § 5.5).
    assert_eq!(focus_outcome(&keep, button).as_deref(), Some("viewer-root"));
    assert_eq!(focus_outcome(&keep, "null").as_deref(), Some("viewer-root"));
    assert_eq!(
        focus_outcome(&keep, "document.body").as_deref(),
        Some("viewer-root")
    );
    // The plain script never looks at tiles: every other caller is unchanged.
    assert_eq!(focus_outcome(&plain, tile).as_deref(), Some("viewer-root"));
}
