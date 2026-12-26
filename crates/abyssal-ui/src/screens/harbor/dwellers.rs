// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of the outpost: who lives there and works where, the crew
//! beside them, and the choice of a workstation.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §6.

use super::model::{HarborModel, Household, Post, Resident};
use super::parts::{self, Hand, Picture, Shape, at, icon, list, px, rect, text};
use super::{Built, Control};
use crate::color::Color;
use crate::rect::Rect;
use crate::screens::crew_hiring::{Beside, Person, card};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// Matches original behaviour: the heights of the rows.
const ROW: f32 = 80.0;
const POST_ROW: f32 = 40.0;
/// How often the chosen workstation swells on the plan in a second.
const BEAT: f32 = 0.67;

/// Somebody in one of the lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Who {
    Resident(u16),
    Mate(usize),
}

fn named(ui: &Ui, name: &str, or: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(or)
}

/// How well a workstation is staffed.
fn staffed(ui: &Ui, p: &Post) -> Color {
    match p.workers.len() as i32 {
        0 => named(ui, "Red", Color::rgba(245, 105, 105, 255)),
        n if n >= p.places => named(ui, "Green", Color::rgba(144, 224, 98, 255)),
        _ => named(ui, "Yellow", Color::rgba(255, 255, 0, 255)),
    }
}

pub(super) fn build(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    m: &HarborModel,
    t: &dyn MenuTexts,
) {
    let h = &m.household;
    let pad = px(ui, 16.0);
    let right = size.w * 29 / 100;
    // Matches original behaviour: the list of the people is no wider than
    // it is useful.
    let left = (size.w - right - pad).min(px(ui, 1100.0));
    let frame = ui.frame(
        Some(parent),
        at(rect(0, 0, left, size.h)),
        StyleRef::Default,
    );
    built.sides = [left + 1, size.w - right - 1];
    let l = list(
        ui,
        frame,
        rect(pad, pad, left - 2 * pad, size.h - 2 * pad),
        1,
    );
    built.scrolls.push(l);
    for r in &h.residents {
        resident(ui, built, l, r, t);
    }
    let x = size.w - right;
    let frame = ui.frame(
        Some(parent),
        at(rect(x, 0, right, size.h)),
        StyleRef::Default,
    );
    let line = px(ui, 34.0);
    let wide = right - 2 * pad;
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    let words = t.game("campaignmenucrew");
    text(ui, frame, rect(pad, pad, wide * 3 / 5, line), &words, hand);
    let count = t
        .game("crewsize")
        .replace("[current]", &h.crew_size.0.to_string())
        .replace("[max]", &h.crew_size.1.to_string());
    let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
    let place = rect(pad + wide * 3 / 5, pad, wide * 2 / 5, line);
    text(ui, frame, place, &count, hand);
    let l = list(
        ui,
        frame,
        rect(pad, pad + line, wide, size.h - 2 * pad - line),
        1,
    );
    built.scrolls.push(l);
    for c in &h.crew {
        let (row, r) = row(ui, l, ROW);
        built.people.push((row, Who::Mate(c.record)));
        let side = r.h * 2 / 5;
        if !c.stays {
            let b = ui.button(
                Some(row),
                at(rect(r.x, r.y + (r.h - side) / 2, side, side)),
                "",
                Alignment::CENTER,
                StyleRef::Named("DwellerUIMoveToOutpostButton"),
            );
            ui.set_tooltip(b, Some(t.game("dwellerui.movetooutpost")));
            let name = c.person.name.clone();
            built.controls.insert(b, Control::ToOutpost(c.record, name));
        }
        let place = rect(r.x + side + pad / 2, r.y, r.w - side - pad / 2, r.h);
        person(ui, built, row, place, &c.person);
    }
}

/// A row of a list and the place in it.
fn row(ui: &mut Ui, l: NodeId, high: f32) -> (NodeId, Rect) {
    let content = ui.list_content(l);
    let (w, h) = (parts::row_width(ui, l), px(ui, high));
    let id = ui.frame(
        Some(content),
        Layout::abs(w, h),
        StyleRef::Named("ListBoxElement"),
    );
    ui.set_fixed_size(id, true);
    (id, rect(w / 40, h / 40, w * 19 / 20, h * 19 / 20))
}

