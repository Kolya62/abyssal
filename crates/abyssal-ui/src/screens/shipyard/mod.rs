// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shipyard of an outpost, where submarines are bought, and its
//! terminal, where the crew changes to another one it owns: four of them
//! side by side in pages, the chosen one below.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §8, §10.

mod model;
#[cfg(test)]
mod tests;

pub use model::{Kind, Ship, ShipyardAction, ShipyardModel, SubLabel};

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::UiDrawList;
use crate::color::Color;
use crate::hud::character::paint;
use crate::hud::machines::frame::item_frame_margin;
use crate::input::{InputEvent, Key};
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::fill_spec_rows;
use crate::screens::service_window::{ServiceWindow, balance, currency, same_scale};
use crate::style::{SpriteDef, State};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, UiEvent, UiResources, UiSound};

// Matches original behaviour: `03-upgrades-shipyard.md` §8.1, §8.4.
/// Submarines on a page.
const PER_PAGE: usize = 4;
const BACK: Color = Color::rgba(8, 13, 19, 255);
const OUTLINE: Color = Color::rgba(112, 149, 129, 255);
const PADDING: f32 = 11.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Select(usize),
    Page(i32),
    Buy,
    Confirm,
    Transfer,
    Close,
}

/// An open message box and what its first answer does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ask {
    /// It only tells something.
    Notice,
    /// The first question; the outfit is looked at after it.
    First(ShipyardAction),
    /// The question about the outfit.
    Outfit(ShipyardAction),
}

#[derive(Debug, Default)]
struct Built {
    controls: HashMap<NodeId, Control>,
    /// The displays of the page, by submarine.
    displays: Vec<(NodeId, usize)>,
    outline: Option<NodeId>,
    /// The page dots; true: this page.
    dots: Vec<(NodeId, bool)>,
}

/// The shipyard window.
#[derive(Debug)]
pub struct ShipyardScreen {
    window: ServiceWindow,
    built: Built,
    revision: Option<u64>,
    page: usize,
    selected: Option<String>,
    transfer: bool,
    question: Option<(MessageBox, Ask)>,
    keys: Vec<Key>,
}

