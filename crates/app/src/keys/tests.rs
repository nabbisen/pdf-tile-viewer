use super::*;

fn ch(s: &str) -> Key {
    Key::Character(s.to_string())
}

#[test]
fn plain_keys_map_to_descriptors() {
    assert_eq!(descriptor_from(&Key::Escape, false), KeyDescriptor::Escape);
    assert_eq!(
        descriptor_from(&Key::ArrowLeft, false),
        KeyDescriptor::ArrowLeft
    );
    assert_eq!(
        descriptor_from(&Key::ArrowRight, false),
        KeyDescriptor::ArrowRight
    );
    assert_eq!(descriptor_from(&Key::PageUp, false), KeyDescriptor::PageUp);
    assert_eq!(
        descriptor_from(&Key::PageDown, false),
        KeyDescriptor::PageDown
    );
    assert_eq!(descriptor_from(&Key::Home, false), KeyDescriptor::Home);
    assert_eq!(descriptor_from(&Key::End, false), KeyDescriptor::End);
    assert_eq!(
        descriptor_from(&ch("z"), false),
        KeyDescriptor::Character('z')
    );
    assert_eq!(
        descriptor_from(&ch("Z"), false),
        KeyDescriptor::Character('Z')
    );
    assert_eq!(
        descriptor_from(&ch("+"), false),
        KeyDescriptor::Character('+')
    );
    assert_eq!(
        descriptor_from(&ch(" "), false),
        KeyDescriptor::Character(' ')
    );
}

#[test]
fn the_vertical_arrows_map_to_descriptors() {
    assert_eq!(
        descriptor_from(&Key::ArrowUp, false),
        KeyDescriptor::ArrowUp
    );
    assert_eq!(
        descriptor_from(&Key::ArrowDown, false),
        KeyDescriptor::ArrowDown
    );
}

#[test]
fn arrows_and_paging_keys_with_ctrl_alt_or_meta_are_other() {
    for key in [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
    ] {
        assert_eq!(descriptor_from(&key, true), KeyDescriptor::Other, "{key:?}");
        assert!(!is_scrolling_key(&key, true), "{key:?} with a modifier");
        assert!(is_scrolling_key(&key, false), "{key:?}");
    }
}

#[test]
fn the_outline_panel_keeps_only_the_scrolling_keys() {
    for key in [
        Key::Escape,
        Key::Tab,
        Key::Enter,
        Key::Backspace,
        ch("z"),
        ch("+"),
        ch("0"),
        ch(" "),
    ] {
        assert!(
            !is_scrolling_key(&key, false),
            "{key:?} must bubble to the viewer"
        );
    }
}

#[test]
fn keys_with_ctrl_alt_or_meta_are_not_ours() {
    for key in [Key::Escape, Key::Home, ch("z"), ch("+"), ch("0")] {
        assert_eq!(descriptor_from(&key, true), KeyDescriptor::Other, "{key:?}");
    }
}

#[test]
fn other_keys_and_multi_character_input_are_other() {
    assert_eq!(descriptor_from(&Key::Tab, false), KeyDescriptor::Other);
    assert_eq!(descriptor_from(&Key::F5, false), KeyDescriptor::Other);
    assert_eq!(descriptor_from(&ch("ab"), false), KeyDescriptor::Other);
    assert_eq!(descriptor_from(&ch(""), false), KeyDescriptor::Other);
}

#[test]
fn editable_fields_swallow_every_shortcut_character() {
    for c in ["z", "Z", "0", "-", "+", "=", "a", " "] {
        assert_eq!(editable_key(&ch(c)), EditableKey::Swallow, "{c:?}");
    }
    for key in [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Backspace,
    ] {
        assert_eq!(editable_key(&key), EditableKey::Swallow, "{key:?}");
    }
}

#[test]
fn editable_fields_forward_only_escape_and_enter() {
    assert_eq!(editable_key(&Key::Escape), EditableKey::Escape);
    assert_eq!(editable_key(&Key::Enter), EditableKey::Enter);
}

#[test]
fn tab_is_left_to_bubble_for_the_modal_focus_trap() {
    assert_eq!(editable_key(&Key::Tab), EditableKey::PassThrough);
}

