// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The entity menu: everything that can be placed, by category and with a
//! filter.
//! Rules: `docs/specs/sub-editor/01-screen.md` §5. The tiles of a group are drawn as one component, for there are
//! thousands of them.

use std::path::Path;
use std::sync::Arc;

use abyssal_font::ResolvedFont;

use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList};
use crate::hud::machines::frame::limit_string;
use crate::paint::draw_ui_sprite;
use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, TooltipPlacement, Ui, UiEvent, UiSound};

/// The categories in the order of their buttons; the place is the bit of [`Entry::categories`].
pub const CATEGORIES: [&str; 15] = [
    "Structure",
    "Decorative",
    "Machine",
    "Medical",
    "Weapon",
    "Diving",
    "Equipment",
    "Fuel",
    "Electrical",
    "Material",
    "Alien",
    "Wrecked",
    "ItemAssembly",
    "Legacy",
    "Misc",
];

/// The picture of an entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// The file.
    pub texture: Arc<Path>,
    /// The part of it; no size: the whole.
    pub source: [f32; 4],
    /// Its colour.
    pub color: Color,
}

/// Something that can be placed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    /// Its identifier.
    pub identifier: String,
    /// It is a structure, not an item (the four of the engine are neither).
    pub structure: bool,
    /// Its name.
    pub name: String,
    /// Its description.
    pub description: String,
    /// Its categories, one bit each.
    pub categories: u32,
    /// Its subcategory as it is written.
    pub subcategory: String,
    /// The subcategory's name.
    pub subcategory_name: String,
    /// Its picture.
    pub icon: Option<Icon>,
    /// The things in the picture of an assembly, with their places in the unit square.
    pub picture: Vec<(Icon, [f32; 4])>,
    /// It is from an old version.
    pub legacy: bool,
    /// The package it is from and its colour, if it is not the game's own.
    pub package: Option<(String, Color)>,
}

/// Entries that stand together under a title.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    category: usize,
    title: [String; 2],
    /// Numbers of entries, by name.
    entries: Vec<usize>,
    node: NodeId,
}

/// The menu at the lower edge of the screen.
#[derive(Debug)]
pub struct EntityMenu {
    entries: Vec<Entry>,
    frame: NodeId,
    toggle: NodeId,
    icon: NodeId,
    title: NodeId,
    filter: NodeId,
    buttons: Vec<(NodeId, Option<usize>)>,
    list: NodeId,
    groups: Vec<Group>,
    /// All that the filter finds, instead of the groups.
    flat: Option<Group>,
    category: Option<usize>,
    text: String,
    /// It is open, and how far it has come up.
    open: bool,
    up: f32,
    /// Width of the column with the titles.
    column: i32,
    tile: i32,
    /// The entry that is being placed.
    chosen: Option<usize>,
}

/// The height of the menu.
const HEIGHT: f32 = 359.0;