impl ShipyardScreen {
    /// A closed window.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            window: ServiceWindow::new(res, screen)?,
            built: Built::default(),
            revision: None,
            page: 0,
            selected: None,
            transfer: true,
            question: None,
            keys: Vec::new(),
        })
    }

    /// The window is shown.
    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    /// Shows the window: the terminal starts at the submarine of the next
    /// journey, the shipyard at its first one.
    pub fn open(&mut self, model: &ShipyardModel) {
        self.window.open();
        self.revision = None;
        self.transfer = true;
        self.keys.clear();
        let next = model
            .ships
            .iter()
            .position(|s| model.kind == Kind::Terminal && s.info.name == model.next())
            .unwrap_or(0);
        self.page = next / PER_PAGE;
        self.selected = model.ships.get(next).map(|s| s.info.name.clone());
    }

    /// Hides the window.
    pub fn close(&mut self) {
        self.window.close();
        self.built = Built::default();
        self.question = None;
    }

    /// Name of the chosen submarine.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Takes an event of the game window.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Key {
            key: key @ (Key::Left | Key::Right),
            pressed: true,
            ..
        } = ev
        {
            self.keys.push(key.clone());
        }
        self.window.event(ev);
    }

    /// One frame: what the player asked for and the sounds to play.
    pub fn update(
        &mut self,
        dt: f32,
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) -> (Vec<ShipyardAction>, Vec<UiSound>) {
        let keys = std::mem::take(&mut self.keys);
        if !self.is_open() {
            return (Vec::new(), Vec::new());
        }
        // New numbers wait for the answer: a rebuild drops an open question.
        let stale = self.revision != Some(model.revision) && self.question.is_none();
        if self.window.take_resized() || stale {
            self.build(model, t);
        }
        let input = self.window.update(dt);
        let mut out = Vec::new();
        if let Some((b, _)) = &self.question {
            let answer = b.clicked(&input.events);
            if (answer.is_some() || input.escape)
                && let Some((b, ask)) = self.question.take()
            {
                b.close(&mut self.window.ui);
                self.answer(answer == Some(0), ask, &mut out, model, t);
            }
            return (out, self.window.sounds());
        }
        if input.escape {
            self.close();
            return (vec![ShipyardAction::Closed], Vec::new());
        }
        for k in keys {
            self.step(if k == Key::Left { -1 } else { 1 }, model, t);
        }
        for ev in &input.events {
            let id = match ev {
                UiEvent::Clicked(id) => id,
                UiEvent::Toggled(id, on) => {
                    if self.built.controls.get(id) == Some(&Control::Transfer) {
                        self.transfer = *on;
                    }
                    continue;
                }
                _ => continue,
            };
            match self.built.controls.get(id).copied() {
                Some(Control::Close) => {
                    let sounds = self.window.sounds();
                    self.close();
                    return (vec![ShipyardAction::Closed], sounds);
                }
                Some(c) => self.click(c, model, t),
                None => {}
            }
        }
        (out, self.window.sounds())
    }

    // ---- choosing -------------------------------------------------------------------------

    fn ship<'a>(&self, model: &'a ShipyardModel) -> Option<&'a Ship> {
        let name = self.selected.as_deref()?;
        model.ships.iter().find(|s| s.info.name == name)
    }

    fn select(&mut self, index: usize, model: &ShipyardModel, t: &dyn MenuTexts) {
        if let Some(s) = model.ships.get(index)
            && self.selected.as_ref() != Some(&s.info.name)
        {
            self.selected = Some(s.info.name.clone());
            self.page = index / PER_PAGE;
            self.build(model, t);
        }
    }

    fn step(&mut self, by: isize, model: &ShipyardModel, t: &dyn MenuTexts) {
        let now = model
            .ships
            .iter()
            .position(|s| Some(&s.info.name) == self.selected.as_ref());
        if let Some(to) = now.and_then(|i| i.checked_add_signed(by)) {
            self.select(to, model, t);
        }
    }

    fn click(&mut self, c: Control, model: &ShipyardModel, t: &dyn MenuTexts) {
        match c {
            Control::Select(i) => self.select(i, model, t),
            Control::Page(by) => {
                let to = self.page as i32 + by;
                if to >= 0 && (to as usize) < pages(model) {
                    self.page = to as usize;
                    // The shipyard shows its first one; the terminal waits.
                    self.selected = model
                        .ships
                        .get(self.page * PER_PAGE)
                        .filter(|_| model.kind == Kind::Shop)
                        .map(|s| s.info.name.clone());
                    self.build(model, t);
                }
            }
            Control::Buy | Control::Confirm => {
                let Some(s) = self.ship(model) else { return };
                let name = s.info.name.clone();
                let ask = match c {
                    Control::Buy => ShipyardAction::Buy(name),
                    _ if s.owned => ShipyardAction::Switch(name, self.moves(model)),
                    _ => ShipyardAction::BuyAndSwitch(name, self.moves(model)),
                };
                self.prompt(s, ask, model, t);
            }
            Control::Transfer | Control::Close => {}
        }
    }

    /// The items move to the chosen submarine: never when it is the one
    /// they are in.
    fn moves(&self, model: &ShipyardModel) -> bool {
        self.transfer && self.selected.as_deref() != Some(&model.current)
    }

    // ---- questions ------------------------------------------------------------------------

    fn prompt(&mut self, s: &Ship, ask: ShipyardAction, model: &ShipyardModel, t: &dyn MenuTexts) {
        let money = t.game("credit").to_lowercase();
        let transfer = |moves: bool| {
            let text = if s.info.name == model.current {
                t.game("switchingbacktocurrentsub")
            } else {
                let key = if moves {
                    "itemswillbetransferred"
                } else {
                    "itemswontbetransferred"
                };
                format!("{} {}", t.game(key), t.game("toggleitemtransferprompt"))
            };
            format!("\n\n{text}")
        };
        let buys = !matches!(ask, ShipyardAction::Switch(..));
        let refusal = if !buys {
            None
        } else if model.balance < s.price {
            Some(
                t.game("notenoughmoneyforpurchasetext")
                    .replace("[currencyname]", &money)
                    .replace("[submarinename]", &s.label.name),
            )
        } else {
            s.requirement
                .as_ref()
                .map(|r| format!("{}\n{r}", t.game("notenoughreputationforsubpurchase")))
        };
        if let Some(text) = refusal {
            let header = t.game("purchasesubmarineheader");
            let ok = [t.game("Ok")];
            let b = MessageBox::build(&mut self.window.ui, &header, &text, &ok, None);
            self.question = Some((b, Ask::Notice));
            return;
        }
        let (header, body) = match &ask {
            ShipyardAction::Switch(_, moves) => (
                "switchsubmarineheader",
                t.game("switchsubmarinetext")
                    .replace("[submarinename1]", &model.current_label)
                    .replace("[submarinename2]", &s.label.name)
                    + &transfer(*moves),
            ),
            ShipyardAction::BuyAndSwitch(_, moves) => (
                "purchaseandswitchsubmarineheader",
                t.game("purchaseandswitchsubmarinetext")
                    .replace("[submarinename1]", &s.label.name)
                    .replace("[amount]", &s.price.to_string())
                    .replace("[currencyname]", &money)
                    .replace("[submarinename2]", &model.current_label)
                    + &transfer(*moves),
            ),
            _ => (
                "purchasesubmarineheader",
                format!(
                    "{}\n{}",
                    t.game("purchasesubmarinetext")
                        .replace("[submarinename]", &s.label.name)
                        .replace("[amount]", &s.price.to_string())
                        .replace("[currencyname]", &money),
                    t.game("submarineswitchinstruction")
                ),
            ),
        };
        let answers = [t.game("Yes"), t.game("Cancel")];
        let b = MessageBox::build(&mut self.window.ui, &t.game(header), &body, &answers, None);
        if let Some(yes) = b.buttons().first().filter(|_| buys) {
            self.window
                .ui
                .set_click_sound(*yes, UiSound::ConfirmTransaction);
        }
        self.question = Some((b, Ask::First(ask)));
    }

    fn answer(
        &mut self,
        yes: bool,
        ask: Ask,
        out: &mut Vec<ShipyardAction>,
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) {
        match ask {
            Ask::First(a) if yes => {
                let Some(s) = self.ship(model) else { return };
                let stays = matches!(
                    a,
                    ShipyardAction::Switch(_, false) | ShipyardAction::BuyAndSwitch(_, false)
                );
                let warning = (stays && s.info.name != model.current)
                    .then(|| outfit_warning(s, t))
                    .flatten();
                match warning {
                    Some((header, text)) => {
                        let answers = [t.game("ok"), t.game("cancel")];
                        let ui = &mut self.window.ui;
                        let b =
                            MessageBox::build(ui, &t.game(header), &t.game(text), &answers, None);
                        self.question = Some((b, Ask::Outfit(a)));
                    }
                    None => out.push(a),
                }
            }
            Ask::Outfit(a) if yes => out.push(a),
            // The terminal goes back to where it was.
            Ask::Outfit(ShipyardAction::Switch(..)) => {
                if let Some(i) = model.ships.iter().position(|s| s.info.name == model.next()) {
                    self.select(i, model, t);
                }
            }
            _ => {}
        }
    }

    // ---- building -------------------------------------------------------------------------

    fn at(&mut self, parent: NodeId, r: Rect, style: StyleRef<'_>) -> NodeId {
        let ui = &mut self.window.ui;
        let o = ui.rect(parent);
        ui.frame(
            Some(parent),
            Layout::abs(r.w, r.h).offset(r.x - o.x, r.y - o.y),
            style,
        )
    }

    fn build(&mut self, model: &ShipyardModel, t: &dyn MenuTexts) {
        self.revision = Some(model.revision);
        self.built = Built::default();
        self.question = None;
        self.page = self.page.min(pages(model) - 1);
        // What was bought leaves the shipyard.
        if self.ship(model).is_none() && model.kind == Kind::Shop {
            self.selected = model
                .ships
                .get(self.page * PER_PAGE)
                .map(|s| s.info.name.clone());
        }
        // The terminal's window stands in the game's picture.
        let tab = match model.kind {
            Kind::Shop => self.window.begin(),
            Kind::Terminal => self.window.begin_bare(),
        };
        let ui = &mut self.window.ui;
        ui.recompute();
        let r = ui.rect(tab);
        let size = [scale_i(r.w, 0.75), scale_i(r.h, 0.7)];
        let place = Rect::new(
            r.x + (r.w - size[0]) / 2,
            r.y + scale_i(r.h, 0.02),
            size[0],
            size[1],
        );
        let frame = self.at(tab, place, StyleRef::Default);
        let ui = &mut self.window.ui;
        let margin = item_frame_margin(ui);
        let p = scale_i(1, PADDING * ui.scale().scale).max(1);
        let inside = Rect::new(
            place.x + margin[0] / 2,
            place.y + margin[1] / 2,
            place.w - margin[0],
            place.h - margin[1],
        );
        let back = self.at(frame, inside, StyleRef::None);
        self.window.ui.set_color(back, Color::BLACK.scale(0.9));
        self.window.ui.set_focusable(back, false);
        let c = Rect::new(
            inside.x + 2 * p,
            inside.y + 2 * p,
            inside.w - 4 * p,
            inside.h - 4 * p,
        );
        // Rows from the top: heading, line, submarines, details, buttons.
        let gap = p * 3 / 2;
        let head = scale_i(c.h, 0.075);
        let line = scale_i(c.h, 0.01).max(2);
        let foot = scale_i(c.h, 0.075);
        let rest = c.h - head - line - foot - 4 * gap;
        let mut y = c.y;
        let mut row = |h: i32| {
            let r = Rect::new(c.x, y, c.w, h);
            y += h + gap;
            r
        };
        self.header(back, row(head), model, t);
        let l = self.at(back, row(line), StyleRef::Named("HorizontalLine"));
        self.window.ui.set_focusable(l, false);
        self.displays(back, row(rest / 2), p, model, t);
        self.details(back, row(rest - rest / 2), p, model, t);
        self.buttons(back, row(foot), p, model, t);
        self.window.ui.update(0.0);
    }

    fn header(&mut self, parent: NodeId, r: Rect, model: &ShipyardModel, t: &dyn MenuTexts) {
        let row = self.at(parent, r, StyleRef::None);
        let ui = &mut self.window.ui;
        ui.set_focusable(row, false);
        let title = ui.text(
            Some(row),
            Layout::rel(0.75, 1.0),
            &model.title,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.set_auto_scale(title, true, true);
        ui.set_focusable(title, false);
        let right = ui.frame(
            Some(row),
            Layout::rel(0.25, 1.0).anchor(Anchor::TopRight),
            StyleRef::None,
        );
        ui.set_focusable(right, false);
        balance(ui, right, 1.0, model.balance, model.funds, t);
    }

    /// The page of submarines and the page buttons (§8.4, §8.5).
    fn displays(
        &mut self,
        parent: NodeId,
        r: Rect,
        p: i32,
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) {
        let controls = scale_i(r.h, 0.1);
        let row = Rect::new(r.x, r.y, r.w, r.h - controls - p);
        if model.ships.is_empty() {
            let id = self.at(parent, row, StyleRef::None);
            if model.kind == Kind::Shop {
                let ui = &mut self.window.ui;
                let text = ui.text(
                    Some(id),
                    Layout::rel(1.0, 1.0),
                    &t.game("shipyardnosubsavailable"),
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_options(text, Some("SubHeadingFont"), true, None);
            }
            return;
        }
        let w = (row.w - 3 * p) / PER_PAGE as i32;
        for i in 0..PER_PAGE {
            let index = self.page * PER_PAGE + i;
            let place = Rect::new(row.x + i as i32 * (w + p), row.y, w, row.h);
            let back = self.at(parent, place, StyleRef::None);
            self.window.ui.set_color(back, BACK);
            if let Some(s) = model.ships.get(index) {
                self.display(back, place, p, (index, s), model, t);
            }
        }
        let count = pages(model);
        if count < 2 {
            return;
        }
        // White for this page, gray for the others.
        let ui = &mut self.window.ui;
        let k = ui.scale().scale;
        let dot = scale_i(11, 1.5 * k).max(4);
        let width = count as i32 * dot + (count as i32 - 1) * p;
        let mid = r.bottom() - controls / 2;
        let left = r.x + (r.w - width) / 2;
        for i in 0..count {
            let place = Rect::new(left + i as i32 * (dot + p), mid - dot / 2, dot, dot);
            let ui = &mut self.window.ui;
            let o = ui.rect(parent);
            let id = ui.custom(
                Some(parent),
                Layout::abs(dot, dot).offset(place.x - o.x, place.y - o.y),
            );
            ui.set_focusable(id, false);
            self.built.dots.push((id, i == self.page));
        }
        let side = scale_i(controls, 1.15);
        for (by, x, style) in [
            (-1, left - 3 * p - side, "GUIButtonToggleLeft"),
            (1, left + width + 3 * p, "GUIButtonToggleRight"),
        ] {
            let ui = &mut self.window.ui;
            let o = ui.rect(parent);
            let id = ui.button(
                Some(parent),
                Layout::abs(side, side).offset(x - o.x, mid - side / 2 - o.y),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            let to = self.page as i32 + by;
            ui.set_enabled(id, to >= 0 && (to as usize) < count);
            self.built.controls.insert(id, Control::Page(by));
        }
    }

    fn display(
        &mut self,
        back: NodeId,
        r: Rect,
        p: i32,
        (index, s): (usize, &Ship),
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.window.ui;
        let dim = s.requirement.is_some();
        let picture = Layout::rel(0.8, 1.0).anchor(Anchor::Center);
        match &s.preview {
            Some(path) => {
                let id =
                    ui.image_sprite(Some(back), picture, image(path), ScaleMode::SmallestExtent);
                ui.set_focusable(id, false);
                if dim {
                    ui.set_color(id, Color::rgba(128, 128, 128, 255));
                }
            }
            None => {
                let id = ui.text(
                    Some(back),
                    picture,
                    &t.game("SubPreviewImageNotFound"),
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_options(id, None, true, None);
                ui.set_focusable(id, false);
            }
        }
        let color = if dim {
            paint::named(ui, "TextColorDim", Color::WHITE)
        } else {
            paint::named(ui, "TextColorNormal", Color::WHITE)
        };
        let h = scale_i(r.h, 0.1);
        let select = ui.button(
            Some(back),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        self.built.controls.insert(select, Control::Select(index));
        self.built.displays.push((back, index));
        // The tier takes what it needs, the class the rest.
        let need = paint::measure(ui, "Font", &s.label.tier)[0] as i32 + 2;
        let tier = need.min(scale_i(r.w - 2 * p, 0.45));
        let mut line = |place: Rect, text: &str, font, align, tip: &str| {
            let id = ui.text(
                Some(back),
                Layout::abs(place.w, place.h).offset(place.x, place.y),
                text,
                align,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some(font), false, None);
            ui.set_text_padding(id, [0.0; 4]);
            ui.set_text_color(id, color);
            ui.set_auto_scale(id, true, true);
            if tip.is_empty() {
                ui.set_focusable(id, false);
            } else {
                ui.set_tooltip(id, Some(tip.to_owned()));
            }
            id
        };
        let w = r.w - 2 * p;
        line(
            Rect::new(p, p, w, h),
            &s.label.name,
            "SubHeadingFont",
            Alignment::CENTER,
            "",
        );
        // Class and tier share a row.
        let class = w - tier - p;
        let class_id = line(
            Rect::new(p, p + h, class, h),
            &s.label.class,
            "Font",
            Alignment::CENTER_LEFT,
            &s.label.class_tip,
        );
        let tier_id = line(
            Rect::new(p + w - tier, p + h, tier, h),
            &s.label.tier,
            "Font",
            Alignment::CENTER_RIGHT,
            &s.label.tier_tip,
        );
        let fee = if !s.owned {
            t.game("price").replace("[amount]", &currency(t, s.price))
        } else if s.info.name == model.next() {
            t.game("selectedsub")
        } else {
            String::new()
        };
        line(
            Rect::new(p, r.h - p - h, w, h),
            &fee,
            "SubHeadingFont",
            Alignment::CENTER,
            "",
        );
        // Their tooltips do not keep a click from the display.
        for id in [class_id, tier_id] {
            self.built.controls.insert(id, Control::Select(index));
        }
        if let Some(why) = &s.requirement {
            let ui = &mut self.window.ui;
            let id = ui.text(
                Some(back),
                Layout::rel(0.8, 0.5).anchor(Anchor::Center),
                why,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(id, None, true, None);
            ui.set_auto_scale(id, false, true);
            ui.set_focusable(id, false);
            let orange = paint::named(ui, "Orange", Color::WHITE);
            ui.set_text_color(id, orange);
        }
        if self.selected.as_ref() == Some(&s.info.name) {
            let ui = &mut self.window.ui;
            let id = ui.custom(Some(back), Layout::rel(1.0, 1.0));
            ui.set_focusable(id, false);
            self.built.outline = Some(id);
        }
    }

    /// Numbers and description of the chosen submarine (§8.6).
    fn details(
        &mut self,
        parent: NodeId,
        r: Rect,
        p: i32,
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) {
        let back = self.at(parent, r, StyleRef::None);
        self.window.ui.set_color(back, BACK);
        self.window.ui.set_focusable(back, false);
        let ship = self.ship(model);
        if let Some(path) = ship.and_then(|s| s.preview.as_ref()) {
            let ui = &mut self.window.ui;
            let id = ui.image_sprite(
                Some(back),
                Layout::rel(0.59, 1.0).anchor(Anchor::CenterRight),
                image(path),
                ScaleMode::LargestExtent,
            );
            ui.set_focusable(id, false);
            // Behind a text: darkened.
            ui.set_color(id, Color::rgba(70, 70, 70, 255));
            ui.set_clip_children(back, true);
        }
        // Only its look.
        let ui = &mut self.window.ui;
        let look = ui.list_box(Some(back), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_focusable(look, false);
        let Some(s) = ship else { return };
        let left = Rect::new(r.x + p, r.y + p, scale_i(r.w, 0.39) - p, r.h - 2 * p);
        let gap = scale_i(r.w, 0.02);
        let x = left.right() + gap;
        let bar = Rect::new(
            left.right(),
            r.y + scale_i(r.h, 0.1),
            gap,
            scale_i(r.h, 0.8),
        );
        let id = self.at(back, bar, StyleRef::Named("VerticalLine"));
        self.window.ui.set_focusable(id, false);
        let crush = model
            .crush
            .as_ref()
            .filter(|(n, _)| *n == s.info.name)
            .map(|(_, k)| *k);
        let mut list = |place: Rect| {
            let o = self.window.ui.rect(back);
            let ui = &mut self.window.ui;
            let list = ui.list_box(
                Some(back),
                Layout::abs(place.w, place.h).offset(place.x - o.x, place.y - o.y),
                StyleRef::None,
            );
            ui.set_list_selectable(list, false);
            ui.set_list_spacing(list, scale_i(5, ui.scale().scale));
            ui.recompute();
            ui.list_content(list)
        };
        let specs = list(left);
        let text = list(Rect::new(x, left.y, r.right() - p - x, left.h));
        let ui = &mut self.window.ui;
        fill_spec_rows(ui, specs, t, &s.info, s.vanilla, "Font", crush);
        let id = ui.text(
            Some(text),
            Layout::rel(1.0, 0.0),
            &s.label.description,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some("Font"), true, None);
        ui.fit_text_height(id);
        ui.set_focusable(id, false);
    }

    /// The transfer switch and the buttons (§8.1 row 5, §8.6).
    fn buttons(
        &mut self,
        parent: NodeId,
        r: Rect,
        p: i32,
        model: &ShipyardModel,
        t: &dyn MenuTexts,
    ) {
        let ship = self.ship(model);
        let can = ship.is_some_and(|s| s.info.name != model.next());
        let confirm = match (model.kind, ship.is_some_and(|s| s.owned)) {
            (Kind::Shop, false) => "purchaseandswitch",
            _ => "switchtosubmarinebutton",
        };
        // From the right.
        let mut all = vec![(Control::Confirm, confirm, can)];
        if model.kind == Kind::Shop {
            let buy = can && ship.is_some_and(|s| !s.owned);
            all.insert(0, (Control::Buy, "purchase", buy));
            all.insert(0, (Control::Close, "Close", true));
        }
        let w = scale_i(r.w, 0.2) - p;
        let mut x = r.right();
        let mut made = Vec::new();
        for (control, key, enabled) in all {
            x -= w;
            let ui = &mut self.window.ui;
            let o = ui.rect(parent);
            let id = ui.button(
                Some(parent),
                Layout::abs(w, r.h).offset(x - o.x, r.y - o.y),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonFreeScale"),
            );
            ui.set_enabled(id, enabled);
            self.built.controls.insert(id, control);
            made.push(id);
            x -= p;
        }
        same_scale(&mut self.window.ui, &made);
        let Some(s) = ship else { return };
        let place = Rect::new(r.x, r.y, x - r.x, r.h);
        let info = if s.info.name == model.current {
            can.then_some("switchingbacktocurrentsub")
        } else {
            model
                .pending
                .as_ref()
                .filter(|(n, _)| *n == s.info.name)
                .map(|(_, moves)| {
                    if *moves {
                        "itemtransferenabledreminder"
                    } else {
                        "itemtransferdisabledreminder"
                    }
                })
        };
        if let Some(key) = info {
            let o = self.window.ui.rect(parent);
            let ui = &mut self.window.ui;
            let id = ui.text(
                Some(parent),
                Layout::abs(place.w, place.h).offset(place.x - o.x, place.y - o.y),
                &t.game(key),
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_text_options(id, None, true, None);
            ui.set_auto_scale(id, false, true);
        } else if can {
            let ui = &mut self.window.ui;
            let label = t.game("transferitems");
            let side = r.h.min(scale_i(32, ui.scale().scale).max(20));
            let text = paint::measure(ui, "SubHeadingFont", &label)[0] as i32;
            let w = (side + text + 2 * p + 16).min(place.w);
            let o = ui.rect(parent);
            let id = ui.tick_box(
                Some(parent),
                Layout::abs(w, side).offset(
                    place.right() - w - o.x,
                    place.y + (place.h - side) / 2 - o.y,
                ),
                &label,
                StyleRef::Default,
            );
            if let Some(l) = ui.tick_box_label(id) {
                ui.set_text_options(l, Some("SubHeadingFont"), false, None);
                ui.set_auto_scale(l, true, true);
            }
            ui.set_ticked(id, self.transfer);
            self.built.controls.insert(id, Control::Transfer);
        }
    }

    // ---- drawing --------------------------------------------------------------------------

    /// Draws the window with its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let outline = self.built.outline;
        let dots = &self.built.dots;
        self.window.draw(list, &mut |ui, id, list| {
            if Some(id) == outline {
                let p = PADDING * ui.scale().scale;
                let r = ui.rect(id).to_f32();
                paint::outline(list, r, OUTLINE, (p / 2.0).floor().max(1.0));
            } else if let Some((_, here)) = dots.iter().find(|(d, _)| *d == id)
                && let Some(s) = paint::style_sprite(ui, "GUIPageIndicator", State::None)
                && let Some(icon) = paint::slot_icon_of(ui, &s)
            {
                let gray = Color::rgba(128, 128, 128, 255);
                let color = if *here { Color::WHITE } else { gray };
                paint::icon_quad(list, &icon, ui.rect(id).to_f32(), color);
            }
        });
    }

    /// Texts that do not fit (`AGENTS.md` §5); the layout tests expect
    /// none.
    pub fn layout_problems(&self) -> Vec<String> {
        self.window.ui.text_problems()
    }

    fn control(&self, wanted: Control) -> Option<Rect> {
        // The display itself, not the texts on it.
        self.built
            .controls
            .iter()
            .filter(|(_, c)| **c == wanted)
            .map(|(id, _)| {
                let ui = &self.window.ui;
                ui.rect(ui.tick_box_box(*id).unwrap_or(*id))
            })
            .max_by_key(|r| r.w * r.h)
    }

    /// The display of a submarine on this page (tests).
    pub fn display_of(&self, index: usize) -> Option<Rect> {
        self.control(Control::Select(index))
    }

    /// The page buttons (tests): −1 back, 1 forward.
    pub fn page_button(&self, by: i32) -> Option<Rect> {
        self.control(Control::Page(by))
    }

    /// Buying, confirming, the transfer switch, closing (tests).
    pub fn buttons_at(&self) -> [Option<Rect>; 4] {
        [
            Control::Buy,
            Control::Confirm,
            Control::Transfer,
            Control::Close,
        ]
        .map(|c| self.control(c))
    }

    /// The first answer of the open question (tests).
    pub fn first_answer(&self) -> Option<Rect> {
        let (b, _) = self.question.as_ref()?;
        b.buttons().first().map(|b| self.window.ui.rect(*b))
    }
}

fn pages(model: &ShipyardModel) -> usize {
    model.ships.len().div_ceil(PER_PAGE).max(1)
}

fn image(path: &Path) -> SpriteDef {
    SpriteDef {
        texture: Some(Arc::from(path)),
        source: None,
        size: [1.0, 1.0],
        overrides: Vec::new(),
    }
}

/// What the crew should know before it goes without its things (§8.7).
fn outfit_warning(s: &Ship, t: &dyn MenuTexts) -> Option<(&'static str, &'static str)> {
    let fuel = ("lowfuelheader", "lowfuelwarning");
    if s.owned && s.info.no_items {
        Some(("noitemsheader", "noitemswarning"))
    } else if !s.owned && !s.info.manually_outfitted {
        let own = ("itemtransferheader", "itemtransferwarning");
        Some(if t.game_opt(own.1).is_some() {
            own
        } else {
            fuel
        })
    } else {
        s.info.low_fuel.then_some(fuel)
    }
}