#[test]
fn a_focused_tile_consumes_exactly_the_grid_keys() {
    use domain::grid_focus::GridKey as G;
    for (key, expected) in [
        (Key::ArrowLeft, G::Left),
        (Key::ArrowRight, G::Right),
        (Key::ArrowUp, G::Up),
        (Key::ArrowDown, G::Down),
        (Key::PageUp, G::PageUp),
        (Key::PageDown, G::PageDown),
        (Key::Home, G::Home),
        (Key::End, G::End),
        (Key::Enter, G::Activate),
        (ch(" "), G::Activate),
    ] {
        assert_eq!(tile_key(&key, false), Some(expected), "{key:?}");
        assert_eq!(
            tile_key(&key, true),
            None,
            "{key:?} with Ctrl/Alt/Meta is not ours"
        );
    }
}

#[test]
fn every_other_key_bubbles_from_a_tile_to_the_viewer() {
    // Z, +, -, 0 and Escape are the viewer's; Tab is focus movement; letters are nobody's.
    for key in [
        Key::Escape,
        Key::Tab,
        Key::Backspace,
        Key::Delete,
        Key::Shift,
        ch("z"),
        ch("Z"),
        ch("+"),
        ch("="),
        ch("-"),
        ch("0"),
        ch("a"),
        ch("ab"),
    ] {
        assert_eq!(tile_key(&key, false), None, "{key:?} must bubble");
    }
}

#[test]
fn enter_is_a_descriptor_but_no_viewer_shortcut() {
    assert_eq!(descriptor_from(&Key::Enter, false), KeyDescriptor::Enter);
    assert_eq!(descriptor_from(&Key::Enter, true), KeyDescriptor::Other);
}

// ── RFC 050: F3 and the search field ─────────────────────────────────────────

#[test]
fn f3_carries_the_state_of_shift_and_nothing_else_does() {
    assert_eq!(
        descriptor_with_shift(&Key::F3, false, false),
        KeyDescriptor::F3 { shift: false }
    );
    assert_eq!(
        descriptor_with_shift(&Key::F3, false, true),
        KeyDescriptor::F3 { shift: true }
    );
    // Ctrl, Alt or Meta: not ours
    assert_eq!(
        descriptor_with_shift(&Key::F3, true, true),
        KeyDescriptor::Other
    );
    // other keys mean the same with Shift
    assert_eq!(
        descriptor_with_shift(&Key::Escape, false, true),
        KeyDescriptor::Escape
    );
    assert_eq!(
        descriptor_with_shift(&ch("z"), false, true),
        KeyDescriptor::Character('z')
    );
    assert_eq!(
        descriptor_from(&Key::F3, false),
        KeyDescriptor::F3 { shift: false }
    );
    assert_eq!(descriptor_from(&Key::F5, false), KeyDescriptor::Other);
}

fn field_key(key: &Key, shift: bool, composing: bool) -> SearchFieldKey {
    search_field_key(key, shift, false, composing)
}

#[test]
fn enter_in_the_search_field_submits_and_shift_enter_submits_backwards() {
    assert_eq!(
        field_key(&Key::Enter, false, false),
        SearchFieldKey::Submit { backward: false }
    );
    assert_eq!(
        field_key(&Key::Enter, true, false),
        SearchFieldKey::Submit { backward: true }
    );
}

#[test]
fn enter_escape_and_f3_that_belong_to_an_input_method_do_nothing() {
    for shift in [false, true] {
        for key in [Key::Enter, Key::Escape, Key::F3] {
            assert_eq!(
                field_key(&key, shift, true),
                SearchFieldKey::Ignore,
                "{key:?} (shift {shift}) while an input method owns the key"
            );
        }
    }
    // with a command key too: the input method still owns the key
    assert_eq!(
        search_field_key(&Key::F3, false, true, true),
        SearchFieldKey::Ignore
    );
}

#[test]
fn escape_without_an_input_method_still_closes_the_panel() {
    assert_eq!(
        field_key(&Key::Escape, false, false),
        SearchFieldKey::Field(EditableKey::Escape)
    );
}

#[test]
fn f3_bubbles_out_of_the_search_field_unless_a_command_key_is_held() {
    assert_eq!(field_key(&Key::F3, false, false), SearchFieldKey::FindStep);
    assert_eq!(field_key(&Key::F3, true, false), SearchFieldKey::FindStep);
    assert_eq!(
        search_field_key(&Key::F3, false, true, false),
        SearchFieldKey::Field(EditableKey::Swallow)
    );
}

