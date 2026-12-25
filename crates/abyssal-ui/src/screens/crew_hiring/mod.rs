// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hiring window of an outpost's personnel manager: candidates with
//! their sorting, pending hires and their price, the crew, the preview
//! beside the row under the mouse, the questions before firing, the
//! nickname dialog.
//!
//! Rules: `docs/specs/campaign-ui/02-crew-hiring.md`.

mod buttons;
mod model;
#[cfg(test)]
mod tests;

pub use model::{HiringAction, HiringModel, List, Person, Replacing, SkillLine};

use abyssal_core::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_core::dotnet_sort::introsort_by;

use crate::color::Color;
use crate::hud::character::paint::icon_fit;
use crate::input::InputEvent;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::{CrewArt, HeadPainter, sanitize_name};
use crate::screens::service_window::{
    ServiceWindow, balance, currency, glow, heading, make_room_for_bar, panel_width, same_scale,
};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};
use crate::{CursorKind, UiDrawList};

// Matches original behaviour: `02-crew-hiring.md` §2.3, §2.4, §5.7.
const ROW_HEIGHT: f32 = 55.0;
const PREVIEW: [i32; 2] = [300, 350];
const PREVIEW_GAP: i32 = 5;
const DIALOG_MAX: [i32; 2] = [400, 300];
const NAME_LENGTH: usize = 32;
/// Text of a row that cannot be paid, after a reputation change.
const DIMMED: f32 = 0.6;

/// Order of the candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    /// By job, then name.
    #[default]
    Job,
    /// By the shown skill, lowest first.
    SkillAsc,
    /// By the shown skill, highest first.
    SkillDesc,
    /// By salary, lowest first.
    PriceAsc,
    /// By salary, highest first.
    PriceDesc,
}

impl SortMode {
    const ALL: [(Self, &str); 5] = [
        (Self::Job, "sortingmethod.JobAsc"),
        (Self::SkillAsc, "sortingmethod.SkillAsc"),
        (Self::SkillDesc, "sortingmethod.SkillDesc"),
        (Self::PriceAsc, "sortingmethod.PriceAsc"),
        (Self::PriceDesc, "sortingmethod.PriceDesc"),
    ];
}

/// Sorts people for a list (§4). People the player may not hire yet come
/// last whatever the order, and after them those on the reserve bench.
fn sorted(people: &[Person], mode: SortMode) -> Vec<&Person> {
    let mut v: Vec<&Person> = people.iter().collect();
    introsort_by(&mut v, |a, b| a.name.cmp(&b.name) as i32);
    match mode {
        SortMode::Job => introsort_by(&mut v, |a, b| a.job.cmp(&b.job) as i32),
        SortMode::PriceAsc | SortMode::PriceDesc => {
            introsort_by(&mut v, |a, b| a.salary.cmp(&b.salary) as i32);
        }
        SortMode::SkillAsc | SortMode::SkillDesc => introsort_by(&mut v, |a, b| {
            let level = |p: &Person| p.skill.unwrap_or(0.0);
            level(a).total_cmp(&level(b)) as i32
        }),
    }
    if matches!(mode, SortMode::SkillDesc | SortMode::PriceDesc) {
        v.reverse();
    }
    introsort_by(&mut v, |a, b| b.trusted.cmp(&a.trusted) as i32);
    introsort_by(&mut v, |a, b| a.bench.cmp(&b.bench) as i32);
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Add,
    AddToBench,
    Bench,
    TakeOver,
    Remove,
    Fire,
    Name,
}

/// Something drawn by hand.
#[derive(Debug, Clone)]
enum Picture {
    Head(abyssal_content::characters::appearance::HeadChoice),
    Icon(crate::hud::inventory::Icon, Color),
}

#[derive(Debug, Clone)]
struct Row {
    list: List,
    id: usize,
    frame: NodeId,
    button: NodeId,
    /// The one about the reserve bench.
    bench: Option<NodeId>,
}

#[derive(Debug, Default)]
struct Built {
    tab: Option<NodeId>,
    /// The panels beside which the preview opens.
    panels: Option<[NodeId; 2]>,
    sort: Option<NodeId>,
    lists: Vec<NodeId>,
    rows: Vec<Row>,
    controls: HashMap<NodeId, (Control, List, usize)>,
    pictures: HashMap<NodeId, Picture>,
    validate: Option<NodeId>,
    clear: Option<NodeId>,
}

#[derive(Debug)]
struct NameDialog {
    root: NodeId,
    text: NodeId,
    confirm: NodeId,
    cancel: NodeId,
    who: (List, usize),
}

