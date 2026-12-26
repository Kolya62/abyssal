// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Launcher look: colours, fonts and the picture.
//!
//! The launcher is the inside of a submarine: walls in the pale green enamel
//! such compartments were painted with, black engraved label plates, one red
//! key that starts the boat, and a window to the dark water outside.

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

use crate::system_fonts::SystemFonts;

/// The wall: pale green enamel.
pub const ENAMEL: Color32 = Color32::from_rgb(188, 200, 182);
/// Fields and lists let into the wall.
pub const FIELD: Color32 = Color32::from_rgb(222, 229, 215);
/// The wall under the pointer.
pub const HOVER: Color32 = Color32::from_rgb(172, 186, 167);
/// Text and frames on the wall.
pub const INK: Color32 = Color32::from_rgb(22, 31, 27);
/// Secondary text on the wall.
pub const DIM: Color32 = Color32::from_rgb(62, 74, 67);
/// Hairlines on the wall.
pub const LINE: Color32 = Color32::from_rgb(143, 157, 139);
/// Engraved plates.
pub const PLATE: Color32 = Color32::from_rgb(24, 29, 27);
/// Text on plates and on the start key.
pub const ENGRAVED: Color32 = Color32::from_rgb(240, 240, 226);
/// The start key.
pub const KEY: Color32 = Color32::from_rgb(184, 50, 26);
/// The start key's lower edge.
pub const KEY_EDGE: Color32 = Color32::from_rgb(116, 28, 14);
/// The water outside; the picture's own edge colour.
pub const SEA: Color32 = Color32::from_rgb(2, 13, 19);
/// Errors on the wall.
pub const ERROR: Color32 = Color32::from_rgb(142, 26, 14);
/// Success on the wall.
pub const OK: Color32 = Color32::from_rgb(20, 78, 48);
/// Warnings on the wall.
pub const WARN: Color32 = Color32::from_rgb(104, 60, 0);

/// Name of the bold text family.
pub const BOLD: &str = "bold";
/// Name of the condensed family of plates, titles and the start key.
pub const PLATE_FONT: &str = "plate";

