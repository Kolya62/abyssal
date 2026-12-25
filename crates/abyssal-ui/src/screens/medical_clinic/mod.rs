// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The window of an outpost's clinic: the crew with their afflictions,
//! somebody's afflictions with their prices beside them, and the pending
//! heals with the button that pays for them.
//!
//! Rules: `docs/specs/campaign-ui/04-medical-clinic.md`.

mod model;
#[cfg(test)]
mod tests;

pub use model::{ClinicAction, ClinicModel, Patient, Treatable};

use abyssal_core::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_content::characters::appearance::HeadChoice;

use crate::UiDrawList;
use crate::color::Color;
use crate::hud::character::health::icon_color;
use crate::hud::character::paint::icon_fit;
use crate::hud::inventory::Icon;
use crate::input::InputEvent;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::{CrewArt, HeadPainter};
use crate::screens::service_window::{
    ServiceWindow, balance, currency, heading, make_room_for_bar, panel_width, same_scale,
};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

/// Affliction icons in a crew entry before the "+".
const STRIP: usize = 3;
/// Spacing of the pending list.
const PENDING_GAP: f32 = 8.0;

#[derive(Debug, Clone)]
enum Picture {
    Head(HeadChoice),
    Icon(Icon, Color),
}

#[derive(Debug, Clone, PartialEq)]
enum Control {
    Open(i32),
    Add(usize),
    TreatAll,
    Remove(i32, String),
}

/// The opened list of somebody's afflictions (§4).
#[derive(Debug, Clone)]
struct Popup {
    patient: i32,
    /// Top left corner asked for.
    at: [i32; 2],
    /// Rows: they keep the values of when they appeared.
    rows: Vec<Treatable>,
    /// What "treat all" adds: the values of the last change.
    all: Vec<Treatable>,
    /// Whether these are the values of a server.
    told: bool,
}

impl Popup {
    /// Follows the patient (§4.4): only a change of which afflictions there
    /// are counts.
    fn follow(&mut self, now: &[Treatable], told: bool) {
        // The server's answer takes the place of what this client believes
        // (`net-campaign.md` §8).
        if std::mem::replace(&mut self.told, told) != told {
            self.rows = now.to_vec();
            self.all = now.to_vec();
            return;
        }
        let same =
            now.len() == self.all.len() && now.iter().all(|a| self.all.iter().any(|b| a.same(b)));
        if same {
            return;
        }
        self.rows.retain(|r| now.iter().any(|a| a.same(r)));
        for a in now {
            if !self.rows.iter().any(|r| r.same(a)) {
                self.rows.push(a.clone());
            }
        }
        self.all = now.to_vec();
    }
}

#[derive(Debug, Default)]
struct Built {
    tab: Option<NodeId>,
    panel: Option<NodeId>,
    crew: Option<NodeId>,
    pending: Option<NodeId>,
    popup_list: Option<NodeId>,
    popup: Option<NodeId>,
    entries: Vec<(i32, NodeId, NodeId)>,
    controls: HashMap<NodeId, Control>,
    pictures: HashMap<NodeId, Picture>,
    everyone: Option<NodeId>,
    heal: Option<NodeId>,
    clear: Option<NodeId>,
}

/// The clinic's window.
#[derive(Debug)]
pub struct ClinicScreen {
    window: ServiceWindow,
    heads: HeadPainter,
    built: Built,
    revision: Option<u64>,
    popup: Option<Popup>,
    notice: Option<(MessageBox, [String; 2])>,
    /// Pending rows of the last update, and those that were there before
    /// it: the latter show their strength as the price (§5).
    updates: Option<u64>,
    rows: HashSet<(i32, String)>,
    old_rows: HashSet<(i32, String)>,
}