#[test]
fn every_other_key_is_what_it_is_in_any_editable_field() {
    for key in [
        Key::Escape,
        Key::Tab,
        Key::Backspace,
        Key::ArrowLeft,
        Key::Home,
        Key::End,
        Key::F5,
        ch("a"),
        ch("z"),
        ch("-"),
        ch(" "),
    ] {
        assert_eq!(
            field_key(&key, false, false),
            SearchFieldKey::Field(editable_key(&key)),
            "{key:?}"
        );
        // the keys of a running composition (the arrows, Space, letters) are typing, not submit;
        // `Escape` is the exception (it cancels the conversion: see the test above)
        if key != Key::Escape {
            assert_eq!(
                field_key(&key, false, true),
                SearchFieldKey::Field(editable_key(&key)),
                "{key:?} while composing"
            );
        }
    }
}

// ---- the capture-phase guard against an input method's keys (RFC 050 § 5.5) ------------------------------
//
// The script is run under `node` against fake fields: it installs one `keydown` listener per field, in
// the capture phase, once however often it runs, and the listener stops `keyCode` 229 (an input method's
// key) and nothing else.

const GUARD_PROGRAM: &str = r#"
const mkField = () => ({ dataset: {}, listeners: [], addEventListener(type, fn, capture) { this.listeners.push({ type, fn, capture }); } });
const fields = [mkField(), mkField()];
const document = { querySelectorAll: (sel) => (sel === '.search-input' ? fields : []) };
const counts = () => fields.map((f) => f.listeners.length);
const out = {};
__SCRIPT__
out.after_first_run = counts();
__SCRIPT__
out.after_second_run = counts();
fields.push(mkField());
__SCRIPT__
out.after_a_third_field = counts();
out.kinds = fields.map((f) => f.listeners.map((l) => l.type + ':' + l.capture));
const stopped = (code) => { const e = { keyCode: code, stopped: false, stopPropagation() { this.stopped = true; } }; fields[0].listeners[0].fn(e); return e.stopped; };
out.stopped = { '229': stopped(229), '13': stopped(13), '27': stopped(27), '114': stopped(114), '65': stopped(65), '0': stopped(0) };
console.log(JSON.stringify(out));
"#;

fn guard_outcome() -> Option<serde_json::Value> {
    let program = GUARD_PROGRAM.replace("__SCRIPT__", SEARCH_FIELD_GUARD_SCRIPT);
    let text = crate::tests::node::run_node(&program)?;
    Some(serde_json::from_str(text.trim()).expect("node printed JSON"))
}

#[test]
fn the_guard_is_installed_once_per_field_in_the_capture_phase() {
    let Some(out) = guard_outcome() else { return };
    assert_eq!(out["after_first_run"], serde_json::json!([1, 1]));
    assert_eq!(
        out["after_second_run"],
        serde_json::json!([1, 1]),
        "running the script again must add nothing"
    );
    assert_eq!(
        out["after_a_third_field"],
        serde_json::json!([1, 1, 1]),
        "a field created later gets its own, the others keep theirs"
    );
    assert_eq!(
        out["kinds"][0],
        serde_json::json!(["keydown:true"]),
        "a keydown listener in the capture phase"
    );
}

#[test]
fn the_guard_stops_an_input_methods_key_and_nothing_else() {
    let Some(out) = guard_outcome() else { return };
    assert_eq!(
        out["stopped"]["229"], true,
        "keyCode 229 is the input method's"
    );
    for code in ["13", "27", "114", "65", "0"] {
        assert_eq!(
            out["stopped"][code], false,
            "keyCode {code} must reach the app"
        );
    }
}

#[test]
fn the_guard_script_keeps_its_line_structure() {
    // As for the other scripts: a `//` comment after code on one line would comment out the rest.
    for line in SEARCH_FIELD_GUARD_SCRIPT.lines() {
        if let Some(at) = line.find("//") {
            assert!(line[..at].trim().is_empty(), "comment after code: {line}");
        }
    }
    for (open, close) in [('{', '}'), ('(', ')'), ('[', ']')] {
        assert_eq!(
            SEARCH_FIELD_GUARD_SCRIPT.matches(open).count(),
            SEARCH_FIELD_GUARD_SCRIPT.matches(close).count()
        );
    }
}
