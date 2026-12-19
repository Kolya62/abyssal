// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Launcher look: colours, fonts and the title banner.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

/// Amber accent (buttons, highlights).
pub const ACCENT: Color32 = Color32::from_rgb(240, 189, 92);
/// Teal used for the selection.
pub const TEAL: Color32 = Color32::from_rgb(52, 140, 150);
/// Errors.
pub const ERROR: Color32 = Color32::from_rgb(232, 98, 86);
/// Success.
pub const OK: Color32 = Color32::from_rgb(110, 200, 140);
/// Warnings.
pub const WARN: Color32 = Color32::from_rgb(235, 170, 70);
/// Secondary text.
pub const DIM: Color32 = Color32::from_rgb(140, 156, 170);
/// Side panel background.
pub const SIDEBAR: Color32 = Color32::from_rgb(9, 17, 27);
/// Main background.
pub const BACKGROUND: Color32 = Color32::from_rgb(13, 24, 36);
/// Card background.
pub const CARD: Color32 = Color32::from_rgb(20, 34, 49);

/// Name of the bold font family.
pub const BOLD: &str = "bold";

/// Applies colours, spacing and text sizes.
pub fn apply(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(7, 13, 21);
    visuals.faint_bg_color = CARD;
    visuals.selection.bg_fill = TEAL;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.hyperlink_color = ACCENT;
    // Brighter than egui's default grey; coloured text keeps its colour.
    visuals.override_text_color = Some(Color32::from_gray(228));
    let radius = CornerRadius::same(6);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(28, 45, 63);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 45, 63);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 60, 82);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 60, 82);
    ctx.set_visuals(visuals);

    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 26.0;
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(24.0, FontFamily::Name(BOLD.into())),
            ),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

/// Installs fonts: Noto Sans from the game install (Latin, Cyrillic,
/// Greek) with Noto Sans CJK for Chinese, Japanese and Korean, so all
/// languages share metrics and sit on one baseline; Phosphor icons as a
/// fallback. Without an install, egui's fonts plus a system CJK font are used.
pub fn install_fonts(ctx: &egui::Context, install_root: Option<&Path>) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    let read = |paths: &[PathBuf]| paths.iter().find_map(|p| std::fs::read(p).ok());
    let game = |rel: &str| {
        install_root
            .map(|r| r.join(rel))
            .into_iter()
            .collect::<Vec<_>>()
    };
    let regular = read(&game("Content/Fonts/NotoSans/NotoSans-Regular.ttf"));
    let bold = read(&game("Content/Fonts/NotoSans/NotoSans-Bold.ttf"));
    let mut cjk_paths = game("Content/Fonts/NotoSans/NotoSansCJKsc-Medium.otf");
    cjk_paths.extend(
        [
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "C:\\Windows\\Fonts\\msyh.ttc",
        ]
        .map(PathBuf::from),
    );
    let cjk = read(&cjk_paths);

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
    fonts
        .families
        .insert(FontFamily::Name(BOLD.into()), bold_family);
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

/// The game's title art (from the UI style's `TitleText` sprite), cropped.
pub fn title_image(install_root: &Path, language: &str) -> Option<egui::ColorImage> {
    let style = std::fs::read(install_root.join("Content/UI/style.xml")).ok()?;
    let doc = abyssal_xml::Document::parse_bytes(&style).ok()?;
    let title = doc.root.children.iter().find(|e| e.is("TitleText"))?;
    let sprite = title.child("sprite")?;
    let chosen = sprite
        .children_named("override")
        .find(|o| {
            o.attr("language").is_some_and(|l| {
                abyssal_xml::values::identifier_list(l).any(|x| x.eq_ignore_ascii_case(language))
            })
        })
        .unwrap_or(sprite);
    let rect: Vec<u32> = chosen
        .attr("sourcerect")?
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    let [x, y, w, h] = rect[..] else { return None };
    let texture = chosen.attr("texture").or_else(|| sprite.attr("texture"))?;
    let image = image::open(install_root.join(texture)).ok()?.into_rgba8();
    let cropped = image::imageops::crop_imm(&image, x, y, w, h).to_image();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [cropped.width() as usize, cropped.height() as usize],
        cropped.as_raw(),
    ))
}
