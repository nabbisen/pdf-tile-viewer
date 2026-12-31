//! Document viewer screen (M9: viewport-aware rendering, scroll tracking).

mod columns;
mod grid_size;
mod persistence;
mod render;
mod search_move;
mod settle_watch;
mod shortcuts;
mod toolbar;

use shortcuts::LayerFlags;
use toolbar::ViewerToolbar;

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::document::eval;
use dioxus::html::geometry::PixelsVector2D;
use dioxus::html::{MountedData, ScrollBehavior};
use dioxus::prelude::*;

use app_services::navigation_service::NavigationService;
use app_services::platform::reveal_in_file_manager;
use app_services::render_service::RenderService;
use app_services::session_service::SessionService;
use app_services::settings_service::SettingsStore;
use domain::document::PageIndex;
use domain::grid_focus::{GridKey, anchor_page, first_visible_row, grid_move, tab_stop_page};
use domain::layout::{PagesPerRowMode, ScaleChange, ViewerScale};
use domain::scrolling::{ScrollPoint, ScrollSize, scroll_target};
use domain::search::{Direction, MatchRef, PageHighlightSet, PageSearchSummary};
use domain::settings::{AppSettingsV1, DEFAULT_SCALE, PagesPerRowPreference};
use domain::shortcuts::{Dismissal, ScrollStep, ShortcutAction};

use crate::components::modal;
use crate::components::outline_panel::{OutlinePanel, OutlinePanelState};
use crate::components::search_panel::{
    SearchPanel, announce, forget_search, request_stop, running_job, stop_search_for_zen,
};
use crate::components::settings_dialog::SettingsResetEpoch;
use crate::components::tile_grid::TileGrid;
use crate::components::viewer_controls::ViewerControls;
use crate::components::zoom_overlay::ZoomOverlay;
use crate::i18n::failure;
use crate::i18n::{Locale, MessageKey, t};
use crate::settings_notice::SettingsNotice;
use crate::state::{OpenDocumentView, Phase, SearchMove, SearchState, TileImageState, TileImages};

