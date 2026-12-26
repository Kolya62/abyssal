// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The dialogs that open and save submarines.
//! Rules: `docs/specs/sub-editor/05-sub-info-and-load.md` §3 to §7, §10 to §15.

use std::path::Path;
use std::sync::Arc;

use super::form::{Form, Row, TextArea};
use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// A submarine that can be opened.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenRow {
    /// The title it stands under: the kind of submarine.
    pub kind: String,
    /// Its name.
    pub name: String,
    /// Its class, at the right.
    pub class: String,
    /// The tip: where it is.
    pub tip: String,
    /// The colour of its name.
    pub color: Color,
    /// It can be deleted; or why not.
    pub delete: Result<(), String>,
}

/// What came of the dialog for opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAnswer {
    /// It was closed.
    Closed,
    /// Open this one.
    Open(usize),
    /// Open an autosave.
    AutoSave(usize),
    /// Delete this one.
    Delete(usize),
}

/// The dialog for opening.
#[derive(Debug)]
pub struct OpenDialog {
    root: NodeId,
    outside: NodeId,
    delete: NodeId,
    saves: NodeId,
    search: NodeId,
    hint: NodeId,
    list: NodeId,
    cancel: NodeId,
    load: NodeId,
    /// The rows of the list; without a number: titles.
    rows: Vec<(NodeId, Option<usize>)>,
    all: Vec<OpenRow>,
}

fn blocker(ui: &mut Ui) -> NodeId {
    let canvas = ui.canvas();
    let wide = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
    let at = Layout::rel(wide, 1.0).anchor(Anchor::Center);
    ui.frame(Some(canvas), at, StyleRef::Named("GUIBackgroundBlocker"))
}

