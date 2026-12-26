// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The launcher: install detection, settings, mod overview, starting the game.
//! Design: `docs/ARCHITECTURE.md` §14, `docs/adr/0003-launcher-ui-egui.md`.

mod app;
mod icon;
mod scan;
mod server;
mod system_fonts;
mod theme;
mod ui;
mod updates;
mod window;

pub use app::Tab;
pub use icon::{named, window_icon};
pub use scan::{stored_list, to_settings};
pub use window::{LaunchOptions, run};

/// Error that stops the launcher.
#[derive(Debug, thiserror::Error)]
pub enum LauncherError {
    /// The window or event loop failed.
    #[error("window: {0}")]
    Window(String),
    /// Rendering could not start.
    #[error(transparent)]
    Render(#[from] abyssal_render::RenderError),
}
