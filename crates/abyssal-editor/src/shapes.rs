// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the entities of the document lie, as the loader sees them: what the
//! mouse is on and what a rectangle covers.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §3.1, §3.2, §3.6.

use std::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::walls::WallGeometry;
use abyssal_sim::{EntityId, EntityKind, IdRemap, MapEntity, Rect, Submarine, World};
use abyssal_xml::Element;

use crate::document::{Document, EntityType, Handle};

/// A distance to the diagonal of stairs that still counts as on them.
const STAIRS_REACH: f32 = 40.0;

/// A box that may be turned about its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turned {
    /// Its middle; Y goes up.
    pub center: [f32; 2],
    /// Half of its width and height.
    pub half: [f32; 2],
    /// By how much it is turned, counter-clockwise, in radians.
    pub angle: f32,
}

pub(crate) fn rotate([x, y]: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [x * c - y * s, x * s + y * c]
}

impl Turned {
    /// The box of a rectangle.
    #[must_use]
    pub fn of(rect: &Rect, angle: f32) -> Self {
        Self {
            center: rect.center(),
            half: [rect.w as f32 / 2.0, rect.h as f32 / 2.0],
            angle,
        }
    }

    /// Whether a point lies inside; the edge does not count.
    #[must_use]
    pub fn contains(&self, p: [f32; 2]) -> bool {
        let d = rotate([p[0] - self.center[0], p[1] - self.center[1]], -self.angle);
        d[0].abs() < self.half[0] && d[1].abs() < self.half[1]
    }

    /// Its corners, one after another around it.
    #[must_use]
    pub fn corners(&self) -> [[f32; 2]; 4] {
        [[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].map(|[x, y]| {
            let d = rotate([x * self.half[0], y * self.half[1]], self.angle);
            [self.center[0] + d[0], self.center[1] + d[1]]
        })
    }

    /// Whether two boxes have a part in common; touching is not enough (§3.6).
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        // Turned rectangles are apart exactly if one of their four directions tells them apart.
        let (a, b) = (self.corners(), other.corners());
        let directions = [self.angle, other.angle]
            .into_iter()
            .flat_map(|angle| [rotate([1.0, 0.0], angle), rotate([0.0, 1.0], angle)]);
        let span = |corners: &[[f32; 2]; 4], d: [f32; 2]| {
            let along = corners.map(|c| c[0] * d[0] + c[1] * d[1]);
            let least = along.iter().copied().fold(f32::INFINITY, f32::min);
            (
                least,
                along.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            )
        };
        for d in directions {
            let ((a0, a1), (b0, b1)) = (span(&a, d), span(&b, d));
            if a1 <= b0 + 1e-3 || b1 <= a0 + 1e-3 {
                return false;
            }
        }
        true
    }
}

/// What the switches of the visibility panel tell apart (`01-screen.md` §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sort {
    /// A structure with a body.
    Wall,
    /// One without.
    Structure,
    /// An item that is no wire.
    Item,
    /// A wire.
    Wire,
    /// A waypoint of a path.
    WayPoint,
    /// A spawn point.
    SpawnPoint,
    /// A room.
    Hull,
    /// An opening.
    Gap,
    /// A submarine that belongs to this one.
    LinkedSubmarine,
}

/// An end of a wire at an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// The item.
    pub item: Handle,
    /// Which end it is, if the file says so.
    pub end: Option<u8>,
    /// It is in no connection: it only hangs on the panel.
    pub hangs: bool,
}

/// An entity as the loader sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Which one it is.
    pub handle: Handle,
    /// Its id in the file (0: none).
    pub id: u16,
    /// Its kind.
    pub kind: EntityType,
    /// Its sort.
    pub sort: Sort,
    /// Its rectangle with the size it is drawn with.
    pub rect: Rect,
    /// The rectangle turned: what a selection covers.
    pub quad: Turned,
    /// What the mouse has to be on.
    pub body: Turned,
    /// Stairs: which way they go (-1, 1); else 0.
    pub stairs: f32,
    /// The depth of its sprite; `None`: it has none.
    pub depth: Option<f32>,
    /// Its layer.
    pub layer: String,
    /// Its subcategory.
    pub subcategory: String,
    /// The item it lies in.
    pub container: Option<Handle>,
    /// It can be made larger along X and Y.
    pub resize: [bool; 2],
    /// Its scale, and that of its prefab.
    pub scale: [f32; 2],
    /// Mirrored along X and Y.
    pub flipped: [bool; 2],
    /// Entities it is linked with.
    pub links: Vec<Handle>,
    /// The door of a gap, or the gap of a door.
    pub companion: Option<Handle>,
    /// A wire: the items at its ends, also those it only hangs on.
    pub ends: Vec<End>,
    /// A wire's points.
    pub nodes: Vec<[f32; 2]>,
    /// A wire with both ends in connections.
    pub connected: bool,
}

