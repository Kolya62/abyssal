// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The panel about the selected server.
//! Rules: `docs/specs/net-lobby-screen.md` §12.

use super::model::ServerEntry;
use crate::color::Color;
use crate::hud::machines::frame::label_value;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::banner::{play_style_picture, set_favorite, tag, tag_icons};
use crate::screens::net_lobby::widgets::{named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui};

/// Builds the panel into an empty list; returns the favourite tick box.
pub(super) fn fill(ui: &mut Ui, list: NodeId, t: &dyn MenuTexts, s: &ServerEntry) -> NodeId {
    let content = ui.list_content(list);
    let w = ui.rect(content).w;
    let line = px(ui, 24.0).max(14);
    let language = ui.resources().language.clone();
    let text = |ui: &mut Ui, words: &str, font: &'static str, align: Alignment| {
        let id = ui.text(
            Some(content),
            Layout::abs(w, 0),
            words,
            align,
            StyleRef::Default,
        );
        ui.set_text_padding(id, [0.0; 4]);
        ui.set_text_options(id, Some(font), false, None);
        ui.set_focusable(id, false);
        id
    };
    let title = text(ui, &s.name, "LargeFont", Alignment::TOP_LEFT);
    let h = ui.text_height(title).ceil() as i32;
    ui.set_abs_size(title, [w, h]);
    ui.set_fixed_size(title, true);
    ui.set_text_truncated(title, &s.name);

    let fitted = |ui: &mut Ui, words: &str, align: Alignment| {
        let id = text(ui, words, "Font", align);
        ui.set_abs_size(id, [w, line]);
        ui.set_fixed_size(id, true);
        ui.set_auto_scale(id, true, false);
        id
    };
    let version = if s.version == [0; 4] {
        t.game("Unknown")
    } else {
        s.version.map(|v| v.to_string()).join(".")
    };
    let version = label_value(&t.game("ServerListVersion"), &version, &language);
    fitted(ui, &version, Alignment::CENTER_LEFT);

    // The play style's picture at full width.
    let picture = play_style_picture(ui, s.play_style);
    let color = picture.as_ref().and_then(|p| p.banner_color);
    let size = picture.as_ref().and_then(|p| {
        let language = ui.resources().language.clone();
        let r = crate::paint::resolve(&p.sprite, &language, ui.textures())?;
        Some([r.source.w.max(1), r.source.h.max(1)])
    });
    let [pw, ph] = size.unwrap_or([5, 1]);
    let banner = ui.frame(Some(content), Layout::abs(w, w * ph / pw), StyleRef::None);
    ui.set_color(banner, Color::BLACK);
    ui.set_fixed_size(banner, true);
    ui.set_focusable(banner, false);
    if let Some(p) = picture {
        let image = ui.image_sprite(
            Some(banner),
            Layout::rel(1.0, 1.0),
            p.sprite,
            ScaleMode::SmallestExtent,
        );
        ui.set_focusable(image, false);
    }
    let style = t.game(&format!("servertag.{}", s.play_style.name()));
    let words = label_value(&t.game("serverplaystyle"), &style, &language);
    let place = Layout::rel(0.15, 0.1).rel_offset(0.0, 0.06);
    let label = tag(ui, banner, place, [20.0, 5.0], false);
    label.set(ui, &words);
    ui.set_color(label.id, color.unwrap_or(Color::BLACK));
    let star = Layout::rel(0.25, 0.25)
        .basis(ScaleBasis::BothHeight)
        .anchor(Anchor::BottomRight);
    let shade = ui.frame(Some(banner), star, StyleRef::None);
    ui.set_color(shade, Color::BLACK.mul_alpha(0.7));
    ui.set_focusable(shade, false);
    let favorite = ui.tick_box(
        Some(banner),
        star,
        "",
        StyleRef::Named("GUIServerListFavoriteTickBox"),
    );
    set_favorite(ui, favorite, t, s.favorite);

    let kind = if s.player_hosted {
        "PlayerHostedServer"
    } else {
        "DedicatedServer"
    };
    fitted(ui, &t.game(kind), Alignment::CENTER_LEFT);

    let icons = ui.group(
        Some(content),
        Layout::abs(w, px(ui, 40.0)),
        true,
        Anchor::CenterLeft,
    );
    ui.set_fixed_size(icons, true);
    ui.set_group(icons, px(ui, 5.0), 0.0, false);
    tag_icons(ui, icons, t, s.tags);

    if !s.message.trim().is_empty() {
        let box_h = px(ui, 130.0);
        let message = ui.list_box(Some(content), Layout::abs(w, box_h), StyleRef::Default);
        ui.set_fixed_size(message, true);
        ui.set_list_selectable(message, false);
        ui.set_list_scroll_always(message, true);
        ui.recompute();
        let words = ui.text(
            Some(ui.list_content(message)),
            Layout::rel(1.0, 0.0),
            &s.message,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(words, Some("SmallFont"), true, None);
        let h = ui.text_height(words).ceil() as i32;
        ui.set_limits(words, [0, h], [i32::MAX, h]);
        ui.set_focusable(words, false);
    }

    let unknown = || t.game("Unknown");
    let known = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    let mode = known(&s.game_mode).map(|m| {
        t.game_opt(&format!("GameMode.{m}"))
            .unwrap_or_else(|| m.clone())
    });
    let mut lines = vec![
        ("Language", known(&s.language).unwrap_or_else(unknown)),
        ("GameMode", mode.unwrap_or_else(unknown)),
    ];
    lines.extend(known(&s.submarine).map(|name| {
        let shown = t.game_opt(&format!("Submarine.Name.{name}"));
        ("Submarine", shown.unwrap_or(name))
    }));
    lines.extend([
        ("serverplaystyle", style),
        ("ServerListSubSelection", t.game(s.sub_selection.key())),
        ("ServerListModeSelection", t.game(s.mode_selection.key())),
    ]);
    for (key, value) in lines {
        two_ends(ui, content, [w, line], &t.game(key), &value);
    }
    let tick = |ui: &mut Ui, words: &str, on: bool| {
        let id = ui.tick_box(
            Some(content),
            Layout::rel(1.0, 0.05),
            words,
            StyleRef::Default,
        );
        ui.set_auto_scale(id, true, false);
        ui.set_ticked(id, on);
        ui.set_focusable(id, false);
        id
    };
    tick(ui, &t.game("ServerListAllowSpectating"), s.allow_spectating);
    tick(
        ui,
        &t.game("ServerSettingsAllowRespawning"),
        s.allow_respawn,
    );

    let packages = fitted(ui, &t.game("ServerListContentPackages"), Alignment::CENTER);
    ui.set_text_options(packages, Some("SubHeadingFont"), false, None);
    if s.packages.is_empty() {
        fitted(ui, &unknown(), Alignment::CENTER);
    }
    let [here, missing] = ["Green", "Yellow"].map(|c| named(ui, c));
    for p in &s.packages {
        let id = tick(ui, "", p.installed);
        if let Some(label) = ui.tick_box_label(id) {
            ui.recompute();
            ui.set_text_truncated(label, &p.name);
        }
        let color = if p.installed { here } else { missing };
        ui.set_text_state_colors(id, [color; 4]);
        if !p.installed {
            let key = "ServerListIncompatibleContentPackageWorkshopAvailable";
            let tip = t.game(key).replace("[contentpackage]", &p.name);
            ui.set_tooltip(id, Some(tip));
            ui.set_focusable(id, true);
            // Only its tool tip is wanted.
            ui.set_enabled(id, false);
        }
    }
    favorite
}

