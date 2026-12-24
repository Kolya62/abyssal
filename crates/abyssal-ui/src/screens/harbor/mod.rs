// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The management window of the player's outposts (Home & Harbor): numbers
//! and tabs at the top, the open tab, and the button that ends the building
//! work at the bottom.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md`.

mod dwellers;
mod market;
mod model;
mod overview;
mod parts;
mod research;
mod stores;
#[cfg(test)]
mod tests;
mod yard;

pub use model::*;

use std::sync::Arc;

use abyssal_core::collections::HashMap;

use crate::UiDrawList;
use crate::color::Color;
use crate::hud::character::paint::{slot_icon_of, style_sprite};
use crate::input::{InputEvent, MouseButton};
use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::{CrewArt, HeadPainter};
use crate::screens::service_window::{ServiceWindow, currency};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, TooltipPlacement, Ui, UiEvent, UiResources, UiSound};
use parts::{Hand, Pictures, area, at, button, px, rect, text};

/// The longest name an outpost can get.
pub const LONGEST_NAME: usize = 32;

/// What a click does.
#[derive(Debug, Clone, PartialEq)]
enum Control {
    Tab(Tab),
    Rename,
    Reload,
    /// A technology is looked at.
    Card(String),
    /// It is to be researched.
    Research(String),
    /// A resource of the summary.
    Resource(String),
    /// A section of it.
    Section(stores::Section),
    /// The goods of a resource.
    Shelf(String),
    /// A recipe of a workstation.
    Recipe(i32, u32),
    /// Only modules whose technology is known.
    KnownOnly,
    /// A category of modules.
    Kind(String),
    /// A module for sale.
    Sale(String),
    /// An order is given up, or a module taken down.
    TakeBack(Block),
    /// The choice of another device, and which one is looked at.
    Device(Option<(u16, usize)>),
    /// The device becomes this one.
    Exchange(u16, usize),
    /// A catalog is taken into the hands.
    Catalog(usize),
    /// A workstation is chosen for somebody, or no longer.
    Posting(Option<u16>),
    /// Somebody gets a workstation, or none.
    Assign(u16, Option<i32>),
    /// Somebody (with this name) joins the crew.
    ToCrew(u16, String),
    /// Somebody (with this name) leaves the crew.
    ToOutpost(usize, String),
    /// Nothing is; asks first when something would be lost.
    StopResearch(bool),
}

/// The style of the button that opens the window.
const DOOR: &str = "OutpostManagementButton";

type Controls = HashMap<NodeId, Control>;

/// The parts of the window that is shown.
#[derive(Debug, Default)]
struct Built {
    controls: Controls,
    pictures: Pictures,
    /// The list of the player's outposts.
    outposts: Option<NodeId>,
    /// The texts of the work shifts.
    shifts: Option<[NodeId; 2]>,
    /// The scrolled list of the tab.
    tree: Option<NodeId>,
    /// Other scrolled lists, in the order they are built.
    scrolls: Vec<NodeId>,
    /// The chosen technology or module.
    detail: Option<NodeId>,
    /// The plan.
    canvas: Option<NodeId>,
    /// The filter of the modules.
    filter: Option<NodeId>,
    /// The place under the tabs.
    body: Option<NodeId>,
    /// The rows of people, and where previews stand beside them.
    people: Vec<(NodeId, dwellers::Who)>,
    sides: [i32; 2],
    /// The rows of workstations, by their numbers, and the little plan.
    posts: Vec<(NodeId, i32)>,
    map: Option<NodeId>,
}

/// The question for a new name.
struct Naming {
    window: MessageBox,
    text: NodeId,
}

/// The window.
pub struct HarborScreen {
    window: ServiceWindow,
    tab: Tab,
    built: Built,
    revision: Option<u64>,
    naming: Option<Naming>,
    /// A question and what a yes to it does.
    asked: Option<(MessageBox, Option<HarborAction>)>,
    /// Draws faces.
    heads: HeadPainter,
    /// Who gets a workstation.
    posting: Option<u16>,
    /// Whose preview is shown.
    preview: Option<(dwellers::Who, NodeId)>,
    /// The workstation under the mouse, and for how long.
    pointed: Option<(i32, f32)>,
    /// The technology that is looked at.
    card: Option<String>,
    /// Told beside the mouse.
    told: Option<String>,
    /// What is folded out among the resources.
    folds: stores::Folds,
    /// How the plan is looked at.
    table: yard::Table,
    /// The list of modules.
    shop: market::Shop,
    /// The mouse over the plan.
    mouse: yard::Mouse,
    /// Where the button that opens the window is.
    door: Option<Rect>,
}

impl std::fmt::Debug for HarborScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarborScreen")
            .field("window", &self.window)
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