impl ClinicScreen {
    /// A closed window; `art` draws the portraits.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        art: Option<Arc<CrewArt>>,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            window: ServiceWindow::new(res, screen)?,
            heads: HeadPainter::new(art, 2),
            built: Built::default(),
            revision: None,
            popup: None,
            notice: None,
            updates: None,
            rows: HashSet::default(),
            old_rows: HashSet::default(),
        })
    }

    /// The window is shown.
    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    /// Shows the window.
    pub fn open(&mut self) {
        self.window.open();
        self.revision = None;
    }

    /// Hides the window; the list beside the crew closes.
    pub fn close(&mut self) {
        self.window.close();
        self.built = Built::default();
        self.popup = None;
        self.notice = None;
    }

    /// Takes an event of the game window.
    pub fn event(&mut self, ev: &InputEvent) {
        self.window.event(ev);
    }

    /// Healing did not work (§6): says why and closes the list.
    pub fn notify(&mut self, reason: &str, t: &dyn MenuTexts) {
        self.popup = None;
        self.revision = None;
        self.tell([t.game("medicalclinic.unabletoheal"), t.game(reason)], t);
    }

    fn tell(&mut self, texts: [String; 2], t: &dyn MenuTexts) {
        if let Some((old, _)) = self.notice.take() {
            old.close(&mut self.window.ui);
        }
        let ok = [t.game("Ok")];
        let b = MessageBox::build(&mut self.window.ui, &texts[0], &texts[1], &ok, None);
        self.notice = Some((b, texts));
    }

    /// One frame: what the player asked for and the sounds to play.
    pub fn update(
        &mut self,
        dt: f32,
        model: &ClinicModel,
        t: &dyn MenuTexts,
    ) -> (Vec<ClinicAction>, Vec<UiSound>) {
        let mut out = Vec::new();
        self.count_rows(model);
        if !self.is_open() {
            return (out, Vec::new());
        }
        let resized = self.window.take_resized();
        if resized {
            // New rows show their prices again.
            self.old_rows.clear();
        }
        if resized || self.revision != Some(model.revision) {
            self.build(model, t);
        }
        for (id, _, health) in &self.built.entries {
            if let Some(p) = model.patient(*id) {
                let text = percent(p.health, t);
                self.window.ui.set_text(*health, &text);
            }
        }
        let input = self.window.update(dt);
        if let Some((b, _)) = &self.notice {
            if (b.clicked(&input.events).is_some() || input.escape)
                && let Some((b, _)) = self.notice.take()
            {
                b.close(&mut self.window.ui);
            }
        } else if input.escape || input.secondary {
            self.close();
            out.push(ClinicAction::Closed);
            return (out, Vec::new());
        } else {
            for ev in &input.events {
                if let UiEvent::Clicked(id) = ev {
                    out.extend(self.click(*id, model));
                }
            }
        }
        (out, self.window.sounds())
    }

    fn count_rows(&mut self, model: &ClinicModel) {
        if self.updates == Some(model.updates) {
            return;
        }
        self.updates = Some(model.updates);
        let now: HashSet<(i32, String)> = model
            .crew
            .iter()
            .flat_map(|p| {
                p.pending
                    .iter()
                    .map(|t| (p.id, t.prefab.identifier.clone()))
            })
            .collect();
        let before = std::mem::replace(&mut self.rows, now);
        self.old_rows = self.rows.intersection(&before).cloned().collect();
    }

    fn click(&mut self, id: NodeId, model: &ClinicModel) -> Option<ClinicAction> {
        if Some(id) == self.built.everyone {
            return Some(ClinicAction::TreatEveryone);
        }
        if Some(id) == self.built.heal {
            return Some(ClinicAction::Heal);
        }
        if Some(id) == self.built.clear {
            return Some(ClinicAction::Clear);
        }
        match self.built.controls.get(&id)?.clone() {
            Control::Open(patient) => {
                let p = model.patient(patient)?;
                let ui = &self.window.ui;
                let at = [ui.rect(self.built.panel?).right(), ui.rect(id).y];
                self.popup = Some(Popup {
                    patient,
                    at,
                    rows: p.afflictions.clone(),
                    all: p.afflictions.clone(),
                    told: p.told,
                });
                self.revision = None;
                None
            }
            Control::Add(row) => {
                let popup = self.popup.as_ref()?;
                let t = popup.rows.get(row)?.clone();
                Some(ClinicAction::Add(popup.patient, vec![t]))
            }
            Control::TreatAll => {
                let popup = self.popup.as_ref()?;
                let pending = &model.patient(popup.patient)?.pending;
                let rest: Vec<Treatable> = popup
                    .all
                    .iter()
                    .filter(|a| !pending.iter().any(|p| p.same(a)))
                    .cloned()
                    .collect();
                (!rest.is_empty()).then_some(ClinicAction::Add(popup.patient, rest))
            }
            Control::Remove(patient, affliction) => Some(ClinicAction::Remove(patient, affliction)),
        }
    }

    // ---- building -------------------------------------------------------------------------

    fn build(&mut self, model: &ClinicModel, t: &dyn MenuTexts) {
        let scroll = |ui: &Ui, l: Option<NodeId>| l.map_or(0.0, |l| ui.list_scroll(l).0);
        let ui = &self.window.ui;
        let scrolls = [
            scroll(ui, self.built.crew),
            scroll(ui, self.built.pending),
            scroll(ui, self.built.popup_list),
        ];
        let notice = self.notice.take();
        self.revision = Some(model.revision);
        self.built = Built::default();
        let tab = self.window.begin();
        self.built.tab = Some(tab);
        let ui = &mut self.window.ui;
        let padded = ui.frame(
            Some(tab),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        ui.recompute();
        self.crew(padded, model, t);
        self.pending(padded, model, t);
        match self.popup.take() {
            Some(mut p) if model.patient(p.patient).is_some() => {
                if let Some(now) = model.patient(p.patient) {
                    p.follow(&now.afflictions, now.told);
                }
                self.show_popup(&p, model, t);
                self.popup = Some(p);
            }
            _ => {}
        }
        let ui = &mut self.window.ui;
        ui.update(0.0);
        let lists = [self.built.crew, self.built.pending, self.built.popup_list];
        for (l, s) in lists.into_iter().zip(scrolls) {
            if let Some(l) = l {
                ui.set_list_scroll(l, s);
            }
        }
        if let Some((_, texts)) = notice {
            self.tell(texts, t);
        }
        self.window.ui.update(0.0);
    }

    /// A column with its first row; the panel's frame and inner group.
    fn column(&mut self, parent: NodeId, anchor: Anchor) -> (NodeId, i32) {
        let ui = &mut self.window.ui;
        let r = ui.rect(parent);
        let width = scale_i(r.w, 0.45).min(panel_width(ui));
        let c = ui.group(
            Some(parent),
            Layout::abs(width, r.h).anchor(anchor),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(c, 0, 0.01, false);
        ui.recompute();
        // The head row takes 0.1 of the 1.1 the column's parts ask for.
        (c, scale_i(r.h, 0.99 / 1.1 / 10.0))
    }

    fn panel(&mut self, column: NodeId, head: i32) -> (NodeId, NodeId, Rect) {
        let ui = &mut self.window.ui;
        let r = ui.rect(column);
        let h = r.h - head - scale_i(r.h, 0.01);
        let frame = ui.frame(Some(column), Layout::abs(r.w, h), StyleRef::Default);
        let inner = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(inner, scale_i(h, 0.95 * 0.015), 0.0, false);
        ui.relayout_group(column);
        ui.recompute();
        let r = ui.rect(inner);
        (frame, inner, r)
    }

    /// The left column (§2).
    fn crew(&mut self, parent: NodeId, model: &ClinicModel, t: &dyn MenuTexts) {
        let (column, head) = self.column(parent, Anchor::TopLeft);
        let ui = &mut self.window.ui;
        let width = ui.rect(column).w;
        let row = ui.group(
            Some(column),
            Layout::abs(width, head),
            true,
            Anchor::CenterLeft,
        );
        heading(ui, row, &t.game("medicalclinic.medicalclinic"), false);
        let (frame, inner, r) = self.panel(column, head);
        self.built.panel = Some(frame);
        let ui = &mut self.window.ui;
        let button_h = scale_i(r.h, 0.985 * 0.05 / 1.05);
        let list_h = r.h - button_h - scale_i(r.h, 0.015);
        let list = ui.list_box(Some(inner), Layout::abs(r.w, list_h), StyleRef::Default);
        ui.set_list_selectable(list, false);
        let everyone = ui.button(
            Some(inner),
            Layout::abs(r.w, button_h),
            &t.game("medicalclinic.treateveryone"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(everyone, true, true);
        ui.set_enabled(
            everyone,
            model.crew.iter().any(|p| !p.afflictions.is_empty()),
        );
        ui.relayout_group(inner);
        ui.recompute();
        self.built.crew = Some(list);
        self.built.everyone = Some(everyone);
        let row = scale_i(ui.rect(ui.list_content(list)).h, 0.1);
        make_room_for_bar(ui, list, model.crew.len(), row);
        for p in &model.crew {
            self.entry(list, p, t);
        }
    }

    /// A crew entry (§2.2, §2.3).
    fn entry(&mut self, list: NodeId, p: &Patient, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let content = ui.list_content(list);
        let c = ui.rect(content);
        let size = [c.w, scale_i(c.h, 0.1)];
        let button = ui.button(
            Some(content),
            Layout::abs(size[0], size[1]),
            "",
            Alignment::CENTER,
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(button, true);
        let inner = [scale_i(size[0], 0.95), scale_i(size[1], 0.95)];
        let row = ui.group(
            Some(button),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            true,
            Anchor::CenterLeft,
        );
        ui.set_focusable(row, false);
        self.person(row, [scale_i(inner[0], 0.45), scale_i(inner[1], 0.9)], p);
        let ui = &mut self.window.ui;
        let strip_w = scale_i(inner[0], 0.43);
        let strip = ui.group(
            Some(row),
            Layout::abs(strip_w, inner[1]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_focusable(strip, false);
        let cell = scale_i(strip_w, 0.25);
        for a in p.afflictions.iter().take(STRIP) {
            let icon = ui.custom(Some(strip), Layout::abs(cell, inner[1]));
            ui.set_focusable(icon, false);
            if let Some(i) = &a.icon {
                let color = icon_color(ui, &a.prefab, f32::from(a.strength));
                self.built
                    .pictures
                    .insert(icon, Picture::Icon(i.clone(), color));
            }
        }
        if p.afflictions.len() > STRIP {
            let more = ui.text(
                Some(strip),
                Layout::abs(cell, inner[1]),
                "+",
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(more, Some("LargeFont"), false, None);
            ui.set_auto_scale(more, true, true);
            if let Some(c) = ui.resources().styles.color("Red") {
                ui.set_text_color(more, c);
            }
            ui.set_focusable(more, false);
        }
        let health = ui.text(
            Some(row),
            Layout::abs(inner[0] - scale_i(inner[0], 0.45) - strip_w, inner[1]),
            &percent(p.health, t),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(health, Some("SubHeadingFont"), false, None);
        ui.set_text_padding(health, [0.0; 4]);
        ui.set_auto_scale(health, true, false);
        if let Some(c) = ui.resources().styles.color("Green") {
            ui.set_text_color(health, c);
        }
        ui.set_focusable(health, false);
        self.built.controls.insert(button, Control::Open(p.id));
        self.built.entries.push((p.id, button, health));
    }

    /// Portrait, name and job (§2.1).
    fn person(&mut self, parent: NodeId, size: [i32; 2], p: &Patient) {
        let ui = &mut self.window.ui;
        let block = ui.group(
            Some(parent),
            Layout::abs(size[0], size[1]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_focusable(block, false);
        let picture = ui.custom(Some(block), Layout::abs(size[1], size[1]));
        ui.set_focusable(picture, false);
        if let Some(h) = p.head {
            self.built.pictures.insert(picture, Picture::Head(h));
        }
        let ui = &mut self.window.ui;
        let text_size = [(size[0] - size[1]).max(1), scale_i(size[1], 0.8)];
        let names = ui.group(
            Some(block),
            Layout::abs(text_size[0], text_size[1]),
            false,
            Anchor::TopLeft,
        );
        ui.set_focusable(names, false);
        for (k, text) in [&p.name, &p.job].into_iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let id = ui.text(
                Some(names),
                Layout::abs(text_size[0], text_size[1] / 2),
                text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_auto_scale(id, false, true);
            shorten(ui, id, text);
            if let Some(c) = p.job_color.filter(|_| k == 0) {
                ui.set_text_color(id, c);
            }
            ui.set_focusable(id, false);
        }
    }

    /// The right column (§2, §5).
    fn pending(&mut self, parent: NodeId, model: &ClinicModel, t: &dyn MenuTexts) {
        let (column, head) = self.column(parent, Anchor::TopRight);
        let ui = &mut self.window.ui;
        let r = ui.rect(column);
        let top = ui.frame(Some(column), Layout::abs(r.w, head), StyleRef::None);
        balance(ui, top, 1.0, model.balance, model.funds, t);
        let (_, inner, r) = self.panel(column, head);
        // Heading, list and footer ask for 0.05 + 0.9 + 0.1.
        let share = |s: f32| scale_i(r.h, 0.97 * s / 1.05);
        let ui = &mut self.window.ui;
        let title = ui.text(
            Some(inner),
            Layout::abs(r.w, share(0.05)),
            &t.game("medicalclinic.pendingheals"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), false, None);
        let list = ui.list_box(Some(inner), Layout::abs(r.w, share(0.9)), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.set_list_spacing(list, scale_i(1, PENDING_GAP * ui.scale().scale));
        let line = share(0.1) / 2;
        let row = ui.group(Some(inner), Layout::abs(r.w, line), true, Anchor::TopLeft);
        ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            &t.game("campaignstore.total"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let affordable = model.balance >= model.total;
        let total = ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            &currency(t, model.total),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(total, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(total, true, false);
        let color = if affordable { "TextColorNormal" } else { "Red" };
        if let Some(c) = ui.resources().styles.color(color) {
            ui.set_text_color(total, c);
        }
        let row = ui.group(
            Some(inner),
            Layout::abs(r.w, line),
            true,
            Anchor::CenterRight,
        );
        let mut button = |key: &str, sound| {
            let b = ui.button(
                Some(row),
                Layout::rel(0.33, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_click_sound(b, sound);
            b
        };
        let heal = button("medicalclinic.heal", UiSound::ConfirmTransaction);
        let clear = button("campaignstore.clearall", UiSound::Cart);
        same_scale(ui, &[heal, clear]);
        ui.set_enabled(heal, affordable && !model.waiting.is_empty());
        ui.relayout_group(inner);
        ui.recompute();
        self.built.pending = Some(list);
        self.built.heal = Some(heal);
        self.built.clear = Some(clear);
        let row = scale_i(ui.rect(ui.list_content(list)).h, 0.25)
            + scale_i(1, PENDING_GAP * ui.scale().scale);
        make_room_for_bar(ui, list, model.waiting.len(), row);
        for p in model.waiting.iter().filter_map(|id| model.patient(*id)) {
            self.waiting(list, p, t);
        }
    }

    /// A pending entry with its rows (§5).
    fn waiting(&mut self, list: NodeId, p: &Patient, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let content = ui.list_content(list);
        let c = ui.rect(content);
        let size = [c.w, scale_i(c.h, 0.25)];
        let frame = ui.frame(
            Some(content),
            Layout::abs(size[0], size[1]),
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(frame, true);
        ui.set_focusable(frame, false);
        let inner = [scale_i(size[0], 0.95), scale_i(size[1], 0.95)];
        let column = ui.group(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let head = scale_i(inner[1], 0.3);
        self.person(column, [inner[0], head], p);
        let ui = &mut self.window.ui;
        let rows = ui.list_box(
            Some(column),
            Layout::abs(inner[0], inner[1] - head),
            StyleRef::Default,
        );
        ui.set_list_selectable(rows, false);
        ui.set_list_scroll_always(rows, true);
        ui.recompute();
        let content = ui.list_content(rows);
        let c = ui.rect(content);
        for a in &p.pending {
            let ui = &mut self.window.ui;
            let h = scale_i(c.h, 0.33);
            let row = ui.frame(
                Some(content),
                Layout::abs(c.w, h),
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_fixed_size(row, true);
            ui.set_focusable(row, false);
            let line = ui.group(Some(row), Layout::abs(c.w, h), true, Anchor::CenterLeft);
            let icon = ui.custom(Some(line), Layout::abs(h, h));
            ui.set_focusable(icon, false);
            if let Some(i) = &a.icon {
                let color = icon_color(ui, &a.prefab, f32::from(a.strength));
                self.built
                    .pictures
                    .insert(icon, Picture::Icon(i.clone(), color));
            }
            let ui = &mut self.window.ui;
            let rest = c.w - h;
            let name = ui.text(
                Some(line),
                Layout::abs(scale_i(rest, 0.6), h),
                &a.name,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(name, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(name, false, true);
            shorten(ui, name, &a.name);
            // Matches original behaviour: a refreshed row shows the
            // strength where the price was (§5).
            let key = (p.id, a.prefab.identifier.clone());
            let shown = if self.old_rows.contains(&key) {
                a.strength
            } else {
                a.price
            };
            let price = ui.text(
                Some(line),
                Layout::abs(scale_i(rest, 0.2), h),
                &currency(t, i32::from(shown)),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(price, Some("SubHeadingFont"), false, None);
            ui.set_text_padding(price, [0.0; 4]);
            ui.set_auto_scale(price, true, true);
            let remove = ui.button(
                Some(line),
                Layout::abs(scale_i(rest, 0.2), h),
                "",
                Alignment::CENTER,
                StyleRef::Named("CrewManagementRemoveButton"),
            );
            ui.set_click_sound(remove, UiSound::Cart);
            self.built
                .controls
                .insert(remove, Control::Remove(key.0, key.1));
        }
    }

    /// The list beside the crew (§4).
    fn show_popup(&mut self, popup: &Popup, model: &ClinicModel, t: &dyn MenuTexts) {
        let Some(tab) = self.built.tab else { return };
        let ui = &mut self.window.ui;
        let r = ui.rect(tab);
        let size = [scale_i(r.w, 0.28), scale_i(r.h, 0.5)];
        let y = popup.at[1].min(ui.screen().1 as i32 - size[1]);
        let frame = ui.frame(
            Some(tab),
            Layout::abs(size[0], size[1]).offset(popup.at[0] - r.x, y - r.y),
            StyleRef::Default,
        );
        let inner = [scale_i(size[0], 0.95), scale_i(size[1], 0.9)];
        let column = ui.group(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let gap = scale_i(inner[1], 0.01);
        ui.set_group(column, gap, 0.0, false);
        let pending = model.patient(popup.patient).map_or(&[][..], |p| &p.pending);
        let open = |a: &Treatable| !pending.iter().any(|p| p.same(a));
        let all_h = scale_i(inner[1] - gap, 0.2);
        let all = ui.button(
            Some(column),
            Layout::abs(inner[0], all_h),
            &t.game("medicalclinic.treatall"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(all, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(all, true, true);
        ui.set_click_sound(all, UiSound::Cart);
        ui.set_enabled(all, popup.rows.iter().any(open));
        self.built.controls.insert(all, Control::TreatAll);
        let list = ui.list_box(
            Some(column),
            Layout::abs(inner[0], inner[1] - gap - all_h),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.recompute();
        self.built.popup = Some(frame);
        self.built.popup_list = Some(list);
        let row = scale_i(ui.rect(ui.list_content(list)).h, 0.33);
        make_room_for_bar(ui, list, popup.rows.len(), row);
        for (k, a) in popup.rows.iter().enumerate() {
            self.affliction(list, k, a, open(a), t);
        }
    }

    /// An affliction with its description and price (§4.1).
    fn affliction(
        &mut self,
        list: NodeId,
        index: usize,
        a: &Treatable,
        enabled: bool,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.window.ui;
        let dim = |c: Color| if enabled { c } else { c.scale(0.5) };
        let content = ui.list_content(list);
        let c = ui.rect(content);
        let size = [c.w, scale_i(c.h, 0.33)];
        let row = ui.frame(
            Some(content),
            Layout::abs(size[0], size[1]),
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(row, true);
        ui.set_enabled(row, enabled);
        let line = ui.frame(
            Some(row),
            Layout::rel(1.0, 0.01).anchor(Anchor::BottomCenter),
            StyleRef::Named("HorizontalLine"),
        );
        ui.set_focusable(line, false);
        let inner = [scale_i(size[0], 0.95), scale_i(size[1], 0.9)];
        let column = ui.group(
            Some(row),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let top_h = scale_i(inner[1], 0.33);
        let top = ui.group(
            Some(column),
            Layout::abs(inner[0], top_h),
            true,
            Anchor::CenterLeft,
        );
        let color = icon_color(ui, &a.prefab, f32::from(a.strength));
        let icon = ui.custom(Some(top), Layout::abs(top_h, top_h));
        ui.set_focusable(icon, false);
        if let Some(i) = &a.icon {
            self.built
                .pictures
                .insert(icon, Picture::Icon(i.clone(), dim(color)));
        }
        let normal = ui
            .resources()
            .styles
            .color("TextColorNormal")
            .unwrap_or(Color::WHITE);
        let rest = inner[0] - top_h;
        let name = ui.text(
            Some(top),
            Layout::abs(scale_i(rest, 0.5), top_h),
            &a.name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(name, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(name, false, true);
        shorten(ui, name, &a.name);
        ui.set_text_color(name, dim(normal));
        let named = |ui: &Ui, n: &str| ui.resources().styles.color(n).unwrap_or(Color::WHITE);
        let share = f32::from(a.strength) / a.prefab.max_strength.max(1.0);
        let grave = named(ui, "Orange").lerp(named(ui, "Red"), share.clamp(0.0, 1.0));
        let vitality = if a.vitality == 0 {
            String::new()
        } else {
            t.game("medicalclinic.vitalitydifference")
                .replace("[amount]", &(-a.vitality).to_string())
        };
        for text in [&vitality, &a.severity] {
            let id = ui.text(
                Some(top),
                Layout::abs(rest / 4, top_h),
                text,
                Alignment::CENTER,
                StyleRef::Default,
            );
            if !std::ptr::eq(text, &vitality) {
                ui.set_text_options(id, Some("SubHeadingFont"), false, None);
            }
            ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
            ui.set_auto_scale(id, true, true);
            ui.set_text_color(id, dim(grave));
        }
        let bottom = ui.group(
            Some(column),
            Layout::abs(inner[0], inner[1] - top_h),
            true,
            Anchor::CenterLeft,
        );
        let texts = [scale_i(inner[0], 0.8), inner[1] - top_h];
        let words = ui.group(
            Some(bottom),
            Layout::abs(texts[0], texts[1]),
            false,
            Anchor::TopLeft,
        );
        let price_h = scale_i(texts[1], 0.32);
        let description = ui.text(
            Some(words),
            Layout::abs(texts[0], texts[1] - price_h),
            &a.description,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(description, Some("SmallFont"), true, None);
        ui.set_text_color(description, dim(normal));
        ui.set_tooltip(description, Some(a.description.clone()));
        ui.recompute();
        ui.cut_lines(description, &t.game("ellipsis"));
        let price = ui.text(
            Some(words),
            Layout::abs(texts[0], price_h),
            &currency(t, i32::from(a.price)),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(price, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(price, true, true);
        ui.set_text_color(price, dim(normal));
        let add = ui.button(
            Some(bottom),
            Layout::abs(scale_i(inner[0], 0.2), scale_i(texts[1], 0.75)),
            "",
            Alignment::CENTER,
            StyleRef::Named("CrewManagementAddButton"),
        );
        ui.set_click_sound(add, UiSound::Cart);
        ui.set_enabled(add, enabled);
        self.built.controls.insert(add, Control::Add(index));
    }

    // ---- drawing --------------------------------------------------------------------------

    /// Draws the window with its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let pictures = &self.built.pictures;
        let heads = &mut self.heads;
        self.window.draw(list, &mut |ui, id, list| {
            let at = ui.rect(id).to_f32();
            match pictures.get(&id) {
                Some(Picture::Head(h)) => heads.draw(list, *h, at, 1.0),
                Some(Picture::Icon(i, c)) => icon_fit(list, i, at, *c, 1.0),
                None => {}
            }
        });
    }

    /// Texts that do not fit (`AGENTS.md` §5); the layout tests expect
    /// none.
    pub fn layout_problems(&self) -> Vec<String> {
        self.window.ui.text_problems()
    }

    /// The patient whose afflictions are listed beside their entry.
    pub fn shown(&self) -> Option<i32> {
        self.popup.as_ref().map(|p| p.patient)
    }

    /// Where somebody's entry is on screen (tests).
    pub fn entry_of(&self, patient: i32) -> Option<Rect> {
        let (_, id, _) = self.built.entries.iter().find(|(p, _, _)| *p == patient)?;
        Some(self.window.ui.rect(*id))
    }

    fn control(&self, wanted: &Control) -> Option<Rect> {
        let (id, _) = self.built.controls.iter().find(|(_, c)| *c == wanted)?;
        Some(self.window.ui.rect(*id))
    }

    /// The button that adds a row of the open list (tests).
    pub fn add_button(&self, row: usize) -> Option<Rect> {
        self.control(&Control::Add(row))
    }

    /// The button that adds everything of the open list (tests).
    pub fn treat_all_button(&self) -> Option<Rect> {
        self.control(&Control::TreatAll)
    }

    /// The button that takes a pending heal back (tests).
    pub fn remove_button(&self, patient: i32, affliction: &str) -> Option<Rect> {
        self.control(&Control::Remove(patient, affliction.to_owned()))
    }

    /// "Treat everyone", "Heal" and "Clear all" (tests).
    pub fn buttons(&self) -> Option<[Rect; 3]> {
        let b = &self.built;
        Some([b.everyone?, b.heal?, b.clear?].map(|id| self.window.ui.rect(id)))
    }
}

/// Health in percent.
fn percent(health: f32, t: &dyn MenuTexts) -> String {
    let n = health.round_ties_even() as i32;
    t.game("percentageformat")
        .replace("[value]", &n.to_string())
}

/// Cuts a one-line text to its block; the whole text becomes the tooltip.
fn shorten(ui: &mut Ui, id: NodeId, text: &str) {
    ui.recompute();
    let scale = ui.text_scale(id);
    let [left, _, right, _] = ui.text_padding(id);
    if ui.text_width(id) + left + right > ui.rect(id).w as f32 {
        ui.set_text_truncated(id, text);
        ui.set_text_scale(id, scale);
        ui.set_tooltip(id, Some(text.to_owned()));
    }
}