impl EntityMenu {
    /// Builds it with all entries.
    pub fn new(ui: &mut Ui, t: &dyn MenuTexts, entries: Vec<Entry>, key: &str) -> Self {
        let s = ui.scale().scale;
        let canvas = ui.canvas();
        let (width, _) = ui.screen();
        let height = (HEIGHT * s) as i32;
        let at = Layout::abs(width as i32, height).anchor(Anchor::BottomRight);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
        let at = Layout::rel(0.15, 0.08)
            .anchor(Anchor::TopCenter)
            .pivot(Anchor::BottomCenter)
            .limits([0, 15], [i32::MAX; 2]);
        let style = StyleRef::Named("UIToggleButtonVertical");
        let toggle = ui.button(Some(frame), at, "", Alignment::CENTER, style);
        let tip = format!("{}\n{key}", t.game("EntityMenuToggleTooltip"));
        ui.set_tooltip(toggle, Some(tip));
        // Everything has its place in pixels: the icons of the categories at the right, the rest shares what they leave.
        let rim = (22.0 * s).max(14.0) as i32;
        let side = ((HEIGHT * 0.125 * s) as i32).max(30);
        let (top, gap) = ((14.0 * s) as i32, (8.0 * s).max(4.0) as i32);
        let inner = width as i32 - 2 * rim;
        let count = CATEGORIES.len() as i32 + 1;
        let icons = count * side + (count - 1) * gap;
        let icon = ui.custom(Some(frame), Layout::abs(side, side).offset(rim, top));
        let left = inner - icons - side - 4 * gap;
        let start = rim + side + gap;
        let text =
            |ui: &mut Ui, x: i32, w: i32, text: &str, align: Alignment, font: &'static str| {
                let at = Layout::abs(w, side).offset(x, top);
                let id = ui.text(Some(frame), at, text, align, StyleRef::Default);
                ui.set_text_options(id, Some(font), false, None);
                ui.set_auto_scale(id, true, false);
                id
            };
        let part = |share: f32| (left as f32 * share) as i32;
        let name = t.game("MapEntityCategory.All");
        let title = text(
            ui,
            start,
            part(0.42),
            &name,
            Alignment::CENTER_LEFT,
            "LargeFont",
        );
        let name = t.game("serverlog.filter");
        text(
            ui,
            start + part(0.42),
            part(0.18) - gap,
            &name,
            Alignment::CENTER_RIGHT,
            "SubHeadingFont",
        );
        let line = ui.style_height("GUITextBox").unwrap_or(30);
        let at = Layout::abs(part(0.4), line).offset(start + part(0.6), top + (side - line) / 2);
        let filter = ui.text_box(
            Some(frame),
            at,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.add_text_box_cross(filter);
        let all = std::iter::once(None).chain((0..CATEGORIES.len()).map(Some));
        let buttons = { all.enumerate() }
            .map(|(i, c)| {
                let name = c.map_or("All", |c| CATEGORIES[c]);
                let style = format!("CategoryButton.{name}");
                let x = rim + inner - icons + i as i32 * (side + gap);
                let at = Layout::abs(side, side).offset(x, top);
                let id = ui.button(
                    Some(frame),
                    at,
                    "",
                    Alignment::CENTER,
                    StyleRef::Named(&style),
                );
                let tip = c.map(|_| t.game(&format!("MapEntityCategory.{name}")));
                ui.set_tooltip(id, tip);
                (id, c)
            })
            .collect();
        let below = top + side + gap;
        let at = Layout::abs(inner * 4 / 5, 4)
            .anchor(Anchor::TopCenter)
            .offset(0, below);
        ui.frame(Some(frame), at, StyleRef::Named("HorizontalLine"));
        let from = below + gap + 4;
        let at = Layout::abs(inner, height - from - (12.0 * s).max(8.0) as i32).offset(rim, from);
        let list = ui.list_box(Some(frame), at, StyleRef::Default);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let mut menu = Self {
            entries,
            frame,
            toggle,
            icon,
            title,
            filter,
            buttons,
            list,
            groups: Vec::new(),
            flat: None,
            category: None,
            text: String::new(),
            open: true,
            up: 1.0,
            column: 0,
            tile: 1,
            chosen: None,
        };
        menu.group(ui, t);
        menu.show(ui, t);
        menu
    }

    /// The button over it that opens and closes it.
    #[must_use]
    pub fn toggle(&self) -> NodeId {
        self.toggle
    }

    /// The menu itself.
    #[must_use]
    pub fn frame(&self) -> NodeId {
        self.frame
    }

    /// The box with the filter.
    #[must_use]
    pub fn filter_box(&self) -> NodeId {
        self.filter
    }

    /// How much of the screen's height it takes now.
    #[must_use]
    pub fn height(&self, ui: &Ui) -> i32 {
        ui.screen().1 as i32 - ui.rect(self.frame).y
    }

