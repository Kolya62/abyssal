// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the editor draws over the submarine: rooms, openings, points of
//! paths, links, the selection, what the mouse is about to do, the grid.
//! Rules: `docs/specs/sub-editor/01-screen.md` §12, `02-entity-editing.md` §2.7, §12,
//! `04-hulls-gaps-waypoints.md` §4.6, §5.6, §7.7, §9.7.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::SpriteDef;
use abyssal_editor::document::{EntityType, Handle};
use abyssal_editor::grid::GRID;
use abyssal_editor::session::Session;
use abyssal_editor::shapes::{Shape, Sort, Turned};
use abyssal_editor::tool::{self, Input, Placing, Preview, Tool};
use abyssal_render::world::Camera;
use abyssal_ui::{DrawCmd, TextureKey, UiDrawList};

type Rgba = [f32; 4];

const WHITE: Rgba = [1.0; 4];
const RED: Rgba = [0.957, 0.337, 0.337, 1.0];
const BLUE: Rgba = [0.0, 0.0, 1.0, 1.0];
/// The colour the interface marks a selection with.
const MARK: Rgba = [0.0, 0.5, 1.0, 1.0];
const CYAN: Rgba = [0.0, 1.0, 1.0, 1.0];
const GOLD: Rgba = [1.0, 0.843, 0.0, 1.0];
const GREEN: Rgba = [0.0, 0.502, 0.0, 1.0];

fn faded(color: Rgba, by: f32) -> Rgba {
    [color[0], color[1], color[2], color[3] * by]
}

/// Draws in the world, over the picture of the submarine.
pub struct Paint<'a> {
    /// The list of the interface; the panels come after it.
    pub list: &'a mut UiDrawList,
    /// The view.
    pub camera: Camera,
    /// The window.
    pub size: (u32, u32),
    /// The picture with the signs of waypoints.
    pub signs: Option<Arc<Path>>,
}

impl Paint<'_> {
    pub fn at(&self, p: [f32; 2]) -> [f32; 2] {
        self.camera.world_to_screen(p, self.size)
    }

    /// Whether something so large around a point can be seen.
    fn sees(&self, p: [f32; 2], reach: f32) -> bool {
        let [x, y] = self.at(p);
        let reach = reach * self.camera.zoom + 8.0;
        x > -reach && y > -reach && x < self.size.0 as f32 + reach && y < self.size.1 as f32 + reach
    }

    /// A line so many pixels wide.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], color: Rgba, width: f32) {
        let (a, b) = (self.at(a), self.at(b));
        let along = [b[0] - a[0], b[1] - a[1]];
        let length = along[0].hypot(along[1]);
        if length <= 0.0 {
            return;
        }
        self.list.cmds.push(DrawCmd::Rotated {
            texture: TextureKey::White,
            dst: [a[0], a[1] - width / 2.0, length, width],
            src: None,
            color,
            rotation: along[1].atan2(along[0]),
            pivot: a,
        });
    }

    fn outline(&mut self, points: [[f32; 2]; 4], color: Rgba, width: f32) {
        for i in 0..4 {
            self.line(points[i], points[(i + 1) % 4], color, width);
        }
    }

    /// A filled rectangle: left, top, width, height.
    fn fill(&mut self, [x, y, w, h]: [f32; 4], color: Rgba) {
        let a = self.at([x, y]);
        let zoom = self.camera.zoom;
        self.list.rect([a[0], a[1], w * zoom, h * zoom], color);
    }

    /// A sprite over a rectangle in the world, repeated where it is smaller.
    fn sprite(&mut self, sprite: &SpriteDef, area: [f32; 4], scale: f32, color: Rgba) {
        let Some(texture) = &sprite.texture else {
            return;
        };
        let [sx, sy, sw, sh] = sprite.source;
        if sw <= 0.0 || sh <= 0.0 || scale <= 0.0 {
            return;
        }
        let (cell, zoom) = ([sw * scale, sh * scale], self.camera.zoom);
        let count = [0, 1].map(|i| (area[2 + i] / cell[i]).ceil().clamp(1.0, 200.0) as u32);
        for row in 0..count[1] {
            for column in 0..count[0] {
                let off = [column as f32 * cell[0], row as f32 * cell[1]];
                let size = [cell[0].min(area[2] - off[0]), cell[1].min(area[3] - off[1])];
                if size[0] <= 0.0 || size[1] <= 0.0 {
                    continue;
                }
                let at = self.at([area[0] + off[0], area[1] - off[1]]);
                let dst = [at[0], at[1], size[0] * zoom, size[1] * zoom];
                let src = [sx, sy, size[0] / scale, size[1] / scale];
                self.list
                    .quad(TextureKey::File(Arc::clone(texture)), dst, Some(src), color);
            }
        }
    }
}

