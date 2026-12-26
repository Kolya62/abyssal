// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A visit to the editor: the document with what is selected, shown and
//! remembered, and what the player can do.
//! Rules: `docs/specs/sub-editor/01-screen.md` §6, §7, `02-entity-editing.md` §2 to §4, §9 to §11.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::format::float_s;
use abyssal_xml::lossless::RawElement;

use crate::catalogue::Property;
use crate::document::{Document, EntityType, Handle, components_mut};
use crate::grid;
use crate::history::{Edit, History, Label};
use crate::layers::{LAYER, Layers};
use crate::references::{contents, link, rewrite};
use crate::selection::Selection;
use crate::shapes::{Shape, Shapes, Sort};

/// What is shown: the switches of the visibility panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// Structures with a body.
    pub walls: bool,
    /// Structures without.
    pub structures: bool,
    /// Items that are no wires.
    pub items: bool,
    /// Wires.
    pub wires: bool,
    /// Points of paths.
    pub waypoints: bool,
    /// Spawn points.
    pub spawnpoints: bool,
    /// Lines between linked entities, and linked submarines.
    pub links: bool,
    /// Rooms.
    pub hulls: bool,
    /// Openings.
    pub gaps: bool,
    /// Light and shadow.
    pub lighting: bool,
    /// Subcategories that are not shown.
    pub hidden: HashSet<String>,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            walls: true,
            structures: true,
            items: true,
            wires: true,
            waypoints: false,
            spawnpoints: false,
            links: true,
            hulls: false,
            gaps: false,
            lighting: false,
            hidden: HashSet::new(),
        }
    }
}

impl Shown {
    /// Whether entities of a sort are shown.
    #[must_use]
    pub fn sort(&self, sort: Sort) -> bool {
        match sort {
            Sort::Wall => self.walls,
            Sort::Structure => self.structures,
            Sort::Item => self.items,
            Sort::Wire => self.wires,
            Sort::WayPoint => self.waypoints,
            Sort::SpawnPoint => self.spawnpoints,
            Sort::Hull => self.hulls,
            Sort::Gap => self.gaps,
            Sort::LinkedSubmarine => self.links,
        }
    }
}

/// The name of an entity in the player's language, by its kind and identifier.
pub type Names = Arc<dyn Fn(EntityType, &str) -> String + Send + Sync>;

/// What was copied.
#[derive(Debug, Clone, Default)]
struct Copied {
    /// The elements with the ids they had, and what they are.
    all: Vec<(EntityType, RawElement)>,
    /// Their middle.
    center: [f32; 2],
}

/// A visit to the editor.
pub struct Session {
    document: Document,
    prefabs: Arc<MapPrefabs>,
    names: Names,
    shapes: Shapes,
    history: History,
    /// What is selected.
    pub selection: Selection<Handle>,
    /// The layers.
    pub layers: Layers,
    /// The item assemblies there are.
    pub assemblies: Arc<Vec<crate::assembly::Assembly>>,
    /// The layer that new entities get.
    pub active_layer: Option<String>,
    /// What is shown.
    pub shown: Shown,
    copied: Copied,
    /// Counts changes of the document: who draws it looks whether it is another number.
    revision: u64,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("entities", &self.document.entities().len())
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Begins with a document; `most`: how many commands can be undone.
    #[must_use]
    pub fn new(document: Document, prefabs: Arc<MapPrefabs>, names: Names, most: usize) -> Self {
        let mut session = Self {
            document,
            prefabs,
            names,
            shapes: Shapes::default(),
            history: History::new(most),
            selection: Selection::default(),
            layers: Layers::default(),
            assemblies: Arc::default(),
            active_layer: None,
            shown: Shown::default(),
            copied: Copied::default(),
            revision: 0,
        };
        session.layers.rebuild(&session.document);
        session.changed();
        session
    }

    /// Opens another document: what is shown and the marks of layers stay.
    pub fn open(&mut self, document: Document) {
        self.document = document;
        self.history.clear();
        self.selection.clear();
        self.active_layer = None;
        self.layers.rebuild(&self.document);
        self.changed();
    }

    /// The document.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The document's header, to be changed (`05-sub-info-and-load.md` §1: every control does it at once).
    pub fn header_mut(&mut self) -> &mut RawElement {
        self.document.header_mut()
    }

    /// The content.
    #[must_use]
    pub fn prefabs(&self) -> &Arc<MapPrefabs> {
        &self.prefabs
    }

    /// Where everything lies.
    #[must_use]
    pub fn shapes(&self) -> &Shapes {
        &self.shapes
    }