    /// An entry by its number.
    #[must_use]
    pub fn entry(&self, number: usize) -> Option<&Entry> {
        self.entries.get(number)
    }

    /// The entry that is being placed; it is shown as chosen.
    pub fn set_chosen(&mut self, number: Option<usize>) {
        self.chosen = number;
    }

    /// Sorts the entries into groups (§5.2).
    fn group(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let s = ui.scale().scale;
        let mut widest = 0.0_f32;
        let mut groups: Vec<Group> = Vec::new();
        for (category, name) in CATEGORIES.iter().enumerate() {
            let shown = t.game(&format!("MapEntityCategory.{name}"));
            let first = groups.len();
            for (i, entry) in self.entries.iter().enumerate() {
                if entry.categories & (1 << category) == 0 {
                    continue;
                }
                let same = groups[first..].iter_mut().find(|g| {
                    let one = g.entries.first().map(|e| &self.entries[*e]);
                    one.is_some_and(|e| e.subcategory == entry.subcategory)
                });
                match same {
                    Some(group) => group.entries.push(i),
                    None => groups.push(Group {
                        category,
                        title: [shown.clone(), entry.subcategory_name.clone()],
                        entries: vec![i],
                        node: self.list,
                    }),
                }
            }
        }
        if let Some(font) = ui.font("SubHeadingFont") {
            let words = groups
                .iter()
                .flat_map(|g| &g.title)
                .flat_map(|t| t.split(' '));
            let words: Vec<String> = words.map(str::to_owned).collect();
            for word in words {
                widest = widest.max(size_of(ui, &font, &word).0);
            }
        }
        self.column = (widest + 50.0 * s) as i32;
        for group in &mut groups {
            group
                .entries
                .sort_by(|a, b| self.entries[*a].name.cmp(&self.entries[*b].name));
        }
        self.groups = groups;
    }

    /// Width of the part of the list with tiles, and tiles in a row.
    fn rows(&self, ui: &Ui) -> (i32, i32) {
        let s = ui.scale().scale;
        let width = ui.rect(ui.list_content(self.list)).w.max(1);
        let count = (width as f32 / (125.0 * s).max(60.0)).ceil().max(1.0) as i32;
        (width, count)
    }

