//! Shared foundations for every abyssal crate: version handling, logging setup
//! and small utilities that have no better home.

pub mod logging;
pub mod version;

pub use version::{GameVersion, SUPPORTED_GAME_VERSIONS};

/// Version of abyssal itself (from `Cargo.toml`).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