    /// The commands that can be undone.
    #[must_use]
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Another number after every change.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The name of an entity.
    #[must_use]
    pub fn name(&self, handle: Handle) -> String {
        let Some(entity) = self.document.get(handle) else {
            return "null".to_owned();
        };
        let identifier = match entity.kind {
            EntityType::Hull => "hull",
            EntityType::Gap => "gap",
            EntityType::WayPoint => "waypoint",
            _ => entity.element.attr("identifier").unwrap_or_default(),
        };
        (self.names)(entity.kind, identifier)
    }

    fn changed(&mut self) {
        self.revision += 1;
        match Shapes::load(&self.document, &self.prefabs) {
            Ok(shapes) => self.shapes = shapes,
            // Nothing the editor does should lead here; the last picture stays.
            Err(e) => self.shapes.issues.push(e),
        }
        let gone: Vec<Handle> = { self.selection.iter() }
            .filter(|h| self.document.get(*h).is_none())
            .collect();
        for handle in gone {
            self.selection.remove(handle);
        }
    }

    /// The records of what is shown, for drawing (`01-screen.md` §6); see [`Shapes::picture`].
    #[must_use]
    pub fn picture(&self, tint: &dyn Fn(Handle) -> Option<[u8; 3]>) -> abyssal_sim::World {
        self.shapes.picture(&|shape| self.is_shown(shape), tint)
    }

    /// Whether an entity is drawn.
    #[must_use]
    pub fn is_shown(&self, shape: &Shape) -> bool {
        self.shown.sort(shape.sort)
            && self.layers.shows(&shape.layer)
            && !self.shown.hidden.contains(&shape.subcategory)
    }

    // --- what can be selected ---

    /// Whether an entity can be selected with the mouse (§3.1).
    #[must_use]
    pub fn selectable(&self, shape: &Shape) -> bool {
        self.is_shown(shape)
            && shape.container.is_none()
            // A wire in connections has no body that the mouse could be on.
            && !(shape.sort == Sort::Wire && shape.connected)
    }

    /// The entities under a point, the foremost first (§3.2).
    #[must_use]
    pub fn under(&self, at: [f32; 2]) -> Vec<Handle> {
        let mut found: Vec<(&Shape, f32)> = Vec::new();
        for shape in { self.shapes.all.iter() }.filter(|s| self.selectable(s) && s.is_under(at)) {
            let place = match shape.depth {
                // Without a sprite: before all others.
                None => 0,
                Some(depth) => {
                    let smaller = |(other, d): &&(&Shape, f32)| other.depth.is_none() || *d < depth;
                    found.iter().take_while(smaller).count()
                }
            };
            found.insert(place, (shape, shape.depth.unwrap_or(0.0)));
        }
        found.into_iter().map(|(s, _)| s.handle).collect()
    }

    /// The entities a rectangle between two points covers (§3.6).
    #[must_use]
    pub fn covered(&self, a: [f32; 2], b: [f32; 2]) -> Vec<Handle> {
        let area = crate::shapes::Turned {
            center: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            half: [(a[0] - b[0]).abs() / 2.0, (a[1] - b[1]).abs() / 2.0],
            angle: 0.0,
        };
        let all = self.shapes.all.iter().filter(|s| self.selectable(s));
        all.filter(|s| area.overlaps(&s.quad))
            .map(|s| s.handle)
            .collect()
    }

    /// With all of the layers whose entities belong together (§3.7).
    #[must_use]
    pub fn with_groups(&self, some: Vec<Handle>) -> Vec<Handle> {
        let layers: HashSet<&str> = { some.iter() }
            .filter_map(|h| self.shapes.get(*h))
            .map(|s| s.layer.as_str())
            .filter(|l| self.layers.groups(l))
            .collect();
        let mut all = some;
        for shape in &self.shapes.all {
            if layers.contains(shape.layer.as_str()) && !all.contains(&shape.handle) {
                all.push(shape.handle);
            }
        }
        all
    }

    fn companion(&self, handle: Handle) -> Option<Handle> {
        self.shapes.get(handle)?.companion
    }

    /// Selects one with its door or gap.
    pub fn select(&mut self, handle: Handle) {
        self.selection.add(handle);
        if let Some(other) = self.companion(handle) {
            self.selection.add(other);
        }
    }

    /// Selects these instead of all others, or, with `toggle`, turns each of them round (§3.5).
    pub fn choose(&mut self, some: &[Handle], toggle: bool) {
        if !toggle {
            self.selection = some.iter().copied().collect();
        }
        for &handle in some {
            if toggle && self.selection.contains(handle) {
                self.selection.remove(handle);
                if let Some(other) = self.companion(handle) {
                    self.selection.remove(other);
                }
            } else {
                self.select(handle);
            }
        }
        self.select_wires();
    }

