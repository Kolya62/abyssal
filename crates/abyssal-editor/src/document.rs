// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The edited submarine: its header and one lossless element for each entity
//! (ADR 0038).
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §1, `06-saving.md` §5,
//! `submarine-format.md` §4, §5 step 7, §8.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::legacy;
use abyssal_sim::submarine::parse_version;
use abyssal_xml::format::{float_s, parse_float_any};
use abyssal_xml::lossless::{RawDocument, RawElement, RawNode};

use crate::grid;

/// The version whose format is written, as in [`Document::new`].
pub const GAME_VERSION: &str = "1.15.41.0";

/// The highest id an entity may have (`submarine-format.md` §4.4).
const MOST_IDS: u16 = 65_532;

/// Why a document cannot be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// It is no XML.
    #[error("{0}")]
    Xml(String),
    /// `gameversion` is no version.
    #[error("invalid game version {0:?}")]
    Version(String),
}

/// One entity for as long as the document is open, also when it was deleted and came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Handle(u32);

/// What an entity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityType {
    /// A wall, a floor, a decoration.
    Structure,
    /// An item.
    Item,
    /// A room.
    Hull,
    /// An opening between rooms.
    Gap,
    /// A waypoint or a spawn point.
    WayPoint,
    /// A submarine that belongs to this one.
    LinkedSubmarine,
}

impl EntityType {
    const ALL: [(&'static str, Self); 6] = [
        ("Structure", Self::Structure),
        ("Item", Self::Item),
        ("Hull", Self::Hull),
        ("Gap", Self::Gap),
        ("WayPoint", Self::WayPoint),
        ("LinkedSubmarine", Self::LinkedSubmarine),
    ];

    /// By the name of an element.
    #[must_use]
    pub fn of(element: &RawElement) -> Option<Self> {
        let known = Self::ALL.iter().find(|(name, _)| element.is(name));
        known.map(|(_, t)| *t)
    }

    /// The name of its element.
    #[must_use]
    pub fn element(self) -> &'static str {
        let known = Self::ALL.iter().find(|(_, t)| *t == self);
        known.map_or("", |(name, _)| name)
    }
}

/// What decides the place of an entity in the list (`02-entity-editing.md` §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// A number for its prefab. `None`: it has no sprite.
    prefab: Option<u32>,
    /// A number for the texture of its sprite.
    texture: Option<u32>,
    /// Its depth, if it is a structure.
    depth: Option<f32>,
    /// It is a wall whose damage is drawn.
    wall: bool,
}

/// An entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Its name in this document.
    pub handle: Handle,
    /// What it is.
    pub kind: EntityType,
    /// What the file says of it.
    pub element: RawElement,
    /// What it looks like, for the order of the list.
    look: Look,
}

impl Entity {
    /// What it looks like.
    #[must_use]
    pub fn look(&self) -> Look {
        self.look
    }

    /// Its id in the file; a linked submarine has none.
    #[must_use]
    pub fn id(&self) -> Option<u16> {
        id_of(&self.element)
    }

    /// Left, top, width and height; Y goes up. `None`: it has no rectangle that can be read.
    #[must_use]
    pub fn rect(&self) -> Option<[i32; 4]> {
        rect_of(&self.element)
    }
}

/// The edited submarine.
#[derive(Debug, Clone)]
pub struct Document {
    /// The header: the root without its children.
    header: RawElement,
    /// In the order of the original's list, which decides what lies above.
    entities: Vec<Entity>,
    /// Children that are no entities: nobody knows them, and they stay.
    others: Vec<RawElement>,
    next: u32,
    /// Numbers for the textures of the prefabs.
    textures: HashMap<Arc<Path>, u32>,
}

fn id_of(element: &RawElement) -> Option<u16> {
    let id = element.attr("ID")?.trim().parse::<u16>().ok();
    id.filter(|id| *id > 0)
}

fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let all: Vec<f32> = { text.split(',') }
        .map(|v| parse_float_any(v.trim()))
        .collect::<Option<_>>()?;
    all.try_into().ok()
}

fn rect_of(element: &RawElement) -> Option<[i32; 4]> {
    let rect = numbers::<4>(element.attr("rect")?)?;
    Some(rect.map(|v| v as i32))
}