fn rect_of(shape: &Shape) -> [f32; 4] {
    let r = &shape.rect;
    [r.x, r.y, r.w, r.h].map(|v| v as f32)
}

fn corners([x, y, w, h]: [f32; 4]) -> [[f32; 2]; 4] {
    [[x, y], [x + w, y], [x + w, y - h], [x, y - h]]
}

fn moved(turned: &Turned, by: [f32; 2]) -> [[f32; 2]; 4] {
    turned.corners().map(|[x, y]| [x + by[0], y + by[1]])
}

/// Draws everything there is over the submarine.
pub fn draw(p: &mut Paint<'_>, session: &Session, tool: &Tool, input: &Input, grid: bool) {
    let shapes = session.shapes();
    let selected = |h: Handle| session.selection.contains(h);
    let lit = |h: Handle| tool.hovered() == Some(h) || tool.included().contains(&h);
    for shape in shapes.all.iter().filter(|s| session.is_shown(s)) {
        let reach = shape.rect.w.max(shape.rect.h) as f32;
        let on = (selected(shape.handle), lit(shape.handle));
        match shape.kind {
            EntityType::Hull if p.sees(shape.position(), reach) => {
                hull(p, session, shape, on);
            }
            EntityType::Gap if p.sees(shape.position(), reach) => {
                gap(p, session, shape, on);
            }
            EntityType::WayPoint => waypoint(p, session, shape, on),
            EntityType::Structure | EntityType::Item | EntityType::LinkedSubmarine
                if session.shown.links =>
            {
                links(p, session, shape);
            }
            _ => {}
        }
    }
    let preview = tool.preview(session, input);
    placing(p, session, preview);
    for handle in session.selection.iter() {
        let Some(shape) = shapes.get(handle) else {
            continue;
        };
        let quad = match shape.sort {
            // Rooms and openings have their own marks.
            Sort::Hull | Sort::Gap | Sort::WayPoint | Sort::SpawnPoint => continue,
            Sort::Wall | Sort::Structure => shape.body,
            _ => shape.quad,
        };
        let wide = if shape.kind == EntityType::Item {
            2.0
        } else {
            2.0_f32.min(2.0 * p.camera.zoom).max(1.0)
        };
        if shape.sort == Sort::Wire && shape.connected {
            for ends in shape.nodes.windows(2) {
                p.line(ends[0], ends[1], faded(WHITE, 0.7), 2.0);
            }
            continue;
        }
        p.outline(quad.corners(), WHITE, wide);
    }
    if let Some((_, [x, y, w, h])) = tool.resized() {
        p.outline(corners([x, y, w, h].map(|v| v as f32)), WHITE, 2.0);
    }
    let nudged = tool.nudged().map(|v| v as f32);
    let by = match preview {
        Preview::Move(by) => Some(by),
        _ if nudged != [0.0; 2] => Some(nudged),
        _ => None,
    };
    if let Some(by) = by {
        moving(p, session, by);
    }
    if let Preview::Area(a, b) = preview {
        let (x, y) = (a[0].min(b[0]), a[1].max(b[1]));
        let rect = [x, y, (a[0] - b[0]).abs(), (a[1] - b[1]).abs()];
        p.fill(rect, faded(MARK, 0.1));
        p.outline(corners(rect), MARK, 2.0);
    }
    if grid {
        lines(p);
    }
    // The handles, when one alone is selected.
    let alone = session.primary().filter(|_| session.selection.len() == 1);
    if let Some(shape) = alone.and_then(|h| shapes.get(h)) {
        let side = tool::HANDLE * input.gui;
        for (_, point) in tool::handles(shape) {
            let [x, y] = p.at(point);
            let near = [point[0] - input.at[0], point[1] - input.at[1]];
            let near = near[0].hypot(near[1]) <= side * 0.8 * input.unit;
            let color = faded(WHITE, if near { 1.0 } else { 0.6 });
            p.list
                .rect([x - side / 2.0, y - side / 2.0, side, side], color);
        }
    }
}

fn hull(p: &mut Paint<'_>, session: &Session, shape: &Shape, (selected, lit): (bool, bool)) {
    let rect = rect_of(shape);
    if selected || lit {
        let color = if lit {
            [0.678, 0.847, 0.902, 0.8]
        } else {
            faded(RED, 0.5)
        };
        p.outline(corners(rect), color, 5.0);
    }
    p.fill(rect, faded(BLUE, 0.05));
    p.outline(corners(rect), BLUE, 1.5);
    for other in &shape.links {
        let other = session.shapes().get(*other);
        if let Some(other) = other.filter(|o| o.kind == EntityType::Hull) {
            p.line(shape.position(), other.position(), GREEN, 2.0);
        }
    }
}

