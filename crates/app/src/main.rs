//! PDF Tile Viewer — Dioxus Desktop entrypoint (RFC 001, M9/beta).
//!
//! Boot order:
//! 1. Load settings once: restores the window size (RFC 008) and feeds the startup notice (RFC 031).
//! 2. Resolve + bind PDFium on the engine worker thread (RFC 003).
//! 3. Launch Dioxus Desktop with the configured window.

// `{:?}` in UI code is how internal error text reaches users (RFC 037 § 5.5); tests are exempt. The one
// sanctioned place is `i18n::failure::log_detail` (stderr, debug builds).
#![cfg_attr(not(test), warn(clippy::use_debug))]

mod app;
mod components;
mod i18n;
mod keys;
mod page_meta;
mod recent_files_state;
mod screens;
mod settings_apply;
mod settings_notice;
mod state;

use app_services::engine_boot;
use app_services::settings_service::SettingsStore;
use packaging::pdfium_bundle::PdfiumLoadMode;

#[cfg(test)]
mod tests;

fn main() {
    let mode = if cfg!(debug_assertions) {
        PdfiumLoadMode::Development
    } else {
        PdfiumLoadMode::ProductionBundled
    };
    let config = engine_boot::loader_config(mode, engine_boot::default_resource_root());

    let engine = match engine_boot::boot_engine(&config) {
        Ok((handle, thread)) => {
            std::mem::forget(thread);
            Ok(handle)
        }
        Err(e) => Err(e.to_string()),
    };
    state::install_boot_state(engine);

    // Restore saved window dimensions (RFC 008 §8). This is the one startup load: a damaged file is
    // moved aside by it, so the result is handed to `App` (which tells the user) instead of being
    // loaded a second time.
    let load = SettingsStore::at_default_location().load();
    let settings = load.settings.clone();
    state::install_settings_load(load);
    let win_w = settings.window.width.unwrap_or(1200).max(400) as f64;
    let win_h = settings.window.height.unwrap_or(800).max(300) as f64;

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new().with_window(
                dioxus::desktop::WindowBuilder::new()
                    .with_title(page_meta::first_window_title(settings.ui.locale.as_deref()))
                    .with_inner_size(dioxus::desktop::LogicalSize::new(win_w, win_h)),
            ),
        )
        .launch(app::App);
}