    /// Puts what the category and the filter leave into the list (§5.3, §5.4).
    fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        for group in self.groups.iter_mut().chain(&mut self.flat) {
            if group.node != self.list {
                ui.remove(group.node);
                group.node = self.list;
            }
        }
        self.flat = None;
        let (width, count) = self.rows(ui);
        let wanted = self.text.to_lowercase();
        let content = ui.list_content(self.list);
        let pad = (10.0 * ui.scale().scale) as i32;
        if wanted.trim().is_empty() {
            self.tile = (width - self.column) / count;
            for group in &mut self.groups {
                if self.category.is_some_and(|c| c != group.category) {
                    continue;
                }
                let rows = (group.entries.len() as i32 + count - 1) / count;
                let height = (rows * self.tile).max(self.column / 2) + pad;
                group.node = ui.custom(Some(content), Layout::abs(width, height));
                ui.set_focusable(group.node, true);
            }
        } else {
            self.tile = width / count;
            let bit = self.category.map_or(u32::MAX, |c| 1 << c);
            let fits =
                |e: &Entry| e.categories & bit != 0 && e.name.to_lowercase().contains(&wanted);
            let all = self.entries.iter().enumerate();
            let mut entries: Vec<usize> = all.filter(|(_, e)| fits(e)).map(|(i, _)| i).collect();
            entries.sort_by(|a, b| self.entries[*a].name.cmp(&self.entries[*b].name));
            let rows = (entries.len() as i32 + count - 1) / count;
            let node = ui.custom(Some(content), Layout::abs(width, (rows * self.tile).max(1)));
            ui.set_focusable(node, true);
            self.flat = Some(Group {
                category: 0,
                title: Default::default(),
                entries,
                node,
            });
        }
        ui.set_list_scroll(self.list, 0.0);
        let name = self.category.map_or("All", |c| CATEGORIES[c]);
        ui.set_text(self.title, &t.game(&format!("MapEntityCategory.{name}")));
        for &(button, category) in &self.buttons {
            ui.set_selected(button, category == self.category);
        }
    }

    /// Opens a category; `None`: all.
    pub fn open_category(&mut self, ui: &mut Ui, t: &dyn MenuTexts, category: Option<usize>) {
        self.category = category;
        self.show(ui, t);
    }

    /// Opens or closes it.
    pub fn set_open(&mut self, ui: &mut Ui, open: bool) {
        self.open = open;
        ui.set_flip_vertical(self.toggle, !open);
    }

    /// Whether it is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The entry at a point of the screen.
    fn entry_at(&self, ui: &Ui, [x, y]: [f32; 2]) -> Option<(usize, Rect)> {
        let on = ui.mouse_on()?;
        let group = { self.groups.iter().chain(&self.flat) }.find(|g| g.node == on)?;
        let area = self.tiles(ui, group);
        let (column, row) = (x as i32 - area.x, y as i32 - area.y);
        if column < 0 || row < 0 || self.tile <= 0 {
            return None;
        }
        let in_row = (area.w / self.tile).max(1);
        let (column, row) = (column / self.tile, row / self.tile);
        let place = (row * in_row + column) as usize;
        let entry = group.entries.get(place).filter(|_| column < in_row)?;
        let rect = Rect {
            x: area.x + column * self.tile,
            y: area.y + row * self.tile,
            w: self.tile,
            h: self.tile,
        };
        Some((*entry, rect))
    }

    /// The part of a group's rectangle that has the tiles.
    fn tiles(&self, ui: &Ui, group: &Group) -> Rect {
        let r = ui.rect(group.node);
        let flat = self.flat.as_ref().is_some_and(|f| f.node == group.node);
        let column = if flat { 0 } else { self.column };
        Rect {
            x: r.x + column,
            w: r.w - column,
            ..r
        }
    }

    /// One frame. `default_mode`: placing is possible, so it may be up. The chosen entry.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
        default_mode: bool,
        dt: f32,
    ) -> Option<usize> {
        let mut chosen = None;
        for event in events {
            match event {
                UiEvent::Clicked(id) if *id == self.toggle => {
                    let open = !self.open;
                    self.set_open(ui, open);
                }
                UiEvent::Clicked(id) if Some(*id) == ui.text_box_cross(self.filter) => {
                    ui.set_text_box_text(self.filter, "");
                    self.text.clear();
                    self.show(ui, t);
                }
                UiEvent::Clicked(id) => {
                    if let Some((_, category)) = self.buttons.iter().find(|(b, _)| b == id) {
                        self.open_category(ui, t, *category);
                    }
                }
                UiEvent::TextChanged(id) if *id == self.filter => {
                    self.text = ui.text_box_text(self.filter);
                    self.show(ui, t);
                }
                UiEvent::SecondaryClicked(Some(on)) if self.is_filter(ui, *on) => {
                    ui.set_text_box_text(self.filter, "");
                    self.text.clear();
                    self.show(ui, t);
                }
                UiEvent::MouseClicked { on, .. } => {
                    if !on.is_some_and(|on| self.is_filter(ui, on))
                        && ui.keyboard_focus() == Some(self.filter)
                    {
                        ui.release_focus();
                    }
                    if let Some((entry, _)) = self.entry_at(ui, ui.mouse_pos()) {
                        chosen = Some(entry);
                    }
                }
                _ => {}
            }
        }
        if chosen.is_some() {
            ui.push_sound(UiSound::PickItem);
        }
        let up = self.open && default_mode;
        let step = dt * 5.0;
        self.up = (self.up + if up { step } else { -step }).clamp(0.0, 1.0);
        let height = ui.rect(self.frame).h;
        let down = (height - 10) as f32 * (1.0 - self.up);
        ui.set_screen_offset(self.frame, [0, down as i32]);
        chosen
    }

    fn is_filter(&self, ui: &Ui, on: NodeId) -> bool {
        let mut at = Some(on);
        while let Some(id) = at {
            if id == self.filter {
                return true;
            }
            at = ui.node_parent(id);
        }
        false
    }

    /// Draws a group's part of the list; `false`: it is none of the menu's.
    pub fn draw_part(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList) -> bool {
        if id == self.icon {
            let name = self.category.map_or("All", |c| CATEGORIES[c]);
            let (rect, style) = (ui.rect(id), format!("CategoryButton.{name}"));
            draw_style(ui, list, &style, rect, Color::WHITE, State::None);
            return true;
        }
        let Some(group) = { self.groups.iter().chain(&self.flat) }.find(|g| g.node == id) else {
            return false;
        };
        let window = ui.rect(self.list);
        let (whole, area) = (ui.rect(id), self.tiles(ui, group));
        if whole.y > window.y + window.h || whole.y + whole.h < window.y {
            return true;
        }
        let pad = (10.0 * ui.scale().scale) as i32;
        if area.x > whole.x {
            draw_title(
                ui,
                list,
                &group.title,
                [whole.x + pad, whole.y + pad],
                area.x - whole.x - pad,
            );
        }
        let hovered = self.entry_at(ui, ui.mouse_pos()).map(|(e, _)| e);
        let in_row = (area.w / self.tile.max(1)).max(1);
        for (i, entry) in group.entries.iter().enumerate() {
            let rect = Rect {
                x: area.x + i as i32 % in_row * self.tile,
                y: area.y + i as i32 / in_row * self.tile,
                w: self.tile,
                h: self.tile,
            };
            if rect.y > window.y + window.h || rect.y + rect.h < window.y {
                continue;
            }
            let state = if self.chosen == Some(*entry) {
                State::Selected
            } else if hovered == Some(*entry) {
                State::Hover
            } else {
                State::None
            };
            draw_tile(ui, list, &self.entries[*entry], rect, state);
        }
        true
    }

    /// The name and the description of the entry under the mouse.
    pub fn draw_tip(&self, ui: &mut Ui, list: &mut UiDrawList) {
        let Some((entry, rect)) = self.entry_at(ui, ui.mouse_pos()) else {
            return;
        };
        let entry = &self.entries[entry];
        let mut tip = entry.name.clone();
        if !entry.description.is_empty() {
            tip = format!("{tip}\n{}", entry.description);
        }
        if let Some((package, _)) = &entry.package {
            tip = format!("{tip}\n{package}");
        }
        ui.draw_tooltip_at(list, rect, &tip, TooltipPlacement::BelowCenter);
    }
}

