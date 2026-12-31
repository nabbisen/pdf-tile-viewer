//! Pure data types and product rules for PDF Tile Viewer.
//!
//! Constraints (RFC 001 §7):
//! - No dependency on Dioxus, PDFium, or platform GUI APIs.
//! - No platform I/O. All types here are computable and testable in isolation.

pub mod document;
pub mod geometry;
pub mod grid_focus;
pub mod layout;
pub mod navigation;
pub mod recent_files;
pub mod render;
pub mod scrolling;
pub mod search;
pub mod settings;
pub mod settle;
pub mod shortcuts;
pub mod text;
