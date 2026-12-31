//! Keyboard shortcut resolver (RFC 033 § 5.2, § 5.4).
//!
//! The one place that maps a key to an action in the current context. Pure: no Dioxus, no
//! platform types, so the whole matrix is unit-tested without a GUI. The app converts its key
//! events to [`KeyDescriptor`] and dispatches the returned [`ShortcutAction`]; modal layers call
//! the same function with their own layer and stop the event at their root.

/// Top-most visible layer, lowest to highest. Search and outline are transient panels, zoom and
/// dialog are modal. Zen is a mode ([`ShortcutContext::zen`]), not a layer.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Layer {
    Base,
    Outline,
    Search,
    Zoom,
    /// External-link dialog or password prompt.
    Dialog,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShortcutContext {
    /// Top-most layer whose open flag is set (the caller does not need to know what is visible).
    pub top_layer: Layer,
    pub zen: bool,
    /// A search is running (RFC 049 § 9a R2): in the search layer `Escape` then stops it, and the panel
    /// stays; the panel closes only when none runs.
    pub search_running: bool,
}

impl ShortcutContext {
    /// The layer that actually receives the key: in Zen mode the search and outline panels are
    /// not rendered, so they are never dismissal or shortcut candidates even if their flags are set.
    pub fn effective_layer(self) -> Layer {
        match self.top_layer {
            Layer::Search | Layer::Outline if self.zen => Layer::Base,
            layer => layer,
        }
    }
}

/// A key event reduced to what the resolver needs. Keys pressed with Ctrl, Alt or Meta are
/// [`KeyDescriptor::Other`] (the app does that conversion): browser and system shortcuts are not ours.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyDescriptor {
    Character(char),
    Escape,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    PageUp,
    PageDown,
    Home,
    End,
    /// `Enter` (a tile opens the zoom view with it, RFC 042 § 5.2); no layer resolver action uses it.
    Enter,
    /// `F3`, with or without Shift (find next / previous, RFC 050 § 5.2). The only key whose descriptor
    /// carries Shift: every other key means the same with Shift held.
    F3 {
        shift: bool,
    },
    Other,
}

/// What `Escape` closes (RFC 033 § 5.4): exactly one thing per press.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dismissal {
    Dialog,
    Zoom,
    /// Close the search panel (no search is running).
    Search,
    /// Stop the running search; the panel stays open (RFC 049 § 9a R2). The next `Escape` closes it.
    StopSearch,
    Outline,
    Zen,
    /// Nothing is open: `Escape` does nothing. It never leaves the document (RFC 033 § 12); the
    /// **Back** button is the way to the dashboard.
    NothingToDismiss,
}

/// How a scrolling key moves the page grid (RFC 042 § 5.1). The sizes are the app's business: see
/// [`crate::scrolling::scroll_target`], which turns a step into a position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScrollStep {
    /// One viewport height minus the overlap, up.
    PageUp,
    /// One viewport height minus the overlap, down.
    PageDown,
    /// To the very top.
    Top,
    /// To the very bottom.
    Bottom,
    /// One fixed step up.
    LineUp,
    /// One fixed step down.
    LineDown,
    /// One fixed step to the left.
    LineLeft,
    /// One fixed step to the right.
    LineRight,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutAction {
    ToggleZen,
    ScaleUp,
    ScaleDown,
    ResetScale,
    ZoomScaleUp,
    ZoomScaleDown,
    ZoomPrev,
    ZoomNext,
    ZoomFirst,
    ZoomLast,
    Dismiss(Dismissal),
    /// Scroll the page grid (base, outline and search layers only; RFC 042 § 5.1).
    Scroll(ScrollStep),
    /// Go to the next / previous search match (`F3` / `Shift+F3`; base, outline and search layers,
    /// not in zen mode: the status line that shows the position is not there; RFC 050 § 5.2, § 5.7).
    SearchNext,
    SearchPrevious,
}

/// Resolve `key` in `ctx`.
pub fn resolve(ctx: ShortcutContext, key: &KeyDescriptor) -> Option<ShortcutAction> {
    use KeyDescriptor::*;
    use ShortcutAction::*;
    let layer = ctx.effective_layer();
    match layer {
        // No action resolves while a dialog is on top except dismissing it.
        Layer::Dialog => matches!(key, Escape).then_some(Dismiss(Dismissal::Dialog)),
        Layer::Zoom => match key {
            Escape => Some(Dismiss(Dismissal::Zoom)),
            ArrowLeft | PageUp => Some(ZoomPrev),
            ArrowRight | PageDown => Some(ZoomNext),
            Home => Some(ZoomFirst),
            End => Some(ZoomLast),
            Character('+' | '=') => Some(ZoomScaleUp),
            Character('-') => Some(ZoomScaleDown),
            _ => None,
        },
        Layer::Base | Layer::Outline | Layer::Search => match key {
            Character('z' | 'Z') => Some(ToggleZen),
            Character('+' | '=') => Some(ScaleUp),
            Character('-') => Some(ScaleDown),
            Character('0') => Some(ResetScale),
            F3 { shift } if !ctx.zen => Some(if *shift { SearchPrevious } else { SearchNext }),
            PageDown => Some(Scroll(ScrollStep::PageDown)),
            PageUp => Some(Scroll(ScrollStep::PageUp)),
            Home => Some(Scroll(ScrollStep::Top)),
            End => Some(Scroll(ScrollStep::Bottom)),
            ArrowDown => Some(Scroll(ScrollStep::LineDown)),
            ArrowUp => Some(Scroll(ScrollStep::LineUp)),
            ArrowRight => Some(Scroll(ScrollStep::LineRight)),
            ArrowLeft => Some(Scroll(ScrollStep::LineLeft)),
            Escape => Some(Dismiss(match layer {
                Layer::Search => search_escape(ctx.search_running),
                // (the effective layer is Search only outside Zen, where the panel is shown)
                Layer::Outline => Dismissal::Outline,
                _ if ctx.zen => Dismissal::Zen,
                _ => Dismissal::NothingToDismiss,
            })),
            _ => None,
        },
    }
}

/// What `Escape` does in the search layer (RFC 049 § 9a R2): **a running search is stopped first; the panel
/// closes only when none runs.** The one rule, used by the resolver (focus anywhere in the viewer) and by
/// the search panel's own fields, so the two can never disagree.
pub fn search_escape(search_running: bool) -> Dismissal {
    if search_running {
        Dismissal::StopSearch
    } else {
        Dismissal::Search
    }
}

/// Whether `key` scrolls the page grid in the base layers (RFC 042 § 5.1). A panel that has its own
/// use for these keys (the outline) stops exactly these from reaching the viewer.
pub fn is_scroll_key(key: &KeyDescriptor) -> bool {
    let ctx = ShortcutContext {
        top_layer: Layer::Base,
        zen: false,
        search_running: false,
    };
    matches!(resolve(ctx, key), Some(ShortcutAction::Scroll(_)))
}

#[cfg(test)]
mod tests;