/// A line with a label at the left end and a value at the right one; both
/// in smaller letters when they would meet.
fn two_ends(ui: &mut Ui, parent: NodeId, [w, h]: [i32; 2], label: &str, value: &str) {
    let row = ui.frame(Some(parent), Layout::abs(w, h), StyleRef::None);
    ui.set_fixed_size(row, true);
    ui.set_focusable(row, false);
    let gap = px(ui, 10.0);
    let ends = [
        (label, Anchor::CenterLeft, Alignment::CENTER_LEFT),
        (value, Anchor::CenterRight, Alignment::CENTER_RIGHT),
    ]
    .map(|(words, anchor, align)| {
        let place = Layout::abs(w, h).anchor(anchor);
        let id = ui.text(Some(row), place, words, align, StyleRef::Default);
        ui.set_text_padding(id, [0.0; 4]);
        ui.set_focusable(id, false);
        id
    });
    let widths = |ui: &Ui| ends.map(|id| ui.text_width(id).ceil() as i32 + 2);
    let [a, b] = widths(ui);
    if a + b + gap > w {
        for id in ends {
            ui.set_text_options(id, Some("SmallFont"), false, None);
        }
    }
    let [a, b] = widths(ui);
    // The label keeps up to two thirds, the value gets the rest.
    let left = a.min((w * 2 / 3).max(w - b - gap));
    ui.set_abs_size(ends[0], [left, h]);
    ui.set_abs_size(ends[1], [(w - left - gap).max(1), h]);
    ui.set_auto_scale(ends[0], true, false);
    if b > w - left - gap {
        ui.set_text_truncated(ends[1], value);
        ui.set_tooltip(ends[1], Some(value.to_owned()));
        ui.set_focusable(ends[1], true);
    }
}