    /// Wires between two selected items are selected too (§3.8).
    fn select_wires(&mut self) {
        let wires = self.shapes.all.iter().filter(|s| s.sort == Sort::Wire);
        let between: Vec<Handle> = wires
            .filter(|w| w.ends.len() >= 2)
            .filter(|w| w.ends.iter().all(|e| self.selection.contains(e.item)))
            .map(|w| w.handle)
            .collect();
        for wire in between {
            self.selection.add(wire);
        }
    }

    /// Selects everything that can be, and the wires in connections (§3.10).
    pub fn select_all(&mut self) {
        let all: Vec<Handle> = { self.shapes.all.iter() }
            .filter(|s| self.selectable(s) || (s.sort == Sort::Wire && s.connected))
            .map(|s| s.handle)
            .collect();
        for handle in all {
            self.select(handle);
        }
    }

    /// Selects everything that comes from the same prefabs as these (§3.10).
    pub fn select_same(&mut self, targets: &[Handle]) {
        let key = |handle: Handle| {
            let entity = self.document.get(handle)?;
            let identifier = entity.element.attr("identifier").unwrap_or_default();
            // Gaps of doors are something else than other gaps.
            let door = entity.kind == EntityType::Gap && self.companion(handle).is_some();
            Some((entity.kind, identifier.to_ascii_lowercase(), door))
        };
        let wanted: HashSet<_> = targets.iter().filter_map(|t| key(*t)).collect();
        let same: Vec<Handle> = { self.shapes.all.iter() }
            .map(|s| s.handle)
            .filter(|h| key(*h).is_some_and(|k| wanted.contains(&k)))
            .collect();
        for handle in same {
            self.select(handle);
        }
    }

    /// The entity whose panel and handles are shown: the first that is no gap of a door (§1.5).
    #[must_use]
    pub fn primary(&self) -> Option<Handle> {
        self.selection.iter().find(|h| {
            let shape = self.shapes.get(*h);
            shape.is_some_and(|s| s.kind != EntityType::Gap || s.companion.is_none())
        })
    }

    // --- commands ---

    fn many(&self, one: &'static str, many: &'static str, some: &[Handle]) -> Label {
        let args = if some.len() > 1 {
            vec![("count", some.len().to_string())]
        } else {
            let name = some
                .first()
                .map_or_else(|| "null".to_owned(), |h| self.name(*h));
            vec![("item", name)]
        };
        let key = if some.len() > 1 { many } else { one };
        Label { key, args }
    }