/// The face, name, job and best skill of somebody.
fn person(ui: &mut Ui, built: &mut Built, parent: NodeId, r: Rect, p: &Person) {
    let side = r.h * 4 / 5;
    if let Some(head) = p.head {
        let id = ui.custom(
            Some(parent),
            at(rect(r.x, r.y + (r.h - side) / 2, side, side)),
        );
        built.pictures.insert(id, Picture::Head(head));
    }
    let skill = if p.skill.is_some() {
        (r.w / 5).min(px(ui, 90.0))
    } else {
        0
    };
    let x = r.x + side + r.h / 10;
    let wide = (r.right() - skill - x).max(1);
    let line = |ui: &mut Ui, y: i32, s: &str, font: &'static str, align, color: Color| {
        let place = rect(x, y, wide, side / 2);
        let id = ui.text(Some(parent), at(place), s, align, StyleRef::Default);
        ui.set_text_options(id, Some(font), false, Some(false));
        ui.set_text_padding(id, [0.0; 4]);
        ui.set_text_color(id, color);
        ui.set_text_truncated(id, s);
        ui.set_focusable(id, false);
    };
    let top = r.y + (r.h - side) / 2;
    let color = p.job_color.unwrap_or(Color::WHITE);
    line(ui, top, &p.name, "Font", Alignment::BOTTOM_LEFT, color);
    let under = p.title.as_deref().unwrap_or(&p.job);
    line(
        ui,
        top + side / 2,
        under,
        "SmallFont",
        Alignment::TOP_LEFT,
        Color::WHITE,
    );
    if let Some(level) = p.skill {
        let high = r.h * 2 / 5;
        let y = r.y + (r.h - high) / 2;
        let place = rect(r.right() - high, y, high, high);
        if let Some((i, color)) = &p.skill_icon {
            icon(ui, &mut built.pictures, parent, place, Some(i), *color);
        }
        let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
        let place = rect(r.right() - skill, y, skill - high - high / 8, high);
        text(ui, parent, place, &(level as i32).to_string(), hand);
    }
}

/// Somebody who lives there, with their workstation.
fn resident(ui: &mut Ui, built: &mut Built, l: NodeId, p: &Resident, t: &dyn MenuTexts) {
    let (row, r) = row(ui, l, ROW);
    built.people.push((row, Who::Resident(p.id)));
    let gap = r.w / 40;
    let side = r.h * 2 / 5;
    let panel = r.w * 35 / 100;
    let place = rect(r.x, r.y, r.w - panel - side - 2 * gap, r.h);
    person(ui, built, row, place, &p.person);
    let dim = named(ui, "TextColorDim", Color::rgba(228, 217, 167, 153));
    let color = p.station.as_ref().map_or(dim.scale(0.5), |s| s.2);
    let place = rect(place.right() + gap, r.y, panel, r.h);
    let back = ui.custom(Some(row), at(place));
    let (front, dark) = (color.scale(0.66), color.scale(0.33));
    built.pictures.insert(back, Picture::Plate(dark, front, 1));
    let high = r.h / 3;
    let bar = rect(place.x, place.y, place.w, high);
    let id = ui.custom(Some(row), at(bar));
    built.pictures.insert(id, Picture::Plate(front, front, 1));
    let (words, tone) = match (&p.off_work, &p.station) {
        (Some(why), _) => (
            why.clone(),
            named(ui, "Red", Color::rgba(245, 105, 105, 255)),
        ),
        (None, Some(s)) => (s.1.clone(), named(ui, "TextColorNormal", Color::WHITE)),
        (None, None) => (t.game("dwellerui.noworkstation"), dim),
    };
    let id = ui.text(
        Some(row),
        at(bar),
        &words,
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some("SmallFont"), false, Some(false));
    ui.set_text_color(id, tone);
    ui.set_text_truncated(id, &words);
    ui.set_focusable(id, false);
    let idle = p.off_work.is_some();
    let b = [px(ui, 56.0), px(ui, 36.0).min(r.h - high)];
    let under = rect(place.x, place.y + high, place.w, r.h - high);
    let mut put = |ui: &mut Ui, x: i32, style: &str, key: &str, on: bool, c: Control| {
        let place = rect(x, under.y + (under.h - b[1]) / 2, b[0], b[1]);
        let id = ui.button(
            Some(row),
            at(place),
            "",
            Alignment::CENTER,
            StyleRef::Named(style),
        );
        ui.set_enabled(id, on);
        ui.set_tooltip(id, Some(t.game(key)));
        built.controls.insert(id, c);
    };
    let middle = under.x + under.w / 2;
    if p.station.is_none() {
        let key = if idle {
            "dwellerui.cannotassignunavailable"
        } else {
            "dwellerui.assignworkstation"
        };
        let style = "DwellerUIWorkstationAssignButton";
        put(
            ui,
            middle - b[0] / 2,
            style,
            key,
            !idle,
            Control::Posting(Some(p.id)),
        );
    } else {
        let apart = px(ui, 3.0);
        put(
            ui,
            middle - b[0] - apart,
            "DwellerUIWorkstationChangeAssignmentButton",
            "dwellerui.changeworkstationassignment",
            true,
            Control::Posting(Some(p.id)),
        );
        put(
            ui,
            middle + apart,
            "DwellerUIWorkstationUnassignButton",
            "dwellerui.removeworkstationassignment",
            true,
            Control::Assign(p.id, None),
        );
    }
    let key = if idle {
        "dwellerui.cannotassignunavailable"
    } else {
        "dwellerui.movetocrew"
    };
    let id = ui.button(
        Some(row),
        at(rect(r.right() - side, r.y + (r.h - side) / 2, side, side)),
        "",
        Alignment::CENTER,
        StyleRef::Named("DwellerUIMoveToCrewButton"),
    );
    ui.set_enabled(id, !idle);
    ui.set_tooltip(id, Some(t.game(key)));
    let name = p.person.name.clone();
    built.controls.insert(id, Control::ToCrew(p.id, name));
}