impl OpenDialog {
    /// Builds it. `saves`: the names and times of autosaves, the newest first.
    pub fn new(ui: &mut Ui, t: &dyn MenuTexts, all: Vec<OpenRow>, saves: &[String]) -> Self {
        let root = blocker(ui);
        let at = Layout::rel(1.0, 1.0).anchor(Anchor::Center);
        let outside = ui.button(Some(root), at, "", Alignment::CENTER, StyleRef::None);
        ui.set_state_colors(outside, [Color::TRANSPARENT; 5]);
        let at = Layout::rel(0.53, 0.75)
            .basis(ScaleBasis::Smallest)
            .anchor(Anchor::Center)
            .limits([350, 500], [i32::MAX; 2]);
        let inner = ui.frame(Some(root), at, StyleRef::Default);
        ui.recompute();
        let r = ui.rect(inner);
        let (w, h) = ((r.w as f32 * 0.9) as i32, (r.h as f32 * 0.92) as i32);
        let line = ui.style_height("GUIButton").unwrap_or(37);
        let gap = line / 4;
        let (x, mut y) = ((r.w - w) / 2, (r.h - h) / 2);
        let mut place = |high: i32| {
            let at = Layout::abs(w, high).offset(x, y);
            y += high + gap;
            at
        };
        let delete = ui.button(
            Some(inner),
            place(line),
            &t.game("Delete"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(delete, false);
        let high_of = |ui: &Ui, style: &str| ui.style_height(style).unwrap_or(30);
        let (drop, search_line) = (high_of(ui, "GUIDropDown"), high_of(ui, "GUITextBox"));
        // The hint only where the game has one.
        if let Some(tip) = t
            .game_opt("DragAndDropSubmarineTip")
            .filter(|t| !t.trim().is_empty())
        {
            let tip = ui.text(
                Some(inner),
                place(line),
                &tip,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(tip, Some("SmallFont"), true, None);
            ui.set_auto_scale(tip, false, true);
        }
        let saves_box = ui.drop_down(Some(inner), place(drop), saves, None, StyleRef::Default);
        if let Some((button, _)) = ui.drop_down_parts(saves_box) {
            ui.set_text(button, &t.game("LoadAutoSave"));
        }
        ui.set_enabled(saves_box, !saves.is_empty());
        let at = place(search_line);
        let search = ui.text_box(
            Some(inner),
            at,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.add_text_box_cross(search);
        let at = Layout::rel(0.8, 1.0).offset(8, 0);
        let hint = ui.text(
            Some(search),
            at,
            &t.game("serverlog.filter"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_color(hint, Color::rgba(114, 108, 84, 127));
        ui.set_focusable(hint, false);
        // The list has what is left above the two buttons.
        let used = place(0).offsets.absolute[1];
        let high = (r.h - h) / 2 + h - line - gap - used + gap;
        let high = high - gap;
        let list = ui.list_box(
            Some(inner),
            Layout::abs(w, high).offset(x, used),
            StyleRef::Default,
        );
        ui.set_list_scroll_always(list, true);
        let half = (w - gap * 3) / 2;
        let at = Layout::abs(half, line).offset(x, r.h - (r.h - h) / 2 - line);
        let cancel = ui.button(
            Some(inner),
            at,
            &t.game("Cancel"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let at = Layout::abs(half, line).offset(x + w - half, r.h - (r.h - h) / 2 - line);
        let load = ui.button(
            Some(inner),
            at,
            &t.game("Load"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(load, false);
        ui.recompute();
        let content = ui.list_content(list);
        let width = ui.rect(content).w;
        let mut rows = Vec::new();
        let mut kind = None;
        for (i, row) in all.iter().enumerate() {
            if kind != Some(&row.kind) {
                kind = Some(&row.kind);
                let at = Layout::abs(width, (line as f32 * 1.2) as i32);
                let id = ui.text(
                    Some(content),
                    at,
                    &row.kind,
                    Alignment::CENTER,
                    StyleRef::Named("ListBoxElement"),
                );
                ui.set_text_options(id, Some("LargeFont"), false, None);
                ui.set_auto_scale(id, true, false);
                ui.set_focusable(id, false);
                rows.push((id, None));
            }
            let id = ui.button(
                Some(content),
                Layout::abs(width, line),
                "",
                Alignment::CENTER,
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_tooltip(id, Some(row.tip.clone()));
            let tag = (width as f32 * 0.32) as i32;
            for (at, text, align, font, color) in [
                (
                    Layout::abs(width - tag - 8, line).offset(4, 0),
                    &row.name,
                    Alignment::CENTER_LEFT,
                    "Font",
                    row.color,
                ),
                (
                    Layout::abs(tag, line)
                        .anchor(Anchor::CenterRight)
                        .offset(4, 0),
                    &row.class,
                    Alignment::CENTER_RIGHT,
                    "SmallFont",
                    row.color.scale(0.8),
                ),
            ] {
                let words = ui.text(Some(id), at, "", align, StyleRef::Default);
                ui.set_text_options(words, Some(font), false, None);
                ui.set_text_color(words, color);
                ui.set_focusable(words, false);
                ui.recompute();
                ui.set_text_truncated(words, text);
            }
            rows.push((id, Some(i)));
        }
        Self {
            root,
            outside,
            delete,
            saves: saves_box,
            search,
            hint,
            list,
            cancel,
            load,
            rows,
            all,
        }
    }

    fn chosen(&self, ui: &Ui) -> Option<usize> {
        let id = *ui.list_selection(self.list).first()?;
        self.rows.iter().find(|(r, _)| *r == id)?.1
    }

    /// One frame.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent]) -> Option<OpenAnswer> {
        ui.set_visible(
            self.hint,
            ui.keyboard_focus() != Some(self.search) && ui.text_box_text(self.search).is_empty(),
        );
        for event in events {
            match *event {
                UiEvent::Clicked(id) if id == self.cancel || id == self.outside => {
                    return Some(OpenAnswer::Closed);
                }
                UiEvent::SecondaryClicked(_) => return Some(OpenAnswer::Closed),
                UiEvent::Clicked(id) if id == self.load => {
                    return self.chosen(ui).map(OpenAnswer::Open);
                }
                UiEvent::Clicked(id) if id == self.delete => {
                    return self.chosen(ui).map(OpenAnswer::Delete);
                }
                UiEvent::Clicked(id) if Some(id) == ui.text_box_cross(self.search) => {
                    ui.set_text_box_text(self.search, "");
                    self.filter(ui);
                }
                UiEvent::Chosen(id, i) if id == self.saves => return Some(OpenAnswer::AutoSave(i)),
                UiEvent::TextChanged(id) if id == self.search => self.filter(ui),
                UiEvent::SelectionChanged(id) if id == self.list => {
                    let chosen = self.chosen(ui).map(|i| self.all[i].delete.clone());
                    ui.set_enabled(self.load, chosen.is_some());
                    ui.set_enabled(self.delete, matches!(chosen, Some(Ok(()))));
                    let why = chosen.and_then(Result::err).filter(|w| !w.is_empty());
                    ui.set_tooltip(self.delete, why);
                }
                UiEvent::MouseClicked {
                    on: Some(on),
                    double: true,
                } => {
                    let row = self.rows.iter().find(|(r, _)| *r == on);
                    if let Some((_, Some(i))) = row {
                        return Some(OpenAnswer::Open(*i));
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn filter(&self, ui: &mut Ui) {
        let wanted = ui.text_box_text(self.search).to_lowercase();
        let mut any = false;
        for (id, row) in self.rows.iter().rev() {
            let shown = match row {
                Some(i) => {
                    let fits = self.all[*i].name.to_lowercase().contains(&wanted);
                    any |= fits;
                    fits
                }
                // A title stands over at least one.
                None => std::mem::take(&mut any),
            };
            ui.set_visible(*id, shown);
        }
        ui.set_list_scroll(self.list, 0.0);
    }

    /// Takes it off the screen.
    pub fn close(self, ui: &mut Ui) {
        ui.remove(self.root);
    }
}

/// What the dialog for saving shows.
#[derive(Debug, Clone, Default)]
pub struct SaveModel {
    /// The submarine's name.
    pub name: String,
    /// Its description.
    pub description: String,
    /// The rows for its kind.
    pub rows: Vec<Row>,
    /// Packages it can go into, the preferred one first; the first of all: a new one if `fresh`.
    pub packages: Vec<String>,
    /// Packages it may need, and whether it says so.
    pub needs: Vec<(String, bool)>,
    /// It can have a picture.
    pub picture: bool,
}

/// What came of the dialog for saving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveAnswer {
    /// It was closed.
    Closed,
    /// Save under this name into this package.
    Save(String, usize),
    /// A row has another value.
    Changed(usize, String),
    /// The description is another.
    Description(String),
    /// A package is needed or not.
    Needs(usize, bool),
    /// Make a picture of the submarine.
    Picture,
    /// Find out which packages it needs.
    Detect,
}

/// The dialog for saving.
#[derive(Debug)]
pub struct SaveDialog {
    root: NodeId,
    name: NodeId,
    count: [NodeId; 2],
    description: TextArea,
    /// The rows for the kind of submarine.
    pub form: Form,
    picture: NodeId,
    create: NodeId,
    tabs: [NodeId; 2],
    lists: [NodeId; 2],
    packages: Vec<NodeId>,
    chosen: usize,
    needs: Vec<NodeId>,
    detect: NodeId,
    cancel: NodeId,
    save: NodeId,
    /// The picture of the submarine.
    pub image: Option<(TextureKey, [u32; 2])>,
}

/// The longest name and description.
const NAME: usize = 30;
const DESCRIPTION: usize = 500;

impl SaveDialog {
    /// Builds it.
    pub fn new(ui: &mut Ui, t: &dyn MenuTexts, model: &SaveModel) -> Self {
        let root = blocker(ui);
        let at = Layout::rel(0.6, 0.8)
            .anchor(Anchor::Center)
            .limits([750, 560], [i32::MAX; 2]);
        let inner = ui.frame(Some(root), at, StyleRef::Default);
        ui.recompute();
        let r = ui.rect(inner);
        let (w, h) = ((r.w as f32 * 0.95) as i32, (r.h as f32 * 0.93) as i32);
        let (x, y) = ((r.w - w) / 2, (r.h - h) / 2);
        let line = ui.style_height("GUITextBox").unwrap_or(30);
        let button = ui.style_height("GUIButton").unwrap_or(37);
        let gap = (line / 5).max(4);
        let left = (w as f32 * 0.56) as i32;
        let (right, right_x) = (w - left - gap * 4, x + left + gap * 4);
        let heading = |ui: &mut Ui, text: &str, x: i32, y: i32, w: i32| {
            let id = ui.text(
                Some(inner),
                Layout::abs(w, line).offset(x, y),
                text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(id, true, false);
            id
        };
        // The left half: name, description, the rows of the kind.
        let count = [y, y + 2 * line + gap].map(|y| {
            let at = Layout::abs(left / 3, line).offset(x + left - left / 3, y);
            ui.text(
                Some(inner),
                at,
                "",
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            )
        });
        heading(ui, &t.game("SaveSubDialogName"), x, y, left * 2 / 3 - 4);
        let at = Layout::abs(left, line).offset(x, y + line);
        let name = ui.text_box(
            Some(inner),
            at,
            &model.name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(NAME));
        heading(
            ui,
            &t.game("SaveSubDialogDescription"),
            x,
            y + 2 * line + gap,
            left * 2 / 3 - 4,
        );
        let top = y + 3 * line + gap;
        let words = (h as f32 * 0.2) as i32;
        let at = Layout::abs(left, words).offset(x, top);
        let description = TextArea::new(ui, inner, at, &model.description, DESCRIPTION);
        let top = top + words + gap;
        let bottom = y + h - button - gap * 2;
        let at = Layout::abs(left, bottom - top).offset(x, top);
        let list = ui.list_box(Some(inner), at, StyleRef::Named("InnerFrame"));
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let content = ui.list_content(list);
        let width = ui.rect(content).w;
        let form = Form::new(ui, content, width, model.rows.clone());
        // The right half: the picture, where it goes and what it needs.
        heading(ui, &t.game("SubPreviewImage"), right_x, y, right);
        let high = ((right as f32 * 368.0 / 640.0) as i32).min((h as f32 * 0.38) as i32);
        let at = Layout::abs(right, high).offset(right_x, y + line);
        let picture = ui.custom(Some(inner), at);
        let mut y2 = y + line + high + gap;
        let small = ui.style_height("GUIButtonSmall").unwrap_or(20);
        let at = Layout::abs(right, small).offset(right_x, y2);
        let style = StyleRef::Named("GUIButtonSmall");
        let create = ui.button(
            Some(inner),
            at,
            &t.game("SubPreviewImageCreate"),
            Alignment::CENTER,
            style,
        );
        ui.set_enabled(create, model.picture);
        y2 += small + gap;
        let half = right / 2;
        let tabs =
            [("SaveToLocalPackage", 0), ("RequiredContentPackages", half)].map(|(key, dx)| {
                let at = Layout::abs(half, (line as f32 * 1.4) as i32).offset(right_x + dx, y2);
                let id = ui.button(
                    Some(inner),
                    at,
                    &t.game(key),
                    Alignment::CENTER,
                    StyleRef::Named("GUITabButton"),
                );
                ui.set_text_options(id, Some("SmallFont"), true, None);
                ui.set_auto_scale(id, false, true);
                id
            });
        y2 += (line as f32 * 1.4) as i32;
        let lists = [0, 1].map(|i| {
            let high = bottom - y2 - if i == 0 { 0 } else { small + gap };
            let at = Layout::abs(right, high).offset(right_x, y2);
            ui.list_box(Some(inner), at, StyleRef::Default)
        });
        let at = Layout::abs(right, small).offset(right_x, bottom - small);
        let detect = ui.button(
            Some(inner),
            at,
            &t.game("AutoDetectRequiredPackages"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.recompute();
        let content = ui.list_content(lists[0]);
        let width = ui.rect(content).w;
        let mut packages = Vec::new();
        for package in &model.packages {
            let at = Layout::abs(width, line);
            let id = ui.button(
                Some(content),
                at,
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Named("ListBoxElement"),
            );
            ui.recompute();
            ui.set_text_truncated(id, package);
            ui.set_tooltip(id, Some(package.clone()));
            packages.push(id);
        }
        let content = ui.list_content(lists[1]);
        let mut needs = Vec::new();
        for (package, on) in &model.needs {
            let id = ui.tick_box(
                Some(content),
                Layout::abs(width, line),
                package,
                StyleRef::Default,
            );
            if let Some(label) = ui.tick_box_label(id) {
                ui.set_text_options(label, Some("SmallFont"), false, None);
                ui.set_auto_scale(label, true, false);
            }
            ui.set_ticked(id, *on);
            needs.push(id);
        }
        let third = (w as f32 * 0.3) as i32;
        let at = Layout::abs(third, button).offset(x, y + h - button);
        let cancel = ui.button(
            Some(inner),
            at,
            &t.game("Cancel"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let at = Layout::abs(third, button).offset(x + w - third, y + h - button);
        let label = t
            .game_opt("SaveSubButton")
            .unwrap_or_else(|| t.game("save"));
        let save = ui.button(
            Some(inner),
            at,
            &label,
            Alignment::CENTER,
            StyleRef::Default,
        );
        let dialog = Self {
            root,
            name,
            count,
            description,
            form,
            picture,
            create,
            tabs,
            lists,
            packages,
            chosen: 0,
            needs,
            detect,
            cancel,
            save,
            image: None,
        };
        dialog.show_tab(ui, 0);
        dialog.show_counts(ui);
        if let Some(first) = dialog.packages.first() {
            ui.set_list_selection(dialog.lists[0], &[*first]);
        }
        dialog
    }

    fn show_tab(&self, ui: &mut Ui, tab: usize) {
        for i in 0..2 {
            ui.set_selected(self.tabs[i], i == tab);
            ui.set_visible(self.lists[i], i == tab);
        }
        ui.set_visible(self.detect, tab == 1);
    }

    fn show_counts(&self, ui: &mut Ui) {
        for (count, (of, most)) in self
            .count
            .iter()
            .zip([(self.name, NAME), (self.description.field, DESCRIPTION)])
        {
            let length = ui.text_box_text(of).chars().count();
            ui.set_text(*count, &format!("{length} / {most}"));
        }
    }

    /// Ticks the packages that are needed.
    pub fn set_needs(&self, ui: &mut Ui, on: &[bool]) {
        for (id, on) in self.needs.iter().zip(on) {
            ui.set_ticked(*id, *on);
        }
    }

    /// The name is missing: its box says so.
    pub fn refuse_name(&self, ui: &mut Ui) {
        ui.flash(self.name, Some(Color::rgba(243, 86, 86, 255)));
    }

    /// One frame.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> Vec<SaveAnswer> {
        let changed = self.form.update(ui, events, dt);
        let mut out: Vec<SaveAnswer> = changed
            .into_iter()
            .map(|(i, v)| SaveAnswer::Changed(i, v))
            .collect();
        for event in events {
            match *event {
                UiEvent::Clicked(id) if id == self.cancel => out.push(SaveAnswer::Closed),
                UiEvent::SecondaryClicked(_) if !self.form.is_open() => {
                    out.push(SaveAnswer::Closed)
                }
                UiEvent::Clicked(id) if id == self.save => {
                    out.push(SaveAnswer::Save(ui.text_box_text(self.name), self.chosen));
                }
                UiEvent::Clicked(id) if id == self.create => out.push(SaveAnswer::Picture),
                UiEvent::Clicked(id) if id == self.detect => out.push(SaveAnswer::Detect),
                UiEvent::Clicked(id) => {
                    if let Some(tab) = self.tabs.iter().position(|t| *t == id) {
                        self.show_tab(ui, tab);
                    }
                }
                UiEvent::SelectionChanged(id) if id == self.lists[0] => {
                    let chosen = ui.list_selection(id);
                    let place = self.packages.iter().position(|p| chosen.contains(p));
                    self.chosen = place.unwrap_or(self.chosen);
                }
                UiEvent::Toggled(id, on) => {
                    let need = self.needs.iter().position(|n| *n == id);
                    out.extend(need.map(|i| SaveAnswer::Needs(i, on)));
                }
                UiEvent::TextChanged(id) if id == self.name => self.show_counts(ui),
                UiEvent::TextChanged(id) if id == self.description.field => {
                    self.description.grow(ui);
                    self.show_counts(ui);
                    out.push(SaveAnswer::Description(ui.text_box_text(id)));
                }
                _ => {}
            }
        }
        out
    }

    /// Draws the picture; whether the part is this dialog's.
    pub fn draw_part(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) -> bool {
        if id != self.picture {
            return false;
        }
        let r: Rect = ui.rect(id);
        list.rect(r.to_f32(), [0.0, 0.0, 0.0, 1.0]);
        if let Some((texture, [w, h])) = &self.image {
            let (w, h) = (*w as f32, *h as f32);
            let scale = (r.w as f32 / w).min(r.h as f32 / h);
            let size = [w * scale, h * scale];
            let at = [
                r.x as f32 + (r.w as f32 - size[0]) / 2.0,
                r.y as f32 + (r.h as f32 - size[1]) / 2.0,
            ];
            list.quad(
                texture.clone(),
                [at[0], at[1], size[0], size[1]],
                None,
                [1.0; 4],
            );
        }
        true
    }

    /// Takes it off the screen.
    pub fn close(mut self, ui: &mut Ui) {
        self.form.close(ui);
        ui.remove(self.root);
    }
}

/// A picture file as the interface draws it.
#[must_use]
pub fn file_image(path: &Path, size: [u32; 2]) -> (TextureKey, [u32; 2]) {
    (TextureKey::File(Arc::from(path)), size)
}