/// Moves an entity by whole units: its rectangle or place, and the wire it is.
pub(crate) fn shift(element: &mut RawElement, kind: EntityType, by: [i32; 2]) {
    if by == [0, 0] {
        return;
    }
    match kind {
        EntityType::WayPoint => {
            for (name, by) in ["x", "y"].into_iter().zip(by) {
                let old = element.attr(name).and_then(parse_float_any).unwrap_or(0.0);
                element.set_attr(name, (old as i32 + by).to_string());
            }
        }
        EntityType::LinkedSubmarine => {
            let [x, y] = { element.attr("pos") }
                .and_then(numbers)
                .unwrap_or([0.0; 2]);
            let new = [x + by[0] as f32, y + by[1] as f32].map(float_s);
            element.set_attr("pos", new.join(","));
        }
        _ => {
            if let Some([x, y, w, h]) = rect_of(element) {
                element.set_attr("rect", format!("{},{},{w},{h}", x + by[0], y + by[1]));
            }
        }
    }
    if kind == EntityType::Item {
        for wire in components_mut(element).filter(|c| c.is("Wire")) {
            let Some(nodes) = wire.attr("nodes").map(str::to_owned) else {
                continue;
            };
            let moved = nodes.split(';').enumerate().map(|(i, v)| {
                let by = by[i % 2] as f32;
                parse_float_any(v.trim()).map_or_else(|| v.to_owned(), |n| float_s(n + by))
            });
            let moved: Vec<String> = moved.collect();
            wire.set_attr("nodes", moved.join(";"));
        }
    }
}

/// The child elements of an element, to be changed.
pub(crate) fn components_mut(element: &mut RawElement) -> impl Iterator<Item = &mut RawElement> {
    { element.children_mut().iter_mut() }.filter_map(|c| match &mut c.node {
        RawNode::Element(e) if !e.is_hole() => Some(e),
        _ => None,
    })
}