impl Shape {
    /// The point others see as its place.
    #[must_use]
    pub fn position(&self) -> [f32; 2] {
        self.rect.center()
    }

    /// Whether the mouse is on the edge of a room or an opening, which is all that counts of them
    /// (`04-hulls-gaps-waypoints.md` §4.2, §5.4).
    fn is_on_edge(&self, p: [f32; 2]) -> bool {
        let band = if self.kind == EntityType::Hull {
            8.0
        } else {
            5.0
        };
        let within = Turned {
            half: self.quad.half.map(|h| (h - band).max(0.0)),
            ..self.quad
        };
        self.quad.contains(p) && !within.contains(p)
    }

    /// Whether the mouse is on it (§3.2).
    #[must_use]
    pub fn is_under(&self, p: [f32; 2]) -> bool {
        if matches!(self.kind, EntityType::Hull | EntityType::Gap) {
            return self.is_on_edge(p);
        }
        if self.stairs == 0.0 {
            return self.body.contains(p);
        }
        let r = &self.rect;
        let inside = p[0] > r.x as f32
            && p[0] < (r.x + r.w) as f32
            && p[1] < r.y as f32
            && p[1] > r.bottom() as f32;
        // The distance to the line from one lower corner to the other upper one.
        let turned = Turned {
            half: [f32::INFINITY; 2],
            ..self.body
        };
        let d = [p[0] - turned.center[0], p[1] - turned.center[1]];
        let d = rotate(d, -self.body.angle);
        let along = [r.w as f32 * self.stairs, r.h as f32];
        let length = along[0].hypot(along[1]).max(1.0);
        let away = (d[0] * along[1] - d[1] * along[0]).abs() / length;
        inside && away < STAIRS_REACH
    }
}

/// All entities as the loader sees them.
#[derive(Debug, Clone, Default)]
pub struct Shapes {
    /// The records the scene is drawn from.
    pub world: World,
    /// In the order of the document's list.
    pub all: Vec<Shape>,
    places: HashMap<Handle, usize>,
    /// Who each record is.
    records: Vec<Option<Handle>>,
    /// What the loader could not read.
    pub issues: Vec<String>,
}

impl Shapes {
    /// Loads the document as the game would. `Err`: it cannot be loaded at all.
    pub fn load(document: &Document, prefabs: &MapPrefabs) -> Result<Self, String> {
        let root = document.root(document.header().clone()).to_element();
        Self::of(document, &root, prefabs)
    }

    fn of(document: &Document, root: &Element, prefabs: &MapPrefabs) -> Result<Self, String> {
        let mut world = World::new();
        let index = { world.load_submarine(root, prefabs, [0.0; 2]) }.map_err(|e| e.to_string())?;
        // The records have ids of their own: the same table as the loader's says which.
        let raw = |e: &Element| e.attr("ID")?.trim().parse::<i32>().ok().map(i64::from);
        let ids = root.children.iter().map(raw);
        let remap = IdRemap::new(ids, world.submarines[index].id_offset);
        let remap = remap.map_err(|e| e.to_string())?;
        let handles: HashMap<EntityId, Handle> = { document.ids().into_iter() }
            .map(|(id, h)| (remap.get(i64::from(id)), h))
            .collect();
        let sub = &world.submarines[index];
        let mut linked = { document.entities().iter() }
            .filter(|e| e.kind == EntityType::LinkedSubmarine)
            .map(|e| e.handle);
        let mut found = HashMap::new();
        let mut records = Vec::with_capacity(sub.entities.len());
        for record in &sub.entities {
            let handle = match record.kind {
                EntityKind::LinkedSub(_) => linked.next(),
                _ => handles.get(&record.id).copied(),
            };
            records.push(handle);
            let Some(handle) = handle else { continue };
            let mut shape = shape(record, handle, &handles, prefabs);
            shape.id = document.get(handle).and_then(|e| e.id()).unwrap_or(0);
            found.insert(handle, shape);
        }
        companions(&mut found, sub, &handles);
        let mut shapes = Self {
            issues: sub.issues.clone(),
            all: Vec::with_capacity(found.len()),
            places: HashMap::new(),
            records,
            world: World::new(),
        };
        for entity in document.entities() {
            if let Some(shape) = found.remove(&entity.handle) {
                shapes.places.insert(entity.handle, shapes.all.len());
                shapes.all.push(shape);
            }
        }
        shapes.world = world;
        Ok(shapes)
    }