/// The preview of somebody beside their row.
pub(super) fn preview(
    ui: &mut Ui,
    built: &Built,
    who: Who,
    h: &Household,
    t: &dyn MenuTexts,
) -> Option<NodeId> {
    let (row, _) = built.people.iter().find(|(_, w)| *w == who)?;
    let place = built.body?;
    let origin = ui.rect(place).x;
    let (p, beside) = match who {
        Who::Resident(id) => {
            let r = h.residents.iter().find(|r| r.id == id)?;
            (&r.person, Beside::RightOf(origin + built.sides[0]))
        }
        Who::Mate(record) => {
            let c = h.crew.iter().find(|c| c.record == record)?;
            (&c.person, Beside::LeftOf(origin + built.sides[1]))
        }
    };
    // The original does not tell the job here.
    let mut p = p.clone();
    p.job.clear();
    let id = card(ui, place, *row, beside, &p.name, &p, t);
    ui.set_own_page(id);
    Some(id)
}

/// The choice of a workstation for somebody.
pub(super) fn posting(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    h: &Household,
    p: &Resident,
    t: &dyn MenuTexts,
) {
    let shade = ui.frame(
        Some(parent),
        at(rect(0, 0, size.w, size.h)),
        StyleRef::Named("GUIBackgroundBlocker"),
    );
    built.detail = Some(shade);
    let (w, tall) = (px(ui, 1150.0).min(size.w), px(ui, 700.0).min(size.h));
    let place = parts::middle(rect(0, 0, size.w, size.h), w, tall);
    let window = ui.frame(Some(shade), at(place), StyleRef::Default);
    let pad = px(ui, 22.0);
    let foot = px(ui, 44.0);
    let inner = rect(pad, pad, w - 2 * pad, tall - 3 * pad - foot);
    let words = t.game("close");
    let r = rect(w / 2 - w / 8, tall - pad - foot, w / 4, foot);
    let close = parts::button(ui, window, r, &words, "GUIButton");
    built.controls.insert(close, Control::Posting(None));
    let left = inner.w * 426 / 1000;
    let head = inner.h * 15 / 100;
    let dark = |ui: &mut Ui, r: Rect| {
        let id = ui.frame(Some(window), at(r), StyleRef::Named("InnerFrameDark"));
        ui.set_color(id, Color::BLACK);
        id
    };
    let frame = dark(ui, rect(inner.x, inner.y, left, head));
    let r = parts::inside(rect(0, 0, left, head), head / 8);
    person(ui, built, frame, r, &p.person);
    let top = head + inner.h / 50;
    let r = rect(inner.x, inner.y + top, left, inner.h - top);
    let frame = dark(ui, r);
    let map = ui.custom(Some(frame), at(parts::inside(rect(0, 0, r.w, r.h), pad)));
    built.map = Some(map);
    let x = inner.x + left + inner.w / 100;
    let r = rect(x, inner.y, inner.right() - x, inner.h);
    let frame = dark(ui, r);
    let l = list(ui, frame, parts::inside(rect(0, 0, r.w, r.h), pad / 2), 0);
    built.scrolls.push(l);
    if h.posts.is_empty() {
        let hand = Hand::wrapped("Font", Alignment::CENTER);
        let words = t.game("dwellerui.noworkstations");
        let id = text(ui, frame, rect(0, 0, r.w, r.h), &words, hand);
        ui.set_text_color(id, Color::rgba(128, 128, 128, 255));
    }
    for post in &h.posts {
        post_row(ui, built, l, post, p, t);
    }
}

