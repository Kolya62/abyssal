// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! UI scale factors. Rules: `docs/specs/ui-style.md` §3.

/// Reference resolution of the original's UI.
pub const REFERENCE: (f32, f32) = (1920.0, 1080.0);

/// Scale factors for one screen size and the user's scale settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuiScale {
    /// UI width: limited to 16:9 on ultrawide screens (aspect > 2.3).
    pub ui_width: u32,
    /// The general GUI scale.
    pub scale: f32,
    /// Horizontal scale.
    pub x_scale: f32,
    /// Vertical scale.
    pub y_scale: f32,
    /// Scale of sliced sprites (1 when close to 1).
    pub slice_scale: f32,
    /// Inventory scale.
    pub inventory_scale: f32,
}

impl GuiScale {
    /// Computes the scales for a `width`×`height` back buffer.
    pub fn new(width: u32, height: u32, hud_scale: f32, inventory_scale: f32) -> Self {
        let (w, h) = (width as f32, height.max(1) as f32);
        let ui_width = if w / h > 2.3 {
            (h * REFERENCE.0 / REFERENCE.1).trunc() as u32
        } else {
            width
        };
        let x_scale = ui_width as f32 / REFERENCE.0 * hud_scale;
        let y_scale = h / REFERENCE.1 * hud_scale;
        let scale = (ui_width as f32 / REFERENCE.0 + h / REFERENCE.1) / 2.0 * hud_scale;
        Self {
            ui_width,
            scale,
            x_scale,
            y_scale,
            slice_scale: if (1.0 - scale).abs() < 0.1 {
                1.0
            } else {
                scale
            },
            inventory_scale: (w / REFERENCE.0 + h / REFERENCE.1) / 2.5 * inventory_scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn matches_the_spec_table() {
        let cases = [
            ((1280, 720), 1280, 0.667, 0.533),
            ((1920, 1080), 1920, 1.000, 0.800),
            ((2560, 1440), 2560, 1.333, 1.067),
            ((2560, 1080), 1920, 1.000, 0.933),
            ((3440, 1440), 2560, 1.333, 1.250),
            ((1280, 1024), 1280, 0.807, 0.646),
        ];
        for ((w, h), ui_width, scale, inventory) in cases {
            let s = GuiScale::new(w, h, 1.0, 1.0);
            assert_eq!(s.ui_width, ui_width, "{w}x{h}");
            assert!(close(s.scale, scale), "{w}x{h}: {}", s.scale);
            assert!(
                close(s.inventory_scale, inventory),
                "{w}x{h}: {}",
                s.inventory_scale
            );
        }
        assert_eq!(GuiScale::new(1920, 1080, 1.05, 1.0).slice_scale, 1.0);
    }
}
