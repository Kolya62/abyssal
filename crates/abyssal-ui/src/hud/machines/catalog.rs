// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The catalog of furniture and devices of Home & Harbor, open while it is
//! in the hands: a filter, buttons for the categories, and what can be
//! bought with its price, materials and how many there may be.
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §5.

use std::sync::Arc;

use abyssal_core::collections::{HashMap, HashSet};

use super::widgets::{measure, named, sprite};
use super::{Ctx, HudTexts, MachineAction, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::Icon;
use crate::rect::{Anchor, Rect};
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// Matches original behaviour: how long each picture of a material is shown
/// when several items will do (s).
const PICTURE_TIME: f64 = 3.0;
/// Matches original behaviour: the largest category button.
const BUTTON: f32 = 50.0;
/// Pixels at 1080 between two offers.
const GAP: f32 = 10.0;

/// A category.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shelf {
    /// Its identifier.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// A material: the items that will do.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Material {
    /// Picture, its colour, and name of each.
    pub items: Vec<(Option<Icon>, Color, String)>,
    /// How many it takes.
    pub needed: i32,
}

/// Something that can be bought.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ware {
    /// Its category.
    pub shelf: usize,
    /// Its name.
    pub name: String,
    /// What it is.
    pub about: String,
    /// Its picture.
    pub icon: Option<(Icon, Color)>,
    /// What it costs; empty: nothing.
    pub price: String,
    /// The materials.
    pub materials: Vec<Material>,
    /// The technology it needs; empty: none.
    pub technology: String,
}

/// What changes about it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WareState {
    /// Its technology is known.
    pub known: bool,
    /// The crew has the money.
    pub affordable: bool,
    /// How many of each material the crew has.
    pub has: Vec<i32>,
    /// How many there are and may be, a line each.
    pub limits: String,
}

impl WareState {
    fn has_materials(&self, w: &Ware) -> bool {
        let mut all = w.materials.iter().zip(&self.has);
        all.all(|(m, has)| *has >= m.needed)
    }

    fn can_be_bought(&self, w: &Ware) -> bool {
        self.known && self.affordable && self.has_materials(w)
    }
}

/// What the catalog shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CatalogModel {
    /// Its name.
    pub title: String,
    /// The categories.
    pub shelves: Arc<Vec<Shelf>>,
    /// The offers.
    pub wares: Arc<Vec<Ware>>,
    /// What changes about each.
    pub states: Arc<Vec<WareState>>,
}

/// An offer in the list.
#[derive(Debug, Clone)]
struct Entry {
    ware: usize,
    frame: NodeId,
    price: Option<NodeId>,
    /// Counts of the materials.
    counts: Vec<NodeId>,
    limits: NodeId,
    buy: NodeId,
    cover: Option<NodeId>,
    #[cfg(test)]
    texts: Vec<NodeId>,
}

/// The heading of a category.
#[derive(Debug, Clone)]
struct Heading {
    shelf: usize,
    #[cfg(test)]
    text: NodeId,
    line: NodeId,
    button: NodeId,
    arrow: NodeId,
}

/// The catalog.
#[derive(Debug, Clone)]
pub struct CatalogUi {
    #[cfg(test)]
    title: NodeId,
    filter: NodeId,
    /// The buttons: everything, then the categories.
    chooser: Vec<NodeId>,
    known_only: NodeId,
    ready_only: NodeId,
    list: NodeId,
    headings: Vec<Heading>,
    entries: Vec<Entry>,
    pictures: HashMap<NodeId, (usize, Option<usize>)>,
    folded: HashSet<usize>,
    only: Option<usize>,
    shown: Arc<Vec<WareState>>,
    question: Option<(MessageBox, usize)>,
    /// The texts of the question: title, text, yes, no.
    asks: [String; 4],
}

fn fitted(list: &mut UiDrawList, icon: &Icon, r: Rect, color: Color, most: f32) {
    let icon = Icon {
        origin: [0.5; 2],
        ..icon.clone()
    };
    let [_, _, w, h] = icon.source;
    let k = (r.w as f32 / w.max(1.0)).min(r.h as f32 / h.max(1.0));
    let k = k.min(most);
    let centre = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
    sprite(list, &icon, centre, [k, k], 0.0, color);
}

/// A place from the parent's top left corner.
fn at(x: i32, y: i32, w: i32, h: i32) -> Layout {
    Layout::abs(w.max(1), h.max(1)).offset(x, y)
}