/// Applies colours, spacing and text sizes.
pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.panel_fill = ENAMEL;
    v.window_fill = FIELD;
    v.window_stroke = Stroke::new(1.0, INK);
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    v.popup_shadow = egui::Shadow::NONE;
    v.window_shadow = egui::Shadow::NONE;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = HOVER;
    v.selection.bg_fill = PLATE;
    v.selection.stroke = Stroke::new(1.0, ENGRAVED);
    v.hyperlink_color = KEY_EDGE;
    v.slider_trailing_fill = true;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(2);
        w.fg_stroke = Stroke::new(1.5, INK);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.weak_bg_fill = FIELD;
    v.widgets.inactive.bg_fill = FIELD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, DIM);
    for w in [
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.weak_bg_fill = Color32::WHITE;
        w.bg_fill = Color32::WHITE;
        w.bg_stroke = Stroke::new(1.5, INK);
    }
    ctx.set_visuals(v);

    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.icon_width = 18.0;
        style.spacing.icon_width_inner = 10.0;
        style.text_styles = [
            (TextStyle::Heading, plate(40.0)),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(13.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

/// The plate font at a size.
pub fn plate(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(PLATE_FONT.into()))
}

/// Installs fonts: Noto Sans from the game install (Latin, Cyrillic,
/// Greek) with Noto Sans CJK for Chinese, Japanese and Korean, so all
/// languages share metrics and sit on one baseline; Oswald, also from the
/// install, for plates and titles; Phosphor icons as a fallback. What the
/// install does not give comes from the system's fonts.
pub fn install_fonts(ctx: &egui::Context, install_root: Option<&Path>) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    let game = |rel: &str| std::fs::read(install_root?.join(rel)).ok();
    let mut regular = game("Content/Fonts/NotoSans/NotoSans-Regular.ttf");
    let mut bold = game("Content/Fonts/NotoSans/NotoSans-Bold.ttf");
    let mut cjk = game("Content/Fonts/NotoSans/NotoSansCJKsc-Medium.otf");
    let condensed = game("Content/Fonts/Oswald-Bold.ttf");
    if regular.is_none() || cjk.is_none() {
        let system = SystemFonts::find();
        let read = |path: Option<&Path>| std::fs::read(path?).ok();
        if regular.is_none() {
            regular = read(system.text());
            // Never the bold one of the game beside a regular one of the system.
            bold = read(system.bold());
        }
        cjk = cjk.or_else(|| read(system.cjk()));
    }
    if regular.is_none() {
        tracing::error!("no font for texts found; the launcher can only show icons");
    }

    let mut add = |name: &str, bytes: Option<Vec<u8>>| -> bool {
        match bytes {
            Some(bytes) => {
                fonts
                    .font_data
                    .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let has_regular = add("noto", regular);
    let has_bold = add("noto-bold", bold);
    let has_condensed = add("oswald", condensed);
    let has_cjk = add("noto-cjk", cjk);

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_regular {
        proportional.insert(0, "noto".to_owned());
    }
    if has_cjk {
        // Directly after the main font, before egui's emoji and icon fonts.
        let at = usize::from(has_regular);
        proportional.insert(at, "noto-cjk".to_owned());
    }
    let mut bold_family = Vec::new();
    if has_bold {
        bold_family.push("noto-bold".to_owned());
    }
    bold_family.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    let mut plates = Vec::new();
    if has_condensed {
        plates.push("oswald".to_owned());
    }
    plates.extend(bold_family.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(BOLD.into()), bold_family);
    fonts
        .families
        .insert(FontFamily::Name(PLATE_FONT.into()), plates);
    if has_cjk {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("noto-cjk".to_owned());
    } else {
        tracing::warn!(
            "no CJK font found; Chinese, Japanese and Korean will not render in the launcher"
        );
    }
    ctx.set_fonts(fonts);
}

/// The picture: the icon's boat behind its porthole, faded into [`SEA`] at
/// the edges so it has no frame of its own.
pub fn picture() -> Option<egui::ColorImage> {
    let image = image::load_from_memory(include_bytes!("../../../assets/icon/abyssal-512.png"))
        .map_err(|e| tracing::warn!("launcher picture not decoded: {e}"))
        .ok()?
        .into_rgba8();
    let (w, h) = image.dimensions();
    let mut image = image;
    // The gear is round: only what lies outside it, and the very edge, fades.
    let radius = w.min(h) as f32 * 0.5;
    for (x, y, p) in image.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
        let edge = radius - dx.abs().max(dy.abs());
        let inside = (edge / 12.0).clamp(0.0, 1.0);
        let round = ((radius * 1.16 - dx.hypot(dy)) / (radius * 0.2)).clamp(0.0, 1.0);
        p.0[3] = (f32::from(p.0[3]) * inside * round) as u8;
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        image.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let l = |c: Color32| {
            let f = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (x, y) = (l(a).max(l(b)), l(a).min(l(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn text_is_readable_on_its_ground() {
        for (name, text, ground) in [
            ("ink", INK, ENAMEL),
            ("ink on fields", INK, FIELD),
            ("ink under the pointer", INK, HOVER),
            ("dim", DIM, ENAMEL),
            ("error", ERROR, ENAMEL),
            ("ok", OK, ENAMEL),
            ("warning", WARN, ENAMEL),
            ("link", KEY_EDGE, ENAMEL),
            ("plate", ENGRAVED, PLATE),
            ("key", ENGRAVED, KEY),
        ] {
            let c = contrast(text, ground);
            assert!(c >= 4.5, "{name}: {c:.2}");
        }
    }

    #[test]
    fn the_picture_decodes_and_fades_out() {
        let p = picture().expect("picture");
        assert_eq!(p.pixels()[0].a(), 0);
        assert_eq!(
            p.pixels()[p.pixels().len() / 2 + p.resolution()[0] / 2].a(),
            255
        );
    }
}
