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

fn field_key(key: &Key, shift: bool, composing: bool, just_ended: bool) -> SearchFieldKey {
    search_field_key(key, shift, false, composing, just_ended)
}

#[test]
fn enter_in_the_search_field_submits_and_shift_enter_submits_backwards() {
    assert_eq!(
        field_key(&Key::Enter, false, false, false),
        SearchFieldKey::Submit { backward: false }
    );
    assert_eq!(
        field_key(&Key::Enter, true, false, false),
        SearchFieldKey::Submit { backward: true }
    );
}

#[test]
fn enter_that_belongs_to_an_input_method_never_submits() {
    for shift in [false, true] {
        assert_eq!(
            field_key(&Key::Enter, shift, true, false),
            SearchFieldKey::Ignore,
            "the composition is running"
        );
        assert_eq!(
            field_key(&Key::Enter, shift, false, true),
            SearchFieldKey::Ignore,
            "the composition ended in this turn"
        );
        assert_eq!(
            field_key(&Key::Enter, shift, true, true),
            SearchFieldKey::Ignore
        );
    }
}

#[test]
fn f3_bubbles_out_of_the_search_field_unless_a_command_key_is_held() {
    assert_eq!(
        field_key(&Key::F3, false, false, false),
        SearchFieldKey::FindStep
    );
    assert_eq!(
        field_key(&Key::F3, true, false, false),
        SearchFieldKey::FindStep
    );
    assert_eq!(
        search_field_key(&Key::F3, false, true, false, false),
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
            field_key(&key, false, false, false),
            SearchFieldKey::Field(editable_key(&key)),
            "{key:?}"
        );
        // the keys of a running composition (the arrows, Space, letters) are typing, not submit
        assert_eq!(
            field_key(&key, false, true, false),
            SearchFieldKey::Field(editable_key(&key)),
            "{key:?} while composing"
        );
    }
}