fn post_row(
    ui: &mut Ui,
    built: &mut Built,
    l: NodeId,
    post: &Post,
    p: &Resident,
    t: &dyn MenuTexts,
) {
    let (row, r) = row(ui, l, POST_ROW);
    built.posts.push((row, post.id));
    let here = p.station.as_ref().is_some_and(|s| s.0 == post.id);
    let part = |share: i32| r.w * share / 100;
    let mut x = r.x;
    if here {
        let side = r.h * 3 / 5;
        let place = parts::middle(rect(x, r.y, part(8), r.h), side, side);
        let id = ui.image(
            Some(row),
            at(place),
            StyleRef::Named("MissionCompletedIcon"),
        );
        ui.set_focusable(id, false);
    }
    x += part(8);
    if let Some(skill) = &post.skill {
        let level = { p.person.skills.iter() }
            .find(|s| s.name == skill.name)
            .map_or(0, |s| s.level as i32);
        let high = r.h * 3 / 5;
        let place = rect(x, r.y + (r.h - high) / 2, part(12), high);
        let area = ui.frame(Some(row), at(place), StyleRef::None);
        let tip = format!("{}\n{}: {level}", skill.tooltip, p.person.name);
        ui.set_rich_tooltip(area, Some(tip));
        if let Some((i, color)) = &skill.icon {
            let place = rect(0, 0, high, high);
            icon(ui, &mut built.pictures, area, place, Some(i), *color);
        }
        let hand = Hand::new("Font", Alignment::CENTER_LEFT);
        let place = rect(high + high / 5, 0, part(12) - high - high / 5, high);
        text(ui, area, place, &level.to_string(), hand);
    }
    x += part(13);
    let place = rect(x, r.y, part(40), r.h);
    let id = ui.text(
        Some(row),
        at(place),
        &post.name,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_text_color(id, post.color);
    ui.set_text_truncated(id, &post.name);
    ui.recompute();
    ui.set_tooltip(id, Some(post.name.clone()));
    x += part(41);
    let words = t
        .game("dwellerui.workstationoccupancy")
        .replace("[current]", &post.workers.len().to_string())
        .replace("[max]", &post.places.to_string());
    let hand = Hand::new("Font", Alignment::CENTER);
    let id = text(ui, row, rect(x, r.y, part(22), r.h), &words, hand);
    let tone = staffed(ui, post);
    ui.set_text_color(id, tone);
    let (high, wide) = (r.h * 4 / 5, part(13));
    let (style, key) = if here {
        (
            "DwellerUIWorkstationUnassignButton",
            "dwellerui.removeworkstationassignment",
        )
    } else {
        (
            "DwellerUIWorkstationAssignButton",
            "dwellerui.assignworkstation",
        )
    };
    let place = rect(r.right() - wide, r.y + (r.h - high) / 2, wide, high);
    let b = ui.button(
        Some(row),
        at(place),
        "",
        Alignment::CENTER,
        StyleRef::Named(style),
    );
    ui.set_tooltip(b, Some(t.game(key)));
    let to = (!here).then_some(post.id);
    built.controls.insert(b, Control::Assign(p.id, to));
}

/// The little plan with the workstations; `chosen` swells.
pub(super) fn plan(
    ui: &Ui,
    area: Rect,
    h: &Household,
    chosen: Option<i32>,
    time: f32,
) -> Vec<Shape> {
    let all = h
        .rooms
        .iter()
        .map(|r| [r[0], r[1], r[0] + r[2], r[1] + r[3]]);
    let all = all.reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    });
    let Some([x0, y0, x1, y1]) = all else {
        return Vec::new();
    };
    let [ax, ay, aw, ah] = area.to_f32();
    let k = (aw / (x1 - x0).max(1.0)).min(ah / (y1 - y0).max(1.0));
    let left = ax + (aw - (x1 - x0) * k) / 2.0;
    let top = ay + (ah - (y1 - y0) * k) / 2.0;
    let on = |r: [f32; 4]| {
        [
            left + (r[0] - x0) * k,
            top + (r[1] - y0) * k,
            r[2] * k,
            r[3] * k,
        ]
    };
    let grey = Color::rgba(128, 128, 128, 255).scale(0.3);
    let mut out: Vec<Shape> = Vec::new();
    for r in &h.rooms {
        out.push(Shape::Lines(on(*r), grey));
        out.push(Shape::Border(on(*r), grey, 2.0));
    }
    for p in &h.posts {
        let (r, color) = (on(p.place), staffed(ui, p));
        out.push(Shape::Fill(r, color.scale(0.5)));
        out.push(Shape::Border(r, color.scale(0.5), 2.0));
    }
    if let Some(p) = h.posts.iter().find(|p| Some(p.id) == chosen) {
        let r = on(p.place);
        let wave = (f32::sin(time * std::f32::consts::TAU * BEAT) + 1.0) / 2.0;
        // Always seen, however small the workstation is.
        let largest = (aw.min(ah) * 0.06 / r[2].max(r[3]).max(1.0)).max(1.1);
        let k = 1.0 + (largest - 1.0) * wave;
        let (w, high) = (r[2] * k, r[3] * k);
        let place = [r[0] + (r[2] - w) / 2.0, r[1] + (r[3] - high) / 2.0, w, high];
        out.push(Shape::Fill(place, staffed(ui, p).scale(0.75 + 0.25 * wave)));
    }
    out
}
