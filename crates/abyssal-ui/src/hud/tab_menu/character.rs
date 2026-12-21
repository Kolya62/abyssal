// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Character ("Talents") tab: the stat panel, the talent tree layout
//! with every talent locked, and the footer.
//! Rules: docs/specs/tab-menu.md §8.

use crate::color::Color;
use crate::hud::machines::frame::label_value;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef};

use super::build::{gi, plain, text};
use super::model::{MemberView, SubTreeView, TabMenuModel, TalentView};
use super::rules;
use super::{Custom, TabMenu};

/// Background colour of a locked option row (§8.3).
pub const LOCKED_BACKGROUND: Color = Color {
    r: 48,
    g: 48,
    b: 48,
    a: 255,
};
/// The `TalentTreeLocked` corner colour when the style has none (§8.3).
pub const LOCKED_CORNER: Color = Color {
    r: 81,
    g: 81,
    b: 81,
    a: 255,
};
/// Icon colour of a locked talent (§8.3).
pub const LOCKED_ICON: Color = Color {
    r: 100,
    g: 100,
    b: 100,
    a: 225,
};

impl TabMenu {
    /// The Manage talents button: the holder shows the talent menu of
    /// that character (§4.4 step 5); the Crew button stays selected.
    pub(super) fn show_talents_in_holder(
        &mut self,
        character: u16,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        let Some(holder) = self.built.holder else {
            return;
        };
        for c in self.ui.children(holder) {
            self.ui.remove(c);
        }
        self.built.crew_list = None;
        self.built.rows.clear();
        self.built.panel = None;
        self.built.manage = None;
        self.build_talents(holder, Some(character), None, model, t);
        self.built.talents_for_controlled = false;
        self.ui.recompute();
    }