fn size_of(ui: &mut Ui, font: &ResolvedFont, text: &str) -> (f32, f32) {
    ui.text_renderer().measure(font, text).unwrap_or_default()
}

/// Draws the sprites a style has for a state.
pub(super) fn draw_style(
    ui: &mut Ui,
    list: &mut UiDrawList,
    style: &str,
    rect: Rect,
    color: Color,
    state: State,
) {
    let res = ui.resources().clone();
    let slice = ui.scale().slice_scale;
    let Some(style) = res.styles.style(style) else {
        return;
    };
    let state = if style.has_sprites_for(state) {
        state
    } else {
        State::None
    };
    for sprite in style.sprites_for(state) {
        draw_ui_sprite(
            list,
            sprite,
            rect,
            color,
            &res.language,
            slice,
            ui.textures(),
        );
    }
}

/// The category and the subcategory of a group, word by word below each other where they are too long.
fn draw_title(ui: &mut Ui, list: &mut UiDrawList, title: &[String; 2], at: [i32; 2], width: i32) {
    let [category, subcategory] = title;
    let lines = if subcategory.is_empty() {
        vec![("SubHeadingFont", category)]
    } else {
        vec![("Font", category), ("SubHeadingFont", subcategory)]
    };
    let color = Color::rgba(228, 217, 167, 255).to_f32();
    let mut y = at[1] as f32;
    for (slot, text) in lines {
        let Some(font) = ui.font(slot) else { continue };
        let mut line = String::new();
        let mut rows = Vec::new();
        for word in text.split(' ') {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if size_of(ui, &font, &longer).0 > width as f32 && !line.is_empty() {
                rows.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = longer;
            }
        }
        rows.push(line);
        for row in rows {
            let height = size_of(ui, &font, &row).1;
            list.text(Arc::clone(&font), row, [at[0] as f32, y], color);
            y += height;
        }
        y += 4.0;
    }
}