    /// Changes the document by a command of the caller's.
    pub(crate) fn command(&mut self, label: Label, change: impl FnOnce(&mut Edit<'_>)) {
        let mut edit = Edit::new(&mut self.document);
        change(&mut edit);
        let step = edit.finish(label);
        self.store(step);
    }

    fn store(&mut self, step: crate::history::Step) {
        if !step.is_empty() {
            self.history.store(step);
        }
        self.changed();
    }

    /// Undoes a command.
    pub fn undo(&mut self) -> bool {
        let done = self.history.undo(&mut self.document).is_some();
        if done {
            self.changed();
        }
        done
    }

    /// Does an undone command again.
    pub fn redo(&mut self) -> bool {
        let done = self.history.redo(&mut self.document).is_some();
        if done {
            self.changed();
        }
        done
    }

    /// Goes to the state after so many commands (§11.2).
    pub fn jump(&mut self, commands: usize) {
        while self.history.steps().1 > commands && self.history.undo(&mut self.document).is_some() {
        }
        while self.history.steps().1 < commands && self.history.redo(&mut self.document).is_some() {
        }
        self.changed();
    }

    /// Forgets all commands: another mode began (`01-screen.md` §9).
    pub fn forget(&mut self) {
        self.history.clear();
    }

    /// Moves the selection by whole units (§4.1, §4.2).
    pub fn move_by(&mut self, by: [i32; 2]) {
        let moved: Vec<Handle> = self.selection.iter().collect();
        if moved.is_empty() || by == [0, 0] {
            return;
        }
        let label = self.many("Undo.MovedItem", "Undo.MovedItemsMultiple", &moved);
        let mut edit = Edit::new(&mut self.document);
        shift_all(&mut edit, &self.shapes, &moved, by);
        let step = edit.finish(label);
        self.store(step);
    }

    /// Moves copies of the selection, which become the selection (§4.1).
    pub fn duplicate(&mut self, by: [i32; 2]) {
        let some: Vec<Handle> = self.selection.iter().collect();
        let copied = self.take_copy(&some);
        self.put(&copied, by);
    }

    /// Remembers the selection for [`Self::paste`] (§10.2).
    pub fn copy(&mut self, some: &[Handle]) {
        if !some.is_empty() {
            self.copied = self.take_copy(some);
        }
    }

    /// Whether there is something to paste.
    #[must_use]
    pub fn can_paste(&self) -> bool {
        !self.copied.all.is_empty()
    }

    /// Puts what was copied around a point (§10.3).
    pub fn paste(&mut self, at: [f32; 2]) {
        let copied = self.copied.clone();
        let middle = grid::floor(copied.center);
        let by = grid::floor([at[0] - middle[0], at[1] - middle[1]]);
        self.put(&copied, by.map(|v| v as i32));
    }

    /// These entities with all that lies in them, and the gaps of doors.
    fn with_contents(&self, some: &[Handle]) -> Vec<Handle> {
        let ids = self.document.ids();
        let mut all: Vec<Handle> = Vec::new();
        let mut next: Vec<Handle> = some.iter().rev().copied().collect();
        while let Some(handle) = next.pop() {
            let Some(entity) = self.document.get(handle).filter(|_| !all.contains(&handle)) else {
                continue;
            };
            all.push(handle);
            next.extend(
                self.companion(handle)
                    .filter(|_| entity.kind == EntityType::Item),
            );
            if entity.kind == EntityType::Item {
                let within = contents(&entity.element).into_iter();
                next.extend(within.filter_map(|id| ids.get(&id).copied()));
            }
        }
        all
    }

    /// These entities as they would be copied, with their contents and the wires between them.
    pub(crate) fn copies(&self, some: &[Handle]) -> Vec<(EntityType, RawElement)> {
        self.take_copy(some).all
    }

    /// Adds entities with ids of their own that only know each other.
    pub(crate) fn put_all(&mut self, all: &[(EntityType, RawElement)], by: [i32; 2]) {
        let copied = Copied {
            all: all.to_vec(),
            center: [0.0; 2],
        };
        self.put(&copied, by);
    }

    fn take_copy(&self, some: &[Handle]) -> Copied {
        let mut all = self.with_contents(some);
        // A wire comes along only with all its ends (§10.1 step 5).
        let whole = |h: &Handle| {
            let shape = self.shapes.get(*h);
            shape.is_none_or(|s| s.ends.is_empty() || s.ends.iter().all(|e| all.contains(&e.item)))
        };
        let kept: Vec<Handle> = all.iter().copied().filter(whole).collect();
        all = kept;
        let places = |wires: bool| -> Vec<[f32; 2]> {
            let shapes = all.iter().filter_map(|h| self.shapes.get(*h));
            let shapes = shapes.filter(|s| wires || s.sort != Sort::Wire);
            shapes.map(Shape::position).collect()
        };
        let mut middle = places(false);
        if middle.is_empty() {
            middle = places(true);
        }
        let count = middle.len().max(1) as f32;
        let sum = middle
            .iter()
            .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let elements = all.iter().filter_map(|h| self.document.get(*h));
        Copied {
            all: elements.map(|e| (e.kind, e.element.clone())).collect(),
            center: [sum[0] / count, sum[1] / count],
        }
    }

    /// Adds copies with ids of their own that only know each other.
    fn put(&mut self, copied: &Copied, by: [i32; 2]) {
        if copied.all.is_empty() {
            return;
        }
        let prefabs = Arc::clone(&self.prefabs);
        let layer = self.active_layer.clone();
        let mut edit = Edit::new(&mut self.document);
        let mut ids: HashMap<u16, u16> = HashMap::new();
        let mut made = Vec::new();
        for (kind, element) in &copied.all {
            let Some(handle) = edit.add(*kind, element.clone(), &prefabs) else {
                break;
            };
            let old = element.attr("ID").and_then(|v| v.trim().parse().ok());
            let new = edit
                .document()
                .get(handle)
                .and_then(crate::document::Entity::id);
            ids.extend(old.zip(new));
            made.push(handle);
        }
        for &handle in &made {
            let kind = edit.document().get(handle).map(|e| e.kind);
            let Some(kind) = kind else { continue };
            edit.change(handle, |element| {
                rewrite(element, kind, &|id| ids.get(&id).copied());
                if let Some(layer) = &layer {
                    element.set_attr(LAYER, layer.clone());
                }
            });
            edit.shift(handle, by);
        }
        let mut step = edit.finish(Label::default());
        self.selection = made.iter().copied().collect();
        step.label = self.many("Undo.AddedItem", "Undo.AddedItemsMultiple", &made);
        self.store(step);
        // Contents are no part of a selection.
        let within = |h: &Handle| self.shapes.get(*h).is_some_and(|s| s.container.is_some());
        for handle in made.into_iter().filter(|h| within(h)).collect::<Vec<_>>() {
            self.selection.remove(handle);
        }
    }

    /// Deletes entities with their contents, the gaps of doors, and wires that lead nowhere then (§10.4).
    pub fn delete(&mut self, some: &[Handle]) {
        if some.is_empty() {
            return;
        }
        let label = self.many("Undo.RemovedItem", "Undo.RemovedItemsMultiple", some);
        let mut gone = self.with_contents(some);
        for wire in self.shapes.all.iter().filter(|s| s.sort == Sort::Wire) {
            let loose = wire.ends.iter().all(|e| gone.contains(&e.item));
            if !wire.ends.is_empty() && loose && !gone.contains(&wire.handle) {
                gone.push(wire.handle);
            }
        }
        let ids: HashSet<u16> = { gone.iter() }
            .filter_map(|h| self.document.get(*h)?.id())
            .collect();
        let mut edit = Edit::new(&mut self.document);
        for handle in gone {
            edit.delete(handle);
        }
        let left: Vec<(Handle, EntityType)> = { edit.document().entities().iter() }
            .map(|e| (e.handle, e.kind))
            .collect();
        for (handle, kind) in left {
            // Another entity may get the id later and must not take over its links.
            edit.change(handle, |element| {
                rewrite(element, kind, &|id| (!ids.contains(&id)).then_some(id));
            });
        }
        let step = edit.finish(label);
        self.store(step);
    }

    /// Adds a new entity (§2, `04-hulls-gaps-waypoints.md` §3.3). `None`: all ids are taken.
    pub fn place(&mut self, kind: EntityType, mut element: RawElement) -> Option<Handle> {
        if let Some(layer) = &self.active_layer {
            element.set_attr(LAYER, layer.clone());
        }
        let prefabs = Arc::clone(&self.prefabs);
        let door = kind == EntityType::Item && {
            let index = prefabs.item(element.attr("identifier").unwrap_or_default());
            index.is_some_and(|i| prefabs.items[i].door.is_some())
        };
        let mut edit = Edit::new(&mut self.document);
        let handle = edit.add(kind, element.clone(), &prefabs)?;
        if door {
            add_gap(&mut edit, handle, &element, &prefabs);
        }
        let mut step = edit.finish(Label::default());
        step.label = self.many("Undo.AddedItem", "Undo.AddedItemsMultiple", &[handle]);
        self.store(step);
        Some(handle)
    }

    /// Adds a submarine that belongs to this one (`04-hulls-gaps-waypoints.md` §9.2): `root` is that of its file.
    pub fn add_submarine(
        &mut self,
        root: &RawElement,
        path: &str,
        center: [f32; 2],
    ) -> Option<Handle> {
        let mut element = RawElement::new("LinkedSubmarine");
        for a in root
            .attrs()
            .iter()
            .filter(|a| !a.name.eq_ignore_ascii_case("previewimage"))
        {
            element.set_attr(&a.name, a.value().to_owned());
        }
        element.set_attr("filepath", path);
        element.set_attr("pos", center.map(float_s).join(","));
        for (_, child) in root.elements() {
            element.push(child.clone());
        }
        self.place(EntityType::LinkedSubmarine, element)
    }

    /// Moves everything in the selection to the middle of the cell it is in (§9); not to be undone in the original,
    /// here it is.
    pub fn snap(&mut self) {
        let middle = |v: f32| ((v / grid::GRID).floor() + 0.5) * grid::GRID - v;
        let some: Vec<Handle> = self.selection.iter().collect();
        let label = self.many("Undo.MovedItem", "Undo.MovedItemsMultiple", &some);
        let mut edit = Edit::new(&mut self.document);
        for &handle in &some {
            let Some(shape) = self.shapes.get(handle) else {
                continue;
            };
            match shape.sort {
                Sort::Wall | Sort::Structure | Sort::Item => {
                    let by = shape.position().map(middle).map(|v| v as i32);
                    edit.shift(handle, by);
                    if let Some(gap) = shape.companion.and_then(|g| self.shapes.get(g)) {
                        // The gap gets the middle of its door.
                        let (to, at) = (shape.position(), gap.position());
                        let by = [0, 1].map(|i| (to[i] - at[i]) as i32 + by[i]);
                        edit.shift(gap.handle, by);
                    }
                }
                Sort::Wire => {
                    edit.change(handle, |element| {
                        change_nodes(element, |_, p| p.map(|v| v + middle(v)));
                    });
                }
                _ => {}
            }
        }
        let step = edit.finish(label);
        self.store(step);
    }

    /// Mirrors the selection about its middle (§7.2); `axis` 0: left and right.
    pub fn mirror(&mut self, axis: usize) {
        let some: Vec<Handle> = self.selection.iter().collect();
        let shapes: Vec<&Shape> = some.iter().filter_map(|h| self.shapes.get(*h)).collect();
        let ends = |s: &&Shape| {
            let (at, half) = (
                s.rect.center()[axis],
                [s.rect.w, s.rect.h][axis] as f32 / 2.0,
            );
            [at - half, at + half]
        };
        let all: Vec<f32> = shapes.iter().flat_map(ends).collect();
        let least = all.iter().copied().fold(f32::INFINITY, f32::min);
        let middle = (least + all.iter().copied().fold(f32::NEG_INFINITY, f32::max)) / 2.0;
        let label = self.many("Undo.MovedItem", "Undo.MovedItemsMultiple", &some);
        let prefabs = Arc::clone(&self.prefabs);
        let mut edit = Edit::new(&mut self.document);
        for shape in shapes {
            let handle = shape.handle;
            edit.change(handle, |element| flip(element, shape, axis, &prefabs));
            let mut by = [0, 0];
            by[axis] = ((middle - shape.position()[axis]) * 2.0) as i32;
            if shape.sort == Sort::Wire {
                edit.change(handle, |element| {
                    change_nodes(element, |_, mut p| {
                        p[axis] = 2.0 * middle - p[axis];
                        p
                    });
                });
            } else {
                edit.shift(handle, by);
            }
        }
        let step = edit.finish(label);
        self.store(step);
    }

    /// Mirrors things where they are (§7.3); `axis` 0: left and right.
    pub fn flip(&mut self, some: &[Handle], axis: usize) {
        let label = self.many("Undo.MovedItem", "Undo.MovedItemsMultiple", some);
        let shapes: Vec<Shape> = some
            .iter()
            .filter_map(|h| self.shapes.get(*h).cloned())
            .collect();
        let prefabs = Arc::clone(&self.prefabs);
        self.command(label, |edit| {
            for shape in &shapes {
                edit.change(shape.handle, |element| flip(element, shape, axis, &prefabs));
            }
        });
    }

    /// What a thing may be linked with by its prefab; `None`: it cannot be linked at all.
    #[must_use]
    pub fn allowed_links(&self, handle: Handle) -> Option<Vec<String>> {
        let entity = self.document.get(handle)?;
        let identifier = entity.element.attr("identifier").unwrap_or_default();
        let editing = match entity.kind {
            EntityType::Item => &self.prefabs.items[self.prefabs.item(identifier)?].editing,
            EntityType::Structure => {
                &self.prefabs.structures[self.prefabs.structure(identifier)?].editing
            }
            EntityType::Hull => return Some(vec!["hull".to_owned()]),
            EntityType::WayPoint | EntityType::LinkedSubmarine => return Some(Vec::new()),
            EntityType::Gap => return None,
        };
        editing.linkable.then(|| editing.allowed_links.clone())
    }

    /// Gives an entity another rectangle, as the handles do (§8).
    pub fn resize(&mut self, handle: Handle, rect: [i32; 4]) {
        let label = self.many("Undo.ResizedItem", "Undo.ResizedItem", &[handle]);
        let mut edit = Edit::new(&mut self.document);
        edit.change(handle, |element| {
            let [x, y, w, h] = rect;
            element.set_attr("rect", format!("{x},{y},{w},{h}"));
            if element.is("Gap") {
                element.set_attr("horizontal", if w < h { "true" } else { "false" });
            }
        });
        let step = edit.finish(label);
        self.store(step);
    }

    /// Sets a property of several entities, or of the same component of several items (§11.3). `part`: the number of the
    /// component in the prefab. Whether the value was one of the property.
    pub fn set_property(
        &mut self,
        some: &[Handle],
        part: Option<usize>,
        property: &'static Property,
        value: &str,
    ) -> bool {
        let mut args = vec![("property", property.name.to_owned())];
        if some.len() > 1 {
            args.push(("count", some.len().to_string()));
        } else {
            args.push((
                "item",
                some.first().map_or_else(String::new, |h| self.name(*h)),
            ));
        }
        args.push(("value", property.text(value).unwrap_or_default()));
        let key = match some.len() {
            0 | 1 => "Undo.ChangedProperty",
            _ => "Undo.ChangedPropertyMultiple",
        };
        let prefabs = Arc::clone(&self.prefabs);
        let mut edit = Edit::new(&mut self.document);
        let mut fits = true;
        for &handle in some {
            let prefab = edit.document().get(handle).and_then(|e| {
                let index = prefabs.item(e.element.attr("identifier")?.trim())?;
                prefabs.items.get(index)
            });
            let done = edit.change(handle, |element| {
                crate::panel::put(element, prefab.map(|p| &**p), part, property, value)
            });
            fits &= done == Some(true);
        }
        let step = edit.finish(Label { key, args });
        if fits || !step.is_empty() {
            self.store(step);
        }
        fits
    }

    /// Gives entities another layer; empty: none (`01-screen.md` §7.4). It cannot be undone, as in the original.
    pub fn set_layer(&mut self, some: &[Handle], layer: &str) {
        for &handle in some {
            if let Some(entity) = self.document.entity_mut(handle) {
                entity.element.set_attr(LAYER, layer);
            }
        }
        self.layers.add(layer, true, false);
        self.changed();
    }

    /// The entities of a layer.
    #[must_use]
    pub fn of_layer(&self, layer: &str) -> Vec<Handle> {
        let all = self.shapes.all.iter().filter(|s| s.layer == layer);
        all.map(|s| s.handle).collect()
    }

    /// Whether the prefabs of two linked entities know each other (`03-properties.md` §6.2).
    #[must_use]
    pub fn may_link(&self, a: Handle, b: Handle) -> bool {
        // Its identifier, its tags and what it may be linked with.
        let of = |handle: Handle| -> Option<(EntityType, String, Vec<String>, Vec<String>)> {
            let entity = self.document.get(handle)?;
            let identifier = entity.element.attr("identifier").unwrap_or_default();
            let (tags, allowed) = match entity.kind {
                EntityType::Item => { self.prefabs.item(identifier) }
                    .map(|i| &self.prefabs.items[i])
                    .map(|p| (p.tags.clone(), p.editing.allowed_links.clone())),
                EntityType::Structure => { self.prefabs.structure(identifier) }
                    .map(|i| &self.prefabs.structures[i])
                    .map(|p| (p.tags.clone(), p.editing.allowed_links.clone())),
                EntityType::Hull => {
                    return Some((entity.kind, "hull".into(), vec![], vec!["hull".into()]));
                }
                kind => return Some((kind, kind.element().to_lowercase(), vec![], vec![])),
            }?;
            Some((entity.kind, identifier.to_owned(), tags, allowed))
        };
        let (Some(a), Some(b)) = (of(a), of(b)) else {
            return false;
        };
        let knows = |list: &[String], word: &str| list.iter().any(|w| w.eq_ignore_ascii_case(word));
        let one_way = |a: &(EntityType, String, Vec<String>, Vec<String>),
                       b: &(EntityType, String, Vec<String>, Vec<String>)| {
            knows(&a.3, &b.1) || b.2.iter().any(|t| knows(&a.3, t))
        };
        let kind = match b.0 {
            EntityType::Structure => "structure",
            EntityType::Item => "item",
            _ => "",
        };
        (!kind.is_empty() && knows(&a.3, kind)) || one_way(&a, &b) || one_way(&b, &a)
    }

    /// Links two entities, or takes the link away (`03-properties.md` §6.1).
    pub fn toggle_link(&mut self, a: Handle, b: Handle, remove: bool) {
        let ids = [a, b].map(|h| self.document.get(h).and_then(crate::document::Entity::id));
        let [Some(id_a), Some(id_b)] = ids else {
            return;
        };
        let linked =
            |h: Handle, other: Handle| self.shapes.get(h).is_some_and(|s| s.links.contains(&other));
        let there = linked(a, b) || linked(b, a);
        for (handle, id) in [(a, id_b), (b, id_a)] {
            if let Some(entity) = self.document.entity_mut(handle) {
                if there || remove {
                    let (kind, element) = (entity.kind, &mut entity.element);
                    let mut only_links = RawElement::new("Item");
                    only_links.set_attr("linked", element.attr("linked").unwrap_or_default());
                    rewrite(&mut only_links, kind, &|i| (i != id).then_some(i));
                    match only_links.attr("linked") {
                        Some(left) => element.set_attr("linked", left.to_owned()),
                        None => {
                            element.remove_attr("linked");
                        }
                    }
                } else {
                    link(&mut entity.element, id);
                }
            }
        }
        self.changed();
    }
}

/// Moves entities; wires follow the items they are at (`02-entity-editing.md` §4.2).
fn shift_all(edit: &mut Edit<'_>, shapes: &Shapes, moved: &[Handle], by: [i32; 2]) {
    for &handle in moved {
        if shapes
            .get(handle)
            .is_none_or(|s| s.sort != Sort::Wire || s.ends.is_empty())
        {
            edit.shift(handle, by);
        }
    }
    let by = by.map(|v| v as f32);
    for wire in shapes
        .all
        .iter()
        .filter(|s| s.sort == Sort::Wire && !s.ends.is_empty())
    {
        let last = wire.nodes.len().saturating_sub(1);
        let whole = moved.contains(&wire.handle);
        // Which point is at which item.
        let at: Vec<(usize, Handle)> = { wire.ends.iter() }
            .map(|e| {
                let place = match e.end {
                    Some(0) => 0,
                    Some(_) => last,
                    None => nearest_end(wire, shapes.get(e.item)),
                };
                (place, e.item)
            })
            .collect();
        if !whole && !at.iter().any(|(_, item)| moved.contains(item)) {
            continue;
        }
        edit.change(wire.handle, |element| {
            change_nodes(element, |i, p| {
                let item = at
                    .iter()
                    .find(|(place, _)| *place == i)
                    .map(|(_, item)| *item);
                let goes = match item {
                    Some(item) if whole && !moved.contains(&item) => {
                        // It stays in the connection of an item that stays.
                        shapes.get(item).is_none_or(|s| !s.quad.contains(p))
                    }
                    Some(item) => whole || moved.contains(&item),
                    None => whole,
                };
                if goes {
                    [p[0] + by[0], p[1] + by[1]]
                } else {
                    p
                }
            });
        });
    }
}

fn nearest_end(wire: &Shape, item: Option<&Shape>) -> usize {
    let last = wire.nodes.len().saturating_sub(1);
    let (Some(item), Some(first), Some(end)) = (item, wire.nodes.first(), wire.nodes.last()) else {
        return 0;
    };
    let to = item.position();
    let far = |p: &[f32; 2]| (p[0] - to[0]).hypot(p[1] - to[1]);
    if far(end) < far(first) { last } else { 0 }
}

/// Changes the points of a wire; `change` gets the number and the place of each.
pub(crate) fn change_nodes(
    element: &mut RawElement,
    mut change: impl FnMut(usize, [f32; 2]) -> [f32; 2],
) {
    for wire in components_mut(element).filter(|c| c.is("Wire")) {
        let Some(text) = wire.attr("nodes") else {
            continue;
        };
        let numbers: Vec<f32> = { text.split(';') }
            .map(|v| abyssal_xml::format::parse_float_any(v.trim()).unwrap_or(0.0))
            .collect();
        let points = numbers.as_chunks::<2>().0.iter().enumerate();
        let now: Vec<String> = points
            .flat_map(|(i, p)| change(i, *p).map(float_s))
            .collect();
        wire.set_attr("nodes", now.join(";"));
    }
}

/// Mirrors an entity in its place (§7.1).
fn flip(element: &mut RawElement, shape: &Shape, axis: usize, prefabs: &MapPrefabs) {
    let name = ["flippedx", "flippedy"][axis];
    let toggle = |element: &mut RawElement| {
        if shape.flipped[axis] {
            element.remove_attr(name);
        } else {
            element.set_attr(name, "true");
        }
    };
    match shape.kind {
        EntityType::Structure => toggle(element),
        EntityType::Item => {
            let index = prefabs.item(element.attr("identifier").unwrap_or_default().trim());
            let Some(prefab) = index.and_then(|i| prefabs.items.get(i)) else {
                return;
            };
            if !prefab.can_flip[axis] {
                return;
            }
            toggle(element);
            let turned = element
                .attr("Rotation")
                .and_then(abyssal_xml::format::parse_float_any);
            if let Some(degrees) = turned.filter(|d| prefab.allow_rotating && *d != 0.0) {
                element.set_attr("Rotation", float_s(-degrees));
            }
        }
        _ => {}
    }
}

/// A door gets the opening it closes (`doors.md` §3.4).
fn add_gap(edit: &mut Edit<'_>, door: Handle, element: &RawElement, prefabs: &MapPrefabs) {
    let horizontal = { prefabs.item(element.attr("identifier").unwrap_or_default().trim()) }
        .and_then(|i| prefabs.items[i].door.as_ref())
        .is_some_and(|d| d.horizontal);
    let mut gap = RawElement::new("Gap");
    gap.set_attr("ID", "");
    gap.set_attr("horizontal", if horizontal { "false" } else { "true" });
    gap.set_attr("HiddenInGame", "false");
    gap.set_attr("IsDisabled", "false");
    gap.set_attr(LAYER, element.attr(LAYER).unwrap_or_default());
    gap.set_attr("rect", element.attr("rect").unwrap_or_default());
    let made = edit.add(EntityType::Gap, gap, prefabs);
    let id = made.and_then(|g| edit.document().get(g)?.id());
    if let Some(id) = id {
        edit.change(door, |element| link(element, id));
    }
}

#[cfg(test)]
pub(crate) mod tests;
