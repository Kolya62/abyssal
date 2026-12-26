// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The technologies: a column for each category, a band for each tier,
//! lines from what a technology builds on, and the chosen one in detail.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §3.

use abyssal_core::collections::HashMap;

use super::model::{Card, HarborModel, Stage, Tree};
use super::parts::{self, Hand, Picture, Pictures, at, button, list, px, rect, row_text, text};
use super::{Built, Control};
use crate::color::Color;
use crate::rect::Rect;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// Matches original behaviour: a row takes this share of the window's
/// height, a card these shares of its column and its row.
const ROW: f32 = 0.375;
const CARD: [f32; 2] = [0.855, 0.66];
/// Least width of a column.
const COLUMN: f32 = 300.0;
/// Inside of a card.
const INSIDE: Color = Color::rgba(18, 29, 25, 255);

/// A line of the tree in the scrolled area.
#[derive(Debug, Clone)]
pub(super) struct Wire {
    /// Corners.
    pub points: Vec<[f32; 2]>,
    pub color: Color,
    pub width: f32,
}

fn known(ui: &Ui, name: &str, or: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(or)
}

fn green(ui: &Ui) -> Color {
    known(ui, "Green", Color::rgba(144, 224, 98, 255))
}

fn red(ui: &Ui) -> Color {
    known(ui, "Red", Color::rgba(245, 105, 105, 255))
}

fn orange(ui: &Ui) -> Color {
    known(ui, "Orange", Color::rgba(243, 162, 50, 255))
}

pub(super) fn build(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    m: &HarborModel,
    chosen: Option<&str>,
    t: &dyn MenuTexts,
) {
    let tree = &m.tree;
    let columns = tree.columns.len().max(1) as i32;
    let l = list(ui, parent, size, 0);
    let content = ui.list_content(l);
    let width = parts::row_width(ui, l).max(columns * px(ui, COLUMN * 0.6));
    let total: usize = tree.tiers.iter().map(|t| t.rows).sum();
    let row = (size.h as f32 * ROW) as i32;
    let head = px(ui, 100.0);
    let above = px(ui, 70.0);
    // Titles of the tiers have a place of their own above their rows.
    let height = above + head * tree.tiers.len() as i32 + row * total as i32;
    let sheet = ui.frame(Some(content), Layout::abs(width, height), StyleRef::None);
    ui.set_focusable(sheet, false);
    ui.set_fixed_size(sheet, true);
    built.tree = Some(l);
    let wide = width / columns;
    for (k, c) in tree.columns.iter().enumerate() {
        let place = rect(k as i32 * wide, 0, wide, height);
        let back = ui.custom(Some(sheet), at(place));
        built
            .pictures
            .insert(back, Picture::Column(c.color.scale(0.1), c.picture.clone()));
        let place = rect(k as i32 * wide + 4, 0, wide - 8, above);
        text(
            ui,
            sheet,
            place,
            &c.name,
            Hand::new("LargeFont", Alignment::CENTER),
        );
    }
    let wires = ui.custom(Some(sheet), at(rect(0, 0, width, height)));
    // Where every card is.
    let mut places: HashMap<&str, Rect> = HashMap::default();
    let mut top = above;
    let mut tops = Vec::new();
    for tier in &tree.tiers {
        tops.push(top + head);
        let band = rect(0, top, width, head * 4 / 5);
        let back = ui.custom(Some(sheet), at(band));
        built
            .pictures
            .insert(back, Picture::Fading(tier.color.scale(0.8)));
        let pad = px(ui, 12.0);
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
        let line = rect(pad, top + 2, width - 2 * pad, head / 4);
        let title = text(ui, sheet, line, &tier.name, hand);
        ui.set_text_color(title, known(ui, "TextColorBright", Color::WHITE));
        let hand = Hand::wrapped("Font", Alignment::TOP_LEFT);
        let line = rect(pad, top + 2 + head / 4, width - 2 * pad, head / 2);
        text(ui, sheet, line, &tier.needs, hand);
        top += head + row * tier.rows as i32;
    }
    let (w, h) = (
        (wide as f32 * CARD[0]) as i32,
        (row as f32 * CARD[1]) as i32,
    );
    for c in &tree.cards {
        let Some(top) = tops.get(c.at.0) else {
            continue;
        };
        let x = c.column as i32 * wide + (wide - w) / 2;
        let y = top + c.at.1 as i32 * row;
        places.insert(&c.id, rect(x, y, w, h));
    }
    let lines = route(tree, &places, wide, chosen, ui);
    built.pictures.insert(wires, Picture::Wires(lines));
    for c in &tree.cards {
        if let Some(place) = places.get(c.id.as_str()) {
            let b = card(ui, &mut built.pictures, sheet, *place, c, chosen, t);
            built.controls.insert(b, Control::Card(c.id.clone()));
        }
    }
    ui.recompute();
    let card = chosen.and_then(|id| tree.cards.iter().find(|c| c.id == id));
    if let Some(c) = card {
        detail(ui, built, parent, size, c, t);
    }
}