fn gap(p: &mut Paint<'_>, session: &Session, shape: &Shape, (selected, lit): (bool, bool)) {
    let [x, y, w, h] = rect_of(shape);
    let element = session.document().get(shape.handle).map(|e| &e.element);
    let across = element
        .and_then(|e| e.attr("horizontal"))
        .map_or(w < h, |v| v.eq_ignore_ascii_case("true"));
    let color = if lit { GOLD } else { RED };
    p.fill([x, y, w, h], faded(color, 0.2));
    let edges = if across {
        [
            [[x, y - 2.0], [x + w, y - 2.0]],
            [[x, y - h + 2.0], [x + w, y - h + 2.0]],
        ]
    } else {
        [
            [[x + 2.0, y], [x + 2.0, y - h]],
            [[x + w - 2.0, y], [x + w - 2.0, y - h]],
        ]
    };
    let wide = (5.0 * p.camera.zoom).max(1.0);
    for [a, b] in edges {
        p.line(a, b, faded(color, 0.6), wide);
    }
    if selected {
        p.outline(corners([x - 5.0, y + 5.0, w + 10.0, h + 10.0]), RED, 1.5);
    }
}

/// The column of a sign in its picture and its colour.
fn sign(spawn: &str) -> (f32, bool) {
    let names = ["path", "human", "enemy", "cargo", "corpse"];
    let place = names
        .iter()
        .position(|n| spawn.trim().eq_ignore_ascii_case(n));
    (place.unwrap_or(1) as f32 * 128.0, place == Some(0))
}

fn waypoint(p: &mut Paint<'_>, session: &Session, shape: &Shape, (selected, lit): (bool, bool)) {
    let at = shape.position();
    let element = session.document().get(shape.handle).map(|e| &e.element);
    let spawn = element.and_then(|e| e.attr("spawn")).unwrap_or("Path");
    let (column, path) = sign(spawn);
    let mut color = if path {
        [0.118, 0.565, 1.0, 1.0]
    } else {
        [0.502, 0.502, 0.502, 1.0]
    };
    if lit {
        color = color.map(|c| c + (1.0 - c) * 0.8);
    }
    for other in &shape.links {
        if let Some(other) = session.shapes().get(*other) {
            p.line(
                at,
                other.position(),
                faded(GREEN, 0.7),
                (5.0 * p.camera.zoom).max(1.0),
            );
        }
    }
    if !p.sees(at, 48.0) {
        return;
    }
    let side = if path { 12.0 } else { 48.0 };
    if selected {
        let r = side * 0.75;
        let mark = Turned {
            center: at,
            half: [r; 2],
            angle: 0.0,
        };
        p.outline(mark.corners(), WHITE, 2.0);
    }
    let [x, y] = p.at(at);
    let side = side * p.camera.zoom;
    let dst = [x - side / 2.0, y - side / 2.0, side, side];
    match &p.signs {
        Some(texture) => {
            let texture = TextureKey::File(Arc::clone(texture));
            p.list
                .quad(texture, dst, Some([column, 0.0, 128.0, 128.0]), color);
        }
        None => p.list.rect(dst, color),
    }
}

fn links(p: &mut Paint<'_>, session: &Session, shape: &Shape) {
    if shape.container.is_some() {
        return;
    }
    for other in shape.links.iter().filter_map(|h| session.shapes().get(*h)) {
        // The gap of a door is linked by itself.
        if shape.companion == Some(other.handle) {
            continue;
        }
        let color = if session.may_link(shape.handle, other.handle) {
            [0.565, 0.933, 0.565, 0.5]
        } else {
            faded(RED, 0.5)
        };
        p.line(shape.position(), other.position(), faded(color, 0.25), 3.0);
        p.line(shape.position(), other.position(), color, 1.0);
    }
    if shape.kind == EntityType::LinkedSubmarine {
        p.outline(shape.quad.corners(), faded(CYAN, 0.6), 2.0);
    }
}