#[component]
pub fn Viewer(view: OpenDocumentView, mut phase: Signal<Phase>) -> Element {
    let locale: Memo<Locale> = use_context();
    let settings: Signal<AppSettingsV1> = use_context();
    let SettingsResetEpoch(reset_epoch) = use_context();
    let settings_store: SettingsStore = use_context();
    let settings_notice: Signal<Option<SettingsNotice>> = use_context();
    let navigation_service: NavigationService = use_context();
    let render_service: RenderService = use_context();
    let session_service: SessionService = use_context();

    let session = view.session.clone();

    // The viewer owns the open session: leaving it (back to the dashboard) closes the
    // session in every cache and in the engine (RFC 035). Plain values only, no `spawn`.
    use_drop({
        let (id, generation) = (session.id, session.generation);
        move || session_service.close(id, generation)
    });
    let page_count = session.pages.len();
    let display_name = session.display_name.clone();
    let doc_path = match &session.source {
        domain::document::DocumentSource::LocalFile { path, .. } => Some(path.clone()),
    };

    // ── Viewer signals ────────────────────────────────────────────────────
    let mut scale = use_signal(|| settings.read().viewer.default_scale);
    let mut mode = use_signal(|| mode_of(&settings.read().viewer.pages_per_row));
    let mut show_page_numbers = use_signal(|| settings.read().viewer.show_page_numbers);
    let mut zen_mode: Signal<bool> = use_signal(|| false);
    let mut show_outline: Signal<bool> = use_signal(|| false);
    let mut show_search: Signal<bool> = use_signal(|| false);
    // The page area's settled size (RFC 041): until its first report, the starting values.
    let viewport_width: Signal<f32> = use_signal(|| grid_size::DEFAULT_GRID_WIDTH_PX);
    let mut viewport_height: Signal<f32> = use_signal(|| grid_size::DEFAULT_GRID_HEIGHT_PX);
    let on_grid_resize = grid_size::use_grid_size(viewport_width, viewport_height);
    let mut scroll_y: Signal<f32> = use_signal(|| 0.0);
    let mut tile_images: Signal<TileImages> = use_signal(|| {
        session
            .pages
            .iter()
            .map(|p| (p.page_index, TileImageState::Pending))
            .collect()
    });
    let mut render_gen: Signal<u64> = use_signal(|| 0u64);
    let mut reveal_error: Signal<Option<MessageKey>> = use_signal(|| None);
    let search_state: Signal<SearchState> = use_signal(SearchState::default);
    // Counts the changes of the search status line that are to be heard (RFC 050 § 5.3).
    let status_seq: Signal<u64> = use_signal(|| 0);
    let outline_state: Signal<OutlinePanelState> = use_signal(|| OutlinePanelState::Idle);
    let mut zoom_page: Signal<Option<PageIndex>> = use_signal(|| None);
    // The scrolling element of the grid (`main#viewer-scroll`), kept for the scrolling keys (RFC 042).
    let mut scroll_element: Signal<Option<Rc<MountedData>>> = use_signal(|| None);
    // Page focus (RFC 042 § 5.2): the tile that last had focus (the roving tab stop), and the first
    // row in view. The row is a coarse value on purpose: it changes once per row of tiles, not on
    // every scroll event, so the grid is not rebuilt while the page scrolls.
    let mut focused_page: Signal<Option<PageIndex>> = use_signal(|| None);
    let mut scroll_row: Signal<usize> = use_signal(|| 0);
    let page_descriptors = session.pages.clone();
    let rs_for_search = render_service.clone();

    // ── Outline loading, viewport measurement and persistence (see `persistence.rs`) ──
    persistence::use_outline_loader(
        navigation_service.clone(),
        session.id,
        session.generation,
        show_outline,
        outline_state,
    );
    persistence::use_window_size_persistence(settings_store.clone(), settings_notice);

    // ── Layout memo ────────────────────────────────────────────────────────
    let layout = columns::use_layout(
        session.pages.clone(),
        viewport_width,
        scale,
        mode,
        show_page_numbers,
    );

    // After the layout changed: a tile that has focus stays in view (RFC 042 § 5.2). When the page area
    // re-flowed the grid (a new number of columns at the same scale and mode, RFC 041 § 5.4) the page that
    // was first in view stays in view; the focused tile wins over that.
    let previous_layout = use_hook(|| Rc::new(RefCell::new(None::<columns::Previous>)));
    use_effect(move || {
        let now = columns::Previous {
            layout: layout.read().clone(),
            scale: *scale.peek(),
            mode: *mode.peek(),
        };
        let anchor = previous_layout
            .borrow()
            .as_ref()
            .and_then(|before| columns::reflow_scroll(before, &now, *scroll_y.peek()));
        *previous_layout.borrow_mut() = Some(now);
        match anchor {
            Some(y) => modal::keep_place_after_reflow(y),
            None => modal::keep_focused_tile_in_view(),
        }
    });

    // ── Viewport-aware render scheduling (M9 RFC 007 §8) ──────────────────
    let session_eff = view.session.clone();
    use_effect(move || {
        let current_gen = *render_gen.read();
        render::schedule_visible_renders(
            layout.read().clone(),
            *scroll_y.read(),
            *viewport_height.read(),
            scale,
            current_gen,
            session_eff.id,
            session_eff.generation,
            tile_images,
            render_gen,
            render_service.clone(),
        );
    });

    persistence::use_viewer_settings_persistence(
        settings_store.clone(),
        settings,
        settings_notice,
        scale,
        mode,
        show_page_numbers,
    );

    // ── Helpers ────────────────────────────────────────────────────────────
    // After a scale change: tiles that have no image yet go back to `Pending`; tiles that
    // are `Ready` keep their (now stale-scale) image on screen and are re-rendered by the
    // scheduler (`tile_needs_render`). Resetting them would flash blank tiles.
    let mut invalidate = move || {
        let mut images = tile_images.write();
        for state in images.values_mut() {
            if !matches!(state, TileImageState::Ready { .. }) {
                *state = TileImageState::Pending;
            }
        }
        drop(images);
        let next = *render_gen.peek() + 1;
        render_gen.set(next);
    };
    let mut change_scale = move |change: ScaleChange| {
        // Read in its own statement: no guard may be alive when `set` runs (RFC 039).
        let current = *scale.peek();
        if let Some(next) = ViewerScale::next(current, change) {
            scale.set(next);
            invalidate();
        }
    };

    // "Reset all settings" (RFC 044 § 4.4) reaches an open viewer: scale, columns and page numbers
    // take the reset values. Only a completed reset changes the counter, so an ordinary change of
    // the settings never overwrites what the user has just set here.
    let mut reset_seen = use_signal(|| *reset_epoch.peek());
    use_effect(move || {
        let epoch_now = *reset_epoch.read();
        if epoch_now == *reset_seen.peek() {
            return;
        }
        reset_seen.set(epoch_now);
        let viewer = settings.peek().viewer.clone();
        mode.set(mode_of(&viewer.pages_per_row));
        show_page_numbers.set(viewer.show_page_numbers);
        // Read in its own statement: no guard may be alive when `set` runs (RFC 039).
        let current = *scale.peek();
        if let Some(next) = ViewerScale::next(current, ScaleChange::To(viewer.default_scale)) {
            scale.set(next);
            invalidate();
        }
    });

    // Closing the transient panels returns focus to the button that opened them (RFC 033 § 5.5).
    // Closing the panel stops a running search (RFC 049 § 9a R3): the panel is where its progress and its
    // Stop live, and no work may be left whose result would appear later while `F3` is live.
    let search_engine = rs_for_search.engine.clone();
    let close_engine = search_engine.clone();
    let close_search = Callback::new(move |_: ()| {
        forget_search(&close_engine, search_state);
        show_search.set(false);
        modal::focus_by_id("viewer-search-button");
    });
    // Zen hides the panel (it is not rendered, so its reader is gone) and with it the way to stop or see
    // the search: a running search is stopped and the viewer writes the stopped state itself ("Search
    // stopped", no page numbers); the panel shows that line when it returns. Results are untouched.
    let zen_engine = search_engine.clone();
    use_effect(move || {
        if *zen_mode.read() {
            stop_search_for_zen(&zen_engine, search_state);
        }
    });
    let mut close_outline = move || {
        show_outline.set(false);
        modal::focus_by_id("viewer-outline-button");
    };
    // Leaving Zen focuses the toolbar's Zen button; entering Zen focuses the viewer container
    // (the toolbar button disappears with the toolbar, which would drop focus to the page body).
    // A page tile that has focus keeps it in both directions: the grid stays (RFC 042 § 5.2).
    let mut was_zen = use_signal(|| false);
    use_effect(move || {
        let zen_now = *zen_mode.read();
        let before = *was_zen.peek();
        if zen_now != before {
            was_zen.set(zen_now);
            modal::focus_by_id_unless_tile(if zen_now {
                "viewer-root"
            } else {
                "viewer-zen-button"
            });
        }
    });
    // The single dispatcher of the shortcut resolver (RFC 033 § 5.3).
    // Take the view to a search match (RFC 050 § 5.4): buttons, `Enter`, `F3`, and a finished search.
    let descriptors_for_moves = session.pages.clone();
    let request_move = Callback::new(move |request: SearchMove| {
        // Read in their own statements: no guard may be alive across an await.
        let element = scroll_element.peek().clone();
        let layout_now = layout.peek().clone();
        spawn(move_to_match(
            element,
            search_state,
            status_seq,
            layout_now,
            descriptors_for_moves.clone(),
            request,
        ));
    });
    let stop_engine = search_engine.clone();
    let mut dispatch = move |action: ShortcutAction| match action {
        ShortcutAction::ToggleZen => zen_mode.toggle(),
        ShortcutAction::ScaleUp => change_scale(ScaleChange::By(0.2)),
        ShortcutAction::ScaleDown => change_scale(ScaleChange::By(-0.2)),
        // One fixed target (RFC 044 follow-up): the program's default, not a value from the
        // settings (those follow the viewer) and not one that belongs to the document.
        ShortcutAction::ResetScale => change_scale(ScaleChange::To(DEFAULT_SCALE)),
        ShortcutAction::Dismiss(Dismissal::Dialog | Dismissal::Zoom) => zoom_page.set(None),
        ShortcutAction::Dismiss(Dismissal::Search) => close_search.call(()),
        // A running search is stopped first; the panel stays (the next `Escape` closes it).
        ShortcutAction::Dismiss(Dismissal::StopSearch) => request_stop(&stop_engine, search_state),
        ShortcutAction::Dismiss(Dismissal::Outline) => close_outline(),
        ShortcutAction::Dismiss(Dismissal::Zen) => zen_mode.set(false),
        // Escape never leaves the document (RFC 033 § 12): Back is the way to the dashboard.
        ShortcutAction::Dismiss(Dismissal::NothingToDismiss) => {}
        ShortcutAction::Scroll(step) => {
            // Read in its own statement: no guard may be alive while the scroll task runs.
            let element = scroll_element.peek().clone();
            if let Some(element) = element {
                spawn(scroll_grid(element, step));
            }
        }
        // `F3` / `Shift+F3` (RFC 050 § 5.2): with the panel closed it opens first (the position is
        // shown and spoken by its status line), then the view moves. The root handler only lets
        // these actions through when results exist.
        ShortcutAction::SearchNext | ShortcutAction::SearchPrevious => {
            if !*show_search.peek() {
                show_search.set(true);
            }
            request_move.call(SearchMove::Step(if action == ShortcutAction::SearchNext {
                Direction::Next
            } else {
                Direction::Previous
            }));
        }
        // zoom-layer actions belong to the zoom overlay, which never lets them reach this handler
        ShortcutAction::ZoomScaleUp
        | ShortcutAction::ZoomScaleDown
        | ShortcutAction::ZoomPrev
        | ShortcutAction::ZoomNext
        | ShortcutAction::ZoomFirst
        | ShortcutAction::ZoomLast => {}
    };
    let on_tile_focus = Callback::new(move |page: PageIndex| {
        if *focused_page.peek() != Some(page) {
            focused_page.set(Some(page));
        }
    });
    let on_tile_key = Callback::new(move |(page, key): (PageIndex, GridKey)| {
        if key == GridKey::Activate {
            zoom_page.set(Some(page));
            return;
        }
        // Read in their own statements: no guard may be alive across the await.
        let element = scroll_element.peek().clone();
        let layout_now = layout.peek().clone();
        let fallback = (*scroll_y.peek(), *viewport_height.peek());
        spawn(move_page_focus(element, layout_now, page, key, fallback));
    });
    let on_jump = Callback::new(move |idx: usize| scroll_tile_into_view(PageIndex(idx)));
    let on_outline_navigate = Callback::new(move |idx: PageIndex| scroll_tile_into_view(idx));
    let reveal_path = doc_path.clone();
    let on_reveal = Callback::new(move |_| {
        if let Some(ref p) = reveal_path
            && let Err(e) = reveal_in_file_manager(p)
        {
            reveal_error.set(Some(failure::platform_failed(&e)));
        }
    });

    let search_summaries: Vec<PageSearchSummary> = match &*search_state.read() {
        SearchState::Results { results, .. } => results.pages.clone(),
        _ => Vec::new(),
    };
    let search_highlights: Vec<PageHighlightSet> = match &*search_state.read() {
        SearchState::Results { highlights, .. } => highlights.pages.clone(),
        _ => Vec::new(),
    };
    let current_match: Option<MatchRef> = match &*search_state.read() {
        SearchState::Results { current, .. } => *current,
        _ => None,
    };
    let in_zen = *zen_mode.read();
    // The one tab stop of the grid. The scroll row is read only while no tile has had focus.
    let tab_stop = {
        let focused = *focused_page.read();
        let row = if focused.is_none() {
            *scroll_row.read()
        } else {
            0
        };
        tab_stop_page(&layout.read(), focused, row)
    };

    rsx! {
        div {
            id: "viewer-root",
            class: if in_zen { "viewer zen" } else { "viewer" },
            tabindex: "0",
            // A freshly opened document starts with the viewer focused, so shortcuts work at once.
            onmounted: move |evt: Event<MountedData>| {
                spawn(async move {
                    let _ = evt.set_focus(true).await;
                });
            },
            onkeydown: move |evt: Event<KeyboardData>| {
                // Each read in its own statement: no guard may be alive when a signal is set.
                let zoom_open = zoom_page.peek().is_some();
                let search_open = *show_search.peek();
                let outline_open = *show_outline.peek();
                let zen = *zen_mode.peek();
                let has_results = matches!(*search_state.peek(), SearchState::Results { .. });
                let search_running = running_job(&search_state.peek()).is_some();
                if let Some(action) = shortcuts::action_for_key(
                    &evt.data(),
                    LayerFlags { zoom_open, search_open, outline_open, search_running },
                    zen,
                ) {
                    // `F3` without results is nobody's: left alone, not consumed (RFC 050 § 5.7).
                    if !shortcuts::is_taken(action, has_results) {
                        return;
                    }
                    // The key is ours: the web view must not also act on it (it would scroll a
                    // second time). Keys without an action are left alone.
                    evt.prevent_default();
                    dispatch(action);
                }
            },
            onwheel: move |evt: Event<WheelData>| {
                if evt.modifiers().ctrl() {
                    evt.prevent_default();
                    let d = evt.delta().strip_units().y;
                    change_scale(ScaleChange::By(if d < 0.0 { 0.2 } else { -0.2 }));
                }
            },

            if !in_zen {
                ViewerToolbar {
                    display_name: display_name.clone(),
                    can_reveal: doc_path.is_some(),
                    show_outline,
                    show_search,
                    zen_mode,
                    zoom_open: zoom_page.read().is_some(),
                    reveal_error,
                    on_reveal,
                    phase,
                }
            }

            if !in_zen && *show_search.read() {
                SearchPanel {
                    engine: search_engine.clone(),
                    session_id: view.session.id,
                    generation: view.session.generation,
                    search_state,
                    status_seq,
                    on_move: request_move,
                    on_close: close_search,
                }
            }

            if !in_zen {
                ViewerControls { page_count, scale, mode, show_page_numbers, displayed_columns: displayed_columns(&layout.read()), on_jump }
            }

            // Tile grid — scroll position feeds the render scheduler.
            div { class: "viewer-body",
                if !in_zen && *show_outline.read() {
                    OutlinePanel {
                        state: outline_state.read().clone(),
                        on_close: Callback::new(move |_| close_outline()),
                        on_navigate: on_outline_navigate,
                    }
                }

                // The tile grid is the page's main landmark (kept in zen mode, where the heading is
                // present for assistive technology only).
                main {
                    id: "viewer-scroll",
                    class: "tile-grid-scroll",
                    onmounted: move |evt: Event<MountedData>| scroll_element.set(Some(evt.data())),
                    onresize: move |evt| on_grid_resize.call(evt),
                    onscroll: move |evt: Event<ScrollData>| {
                        scroll_y.set(evt.scroll_top() as f32);
                        // Coarse: only a change of the first visible row is a change of the tab stop.
                        let row = first_visible_row(&layout.peek().rows, evt.scroll_top() as f32);
                        if *scroll_row.peek() != row {
                            scroll_row.set(row);
                        }
                        // `render_gen` counts changes of the **scale**: `invalidate` bumps it, and it is called
                        // only after a change of the scale (`change_scale`, and a "Reset all settings" that
                        // changes it). It starts at 0 in every viewer, so a new document is a new count; a
                        // resize and a change of the columns do not bump it. A render that was started before
                        // a bump is dropped when it finishes (`render.rs`). A scroll is not a change of the
                        // scale: the scheduling effect reads `scroll_y` and `viewport_height`, so a scroll
                        // re-runs it without a bump; a bump per scroll event made the scheduler drop about
                        // half of the finished renders during a scroll (RFC 049, measured). Do not bump it here.
                        let h = evt.client_height() as f32;
                        if h > 0.0 { viewport_height.set(h); }
                    },
                    TileGrid {
                        layout: layout.read().clone(),
                        tile_images,
                        show_page_numbers: *show_page_numbers.read(),
                        search_summaries,
                        search_highlights: search_highlights.clone(),
                        current_match,
                        page_descriptors: session.pages.clone(),
                        on_tile_click: Some(Callback::new(move |idx: PageIndex| {
                            zoom_page.clone().set(Some(idx));
                        })),
                        // TileGrid no longer owns the scroll container — the viewer does.
                        scroll_container_id: "viewer-scroll-inner".to_string(),
                        tab_stop,
                        on_tile_focus,
                        on_tile_key,
                    }
                }
            }

            if zoom_page.read().is_some() {
                ZoomOverlay {
                    document_id: view.session.id,
                    generation: view.session.generation,
                    page_index: zoom_page,
                    page_count,
                    search_highlights,
                    current_match,
                    page_descriptors,
                    on_internal_link: Callback::new(move |idx: PageIndex| {
                        zoom_page.clone().set(Some(idx));
                        scroll_tile_into_view(idx);
                    }),
                    on_close: Callback::new(move |_| zoom_page.clone().set(None)),
                }
            }

            if in_zen {
                h1 { class: "sr-only", "{display_name}" }
                button {
                    class: "zen-exit-btn",
                    title: t(locale(), MessageKey::ZenModeExit),
                    "aria-label": t(locale(), MessageKey::ZenModeExit),
                    onclick: move |_| zen_mode.set(false),
                    "×"
                }
            }
        }
    }
}