impl HarborScreen {
    /// A closed window.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        art: Option<Arc<CrewArt>>,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            window: ServiceWindow::new(res, screen)?,
            tab: Tab::default(),
            built: Built::default(),
            revision: None,
            naming: None,
            asked: None,
            heads: HeadPainter::new(art, 6),
            posting: None,
            preview: None,
            pointed: None,
            card: None,
            told: None,
            folds: stores::Folds::default(),
            table: yard::Table::default(),
            shop: market::Shop::default(),
            mouse: yard::Mouse::default(),
            door: None,
        })
    }

    /// The window is shown.
    pub fn is_open(&self) -> bool {
        self.window.is_open()
    }

    /// The open tab.
    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Shows the window with a tab.
    pub fn open(&mut self, tab: Tab) {
        self.window.open();
        self.tab = tab;
        self.revision = None;
    }

    /// Hides the window.
    pub fn close(&mut self) {
        self.window.close();
        self.built = Built::default();
        self.naming = None;
        self.asked = None;
        self.posting = None;
        self.preview = None;
    }

    /// Takes an event of the game window.
    pub fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            } => {
                let [down, held, up] = &mut self.mouse.primary;
                *down |= *pressed;
                *up |= !*pressed && *held;
                *held = *pressed;
            }
            InputEvent::Button {
                button: MouseButton::Middle,
                pressed,
            } => self.mouse.middle = *pressed,
            _ => {}
        }
        self.window.event(ev);
    }

    /// Puts the button that opens the window right of `last`, `gap` away;
    /// `offered`: there is something to manage. Returns its place.
    pub fn place_door(&mut self, last: Rect, gap: i32, offered: bool) -> Option<Rect> {
        self.door = (offered && last.w > 0).then(|| {
            let ui = &mut self.window.ui;
            // Matches original behaviour: 40 units high, as wide as its
            // picture asks for.
            let h = px(ui, 40.0).max(1);
            let sprite = style_sprite(ui, DOOR, State::None).and_then(|s| slot_icon_of(ui, &s));
            let shape = sprite.map_or(1.0, |i| i.source[2] / i.source[3].max(1.0));
            let w = (h as f32 * shape) as i32;
            rect(last.right() + gap, last.y + (last.h - h) / 2, w, h)
        });
        self.door
    }

    /// The pointer is on that button.
    pub fn at_door(&self) -> bool {
        let p = self.window.ui.mouse_pos();
        !self.is_open() && self.door.is_some_and(|d| d.contains(p))
    }

    /// Draws that button; `notice`: something there waits for the player.
    pub fn draw_door(&mut self, list: &mut UiDrawList, title: &str, notice: Option<&str>) {
        let Some(place) = self.door.filter(|_| !self.is_open()) else {
            return;
        };
        let over = self.at_door();
        let ui = &mut self.window.ui;
        let state = if over { State::Hover } else { State::None };
        let orange = ui.resources().styles.color("Orange");
        let color = orange.filter(|_| !over);
        crate::hud::crew::draw_style(ui, list, DOOR, state, place, color);
        if notice.is_some() {
            let dot = crate::hud::tab_menu::rules::dot_rect(place);
            let style = "TalentPointNotification";
            crate::hud::crew::draw_style(ui, list, style, State::None, dot, None);
        }
        if over {
            let text = notice.map_or_else(|| title.to_owned(), |n| format!("{title}\n\n{n}"));
            ui.draw_tooltip_at(list, place, &text, TooltipPlacement::BelowCenter);
        }
    }

    /// One frame: what the player asked for and the sounds to play.
    pub fn update(
        &mut self,
        dt: f32,
        m: &HarborModel,
        planner: &dyn Planner,
        t: &dyn MenuTexts,
    ) -> (Vec<HarborAction>, Vec<UiSound>) {
        let mut out = Vec::new();
        if !self.is_open() {
            return (out, Vec::new());
        }
        if m.locks[self.tab as usize].is_some() {
            let open = Tab::ALL
                .into_iter()
                .find(|t| m.locks[*t as usize].is_none());
            self.tab = open.unwrap_or_default();
            self.revision = None;
        }
        let [_, held, released] = self.mouse.primary;
        // A click would be lost if its button were made anew in between.
        let asks = self.asked.is_some() || self.naming.is_some();
        let new = self.revision != Some(m.revision) && !held && !released && !asks;
        if self.window.take_resized() || self.revision.is_none() || new {
            self.build(m, t);
        }
        // What was pressed or released counts for one frame.
        let mouse = self.mouse;
        self.mouse.primary = [false, held, false];
        self.show_shifts(m, t);
        let input = self.window.update(dt);
        if let Some(n) = &self.naming {
            let ui = &mut self.window.ui;
            let clicked = n.window.clicked(&input.events);
            let done = clicked == Some(0) || input.events.contains(&UiEvent::Submitted(n.text));
            let name = ui.text_box_text(n.text).trim().to_owned();
            if done && name.is_empty() {
                ui.flash(n.text, None);
            } else if done || clicked == Some(1) || input.escape {
                if done {
                    out.push(HarborAction::Rename(name));
                }
                if let Some(n) = self.naming.take() {
                    n.window.close(ui);
                }
            }
            return (out, self.window.sounds());
        }
        if let Some((b, _)) = &self.asked {
            let clicked = b.clicked(&input.events);
            if (clicked.is_some() || input.escape)
                && let Some((b, action)) = self.asked.take()
            {
                b.close(&mut self.window.ui);
                if clicked == Some(0) {
                    out.extend(action);
                }
            }
            return (out, self.window.sounds());
        }
        let mouse = yard::Mouse {
            at: self.window.ui.mouse_pos(),
            free: self
                .built
                .canvas
                .is_some_and(|c| self.window.ui.mouse_is_on(c)),
            secondary: input.secondary,
            wheel: input.wheel,
            ..mouse
        };
        let (in_plan, tooltip) = self.plan(dt, m, mouse, planner);
        out.extend(in_plan);
        self.told = tooltip;
        self.people(dt, m, t);
        if self.posting.is_some() && (input.escape || input.secondary) {
            self.posting = None;
            self.revision = None;
            return (out, self.window.sounds());
        }
        let back = input.secondary && self.built.canvas.is_none();
        if self.shop.device.is_some() && (input.escape || input.secondary) {
            self.shop.device = None;
            self.revision = None;
            return (out, self.window.sounds());
        }
        if input.escape || back {
            self.close();
            out.push(HarborAction::Closed);
            return (out, Vec::new());
        }
        for ev in &input.events {
            match ev {
                UiEvent::Clicked(id) => match self.built.controls.get(id).cloned() {
                    Some(Control::Tab(tab)) => {
                        self.tab = tab;
                        self.revision = None;
                    }
                    Some(Control::Rename) => self.ask_name(m, t),
                    Some(Control::Card(id)) => {
                        self.card = Some(id);
                        self.revision = None;
                    }
                    Some(Control::Research(id)) => {
                        let busy =
                            { m.tree.cards.iter() }.any(|c| c.active && c.points.0 < c.points.1);
                        let action = HarborAction::Research(id);
                        if busy {
                            self.ask("technology.activeresearchwarning", action, t);
                        } else {
                            out.push(action);
                        }
                    }
                    Some(Control::StopResearch(ask)) => {
                        let action = HarborAction::StopResearch;
                        if ask {
                            self.ask("technology.cancelresearchwarning", action, t);
                        } else {
                            out.push(action);
                        }
                    }
                    Some(Control::Reload) => out.push(HarborAction::Reload),
                    Some(Control::Resource(id)) => {
                        let same = self.folds.resource.as_ref() == Some(&id);
                        self.folds.resource = (!same).then_some(id);
                        self.folds.sections.clear();
                        self.revision = None;
                    }
                    Some(Control::Section(s)) => {
                        if !self.folds.sections.remove(&s) {
                            self.folds.sections.insert(s);
                        }
                        self.revision = None;
                    }
                    Some(Control::Shelf(id)) => {
                        if !self.folds.shelves.remove(&id) {
                            self.folds.shelves.insert(id);
                        }
                        self.revision = None;
                    }
                    // Their tick boxes tell.
                    Some(Control::Recipe(..) | Control::KnownOnly) => {}
                    Some(Control::Kind(id)) => {
                        let folded = self.shop.folded.get_or_insert_default();
                        if !folded.remove(&id) {
                            folded.insert(id);
                        }
                        self.revision = None;
                    }
                    Some(Control::Sale(id)) => {
                        self.table.let_go();
                        self.table.chosen = yard::Chosen::Sale(id);
                        self.revision = None;
                    }
                    Some(Control::TakeBack(what)) => {
                        if matches!(what, Block::Ordered(_)) {
                            self.table.let_go();
                        }
                        out.push(HarborAction::TakeBack(what));
                    }
                    Some(Control::Device(d)) => {
                        self.shop.device = d;
                        self.revision = None;
                    }
                    // The hands are needed for it.
                    Some(Control::Catalog(k)) => {
                        out.push(HarborAction::Catalog(k));
                        self.close();
                    }
                    Some(Control::Posting(who)) => {
                        self.posting = who;
                        self.revision = None;
                    }
                    Some(Control::Assign(who, station)) => {
                        let action = HarborAction::Assign { who, station };
                        let post = station.and_then(|id| {
                            let mut all = m.household.posts.iter();
                            all.find(|p| p.id == id)
                        });
                        match post.filter(|p| p.workers.len() as i32 >= p.places) {
                            Some(p) => {
                                let mut all = m.household.residents.iter();
                                let name = all.find(|r| r.id == who);
                                let name = name.map_or("", |r| &r.person.name);
                                let text = t
                                    .game("dwellerui.workstationfullconfirm")
                                    .replace("[character]", name)
                                    .replace("[workstationname]", &p.name);
                                let title = t.game("dwellerui.assignworkstation");
                                self.question(&title, &text, Some(action), t);
                            }
                            None => out.push(action),
                        }
                    }
                    Some(Control::ToCrew(who, name)) => {
                        let title = t.game("dwellerui.movetocrew");
                        let (now, most) = m.household.crew_size;
                        if now >= most {
                            let text = t.game("dwellerui.crewisfull");
                            self.question(&title, &text, None, t);
                        } else {
                            let text = t.game("dwellerui.movetocrewconfirm");
                            let text = text.replace("[character]", &name);
                            let action = HarborAction::ToCrew(who);
                            self.question(&title, &text, Some(action), t);
                        }
                    }
                    Some(Control::ToOutpost(record, name)) => {
                        let title = t.game("dwellerui.movetooutpost");
                        let text = t.game("dwellerui.movetooutpostconfirm");
                        let text = text.replace("[character]", &name);
                        let action = HarborAction::ToOutpost(record);
                        self.question(&title, &text, Some(action), t);
                    }
                    Some(Control::Exchange(device, item)) => {
                        self.shop.device = None;
                        self.revision = None;
                        out.push(HarborAction::Exchange { device, item });
                    }
                    None => {}
                },
                UiEvent::TextChanged(id) if Some(*id) == self.built.filter => {
                    self.shop.filter = self.window.ui.text_box_text(*id);
                    self.revision = None;
                }
                UiEvent::Toggled(id, on) => {
                    if self.built.controls.get(id) == Some(&Control::KnownOnly) {
                        self.shop.known_only = *on;
                        self.revision = None;
                    }
                    if let Some(Control::Recipe(station, hash)) = self.built.controls.get(id) {
                        out.push(HarborAction::Recipe {
                            station: *station,
                            hash: *hash,
                            on: *on,
                        });
                    }
                }
                UiEvent::Chosen(id, k) if Some(*id) == self.built.outposts => {
                    out.push(HarborAction::Show(*k));
                }
                // A click beside everything puts the card away.
                UiEvent::MouseClicked { on, .. } if self.card.is_some() => {
                    let ui = &self.window.ui;
                    let detail = self.built.detail.map(|d| ui.rect(d));
                    let inside = detail.is_some_and(|d| d.contains(ui.mouse_pos()));
                    let control = on.is_some_and(|n| self.built.controls.contains_key(&n));
                    if !inside && !control {
                        self.card = None;
                        self.revision = None;
                    }
                }
                _ => {}
            }
        }
        (out, self.window.sounds())
    }

    /// The mouse in the plan; returns what the player wants and what is told
    /// beside the mouse.
    fn plan(
        &mut self,
        dt: f32,
        m: &HarborModel,
        mouse: yard::Mouse,
        planner: &dyn Planner,
    ) -> (Vec<HarborAction>, Option<String>) {
        let Some(canvas) = self.built.canvas.filter(|_| self.shop.device.is_none()) else {
            return (Vec::new(), None);
        };
        let ui = &self.window.ui;
        let (area, unit) = (ui.rect(canvas), ui.scale().scale);
        let done = self.table.update(dt, &m.yard, area, mouse, unit, planner);
        if let Some(d) = done.device {
            self.shop.device = Some((d, 0));
        }
        if done.chosen || done.device.is_some() {
            self.revision = None;
        }
        let ui = &self.window.ui;
        let color = |name: &str| ui.resources().styles.color(name).unwrap_or(Color::WHITE);
        let colors = ["Green", "Orange", "Red"].map(color);
        let shapes = self
            .table
            .shapes(&m.yard, area, unit, mouse.at, colors, planner);
        self.built
            .pictures
            .insert(canvas, parts::Picture::Shapes(shapes));
        (done.actions, done.tooltip)
    }

    fn ask(&mut self, key: &str, action: HarborAction, t: &dyn MenuTexts) {
        self.question(&t.game("warning"), &t.game(key), Some(action), t);
    }

    /// Asks before `action`; without one it only tells.
    fn question(
        &mut self,
        title: &str,
        text: &str,
        action: Option<HarborAction>,
        t: &dyn MenuTexts,
    ) {
        let buttons = match action {
            Some(_) => vec![t.game("yes"), t.game("no")],
            None => vec![t.game("ok")],
        };
        let b = MessageBox::build(&mut self.window.ui, title, text, &buttons, None);
        self.asked = Some((b, action));
    }

    /// The preview beside the row under the mouse, and the little plan of
    /// the workstations.
    fn people(&mut self, dt: f32, m: &HarborModel, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let mut rows = self.built.people.iter();
        let over = rows.find(|(row, _)| ui.mouse_is_on(*row)).map(|(_, w)| *w);
        if self.preview.map(|(w, _)| w) != over {
            if let Some((_, id)) = self.preview.take() {
                ui.remove(id);
            }
            if let Some(who) = over {
                let id = dwellers::preview(ui, &self.built, who, &m.household, t);
                self.preview = id.map(|id| (who, id));
            }
        }
        let Some(map) = self.built.map else { return };
        let mut rows = self.built.posts.iter();
        let over = rows.find(|(row, _)| ui.mouse_is_on(*row)).map(|(_, p)| *p);
        self.pointed = over.map(|p| match self.pointed {
            Some((old, time)) if old == p => (p, time + dt),
            _ => (p, 0.0),
        });
        let (chosen, time) = self.pointed.map_or((None, 0.0), |(p, t)| (Some(p), t));
        let shapes = dwellers::plan(ui, ui.rect(map), &m.household, chosen, time);
        self.built
            .pictures
            .insert(map, parts::Picture::Shapes(shapes));
    }

    fn ask_name(&mut self, m: &HarborModel, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let buttons = [t.game("Confirm"), t.game("Cancel")];
        let high = px(ui, 230.0);
        let title = t.game("outpostbuilderui.renameoutpost");
        let window = MessageBox::build(ui, &title, "", &buttons, Some([0, high]));
        let inner = window.inner();
        let r = ui.rect(inner);
        let line = px(ui, 35.0);
        let place = rect(r.w / 10, (r.h - line) / 3, r.w * 4 / 5, line);
        let text = ui.text_box(
            Some(inner),
            at(place),
            &m.title,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(text, Some(LONGEST_NAME));
        ui.focus_text_box(text);
        self.naming = Some(Naming { window, text });
    }

    fn show_shifts(&mut self, m: &HarborModel, t: &dyn MenuTexts) {
        let Some([count, left]) = self.built.shifts else {
            return;
        };
        let (n, seconds) = m.shifts;
        let key = if n == 1 {
            "timeonmission.valuesingular"
        } else {
            "timeonmission.valueplural"
        };
        let ui = &mut self.window.ui;
        ui.set_text(count, &t.game(key).replace("[worldsteps]", &n.to_string()));
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let text = t.game("timeonmission.remainingvalue");
        ui.set_text(left, &text.replace("[remaining]", &time));
    }

    // ---- building -------------------------------------------------------------------------

    fn build(&mut self, m: &HarborModel, t: &dyn MenuTexts) {
        self.revision = Some(m.revision);
        let ui = &self.window.ui;
        let typing = self
            .built
            .filter
            .is_some_and(|f| ui.keyboard_focus() == Some(f));
        let lists = self.built.scrolls.iter();
        let scrolls: Vec<f32> = lists.map(|l| ui.list_scroll(*l).0).collect();
        let scroll = self
            .built
            .tree
            .map_or(0.0, |l| self.window.ui.list_scroll(l).0);
        self.built = Built::default();
        self.naming = None;
        self.asked = None;
        self.preview = None;
        let tab = self.window.begin();
        let ui = &mut self.window.ui;
        ui.recompute();
        let screen = ui.rect(tab);
        let r = rect(
            screen.w / 100,
            screen.h / 50,
            screen.w - screen.w / 50,
            screen.h - screen.h / 25,
        );
        let inner = area(ui, tab, r);
        ui.recompute();
        // Matches original behaviour: the sizes of the rows.
        let edge = px(ui, 50.0);
        let head = px(ui, 65.0).min(r.h * 3 / 20);
        let tabs = px(ui, 50.0).min(r.h * 3 / 50).max(px(ui, 30.0));
        let gap = px(ui, 8.0);
        let mut y = edge;
        self.top_row(inner, rect(0, y, r.w, head), m, t);
        y += head + gap;
        self.tab_row(inner, rect(0, y, r.w, tabs), m, t);
        y += tabs + gap;
        let body = rect(0, y, r.w, r.h - y - edge - gap);
        self.bottom_row(inner, rect(0, r.h - edge, r.w, edge), m, t);
        let ui = &mut self.window.ui;
        let place = area(ui, inner, body);
        self.built.body = Some(place);
        ui.recompute();
        let size = rect(0, 0, body.w, body.h);
        match self.tab {
            Tab::Overview => overview::build(ui, &mut self.built, place, size, m, t),
            Tab::Research => {
                let card = self.card.as_deref();
                research::build(ui, &mut self.built, place, size, m, card, t);
            }
            Tab::Resources => {
                stores::build(ui, &mut self.built, place, size, m, &self.folds, t);
            }
            Tab::Building => {
                let state = (&self.table, &mut self.shop);
                market::build(ui, &mut self.built, place, size, m, state, t);
                // Whoever was typing goes on.
                if let Some(f) = self.built.filter.filter(|_| typing) {
                    ui.focus_text_box(f);
                }
            }
            Tab::Dwellers => {
                dwellers::build(ui, &mut self.built, place, size, m, t);
                let who = self.posting.and_then(|id| {
                    let mut all = m.household.residents.iter();
                    all.find(|r| r.id == id)
                });
                if let Some(who) = who {
                    dwellers::posting(ui, &mut self.built, place, size, &m.household, who, t);
                }
            }
        }
        ui.update(0.0);
        if let Some(l) = self.built.tree {
            ui.set_list_scroll(l, scroll);
        }
        if scrolls.len() == self.built.scrolls.len() {
            for (l, s) in self.built.scrolls.iter().zip(scrolls) {
                ui.set_list_scroll(*l, s);
            }
        }
    }

    /// The name, the money and the numbers.
    fn top_row(&mut self, parent: NodeId, r: Rect, m: &HarborModel, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let row = area(ui, parent, r);
        let gap = px(ui, 10.0);
        let h = r.h * 9 / 10;
        let y = (r.h - h) / 2;
        let mut right = r.w;
        let wide = (r.w as f32 * 0.085) as i32;
        for meter in &m.meters {
            let place = rect(right - wide, y, wide, h);
            let frame = ui.frame(Some(row), at(place), StyleRef::Named("UpgradeUIFrame"));
            ui.set_rich_tooltip(frame, Some(meter.tooltip.clone()));
            let side = h * 3 / 5;
            let pad = wide / 14;
            let i = ui.image(
                Some(frame),
                at(rect(pad, (h - side) / 2, side, side)),
                StyleRef::Named(meter.icon),
            );
            ui.set_focusable(i, false);
            let x = pad * 2 + side;
            let hand = Hand::new("IconFont", Alignment::CENTER);
            text(
                ui,
                frame,
                rect(x, 2, wide - x - pad, h - 4),
                &meter.text,
                hand,
            );
            right -= wide + gap;
        }
        if let Some((money, taxes)) = &m.money {
            let sum = currency(t, *money);
            let hand = Hand::new("SubHeadingFont", Alignment::TOP_RIGHT);
            // The box grows with the sum; the original squeezes the sum.
            let trial = text(ui, row, rect(0, 0, r.w, h), &sum, hand);
            let whole = ui.text_width(trial).ceil() as i32;
            ui.remove(trial);
            let least = (r.w as f32 * 0.12) as i32;
            let pad = least / 20;
            let wide = least.max((whole + 2 * pad + 2).min(r.w / 4));
            let place = rect(right - wide, y, wide, h);
            let frame = ui.frame(Some(row), at(place), StyleRef::Named("UpgradeUIFrame"));
            let half = h / 2 - 2;
            let place = rect(pad, h / 2, wide - 2 * pad, half);
            let amount = text(ui, frame, place, &sum, hand);
            ui.set_text_color(amount, Color::WHITE);
            let hand = Hand::new("Font", Alignment::BOTTOM_RIGHT);
            let label = t.game("campaignstore.balance").to_uppercase();
            let place = rect(pad, h / 2 - half, wide - 2 * pad, half);
            text(ui, frame, place, &label, hand);
            if let Some(tip) = taxes {
                let side = h * 2 / 5;
                let i = ui.image(
                    Some(frame),
                    at(rect(2, 2, side, side)),
                    StyleRef::Named("GUINotificationButton"),
                );
                ui.set_color(
                    i,
                    ui.resources()
                        .styles
                        .color("Orange")
                        .unwrap_or(Color::WHITE),
                );
                ui.set_rich_tooltip(i, Some(tip.clone()));
                ui.set_focusable(i, true);
            }
            right -= wide + gap;
        }
        let name = rect(0, y, (right - gap).max(1), h);
        let label = text(
            ui,
            row,
            name,
            &m.title,
            Hand::new("LargeFont", Alignment::CENTER_LEFT),
        );
        if m.at_home {
            ui.recompute();
            let side = h / 2;
            let end = ui.text_width(label) as i32 + gap;
            let x = end.min(name.w - side).max(0);
            let pen = ui.button(
                Some(row),
                at(rect(x, y + (h - side) / 2, side, side)),
                "",
                Alignment::CENTER,
                StyleRef::Named("TextBoxIcon"),
            );
            ui.set_tooltip(pen, Some(t.game("outpostui.renameoutpost")));
            self.built.controls.insert(pen, Control::Rename);
        }
    }

    fn tab_row(&mut self, parent: NodeId, r: Rect, m: &HarborModel, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let row = area(ui, parent, r);
        // Without an outpost of the player's here only two have a use.
        let shown: Vec<Tab> = { Tab::ALL.into_iter() }
            .filter(|t| m.at_home || m.locks[*t as usize].is_none())
            .collect();
        let wide = (r.w as f32 * 0.09) as i32;
        let mut buttons = Vec::new();
        for (k, tab) in shown.into_iter().enumerate() {
            let place = rect(k as i32 * wide, 0, wide, r.h);
            let b = button(ui, row, place, &t.game(tab.key()), "GUITabButton");
            ui.set_selected(b, tab == self.tab);
            self.built.controls.insert(b, Control::Tab(tab));
            if let Some(why) = &m.locks[tab as usize] {
                ui.set_enabled(b, false);
                ui.set_tooltip(b, Some(why.clone()));
                let side = r.h * 3 / 5;
                let lock = ui.image(
                    Some(b),
                    Layout::abs(side, side).anchor(Anchor::Center),
                    StyleRef::Named("RedLockedIcon"),
                );
                ui.set_focusable(lock, false);
            }
            if tab == Tab::Research
                && let Some(why) = &m.research_idle
            {
                let side = r.h * 7 / 10;
                let dot = ui.image(
                    Some(b),
                    Layout::abs(side, side).anchor(Anchor::BottomRight),
                    StyleRef::Named("TalentPointNotification"),
                );
                ui.set_tooltip(dot, Some(why.clone()));
                ui.set_focusable(dot, false);
            }
            buttons.push(b);
        }
        crate::screens::service_window::same_scale(ui, &buttons);
    }

    /// The work shifts of the round and the button that ends the work.
    fn bottom_row(&mut self, parent: NodeId, r: Rect, m: &HarborModel, t: &dyn MenuTexts) {
        let ui = &mut self.window.ui;
        let row = area(ui, parent, r);
        let wide = r.w * 2 / 5;
        let place = rect((r.w - wide) / 2, 0, wide, r.h * 9 / 10);
        let frame = ui.frame(Some(row), at(place), StyleRef::Named("GUIToolTip"));
        ui.set_tooltip(frame, Some(t.game("timeonmission.tooltip")));
        let pad = wide / 40;
        let parts = parts::columns(wide - 2 * pad, pad, &[0.35, 0.3, 0.35]);
        let cell = |c: Rect| rect(pad + c.x, 2, c.w, place.h - 4);
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
        text(
            ui,
            frame,
            cell(parts[0]),
            &t.game("timeonmission.label"),
            hand,
        );
        let hand = Hand::new("Font", Alignment::CENTER);
        let count = text(ui, frame, cell(parts[1]), "", hand);
        let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
        let left = text(ui, frame, cell(parts[2]), "", hand);
        self.built.shifts = Some([count, left]);
        if let Some(reload) = &m.reload {
            let wide = r.w / 5;
            let place = rect(r.w - wide, 0, wide, r.h * 9 / 10);
            let label = t.game("outpostbuilderui.SaveAndReloadLevel");
            let b = button(ui, row, place, &label, "OutpostManagementBlankButton");
            ui.set_enabled(b, reload.ready);
            ui.set_tooltip(b, Some(reload.tooltip.clone()));
            self.built.controls.insert(b, Control::Reload);
        }
    }

    /// Texts that leave their places (tests).
    pub fn layout_problems(&self) -> Vec<String> {
        self.window.ui.text_problems()
    }

    fn control(&self, wanted: &Control) -> Option<Rect> {
        let (id, _) = self.built.controls.iter().find(|(_, c)| *c == wanted)?;
        Some(self.window.ui.rect(*id))
    }

    /// The button of a tab (tests).
    pub fn tab_button(&self, tab: Tab) -> Option<Rect> {
        let ui = &self.window.ui;
        let all = self
            .built
            .controls
            .iter()
            .filter(|(_, c)| **c == Control::Tab(tab));
        // The one at the top, not those in the overview.
        all.map(|(id, _)| ui.rect(*id)).min_by_key(|r| r.y)
    }

    /// The card of a technology (tests).
    pub fn card(&self, id: &str) -> Option<Rect> {
        self.control(&Control::Card(id.to_owned()))
    }

    /// The row of a resource (tests).
    pub fn resource(&self, id: &str) -> Option<Rect> {
        self.control(&Control::Resource(id.to_owned()))
    }

    /// Headings on the screen that fold something, from the lowest up: what
    /// is above one stays where it is (tests).
    fn folding(&self, is: impl Fn(&Control) -> bool) -> Vec<Rect> {
        let ui = &self.window.ui;
        let all = self
            .built
            .controls
            .iter()
            .filter(|(id, c)| is(c) && ui.is_enabled(**id));
        let mut out: Vec<Rect> = all.map(|(id, _)| ui.rect(*id)).collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.y));
        out
    }

    /// The headings of the chosen resource's sections (tests).
    pub fn sections(&self) -> Vec<Rect> {
        self.folding(|c| matches!(c, Control::Section(_)))
    }

    /// The headings of the shelves (tests).
    pub fn shelves(&self) -> Vec<Rect> {
        self.folding(|c| matches!(c, Control::Shelf(_)))
    }

    /// Where a place of the plan is on the screen (tests).
    pub fn in_plan(&self, m: &HarborModel, place: Place) -> Option<Rect> {
        let area = self.window.ui.rect(self.built.canvas?);
        Some(self.table.on_screen(&m.yard, area, place))
    }

    /// Where a module for sale is; its category is folded out (tests).
    pub fn sale(&mut self, m: &HarborModel, id: &str, t: &dyn MenuTexts) -> Option<Rect> {
        let mut kinds = m.yard.kinds.iter();
        let kind = kinds.find(|k| k.sales.iter().any(|s| s.id == id))?;
        // Alone in the list, so that it is in sight.
        let others = m.yard.kinds.iter().filter(|k| k.id != kind.id);
        self.shop.folded = Some(others.map(|k| k.id.clone()).collect());
        self.build(m, t);
        self.control(&Control::Sale(id.to_owned()))
    }

    /// The button of the panel about a module (tests).
    pub fn take_back(&self, what: Block) -> Option<Rect> {
        self.control(&Control::TakeBack(what))
    }

    /// The buttons that leave and turn the choice of devices (tests).
    pub fn exchange(&self) -> (Option<Rect>, Vec<Rect>) {
        let all = self.built.controls.iter();
        let turn = all.filter(|(_, c)| matches!(c, Control::Device(Some(_))));
        let turn = turn.map(|(id, _)| self.window.ui.rect(*id)).collect();
        (self.control(&Control::Device(None)), turn)
    }

    /// The row of somebody who lives there; the buttons for a workstation
    /// and for joining the crew (tests).
    pub fn resident(&self, who: u16) -> [Option<Rect>; 3] {
        let mut rows = self.built.people.iter();
        let row = rows.find(|(_, w)| *w == dwellers::Who::Resident(who));
        let mut all = self.built.controls.iter();
        let joins = all.find(|(_, c)| matches!(c, Control::ToCrew(w, _) if *w == who));
        [
            row.map(|(id, _)| self.window.ui.rect(*id)),
            self.control(&Control::Posting(Some(who))),
            joins.map(|(id, _)| self.window.ui.rect(*id)),
        ]
    }

    /// The button that gives somebody a workstation, or none (tests).
    pub fn assign_button(&self, who: u16, station: Option<i32>) -> Option<Rect> {
        self.control(&Control::Assign(who, station))
    }

    /// The button that leaves the choice of a workstation (tests).
    pub fn leave_posting(&self) -> Option<Rect> {
        self.control(&Control::Posting(None))
    }

    /// The first answer to the open question (tests).
    pub fn first_answer(&self) -> Option<Rect> {
        let (b, _) = self.asked.as_ref()?;
        Some(self.window.ui.rect(b.buttons().first().copied()?))
    }

    /// The button of a catalog (tests).
    pub fn catalog(&self, k: usize) -> Option<Rect> {
        self.control(&Control::Catalog(k))
    }

    /// The filter of the modules (tests).
    pub fn filter(&self) -> Option<Rect> {
        self.built.filter.map(|f| self.window.ui.rect(f))
    }

    /// The buttons for a new name and for the end of the work (tests).
    pub fn buttons(&self) -> [Option<Rect>; 2] {
        [Control::Rename, Control::Reload].map(|c| self.control(&c))
    }

    /// Where the button that opens the window is (tests).
    pub fn door(&self) -> Option<Rect> {
        self.door
    }

    /// Draws the window.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let pictures = &self.built.pictures;
        let heads = &mut self.heads;
        self.window
            .draw(list, &mut |ui: &mut Ui, id, list| match pictures.get(&id) {
                Some(parts::Picture::Head(h)) => {
                    heads.draw(list, *h, ui.rect(id).to_f32(), 1.0);
                }
                Some(p) => parts::draw(ui, id, p, list),
                None => {}
            });
        if let Some(text) = self
            .told
            .as_ref()
            .filter(|t| !t.is_empty() && self.is_open())
        {
            let ui = &mut self.window.ui;
            let [x, y] = ui.mouse_pos().map(|v| v as i32);
            let place = rect(x, y, px(ui, 20.0), px(ui, 24.0));
            ui.draw_tooltip_at(list, place, text, TooltipPlacement::BottomRight);
        }
    }
}
