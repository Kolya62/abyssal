// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abyssal's own window icon (`assets/icon/`), shared by the launcher and the
//! game window. The Windows executable gets the same picture from
//! `assets/icon/abyssal.ico` through the binary's build script.

use winit::window::Icon;

/// The icon picture, 256 × 256 RGBA PNG.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon/abyssal-256.png");

/// The window icon; `None` (logged) if the embedded picture cannot be
/// decoded, so a broken icon never stops a window from opening.
pub fn window_icon() -> Option<Icon> {
    let image = match image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png) {
        Ok(i) => i.into_rgba8(),
        Err(e) => {
            tracing::warn!("window icon not decoded: {e}");
            return None;
        }
    };
    let (w, h) = image.dimensions();
    match Icon::from_rgba(image.into_raw(), w, h) {
        Ok(icon) => Some(icon),
        Err(e) => {
            tracing::warn!("window icon rejected: {e}");
            None
        }
    }
}

/// Names a window after the desktop entry (`packaging/linux/abyssal.desktop`),
/// so that Linux desktops show its icon and group the game with the launcher.
pub fn named(attributes: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
    #[cfg(target_os = "linux")]
    let attributes = {
        use winit::platform::wayland::WindowAttributesExtWayland as Named;
        // Wayland's application id and X11's window class are one setting.
        Named::with_name(attributes, "abyssal", "abyssal")
    };
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_icon_decodes() {
        assert!(window_icon().is_some());
    }
}
