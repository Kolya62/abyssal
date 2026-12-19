// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Logging setup shared by the binary and tools.

use tracing_subscriber::EnvFilter;

/// Installs the global `tracing` subscriber that writes to stderr.
///
/// `RUST_LOG` overrides `default_filter` (e.g. `"info"` or `"abyssal_content=debug"`).
/// Calling it twice is harmless: the second call is ignored.
pub fn init(default_filter: &str) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    // An error here only means a subscriber is already installed (e.g. in tests).
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}
