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
