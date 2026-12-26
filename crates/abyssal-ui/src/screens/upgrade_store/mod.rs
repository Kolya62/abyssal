// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The window of an outpost's submarine upgrades: modules by category,
//! exchangeable items, repairs, and the submarine from the side with
//! everything they are about.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §2–§7, §10.

mod model;
#[cfg(test)]
mod tests;
mod wheel;

pub use model::{
    Category, Choice, Material, Module, Plan, PlanItem, RefitAction, RefitModel, Repair,
    RepairOffer, Slot, SlotState, SubLabel, Tab,
};

use abyssal_core::collections::HashMap;

use crate::UiDrawList;
use crate::color::Color;
use crate::hud::character::paint::{self, icon_fit, icon_quad};
use crate::hud::inventory::Icon;
use crate::input::{InputEvent, Key};
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::service_window::{ServiceWindow, balance, currency, same_scale};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};
use wheel::{GAP, Wheel, strength};

// Matches original behaviour: `03-upgrades-shipyard.md` §2, §3, §5, §6.
const ENTRY_COLOR: Color = Color::rgba(101, 135, 121, 150);
const PLAN_SHARE: f32 = 0.9;
const EDGE_WIDTH: f32 = 10.0;
const REPAIR_HEIGHT: f32 = 96.0;
const TIP_MIN: [i32; 2] = [250, 150];
const TIP_ROWS: usize = 4;
/// Seconds a material that can be several things shows each of them.
const KIND_SECONDS: f32 = 3.0;

const TABS: [(Tab, &str); 3] = [
    (Tab::Upgrades, "UICategory.Upgrades"),
    (Tab::Customize, "UICategory.Customize"),
    (Tab::Maintenance, "UICategory.Maintenance"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Tab(Tab),
    Entry(usize),
    Item(usize),
    Buy(usize),
    Swap(i64, usize),
    Uninstall(i64),
    Repair(Repair),
}

/// What the open question is about.
type Ask = RefitAction;

#[derive(Debug, Clone)]
enum Picture {
    Icon(Icon, Color),
    /// The glow of the chosen entry (this index).
    Glow(usize),
    /// A module of the wheel's entry of this index.
    Indicator(Icon, usize),
    /// A material: its kinds take turns.
    Material(Vec<(String, Option<(Icon, Color)>)>, bool),
    /// An item of the plan.
    Item(usize),
    /// The hull and its rooms.
    Hull,
    /// The schematics of an exchange.
    Schematic,
}

/// An entry of the wheel with what fades.
#[derive(Debug, Clone)]
struct Fading {
    frame: NodeId,
    texts: Vec<(NodeId, Color)>,
    images: Vec<(NodeId, Color)>,
    enabled: bool,
    /// How much of its colour is left.
    left: f32,
    /// The colour it glows in while chosen.
    glow: Color,
}

#[derive(Debug, Default)]
struct Built {
    tab: Option<NodeId>,
    main: Rect,
    /// Where the wheel's entries lie.
    column: Rect,
    /// Height of an entry and its gap.
    step: i32,
    entries: Vec<Fading>,
    detail: Option<NodeId>,
    list: Option<NodeId>,
    /// The submarine's rectangle on the plan.
    plan: Rect,
    preview: Option<NodeId>,
    controls: HashMap<NodeId, Control>,
    pictures: HashMap<NodeId, Picture>,
    /// Rows of the open slot, by choice.
    choices: Vec<(NodeId, usize)>,
    repairs: Vec<(NodeId, Repair)>,
    tip: Option<NodeId>,
}

/// Something on the plan under the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hovered {
    Item(usize),
    Wall,
}

/// The upgrade window.
#[derive(Debug)]
pub struct RefitScreen {
    window: ServiceWindow,
    built: Built,
    revision: Option<u64>,
    tab: Tab,
    wheels: [Wheel; 2],
    question: Option<(MessageBox, Ask)>,
    hovered: Option<Hovered>,
    enter: bool,
    time: f32,
}

