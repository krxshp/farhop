//! Pure Rust core for Farhop. This crate has no Tauri or GUI dependencies.

pub mod importers;
pub mod launcher;
pub mod mdns;
pub mod model;
pub mod protocols;
pub mod recents;
pub mod reconciler;
pub mod secrets;
pub mod status;
pub mod storage;
pub mod tailscale_api;
pub mod tailscale_cli;
pub mod wol;

pub use model::*;

/// Returns the `farhop-core` crate version.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_version_matches_package() {
        assert_eq!(core_version(), env!("CARGO_PKG_VERSION"));
        assert!(!core_version().is_empty());
    }
}