fn mode_of(preference: &PagesPerRowPreference) -> PagesPerRowMode {
    match preference {
        PagesPerRowPreference::Auto => PagesPerRowMode::Auto,
        PagesPerRowPreference::Fixed(n) => PagesPerRowMode::Fixed(*n),
    }
}

/// Columns the grid shows right now: the tile count of its widest row.
fn displayed_columns(layout: &domain::layout::TileLayout) -> usize {
    layout
        .rows
        .iter()
        .map(|row| row.tile_indices.len())
        .max()
        .unwrap_or(1)
}

/// Scroll the grid for a scrolling key (RFC 042 § 5.1): read the offset and the sizes, let the
/// domain compute the target, jump there at once (no animation, so a held key stays smooth). If the
/// web view cannot answer, nothing happens.
async fn scroll_grid(element: Rc<MountedData>, step: ScrollStep) {
    let (Ok(offset), Ok(content), Ok(view)) = (
        element.get_scroll_offset().await,
        element.get_scroll_size().await,
        element.get_client_rect().await,
    ) else {
        return;
    };
    let target = scroll_target(
        step,
        ScrollPoint {
            x: offset.x as f32,
            y: offset.y as f32,
        },
        ScrollSize {
            width: view.size.width as f32,
            height: view.size.height as f32,
        },
        ScrollSize {
            width: content.width as f32,
            height: content.height as f32,
        },
    );
    let _ = element
        .scroll(
            PixelsVector2D::new(f64::from(target.x), f64::from(target.y)),
            ScrollBehavior::Instant,
        )
        .await;
}

