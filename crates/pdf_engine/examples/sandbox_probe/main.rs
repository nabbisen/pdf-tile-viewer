//! RFC 051 spikes S1 (Linux) and S2 (Windows, macOS): what can a child process be denied? A probe, **no PDFium**,
//! not shipped. Handoffs: `rfcs/handoffs/release-2.2.0/051-spike-s1-linux.md`, `…/051-spike-s2-windows-macos.md`;
//! governing text: RFC 051 § 5.5, § 7, § 9a R1 and R2(b), § 12.
//!
//! ```text
//! cargo run -p pdf_engine --example sandbox_probe -- [--world BASE] [--runs LIST] [--rows all|allowed]
//!                                                    [--no-lifecycle] [--mark]
//! ```
//!
//! Safety of the probe itself (RFC 051 § 9a R1, binding, on every system):
//! * Everything happens inside a **scratch world** this program creates (`BASE`, which must not exist yet; it is
//!   removed at the end, and only if it still holds the marker file this program wrote). Canaries and victims are
//!   files the probe creates. No real user file, home folder, profile, settings, key or credential is named.
//! * Actions aimed at "the parent" are aimed only at the probe's own parent role, **after** checking that it is
//!   the probe. What such an action could have read is **never printed, stored or logged**: only ALLOWED or DENIED.
//! * Network rows use loopback listeners the probe created; nothing is ever sent to any other address.
//! * Nothing here is part of the shipped app: the system crates are dev-dependencies of this example only.
//!
//! One file per system: `linux.rs` (S1), `windows.rs`, `macos.rs` (S2); `common.rs` holds what they share.

// Iteration gate (removed before the spike is closed): while the Windows and macOS probes are being tried on CI,
// they are compiled only when `--features sandbox-os-probe` is given, so `cargo test --workspace` stays green there.
#[allow(dead_code)]
mod common;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(target_os = "macos", feature = "sandbox-os-probe"))]
mod macos;
#[cfg(all(windows, feature = "sandbox-os-probe"))]
mod windows;

#[cfg(not(any(
    target_os = "linux",
    all(target_os = "macos", feature = "sandbox-os-probe"),
    all(windows, feature = "sandbox-os-probe")
)))]
fn main() {
    println!(
        "sandbox_probe: not enabled on this system (RFC 051 spikes: build with --features sandbox-os-probe)"
    );
}

#[cfg(target_os = "linux")]
fn main() {
    linux::main();
}

#[cfg(all(target_os = "macos", feature = "sandbox-os-probe"))]
fn main() {
    macos::main();
}

#[cfg(all(windows, feature = "sandbox-os-probe"))]
fn main() {
    windows::main();
}