/// The lines from what a technology builds on: down from the one, along the
/// edge of its column, and down into the other.
fn route(
    tree: &Tree,
    places: &HashMap<&str, Rect>,
    wide: i32,
    chosen: Option<&str>,
    ui: &Ui,
) -> Vec<Wire> {
    let scale = ui.scale().scale;
    // Grouped cards have one line, to the uppermost and from the lowest.
    let end = |id: &str, up: bool| -> String {
        let group = tree.groups.iter().find(|g| g.iter().any(|x| x == id));
        let mut all: Vec<(&String, &Rect)> = { group.into_iter().flatten() }
            .filter_map(|x| Some((x, places.get(x.as_str())?)))
            .collect();
        all.sort_by_key(|(_, r)| (r.y, r.x));
        let one = if up { all.first() } else { all.last() };
        one.map_or_else(|| id.to_owned(), |(x, _)| (*x).clone())
    };
    let mut done: Vec<(String, String, Color)> = Vec::new();
    for c in &tree.cards {
        for a in &c.after {
            let (from, to) = (end(a, false), end(&c.id, true));
            let finished = { tree.cards.iter() }.any(|x| x.id == *a && x.stage == Stage::Finished);
            let mut color = Color::rgba(128, 128, 128, 255).scale(0.3);
            if chosen == Some(c.id.as_str()) {
                color = if finished { green(ui) } else { red(ui) }.scale(0.7);
            }
            match done.iter_mut().find(|d| d.0 == from && d.1 == to) {
                Some(d) if chosen == Some(c.id.as_str()) => d.2 = color,
                Some(_) => {}
                None if from != to => done.push((from, to, color)),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for g in &tree.groups {
        let mut all = g.iter().filter_map(|x| places.get(x.as_str()));
        let Some(first) = all.next() else { continue };
        let edge = (12.0 * scale) as i32;
        let (mut a, mut b) = ([first.x, first.y], [first.right(), first.bottom()]);
        for r in all {
            a = [a[0].min(r.x), a[1].min(r.y)];
            b = [b[0].max(r.right()), b[1].max(r.bottom())];
        }
        let (x0, y0) = ((a[0] - edge) as f32, (a[1] - edge) as f32);
        let (x1, y1) = ((b[0] + edge) as f32, (b[1] + edge) as f32);
        out.push(Wire {
            points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
            color: Color::rgba(128, 128, 128, 255).scale(0.3),
            width: 4.0 * scale,
        });
    }
    // The chosen one's lines are on top.
    done.sort_by_key(|d| d.2.a);
    for (from, to, color) in done {
        let (Some(a), Some(b)) = (places.get(from.as_str()), places.get(to.as_str())) else {
            continue;
        };
        let line = format!("{from}->{to}");
        let tuned = tree.lines.iter().find(|l| l.0.eq_ignore_ascii_case(&line));
        let (by, right) = tuned.map_or(([0.0; 2], false), |l| (l.1, l.2));
        let by = by.map(|v| v * scale);
        let gap = (wide as f32 * (1.0 - CARD[0]) / 2.0).max(4.0);
        let (ax, ay) = (a.x as f32 + a.w as f32 / 2.0 + by[0], a.bottom() as f32);
        let (bx, by_) = (b.x as f32 + b.w as f32 / 2.0 + by[0], b.y as f32);
        let below = ay + (b.h as f32 * 0.2) + by[1];
        let over = by_ - (b.h as f32 * 0.12) + by[1];
        let straight = (ax - bx).abs() < 1.0 && over - below < b.h as f32;
        let points = if straight || below >= over {
            vec![
                [ax, ay],
                [ax, below.min(over)],
                [bx, below.min(over)],
                [bx, by_],
            ]
        } else {
            // Past the cards in between: beside the column it goes to.
            let left = bx > ax || (!right && ax == bx);
            let lane = if left {
                b.x as f32 - gap + by[0]
            } else {
                b.right() as f32 + gap + by[0]
            };
            vec![
                [ax, ay],
                [ax, below],
                [lane, below],
                [lane, over],
                [bx, over],
                [bx, by_],
            ]
        };
        out.push(Wire {
            points,
            color,
            width: 4.0 * scale,
        });
    }
    out
}

/// A technology in the tree.
fn card(
    ui: &mut Ui,
    p: &mut Pictures,
    sheet: NodeId,
    r: Rect,
    c: &Card,
    chosen: Option<&str>,
    t: &dyn MenuTexts,
) -> NodeId {
    let b = ui.button(Some(sheet), at(r), "", Alignment::CENTER, StyleRef::None);
    let color = match c.stage {
        Stage::Finished => green(ui),
        Stage::Blocked => red(ui),
        Stage::Open => orange(ui),
    };
    let outer = color.lerp(Color::BLACK, 0.5);
    let plate = ui.custom(Some(b), at(rect(0, 0, r.w, r.h)));
    p.insert(plate, Picture::Plate(INSIDE, outer, 1));
    let head = (r.h as f32 * 0.17) as i32;
    let bar = ui.custom(Some(b), at(rect(0, 0, r.w, head)));
    p.insert(bar, Picture::Plate(outer, outer, 1));
    let grey = Color::rgba(211, 211, 211, 255);
    let done = c.stage == Stage::Finished;
    let ink = if done { super::overview::ink(ui) } else { grey };
    let pad = px(ui, 8.0);
    let (points, tone) = if c.active {
        (t.game("researchinprogress"), green(ui))
    } else if done {
        (t.game("researchfinished"), green(ui))
    } else {
        let text = t.game("researchpoints");
        (text.replace("[amount]", &c.points.1.to_string()), ink)
    };
    let share = if c.active || done { 0.42 } else { 0.25 };
    let right = (r.w as f32 * share) as i32;
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    let place = rect(pad, 1, r.w - right - 2 * pad, head - 2);
    let name = text(ui, b, place, &c.name, hand);
    ui.set_text_color(name, ink);
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_RIGHT);
    let place = rect(r.w - right - pad / 2, 1, right, head - 2);
    let cost = text(ui, b, place, &points, hand);
    ui.set_text_color(cost, tone);
    // What it brings, as much as fits.
    let bottom = if c.active { r.h / 6 } else { 0 };
    let body = rect(
        pad,
        head + pad / 2,
        r.w - 2 * pad,
        r.h - head - pad - bottom,
    );
    let all = c.brings.join("\n");
    let hand = Hand::wrapped("SmallFont", Alignment::TOP_LEFT);
    let words = text(ui, b, body, &all, hand);
    let blue = known(ui, "Blue", Color::rgba(168, 203, 255, 255));
    ui.set_text_color(words, if done { blue } else { grey });
    // German has words that are wider than a card.
    ui.keep_words(words, 0.6);
    if ui.cut_lines(words, "…") {
        ui.set_rich_tooltip(b, Some(format!("‖color:gui.blue‖{all}‖color:end‖")));
    }
    if c.active {
        let place = rect(r.w / 20, r.h - bottom, r.w * 9 / 10, bottom - pad / 2);
        progress(ui, b, place, c, t.game("technologyui.technologyprogress"));
    }
    let glow = ui.frame(
        Some(b),
        at(rect(0, 0, r.w, r.h)),
        StyleRef::Named("InnerGlow"),
    );
    let shine = green(ui).scale(0.8);
    let normal = if chosen == Some(c.id.as_str()) {
        shine
    } else {
        Color::TRANSPARENT
    };
    ui.set_state_colors(glow, [normal, shine, shine, shine, Color::TRANSPARENT]);
    ui.set_focusable(glow, false);
    b
}

fn progress(ui: &mut Ui, parent: NodeId, r: Rect, c: &Card, format: String) {
    let (now, all) = c.points;
    let part = now as f32 / all.max(1) as f32;
    let color = if now >= all { green(ui) } else { orange(ui) };
    let bar = ui.progress_bar(Some(parent), at(r), StyleRef::Default);
    ui.set_progress(bar, part, Some(color));
    let words = format
        .replace("[value1]", &now.to_string())
        .replace("[value2]", &all.to_string());
    let hand = Hand::new("Font", Alignment::CENTER);
    text(ui, bar, rect(2, 0, r.w - 4, r.h), &words, hand);
}

/// The chosen technology in the corner.
fn detail(ui: &mut Ui, built: &mut Built, parent: NodeId, size: Rect, c: &Card, t: &dyn MenuTexts) {
    let w = (size.w / 4).max(px(ui, 400.0)).min(size.w / 2);
    let h = (size.h * 9 / 20).max(px(ui, 350.0)).min(size.h);
    let edge = px(ui, 32.0);
    let place = rect(size.w - w - edge, size.h - h - edge / 2, w, h);
    let frame = ui.frame(Some(parent), at(place), StyleRef::Default);
    ui.set_own_page(frame);
    built.detail = Some(frame);
    let pad = px(ui, 16.0);
    let wide = w - 2 * pad;
    let title = px(ui, 36.0);
    let hand = Hand::new("LargeFont", Alignment::CENTER_LEFT);
    text(ui, frame, rect(pad, pad, wide, title), &c.name, hand);
    let foot = px(ui, 34.0);
    let bar = if c.active { px(ui, 24.0) } else { 0 };
    let body = rect(pad, pad + title, wide, h - 3 * pad - title - foot - bar);
    let l = list(ui, frame, body, pad / 4);
    row_text(ui, l, &c.text, "Font");
    if !c.needs.is_empty() {
        row_text(ui, l, &t.game("technologyprefab.prerequirement"), "Font");
        for (need, there) in &c.needs {
            let line = t.game("listformat").replace("[item]", need);
            let id = row_text(ui, l, &line, "Font");
            let color = if *there { green(ui) } else { red(ui) };
            ui.set_text_color(id, color);
        }
    }
    let y = h - pad - foot;
    if c.active {
        let words = t.game("upgrades.progressformat");
        let words = words
            .replace("[level]", "[value1]")
            .replace("[maxlevel]", "[value2]");
        let place = rect(pad, y - bar - pad / 4, wide, bar);
        progress(ui, frame, place, c, words);
    }
    let done = c.points.0 >= c.points.1;
    let (key, control) = match (c.active, c.stage) {
        (true, _) if done => ("finalizeresearch", Control::StopResearch(false)),
        (true, _) => ("cancel", Control::StopResearch(true)),
        (false, Stage::Finished) => ("researchfinished", Control::Research(String::new())),
        _ => ("researchbutton", Control::Research(c.id.clone())),
    };
    let half = wide / 2;
    let place = rect(pad + (wide - half) / 2, y, half, foot);
    let b = button(ui, frame, place, &t.game(key), "GUIButtonSmall");
    ui.set_enabled(b, c.active || c.stage == Stage::Open);
    built.controls.insert(b, control);
}
