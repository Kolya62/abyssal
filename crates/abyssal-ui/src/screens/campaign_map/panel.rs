// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The panel of the selected destination: its portrait and level, the
//! missions with their tick boxes, the mission count and the Start button.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §7;
//! `docs/specs/missions.md` §5.1, §9.1.

use crate::color::Color;
use crate::hud::character::paint;
use crate::hud::machines::frame::label_value;
use crate::hud::tab_menu::rules::difficulty_color;
use crate::rect::{Anchor, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

use super::Custom;
use super::column::Column;
use super::model::{ConnectionModel, LocationModel, MapAction, MissionRow, PanelModel};

/// A built mission row.
#[derive(Debug, Clone)]
pub(super) struct Row {
    pub frame: NodeId,
    /// The mission ([`MissionRow::id`]); none for headers and "no mission".
    pub id: Option<(usize, usize)>,
    pub tick: Option<NodeId>,
    /// Column texts, for the limit's dimming and for layout checks.
    pub texts: Vec<NodeId>,
    /// The package line and its accent colour.
    accent: Option<(NodeId, Color)>,
    /// Skull icons.
    pub skulls: Vec<NodeId>,
}

/// The filled panel.
#[derive(Debug, Clone)]
pub(super) struct Panel {
    pub list: NodeId,
    pub rows: Vec<Row>,
    pub start: NodeId,
    pub custom: Vec<(NodeId, Custom)>,
    /// (text, the component it must stay in), for layout checks.
    pub texts: Vec<(NodeId, NodeId)>,
    /// The rows over the portrait, for layout checks.
    pub level_rows: Vec<NodeId>,
}

/// Half way to white.
fn lighter(c: Color) -> Color {
    c.lerp(Color::WHITE, 0.5)
}

/// Fills the panel's frame for a destination.
pub(super) fn build(
    ui: &mut Ui,
    frame: NodeId,
    l: &LocationModel,
    c: Option<&ConnectionModel>,
    p: &PanelModel,
    indicator: Color,
    t: &dyn MenuTexts,
) -> Panel {
    let g = ui.scale().scale;
    let pad = 2 * scale_i(20, g);
    let r = ui.rect(frame);
    let content = ui.group(
        Some(frame),
        Layout::abs(r.w - pad, r.h - pad).anchor(Anchor::Center),
        false,
        Anchor::TopRight,
    );
    ui.set_group(content, 0, 0.02, true);
    let mut out = Panel {
        list: content,
        rows: Vec::new(),
        start: content,
        custom: Vec::new(),
        texts: Vec::new(),
        level_rows: Vec::new(),
    };
    for (s, font) in [(&l.name, "LargeFont"), (&l.type_name, "SubHeadingFont")] {
        let id = ui.text(
            Some(content),
            Layout::rel(1.0, 0.0),
            s,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some(font), false, None);
        let h = ui.fit_text_height(id);
        ui.set_limits(id, [0, h], [i32::MAX, i32::MAX]);
        ui.set_auto_scale(id, true, false);
        out.texts.push((id, frame));
    }
    let portrait = ui.custom(Some(content), Layout::rel(1.0, 0.3));
    ui.set_clip_children(portrait, true);
    if let Some(icon) = &l.portrait {
        // Matches original behaviour: the portrait is drawn in XNA's gray.
        let gray = Color::rgba(128, 128, 128, 255);
        out.custom
            .push((portrait, Custom::Cover(icon.clone(), gray)));
    }
    let list = ui.list_box(Some(content), Layout::rel(1.0, 0.4), StyleRef::Default);
    ui.set_list_spacing(list, scale_i(5, ui.scale().y_scale));
    let buttons = ui.group(
        Some(content),
        Layout::rel(1.0, 0.05),
        true,
        Anchor::CenterLeft,
    );
    let label = ui.text(
        Some(buttons),
        Layout::rel(0.6, 1.0),
        &label_value(
            &t.game("Missions"),
            &format!("{}/{}", p.count, p.max),
            &ui.resources().language.clone(),
        ),
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(label, Some("SubHeadingFont"), false, None);
    ui.set_auto_scale(label, true, false);
    out.texts.push((label, label));
    let start = ui.button(
        Some(buttons),
        Layout::rel(0.4, 1.0),
        &t.game("StartCampaignButton"),
        Alignment::CENTER,
        StyleRef::Named("GUIButtonLarge"),
    );
    ui.set_auto_scale(start, true, false);
    ui.set_visible(start, !p.playing);
    let h = ui.style_height("GUIButtonLarge").unwrap_or(0);
    ui.set_limits(buttons, [0, h], [i32::MAX, i32::MAX]);
    ui.recompute();
    if !level_info(ui, portrait, l, c, indicator, t, false, &mut out) {
        for id in ui.children(portrait) {
            ui.remove(id);
        }
        level_info(ui, portrait, l, c, indicator, t, true, &mut out);
    }
    if c.is_some() {
        let content = ui.list_content(list);
        let width = ui.rect(content).w;
        let texts = out.texts.len();
        mission_list(ui, list, width, p, t, &mut out);
        ui.recompute();
        // A long list has a scroll bar: its rows are laid out again beside
        // it.
        let left = ui.rect(content).w;
        if left != width {
            for id in ui.children(content) {
                ui.remove(id);
            }
            out.rows.clear();
            out.texts.truncate(texts);
            mission_list(ui, list, left, p, t, &mut out);
        }
    }
    ui.set_enabled(list, !p.playing);
    out.list = list;
    out.start = start;
    ui.recompute();
    out
}

/// The rows over the portrait (§7.1 step 3.3). When even without gaps they
/// do not fit, nothing is kept and the result is false; `compact` makes
/// them smaller and always keeps them.
#[allow(clippy::too_many_arguments)]
fn level_info(
    ui: &mut Ui,
    portrait: NodeId,
    l: &LocationModel,
    c: Option<&ConnectionModel>,
    indicator: Color,
    t: &dyn MenuTexts,
    compact: bool,
    out: &mut Panel,
) -> bool {
    let Some(c) = c.filter(|c| c.has_level) else {
        return true;
    };
    let r = ui.rect(portrait);
    let area = ui.frame(
        Some(portrait),
        Layout::rel(0.95, 0.9).anchor(Anchor::Center),
        StyleRef::None,
    );
    ui.set_focusable(area, false);
    let (width, height) = (ui.rect(area).w, ui.rect(area).h);
    let gap = scale_i(r.h, 0.9 * 0.05);
    let mut col = Column::new(ui, area, width);
    let mut texts = Vec::new();
    let mut labelled = |col: &mut Column<'_>, label: &str, value: &str| {
        let id = col.ui.text(
            Some(area),
            Layout::abs(width, 0).offset(0, col.y),
            label,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        col.ui
            .set_text_options(id, Some("SubHeadingFont"), false, None);
        let h = col.ui.fit_text_height(id);
        // The value never runs into its label.
        let used = col.ui.text_width(id).ceil() as i32 + scale_i(20, g_of(col.ui));
        let v = col.ui.text(
            Some(id),
            Layout::abs((width - used).max(1), h).anchor(Anchor::CenterRight),
            value,
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        col.ui.set_auto_scale(v, true, true);
        for n in [id, v] {
            col.ui.set_fixed_size(n, true);
            col.ui.set_focusable(n, false);
        }
        texts.extend([(id, area), (v, id)]);
        col.y += h + gap;
        h
    };
    if let Some(f) = &l.faction {
        let [cr, cg, cb, ca] = [f.color.r, f.color.g, f.color.b, f.color.a];
        let name = format!("‖color:{cr},{cg},{cb},{ca}‖{}‖end‖", f.name);
        labelled(&mut col, &t.game("Faction"), &name);
    }
    let biome = t.game_opt("Biome").unwrap_or_else(|| t.game("location"));
    let row_h = labelled(&mut col, &biome, &c.biome);
    let difficulty = t
        .game("percentageformat")
        .replace("[value]", &(c.difficulty.trunc() as i32).to_string());
    labelled(&mut col, &t.game("LevelDifficulty"), &difficulty);
    if l.low_population {
        let orange = paint::named(col.ui, "Orange", Color::rgba(255, 165, 0, 255));
        let s = t.game("location.insufficientpopulation");
        let font = if compact { "SmallFont" } else { "Font" };
        let id = col.text(&s, font, Some(orange));
        col.ui.set_text_align(id, Alignment::CENTER);
        texts.push((id, area));
        col.y += gap;
    }
    let mut feature = |col: &mut Column<'_>, style: &str, size: f32, tip: &str, text: String| {
        let icon = scale_i(row_h, if compact { 1.0 } else { size });
        let image = col.ui.image(
            Some(area),
            Layout::abs(icon, icon).offset(0, col.y),
            StyleRef::Named(style),
        );
        let on = lighter(indicator);
        col.ui
            .set_state_colors(image, [indicator, on, indicator, indicator, indicator]);
        col.ui.set_fixed_size(image, true);
        let label = col.ui.text(
            Some(area),
            Layout::abs((width - icon).max(1), icon).offset(icon, col.y),
            &text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        col.ui.set_text_padding(label, [0.0; 4]);
        col.ui
            .set_text_options(label, Some("SubHeadingFont"), false, None);
        col.ui.set_auto_scale(label, true, false);
        col.ui.set_fixed_size(label, true);
        for n in [image, label] {
            col.ui.set_rich_tooltip(n, Some(t.game(tip)));
        }
        texts.push((label, area));
        col.y += icon + gap;
    };
    if let Some(active) = c.beacon {
        let (style, tip) = if active {
            ("BeaconStationActive", "BeaconStationActiveTooltip")
        } else {
            ("BeaconStationInactive", "BeaconStationInactiveTooltip")
        };
        let text = t
            .game_opt("submarinetype.beaconstation")
            .unwrap_or_else(|| t.game("beaconstationsonarlabel"));
        feature(&mut col, style, 1.2, tip, text);
    }
    if c.hunting_grounds {
        let text = t.game("missionname.huntinggrounds");
        feature(
            &mut col,
            "HuntingGrounds",
            1.5,
            "HuntingGroundsTooltip",
            text,
        );
    }
    let col_end = col.y;
    // Rows that do not fit give up their gaps.
    let rows = ui.children(area);
    let mut tops: Vec<i32> = rows.iter().map(|i| ui.rect(*i).y).collect();
    tops.dedup();
    let gaps = tops.len() as i32 - 1;
    let used = col_end - gap;
    if used > height {
        let least = used - gaps * gap;
        if least > height && !compact {
            return false;
        }
        let kept = (height - least).max(0) / gaps.max(1);
        for id in rows {
            let r = ui.rect(id);
            let row = tops.iter().position(|y| *y == r.y).unwrap_or(0) as i32;
            let at = ui.rect(area);
            ui.set_offset(id, [r.x - at.x, r.y - at.y - row * (gap - kept)]);
        }
    }
    out.level_rows = ui.children(area);
    out.texts.extend(texts);
    true
}

fn g_of(ui: &Ui) -> f32 {
    ui.scale().scale
}

/// The rows of the list for rows of this width (§7.2).
fn mission_list(
    ui: &mut Ui,
    list: NodeId,
    width: i32,
    p: &PanelModel,
    t: &dyn MenuTexts,
    out: &mut Panel,
) {
    let none = p.missions.iter().all(|m| m.next_location);
    let parent = ui.list_content(list);
    let count = p.missions.len() + usize::from(none);
    let mut done = 0;
    let mut line = |ui: &mut Ui| {
        done += 1;
        if done < count {
            separator(ui, parent);
        }
    };
    if none {
        out.rows.push(no_mission(ui, parent, width, t));
        line(ui);
    }
    let mut inside = false;
    for m in &p.missions {
        if m.next_location && !inside {
            let id = ui.text(
                Some(parent),
                Layout::abs(width, 0),
                &t.game("outpostmissions"),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SubHeadingFont"), true, None);
            ui.fit_text_height(id);
            ui.set_focusable(id, false);
            separator(ui, parent);
            out.texts.push((id, id));
        }
        inside = m.next_location;
        out.rows.push(mission_row(ui, parent, width, m));
        line(ui);
    }
}

fn separator(ui: &mut Ui, parent: NodeId) {
    let id = ui.frame(
        Some(parent),
        Layout::rel(1.0, 0.01),
        StyleRef::Named("HorizontalLine"),
    );
    ui.set_focusable(id, false);
}

/// An empty row and its content area.
fn row_frame(ui: &mut Ui, parent: NodeId) -> (NodeId, NodeId) {
    let row = ui.frame(Some(parent), Layout::rel(1.0, 0.1), StyleRef::None);
    let content = ui.frame(
        Some(row),
        Layout::rel(0.95, 0.9).anchor(Anchor::Center),
        StyleRef::None,
    );
    ui.set_focusable(content, false);
    (row, content)
}

/// The row grows to its content (§7.2 "Entry min height").
fn fit_row(ui: &mut Ui, row: NodeId, height: i32) {
    ui.set_limits(row, [0, (height as f32 / 0.9).ceil() as i32], [i32::MAX; 2]);
}

fn no_mission(ui: &mut Ui, parent: NodeId, width: i32, t: &dyn MenuTexts) -> Row {
    let (row, content) = row_frame(ui, parent);
    let width = scale_i(width, 0.95);
    let min = scale_i(35, g_of(ui));
    let mut col = Column::new(ui, content, width);
    col.padded(&t.game("NoMission"), "SubHeadingFont", None, [0; 2], min);
    let (y, texts) = (col.y, col.texts);
    fit_row(ui, row, y);
    Row {
        frame: row,
        id: None,
        tick: None,
        texts,
        accent: None,
        skulls: Vec::new(),
    }
}

fn mission_row(ui: &mut Ui, parent: NodeId, width: i32, m: &MissionRow) -> Row {
    let g = g_of(ui);
    let gap = scale_i(5, g);
    let (row, content) = row_frame(ui, parent);
    let width = scale_i(width, 0.95);
    let line = paint::measure(ui, "SubHeadingFont", "T")[1].ceil() as i32;
    let tick_h = ui.style_height("GUITickBox").unwrap_or(line);
    let left = if m.ticked.is_some() {
        scale_i(tick_h, 1.2)
    } else {
        0
    };
    let skull = scale_i(line, 0.9).max(1);
    let right = m.difficulty as i32 * (skull + 1);
    let min = scale_i(15, g).max(if m.ticked.is_some() { tick_h } else { 0 });
    let mut col = Column::new(ui, content, width);
    let name = col.padded(&m.name, "SubHeadingFont", None, [left, right], min);
    let name_h = col.y;
    let accent = m.package.as_ref().map(|(package, accent)| {
        let s = format!("[{package}]");
        let id = col.padded(&s, "SubHeadingFont", Some(*accent), [left, right], 0);
        (id, *accent)
    });
    col.space(10);
    for s in &m.texts {
        col.y += gap;
        col.text(s, "Font", None);
    }
    let (y, texts) = (col.y, col.texts);
    let tick = m.ticked.map(|on| {
        let id = ui.tick_box(
            Some(name),
            Layout::abs(tick_h, tick_h).anchor(Anchor::CenterLeft),
            "",
            StyleRef::Default,
        );
        ui.set_fixed_size(id, true);
        ui.set_ticked(id, on);
        id
    });
    let named = |ui: &Ui, n: &str, c: Color| paint::named(ui, n, c);
    let color = difficulty_color(
        m.difficulty,
        named(ui, "Green", Color::rgba(0, 255, 0, 255)),
        named(ui, "Orange", Color::rgba(255, 165, 0, 255)),
        named(ui, "Red", Color::rgba(255, 0, 0, 255)),
    );
    let skulls = (0..m.difficulty as i32)
        .map(|i| {
            let id = ui.image(
                Some(name),
                Layout::abs(skull, skull)
                    .offset(width - right + i * (skull + 1), (name_h - skull) / 2),
                StyleRef::Named("DifficultyIndicator"),
            );
            ui.set_fixed_size(id, true);
            ui.set_color(id, color);
            ui.set_rich_tooltip(id, Some(m.difficulty_tooltip.clone()));
            id
        })
        .collect();
    fit_row(ui, row, y);
    Row {
        frame: row,
        id: Some(m.id),
        tick,
        texts,
        accent,
        skulls,
    }
}

impl Panel {
    /// The mission limit's look (§7.4): a box that cannot be ticked any more
    /// is disabled and its row's texts are half transparent.
    pub fn show_limit(&self, ui: &mut Ui, full: bool, playing: bool) {
        let style = ui.resources().styles.style("GUITickBox").cloned();
        let text = ui
            .resources()
            .styles
            .style("GUITextBlock")
            .map_or(Color::WHITE, |s| s.text_color);
        for r in &self.rows {
            let Some(tick) = r.tick else { continue };
            let off = full && !ui.ticked(tick);
            ui.set_enabled(tick, !off && !playing);
            if let (Some(s), Some(b)) = (&style, ui.tick_box_box(tick)) {
                ui.set_enabled(b, !off && !playing);
                let disabled = s.color.mul_alpha(if off { 0.5 } else { 0.8 });
                let colors = [
                    s.color,
                    s.hover_color,
                    s.selected_color,
                    s.pressed_color,
                    disabled,
                ];
                ui.set_state_colors(b, colors);
            }
            if off {
                for id in &r.texts {
                    let own = r.accent.filter(|(a, _)| a == id).map(|(_, c)| c);
                    ui.set_text_color(*id, own.unwrap_or(text).mul_alpha(0.5));
                }
            }
        }
    }

    /// What the frame's events ask for (§7.3): a tick box, or a click on
    /// the rest of its row.
    pub fn actions(&self, ui: &mut Ui, events: &[UiEvent]) -> Vec<MapAction> {
        let mut out = Vec::new();
        let toggled = events.iter().find_map(|e| match e {
            UiEvent::Toggled(id, on) => Some((*id, *on)),
            _ => None,
        });
        for e in events {
            let (row, on) = match e {
                UiEvent::Clicked(id) if *id == self.start => {
                    out.push(MapAction::Start);
                    continue;
                }
                UiEvent::Chosen(list, index) if *list == self.list && toggled.is_none() => {
                    let items = ui.list_items(self.list);
                    let row = items
                        .get(*index)
                        .and_then(|i| self.rows.iter().find(|r| r.frame == *i));
                    let Some((row, tick)) = row.and_then(|r| Some((r, r.tick?))) else {
                        continue;
                    };
                    let on = !ui.ticked(tick);
                    if !ui.is_enabled(tick) {
                        continue;
                    }
                    ui.set_ticked(tick, on);
                    (row, on)
                }
                UiEvent::Toggled(id, on) => {
                    let Some(row) = self.rows.iter().find(|r| r.tick == Some(*id)) else {
                        continue;
                    };
                    (row, *on)
                }
                _ => continue,
            };
            out.extend(row.id.map(|id| MapAction::Tick(id, on)));
        }
        out
    }
}
