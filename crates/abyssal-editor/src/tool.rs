// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the mouse and the keys do to the submarine: placing, selecting,
//! moving, resizing.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §2 to §4, §8, §10,
//! `04-hulls-gaps-waypoints.md` §3. It knows no window: the caller says
//! where the mouse is in the world and what it is on.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::lossless::RawElement;

use crate::document::{EntityType, Handle};
use crate::grid::{self, GRID};
use crate::session::Session;
use crate::shapes::{Shape, Sort, rotate};

/// The mouse and the keys in one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    /// Where the mouse is in the world.
    pub at: [f32; 2],
    /// The primary button is held.
    pub held: bool,
    /// It was pressed in this frame.
    pub pressed: bool,
    /// It was released in this frame.
    pub clicked: bool,
    /// The secondary button was released in this frame.
    pub secondary: bool,
    /// The mouse is on a part of the interface or outside the window.
    pub on_gui: bool,
    /// Control is held.
    pub ctrl: bool,
    /// Shift is held.
    pub shift: bool,
    /// Alt is held.
    pub alt: bool,
    /// Space is held.
    pub space: bool,
    /// Someone types into a box.
    pub typing: bool,
    /// Delete was pressed.
    pub delete: bool,
    /// C, X and V were pressed.
    pub copy: [bool; 3],
    /// Arrow keys pressed in this frame, summed; Y up.
    pub arrows: [i32; 2],
    /// Arrow keys held, summed.
    pub arrows_held: [i32; 2],
    /// World units per pixel of the screen, for things that keep their size on it.
    pub unit: f32,
    /// The scale of the interface.
    pub gui: f32,
}

/// What a click places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placing {
    /// A room.
    Hull,
    /// An opening.
    Gap,
    /// A point of a path.
    WayPoint,
    /// A spawn point.
    SpawnPoint,
    /// A structure by its number in the content.
    Structure(usize),
    /// An item by its number.
    Item(usize),
    /// An item assembly by its number in the session.
    Assembly(usize),
}

impl Placing {
    /// The size it has without dragging, and along which axes dragging makes it larger.
    fn size(self, prefabs: &MapPrefabs) -> ([f32; 2], [bool; 2]) {
        let scaled = |size: [f32; 2], scale: f32| size.map(|s| (s * scale).trunc());
        match self {
            Self::Hull | Self::Gap => ([GRID; 2], [true; 2]),
            Self::WayPoint | Self::SpawnPoint | Self::Assembly(_) => ([GRID; 2], [false; 2]),
            Self::Structure(i) => prefabs
                .structures
                .get(i)
                .map_or(([GRID; 2], [false; 2]), |p| {
                    (scaled(p.size, p.scale), p.resize)
                }),
            Self::Item(i) => prefabs.items.get(i).map_or(([GRID; 2], [false; 2]), |p| {
                (scaled(p.size, p.scale), p.resize)
            }),
        }
    }
}

/// A sound the interface plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Something went into a container.
    Put,
    /// It did not fit.
    Refused,
}