    /// How many lights there are, and how many of them cast shadows (`01-screen.md` §4.2).
    #[must_use]
    pub fn lights(&self) -> [usize; 2] {
        let records = self
            .world
            .submarines
            .first()
            .into_iter()
            .flat_map(|s| &s.entities);
        let items = records.filter_map(|r| match &r.kind {
            EntityKind::Item(i) if i.container.is_none() => Some(i),
            _ => None,
        });
        let lights = items
            .flat_map(|i| &i.lights)
            .filter(|l| l.color[3] > 0 && l.range >= 1.0);
        let mut count = [0, 0];
        for light in lights {
            count[0] += 1;
            count[1] += usize::from(light.cast_shadows && !light.draw_behind_subs);
        }
        count
    }

    /// The records to draw: what `shown` refuses is out, `tint` gives some another colour (its own alpha is kept).
    #[must_use]
    pub fn picture(
        &self,
        shown: &dyn Fn(&Shape) -> bool,
        tint: &dyn Fn(Handle) -> Option<[u8; 3]>,
    ) -> World {
        let mut world = self.world.clone();
        // Submarines that are linked are only outlines here.
        world.submarines.truncate(1);
        let Some(sub) = world.submarines.first_mut() else {
            return world;
        };
        for (record, handle) in sub.entities.iter_mut().zip(&self.records) {
            let shape = handle.and_then(|h| self.get(h));
            // What lies in something is drawn with it.
            let within = shape.is_some_and(|s| s.container.is_some());
            record.disabled = !within && !shape.is_some_and(shown);
            let hidden = std::mem::take(&mut record.hidden_in_game);
            let color = match &mut record.kind {
                EntityKind::Structure(s) => &mut s.sprite_color,
                EntityKind::Item(i) => &mut i.sprite_color,
                _ => continue,
            };
            if let Some([r, g, b]) = shape.and_then(|s| tint(s.handle)) {
                *color = [r, g, b, color[3].max(26)];
            }
            if hidden {
                *color = color.map(|c| c / 2);
            }
        }
        world
    }

    /// One of them.
    #[must_use]
    pub fn get(&self, handle: Handle) -> Option<&Shape> {
        self.all.get(*self.places.get(&handle)?)
    }
}

fn shape(
    record: &MapEntity,
    handle: Handle,
    handles: &HashMap<EntityId, Handle>,
    prefabs: &MapPrefabs,
) -> Shape {
    let plain = Turned::of(&record.rect, 0.0);
    let mut shape = Shape {
        handle,
        id: 0,
        kind: EntityType::Gap,
        sort: Sort::Gap,
        rect: record.rect,
        quad: plain,
        body: plain,
        stairs: 0.0,
        depth: None,
        layer: record.layer.clone(),
        subcategory: String::new(),
        container: None,
        resize: [true; 2],
        scale: [record.scale, 1.0],
        flipped: [false; 2],
        links: { record.links.iter() }
            .filter_map(|l| handles.get(l).copied())
            .collect(),
        companion: None,
        ends: Vec::new(),
        nodes: Vec::new(),
        connected: false,
    };
    match &record.kind {
        EntityKind::Structure(s) => {
            shape.kind = EntityType::Structure;
            let Some(prefab) = prefabs.structures.get(s.prefab) else {
                return shape;
            };
            shape.sort = if prefab.body {
                Sort::Wall
            } else {
                Sort::Structure
            };
            let wall = WallGeometry::new(record.rect, prefab, s.flipped, s.rotation, record.scale);
            let turn = if s.flipped[0] == s.flipped[1] {
                -1.0
            } else {
                1.0
            };
            shape.quad.angle = wall.rotation * turn;
            shape.body = Turned {
                center: [
                    plain.center[0] + wall.body_offset[0] * record.scale,
                    plain.center[1] + wall.body_offset[1] * record.scale,
                ],
                half: wall.body_size.map(|s| s / 2.0),
                angle: -wall.body_rotation,
            };
            if prefab.is_stairs() {
                let right =
                    prefab.stair_direction == abyssal_content::prefabs::StairDirection::Right;
                shape.stairs = if right == s.flipped[0] { -1.0 } else { 1.0 };
            }
            let sprite = prefab.sprite.as_ref();
            shape.depth = sprite.map(|sprite| record.sprite_depth.unwrap_or(sprite.depth));
            shape.subcategory.clone_from(&prefab.subcategory);
            shape.resize = prefab.resize;
            shape.scale[1] = prefab.scale;
            shape.flipped = s.flipped;
        }
        EntityKind::Item(i) => {
            shape.kind = EntityType::Item;
            let Some(prefab) = prefabs.items.get(i.prefab) else {
                return shape;
            };
            let wire = prefab.wire.is_some();
            shape.sort = if wire { Sort::Wire } else { Sort::Item };
            shape.quad.angle = -i.rotation.to_radians();
            shape.body.angle = shape.quad.angle;
            let sprite = prefab.sprite.as_ref();
            shape.depth = sprite.map(|sprite| record.sprite_depth.unwrap_or(sprite.depth));
            shape.subcategory.clone_from(&prefab.editing.subcategory);
            shape.container = i.container.and_then(|c| handles.get(&c).copied());
            shape.resize = prefab.resize;
            shape.scale[1] = prefab.scale;
            shape.flipped = i.flipped;
            shape.nodes.clone_from(&i.wire_nodes);
            shape.connected = wire && i.wire_links >= 2;
        }
        EntityKind::Hull(_) => {
            shape.kind = EntityType::Hull;
            shape.sort = Sort::Hull;
        }
        EntityKind::Gap(_) => {}
        EntityKind::WayPoint(w) => {
            shape.kind = EntityType::WayPoint;
            shape.sort = if w.is_path() {
                Sort::WayPoint
            } else {
                Sort::SpawnPoint
            };
            shape.resize = [false; 2];
        }
        EntityKind::LinkedSub(l) => {
            shape.kind = EntityType::LinkedSubmarine;
            shape.sort = Sort::LinkedSubmarine;
            shape.resize = [false; 2];
            let ports = l.linked_to.iter();
            shape.links = ports.filter_map(|p| handles.get(p).copied()).collect();
        }
    }
    shape
}