/// Gives a frame its size when it is known; what is in it keeps its own.
fn grow(ui: &mut Ui, id: NodeId, size: [i32; 2]) {
    for c in ui.children(id) {
        ui.set_fixed_size(c, true);
    }
    ui.set_abs_size(id, size);
}

/// What a line of a font takes.
fn line_height(ui: &mut Ui, font: &'static str) -> i32 {
    let font = ui.font(font);
    let size = font.and_then(|f| ui.text_renderer().measure(&f, "Ag").ok());
    size.map_or(20, |(_, h)| h.ceil() as i32) + 2
}

fn words(
    ui: &mut Ui,
    parent: NodeId,
    place: Layout,
    s: &str,
    font: &'static str,
    align: Alignment,
) -> NodeId {
    let id = ui.text(Some(parent), place, s, align, StyleRef::Default);
    ui.set_text_options(id, Some(font), false, None);
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_focusable(id, false);
    id
}

impl CatalogUi {
    /// Builds the contents.
    pub fn build(ui: &mut Ui, frame: NodeId, m: &CatalogModel, texts: &dyn HudTexts) -> Self {
        let t = |k: &str| text(texts, k);
        let unit = ui.scale().scale;
        let px = |n: f32| (n * unit).round() as i32;
        let inner = Layout::rel(0.95, 0.95).anchor(Anchor::Center);
        let inner = ui.frame(Some(frame), inner, StyleRef::Named("InnerFrame"));
        ui.set_focusable(inner, false);
        ui.recompute();
        let whole = ui.rect(inner);

        // The head: name and filter, the categories, two boxes to tick.
        let header = StyleRef::Named("ItemCatalogHeader");
        let head = ui.frame(Some(inner), at(0, 0, whole.w, 10), header);
        ui.set_focusable(head, false);
        let edge = px(8.0);
        let wide = whole.w - 2 * edge;
        let box_h = ui.style_height("GUITextBox").unwrap_or(30);
        let title_w = measure(ui, "LargeFont", &m.title).ceil() as i32 + 2;
        // Leaves room to type in the filter.
        let title_w = title_w.min(wide * 46 / 100);
        let title_h = line_height(ui, "LargeFont").max(box_h);
        let place = at(edge, edge, title_w, title_h);
        let title = words(
            ui,
            head,
            place,
            &m.title,
            "LargeFont",
            Alignment::CENTER_LEFT,
        );
        ui.set_auto_scale(title, true, false);
        let blue = named(ui, "Blue", Color::rgba(127, 204, 188, 255));
        ui.set_text_color(title, blue);
        let filter_w = (wide - title_w - px(20.0)).min(wide / 2);
        let mark = t("serverlog.filter");
        let mark_w = measure(ui, "SubHeadingFont", &mark).ceil() as i32 + px(6.0);
        let mark_w = mark_w.min(filter_w / 2);
        let left = edge + wide - filter_w;
        let place = at(left, edge, mark_w, title_h);
        let label = words(
            ui,
            head,
            place,
            &mark,
            "SubHeadingFont",
            Alignment::CENTER_LEFT,
        );
        ui.set_auto_scale(label, true, false);
        let place = at(
            left + mark_w,
            edge + (title_h - box_h) / 2,
            filter_w - mark_w,
            box_h,
        );
        let align = Alignment::CENTER_LEFT;
        let filter = ui.text_box(Some(head), place, "", align, StyleRef::Default);
        ui.add_text_box_cross(filter);

        let count = m.shelves.len() as i32 + 1;
        let side = px(BUTTON).min(wide / count);
        let mut y = edge + title_h + px(4.0);
        let mut chooser = Vec::new();
        let all = [("CategoryButton.All".to_owned(), t("MapEntityCategory.All"))];
        let of = |s: &Shelf| {
            let style = format!("ItemCatalogCategory.{}", s.id);
            let known = ui.resources().styles.style(&style).is_some();
            let style = if known {
                style
            } else {
                "CategoryButton.Misc".to_owned()
            };
            (style, s.name.clone())
        };
        let shelves: Vec<(String, String)> = m.shelves.iter().map(of).collect();
        for (k, (style, name)) in all.into_iter().chain(shelves).enumerate() {
            let place = at(edge + side * k as i32, y, side, side);
            let style = StyleRef::Named(&style);
            let b = ui.button(Some(head), place, "", Alignment::CENTER, style);
            ui.set_tooltip(b, Some(name));
            chooser.push(b);
        }
        y += side + px(4.0);
        let mut ticks = Vec::new();
        let half = (wide - px(10.0)) / 2;
        for (k, key) in ["researchedonly", "materialsavailableonly"]
            .into_iter()
            .enumerate()
        {
            let place = at(edge + (half + px(10.0)) * k as i32, y, half, px(24.0));
            let b = ui.tick_box(Some(head), place, &t(key), StyleRef::Default);
            ui.set_tooltip(b, Some(t(&format!("{key}.tooltip"))));
            ui.set_ticked(b, k == 0);
            if let Some(l) = ui.tick_box_label(b) {
                ui.set_text_options(l, Some("SubHeadingFont"), false, None);
                ui.set_auto_scale(l, true, false);
            }
            ticks.push(b);
        }
        ui.recompute();
        let ticks_h = ticks.iter().map(|b| ui.rect(*b).h).max().unwrap_or(0);
        let head_h = y + ticks_h + edge;
        grow(ui, head, [whole.w, head_h]);

        let place = at(0, head_h + 5, whole.w, whole.h - head_h - 5);
        let list = ui.list_box(Some(inner), place, StyleRef::None);
        ui.set_list_spacing(list, px(GAP));
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let mut out = Self {
            #[cfg(test)]
            title,
            filter,
            chooser,
            known_only: ticks[0],
            ready_only: ticks[1],
            list,
            headings: Vec::new(),
            entries: Vec::new(),
            pictures: HashMap::default(),
            folded: HashSet::default(),
            only: None,
            shown: Arc::default(),
            question: None,
            asks: [
                "upgrades.purchaseprompttitle",
                "catalog.confirmdescription",
                "Yes",
                "No",
            ]
            .map(t),
        };
        let known = |k: usize| m.states.get(k).is_some_and(|s| s.known);
        let shelves = Arc::clone(&m.shelves);
        for (s, shelf) in shelves.iter().enumerate() {
            let on = |k: &usize| m.wares[*k].shelf == s;
            let mut wares: Vec<usize> = (0..m.wares.len()).filter(on).collect();
            // What is known comes first.
            wares.sort_by_key(|k| !known(*k));
            if !wares.first().is_some_and(|k| known(*k)) {
                out.folded.insert(s);
            }
            out.heading(ui, s, &shelf.name);
            for k in wares {
                out.entry(ui, k, &m.wares[k], &t);
            }
        }
        out.follow(ui, m);
        out.choose(ui, m);
        out
    }