/// The hiring window.
#[derive(Debug)]
pub struct HiringScreen {
    window: ServiceWindow,
    heads: HeadPainter,
    built: Built,
    revision: Option<u64>,
    sort: SortMode,
    /// The open preview: whose row it belongs to.
    preview: Option<(List, usize, NodeId)>,
    /// Asking whether to fire somebody, or telling about new members.
    question: Option<(MessageBox, Option<usize>)>,
    /// The texts about the last new members.
    joined: Vec<&'static str>,
    dialog: Option<NameDialog>,
    /// Rows whose text is dimmed (§5.3), and the change seen last.
    dimmed: HashSet<usize>,
    reputation_changes: u64,
}

impl HiringScreen {
    /// A closed window; `art` draws the portraits.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        art: Option<Arc<CrewArt>>,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            window: ServiceWindow::new(res, screen)?,
            heads: HeadPainter::new(art, 1),
            built: Built::default(),
            revision: None,
            sort: SortMode::default(),
            preview: None,
            question: None,
            joined: Vec::new(),
            dialog: None,
            dimmed: HashSet::default(),
            reputation_changes: 0,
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
        self.sort = SortMode::default();
        self.dimmed.clear();
    }

    /// Hides the window. An open nickname dialog is forgotten.
    pub fn close(&mut self) {
        self.window.close();
        self.built = Built::default();
        self.preview = None;
        self.question = None;
        self.dialog = None;
    }

    /// Takes an event of the game window.
    pub fn event(&mut self, ev: &InputEvent) {
        self.window.event(ev);
    }

    /// The hires joined the crew: says so (§5.5) with these texts.
    pub fn hired(&mut self, location: &str, texts: &[&'static str], t: &dyn MenuTexts) {
        self.dimmed.clear();
        self.sort = SortMode::default();
        self.revision = None;
        self.joined = texts.to_vec();
        self.tell_joined(location, t);
    }

    fn tell_joined(&mut self, location: &str, t: &dyn MenuTexts) {
        let texts = self.joined.iter().map(|k| t.game(k));
        let texts: Vec<String> = texts.map(|s| s.replace("[location]", location)).collect();
        let ok = [t.game("Ok")];
        self.ask(&t.game("newcrewmembers"), &texts.join("\n\n"), &ok, None);
    }

    fn ask(&mut self, header: &str, text: &str, answers: &[String], who: Option<usize>) {
        if let Some((old, _)) = self.question.take() {
            old.close(&mut self.window.ui);
        }
        let b = MessageBox::build(&mut self.window.ui, header, text, answers, None);
        self.question = Some((b, who));
    }

    /// One frame: what the player asked for and the sounds to play.
    pub fn update(
        &mut self,
        dt: f32,
        model: &HiringModel,
        t: &dyn MenuTexts,
    ) -> (Vec<HiringAction>, Vec<UiSound>) {
        let mut out = Vec::new();
        if !self.is_open() {
            return (out, Vec::new());
        }
        if std::mem::replace(&mut self.reputation_changes, model.reputation_changes)
            != model.reputation_changes
        {
            self.dimmed = model
                .candidates
                .iter()
                .flatten()
                .filter(|p| !p.trusted || p.price > model.balance)
                .map(|p| p.id)
                .collect();
            self.revision = None;
        }
        if self.window.take_resized() || self.revision != Some(model.revision) {
            self.build(model, t);
        }
        let input = self.window.update(dt);
        let answered = self.answer(&input.events, input.escape, &mut out);
        if !answered && self.question.is_none() {
            if input.escape || input.secondary {
                self.close();
                out.push(HiringAction::Closed);
                return (out, Vec::new());
            }
            if self.dialog.is_some() {
                self.name_dialog(&input.events, model, &mut out);
            } else {
                self.clicks(&input.events, model, t, &mut out);
                self.hover(model, t);
            }
        }
        (out, self.window.sounds())
    }

    /// The answer to an open question; true when there was one.
    fn answer(&mut self, events: &[UiEvent], escape: bool, out: &mut Vec<HiringAction>) -> bool {
        let Some((b, who)) = &self.question else {
            return false;
        };
        let clicked = b.clicked(events);
        if clicked.is_none() && !escape {
            return false;
        }
        if let (Some(0), Some(who)) = (clicked, *who) {
            out.push(HiringAction::Fire(who));
        }
        if let Some((b, _)) = self.question.take() {
            b.close(&mut self.window.ui);
        }
        true
    }

    fn clicks(
        &mut self,
        events: &[UiEvent],
        model: &HiringModel,
        t: &dyn MenuTexts,
        out: &mut Vec<HiringAction>,
    ) {
        for ev in events {
            match ev {
                UiEvent::Chosen(id, i) if Some(*id) == self.built.sort => {
                    if let Some((mode, _)) = SortMode::ALL.get(*i)
                        && *mode != self.sort
                    {
                        self.sort = *mode;
                        self.revision = None;
                    }
                }
                UiEvent::Clicked(id) if Some(*id) == self.built.validate => {
                    out.push(HiringAction::Validate);
                }
                UiEvent::Clicked(id) if Some(*id) == self.built.clear => {
                    out.push(HiringAction::Clear);
                }
                UiEvent::Clicked(id) => match self.built.controls.get(id).copied() {
                    Some((Control::Add, _, who)) => out.push(HiringAction::Add(who)),
                    Some((Control::AddToBench, _, who)) => {
                        out.push(HiringAction::AddToBench(who));
                    }
                    Some((Control::Bench, _, who)) => {
                        // The row changes: its preview goes.
                        self.revision = None;
                        out.push(HiringAction::Bench(who));
                    }
                    Some((Control::TakeOver, _, who)) => out.push(HiringAction::TakeOver(who)),
                    Some((Control::Remove, _, who)) => {
                        self.dimmed.remove(&who);
                        out.push(HiringAction::Remove(who));
                    }
                    Some((Control::Fire, _, who)) => {
                        let name = model
                            .crew
                            .iter()
                            .find(|p| p.id == who)
                            .map_or("", |p| p.name.as_str());
                        let text = t.game("FireWarningText").replace("[charactername]", name);
                        self.ask(
                            &t.game("FireWarningHeader"),
                            &text,
                            &[t.game("Yes"), t.game("No")],
                            Some(who),
                        );
                        return;
                    }
                    Some((Control::Name, list, who)) => {
                        self.open_name_dialog((list, who), t);
                        return;
                    }
                    None => {}
                },
                _ => {}
            }
        }
    }

    // ---- the nickname dialog --------------------------------------------------------------

    /// §5.7.
    fn open_name_dialog(&mut self, who: (List, usize), t: &dyn MenuTexts) {
        self.hide_preview();
        let Some(tab) = self.built.tab else { return };
        let ui = &mut self.window.ui;
        let root = glow(ui, tab);
        let s = ui.scale().scale;
        // 0.33 × 0.4 of the tab, inside a glow 1.25 times its size.
        let tab_rect = ui.rect(tab);
        let size = [
            scale_i(tab_rect.w, 0.33 * 1.25).min(scale_i(DIALOG_MAX[0], s)),
            scale_i(tab_rect.h, 0.4 * 1.25).min(scale_i(DIALOG_MAX[1], s)),
        ];
        let frame = ui.frame(
            Some(root),
            Layout::abs(size[0], size[1]).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let column = ui.group(
            Some(frame),
            Layout::rel(0.7, 0.8).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, 0, 0.02, true);
        let label = ui.text(
            Some(column),
            Layout::rel(1.0, 0.25),
            &t.game("campaigncrew.givenickname"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(label, Some("SubHeadingFont"), true, None);
        let text = ui.text_box(
            Some(column),
            Layout::rel(1.0, 0.25),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(text, Some(NAME_LENGTH));
        let button = |ui: &mut Ui, key: &str| {
            ui.button(
                Some(column),
                Layout::rel(1.0, 0.25),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            )
        };
        let confirm = button(ui, "confirm");
        let cancel = button(ui, "cancel");
        ui.recompute();
        self.dialog = Some(NameDialog {
            root,
            text,
            confirm,
            cancel,
            who,
        });
    }

    fn name_dialog(
        &mut self,
        events: &[UiEvent],
        model: &HiringModel,
        out: &mut Vec<HiringAction>,
    ) {
        let Some(d) = &self.dialog else { return };
        let clicked = |id| events.contains(&UiEvent::Clicked(id));
        if clicked(d.confirm) {
            let name = sanitize_name(&self.window.ui.text_box_text(d.text));
            let (list, id) = d.who;
            let people = match list {
                List::Candidates => return,
                List::Pending => &model.pending,
                List::Crew => &model.crew,
            };
            let same = people.iter().any(|p| p.id == id && p.name == name);
            if name.is_empty() || same {
                self.window.ui.flash(d.text, None);
                return;
            }
            out.push(HiringAction::Rename(list, id, name));
        } else if !clicked(d.cancel) {
            return;
        }
        if let Some(d) = self.dialog.take() {
            self.window.ui.release_focus();
            self.window.ui.remove(d.root);
        }
    }

    // ---- the preview ----------------------------------------------------------------------

    fn hide_preview(&mut self) {
        if let Some((_, _, frame)) = self.preview.take() {
            self.window.ui.remove(frame);
        }
    }

    /// Shows the preview of the row under the mouse (§2.4).
    fn hover(&mut self, model: &HiringModel, t: &dyn MenuTexts) {
        let ui = &self.window.ui;
        let row = self
            .built
            .rows
            .iter()
            .find(|r| ui.mouse_is_on(r.frame))
            .cloned();
        let shown = self.preview.as_ref().map(|(l, id, _)| (*l, *id));
        let wanted = row.as_ref().map(|r| (r.list, r.id));
        if shown == wanted {
            return;
        }
        self.hide_preview();
        let Some(row) = row else { return };
        let people = match row.list {
            List::Candidates => model.candidates.as_deref().unwrap_or_default(),
            List::Pending => &model.pending,
            List::Crew => &model.crew,
        };
        let person = people.iter().find(|p| p.id == row.id);
        if let (Some(p), Some(panels), Some(tab)) = (person, self.built.panels, self.built.tab) {
            let ui = &mut self.window.ui;
            let (beside, name) = if row.list == List::Candidates {
                let right = ui.rect(panels[0]).right();
                (Beside::RightOf(right + PREVIEW_GAP), &p.original_name)
            } else {
                let left = ui.rect(panels[1]).x;
                (Beside::LeftOf(left - PREVIEW_GAP), &p.name)
            };
            let frame = card(ui, tab, row.frame, beside, name, p, t);
            self.preview = Some((row.list, row.id, frame));
        }
    }

    // ---- building -------------------------------------------------------------------------

    fn build(&mut self, model: &HiringModel, t: &dyn MenuTexts) {
        let scroll: Vec<f32> = self
            .built
            .lists
            .iter()
            .map(|l| self.window.ui.list_scroll(*l).0)
            .collect();
        // Boxes and dialogs live in the same tree: they come back after it.
        let telling = self.question.take();
        let asked = self.dialog.take().map(|d| {
            let typed = self.window.ui.text_box_text(d.text);
            (d.who, typed)
        });
        self.preview = None;
        self.revision = Some(model.revision);
        self.built = Built::default();
        let tab = self.window.begin();
        let container = self.window.container(tab);
        self.built.tab = Some(tab);
        let left = self.candidates(container, model, t);
        let column = self.funds(container, model, t);
        // Whoever looks for a character has no use for the crew.
        let right = match model.replacing {
            None => self.pending_and_crew(column, model, t),
            Some(_) => left,
        };
        self.built.panels = Some([left, right]);
        let ui = &mut self.window.ui;
        ui.update(0.0);
        for (l, s) in self.built.lists.iter().zip(scroll) {
            ui.set_list_scroll(*l, s);
        }
        if let Some((_, who)) = telling {
            match who.and_then(|w| model.crew.iter().find(|p| p.id == w)) {
                Some(p) => {
                    let text = t
                        .game("FireWarningText")
                        .replace("[charactername]", &p.name);
                    let answers = [t.game("Yes"), t.game("No")];
                    self.ask(&t.game("FireWarningHeader"), &text, &answers, who);
                }
                None if who.is_none() => self.tell_joined(&model.location, t),
                None => {}
            }
        }
        if let Some((who, typed)) = asked {
            self.open_name_dialog(who, t);
            if let Some(d) = &self.dialog {
                self.window.ui.set_text_box_text(d.text, &typed);
            }
        }
        self.window.ui.update(0.0);
    }

    /// A column of the window with the height of its head row; after the
    /// head is made, [`Self::panel`] adds the rest. Their shares and the
    /// gap ask for 1.02 heights and get one.
    fn column(&mut self, container: NodeId, anchor: Anchor) -> (NodeId, i32) {
        let ui = &mut self.window.ui;
        let r = ui.rect(container);
        let width = scale_i(r.w, 0.4).min(panel_width(ui));
        let c = ui.group(
            Some(container),
            Layout::abs(width, r.h).anchor(anchor),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(c, scale_i(r.h, 0.02), 0.0, false);
        ui.recompute();
        (c, scale_i(r.h, 0.98 * 0.75 / 14.0))
    }

    /// The panel frame of a column and the group inside it.
    fn panel(
        &mut self,
        (column, head): (NodeId, i32),
        spacing: f32,
        stretch: bool,
    ) -> (NodeId, NodeId) {
        let ui = &mut self.window.ui;
        let r = ui.rect(column);
        let h = r.h - head - scale_i(r.h, 0.02);
        let frame = ui.frame(Some(column), Layout::abs(r.w, h), StyleRef::Default);
        let inner = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(inner, 0, spacing, stretch);
        ui.relayout_group(column);
        ui.recompute();
        (frame, inner)
    }

    /// The left column (§2.1). Returns its panel.
    fn candidates(&mut self, container: NodeId, model: &HiringModel, t: &dyn MenuTexts) -> NodeId {
        let column = self.column(container, Anchor::TopLeft);
        let ui = &mut self.window.ui;
        let width = ui.rect(column.0).w;
        let header = ui.group(
            Some(column.0),
            Layout::abs(width, column.1),
            true,
            Anchor::CenterLeft,
        );
        heading(ui, header, &t.game("campaigncrew.header"), true);
        let (frame, inner) = self.panel(column, 0.015, true);
        let ui = &mut self.window.ui;
        let row = ui.group(Some(inner), Layout::rel(1.0, 0.04), true, Anchor::TopLeft);
        ui.set_group(row, 0, 0.015, true);
        let label = ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            &t.game("campaignstore.sortby"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_auto_scale(label, true, true);
        let names: Vec<String> = SortMode::ALL.iter().map(|(_, k)| t.game(k)).collect();
        let current = SortMode::ALL.iter().position(|(m, _)| *m == self.sort);
        self.built.sort = Some(ui.drop_down(
            Some(row),
            Layout::rel(0.5, 1.0),
            &names,
            current,
            StyleRef::Default,
        ));
        let count = model.candidates.as_ref().map_or(0, Vec::len);
        let list = self.list(inner, 0.96, count);
        match &model.candidates {
            Some(people) => {
                for p in sorted(people, self.sort) {
                    self.person(list, List::Candidates, p, model, t);
                }
            }
            None => {
                let ui = &mut self.window.ui;
                let content = ui.list_content(list);
                let size = ui.rect(content);
                let none = ui.text(
                    Some(content),
                    Layout::abs(size.w, scale_i(size.h, 0.2)),
                    &t.game("HireUnavailable"),
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_options(none, None, true, None);
                ui.set_fixed_size(none, true);
                ui.set_focusable(none, false);
            }
        }
        frame
    }

    /// The money above the right column (§2.2). Returns the column, with the height of its head.
    fn funds(
        &mut self,
        container: NodeId,
        model: &HiringModel,
        t: &dyn MenuTexts,
    ) -> (NodeId, i32) {
        let column = self.column(container, Anchor::TopRight);
        let ui = &mut self.window.ui;
        let width = ui.rect(column.0).w;
        let top = ui.frame(Some(column.0), Layout::abs(width, column.1), StyleRef::None);
        ui.set_focusable(top, false);
        balance(ui, top, 1.0, model.balance, model.funds, t);
        column
    }

    /// The right column (§2.2). Returns its panel.
    fn pending_and_crew(
        &mut self,
        column: (NodeId, i32),
        model: &HiringModel,
        t: &dyn MenuTexts,
    ) -> NodeId {
        let (frame, inner) = self.panel(column, 0.0, false);
        let part = |ui: &mut Ui, key: &str| {
            let h = ui.text(
                Some(inner),
                Layout::rel(1.0, 0.05),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(h, Some("SubHeadingFont"), false, None);
            h
        };
        part(&mut self.window.ui, "campaigncrew.pending");
        let pending = self.list(inner, 0.4, model.pending.len());
        for p in sorted(&model.pending, SortMode::Job) {
            self.person(pending, List::Pending, p, model, t);
        }
        let ui = &mut self.window.ui;
        let head = part(ui, "campaignmenucrew");
        ui.text(
            Some(head),
            Layout::rel(0.5, 1.0).anchor(Anchor::CenterRight),
            &t.game("crewsize")
                .replace("[current]", &model.crew_size.to_string())
                .replace("[max]", &model.crew_max.to_string()),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        let crew = self.list(inner, 0.4, model.crew.len());
        for p in sorted(&model.crew, SortMode::Job) {
            self.person(crew, List::Crew, p, model, t);
        }
        let ui = &mut self.window.ui;
        let row = ui.group(Some(inner), Layout::rel(1.0, 0.05), true, Anchor::TopLeft);
        ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            &t.game("campaignstore.total"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let total = ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            &currency(t, model.total),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(total, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(total, true, false);
        ui.set_text_scale(total, 1.1);
        let red = ui.resources().styles.color("Red");
        ui.set_text_color(
            total,
            if model.affordable() {
                Color::WHITE
            } else {
                red.unwrap_or(Color::rgba(255, 0, 0, 255))
            },
        );
        let row = ui.group(Some(inner), Layout::rel(1.0, 0.05), true, Anchor::TopRight);
        ui.set_group(row, 0, 0.01, false);
        let mut button = |key: &str, sound| {
            let b = ui.button(
                Some(row),
                Layout::rel(0.4, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(b, None, false, Some(true));
            ui.set_click_sound(b, sound);
            b
        };
        let validate = button("campaigncrew.validate", UiSound::ConfirmTransaction);
        let clear = button("campaignstore.clearall", UiSound::Cart);
        same_scale(ui, &[validate, clear]);
        let any = !model.pending.is_empty() && !model.looks_on;
        ui.set_enabled(validate, model.affordable() && any);
        ui.set_enabled(clear, !model.looks_on);
        self.built.validate = Some(validate);
        self.built.clear = Some(clear);
        frame
    }

    fn list(&mut self, parent: NodeId, height: f32, rows: usize) -> NodeId {
        let ui = &mut self.window.ui;
        let l = ui.list_box(Some(parent), Layout::rel(1.0, height), StyleRef::Default);
        ui.set_list_spacing(l, 1);
        ui.set_list_selectable(l, false);
        ui.relayout_group(parent);
        ui.recompute();
        let row = (ui.scale().y_scale * ROW_HEIGHT) as i32 + 1;
        make_room_for_bar(ui, l, rows, row);
        self.built.lists.push(l);
        l
    }

    /// A row (§2.3).
    fn person(
        &mut self,
        list: NodeId,
        which: List,
        p: &Person,
        model: &HiringModel,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.window.ui;
        let content = ui.list_content(list);
        let width = ui.rect(content).w.max(1);
        let height = (ui.scale().y_scale * ROW_HEIGHT) as i32;
        let frame = ui.frame(
            Some(content),
            Layout::abs(width, height),
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(frame, true);
        let row = [scale_i(width, 0.95), scale_i(height, 0.95)];
        let main = ui.group(
            Some(frame),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            true,
            Anchor::CenterLeft,
        );
        // The shares below leave room; what they leave is spread over them
        // as the original's stretching does.
        let portrait = 0.8 * row[1] as f32 / row[0].max(1) as f32;
        let skill = if p.skill.is_some() { 0.14 } else { 0.0 };
        let shares = [portrait, 0.4 - portrait, skill, 0.2, 0.12];
        let benches = model.benches && model.replacing.is_none();
        let (gaps, more) = if benches { (5, 0.12) } else { (4, 0.0) };
        let all = shares.iter().sum::<f32>() + more;
        let grow = (row[0] - gaps) as f32 / row[0].max(1) as f32 / all;
        let [portrait_w, name_w, skill_w, price_w, button_w] =
            shares.map(|s| (s * grow * row[0] as f32) as i32);
        ui.set_group(main, 1, 0.0, false);

        let picture = ui.custom(Some(main), Layout::abs(portrait_w, scale_i(row[1], 0.8)));
        ui.set_focusable(picture, false);
        if let Some(h) = p.head {
            self.built.pictures.insert(picture, Picture::Head(h));
        }

        let ui = &mut self.window.ui;
        let names_h = scale_i(row[1], 0.8);
        let names = ui.group(
            Some(main),
            Layout::abs(name_w, names_h),
            false,
            Anchor::TopLeft,
        );
        let name_row = ui.group(Some(names), Layout::rel(1.0, 0.5), true, Anchor::CenterLeft);
        let line = names_h / 2;
        let shown = if which == List::Candidates {
            &p.original_name
        } else {
            &p.name
        };
        // Only somebody who may be hired gets another name.
        let named = match which {
            List::Candidates => false,
            List::Pending => model.may_hire(p),
            List::Crew => !model.looks_on,
        };
        let room = if named { name_w - line } else { name_w };
        let dim = |c: Color| if p.trusted { c } else { c.scale(0.7) };
        let faint = which == List::Candidates && self.dimmed.contains(&p.id);
        let fade = |c: Color| if faint { c.mul_alpha(DIMMED) } else { c };
        let normal = ui
            .resources()
            .styles
            .color("TextColorNormal")
            .unwrap_or(Color::WHITE);
        let name = ui.text(
            Some(name_row),
            Layout::abs(room, line),
            shown,
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_color(name, fade(dim(p.job_color.unwrap_or(normal))));
        ui.set_text_truncated(name, shown);
        ui.set_focusable(name, false);
        if named {
            // The pen stands right behind the name.
            let [left, _, right, _] = ui.text_padding(name);
            let w = (ui.text_width(name) + left + right).ceil() as i32 + 1;
            let w = w.min(room);
            ui.set_abs_size(name, [w, line]);
            let pen = scale_i(line, 0.7);
            let edit = ui.image(
                Some(name_row),
                Layout::abs(pen, pen),
                StyleRef::Named("EditIcon"),
            );
            ui.set_focusable(edit, false);
        }
        let under = p.title.as_deref().unwrap_or(&p.job);
        let job = ui.text(
            Some(names),
            Layout::rel(1.0, 0.5),
            under,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(job, Some("SmallFont"), false, None);
        ui.set_text_color(job, fade(dim(p.faction_color.unwrap_or(Color::WHITE))));
        ui.recompute();
        let [left, _, right, _] = ui.text_padding(job);
        let whole = ui.text_width(job) + left + right <= name_w as f32;
        ui.set_text_truncated(job, under);
        ui.set_focusable(job, !whole);
        if !whole {
            ui.set_tooltip(job, Some(under.to_owned()));
        }

        if let Some(level) = p.skill {
            let h = scale_i(row[1], 0.6);
            let group = ui.group(
                Some(main),
                Layout::abs(skill_w, h),
                true,
                Anchor::CenterLeft,
            );
            let side = h.min(skill_w);
            let text = ui.text(
                Some(group),
                Layout::abs((skill_w - side).max(1), h),
                &(level as i32).to_string(),
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_text_padding(text, [0.0; 4]);
            ui.set_text_color(text, fade(normal));
            ui.set_focusable(text, false);
            let icon = ui.custom(Some(group), Layout::abs(side, side));
            ui.set_focusable(icon, false);
            if let Some((i, c)) = &p.skill_icon {
                self.built
                    .pictures
                    .insert(icon, Picture::Icon(i.clone(), *c));
            }
        }

        let ui = &mut self.window.ui;
        if which == List::Crew {
            let gap = ui.frame(Some(main), Layout::abs(price_w, row[1]), StyleRef::None);
            ui.set_focusable(gap, false);
        } else {
            let price = ui.text(
                Some(main),
                Layout::abs(price_w, row[1]),
                &currency(t, p.price),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(price, true, false);
            ui.set_text_color(price, fade(normal));
            ui.set_focusable(price, false);
        }

        let size = [button_w, scale_i(row[1], 0.9)];
        let made = buttons::of_row(ui, main, size, which, p, model, t);
        let c = &mut self.built.controls;
        for (id, control) in &made {
            c.insert(*id, (*control, which, p.id));
        }
        let find = |bench: bool| {
            let about = |c: Control| matches!(c, Control::Bench | Control::AddToBench);
            made.iter()
                .find(|(_, c)| about(*c) == bench)
                .map(|(id, _)| *id)
        };
        let (button, bench) = (find(false).unwrap_or(frame), find(true));
        if named {
            let pen = scale_i(line, 0.7);
            let cover = [3 + portrait_w + name_w + scale_i(pen, 1.5), row[1]];
            let b = ui.button(
                Some(frame),
                Layout::abs(cover[0], cover[1]).rel_offset(0.025, 0.025),
                "",
                Alignment::CENTER,
                StyleRef::None,
            );
            let tip = t
                .game("campaigncrew.givenicknametooltip")
                .replace("[mouseprimary]", &model.mouse_label);
            ui.set_tooltip(b, Some(tip));
            c.insert(b, (Control::Name, which, p.id));
        }
        self.built.rows.push(Row {
            list: which,
            id: p.id,
            frame,
            button,
            bench,
        });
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

    /// The cursor over the window.
    pub fn cursor_kind(&self) -> CursorKind {
        self.window.ui.cursor_kind()
    }

    /// Texts that do not fit (`AGENTS.md` §5); the layout tests expect
    /// none.
    pub fn layout_problems(&self) -> Vec<String> {
        self.window.ui.text_problems()
    }

    /// Where somebody's row and its button are on screen (tests).
    pub fn row(&self, list: List, id: usize) -> Option<(Rect, Rect)> {
        let r = self
            .built
            .rows
            .iter()
            .find(|r| r.list == list && r.id == id)?;
        let ui = &self.window.ui;
        Some((ui.rect(r.frame), ui.rect(r.button)))
    }

    /// Where somebody's button about the reserve bench is on screen (tests).
    pub fn bench_button(&self, list: List, id: usize) -> Option<Rect> {
        let mut rows = self.built.rows.iter();
        let row = rows.find(|r| r.list == list && r.id == id)?;
        row.bench.map(|b| self.window.ui.rect(b))
    }

    /// The button that hires (tests).
    pub fn validate_button(&self) -> Option<Rect> {
        self.built.validate.map(|b| self.window.ui.rect(b))
    }

    /// The first answer of the open question (tests).
    pub fn first_answer(&self) -> Option<Rect> {
        let (b, _) = self.question.as_ref()?;
        b.buttons().first().map(|b| self.window.ui.rect(*b))
    }

    /// The text box and the confirming button of the nickname dialog
    /// (tests).
    pub fn name_box(&self) -> Option<(Rect, Rect)> {
        let d = self.dialog.as_ref()?;
        let ui = &self.window.ui;
        Some((ui.rect(d.text), ui.rect(d.confirm)))
    }
}

/// The side of a list a preview stands on.
#[derive(Debug, Clone, Copy)]
pub(super) enum Beside {
    /// It begins there.
    RightOf(i32),
    /// It ends there.
    LeftOf(i32),
}

/// The preview of a person beside their row (§2.4), called `name`.
pub(super) fn card(
    ui: &mut Ui,
    tab: NodeId,
    row: NodeId,
    beside: Beside,
    name: &str,
    p: &Person,
    t: &dyn MenuTexts,
) -> NodeId {
    let s = ui.scale().scale;
    let size = PREVIEW.map(|v| scale_i(v, s));
    let frame = ui.frame(
        Some(tab),
        Layout::abs(size[0], size[1]),
        StyleRef::Named("InnerFrame"),
    );
    let main = ui.group(
        Some(frame),
        Layout::rel(0.95, 0.95).anchor(Anchor::Center),
        false,
        Anchor::TopLeft,
    );
    ui.set_group(main, 0, 0.01, false);
    let inner = [scale_i(size[0], 0.95), scale_i(size[1], 0.95)];
    let bright = ui
        .resources()
        .styles
        .color("TextColorBright")
        .unwrap_or(Color::WHITE);
    let mut facts = vec![(t.game("name"), name.to_owned())];
    facts.extend(p.category.clone());
    if !p.job.is_empty() {
        facts.push((t.game("tabmenu.job"), p.job.clone()));
    }
    if let Some(v) = &p.personality {
        facts.push((t.game("PersonalityTrait"), v.clone()));
    }
    let facts_h = scale_i(inner[1], 0.475);
    let columns = [scale_i(inner[0], 0.4), scale_i(inner[0], 0.6)];
    let grid = ui.group(
        Some(main),
        Layout::abs(inner[0], facts_h),
        false,
        Anchor::TopLeft,
    );
    let fact_h = facts_h / facts.len().max(1) as i32;
    for (label, value) in &facts {
        let line = ui.group(
            Some(grid),
            Layout::abs(inner[0], fact_h),
            true,
            Anchor::TopLeft,
        );
        for (k, text) in [label, value].into_iter().enumerate() {
            let id = ui.text(
                Some(line),
                Layout::abs(columns[k], fact_h),
                text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            if k == 0 {
                ui.set_text_color(id, bright);
                ui.set_auto_scale(id, true, false);
            } else {
                ui.set_text_truncated(id, text);
            }
        }
    }
    ui.image(
        Some(main),
        Layout::abs(inner[0], scale_i(inner[1], 0.05)),
        StyleRef::Named("HorizontalLine"),
    );
    let skills_h = scale_i(inner[1], 0.475);
    let skill_h = skills_h / p.skills.len().max(1) as i32;
    let grid = ui.group(
        Some(main),
        Layout::abs(inner[0], skills_h),
        false,
        Anchor::TopLeft,
    );
    for skill in &p.skills {
        let line = ui.group(
            Some(grid),
            Layout::abs(inner[0], skill_h),
            true,
            Anchor::TopLeft,
        );
        let w = scale_i(inner[0], 0.8);
        let n = ui.text(
            Some(line),
            Layout::abs(w, skill_h),
            &skill.name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(n, Some("SmallFont"), false, None);
        if !skill.description.is_empty() {
            ui.set_tooltip(n, Some(skill.description.clone()));
        }
        ui.text(
            Some(line),
            Layout::abs(inner[0] - w, skill_h),
            &(skill.level as i32).to_string(),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
    }
    let mut height = inner[1];
    if let Some(r) = &p.requirement {
        let id = ui.text(
            Some(main),
            Layout::abs(inner[0], 0),
            r,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some("SmallFont"), true, None);
        let color = if p.trusted { "Green" } else { "Orange" };
        if let Some(c) = ui.resources().styles.color(color) {
            ui.set_text_color(id, c);
        }
        height += ui.fit_text_height(id) + scale_i(inner[1], 0.04);
    }
    let size = [size[0], (height as f32 / 0.95) as i32];
    ui.set_abs_size(frame, size);
    // Beside the panel of the row; upwards where the window ends.
    let r = ui.rect(row);
    let x = match beside {
        Beside::RightOf(x) => x.min(ui.screen().0 as i32 - size[0]),
        Beside::LeftOf(x) => x - size[0],
    };
    let bottom = ui.screen().1 as i32;
    let y = if r.y + size[1] > bottom {
        (r.bottom() - size[1]).max(0)
    } else {
        r.y
    };
    let origin = ui.rect(tab);
    ui.set_offset(frame, [x - origin.x, y - origin.y]);
    ui.recompute();
    frame
}
