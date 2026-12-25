// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the info frame, the tab buttons, the Crew tab with its
//! character panel and the Submarine tab.
//! Rules: docs/specs/tab-menu.md §3, §4, §5.

use crate::color::Color;
use crate::hud::machines::frame::{label_value, limit_string};
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

use super::model::{MemberView, TabMenuModel};
use super::rules::{self, Tab};
use super::{Built, Custom, TabMenu};

/// The gold of the controlled character's row: gold × 0.7 on all four
/// channels (§4.3).
pub const OWN_ROW: Color = Color {
    r: 178,
    g: 150,
    b: 0,
    a: 178,
};

/// A text block with a font, no wrapping.
pub(super) fn text(
    ui: &mut Ui,
    parent: NodeId,
    layout: Layout,
    s: &str,
    align: Alignment,
    font: &'static str,
) -> NodeId {
    let by_text = layout
        .absolute
        .map_or(layout.relative[1] == 0.0, |a| a[1] == 0);
    let id = ui.text(Some(parent), layout, s, align, StyleRef::Default);
    ui.set_text_options(id, Some(font), false, None);
    // The height came from the default font's text; this font may be larger.
    if by_text && !s.is_empty() {
        ui.fit_text_height(id);
    }
    id
}

/// A style-less, not focusable frame.
pub(super) fn plain(ui: &mut Ui, parent: NodeId, layout: Layout) -> NodeId {
    let id = ui.frame(Some(parent), layout, StyleRef::None);
    ui.set_focusable(id, false);
    id
}

/// trunc(v × g).
pub(super) fn gi(ui: &Ui, v: f32) -> i32 {
    (v * ui.scale().scale) as i32
}

/// The width of a string in a font slot (unscaled).
pub(super) fn measure(ui: &mut Ui, font: &'static str, s: &str) -> [f32; 2] {
    let Some(f) = ui.font(font) else {
        return [0.0; 2];
    };
    ui.text_renderer()
        .measure(&f, s)
        .map_or([0.0; 2], |(w, h)| [w, h])
}

/// `LimitString` (`machine-interfaces.md` §2.8) in a font.
pub(crate) fn limit(ui: &mut Ui, font: &'static str, s: &str, width: f32) -> String {
    let mut m = |p: &str| measure(ui, font, p)[0];
    limit_string(s, width, &mut m)
}