fn placing(p: &mut Paint<'_>, session: &Session, preview: Preview) {
    let Preview::Place(what, rect, drawn) = preview else {
        return;
    };
    let prefabs = session.prefabs();
    let [x, y, w, h] = rect;
    let far = [p.size.0 as f32, p.size.1 as f32];
    let sprite = match what {
        Placing::Structure(i) => { prefabs.structures.get(i) }.and_then(|s| {
            Some((
                s.sprite.as_ref()?,
                s.texture_scale[0] * s.scale,
                s.sprite_color,
            ))
        }),
        Placing::Item(i) => { prefabs.items.get(i) }
            .and_then(|s| Some((s.sprite.as_ref()?, s.scale, s.sprite_color))),
        _ => None,
    };
    if let Some((sprite, scale, color)) = sprite {
        p.sprite(sprite, rect, scale, color.map(|c| f32::from(c) / 255.0));
    }
    if let Placing::Assembly(i) = what
        && let Some(assembly) = session.assemblies.get(i)
    {
        for part in &assembly.parts {
            let [px, py, pw, ph] = part.rect;
            let at = [px + x, py + y, pw, ph];
            let sprite = match part.kind {
                EntityType::Item => { prefabs.item(&part.identifier) }.and_then(|i| {
                    let p = &prefabs.items[i];
                    Some((p.sprite.as_ref()?, p.scale, p.sprite_color))
                }),
                EntityType::Structure => { prefabs.structure(&part.identifier) }.and_then(|i| {
                    let p = &prefabs.structures[i];
                    Some((
                        p.sprite.as_ref()?,
                        p.texture_scale[0] * p.scale,
                        p.sprite_color,
                    ))
                }),
                _ => None,
            };
            match sprite {
                Some((sprite, scale, color)) => {
                    p.sprite(sprite, at, scale, color.map(|c| f32::from(c) / 255.0));
                }
                None => p.outline(corners(at), BLUE, 1.0),
            }
        }
    }
    match what {
        Placing::Structure(_) => {
            p.outline(corners([x - far[0], y, w + 2.0 * far[0], h]), WHITE, 1.0);
            p.outline(corners([x, y + far[1], w, h + 2.0 * far[1]]), WHITE, 1.0);
        }
        Placing::Item(_) => {}
        _ if drawn => p.outline(corners(rect), [0.0, 0.0, 0.545, 1.0], 2.0),
        _ => {
            p.line([x - far[0], y], [x + far[0], y], WHITE, 2.0);
            p.line([x, y - far[1]], [x, y + far[1]], WHITE, 2.0);
        }
    }
}

/// Where the selection would go.
fn moving(p: &mut Paint<'_>, session: &Session, by: [f32; 2]) {
    let prefabs = session.prefabs();
    for shape in session
        .selection
        .iter()
        .filter_map(|h| session.shapes().get(h))
    {
        if shape.sort == Sort::Wire && shape.connected {
            for ends in shape.nodes.windows(2) {
                let ends = [ends[0], ends[1]].map(|q| [q[0] + by[0], q[1] + by[1]]);
                p.line(ends[0], ends[1], WHITE, 2.0);
            }
            continue;
        }
        let element = session.document().get(shape.handle).map(|e| &e.element);
        let identifier = element
            .and_then(|e| e.attr("identifier"))
            .unwrap_or_default();
        let sprite = match shape.kind {
            EntityType::Structure => { prefabs.structure(identifier) }.and_then(|i| {
                let s = &prefabs.structures[i];
                Some((s.sprite.as_ref()?, s.texture_scale[0] * shape.scale[0]))
            }),
            EntityType::Item => { prefabs.item(identifier) }
                .and_then(|i| Some((prefabs.items[i].sprite.as_ref()?, shape.scale[0]))),
            _ => None,
        };
        // Turned things show only where they go.
        if let Some((sprite, scale)) = sprite.filter(|_| shape.quad.angle == 0.0) {
            let [x, y, w, h] = rect_of(shape);
            p.sprite(
                sprite,
                [x + by[0], y + by[1], w, h],
                scale,
                faded(WHITE, 0.8),
            );
        }
        p.outline(moved(&shape.quad, by), WHITE, 2.0);
    }
}

/// The grid (`01-screen.md` §12.1).
fn lines(p: &mut Paint<'_>) {
    let zoom = p.camera.zoom;
    if zoom < 0.5 {
        return;
    }
    let part = if zoom < 1.0 { (zoom - 0.5) * 2.0 } else { 1.0 };
    let color = [0.1, 0.1, 0.1, 0.35 * part];
    let half = [p.size.0 as f32 / zoom / 2.0, p.size.1 as f32 / zoom / 2.0];
    let center = p.camera.position;
    let (least, most) = (
        [center[0] - half[0], center[1] - half[1]],
        [center[0] + half[0], center[1] + half[1]],
    );
    let mut x = (least[0] / GRID).floor() * GRID;
    while x < most[0] + GRID {
        p.line([x, least[1]], [x, most[1]], color, 2.0);
        x += GRID;
    }
    let mut y = (least[1] / GRID).floor() * GRID;
    while y < most[1] + GRID {
        p.line([least[0], y], [most[0], y], color, 2.0);
        y += GRID;
    }
}