impl RefitScreen {
    /// A closed window.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            window: ServiceWindow::new(res, screen)?,
            built: Built::default(),
            revision: None,
            tab: Tab::default(),
            wheels: [Wheel::default(); 2],
            question: None,
            hovered: None,
            enter: false,
            time: 0.0,
        })
    }

    /// The window is shown.
    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    /// Shows the window; it remembers its part.
    pub fn open(&mut self) {
        self.window.open();
        self.revision = None;
    }

    /// Hides the window.
    pub fn close(&mut self) {
        self.window.close();
        self.built = Built::default();
        self.question = None;
        self.hovered = None;
    }

    /// Takes an event of the game window.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Key {
            key: Key::Enter,
            pressed: true,
            repeat: false,
            ..
        } = ev
        {
            self.enter = true;
        }
        self.window.event(ev);
    }

    fn wheel(&mut self) -> Option<&mut Wheel> {
        match self.tab {
            Tab::Upgrades => Some(&mut self.wheels[0]),
            Tab::Customize => Some(&mut self.wheels[1]),
            Tab::Maintenance => None,
        }
    }

    /// The entry at the top of the list on the left.
    pub fn chosen(&self) -> usize {
        self.wheels[usize::from(self.tab == Tab::Customize)].chosen
    }

    /// One frame: what the player asked for and the sounds to play.
    pub fn update(
        &mut self,
        dt: f32,
        model: &RefitModel,
        t: &dyn MenuTexts,
    ) -> (Vec<RefitAction>, Vec<UiSound>) {
        let mut out = Vec::new();
        let enter = std::mem::take(&mut self.enter);
        if !self.is_open() {
            return (out, Vec::new());
        }
        self.time += dt;
        if self.window.take_resized() || self.revision != Some(model.revision) {
            self.build(model, t);
        }
        self.place_entries();
        let input = self.window.update(dt);
        if let Some((b, _)) = &self.question {
            let answer = b.clicked(&input.events).or(enter.then_some(0));
            if (answer.is_some() || input.escape)
                && let Some((b, ask)) = self.question.take()
            {
                b.close(&mut self.window.ui);
                if answer == Some(0) {
                    if enter {
                        self.window.ui.push_sound(UiSound::Select);
                    }
                    out.push(ask);
                }
            }
            return (out, self.window.sounds());
        }
        if input.escape || input.secondary {
            self.close();
            return (vec![RefitAction::Closed], Vec::new());
        }
        self.turn(input.wheel, model, t);
        for ev in &input.events {
            if let UiEvent::Clicked(id) = ev
                && let Some(c) = self.built.controls.get(id).copied()
            {
                self.click(c, model, t);
            }
        }
        self.hover(model, t);
        (out, self.window.sounds())
    }

    // ---- choosing -------------------------------------------------------------------------

    fn count(&self, model: &RefitModel) -> usize {
        match self.tab {
            Tab::Upgrades => model.categories.len(),
            Tab::Customize => model.slots.len(),
            Tab::Maintenance => 0,
        }
    }

    fn choose(&mut self, entry: usize, model: &RefitModel, t: &dyn MenuTexts) {
        if entry >= self.count(model) || entry == self.chosen() {
            return;
        }
        if let Some(w) = self.wheel() {
            w.choose(entry);
        }
        self.window.ui.push_sound(UiSound::Select);
        self.build(model, t);
    }

    /// The mouse wheel over the list on the left (S7).
    fn turn(&mut self, notches: f32, model: &RefitModel, t: &dyn MenuTexts) {
        let [x, y] = self.window.ui.mouse_pos();
        if notches == 0.0 || !self.built.column.contains([x, y]) {
            return;
        }
        let now = self.chosen();
        let to = if notches > 0.0 {
            now.checked_sub(1)
        } else {
            Some(now + 1)
        };
        if let Some(to) = to {
            self.choose(to, model, t);
        }
    }

    fn click(&mut self, control: Control, model: &RefitModel, t: &dyn MenuTexts) {
        match control {
            Control::Tab(tab) => {
                if tab != self.tab {
                    self.tab = tab;
                    self.build(model, t);
                }
            }
            Control::Entry(i) => self.choose(i, model, t),
            Control::Item(i) => {
                // The category that names the fewest kinds fits best.
                let to = match self.tab {
                    Tab::Upgrades => model
                        .categories
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.items.contains(&i))
                        .min_by_key(|(_, c)| c.breadth)
                        .map(|(k, _)| k),
                    Tab::Customize => model.slots.iter().position(|s| s.plan == Some(i)),
                    Tab::Maintenance => None,
                };
                if let Some(to) = to {
                    self.choose(to, model, t);
                }
            }
            Control::Buy(id) => {
                let found = model
                    .categories
                    .iter()
                    .flat_map(|c| &c.modules)
                    .find(|m| m.id == id);
                if let Some(m) = found {
                    let body = t
                        .game("Upgrades.PurchasePromptBody")
                        .replace("[upgradename]", &m.name)
                        .replace("[amount]", &m.price.to_string());
                    self.ask(purchase(t), &body, true, RefitAction::Buy(id), t);
                }
            }
            Control::Swap(slot, item) => {
                let found = model
                    .slots
                    .iter()
                    .find(|s| s.id == slot)
                    .and_then(|s| s.choices.iter().find(|c| c.item == item));
                if let Some(c) = found {
                    let (header, key) = (
                        if c.price > 0 {
                            purchase(t)
                        } else {
                            t.game("confirm")
                        },
                        if c.bought {
                            "upgrades.itemswappromptbody"
                        } else {
                            "upgrades.purchaseitemswappromptbody"
                        },
                    );
                    let body = t
                        .game(key)
                        .replace("[itemtoinstall]", &c.name)
                        .replace("[amount]", &c.full_price.to_string());
                    self.ask(header, &body, false, RefitAction::Swap(slot, item), t);
                }
            }
            Control::Uninstall(slot) => {
                if let Some(s) = model.slots.iter().find(|s| s.id == slot) {
                    let key = if s.state == SlotState::Pending {
                        "upgrades.cancelitemswappromptbody"
                    } else {
                        "upgrades.itemuninstallpromptbody"
                    };
                    let body = t.game(key).replace("[itemtouninstall]", &s.name);
                    let header = t.game("upgrades.refundprompttitle");
                    self.ask(header, &body, false, RefitAction::Uninstall(slot), t);
                }
            }
            Control::Repair(what) => {
                if let Some(r) = model.repairs.iter().find(|r| r.what == what) {
                    let key = match what {
                        Repair::Hull => "WallRepairs.PurchasePromptBody",
                        Repair::Items => "ItemRepairs.PurchasePromptBody",
                        Repair::Shuttles => "ReplaceLostShuttles.PurchasePromptBody",
                    };
                    let body = t.game(key).replace("[amount]", &r.price.to_string());
                    self.ask(purchase(t), &body, true, RefitAction::Repair(what), t);
                }
            }
        }
    }

    fn ask(&mut self, header: String, body: &str, pays: bool, ask: Ask, t: &dyn MenuTexts) {
        let answers = [t.game("Ok"), t.game("Cancel")];
        let b = MessageBox::build(&mut self.window.ui, &header, body, &answers, None);
        if let Some(ok) = b.buttons().first().filter(|_| pays) {
            self.window
                .ui
                .set_click_sound(*ok, UiSound::ConfirmTransaction);
        }
        self.question = Some((b, ask));
    }

    // ---- the plan -------------------------------------------------------------------------

    /// What is under the mouse on the plan, and its tooltip (§6.3, §6.4).
    fn hover(&mut self, model: &RefitModel, t: &dyn MenuTexts) {
        let ui = &self.window.ui;
        let on = self.built.controls.iter().find_map(|(id, c)| match c {
            Control::Item(i) if ui.mouse_is_on(*id) => Some(Hovered::Item(*i)),
            _ => None,
        });
        let on = on.or_else(|| {
            let mouse = ui.mouse_pos();
            let preview = self.built.preview?;
            (ui.mouse_is_on(preview) && self.on_hull(mouse, &model.plan)).then_some(Hovered::Wall)
        });
        if on != self.hovered {
            self.hovered = on;
            if let Some(old) = self.built.tip.take() {
                self.window.ui.remove(old);
            }
            if let (Some(h), Some(tab)) = (on, self.built.tab) {
                let (name, lines) = match h {
                    Hovered::Item(i) => match model.plan.items.get(i) {
                        Some(p) => (p.name.clone(), &p.upgrades),
                        None => return,
                    },
                    Hovered::Wall => (t.game("upgradecategory.walls"), &model.plan.wall_upgrades),
                };
                self.built.tip = Some(tooltip(&mut self.window.ui, tab, &name, lines, t));
            }
        }
        // It follows the mouse, on its other side at the window's edge.
        if let Some(tip) = self.built.tip {
            let ui = &mut self.window.ui;
            let [x, y] = ui.mouse_pos().map(|v| v as i32);
            let r = ui.rect(tip);
            let (w, h) = (ui.screen().0 as i32, ui.screen().1 as i32);
            let left = if x + 20 + r.w > w {
                x - 20 - r.w
            } else {
                x + 20
            };
            let top = (y + 20).min(h - r.h);
            ui.set_offset(tip, [left, top]);
        }
    }

    fn on_hull(&self, [x, y]: [f32; 2], plan: &Plan) -> bool {
        let r = self.built.plan.to_f32();
        plan.edges.iter().any(|(a, b)| {
            let p = |v: &[f32; 2]| [r[0] + v[0] * r[2], r[1] + v[1] * r[3]];
            let (a, b) = (p(a), p(b));
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0] * d[0] + d[1] * d[1];
            let along = if len > 0.0 {
                (((x - a[0]) * d[0] + (y - a[1]) * d[1]) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let off = [a[0] + d[0] * along - x, a[1] + d[1] * along - y];
            off[0].hypot(off[1]) <= EDGE_WIDTH
        })
    }

    /// The items and walls that stand out now.
    fn highlighted(&self, model: &RefitModel) -> (Vec<usize>, bool) {
        let chosen = self.chosen();
        match self.tab {
            Tab::Upgrades => match model.categories.get(chosen).filter(|c| c.enabled) {
                Some(c) => (c.items.clone(), c.wall),
                None => (Vec::new(), false),
            },
            Tab::Customize => (
                model
                    .slots
                    .get(chosen)
                    .and_then(|s| s.plan)
                    .into_iter()
                    .collect(),
                false,
            ),
            Tab::Maintenance => {
                let on = self
                    .built
                    .repairs
                    .iter()
                    .find(|(f, _)| self.window.ui.mouse_is_on(*f))
                    .map(|(_, r)| *r);
                let devices = || {
                    let items = model.plan.items.iter().enumerate();
                    items.filter(|(_, p)| !p.port).map(|(i, _)| i).collect()
                };
                match on {
                    Some(Repair::Hull) => (Vec::new(), true),
                    Some(Repair::Items) => (devices(), false),
                    _ => (Vec::new(), false),
                }
            }
        }
    }

    // ---- building -------------------------------------------------------------------------

    fn build(&mut self, model: &RefitModel, t: &dyn MenuTexts) {
        let scroll = self
            .built
            .list
            .map_or(0.0, |l| self.window.ui.list_scroll(l).0);
        let same_list = self.revision != Some(model.revision);
        let question = self.question.take().map(|(_, a)| a);
        self.revision = Some(model.revision);
        self.built = Built::default();
        self.hovered = None;
        let most = self.count(model).saturating_sub(1);
        if let Some(w) = self.wheel() {
            w.chosen = w.chosen.min(most);
        }
        let tab = self.window.begin();
        self.built.tab = Some(tab);
        let ui = &mut self.window.ui;
        let glow = ui.frame(
            Some(tab),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            StyleRef::Named("OuterGlow"),
        );
        ui.set_color(glow, Color::BLACK.scale(0.7));
        ui.set_focusable(glow, false);
        let padded = ui.frame(
            Some(glow),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        ui.recompute();
        let r = ui.rect(padded);
        let head = Rect::new(r.x, r.y, r.w, scale_i(r.h, 0.1));
        self.built.main = Rect::new(r.x, r.y + head.h, r.w, r.h - head.h);
        self.header(padded, head, model, t);
        self.plan(padded, model);
        self.corner(padded, model);
        match self.tab {
            Tab::Upgrades => {
                self.categories(padded, model);
                if let Some(c) = model.categories.get(self.chosen()).filter(|c| c.enabled) {
                    self.detail(padded);
                    for m in c.modules.iter().filter(|m| m.max > 0) {
                        self.module(m, t);
                    }
                }
            }
            Tab::Customize => {
                self.slots(padded, model, t);
                if let Some(s) = model.slots.get(self.chosen()) {
                    self.detail(padded);
                    if s.leads {
                        self.slot(s, model, t);
                    }
                }
                self.schematic(padded);
            }
            Tab::Maintenance => self.repairs(padded, model, t),
        }
        let ui = &mut self.window.ui;
        ui.update(0.0);
        if let Some(l) = self.built.list.filter(|_| same_list) {
            ui.set_list_scroll(l, scroll);
        }
        if let Some(a) = question {
            let control = match a {
                RefitAction::Buy(i) => Control::Buy(i),
                RefitAction::Swap(s, i) => Control::Swap(s, i),
                RefitAction::Uninstall(s) => Control::Uninstall(s),
                RefitAction::Repair(r) => Control::Repair(r),
                RefitAction::Closed => return,
            };
            self.click(control, model, t);
        }
        self.window.ui.update(0.0);
    }

    /// A frame at a place on the screen inside `parent`.
    fn at(&mut self, parent: NodeId, r: Rect, style: StyleRef<'_>) -> NodeId {
        let ui = &mut self.window.ui;
        let o = ui.rect(parent);
        ui.frame(
            Some(parent),
            Layout::abs(r.w, r.h).offset(r.x - o.x, r.y - o.y),
            style,
        )
    }

    /// Title, parts and balance (§2 "header row").
    fn header(&mut self, parent: NodeId, r: Rect, model: &RefitModel, t: &dyn MenuTexts) {
        let left = Rect::new(r.x, r.y, scale_i(r.w, 0.4), r.h);
        let frame = self.at(parent, left, StyleRef::None);
        let ui = &mut self.window.ui;
        ui.set_focusable(frame, false);
        let column = ui.group(Some(frame), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(column, scale_i(r.h, 0.05), 0.0, false);
        let title_h = scale_i(r.h, 0.5);
        let row = ui.group(
            Some(column),
            Layout::abs(left.w, title_h),
            true,
            Anchor::CenterLeft,
        );
        ui.image(
            Some(row),
            Layout::abs(title_h, title_h),
            StyleRef::Named("SubmarineIcon"),
        );
        let rest = left.w - title_h;
        let title = ui.text(
            Some(row),
            Layout::abs(rest, title_h),
            &t.game("UpgradeUI.Title"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.recompute();
        let [a, _, b, _] = ui.text_padding(title);
        let w = ((ui.text_width(title) + a + b) as i32 + 1).min(scale_i(rest, 0.6));
        ui.set_abs_size(title, [w, title_h]);
        ui.set_auto_scale(title, true, true);
        let info = ui.text(
            Some(row),
            Layout::abs(rest - w, title_h),
            &t.game("UpgradeUI.AllSubmarinesInfo"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(info, Some("SmallFont"), true, None);
        ui.set_auto_scale(info, false, true);
        let size = [scale_i(left.w, 0.75), scale_i(r.h, 0.3)];
        let row = ui.group(
            Some(column),
            Layout::abs(size[0], size[1]),
            true,
            Anchor::TopLeft,
        );
        let mut buttons = Vec::new();
        for (tab, key) in TABS {
            let b = ui.button(
                Some(row),
                Layout::abs(size[0] / 3, size[1]),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_selected(b, tab == self.tab);
            self.built.controls.insert(b, Control::Tab(tab));
            buttons.push(b);
        }
        same_scale(ui, &buttons);
        let half = scale_i(r.w, 0.5);
        let right = Rect::new(r.x + r.w - half, r.y, half, r.h);
        let frame = self.at(parent, right, StyleRef::None);
        let ui = &mut self.window.ui;
        ui.set_focusable(frame, false);
        balance(ui, frame, 0.8, model.balance, model.funds, t);
        let line = ui.frame(
            Some(frame),
            Layout::rel(0.5, 0.1).anchor(Anchor::BottomRight),
            StyleRef::Named("HorizontalLine"),
        );
        ui.set_focusable(line, false);
    }

    /// Name, class, tier and description (§6.1 "Info box").
    fn corner(&mut self, parent: NodeId, model: &RefitModel) {
        let m = self.built.main;
        let (w, h) = (scale_i(m.w, 0.25), scale_i(m.h, 0.25));
        let down = scale_i(16, self.window.ui.scale().scale);
        let frame = self.at(
            parent,
            Rect::new(m.x + m.w - w, m.y + down, w, h),
            StyleRef::None,
        );
        let ui = &mut self.window.ui;
        ui.set_focusable(frame, false);
        let column = ui.group(Some(frame), Layout::rel(1.0, 1.0), false, Anchor::TopRight);
        let s = &model.sub;
        let small = scale_i(h, 0.13);
        let rows = [
            (&s.name, scale_i(h, 0.24), "LargeFont", ""),
            (&s.class, small, "Font", s.class_tip.as_str()),
            (&s.tier, small, "Font", s.tier_tip.as_str()),
        ];
        for (text, height, font, tip) in rows {
            let id = ui.text(
                Some(column),
                Layout::abs(w, height),
                text,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some(font), false, None);
            ui.set_auto_scale(id, true, true);
            if !tip.is_empty() {
                ui.set_tooltip(id, Some(tip.to_owned()));
            }
        }
        let id = ui.text(
            Some(column),
            Layout::abs(w, h - scale_i(h, 0.24) - 2 * small),
            &s.description,
            Alignment::TOP_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(id, None, true, None);
        ui.recompute();
        ui.cut_lines(id, "...");
        ui.set_tooltip(id, Some(s.description.clone()));
    }

    /// The submarine from the side (§6.1).
    fn plan(&mut self, parent: NodeId, model: &RefitModel) {
        let m = self.built.main;
        let size = [scale_i(m.w, 0.75), scale_i(m.h, 0.75)];
        let area = Rect::new(m.right() - size[0], m.bottom() - size[1], size[0], size[1]);
        let preview = self.at(parent, area, StyleRef::None);
        self.built.preview = Some(preview);
        let [w, h] = model.plan.size;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let scale = (area.w as f32 / w).min(area.h as f32 / h) * PLAN_SHARE;
        let (pw, ph) = ((w * scale) as i32, (h * scale) as i32);
        let plan = Rect::new(
            area.x + (area.w - pw) / 2,
            area.y + (area.h - ph) / 2,
            pw,
            ph,
        );
        self.built.plan = plan;
        let ui = &mut self.window.ui;
        let hull = ui.custom(
            Some(preview),
            Layout::abs(pw, ph).offset(plan.x - area.x, plan.y - area.y),
        );
        ui.set_focusable(hull, false);
        self.built.pictures.insert(hull, Picture::Hull);
        for (i, p) in model.plan.items.iter().enumerate() {
            let [x, y, w, h] = [
                p.rect[0] * pw as f32,
                p.rect[1] * ph as f32,
                p.rect[2] * pw as f32,
                p.rect[3] * ph as f32,
            ];
            let r = match &p.sprite {
                Some((_, side)) => {
                    let side = (side * pw as f32).max(4.0);
                    [x + (w - side) / 2.0, y + (h - side) / 2.0, side, side]
                }
                None => [x, y, w.max(4.0), h.max(4.0)],
            }
            .map(|v| v as i32);
            let ui = &mut self.window.ui;
            let button = ui.button(
                Some(hull),
                Layout::abs(r[2], r[3]).offset(r[0], r[1]),
                "",
                Alignment::CENTER,
                StyleRef::None,
            );
            ui.set_click_silent(button);
            let picture = ui.custom(Some(button), Layout::rel(1.0, 1.0));
            ui.set_focusable(picture, false);
            self.built.controls.insert(button, Control::Item(i));
            self.built.pictures.insert(picture, Picture::Item(i));
        }
    }

    // ---- the wheel ------------------------------------------------------------------------

    /// The place of the list on the left, and the frame that cuts it.
    fn column(&mut self, parent: NodeId) -> NodeId {
        let m = self.built.main;
        let h = scale_i(m.h, 0.6);
        let r = Rect::new(m.x, m.y, scale_i(m.w, 0.2), h);
        self.built.column = r;
        self.built.step = scale_i(h, 0.15) + GAP;
        let c = self.at(parent, r, StyleRef::None);
        self.window.ui.set_focusable(c, false);
        let step = self.built.step;
        // A new list stands where it was left; nothing glides in.
        if self.revision.is_none()
            && let Some(w) = self.wheel()
        {
            w.settle(step);
        }
        c
    }

    /// One entry of the wheel; the caller fills the returned group.
    fn wheel_entry(&mut self, column: NodeId, index: usize, enabled: bool) -> (NodeId, [i32; 2]) {
        let size = [self.built.column.w, self.built.step - GAP];
        let ui = &mut self.window.ui;
        let frame = ui.button(
            Some(column),
            Layout::abs(size[0], size[1]),
            "",
            Alignment::CENTER,
            StyleRef::Named("UpgradeUIFrame"),
        );
        ui.set_click_silent(frame);
        // Entries that roll out at the top fade over the tabs; the clicks there are the tabs'.
        ui.set_mouse_in_parent(frame, true);
        ui.set_selected(
            frame,
            index == self.wheels[usize::from(self.tab == Tab::Customize)].chosen,
        );
        self.built.controls.insert(frame, Control::Entry(index));
        let glow = ui.custom(Some(frame), Layout::rel(1.0, 1.0));
        ui.set_focusable(glow, false);
        self.built.pictures.insert(glow, Picture::Glow(index));
        let inner = [scale_i(size[0], 0.9), scale_i(size[1], 0.85)];
        let group = ui.group(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_focusable(group, false);
        self.built.entries.push(Fading {
            frame,
            texts: Vec::new(),
            images: Vec::new(),
            enabled,
            left: 0.0,
            glow: Color::TRANSPARENT,
        });
        (group, inner)
    }

    fn fades(&mut self, text: Option<(NodeId, Color)>, image: Option<(NodeId, Color)>) {
        if let Some(e) = self.built.entries.last_mut() {
            e.texts.extend(text);
            e.images.extend(image);
        }
    }

    /// Moves and fades the entries (S7).
    fn place_entries(&mut self) {
        let step = self.built.step;
        let Some(w) = self.wheel() else { return };
        w.advance(step);
        let w = *w;
        let c = self.built.column;
        let ui = &mut self.window.ui;
        let entry_color = ui
            .resources()
            .styles
            .style("UpgradeUIFrame")
            .map_or(Color::WHITE, |s| s.color);
        let red = paint::named(ui, "Red", Color::rgba(245, 105, 105, 255));
        for (i, e) in self.built.entries.iter_mut().enumerate() {
            let top = w.top(i, step);
            let left = strength(c.y + top, step - GAP, [c.y, c.h]);
            e.left = left;
            ui.set_offset(e.frame, [0, top]);
            ui.set_visible(e.frame, left > 0.0 && c.y + top > -step);
            e.glow = if e.enabled {
                ENTRY_COLOR
            } else {
                red.scale(0.5)
            };
            let normal = if e.enabled {
                entry_color
            } else {
                Color::rgba(125, 125, 125, 255)
            };
            let hover = normal.lerp(Color::BLACK.with_own_alpha(), 0.2);
            ui.set_state_colors(
                e.frame,
                [normal, hover, normal, normal, normal].map(|c| c.scale(left)),
            );
            for (id, color) in &e.texts {
                ui.set_text_color(*id, color.scale(left));
            }
            for (id, color) in &e.images {
                ui.set_color(*id, color.scale(left));
            }
        }
    }

    /// The categories (§3.1, §3.2).
    fn categories(&mut self, parent: NodeId, model: &RefitModel) {
        let column = self.column(parent);
        for (i, c) in model.categories.iter().enumerate() {
            let (group, size) = self.wheel_entry(column, i, c.enabled);
            let ui = &mut self.window.ui;
            let bright = if i == self.wheels[0].chosen {
                paint::named(ui, "TextColorBright", Color::WHITE)
            } else {
                paint::named(ui, "TextColorNormal", Color::WHITE)
            };
            let name = ui.text(
                Some(group),
                Layout::abs(size[0], scale_i(size[1], 0.7)),
                &c.name,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(name, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(name, true, true);
            ui.set_focusable(name, false);
            self.fades(Some((name, bright)), None);
            let ui = &mut self.window.ui;
            let h = scale_i(size[1], 0.25);
            let row = ui.group(Some(group), Layout::abs(size[0], h), true, Anchor::TopRight);
            ui.set_group(row, scale_i(size[0], 0.005).max(1), 0.0, false);
            ui.set_focusable(row, false);
            for m in c.modules.iter().filter(|m| m.max > 0) {
                let style = if m.is_full() {
                    "UpgradeIndicatorOn"
                } else if m.level > 0 {
                    "UpgradeIndicatorDim"
                } else {
                    "UpgradeIndicatorOff"
                };
                let ui = &mut self.window.ui;
                let sprite = ui
                    .resources()
                    .styles
                    .style("UpgradeIndicator")
                    .and_then(|s| s.child(style))
                    .and_then(|s| s.sprites_for(State::None).next().cloned());
                let icon = sprite.and_then(|s| paint::slot_icon_of(ui, &s));
                let id = ui.custom(Some(row), Layout::abs(h, h));
                ui.set_focusable(id, false);
                if let Some(icon) = icon {
                    self.built.pictures.insert(id, Picture::Indicator(icon, i));
                }
            }
        }
    }

    /// The exchangeable items (§4.1).
    fn slots(&mut self, parent: NodeId, model: &RefitModel, t: &dyn MenuTexts) {
        let column = self.column(parent);
        for (i, s) in model.slots.iter().enumerate() {
            let (group, size) = self.wheel_entry(column, i, true);
            let ui = &mut self.window.ui;
            ui.set_group(group, 0, 0.0, false);
            let side = scale_i(size[1], 0.65);
            let frame = self.built.entries.last().map(|e| e.frame);
            let tab = ui.image(
                frame,
                Layout::abs(side, side)
                    .anchor(Anchor::TopRight)
                    .offset(scale_i(size[0], 0.04), 0),
                StyleRef::Named("WeaponSwitchTab"),
            );
            ui.set_focusable(tab, false);
            let icon = ui.image(
                Some(tab),
                Layout::rel(0.7, 0.7).anchor(Anchor::Center),
                StyleRef::Named("WeaponSwitchIcon"),
            );
            ui.set_focusable(icon, false);
            let style = |ui: &Ui, n: &str| ui.resources().styles.style(n).map(|s| s.color);
            let colors = [
                style(ui, "WeaponSwitchTab").unwrap_or(Color::WHITE),
                style(ui, "WeaponSwitchIcon").unwrap_or(Color::BLACK),
            ];
            self.fades(None, Some((tab, colors[0])));
            self.fades(None, Some((icon, colors[1])));
            let ui = &mut self.window.ui;
            let room = size[0] - side - scale_i(size[0], 0.02);
            let label = ui.text(
                Some(group),
                Layout::abs(room, size[1] / 2),
                &s.label,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(label, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(label, false, true);
            shorten(ui, label, &s.label);
            ui.set_focusable(label, false);
            let normal = paint::named(ui, "TextColorNormal", Color::WHITE);
            let color = match s.state {
                SlotState::Pending => paint::named(ui, "Orange", Color::WHITE),
                SlotState::Empty => paint::named(ui, "TextColorDim", Color::WHITE),
                SlotState::Installed => paint::named(ui, "Green", Color::WHITE),
            };
            let text = if s.item.is_empty() {
                t.game("weaponslotempty")
            } else {
                s.item.clone()
            };
            let item = ui.text(
                Some(group),
                Layout::abs(room, size[1] / 2),
                &text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_auto_scale(item, false, true);
            shorten(ui, item, &text);
            ui.set_focusable(item, false);
            self.fades(Some((label, normal)), None);
            self.fades(Some((item, color)), None);
        }
    }

    // ---- the detail list ------------------------------------------------------------------

    /// The frame beside the wheel (§3.3 step 2).
    fn detail(&mut self, parent: NodeId) {
        let m = self.built.main;
        let (w, h) = self.window.ui.screen();
        let aspect = w as f32 / h.max(1) as f32;
        let wide = if aspect < 1.4 {
            1.0 - (1.4 - aspect)
        } else {
            1.0
        };
        let gap = scale_i(m.w, 0.01);
        let x = m.x + self.built.column.w + gap;
        let r = Rect::new(x, m.y, scale_i(m.w, 0.3 * wide), scale_i(m.h, 0.4));
        let frame = self.at(parent, r, StyleRef::Default);
        let ui = &mut self.window.ui;
        let padded = ui.frame(
            Some(frame),
            Layout::rel(0.93, 0.9).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        let list = ui.list_box(Some(padded), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_scroll_always(list, true);
        ui.set_list_selectable(list, false);
        ui.recompute();
        self.built.detail = Some(frame);
        self.built.list = Some(list);
    }

    fn module(&mut self, m: &Module, t: &dyn MenuTexts) {
        let ui = &self.window.ui;
        let green = paint::named(ui, "Green", Color::WHITE);
        let orange = paint::named(ui, "Orange", Color::WHITE);
        let gray = Color::rgba(128, 128, 128, 255);
        let share = if m.max > 0 {
            m.level as f32 / m.max as f32
        } else {
            0.0
        };
        let gain = m.increase * (m.level + 1).min(m.max) as f32;
        let increase = if gain == 0.0 {
            String::new()
        } else {
            format!("{} %", (gain * 10.0).round() / 10.0)
        };
        let price = if m.is_full() {
            t.game("Upgrade.MaxedUpgrade")
        } else {
            currency(t, m.price)
        };
        self.entry(
            0.4,
            &Entry {
                icon: m
                    .icon
                    .clone()
                    .map(|(i, c)| (i, if m.applies { c } else { gray })),
                title: &m.name,
                body: &m.description,
                price,
                button: Some((
                    "UpgradeBuyButton",
                    m.applies && m.can_buy,
                    Control::Buy(m.id),
                )),
                progress: Some((
                    t.game("upgrades.progressformat")
                        .replace("[level]", &m.level.to_string())
                        .replace("[maxlevel]", &m.max.to_string()),
                    share,
                    if m.is_full() { green } else { orange },
                )),
                increase: Some((increase, if m.is_full() { gray } else { green })),
                materials: if m.is_full() { &[] } else { &m.materials },
                dim: !m.applies,
            },
        );
    }

    /// What is in a slot and what it can become (§4.3).
    fn slot(&mut self, s: &Slot, model: &RefitModel, t: &dyn MenuTexts) {
        let pending = s.state == SlotState::Pending;
        let title = if pending {
            t.game("upgrades.pendingitem")
                .replace("[itemname]", &s.name)
        } else {
            t.game("upgrades.installeditem")
                .replace("[itemname]", &s.title)
        };
        let button = s.can_uninstall.then_some((
            "WeaponUninstallButton",
            !model.refused,
            Control::Uninstall(s.id),
        ));
        self.entry(
            0.35,
            &Entry {
                icon: s.icon.clone().map(|i| (i, Color::WHITE)),
                title: &title,
                body: &s.description,
                button,
                ..Entry::default()
            },
        );
        if let Some(list) = self.built.list {
            let ui = &mut self.window.ui;
            let content = ui.list_content(list);
            let c = ui.rect(content);
            let h = scale_i(ui.rect(list).h, 0.1);
            let gap = ui.frame(Some(content), Layout::abs(c.w, h), StyleRef::None);
            ui.set_fixed_size(gap, true);
            ui.set_focusable(gap, false);
            ui.frame(
                Some(gap),
                Layout::rel(0.8, 0.5).anchor(Anchor::Center),
                StyleRef::Named("HorizontalLine"),
            );
        }
        for c in &s.choices {
            let style = if c.bought {
                "WeaponInstallButton"
            } else {
                "StoreAddToCrateButton"
            };
            let row = self.entry(
                0.35,
                &Entry {
                    icon: c.icon.clone().map(|i| (i, Color::WHITE)),
                    title: &c.name,
                    body: &c.description,
                    price: if c.price == 0 {
                        String::new()
                    } else {
                        currency(t, c.price)
                    },
                    button: Some((
                        style,
                        model.balance >= c.price && !model.refused,
                        Control::Swap(s.id, c.item),
                    )),
                    ..Entry::default()
                },
            );
            self.built.choices.extend(row.map(|r| (r, c.item)));
        }
    }

    /// An entry of the detail list (§3.5). Returns its frame.
    fn entry(&mut self, share: f32, e: &Entry<'_>) -> Option<NodeId> {
        let list = self.built.list?;
        let ui = &mut self.window.ui;
        let content = ui.list_content(list);
        let size = [ui.rect(content).w, scale_i(ui.rect(list).h, share)];
        let frame = ui.frame(
            Some(content),
            Layout::abs(size[0], size[1]),
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(frame, true);
        ui.set_enabled(frame, !e.dim);
        let inner = [scale_i(size[0], 0.98), scale_i(size[1], 0.95)];
        let column = ui.group(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let top_h = if e.button.is_some() {
            scale_i(inner[1], 0.65)
        } else {
            inner[1]
        };
        let top = ui.group(
            Some(column),
            Layout::abs(inner[0], top_h),
            true,
            Anchor::CenterLeft,
        );
        let side = top_h.min(scale_i(inner[0], 0.3));
        let cell = ui.frame(Some(top), Layout::abs(side, top_h), StyleRef::None);
        ui.set_focusable(cell, false);
        if let Some((icon, color)) = &e.icon {
            let id = ui.custom(Some(cell), Layout::rel(0.9, 0.9).anchor(Anchor::Center));
            ui.set_focusable(id, false);
            self.built
                .pictures
                .insert(id, Picture::Icon(icon.clone(), *color));
        }
        let ui = &mut self.window.ui;
        let normal = paint::named(ui, "TextColorNormal", Color::WHITE);
        let normal = if e.dim { normal.scale(0.5) } else { normal };
        let w = inner[0] - side;
        let texts = ui.group(Some(top), Layout::abs(w, top_h), false, Anchor::TopLeft);
        let title_h = scale_i(top_h, 0.3);
        let bar_h = if e.progress.is_some() {
            scale_i(top_h, 0.2)
        } else {
            0
        };
        let title = ui.text(
            Some(texts),
            Layout::abs(w, title_h),
            e.title,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), false, None);
        ui.set_text_padding(title, [0.0; 4]);
        ui.set_auto_scale(title, true, true);
        ui.set_text_color(title, normal);
        let body = ui.text(
            Some(texts),
            Layout::abs(w, top_h - title_h - bar_h),
            e.body,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(body, Some("SmallFont"), true, None);
        ui.set_text_padding(body, [0.0; 4]);
        ui.set_text_color(body, normal);
        ui.recompute();
        if ui.cut_lines(body, "...") {
            ui.set_tooltip(body, Some(e.body.to_owned()));
        }
        if let Some((text, value, color)) = &e.progress {
            let row = ui.group(Some(texts), Layout::abs(w, bar_h), true, Anchor::CenterLeft);
            let id = ui.text(
                Some(row),
                Layout::abs(scale_i(w, 0.15), bar_h),
                text,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), false, None);
            ui.set_text_padding(id, [0.0; 4]);
            ui.set_auto_scale(id, true, true);
            let bar = ui.progress_bar(
                Some(row),
                Layout::abs(scale_i(w, 0.84), scale_i(bar_h, 0.75)),
                StyleRef::Default,
            );
            ui.recompute();
            // Nothing yet: no sliver either.
            let color = if *value > 0.0 {
                *color
            } else {
                Color::TRANSPARENT
            };
            ui.set_progress(bar, *value, Some(color));
        }
        let Some((style, enabled, control)) = e.button else {
            return Some(frame);
        };
        let row_h = inner[1] - top_h;
        let row = ui.group(
            Some(column),
            Layout::abs(inner[0], row_h),
            true,
            Anchor::CenterLeft,
        );
        let first = match &e.increase {
            Some((text, color)) => {
                let id = ui.text(
                    Some(row),
                    Layout::abs(side, row_h),
                    text,
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some("SubHeadingFont"), false, None);
                ui.set_text_padding(id, [0.0; 4]);
                ui.set_auto_scale(id, true, true);
                ui.set_text_color(id, *color);
                side
            }
            None => 0,
        };
        let room = scale_i(inner[0], 0.55) - first;
        let holder = ui.group(
            Some(row),
            Layout::abs(room, row_h),
            true,
            Anchor::CenterLeft,
        );
        for m in e.materials {
            self.material(holder, [room / 4, row_h], m);
        }
        let ui = &mut self.window.ui;
        let price = ui.text(
            Some(row),
            Layout::abs(scale_i(inner[0], 0.28), row_h),
            &e.price,
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_auto_scale(price, true, true);
        ui.set_text_color(price, normal);
        let buy = ui.button(
            Some(row),
            Layout::abs(scale_i(inner[0], 0.16), row_h),
            "",
            Alignment::CENTER,
            StyleRef::Named(style),
        );
        ui.set_enabled(buy, enabled);
        self.built.controls.insert(buy, control);
        Some(frame)
    }

    /// A material with its amount (§3.9).
    fn material(&mut self, parent: NodeId, size: [i32; 2], m: &Material) {
        let ui = &mut self.window.ui;
        let side = size[0].min(size[1]);
        let icon = ui.custom(Some(parent), Layout::abs(size[0].max(side), side));
        if let Some((name, _)) = m.kinds.first() {
            ui.set_tooltip(icon, Some(name.clone()));
        }
        self.built
            .pictures
            .insert(icon, Picture::Material(m.kinds.clone(), m.enough));
        let count = ui.text(
            Some(icon),
            Layout::rel(0.6, 0.55).anchor(Anchor::BottomRight),
            &m.amount.to_string(),
            Alignment::BOTTOM_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_padding(count, [0.0; 4]);
        ui.set_auto_scale(count, true, true);
        ui.set_focusable(count, false);
        let color = if m.enough {
            paint::named(ui, "TextColorBright", Color::WHITE)
        } else {
            paint::named(ui, "Red", Color::WHITE)
        };
        ui.set_text_color(count, color);
    }

    /// The schematics of the open slot (§4.5).
    fn schematic(&mut self, parent: NodeId) {
        let m = self.built.main;
        let r = Rect::new(
            m.x + scale_i(m.w, 0.52),
            m.y,
            scale_i(m.w, 0.22),
            scale_i(m.h, 0.24),
        );
        let o = self.window.ui.rect(parent);
        let id = self.window.ui.custom(
            Some(parent),
            Layout::abs(r.w, r.h).offset(r.x - o.x, r.y - o.y),
        );
        self.window.ui.set_focusable(id, false);
        self.built.pictures.insert(id, Picture::Schematic);
    }

    /// The repairs (§5).
    fn repairs(&mut self, parent: NodeId, model: &RefitModel, t: &dyn MenuTexts) {
        let m = self.built.main;
        let s = self.window.ui.scale().scale;
        let w = scale_i(m.w, 0.24).max(256);
        let h = scale_i(1, REPAIR_HEIGHT * s);
        for (k, r) in model.repairs.iter().enumerate() {
            let place = Rect::new(m.x, m.y + k as i32 * (h + GAP), w, h);
            let frame = self.at(parent, place, StyleRef::Named("UpgradeUIFrame"));
            let affordable = model.balance >= r.price;
            let enabled = r.needed && affordable && !model.refused;
            let ui = &mut self.window.ui;
            if r.what == Repair::Shuttles || model.refused {
                ui.set_enabled(frame, enabled);
            }
            let inner = [scale_i(w, 0.9), scale_i(h, 0.85)];
            let row = ui.group(
                Some(frame),
                Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
                true,
                Anchor::CenterLeft,
            );
            let (style, key) = match r.what {
                Repair::Hull => ("RepairHullButton", "repairallwalls"),
                Repair::Items => ("RepairItemsButton", "repairallitems"),
                Repair::Shuttles => ("ReplaceShuttlesButton", "replacelostshuttles"),
            };
            let icon = ui.image(
                Some(row),
                Layout::abs(inner[1], inner[1]),
                StyleRef::Named(style),
            );
            ui.set_focusable(icon, false);
            let button_w = scale_i(inner[0], 0.2);
            let text_w = inner[0] - inner[1] - button_w;
            let texts = ui.group(
                Some(row),
                Layout::abs(text_w, inner[1]),
                false,
                Anchor::TopLeft,
            );
            for (text, font) in [
                (t.game(key), "SubHeadingFont"),
                (currency(t, r.price), "Font"),
            ] {
                let id = ui.text(
                    Some(texts),
                    Layout::abs(text_w, inner[1] / 2),
                    &text,
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some(font), false, None);
                ui.set_auto_scale(id, true, true);
                ui.set_focusable(id, false);
            }
            let cell = ui.frame(Some(row), Layout::abs(button_w, inner[1]), StyleRef::None);
            let buy = ui.button(
                Some(cell),
                Layout::rel(0.9, 0.6).anchor(Anchor::Center),
                "",
                Alignment::CENTER,
                StyleRef::Named("RepairBuyButton"),
            );
            ui.set_enabled(buy, enabled);
            self.built.controls.insert(buy, Control::Repair(r.what));
            self.built.repairs.push((frame, r.what));
        }
    }

    // ---- drawing --------------------------------------------------------------------------

    /// Draws the window with its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList, model: &RefitModel) {
        let (bright, walls) = self.highlighted(model);
        let hovered = self.hovered;
        let chosen = self.chosen();
        let time = self.time;
        let plan = &model.plan;
        let slot = (self.tab == Tab::Customize)
            .then(|| model.slots.get(self.chosen()))
            .flatten();
        let ui = &self.window.ui;
        let target = slot.and_then(|s| {
            let row = self.built.choices.iter().find(|(f, _)| ui.mouse_is_on(*f));
            match row {
                Some((_, item)) => s
                    .choices
                    .iter()
                    .find(|c| c.item == *item)
                    .and_then(|c| c.schematic.clone()),
                None => s.pending_schematic.clone(),
            }
        });
        let pictures = &self.built.pictures;
        let entries = &self.built.entries;
        self.window.draw(list, &mut |ui, id, list| {
            let r = ui.rect(id);
            let at = r.to_f32();
            match pictures.get(&id) {
                Some(Picture::Icon(i, c)) => icon_fit(list, i, at, *c, 1.0),
                Some(Picture::Glow(i)) => {
                    if let Some(e) = entries.get(*i).filter(|_| *i == chosen)
                        && let Some(s) = ui.resources().styles.sprite("UIGlow").cloned()
                    {
                        paint::ui_sprite(ui, list, &s, r, e.glow.scale(e.left));
                    }
                }
                Some(Picture::Indicator(icon, i)) => {
                    let left = entries.get(*i).map_or(1.0, |e| e.left);
                    icon_fit(list, icon, at, Color::WHITE.scale(left), 1.0);
                }
                Some(Picture::Material(kinds, enough)) => {
                    let k = (time / KIND_SECONDS) as usize % kinds.len().max(1);
                    if let Some((_, Some((i, c)))) = kinds.get(k) {
                        let c = if *enough { *c } else { c.scale(0.9) };
                        icon_fit(list, i, at, c, 1.0);
                    }
                }
                Some(Picture::Item(i)) => {
                    if let Some(p) = plan.items.get(*i) {
                        let on = bright.contains(i) || hovered == Some(Hovered::Item(*i));
                        draw_item(ui, list, p, r, on);
                    }
                }
                Some(Picture::Hull) => {
                    draw_hull(ui, list, plan, r, walls || hovered == Some(Hovered::Wall));
                }
                Some(Picture::Schematic) => {
                    if let Some(s) = slot {
                        draw_schematics(ui, list, r, [s.schematic.as_ref(), target.as_ref()]);
                    }
                }
                None => {}
            }
        });
    }

    /// Texts that do not fit (`AGENTS.md` §5); the layout tests expect
    /// none.
    pub fn layout_problems(&self) -> Vec<String> {
        self.window.ui.text_problems()
    }

    fn control(&self, wanted: Control) -> Option<Rect> {
        let (id, _) = self.built.controls.iter().find(|(_, c)| **c == wanted)?;
        Some(self.window.ui.rect(*id))
    }

    /// The button of a part (tests).
    pub fn tab_button(&self, tab: Tab) -> Option<Rect> {
        self.control(Control::Tab(tab))
    }

    /// Where the list on the left is (tests).
    pub fn wheel_area(&self) -> Rect {
        self.built.column
    }

    /// An entry of the wheel (tests).
    pub fn entry_of(&self, index: usize) -> Option<Rect> {
        self.control(Control::Entry(index))
    }

    /// The button that orders something (tests).
    pub fn button_of(&self, action: &RefitAction) -> Option<Rect> {
        self.control(match action {
            RefitAction::Buy(i) => Control::Buy(*i),
            RefitAction::Swap(s, i) => Control::Swap(*s, *i),
            RefitAction::Uninstall(s) => Control::Uninstall(*s),
            RefitAction::Repair(r) => Control::Repair(*r),
            RefitAction::Closed => return None,
        })
    }

    /// An item of the plan (tests).
    pub fn plan_item(&self, index: usize) -> Option<Rect> {
        self.control(Control::Item(index))
    }

    /// The first answer of the open question (tests).
    pub fn first_answer(&self) -> Option<Rect> {
        let (b, _) = self.question.as_ref()?;
        b.buttons().first().map(|b| self.window.ui.rect(*b))
    }
}

fn purchase(t: &dyn MenuTexts) -> String {
    t.game("Upgrades.PurchasePromptTitle")
}

/// What an entry of the detail list shows.
#[derive(Default)]
struct Entry<'a> {
    icon: Option<(Icon, Color)>,
    title: &'a str,
    body: &'a str,
    price: String,
    button: Option<(&'static str, bool, Control)>,
    progress: Option<(String, f32, Color)>,
    increase: Option<(String, Color)>,
    materials: &'a [Material],
    dim: bool,
}

/// Cuts a one-line text to its block.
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

/// The tooltip of something on the plan (§6.4).
fn tooltip(ui: &mut Ui, tab: NodeId, name: &str, lines: &[String], t: &dyn MenuTexts) -> NodeId {
    let s = ui.scale().scale;
    // Colour tags take no room.
    let plain = crate::text::parse_rich(name).0;
    let mut wide = [0.0f32; 2];
    for l in plain.lines() {
        let [w, h] = paint::measure(ui, "SubHeadingFont", l);
        wide = [wide[0].max(w), h];
    }
    let lines_of_name = plain.lines().count().max(1) as f32;
    let small = paint::measure(ui, "Font", "Ag")[1];
    let rows = lines.len().clamp(1, TIP_ROWS) as f32 + 2.0;
    let most = ui.screen().0 as i32 / 3;
    let w = (wide[0] as i32 + scale_i(30, s)).clamp(TIP_MIN[0], most.max(TIP_MIN[0]));
    let head = wide[1] * 1.1;
    let h = ((head * lines_of_name + rows * small * 1.15) / 0.9) as i32 + 4;
    let frame = ui.frame(
        Some(tab),
        Layout::abs(w, h.max(TIP_MIN[1])),
        StyleRef::Named("GUIToolTip"),
    );
    ui.set_focusable(frame, false);
    let inner = [scale_i(w, 0.95), scale_i(h.max(TIP_MIN[1]), 0.95)];
    let column = ui.group(
        Some(frame),
        Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
        false,
        Anchor::TopLeft,
    );
    ui.set_focusable(column, false);
    let line = |ui: &mut Ui, text: &str, font: &'static str, h: i32| {
        let id = ui.text(
            Some(column),
            Layout::abs(inner[0], h),
            text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some(font), false, None);
        ui.set_auto_scale(id, true, true);
        ui.set_focusable(id, false);
    };
    let row = (small * 1.15) as i32;
    for l in name.lines() {
        line(ui, l, "SubHeadingFont", head as i32);
    }
    line(
        ui,
        &t.game("UpgradeUITooltip.UpgradeListHeader"),
        "Font",
        row,
    );
    if lines.is_empty() {
        line(
            ui,
            &t.game("UpgradeUITooltip.NoUpgradesElement"),
            "Font",
            row,
        );
    }
    for l in lines.iter().take(TIP_ROWS) {
        line(ui, l, "Font", row);
    }
    if lines.len() > TIP_ROWS {
        let more = t
            .game("upgradeuitooltip.moreindicator")
            .replace("[amount]", &(lines.len() - TIP_ROWS).to_string());
        line(ui, &more, "Font", row);
    }
    ui.recompute();
    frame
}

fn half_white() -> Color {
    Color::WHITE.scale(0.5)
}

fn draw_item(ui: &mut Ui, list: &mut UiDrawList, p: &PlanItem, r: Rect, on: bool) {
    let orange = paint::named(ui, "Orange", Color::rgba(255, 140, 0, 255));
    let color = if on { orange } else { half_white() };
    let at = r.to_f32();
    match &p.sprite {
        Some((icon, _)) => {
            let [_, _, w, h] = icon.source;
            let s = (at[2] / w.max(1.0)).min(at[3] / h.max(1.0));
            let size = [w * s, h * s];
            let dst = [
                at[0] + (at[2] - size[0]) / 2.0,
                at[1] + (at[3] - size[1]) / 2.0,
                size[0],
                size[1],
            ];
            if p.flipped {
                // Upside down: half a turn and mirrored.
                let [sx, sy, sw, sh] = icon.source;
                paint::texture_quad(list, &icon.texture, [sx, sy + sh, sw, -sh], dst, color);
            } else {
                icon_quad(list, icon, dst, color);
            }
        }
        None => {
            if let Some(s) = paint::style_sprite(ui, "ScanLines", State::None) {
                paint::ui_sprite(ui, list, &s, r, color);
            }
            paint::outline(list, at, color, 2.0);
        }
    }
    if p.swappable
        && let Some(s) = paint::style_sprite(ui, "WeaponSwitchIcon.DropShadow", State::None)
        && let Some(icon) = paint::slot_icon_of(ui, &s)
    {
        let (w, h) = (at[2] * 0.8, at[3] * 0.8);
        icon_fit(
            list,
            &icon,
            [
                at[0] - at[2] * 0.2,
                at[1] - at[3] * 0.2,
                w.min(40.0),
                h.min(40.0),
            ],
            color,
            1.0,
        );
    }
}

fn draw_hull(ui: &mut Ui, list: &mut UiDrawList, plan: &Plan, r: Rect, on: bool) {
    let at = r.to_f32();
    let place = |v: &[f32; 4]| {
        [
            at[0] + v[0] * at[2],
            at[1] + v[1] * at[3],
            v[2] * at[2],
            v[3] * at[3],
        ]
    };
    let cyan = Color::rgba(0, 139, 139, 255);
    let room = cyan.scale(0.8);
    let sprites = ["MiniMapRoom", "ScanLines", "ScanLinesSeamless"]
        .map(|n| paint::style_sprite(ui, n, State::None));
    let whole = |v: [f32; 4]| {
        let [x, y, w, h] = v;
        Rect::new(x as i32, y as i32, w as i32, h as i32)
    };
    for v in &plan.rooms {
        for s in sprites[..2].iter().flatten() {
            paint::ui_sprite(ui, list, s, whole(place(v)), room);
        }
    }
    for g in &plan.groups {
        let rects: Vec<[f32; 4]> = g.iter().map(place).collect();
        for v in &rects {
            if let Some(s) = &sprites[2] {
                paint::ui_sprite(ui, list, s, whole(*v), room);
            }
        }
        for (a, b) in crate::hud::machines::monitor::outline_edges(&rects) {
            paint::line(list, a, b, 2.0, room);
        }
    }
    let edge = if on {
        paint::named(ui, "Orange", Color::rgba(255, 140, 0, 255)).scale(0.6)
    } else {
        cyan.scale(0.3)
    };
    for (a, b) in &plan.edges {
        let p = |v: &[f32; 2]| [at[0] + v[0] * at[2], at[1] + v[1] * at[3]];
        paint::line(list, p(a), p(b), EDGE_WIDTH, edge);
    }
}

fn draw_schematics(ui: &mut Ui, list: &mut UiDrawList, r: Rect, [from, to]: [Option<&Icon>; 2]) {
    let at = r.to_f32();
    let mut draw = |icon: &Icon, right: bool, color: Color| {
        let [_, _, w, h] = icon.source;
        let s = (at[2] / 2.0 / w.max(1.0)).min(at[3] / h.max(1.0));
        let x = if right { at[0] + at[2] - w * s } else { at[0] };
        let y = at[1] + (at[3] - h * s) / 2.0;
        icon_quad(list, icon, [x, y, w * s, h * s], color);
    };
    let Some(from) = from else { return };
    draw(from, false, paint::named(ui, "Green", Color::WHITE));
    if let Some(to) = to {
        draw(to, true, paint::named(ui, "Orange", Color::WHITE));
    }
    if let Some(s) = paint::style_sprite(ui, "GUIButtonToggleRight", State::None)
        && let Some(icon) = paint::slot_icon_of(ui, &s)
    {
        let k = ui.scale().scale;
        let (w, h) = (icon.source[2] * k, icon.source[3] * k);
        let dst = [at[0] + (at[2] - w) / 2.0, at[1] + (at[3] - h) / 2.0, w, h];
        icon_quad(list, &icon, dst, Color::WHITE);
    }
}