    /// The heading of a category: a click folds it.
    fn heading(&mut self, ui: &mut Ui, shelf: usize, name: &str) {
        let unit = ui.scale().scale;
        let content = ui.list_content(self.list);
        let green = named(ui, "Green", Color::rgba(154, 213, 163, 255));
        let w = ui.rect(content).w;
        let edge = (20.0 * unit) as i32;
        let h = (52.0 * unit) as i32;
        let place = Layout::abs(w, h);
        let row = ui.button(Some(content), place, "", Alignment::CENTER, StyleRef::None);
        let side = h / 2;
        let place = at(edge, 0, w - 2 * edge - side, h);
        let text = words(
            ui,
            row,
            place,
            name,
            "SubHeadingFont",
            Alignment::CENTER_LEFT,
        );
        ui.set_text_color(text, green);
        ui.set_auto_scale(text, true, false);
        let place = at(w - edge - side, (h - side) / 2, side, side);
        let style = StyleRef::Named("GUIButtonVerticalArrowFreeScale");
        let arrow = ui.frame(Some(row), place, style);
        ui.set_focusable(arrow, false);
        let line = StyleRef::Named("HorizontalLine");
        let line = ui.frame(Some(content), Layout::abs(w, 2), line);
        ui.set_color(line, green);
        ui.set_focusable(line, false);
        self.headings.push(Heading {
            shelf,
            #[cfg(test)]
            text,
            line,
            button: row,
            arrow,
        });
    }