fn draw_tile(ui: &mut Ui, list: &mut UiDrawList, entry: &Entry, rect: Rect, state: State) {
    let color = entry.package.as_ref().map_or(Color::WHITE, |(_, c)| *c);
    draw_style(ui, list, "GUITextBox", rect, color, state);
    let inner = [rect.w * 8 / 10, rect.h * 8 / 10];
    let corner = [
        rect.x + (rect.w - inner[0]) / 2,
        rect.y + (rect.h - inner[1]) / 2,
    ];
    let fade = if entry.legacy { 0.6 } else { 1.0 };
    let mut name_at = corner[1] as f32 + inner[1] as f32 * 0.4;
    if let Some(icon) = &entry.icon {
        let place = [inner[0] as f32, inner[1] as f32 * 0.8];
        name_at = corner[1] as f32 + place[1] + 2.0;
        let whole = ui.textures().get(&icon.texture);
        let mut source = icon.source;
        if (source[2] == 0.0 || source[3] == 0.0)
            && let Some([w, h]) = whole
        {
            source = [0.0, 0.0, w as f32, h as f32];
        }
        if source[2] > 0.0 && source[3] > 0.0 {
            let scale = (place[0] / source[2]).min(place[1] / source[3]).min(1.5);
            let size = [source[2] * scale, source[3] * scale];
            let dst = [
                corner[0] as f32 + (place[0] - size[0]) / 2.0,
                corner[1] as f32 + (place[1] - size[1]) / 2.0,
                size[0],
                size[1],
            ];
            let color = icon.color.scale(fade).to_f32();
            let texture = TextureKey::File(Arc::clone(&icon.texture));
            list.quad(texture, dst, Some(source), color);
        }
    }
    if !entry.picture.is_empty() {
        let side = (inner[0] as f32).min(inner[1] as f32 * 0.75);
        let origin = [
            corner[0] as f32 + (inner[0] as f32 - side) / 2.0,
            corner[1] as f32,
        ];
        name_at = corner[1] as f32 + inner[1] as f32 * 0.8 + 2.0;
        for (icon, [x, y, w, h]) in &entry.picture {
            let dst = [
                origin[0] + x * side,
                origin[1] + y * side,
                w * side,
                h * side,
            ];
            let whole = icon.source[2] <= 0.0 || icon.source[3] <= 0.0;
            let texture = TextureKey::File(Arc::clone(&icon.texture));
            let source = (!whole).then_some(icon.source);
            list.quad(texture, dst, source, icon.color.to_f32());
        }
    }
    let Some(font) = ui.font("SmallFont") else {
        return;
    };
    let mut measure = |text: &str| size_of(ui, &font, text).0;
    let name = limit_string(&entry.name, inner[0] as f32, &mut measure);
    let width = measure(&name);
    let at = [corner[0] as f32 + (inner[0] as f32 - width) / 2.0, name_at];
    list.text(
        font,
        name,
        at.map(f32::round),
        Color::rgba(228, 217, 167, 255).scale(fade).to_f32(),
    );
}
