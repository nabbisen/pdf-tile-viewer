//! Keyboard plumbing shared by the viewer and its layers (RFC 033 § 5.3).
//!
//! * [`key_descriptor`] reduces a Dioxus key event to the domain's `KeyDescriptor`, the only input
//!   of the shortcut resolver.
//! * [`editable_field_keys`] is the one way to build the `onkeydown` of an `input`/`textarea`:
//!   keys typed into a field never reach the viewer's shortcut handler. A test
//!   (`tests/editable_fields.rs`) fails when an input is built without it.

use dioxus::prelude::*;

use domain::grid_focus::{GridKey, grid_key};
use domain::search::should_submit;
use domain::shortcuts::{KeyDescriptor, is_scroll_key};

/// Pure core of [`key_descriptor`]. `command` is true when Ctrl, Alt or Meta is held: those
/// combinations belong to the system or the web view, never to our shortcuts.
pub fn descriptor_from(key: &Key, command: bool) -> KeyDescriptor {
    descriptor_with_shift(key, command, false)
}

/// [`descriptor_from`] with the state of Shift: only `F3` carries it (RFC 050 § 5.2); every other key
/// means the same with or without Shift.
pub fn descriptor_with_shift(key: &Key, command: bool, shift: bool) -> KeyDescriptor {
    if command {
        return KeyDescriptor::Other;
    }
    match key {
        Key::F3 => KeyDescriptor::F3 { shift },
        Key::Escape => KeyDescriptor::Escape,
        Key::ArrowLeft => KeyDescriptor::ArrowLeft,
        Key::ArrowRight => KeyDescriptor::ArrowRight,
        Key::ArrowUp => KeyDescriptor::ArrowUp,
        Key::ArrowDown => KeyDescriptor::ArrowDown,
        Key::PageUp => KeyDescriptor::PageUp,
        Key::PageDown => KeyDescriptor::PageDown,
        Key::Home => KeyDescriptor::Home,
        Key::End => KeyDescriptor::End,
        Key::Enter => KeyDescriptor::Enter,
        Key::Character(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => KeyDescriptor::Character(c),
                _ => KeyDescriptor::Other,
            }
        }
        _ => KeyDescriptor::Other,
    }
}

pub fn key_descriptor(event: &KeyboardData) -> KeyDescriptor {
    let modifiers = event.modifiers();
    descriptor_with_shift(
        &event.key(),
        modifiers.ctrl() || modifiers.alt() || modifiers.meta(),
        modifiers.shift(),
    )
}

/// The grid key behind a key event on a focused tile, if it is one (RFC 042 § 5.2). `None` means the
/// key bubbles to the viewer untouched.
pub fn grid_key_of(event: &KeyboardData) -> Option<GridKey> {
    let modifiers = event.modifiers();
    tile_key(
        &event.key(),
        modifiers.ctrl() || modifiers.alt() || modifiers.meta(),
    )
}

/// Pure core of [`grid_key_of`]: the decision from a key and the "Ctrl, Alt or Meta held" flag.
pub fn tile_key(key: &Key, command: bool) -> Option<GridKey> {
    grid_key(&descriptor_from(key, command))
}

/// The `onkeydown` of a panel that keeps the scrolling keys for itself (the outline, RFC 042 § 5.1):
/// `PageUp`, `PageDown`, `Home`, `End` and the arrows stop here, so they do not also scroll the page
/// grid. Everything else (`Escape`, `Z`, `+`, `Tab`…) still bubbles to the viewer, and nothing is
/// prevented: the panel's own native keyboard behaviour stays. A test (`tests/own_scroll_keys.rs`)
/// fails when the outline panel is built without it.
pub fn own_scroll_keys() -> impl FnMut(Event<KeyboardData>) + 'static {
    move |event: Event<KeyboardData>| {
        let modifiers = event.modifiers();
        let command = modifiers.ctrl() || modifiers.alt() || modifiers.meta();
        if is_scrolling_key(&event.key(), command) {
            event.stop_propagation();
        }
    }
}

/// Pure core of [`own_scroll_keys`]: whether this key is one of the grid's scrolling keys. With
/// Ctrl, Alt or Meta held it is not (those are the system's, and the viewer ignores them too).
pub fn is_scrolling_key(key: &Key, command: bool) -> bool {
    is_scroll_key(&descriptor_from(key, command))
}

/// What an editable field does with a key (pure; see [`editable_field_keys`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditableKey {
    /// Forward to the dismissal callback; do not propagate.
    Escape,
    /// Run the field's action, if it has one; do not propagate.
    Enter,
    /// Typed into the field; do not propagate.
    Swallow,
    /// Left to bubble: `Tab` is navigation, never an action, and the enclosing modal layer needs
    /// it for its focus trap. No resolver action exists for it.
    PassThrough,
}

pub fn editable_key(key: &Key) -> EditableKey {
    match key {
        Key::Escape => EditableKey::Escape,
        Key::Enter => EditableKey::Enter,
        Key::Tab => EditableKey::PassThrough,
        _ => EditableKey::Swallow,
    }
}