    /// An offer: its picture on the left; name, text and what it takes on
    /// the right; below a line how many there may be and the button.
    fn entry(&mut self, ui: &mut Ui, k: usize, ware: &Ware, t: &dyn Fn(&str) -> String) {
        let unit = ui.scale().scale;
        let px = |n: f32| (n * unit).round() as i32;
        let content = ui.list_content(self.list);
        let style = StyleRef::Named("InnerFrameDark");
        let w = ui.rect(content).w;
        let frame = ui.frame(Some(content), Layout::abs(w, 10), style);
        ui.set_color(frame, Color::rgba(200, 200, 200, 255));
        let edge = px(12.0);
        let wide = w - 2 * edge;
        let picture = wide / 4;
        let left = edge + picture + px(6.0);
        let right = w - edge - left;
        let mut texts = Vec::new();
        let mut y = edge;

        let line_h = line_height(ui, "SubHeadingFont");
        let place = at(left, y, right, line_h);
        let align = Alignment::CENTER_LEFT;
        let name = words(ui, frame, place, &ware.name, "SubHeadingFont", align);
        ui.set_auto_scale(name, true, false);
        texts.push(name);
        y += line_h + px(2.0);
        if !ware.about.is_empty() {
            let place = at(left, y, right, 10);
            let align = Alignment::TOP_LEFT;
            let about = words(ui, frame, place, &ware.about, "Font", align);
            ui.set_text_options(about, Some("Font"), true, None);
            let h = ui.fit_text_height(about);
            ui.set_abs_size(about, [right, h]);
            texts.push(about);
            y += h + px(4.0);
        }

        // Price and materials, over several rows where they need them.
        let small = line_height(ui, "Font");
        let icon = px(40.0);
        let row_h = icon + small;
        let (mut x, gap) = (0, px(15.0));
        let mut price = None;
        if !ware.price.is_empty() {
            let need = measure(ui, "Font", &ware.price).ceil() as i32 + 2;
            let place = at(left, y, need.min(right), row_h);
            let id = words(
                ui,
                frame,
                place,
                &ware.price,
                "Font",
                Alignment::CENTER_LEFT,
            );
            ui.set_auto_scale(id, true, false);
            texts.push(id);
            price = Some(id);
            x = need + gap;
        }
        let mut counts = Vec::new();
        for (n, material) in ware.materials.iter().enumerate() {
            let most = format!("999/{}", material.needed);
            let need = measure(ui, "Font", &most).ceil() as i32 + 2;
            let need = need.max(icon);
            if x > 0 && x + need > right {
                x = 0;
                y += row_h + px(2.0);
            }
            let spot = ui.custom(Some(frame), at(left + x, y, need, icon));
            ui.set_focusable(spot, true);
            self.pictures.insert(spot, (k, Some(n)));
            let place = at(left + x, y + icon, need, small);
            let count = words(ui, frame, place, "", "Font", Alignment::CENTER);
            ui.set_auto_scale(count, true, false);
            texts.push(count);
            counts.push(count);
            x += need + gap;
        }
        if x > 0 {
            y += row_h + px(4.0);
        }
        // The picture beside all that, never larger than it is.
        let spot = at(edge, edge, picture, (y - edge).max(px(48.0)));
        let spot = ui.custom(Some(frame), spot);
        ui.set_focusable(spot, false);
        self.pictures.insert(spot, (k, None));
        y = y.max(edge + px(48.0) + px(4.0));

        let blue = named(ui, "Blue", Color::rgba(127, 204, 188, 255));
        let line = StyleRef::Named("HorizontalLine");
        let line = ui.frame(Some(frame), at(edge, y, wide, 2), line);
        ui.set_color(line, blue);
        ui.set_focusable(line, false);
        y += 2 + px(4.0);
        // Room for two of the limits.
        let low = (2 * small).max(px(34.0));
        let buy_w = wide * 35 / 100;
        let place = at(edge, y, wide - buy_w - px(8.0), low);
        let limits = words(ui, frame, place, "", "Font", Alignment::CENTER_LEFT);
        ui.set_auto_scale(limits, true, true);
        texts.push(limits);
        let buy_h = ui.style_height("ItemCatalogPurchaseButton");
        let buy_h = buy_h.unwrap_or(low).min(low);
        let place = at(edge + wide - buy_w, y + (low - buy_h) / 2, buy_w, buy_h);
        let style = StyleRef::Named("ItemCatalogPurchaseButton");
        let buy = ui.button(Some(frame), place, &t("purchase"), Alignment::CENTER, style);
        ui.set_auto_scale(buy, true, true);
        texts.push(buy);
        y += low + edge;
        grow(ui, frame, [w, y]);

        let cover = (!ware.technology.is_empty()).then(|| {
            let cover = ui.frame(Some(frame), Layout::rel(1.0, 1.0), StyleRef::None);
            ui.set_color(cover, Color::BLACK.mul_alpha(0.9));
            let about = format!("{}\n{}", t("catalog.requiredresearch"), ware.technology);
            let place = at(edge, 0, wide, y);
            let align = Alignment::CENTER;
            let about = words(ui, cover, place, &about, "SubHeadingFont", align);
            ui.set_text_options(about, Some("SubHeadingFont"), true, None);
            ui.set_auto_scale(about, true, true);
            let red = named(ui, "Red", Color::rgba(245, 105, 105, 255));
            ui.set_text_color(about, red.mul_alpha(0.85));
            texts.push(about);
            cover
        });
        self.entries.push(Entry {
            ware: k,
            frame,
            price,
            counts,
            limits,
            buy,
            cover,
            #[cfg(test)]
            texts,
        });
    }