impl Document {
    /// An empty submarine.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let mut header = RawElement::new("Submarine");
        header.set_attr("gameversion", GAME_VERSION);
        header.set_attr("name", name);
        Self {
            header,
            entities: Vec::new(),
            others: Vec::new(),
            next: 0,
            textures: HashMap::new(),
        }
    }

    /// Opens the text of a submarine file.
    pub fn open(xml: &[u8], prefabs: &MapPrefabs) -> Result<Self, OpenError> {
        let document = RawDocument::parse_bytes(xml).map_err(|e| OpenError::Xml(e.to_string()))?;
        Self::from_root(document.root, prefabs)
    }

    /// Opens a root element: values of older versions become those of this one, and the middle of the rooms becomes
    /// the origin, as when the game loads it.
    pub fn from_root(mut root: RawElement, prefabs: &MapPrefabs) -> Result<Self, OpenError> {
        let written = root.attr("gameversion").map(str::to_owned);
        let version = match &written {
            Some(v) => parse_version(v).ok_or_else(|| OpenError::Version(v.clone()))?,
            None => [0; 4],
        };
        let newest = parse_version(GAME_VERSION).unwrap_or_default();
        if version < newest {
            root.set_attr("gameversion", GAME_VERSION);
        }
        let mut document = Self {
            header: RawElement::new(root.name()),
            entities: Vec::new(),
            others: Vec::new(),
            next: 0,
            textures: HashMap::new(),
        };
        for child in std::mem::take(root.children_mut()) {
            let RawNode::Element(mut element) = child.node else {
                continue;
            };
            if element.is_hole() {
                continue;
            }
            element.reset_layout();
            match EntityType::of(&element) {
                Some(kind) => {
                    legacy::update_old(&mut element, prefabs, version);
                    let look = document.look(kind, &element, prefabs);
                    let place = document.place_for(look);
                    document.insert(place, kind, element, look, None);
                }
                None => document.others.push(element),
            }
        }
        root.reset_layout();
        document.header = root;
        document.recenter();
        Ok(document)
    }

    /// Moves everything so that the middle of the rooms is the origin (`submarine-format.md` §5 step 7).
    fn recenter(&mut self) {
        let rooms = { self.entities.iter() }.filter(|e| e.kind == EntityType::Hull);
        let rooms: Vec<[i32; 4]> = rooms.filter_map(Entity::rect).collect();
        let (Some(left), Some(right), Some(top), Some(bottom)) = (
            rooms.iter().map(|r| r[0]).min(),
            rooms.iter().map(|r| r[0] + r[2]).max(),
            rooms.iter().map(|r| r[1]).max(),
            rooms.iter().map(|r| r[1] - r[3]).min(),
        ) else {
            return;
        };
        let middle = [(left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0];
        let by = grid::truncate(middle).map(|v| -(v as i32));
        for entity in &mut self.entities {
            shift(&mut entity.element, entity.kind, by);
        }
    }

    /// What an element of this kind looks like.
    pub fn look(&mut self, kind: EntityType, element: &RawElement, prefabs: &MapPrefabs) -> Look {
        let [name, identifier] = ["name", "identifier"].map(|n| element.attr(n).unwrap_or(""));
        let identifier = identifier.trim();
        let depth = |own: Option<f32>| {
            let written = element.attr("SpriteDepth").and_then(parse_float_any);
            written.or(own).unwrap_or(1.0)
        };
        let (prefab, sprite, mut look) = match kind {
            EntityType::Structure => {
                let Some(i) = prefabs.find_structure_for_sub(identifier, name) else {
                    return Look::default();
                };
                let prefab = &prefabs.structures[i];
                let sprite = prefab.sprite.as_ref();
                let look = Look {
                    depth: Some(depth(sprite.map(|s| s.depth))),
                    wall: prefab.body && !prefab.platform,
                    ..Look::default()
                };
                (i * 2, sprite, look)
            }
            EntityType::Item => {
                let Some(i) = prefabs.find_item_for_sub(identifier, name) else {
                    return Look::default();
                };
                (i * 2 + 1, prefabs.items[i].sprite.as_ref(), Look::default())
            }
            _ => return Look::default(),
        };
        let Some(sprite) = sprite else {
            return Look::default();
        };
        look.prefab = u32::try_from(prefab).ok();
        if let Some(texture) = &sprite.texture {
            let next = self.textures.len() as u32;
            look.texture = Some(*self.textures.entry(Arc::clone(texture)).or_insert(next));
        }
        look
    }

    /// Where the original puts a new entity into its list (`02-entity-editing.md` §1.2).
    #[must_use]
    pub fn place_for(&self, look: Look) -> usize {
        let all = &self.entities;
        let end = all.len();
        if look.prefab.is_none() {
            return end;
        }
        if look.wall {
            let depth = look.depth.unwrap_or(1.0);
            let deeper = all.iter().position(|e| e.look.depth.unwrap_or(1.0) < depth);
            return deeper.unwrap_or(end);
        }
        let after = |same: &dyn Fn(&Look) -> bool| all.iter().position(|e| same(&e.look));
        after(&|l| l.prefab == look.prefab)
            .or_else(|| after(&|l| l.texture.is_some() && l.texture == look.texture))
            .map_or(end, |i| i + 1)
    }

    /// The header: the attributes of the root.
    #[must_use]
    pub fn header(&self) -> &RawElement {
        &self.header
    }

    /// The header, to be changed.
    pub fn header_mut(&mut self) -> &mut RawElement {
        &mut self.header
    }

    /// What is written although nobody knows what it is.
    #[must_use]
    pub fn others(&self) -> &[RawElement] {
        &self.others
    }

    /// All entities in the order of the list.
    #[must_use]
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// An entity; `None`: it was deleted.
    #[must_use]
    pub fn get(&self, handle: Handle) -> Option<&Entity> {
        self.entities.iter().find(|e| e.handle == handle)
    }

    /// The entity with an id.
    #[must_use]
    pub fn by_id(&self, id: u16) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id() == Some(id))
    }

    /// Its place in the list.
    #[must_use]
    pub fn place(&self, handle: Handle) -> Option<usize> {
        self.entities.iter().position(|e| e.handle == handle)
    }

    /// The first id nobody has; `None`: all are taken.
    #[must_use]
    pub fn free_id(&self) -> Option<u16> {
        let taken: BTreeSet<u16> = self.entities.iter().filter_map(Entity::id).collect();
        (1..MOST_IDS).find(|id| !taken.contains(id))
    }

    pub(crate) fn entity_mut(&mut self, handle: Handle) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.handle == handle)
    }

    /// Puts an entity into the list, with the handle it has or a new one.
    pub(crate) fn insert(
        &mut self,
        place: usize,
        kind: EntityType,
        element: RawElement,
        look: Look,
        handle: Option<Handle>,
    ) -> Handle {
        let handle = handle.unwrap_or_else(|| {
            let new = Handle(self.next);
            self.next += 1;
            new
        });
        let entity = Entity {
            handle,
            kind,
            element,
            look,
        };
        self.entities.insert(place.min(self.entities.len()), entity);
        handle
    }

    pub(crate) fn take(&mut self, handle: Handle) -> Option<(usize, Entity)> {
        let place = self.place(handle)?;
        Some((place, self.entities.remove(place)))
    }

    /// The whole submarine with this header, as a file has it: the entities by their ids (`06-saving.md` §5.4). Linked
    /// submarines, which have none, and what nobody knows come last.
    #[must_use]
    pub fn root(&self, header: RawElement) -> RawElement {
        let mut root = header;
        let mut order: Vec<&Entity> = self.entities.iter().collect();
        order.sort_by_key(|e| e.id().map_or(u32::MAX, u32::from));
        for entity in order {
            root.push(entity.element.clone());
        }
        for other in &self.others {
            root.push(other.clone());
        }
        root
    }

    /// Handles by ids.
    #[must_use]
    pub fn ids(&self) -> HashMap<u16, Handle> {
        { self.entities.iter() }
            .filter_map(|e| Some((e.id()?, e.handle)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