/// Move the focus for a grid key pressed on tile `page` (RFC 042 § 5.2). The offset and the viewport
/// height are read from the scroller itself (the signals lag one scroll event behind); if the web
/// view cannot answer, the signals' last values are used. The move starts from the first tile in
/// view when `page` is entirely out of view (the visible-anchor rule).
async fn move_page_focus(
    element: Option<Rc<MountedData>>,
    layout: domain::layout::TileLayout,
    page: PageIndex,
    key: GridKey,
    fallback: (f32, f32),
) {
    let (mut scroll_top, mut viewport_h) = fallback;
    if let Some(element) = element {
        if let Ok(offset) = element.get_scroll_offset().await {
            scroll_top = offset.y as f32;
        }
        if let Ok(view) = element.get_client_rect().await {
            viewport_h = view.size.height as f32;
        }
    }
    let from = anchor_page(&layout, page, scroll_top, viewport_h);
    if let Some(to) = grid_move(&layout.rows, key, from, viewport_h) {
        modal::focus_tile(to.0);
    }
}

/// Take the view to a search match (RFC 050 § 5.4): read the scroller's offset and sizes, let
/// [`search_move::plan_move`] choose the match and the offset, record the match in the state (the
/// status line and the overlays follow) and scroll there at once. The focus does not move. The state
/// is read again after the awaits: a search that started meanwhile ends the move.
async fn move_to_match(
    element: Option<Rc<MountedData>>,
    mut search_state: Signal<SearchState>,
    status_seq: Signal<u64>,
    layout: domain::layout::TileLayout,
    descriptors: Vec<domain::document::PageDescriptor>,
    request: SearchMove,
) {
    let (mut offset, mut viewport, mut content) = (
        ScrollPoint::default(),
        ScrollSize::default(),
        ScrollSize {
            width: layout.content_width_px,
            height: layout.content_height_px,
        },
    );
    if let Some(element) = &element
        && let (Ok(o), Ok(c), Ok(v)) = (
            element.get_scroll_offset().await,
            element.get_scroll_size().await,
            element.get_client_rect().await,
        )
    {
        offset = ScrollPoint {
            x: o.x as f32,
            y: o.y as f32,
        };
        content = ScrollSize {
            width: c.width as f32,
            height: c.height as f32,
        };
        viewport = ScrollSize {
            width: v.size.width as f32,
            height: v.size.height as f32,
        };
    }
    let plan = {
        let state = search_state.peek();
        let SearchState::Results {
            results,
            highlights,
            current,
            ..
        } = &*state
        else {
            return;
        };
        search_move::plan_move(&search_move::MoveInput {
            results,
            highlights: &highlights.pages,
            descriptors: &descriptors,
            layout: &layout,
            current: *current,
            request,
            offset,
            viewport,
            content,
        })
    };
    let Some(plan) = plan else {
        return;
    };
    if let SearchState::Results {
        current, wrapped, ..
    } = &mut *search_state.write()
    {
        *current = Some(plan.target);
        *wrapped = plan.wrapped;
    }
    // Each move is announced anew, also when its text equals the last one (one match, wrapping).
    announce(status_seq);
    if let Some(element) = element
        && plan.scroll_to != offset
    {
        let _ = element
            .scroll(
                PixelsVector2D::new(f64::from(plan.scroll_to.x), f64::from(plan.scroll_to.y)),
                ScrollBehavior::Instant,
            )
            .await;
    }
}

fn scroll_tile_into_view(idx: PageIndex) {
    let _ = eval(&format!(
        "document.getElementById('tile-{}')?.scrollIntoView({{behavior:'smooth',block:'start'}})",
        idx.0
    ));
}