impl TabMenu {
    /// Builds the info frame and the selected tab (§3.1–§3.3).
    pub(super) fn build(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "layout").entered();
        let talents_of = self.built.talents_of;
        self.ui.clear();
        self.renaming = None;
        self.built = Built::default();
        let ui = &mut self.ui;
        let g = ui.scale().scale;
        let campaign = model.campaign.is_some() && model.mode == super::GameMode::Campaign;
        let canvas = ui.canvas();
        let info = ui.frame(
            Some(canvas),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(info, false);
        let (sw, _) = ui.screen();
        let uw = ui.ui_rect().w.max(1);
        let blocker = ui.frame(
            Some(info),
            Layout::rel(sw as f32 / uw as f32, 1.0).anchor(Anchor::Center),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_focusable(blocker, true);
        let content = ui.frame(
            Some(info),
            Layout::rel(0.45, 0.667)
                .anchor(Anchor::TopCenter)
                .rel_offset(0.0, 0.12),
            StyleRef::Default,
        );
        let row = ui.group(
            Some(content),
            Layout::rel(0.958, 0.943)
                .anchor(Anchor::TopCenter)
                .offset(0, (25.0 * g) as i32),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(row, 0, 0.01, false);
        let buttons = ui.group(Some(row), Layout::rel(0.07, 1.0), false, Anchor::TopLeft);
        ui.set_group(buttons, (5.0 * g) as i32, 0.0, false);
        let inner = ui.group(Some(row), Layout::rel(0.92, 1.0), false, Anchor::TopLeft);
        ui.set_group(inner, 0, 0.01, true);
        ui.recompute();
        let ir = ui.rect(inner);
        let hh = rules::holder_height(ir.h, g, campaign);
        let holder = ui.frame(Some(inner), Layout::abs(ir.w, hh), StyleRef::None);
        ui.set_focusable(holder, false);
        if campaign {
            self.build_balance(inner, ir, hh, model, t);
        }
        let ui = &mut self.ui;
        for tab in rules::tabs_for(model.mode, model.sub.is_some()) {
            let b = ui.button(
                Some(buttons),
                Layout::rel(1.0, 1.0).basis(ScaleBasis::BothWidth),
                "",
                Alignment::CENTER,
                StyleRef::Named(tab.style()),
            );
            ui.set_tooltip(b, Some(t.game(tab.tooltip_key())));
            if tab == Tab::Talents {
                let has_info = model.controlled.and_then(|c| model.member(c)).is_some();
                ui.set_enabled(b, has_info);
            }
            ui.set_selected(b, tab == self.selected);
            self.built.tabs.push((tab, b));
        }
        // A disabled Talents button while its tab is selected → Crew.
        if self.selected == Tab::Talents && model.controlled.and_then(|c| model.member(c)).is_none()
        {
            self.selected = Tab::Crew;
            for (tab, b) in &self.built.tabs {
                self.ui.set_selected(*b, *tab == Tab::Crew);
            }
        }
        self.ui.recompute();
        self.built.holder = Some(holder);
        self.built.holder_build_h = hh;
        match self.selected {
            Tab::Crew if !model.teams.is_empty() => self.build_teams(holder, model, t),
            Tab::Crew => self.build_crew(holder, model, t),
            Tab::Mission => {
                if let Some(m) = &model.mission {
                    self.build_mission(holder, m, model, t);
                }
            }
            Tab::Reputation => {
                if let Some(c) = model.campaign.as_ref().filter(|_| campaign) {
                    self.build_reputation(holder, c, t);
                }
            }
            Tab::Submarine => {
                if model.sub.is_some() {
                    self.build_submarine(holder, model, t);
                }
            }
            Tab::Talents => {
                let who = talents_of.or(model.controlled);
                let build_h = Some(self.built.holder_build_h);
                self.build_talents(holder, who, build_h, model, t);
                self.built.talents_for_controlled = talents_of.is_none();
            }
        }
        self.ui.recompute();
    }

    // ---- Crew tab (§4) -----------------------------------------------

    fn build_crew(&mut self, holder: NodeId, model: &TabMenuModel, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let hb = self.built.holder_build_h.max(1);
        let group = ui.group(Some(holder), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        let font_px = ui
            .font("HotkeyFont")
            .and_then(|f| f.main.as_ref().map(|m| m.px))
            .unwrap_or(12) as f32;
        let header_rel = font_px / hb as f32 * 1.5;
        let hr = ui.rect(holder);
        let bar = crate::hud::crew::layout::scroll_thickness(ui.scale().scale, hr.h);
        let header = ui.group(
            Some(group),
            Layout::rel(1.0 - bar as f32 / hr.w.max(1) as f32, header_rel).offset(2, 0),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(header, 2, 0.0, true);
        let list = ui.list_box(
            Some(group),
            Layout::rel(1.0, 1.0 - header_rel),
            StyleRef::Default,
        );
        ui.set_list_padding(list, [2, 5, 0, 0]);
        ui.set_list_scroll_always(list, true);
        ui.set_list_select_sound(list, true);
        ui.recompute();
        let hw = ui.rect(header).w.max(1) as f32;
        let s = (hw - 2.0) / hw;
        let job_rel = 0.138 * s;
        // Matches original behaviour: the share of the wallets' column.
        let several = model.campaign.as_ref().is_some_and(|c| c.money.is_some());
        let wallet_rel = if several { 0.206 * s } else { 0.0 };
        let mut cols = Vec::new();
        let name_rel = (1.0 - job_rel - wallet_rel) * s;
        let mut heads = vec![("tabmenu.job", job_rel), ("name", name_rel)];
        if several {
            heads.push(("crewwallet.wallet", wallet_rel));
        }
        for (key, rel) in heads {
            let b = ui.button(
                Some(header),
                Layout::rel(rel, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmallFreeScale"),
            );
            ui.set_text_options(b, Some("HotkeyFont"), false, Some(true));
            ui.set_focusable(b, false);
            cols.push(b);
        }
        ui.recompute();
        self.built.columns = (ui.rect(cols[0]).w, ui.rect(cols[1]).w);
        self.built.wallet_column = cols.get(2).map_or(0, |c| ui.rect(*c).w);
        self.built.crew_list = Some(list);
        self.fill_rows(model, t);
    }

    fn fill_rows(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(list) = self.built.crew_list else {
            return;
        };
        let content = self.ui.list_content(list);
        let cw = self.ui.rect(content).w;
        let (job_w, name_w) = self.built.columns;
        let rh = gi(&self.ui, 33.0);
        for m in model.crew.iter().filter(|m| m.alive) {
            let ui = &mut self.ui;
            let row = ui.frame(
                Some(content),
                Layout::abs(cw, rh),
                StyleRef::Named("ListBoxElement"),
            );
            let gold = model.controlled == Some(m.id);
            ui.set_normal_color(row, if gold { OWN_ROW } else { Color::TRANSPARENT });
            let inner = ui.group(
                Some(row),
                Layout::rel(1.0, 0.9).anchor(Anchor::Center),
                true,
                Anchor::TopLeft,
            );
            ui.set_group(inner, 2, 0.0, true);
            ui.recompute();
            let gh = ui.rect(inner).h;
            let color = m.job.as_ref().map_or(Color::WHITE, |j| j.color);
            let icon = plain(ui, inner, Layout::abs(job_w, gh));
            if let Some(i) = m.job.as_ref().and_then(|j| j.icon.clone()) {
                self.add_custom(icon, Custom::Icon { icon: i, color });
            }
            let ui = &mut self.ui;
            let name = limit(ui, "Font", &m.name, name_w as f32);
            let n = text(
                ui,
                inner,
                Layout::abs(name_w, gh),
                &name,
                Alignment::CENTER,
                "Font",
            );
            // The name was shortened to the whole width.
            ui.set_text_padding(n, [0.0; 4]);
            ui.set_text_color(n, color);
            ui.set_focusable(n, false);
            if self.built.wallet_column > 0 {
                self.wallet_cell(inner, [self.built.wallet_column, gh], m, t);
            }
            self.built.rows.push((row, m.id, m.alive));
        }
        self.ui.recompute();
    }

    /// Rebuilds the rows after a death or revival (§4.6): header and panel
    /// stay; the selection is lost.
    pub(super) fn refresh_rows(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(list) = self.built.crew_list else {
            return;
        };
        let content = self.ui.list_content(list);
        for c in self.ui.children(content) {
            self.ui.remove(c);
        }
        self.built.rows.clear();
        self.built.money.forget_cells();
        self.fill_rows(model, t);
    }

    /// The selected-character panel (§4.4) with the info panel (§4.5).
    pub(super) fn show_panel(&mut self, id: u16, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(holder) = self.built.holder else {
            return;
        };
        if let Some(p) = self.built.panel.take() {
            self.ui.remove(p);
        }
        self.built.manage = None;
        self.open_wallet(id, model);
        let Some(m) = model.member(id) else { return };
        let panel = self.ui.frame(
            Some(holder),
            Layout::rel(0.543, 0.69)
                .anchor(Anchor::TopRight)
                .pivot(Anchor::TopLeft)
                .rel_offset(-0.061, 0.0),
            StyleRef::Default,
        );
        self.ui.recompute();
        self.built.panel = Some(panel);
        self.info_panel(panel, m, model, t);
        self.wallet_page(panel, m, model, t);
        self.ui.recompute();
    }

    fn info_panel(&mut self, p: NodeId, m: &MemberView, model: &TabMenuModel, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let padded = ui.group(
            Some(p),
            Layout::rel(0.874, 0.58)
                .anchor(Anchor::TopCenter)
                .rel_offset(0.0, 0.05),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(padded, 0, 0.05, false);
        let header = ui.group(Some(padded), Layout::rel(1.0, 0.4), true, Anchor::TopLeft);
        let portrait = plain(ui, header, Layout::rel(0.425, 1.0));
        let texts = ui.group(
            Some(header),
            Layout::rel(0.575, 1.0),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(texts, 0, 0.02, true);
        let skills = ui.group(Some(padded), Layout::rel(1.0, 0.63), false, Anchor::TopLeft);
        ui.set_group(skills, 0, 0.0, true);
        ui.recompute();
        if let Some(h) = m.head.clone() {
            self.add_custom(
                portrait,
                Custom::Head {
                    head: h,
                    centred: false,
                },
            );
        }
        let ui = &mut self.ui;
        let f: &'static str = if ui.rect(padded).w < 280 {
            "SmallFont"
        } else {
            "Font"
        };
        let tw = ui.rect(texts).w as f32;
        let job_color = m.job.as_ref().map(|j| j.color);
        let row = |ui: &mut Ui, s: &str, font: &'static str, color: Option<Color>| {
            let id = text(
                ui,
                texts,
                Layout::rel(1.0, 0.25),
                s,
                Alignment::CENTER_LEFT,
                font,
            );
            ui.set_text_padding(id, [0.0; 4]);
            if let Some(c) = color {
                ui.set_text_color(id, c);
            }
            id
        };
        // Shortened as it is written: capitals are wider.
        let name = limit(ui, "Font", &m.name.to_uppercase(), tw);
        let n = row(ui, &name, "Font", job_color);
        ui.set_text_options(n, Some("Font"), false, Some(true));
        if let Some(j) = &m.job {
            row(ui, &j.name, f, job_color);
        }
        if let Some(tr) = &m.trait_name {
            let s = label_value(&t.game("PersonalityTrait"), tr, &model.language);
            row(ui, &s, f, None);
        }
        let manage = ui.button(
            Some(texts),
            Layout::rel(1.0, 0.25),
            &t.game("ClientPermission.ManageBotTalents"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(manage, true, false);
        // Always allowed in single player (§4.5 item 4).
        self.built.manage = Some((manage, m.id));
        let ui = &mut self.ui;
        if m.job.is_some() && m.alive {
            let first = label_value(&t.game("skills"), "", &model.language);
            let id = text(
                ui,
                skills,
                Layout::rel(1.0, 0.0),
                &first,
                Alignment::TOP_LEFT,
                f,
            );
            ui.set_text_padding(id, [0.0; 4]);
            ui.fit_text_height(id);
            for s in rules::panel_skill_order(&m.skills) {
                let color = rules::panel_skill_color(s.level);
                let b = text(
                    ui,
                    skills,
                    Layout::rel(1.0, 0.0),
                    &s.name,
                    Alignment::TOP_LEFT,
                    f,
                );
                ui.set_text_padding(b, [0.0; 4]);
                ui.fit_text_height(b);
                ui.set_text_color(b, color);
                ui.set_tooltip(b, Some(s.description.clone()));
                let v = text(
                    ui,
                    b,
                    Layout::rel(1.0, 1.0),
                    &rules::panel_skill_value(s.level, s.effective),
                    Alignment::TOP_RIGHT,
                    f,
                );
                ui.set_text_padding(v, [0.0; 4]);
                ui.set_text_color(v, color);
                ui.set_focusable(v, false);
            }
        } else if !m.alive {
            let red =
                crate::hud::character::paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            let id = text(
                ui,
                skills,
                Layout::rel(1.0, 0.0),
                &t.game("deceased"),
                Alignment::TOP_LEFT,
                f,
            );
            ui.set_text_color(id, red);
        }
    }

    // ---- Submarine tab (§5) --------------------------------------------

    fn build_submarine(&mut self, holder: NodeId, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(sub) = &model.sub else { return };
        let ui = &mut self.ui;
        let bg = ui.frame(
            Some(holder),
            Layout::rel(1.0, 1.0).anchor(Anchor::TopCenter),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_focusable(bg, false);
        let padded = plain(ui, holder, Layout::rel(0.97, 0.97).anchor(Anchor::Center));
        let button = ui.button(
            Some(padded),
            Layout::rel(1.0, 0.43),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_tooltip(button, Some(t.game("previewsubmarine")));
        crate::screens::new_game::preview_image(
            ui,
            button,
            sub.preview.as_deref(),
            &t.game("SubPreviewImageNotFound"),
        );
        let bh = {
            ui.recompute();
            ui.rect(button).h
        };
        let expand = ui.image(
            Some(button),
            Layout::rel(0.12, 0.12)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::BottomRight)
                .offset((0.03 * bh as f32) as i32, (0.03 * bh as f32) as i32),
            StyleRef::Named("ExpandButton"),
        );
        ui.set_color(expand, Color::WHITE);
        ui.set_focusable(expand, false);
        self.built.preview = Some(button);
        let group = ui.group(Some(padded), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.recompute();
        let gw = ui.rect(group).w;
        let name = crate::screens::new_game::sub_display_name(t, &sub.info);
        let nt = text(
            ui,
            group,
            Layout::abs(gw, 0),
            &name,
            Alignment::CENTER_LEFT,
            "LargeFont",
        );
        let h = ui.fit_text_height(nt);
        ui.set_abs_size(nt, [gw, h + gi(ui, 11.0) / 2]);
        ui.set_limits(nt, [0, h], [i32::MAX, i32::MAX]);
        ui.set_focusable(nt, false);
        let class = crate::screens::new_game::class_text(t, &sub.info);
        let ct = text(
            ui,
            group,
            Layout::abs(gw, 0),
            &class,
            Alignment::CENTER_LEFT,
            "SubHeadingFont",
        );
        let ch = ui.fit_text_height(ct);
        ui.set_limits(ct, [0, ch], [i32::MAX, i32::MAX]);
        ui.set_focusable(ct, false);
        // The specs list (§5.2; the campaign's upgrade view is boundary).
        let specs = ui.list_box(
            Some(padded),
            Layout::rel(1.0, 0.57).anchor(Anchor::BottomLeft),
            StyleRef::Default,
        );
        ui.set_list_selectable(specs, false);
        ui.recompute();
        let content = ui.list_content(specs);
        crate::screens::new_game::fill_specs(ui, content, t, &sub.info, sub.vanilla, "Font");
        ui.recompute();
    }
}