/// What is drawn over the submarine because of the mouse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Preview {
    /// Nothing.
    None,
    /// Something is about to be placed: its rectangle (left, top, width, height), and whether the mouse draws it.
    Place(Placing, [f32; 4], bool),
    /// The selection is moved by so much.
    Move([f32; 2]),
    /// A rectangle that selects, from corner to corner.
    Area([f32; 2], [f32; 2]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Resize {
    handle: Handle,
    /// Which corner or edge.
    way: [i32; 2],
    /// The rectangle it had.
    from: [i32; 4],
    /// The one it has now.
    to: [i32; 4],
}

/// The state of the mouse between frames.
#[derive(Debug, Clone, Default)]
pub struct Tool {
    placing: Option<Placing>,
    anchor: Option<[f32; 2]>,
    move_from: Option<[f32; 2]>,
    area_from: Option<[f32; 2]>,
    resize: Option<Resize>,
    /// What a rectangle or a click would select now.
    included: Vec<Handle>,
    hovered: Option<Handle>,
    /// How far the arrows have moved the selection, which is not a command yet.
    nudged: [i32; 2],
    arrows_for: f32,
}

/// How near the mouse has to be to a handle, and its size, in pixels.
const GRAB: f32 = 8.0;
/// The size of a handle in pixels.
pub const HANDLE: f32 = 10.0;
/// After this time a held arrow key moves on.
const ARROW_DELAY: f32 = 0.5;

impl Tool {
    /// Begins to place something, or stops.
    pub fn place(&mut self, what: Option<Placing>) {
        *self = Self {
            placing: what,
            ..Self::default()
        };
    }

    /// What is being placed.
    #[must_use]
    pub fn placing(&self) -> Option<Placing> {
        self.placing
    }

    /// The entity under the mouse.
    #[must_use]
    pub fn hovered(&self) -> Option<Handle> {
        self.hovered
    }

    /// What the pending rectangle or click covers.
    #[must_use]
    pub fn included(&self) -> &[Handle] {
        &self.included
    }

    /// Whether the mouse holds something that the camera must not follow.
    #[must_use]
    pub fn dragging(&self) -> bool {
        self.move_from.is_some() || self.resize.is_some()
    }

    /// The rectangle a handle has given an entity so far.
    #[must_use]
    pub fn resized(&self) -> Option<(Handle, [i32; 4])> {
        self.resize.map(|r| (r.handle, r.to))
    }

    /// How far the arrow keys have moved the selection.
    #[must_use]
    pub fn nudged(&self) -> [i32; 2] {
        self.nudged
    }

    /// Lets go of everything the mouse holds.
    pub fn cancel(&mut self) {
        let placing = self.placing;
        self.place(placing);
    }

    /// One frame of the editing mode.
    pub fn update(&mut self, session: &mut Session, input: &Input, dt: f32) {
        if let Some(what) = self.placing {
            session.selection.clear();
            self.hovered = None;
            self.included.clear();
            self.update_placing(session, input, what);
            return;
        }
        if self.update_resize(session, input) {
            return;
        }
        self.hovered = None;
        if self.move_from.is_none() && self.area_from.is_none() && input.on_gui {
            self.included.clear();
            if !input.typing {
                self.keys(session, input, dt);
            }
            return;
        }
        if !input.typing {
            self.keys(session, input, dt);
        }
        if self.move_from.is_none() {
            self.hovered = session.under(input.at).first().copied();
        }
        self.select(session, input);
    }

    /// Delete, cut, copy, paste and the arrow keys (§4.5, §10).
    fn keys(&mut self, session: &mut Session, input: &Input, dt: f32) {
        let some: Vec<Handle> = session.selection.iter().collect();
        if input.delete {
            session.delete(&some);
        } else if input.ctrl && input.copy[0] {
            session.copy(&some);
        } else if input.ctrl && input.copy[1] {
            session.copy(&some);
            session.delete(&some);
        } else if input.ctrl && input.copy[2] {
            session.paste(input.at);
        }
        let mut by = input.arrows;
        if input.arrows_held == [0, 0] {
            self.arrows_for = 0.0;
            // A command for all steps together, when the keys are up.
            let nudged = std::mem::take(&mut self.nudged);
            session.move_by(nudged);
        } else {
            self.arrows_for += dt;
            if self.arrows_for >= ARROW_DELAY {
                by = input.arrows_held;
            }
        }
        if !session.selection.is_empty() {
            self.nudged = [self.nudged[0] + by[0], self.nudged[1] + by[1]];
        }
    }

    // --- placing ---

    fn drawn(&self, prefabs: &MapPrefabs, what: Placing, at: [f32; 2]) -> [f32; 4] {
        let (size, resize) = what.size(prefabs);
        let mouse = grid::floor(at);
        let Some(anchor) = self.anchor else {
            return [mouse[0], mouse[1], size[0], size[1]];
        };
        let mut drag = [mouse[0] - anchor[0], anchor[1] - mouse[1]];
        let mut corner = anchor;
        for axis in 0..2 {
            if !resize[axis] {
                drag[axis] = size[axis];
                continue;
            }
            match what {
                // An item never becomes smaller than it is.
                Placing::Item(i) => {
                    let least = prefabs.items.get(i).map_or(GRID, |p| p.size[axis]);
                    drag[axis] = drag[axis].max(least);
                }
                // A structure dragged back a little is one cell large, forwards.
                Placing::Structure(_) if drag[axis].abs() < GRID => drag[axis] = GRID,
                _ => {}
            }
            if drag[axis] < 0.0 {
                corner[axis] += if axis == 0 { drag[0] } else { -drag[1] };
                drag[axis] = -drag[axis];
            }
            drag[axis] = drag[axis].max(GRID);
        }
        [corner[0], corner[1], drag[0], drag[1]]
    }

    fn update_placing(&mut self, session: &mut Session, input: &Input, what: Placing) {
        if input.secondary {
            self.place(None);
            return;
        }
        let prefabs = std::sync::Arc::clone(session.prefabs());
        let (_, resize) = what.size(&prefabs);
        let item = matches!(what, Placing::Item(_));
        if item && resize == [false; 2] {
            if input.clicked && !input.on_gui {
                let rect = self.drawn(&prefabs, what, input.at);
                create(session, &prefabs, what, rect);
            }
            return;
        }
        if input.held && !input.on_gui && self.anchor.is_none() {
            self.anchor = Some(grid::floor(input.at));
        }
        let may = matches!(what, Placing::Structure(_)) || !input.on_gui;
        if self.anchor.is_some() && !input.held && may {
            let rect = self.drawn(&prefabs, what, input.at);
            create(session, &prefabs, what, rect);
            self.anchor = None;
            if !input.shift && !item {
                self.place(None);
            }
        }
    }

    // --- selecting and moving ---

    fn select(&mut self, session: &mut Session, input: &Input) {
        if self.move_from.is_none() && self.area_from.is_none() {
            if !input.held || input.space || input.alt {
                return;
            }
            let on_selected = { session.selection.iter() }
                .filter_map(|h| session.shapes().get(h))
                .any(|s| s.is_under(input.at));
            if on_selected {
                self.move_from = Some(input.at);
            }
            self.area_from = Some(input.at);
            return;
        }
        if let Some(from) = self.move_from {
            let by = moved(from, input);
            if by.is_some() {
                self.area_from = None;
            }
            if !input.held {
                self.move_from = None;
                if let Some(by) = by {
                    let by = by.map(|v| v as i32);
                    if input.ctrl {
                        session.duplicate(by);
                    } else {
                        session.move_by(by);
                    }
                }
            }
            // Without a move the button was only clicked.
            if input.held || self.area_from.is_none() {
                return;
            }
        }
        let Some(from) = self.area_from else { return };
        let size = [input.at[0] - from[0], from[1] - input.at[1]];
        let some = if size.iter().any(|s| s.abs() > GRID) {
            session.covered(from, input.at)
        } else {
            session
                .under(input.at)
                .first()
                .copied()
                .into_iter()
                .collect()
        };
        self.included = session.with_groups(some);
        if !input.held {
            let some = std::mem::take(&mut self.included);
            session.choose(&some, input.ctrl);
            self.area_from = None;
        }
    }

    // --- resizing ---

    fn update_resize(&mut self, session: &mut Session, input: &Input) -> bool {
        if let Some(mut resize) = self.resize {
            let Some(shape) = session.shapes().get(resize.handle) else {
                self.resize = None;
                return true;
            };
            resize.to = resized(shape, resize.way, resize.from, input);
            self.resize = Some(resize);
            if !input.held {
                self.resize = None;
                if resize.to != resize.from {
                    session.resize(resize.handle, resize.to);
                }
            }
            return true;
        }
        if !input.pressed || input.on_gui {
            return false;
        }
        let shape = session.primary().and_then(|h| session.shapes().get(h));
        let Some(shape) = shape else { return false };
        let near = |p: &[f32; 2]| {
            let away = (p[0] - input.at[0]).hypot(p[1] - input.at[1]);
            away <= GRAB * input.gui * input.unit
        };
        let all = handles(shape);
        let Some((way, _)) = all.iter().rev().find(|(_, p)| near(p)) else {
            return false;
        };
        let r = &shape.rect;
        let from = [r.x, r.y, r.w, r.h];
        self.resize = Some(Resize {
            handle: shape.handle,
            way: *way,
            from,
            to: from,
        });
        self.move_from = None;
        self.area_from = None;
        self.included.clear();
        true
    }

    /// What is to be drawn for the mouse.
    #[must_use]
    pub fn preview(&self, session: &Session, input: &Input) -> Preview {
        if let Some(what) = self.placing {
            let rect = self.drawn(session.prefabs(), what, input.at);
            return Preview::Place(what, rect, self.anchor.is_some());
        }
        if let Some(by) = self.move_from.and_then(|from| moved(from, input)) {
            return Preview::Move(by);
        }
        match self.area_from {
            Some(from) if self.move_from.is_none() => Preview::Area(from, input.at),
            _ => Preview::None,
        }
    }
}

/// How far a pending move goes; `None`: it is none yet.
fn moved(from: [f32; 2], input: &Input) -> Option<[f32; 2]> {
    let by = [input.at[0] - from[0], input.at[1] - from[1]];
    if input.shift {
        return Some(by);
    }
    let by = grid::truncate(by);
    (by != [0.0, 0.0]).then_some(by)
}

/// The points an entity can be made larger at, and which way each goes (§8).
#[must_use]
pub fn handles(shape: &Shape) -> Vec<([i32; 2], [f32; 2])> {
    if shape.resize == [false; 2] || shape.sort == Sort::Wire {
        return Vec::new();
    }
    let ways = |axis: usize| {
        if shape.resize[axis] {
            &[-1, 1][..]
        } else {
            &[0][..]
        }
    };
    let mut all = Vec::new();
    for &x in ways(0) {
        for &y in ways(1) {
            let half = [shape.rect.w as f32 / 2.0, shape.rect.h as f32 / 2.0];
            all.push((
                [x, y],
                outward(shape, [x as f32 * half[0], y as f32 * half[1]]),
            ));
        }
    }
    all
}

/// From the entity's own frame, relative to its middle, to the world.
fn outward(shape: &Shape, p: [f32; 2]) -> [f32; 2] {
    let mut p = rotate(p, shape.quad.angle);
    for axis in 0..2 {
        if shape.flipped[axis] {
            p[axis] = -p[axis];
        }
    }
    let center = shape.position();
    [center[0] + p[0], center[1] + p[1]]
}

/// The rectangle while a handle is held (§8).
fn resized(shape: &Shape, way: [i32; 2], from: [i32; 4], input: &Input) -> [i32; 4] {
    let [x, y, w, h] = from.map(|v| v as f32);
    let center = shape.position();
    let mut m = [input.at[0] - center[0], input.at[1] - center[1]];
    for axis in 0..2 {
        if shape.flipped[axis] {
            m[axis] = -m[axis];
        }
    }
    let m = rotate(m, -shape.quad.angle);
    let mut m = [m[0] + center[0], m[1] + center[1]];
    if !input.shift {
        m = grid::round(m);
    }
    let (mut left, mut top, mut size) = (x, y, [w, h]);
    match way[0] {
        1 => size[0] = m[0].max(x + GRID) - x,
        -1 => {
            left = m[0].min(x + w - GRID).round_ties_even();
            size[0] = x + w - left;
        }
        _ => {}
    }
    match way[1] {
        -1 => size[1] = y - m[1].min(y - GRID),
        1 => {
            top = m[1].max(y - h + GRID);
            size[1] = top - (y - h);
        }
        _ => {}
    }
    // The middle is where the turned rectangle has it.
    let middle = [
        left + size[0] / 2.0 - center[0],
        top - size[1] / 2.0 - center[1],
    ];
    let middle = outward(shape, middle);
    [
        (middle[0] - size[0] / 2.0) as i32,
        (middle[1] + size[1] / 2.0) as i32,
        size[0] as i32,
        size[1] as i32,
    ]
}

/// Makes a new entity (§2.6, `04-hulls-gaps-waypoints.md` §3.3).
fn create(session: &mut Session, prefabs: &MapPrefabs, what: Placing, rect: [f32; 4]) {
    let [x, y, w, h] = rect.map(|v| v as i32);
    let text = format!("{x},{y},{w},{h}");
    let mut element;
    let kind = match what {
        Placing::Hull => {
            element = RawElement::new("Hull");
            element.set_attr("rect", text);
            session.shown.hulls = true;
            EntityType::Hull
        }
        Placing::Gap => {
            element = RawElement::new("Gap");
            element.set_attr("horizontal", if w < h { "true" } else { "false" });
            element.set_attr("rect", text);
            session.shown.gaps = true;
            EntityType::Gap
        }
        Placing::WayPoint | Placing::SpawnPoint => {
            element = RawElement::new("WayPoint");
            element.set_attr("x", x.to_string());
            element.set_attr("y", y.to_string());
            let spawn = if what == Placing::WayPoint {
                "Path"
            } else {
                "Human"
            };
            element.set_attr("spawn", spawn);
            EntityType::WayPoint
        }
        Placing::Assembly(i) => {
            let all = std::sync::Arc::clone(&session.assemblies);
            if let Some(assembly) = all.get(i) {
                session.place_assembly(assembly, [x, y]);
            }
            return;
        }
        Placing::Structure(i) => {
            let Some(prefab) = prefabs.structures.get(i) else {
                return;
            };
            element = RawElement::new("Structure");
            element.set_attr("name", prefab.name.clone());
            element.set_attr("identifier", prefab.identifier.clone());
            element.set_attr("rect", text);
            EntityType::Structure
        }
        Placing::Item(i) => {
            let Some(prefab) = prefabs.items.get(i) else {
                return;
            };
            element = RawElement::new("Item");
            element.set_attr("name", "");
            element.set_attr("identifier", prefab.identifier.clone());
            element.set_attr("rect", text);
            EntityType::Item
        }
    };
    session.place(kind, element);
}

#[cfg(test)]
mod tests;