/// Finds the gaps of doors and the ends of wires.
fn companions(
    found: &mut HashMap<Handle, Shape>,
    sub: &Submarine,
    handles: &HashMap<EntityId, Handle>,
) {
    let mut ends: HashMap<Handle, Vec<End>> = HashMap::new();
    let mut doors = Vec::new();
    for record in &sub.entities {
        let EntityKind::Item(item) = &record.kind else {
            continue;
        };
        let Some(&handle) = handles.get(&record.id) else {
            continue;
        };
        let wires = { item.connections.iter() }
            .flat_map(|c| c.wires.iter().map(|w| (w.wire, w.end, false)));
        let hanging = item.disconnected_wires.iter().map(|w| (*w, None, true));
        for (wire, end, hangs) in wires.chain(hanging) {
            if let Some(wire) = handles.get(&wire) {
                let item = handle;
                ends.entry(*wire)
                    .or_default()
                    .push(End { item, end, hangs });
            }
        }
        let linked = found
            .get(&handle)
            .map(|s| s.links.clone())
            .unwrap_or_default();
        let gap = linked.into_iter().find(|l| {
            let kind = found.get(l).map(|s| s.kind);
            kind == Some(EntityType::Gap)
        });
        doors.extend(gap.map(|gap| (handle, gap)));
    }
    for (wire, at) in ends {
        if let Some(shape) = found.get_mut(&wire) {
            shape.ends = at;
        }
    }
    for (door, gap) in doors {
        for (one, other) in [(door, gap), (gap, door)] {
            if let Some(shape) = found.get_mut(&one) {
                shape.companion = Some(other);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turned_boxes() {
        let turned = |center, half, degrees: f32| Turned {
            center,
            half,
            angle: degrees.to_radians(),
        };
        let a = turned([0.0, 0.0], [10.0, 2.0], 0.0);
        assert!(a.contains([9.0, 1.0]) && !a.contains([10.0, 0.0]) && !a.contains([0.0, 3.0]));
        let up = turned([0.0, 0.0], [10.0, 2.0], 90.0);
        assert!(up.contains([1.0, 9.0]) && !up.contains([9.0, 1.0]));
        assert!(a.overlaps(&up));
        // Beside each other, and only touching.
        assert!(!a.overlaps(&turned([0.0, 5.0], [10.0, 2.0], 0.0)));
        assert!(!a.overlaps(&turned([20.0, 0.0], [10.0, 2.0], 0.0)));
        // Their upright bounds have a part in common, they do not.
        let steep = turned([12.0, 4.0], [10.0, 1.0], -45.0);
        assert!(!a.overlaps(&steep));
        // One within the other.
        assert!(a.overlaps(&turned([1.0, 0.0], [1.0, 1.0], 30.0)));
    }
}