    /// Builds the Character tab for a character (§8.1).
    /// `build_h` is the holder height the frame is built against: the
    /// pre-layout height on the tab-button path, `None` (the current
    /// height) from Manage talents (§8.1 table).
    pub(super) fn build_talents(
        &mut self,
        holder: NodeId,
        who: Option<u16>,
        build_h: Option<i32>,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        self.built.talents_of = who;
        let ui = &mut self.ui;
        let bg = ui.frame(
            Some(holder),
            Layout::rel(1.0, 1.0).anchor(Anchor::TopCenter),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_focusable(bg, false);
        let hr = ui.rect(holder);
        let m15 = gi(ui, 15.0);
        // The frame's size is relative to the holder as built; it scales
        // with the holder afterwards (§3.4, §8.1: 641 / 656 → 662).
        let bh = build_h.unwrap_or(hr.h).max(1);
        let frame_build_h = bh - m15;
        let frame = plain(
            ui,
            holder,
            Layout::rel(
                (hr.w - m15) as f32 / hr.w.max(1) as f32,
                frame_build_h as f32 / bh as f32,
            )
            .anchor(Anchor::Center),
        );
        let content = plain(ui, frame, Layout::rel(0.98, 0.98).anchor(Anchor::Center));
        let column = ui.group(
            Some(content),
            Layout::rel(1.0, 1.0),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, gi(ui, 10.0), 0.0, true);
        let Some(m) = who.and_then(|id| model.member(id)) else {
            return;
        };
        // A stretching group rewrites its children's relative sizes at
        // each layout: every child is added before the next recompute.
        let stat = ui.group(Some(column), Layout::rel(1.0, 0.3), true, Anchor::TopLeft);
        // 1 × 1 limited to 2 px by the style's size: not a fixed-size
        // child, so the stretch scales the spacing after it (§8.1).
        let line = ui.frame(
            Some(column),
            Layout::rel(1.0, 1.0).limits([0, 0], [i32::MAX, 2]),
            StyleRef::Named("HorizontalLine"),
        );
        ui.set_focusable(line, false);
        let tree = m
            .job
            .as_ref()
            .and_then(|j| model.tree(&j.identifier))
            .cloned();
        let area = tree
            .as_ref()
            .map(|_| plain(ui, column, Layout::rel(1.0, 0.9)));
        let footer = ui.group(Some(column), Layout::rel(1.0, 0.07), true, Anchor::TopLeft);
        ui.set_group(footer, 0, 0.01, true);
        ui.recompute();
        self.stat_panel(stat, m, model, t);
        if let (Some(area), Some(tree)) = (area, tree) {
            // The main list content at build (§8.3): 0.9 of the column
            // built from the frame, minus the list padding.
            let column_build = (0.98 * frame_build_h as f32) as i32;
            let pad = self
                .ui
                .resources()
                .styles
                .style("GUIListBox")
                .map_or(10, |s| (s.padding[1] + s.padding[3]) as i32);
            let content_build = (0.9 * column_build as f32) as i32 - pad;
            let campaign = model.mode == super::GameMode::Campaign;
            self.talent_tree(area, &tree.subtrees, content_build, campaign);
        }
        self.footer(footer, m, t);
    }

    /// The stat panel (§8.2).
    fn stat_panel(&mut self, row: NodeId, m: &MemberView, model: &TabMenuModel, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let portrait = plain(ui, row, Layout::rel(0.25, 1.0));
        let names = ui.group(Some(row), Layout::rel(0.3, 1.0), false, Anchor::TopLeft);
        ui.set_group(names, gi(ui, 5.0), 0.0, false);
        ui.set_focusable(names, true);
        let skills = ui.group(Some(row), Layout::rel(0.45, 1.0), false, Anchor::TopRight);
        ui.set_group(skills, gi(ui, 5.0), 0.0, true);
        ui.recompute();
        if let Some(h) = m.head.clone() {
            self.add_custom(
                portrait,
                Custom::Head {
                    icon: h,
                    centred: true,
                },
            );
        }
        let ui = &mut self.ui;
        let job_color = m.job.as_ref().map(|j| j.color);
        let n = text(
            ui,
            names,
            Layout::rel(1.0, 0.0),
            &m.name,
            Alignment::TOP_LEFT,
            "SubHeadingFont",
        );
        if let Some(c) = job_color {
            ui.set_text_color(n, c);
        }
        if let Some(j) = &m.job {
            let id = text(
                ui,
                names,
                Layout::rel(1.0, 0.0),
                &j.name,
                Alignment::TOP_LEFT,
                "SmallFont",
            );
            ui.set_text_color(id, j.color);
        }
        if let Some(tr) = &m.trait_name {
            let s = label_value(&t.game("PersonalityTrait"), tr, &model.language);
            text(
                ui,
                names,
                Layout::rel(1.0, 0.0),
                &s,
                Alignment::TOP_LEFT,
                "SmallFont",
            );
        }
        // Skills (§8.2): the header without a colon, then the list.
        let h = text(
            ui,
            skills,
            Layout::rel(1.0, 0.0),
            &t.game("skills"),
            Alignment::TOP_LEFT,
            "SubHeadingFont",
        );
        ui.set_fixed_size(h, true);
        let list = ui.list_box(Some(skills), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_list_selectable(list, false);
        ui.recompute();
        let content = ui.list_content(list);
        let mut names_ids = Vec::new();
        let green =
            crate::hud::character::paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
        let red = crate::hud::character::paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
        let lw = ui.rect(content).w;
        for s in rules::character_skill_order(&m.skills) {
            let r = ui.group(Some(content), Layout::abs(lw, 0), true, Anchor::TopLeft);
            let name = text(
                ui,
                r,
                Layout::rel(0.7, 1.0),
                &s.name,
                Alignment::TOP_LEFT,
                "Font",
            );
            ui.set_tooltip(name, Some(s.description.clone()));
            let nh = ui.fit_text_height(name);
            ui.set_abs_size(r, [lw, nh]);
            ui.set_focusable(r, true);
            text(
                ui,
                r,
                Layout::rel(0.15, 1.0),
                &(s.level.floor() as i32).to_string(),
                Alignment::TOP_RIGHT,
                "Font",
            );
            if let Some(d) = rules::character_skill_change(s.level, s.effective) {
                let c = text(
                    ui,
                    r,
                    Layout::rel(0.15, 1.0),
                    &rules::change_text(d),
                    Alignment::TOP_RIGHT,
                    "Font",
                );
                ui.set_text_padding(c, [0.0; 4]);
                ui.set_text_color(c, if d > 0 { green } else { red });
            }
            names_ids.push(name);
        }
        ui.recompute();
        crate::hud::machines::frame::normalize(ui, &names_ids);
    }

    /// The talent tree layout, every talent locked (§8.3, D3).
    fn talent_tree(
        &mut self,
        area: NodeId,
        subtrees: &[SubTreeView],
        content_build_h: i32,
        campaign: bool,
    ) {
        let ui = &mut self.ui;
        let list = ui.list_box(Some(area), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(list, false);
        // The style's padding (vanilla 5 on every side).
        let pad = ui
            .resources()
            .styles
            .style("GUIListBox")
            .map_or([5; 4], |s| s.padding.map(|p| p as i32));
        ui.set_list_padding(list, pad);
        ui.recompute();
        let content = ui.list_content(list);
        let cr = ui.rect(content);
        let specs: Vec<&SubTreeView> = subtrees.iter().filter(|s| !s.primary).collect();
        let base = if campaign { 60.0 } else { 65.0 };
        let row_h = if specs.len() > 3 {
            gi(ui, base * 0.97)
        } else {
            gi(ui, base)
        };
        let header_h = gi(ui, 30.0);
        // Primary groups: the sum of their rows (§8.3).
        for p in subtrees.iter().filter(|s| s.primary) {
            let ui = &mut self.ui;
            let h = row_h * p.stages.len() as i32;
            let group = ui.group(
                Some(content),
                Layout::abs(cr.w, h),
                false,
                Anchor::TopCenter,
            );
            ui.set_fixed_size(group, true);
            for stage in &p.stages {
                self.option_row(group, cr.w, row_h, stage);
            }
        }
        if specs.is_empty() {
            self.ui.recompute();
            return;
        }
        // The specialisation list: max(tallest group, half the content
        // at build); groups max(0.333, 1 / n) wide, filling the width
        // with fewer than 3.
        let ui = &mut self.ui;
        let tallest = specs
            .iter()
            .map(|s| header_h + row_h * s.stages.len() as i32)
            .max()
            .unwrap_or(0);
        let mut h = tallest.max(content_build_h / 2);
        if specs.len() > 3 {
            let bar = crate::hud::crew::layout::scroll_thickness(ui.scale().scale, h);
            h += (0.9 * bar as f32) as i32;
        }
        let hlist = ui.group(Some(content), Layout::abs(cr.w, h), true, Anchor::TopLeft);
        ui.set_fixed_size(hlist, true);
        // max(0.333, 1 / n) with an integer quotient (0 for n > 1), so
        // trunc(0.333 × 720) = 239 as the spec derives; with fewer than 3
        // the groups are scaled up to fill the width.
        let col_w = if specs.len() < 3 {
            cr.w / specs.len() as i32
        } else {
            let quotient = (1 / specs.len()) as f32;
            (cr.w as f32 * quotient.max(0.333)) as i32
        };
        let mut names = Vec::new();
        for s in specs {
            let ui = &mut self.ui;
            let gh = header_h + row_h * s.stages.len() as i32;
            let col = ui.group(
                Some(hlist),
                Layout::abs(col_w, gh),
                false,
                Anchor::TopCenter,
            );
            ui.set_fixed_size(col, true);
            let head = plain(ui, col, Layout::abs(col_w, header_h));
            ui.set_fixed_size(head, true);
            let inner = ui.frame(
                Some(head),
                Layout::abs(col_w - gi(ui, 8.0), header_h).anchor(Anchor::Center),
                StyleRef::Named("SubtreeHeader"),
            );
            ui.set_focusable(inner, false);
            let n = text(
                ui,
                inner,
                Layout::rel(1.0, 1.0),
                &s.name,
                Alignment::CENTER,
                "SubHeadingFont",
            );
            ui.set_focusable(n, false);
            names.push(n);
            for stage in &s.stages {
                self.option_row(col, col_w, row_h, stage);
            }
        }
        self.ui.recompute();
        crate::hud::machines::frame::normalize(&mut self.ui, &names);
    }

    /// One option row, locked (§8.3).
    fn option_row(&mut self, parent: NodeId, w: i32, h: i32, stage: &[TalentView]) {
        let ui = &mut self.ui;
        let row = plain(ui, parent, Layout::abs(w, h));
        ui.set_fixed_size(row, true);
        let m8 = gi(ui, 8.0);
        let bg = ui.frame(
            Some(row),
            Layout::abs(w - m8, h - m8).anchor(Anchor::Center),
            StyleRef::Named("TalentBackground"),
        );
        ui.set_color(bg, LOCKED_BACKGROUND);
        ui.set_focusable(bg, false);
        let glow = ui.frame(
            Some(bg),
            Layout::rel(1.0, 1.0),
            StyleRef::Named("TalentBackgroundGlow"),
        );
        ui.set_visible(glow, false);
        // The corner icon: 0.2 of the row height (max 16), its offset
        // (size / 2) mirrored inward from the bottom-right corner; every
        // row is locked with 0 points (padlock, (81, 81, 81)).
        let side = ((0.2 * h as f32) as i32).min(16);
        let corner = ui.image(
            Some(row),
            Layout::rel(0.2, 0.2)
                .basis(ScaleBasis::BothHeight)
                .limits([0, 0], [16, 16])
                .anchor(Anchor::BottomRight)
                .offset(side / 2, side / 2),
            StyleRef::Named("TalentTreeLocked"),
        );
        let lock = ui
            .resources()
            .styles
            .style("TalentTreeLocked")
            .map_or(LOCKED_CORNER, |s| s.color);
        ui.set_color(corner, lock);
        ui.set_focusable(corner, false);
        // The centre group holds one stretching horizontal group; the
        // slots share its width equally, each icon a height-sized square
        // centred in its slot.
        let centre = ui.group(
            Some(row),
            Layout::rel(0.6, 0.9).anchor(Anchor::Center),
            false,
            Anchor::CenterLeft,
        );
        let slots = ui.group(
            Some(centre),
            Layout::rel(1.0, 1.0),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(slots, 0, 0.0, true);
        let mut icons = Vec::new();
        for talent in stage {
            let slot = plain(ui, slots, Layout::rel(1.0, 1.0));
            let square = plain(
                ui,
                slot,
                Layout::rel(1.0, 1.0)
                    .basis(ScaleBasis::BothHeight)
                    .anchor(Anchor::Center),
            );
            let b = ui.button(
                Some(square),
                Layout::rel(1.0, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::None,
            );
            ui.set_rich_tooltip(b, Some(talent_tooltip(talent)));
            icons.push((b, talent.icon.clone()));
        }
        for (b, icon) in icons {
            match icon {
                Some(icon) => {
                    self.add_custom(
                        b,
                        Custom::Icon {
                            icon,
                            color: LOCKED_ICON,
                        },
                    );
                }
                None => {
                    let ui = &mut self.ui;
                    let q = text(
                        ui,
                        b,
                        Layout::rel(1.0, 1.0),
                        "???",
                        Alignment::CENTER,
                        "LargeFont",
                    );
                    let red = crate::hud::character::paint::named(
                        ui,
                        "gui.Red",
                        Color::rgba(255, 0, 0, 255),
                    );
                    ui.set_text_color(q, red);
                    ui.set_focusable(q, false);
                }
            }
        }
    }

    /// The footer (§8.4): experience, talent points, Reset and Apply
    /// (disabled: nothing can be selected while every talent is locked).
    fn footer(&mut self, footer: NodeId, m: &MemberView, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let exp = ui.group(Some(footer), Layout::rel(0.59, 1.0), false, Anchor::TopLeft);
        let reset = ui.button(
            Some(footer),
            Layout::rel(0.19, 1.0),
            &t.game("reset"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonFreeScale"),
        );
        let apply = ui.button(
            Some(footer),
            Layout::rel(0.19, 1.0),
            &t.game("applysettingsbutton"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonFreeScale"),
        );
        ui.set_enabled(reset, false);
        ui.set_enabled(apply, false);
        let bar = ui.frame(Some(exp), Layout::rel(1.0, 0.5), StyleRef::None);
        ui.set_tooltip(bar, Some(t.game("experiencetooltip")));
        let (exp_text, fill) = rules::experience_text(m.experience);
        self.add_custom(bar, Custom::Progress { value: fill });
        let ui = &mut self.ui;
        let et = text(
            ui,
            bar,
            Layout::rel(1.0, 1.0),
            &exp_text,
            Alignment::CENTER_RIGHT,
            "Font",
        );
        ui.set_focusable(et, false);
        let points = t
            .game("talentmenu.points")
            .replace("[amount]", &m.talent_points.to_string());
        let pt = text(
            ui,
            exp,
            Layout::rel(1.0, 0.5).anchor(Anchor::BottomLeft),
            &points,
            Alignment::CENTER_RIGHT,
            "SubHeadingFont",
        );
        ui.set_auto_scale(pt, false, true);
        ui.recompute();
        crate::hud::machines::frame::normalize(ui, &[reset, apply]);
    }
}

/// A talent's tool tip (§8.3), as rich text: the name in white, a blank
/// line, the description with the "%" colour extension.
pub(crate) fn talent_tooltip(t: &TalentView) -> String {
    format!(
        "‖color:#FFFFFFFF‖{}‖color:end‖\n\n{}",
        t.name,
        crate::text::extend_color_to_percent_signs(&t.description)
    )
}