    /// Shows what changed: what the crew has, and what it can buy.
    fn follow(&mut self, ui: &mut Ui, m: &CatalogModel) {
        let green = named(ui, "Green", Color::rgba(154, 213, 163, 255));
        let red = named(ui, "Red", Color::rgba(245, 105, 105, 255));
        let good = |yes: bool| if yes { green } else { red };
        for e in &self.entries {
            let (Some(s), Some(w)) = (m.states.get(e.ware), m.wares.get(e.ware)) else {
                continue;
            };
            if self.shown.get(e.ware) == Some(s) {
                continue;
            }
            if let Some(p) = e.price {
                ui.set_text_color(p, good(s.affordable));
            }
            for ((count, has), material) in e.counts.iter().zip(&s.has).zip(&w.materials) {
                ui.set_text(*count, &format!("{has}/{}", material.needed));
                ui.set_text_color(*count, good(*has >= material.needed));
            }
            ui.set_text(e.limits, &s.limits);
            ui.set_enabled(e.buy, s.can_be_bought(w));
            if let Some(c) = e.cover {
                ui.set_visible(c, !s.known);
            }
        }
        self.shown = Arc::clone(&m.states);
    }

    /// Shows the offers that are asked for.
    fn choose(&mut self, ui: &mut Ui, m: &CatalogModel) {
        let wanted = ui.text_box_text(self.filter).trim().to_lowercase();
        let known_only = ui.ticked(self.known_only);
        let ready_only = ui.ticked(self.ready_only);
        for e in &self.entries {
            let (Some(w), Some(s)) = (m.wares.get(e.ware), m.states.get(e.ware)) else {
                continue;
            };
            let there = if wanted.is_empty() {
                match self.only {
                    Some(only) => w.shelf == only,
                    None => !self.folded.contains(&w.shelf),
                }
            } else {
                w.name.to_lowercase().contains(&wanted)
            };
            let there = there && (!known_only || s.known) && (!ready_only || s.has_materials(w));
            ui.set_visible(e.frame, there);
        }
        for h in &self.headings {
            let there = self.only.is_none_or(|o| o == h.shelf);
            ui.set_visible(h.button, there);
            ui.set_visible(h.line, there);
            ui.set_flip_vertical(h.arrow, !self.folded.contains(&h.shelf));
        }
    }

    /// What to press next to buy something: the answer to the open
    /// question, else the first button that can be pressed.
    pub fn next_purchase(&self, ui: &Ui) -> Option<Rect> {
        if let Some((b, _)) = &self.question {
            return b.buttons().first().map(|b| ui.rect(*b));
        }
        let list = ui.rect(self.list);
        let mut all = self.entries.iter().filter(|e| ui.is_visible(e.frame));
        let e =
            all.find(|e| ui.is_enabled(e.buy) && ui.rect(e.buy).intersect(list) == ui.rect(e.buy));
        e.map(|e| ui.rect(e.buy))
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut out = vec![self.filter, self.known_only, self.ready_only, self.list];
        out.extend(&self.chooser);
        out.extend(self.question.iter().flat_map(|(b, _)| b.buttons().to_vec()));
        out
    }

