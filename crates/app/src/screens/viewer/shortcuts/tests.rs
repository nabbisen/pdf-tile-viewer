use super::*;

#[test]
fn the_top_layer_is_zoom_then_search_then_outline_then_base() {
    let flags = |zoom_open, search_open, outline_open| LayerFlags {
        zoom_open,
        search_open,
        outline_open,
        search_running: false,
    };
    assert_eq!(top_layer(flags(true, true, true)), Layer::Zoom);
    assert_eq!(top_layer(flags(false, true, true)), Layer::Search);
    assert_eq!(top_layer(flags(false, false, true)), Layer::Outline);
    assert_eq!(top_layer(flags(false, false, false)), Layer::Base);
    assert_eq!(top_layer(LayerFlags::default()), Layer::Base);
}

#[test]
fn next_and_previous_match_are_taken_only_when_there_are_results() {
    use domain::shortcuts::{Dismissal, ScrollStep};
    for action in [ShortcutAction::SearchNext, ShortcutAction::SearchPrevious] {
        assert!(is_taken(action, true), "{action:?} with results");
        assert!(
            !is_taken(action, false),
            "{action:?} without results is nobody's"
        );
    }
    // every other action is taken either way
    for action in [
        ShortcutAction::ToggleZen,
        ShortcutAction::ScaleUp,
        ShortcutAction::Scroll(ScrollStep::PageDown),
        ShortcutAction::Dismiss(Dismissal::Search),
    ] {
        assert!(is_taken(action, false), "{action:?}");
        assert!(is_taken(action, true), "{action:?}");
    }
}