/// The `onkeydown` of every editable control (text, number, search, password inputs, the scale
/// slider, checkboxes): stops propagation of every key except `Tab`, forwards `Escape` to
/// `on_escape` and `Enter` to `on_enter`. Default actions (typing, arrow keys on a slider) are
/// not prevented.
pub fn editable_field_keys(
    on_escape: Callback<()>,
    on_enter: Option<Callback<()>>,
) -> impl FnMut(Event<KeyboardData>) + 'static {
    move |event: Event<KeyboardData>| match editable_key(&event.key()) {
        EditableKey::PassThrough => {}
        EditableKey::Escape => {
            event.stop_propagation();
            on_escape.call(());
        }
        EditableKey::Enter => {
            event.stop_propagation();
            if let Some(on_enter) = on_enter {
                on_enter.call(());
            }
        }
        EditableKey::Swallow => event.stop_propagation(),
    }
}

/// What the search field does with a key (pure; see [`search_field_keys`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchFieldKey {
    /// Run the field's submit (`Enter`; `backward` for `Shift+Enter`); do not propagate.
    Submit { backward: bool },
    /// `Enter`, `Escape` or `F3` while an input method owns the key (`is_composing`): the key belongs
    /// to the input method (it confirms or cancels the conversion). Nothing runs; do not propagate;
    /// do not prevent the default.
    Ignore,
    /// `F3` / `Shift+F3`: left to bubble to the viewer, which finds the next / previous match.
    FindStep,
    /// Everything else: as in every editable field ([`editable_key`]).
    Field(EditableKey),
}

/// Pure core of [`search_field_keys`]. `command` is true when Ctrl, Alt or Meta is held;
/// `is_composing` is the key event's own flag (RFC 050 § 5.5). The other signature of an input
/// method's key (`keyCode` 229) never gets here: [`SEARCH_FIELD_GUARD_SCRIPT`] stops it first.
pub fn search_field_key(
    key: &Key,
    shift: bool,
    command: bool,
    is_composing: bool,
) -> SearchFieldKey {
    match key {
        Key::Enter if should_submit(is_composing) => SearchFieldKey::Submit { backward: shift },
        Key::Enter => SearchFieldKey::Ignore,
        Key::Escape | Key::F3 if is_composing => SearchFieldKey::Ignore,
        Key::F3 if !command => SearchFieldKey::FindStep,
        other => SearchFieldKey::Field(editable_key(other)),
    }
}

/// Run by the search field's `onmounted` (the field is created again whenever the panel is opened;
/// the script marks every field it has handled, so running it twice adds nothing). A `keydown` that
/// an input method has handled has `keyCode` 229 (WebKit gives the confirming `Enter` that code, and
/// delivers it **after** `compositionend`, with `isComposing` already false). A capture-phase
/// listener on the field stops such an event before Dioxus' root listener sees it, so neither
/// `Enter` nor `Escape` nor `F3` reaches the app while an input method owns the key. No state is
/// kept between events (the flag design of the first version was measured not to hold: the two events
/// arrive further apart than the flag lived).
pub const SEARCH_FIELD_GUARD_SCRIPT: &str = r#"
for (const field of document.querySelectorAll('.search-input')) {
  if (field.dataset.ptvImeGuard === '1') continue;
  field.dataset.ptvImeGuard = '1';
  field.addEventListener('keydown', (event) => {
    if (event.keyCode === 229) event.stopPropagation();
  }, true);
}
"#;

/// Installs [`SEARCH_FIELD_GUARD_SCRIPT`] on the search field(s) now in the page.
pub fn install_search_field_guard() {
    let _ = dioxus::document::eval(SEARCH_FIELD_GUARD_SCRIPT);
}

/// The `onkeydown` of the search field (RFC 050 § 5.2, § 5.5). Like [`editable_field_keys`] for every
/// key (typed characters, `Escape`, `Tab` and the rest behave exactly as in any field), except:
/// `Enter` goes through `should_submit` (an input method's `Enter` never submits) and reports
/// whether Shift was held; `F3` bubbles to the viewer, which steps through the matches; `Enter`,
/// `Escape` and `F3` with `is_composing()` true do nothing. A test (`tests/editable_fields.rs`)
/// accepts this helper in place of `editable_field_keys` for an input.
pub fn search_field_keys(
    on_escape: Callback<()>,
    on_submit: Callback<bool>,
) -> impl FnMut(Event<KeyboardData>) + 'static {
    move |event: Event<KeyboardData>| {
        let modifiers = event.modifiers();
        let command = modifiers.ctrl() || modifiers.alt() || modifiers.meta();
        match search_field_key(
            &event.key(),
            modifiers.shift(),
            command,
            event.is_composing(),
        ) {
            SearchFieldKey::Submit { backward } => {
                event.stop_propagation();
                on_submit.call(backward);
            }
            SearchFieldKey::Ignore => event.stop_propagation(),
            SearchFieldKey::FindStep => {}
            SearchFieldKey::Field(EditableKey::PassThrough) => {}
            SearchFieldKey::Field(EditableKey::Escape) => {
                event.stop_propagation();
                on_escape.call(());
            }
            SearchFieldKey::Field(EditableKey::Enter | EditableKey::Swallow) => {
                event.stop_propagation();
            }
        }
    }
}

#[cfg(test)]
mod tests;
