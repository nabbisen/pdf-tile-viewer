//! UI-layer tests: catalog completeness and locale resolution (RFC 017 §9), plural and failure
//! messages (RFC 037), and the grep-style guards (RFC 033 § 5.3, RFC 037 §§ 5.4–5.6).

mod accessibility_guards;
mod editable_fields;
mod engine_baseline_mirror;
mod grid_area_source;
mod i18n;
pub(crate) mod node;
mod own_scroll_keys;
mod picker_memory;
mod recent_files_guards;
mod save_errors;
mod scroll_generation;
mod search_field;
pub(crate) mod source_scan;
mod tile_keys;
mod window_size_source;
mod zoom_scale_memory;