    /// One frame.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        component: usize,
        m: &CatalogModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        if let Some((b, ware)) = self.question.take() {
            match b.clicked(events) {
                Some(answer) => {
                    b.close(ui);
                    if answer == 0 {
                        let buy = MachineAction::Furnish(ctx.item, component, ware);
                        ctx.actions.push(buy);
                    }
                }
                None => self.question = Some((b, ware)),
            }
        }
        let mut again = false;
        for e in events {
            match e {
                UiEvent::TextChanged(id) if *id == self.filter => again = true,
                UiEvent::Toggled(id, _) if *id == self.known_only || *id == self.ready_only => {
                    again = true;
                }
                UiEvent::Clicked(id) => {
                    if let Some(k) = self.chooser.iter().position(|b| b == id) {
                        self.only = k.checked_sub(1);
                        again = true;
                    } else if let Some(h) = self.headings.iter().find(|h| h.button == *id) {
                        if !self.folded.remove(&h.shelf) {
                            self.folded.insert(h.shelf);
                        }
                        again = true;
                    } else if let Some(e) = self.entries.iter().find(|e| e.buy == *id) {
                        let ware = e.ware;
                        self.ask(ui, m, ware);
                    }
                }
                _ => {}
            }
        }
        if !Arc::ptr_eq(&self.shown, &m.states) && self.shown != m.states {
            self.follow(ui, m);
            again = true;
        }
        if again {
            self.choose(ui, m);
        }
        // The names of what a material can be.
        for (id, (ware, part)) in &self.pictures {
            if part.is_some() && ui.mouse_is_on(*id) {
                let name = part_now(m, *ware, *part, ctx.time).map(|(_, _, name)| name.clone());
                ui.set_tooltip(*id, name);
            }
        }
    }

    fn ask(&mut self, ui: &mut Ui, m: &CatalogModel, ware: usize) {
        let Some(w) = m.wares.get(ware).filter(|_| self.question.is_none()) else {
            return;
        };
        let [title, about, yes, no] = &self.asks;
        let about = about.replace("[itemname]", &w.name);
        let b = MessageBox::build(ui, title, &about, &[yes.clone(), no.clone()], None);
        if let Some(yes) = b.buttons().first() {
            ui.set_click_sound(*yes, UiSound::ConfirmTransaction);
        }
        self.question = Some((b, ware));
    }

    /// Draws the pictures.
    pub fn draw_custom(
        &self,
        ui: &Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &CatalogModel,
        time: f64,
    ) {
        let Some((ware, part)) = self.pictures.get(&id) else {
            return;
        };
        let r = ui.rect(id);
        if part.is_some() {
            if let Some((Some(icon), color, _)) = part_now(m, *ware, *part, time) {
                fitted(list, icon, r, *color, f32::MAX);
            }
        } else if let Some((icon, color)) = m.wares.get(*ware).and_then(|w| w.icon.as_ref()) {
            fitted(list, icon, r, *color, 1.0);
        }
    }

    /// The blocks with text (layout tests).
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(&'static str, NodeId)> {
        let mut out = vec![("title", self.title)];
        out.extend(self.headings.iter().map(|h| ("heading", h.text)));
        let of = |e: &Entry| e.texts.iter().map(|t| ("offer", *t)).collect::<Vec<_>>();
        out.extend(self.entries.iter().flat_map(of));
        out
    }

    /// Parts by name (tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(String, NodeId)> {
        let mut out = vec![
            ("filter".to_owned(), self.filter),
            ("known_only".to_owned(), self.known_only),
            ("ready_only".to_owned(), self.ready_only),
            ("list".to_owned(), self.list),
        ];
        for (k, b) in self.chooser.iter().enumerate() {
            out.push((format!("shelf{k}"), *b));
        }
        for h in &self.headings {
            out.push((format!("heading{}", h.shelf), h.button));
        }
        for e in &self.entries {
            out.push((format!("ware{}", e.ware), e.frame));
            out.push((format!("buy{}", e.ware), e.buy));
        }
        if let Some((b, _)) = &self.question {
            for (k, b) in b.buttons().iter().enumerate() {
                out.push((format!("answer{k}"), *b));
            }
        }
        out
    }
}

/// The item that is shown for a material now.
fn part_now(
    m: &CatalogModel,
    ware: usize,
    part: Option<usize>,
    time: f64,
) -> Option<&(Option<Icon>, Color, String)> {
    let items = &m.wares.get(ware)?.materials.get(part?)?.items;
    let k = (time / PICTURE_TIME) as usize;
    items.get(k % items.len().max(1))
}
