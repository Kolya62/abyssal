// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's outpost as it was built: written when the round there ends,
//! loaded instead of generating another one.
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md` §5.

use std::collections::BTreeMap;
use std::sync::Arc;

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::collections::{HashMap, HashSet};
use abyssal_formats::save::write::gzip;
use abyssal_sim::outpost::saved::{MODULE, OWN, module_element};
use abyssal_sim::outpost::{GeneratedOutpost, PlacedModuleInfo};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::submarine::{Version, parse_version};
use abyssal_sim::{EntityId, EntityKind, MapEntity, Rect, Simulation, Submarine, World};
use abyssal_xml::format::{bool_s, float_s};
use abyssal_xml::lossless::{RawDocument, RawNode};
use abyssal_xml::{Element, RawElement};

use super::moving::Shifts;
use super::outpost::raw;
use crate::campaign::capture::{self, IdMap, ItemIndex, Written};
use crate::campaign::live::Live;
use crate::round::RoundContent;
use crate::services::refit::document::{self, Marks, Supplies};

/// The element in a save.
pub(crate) const ELEMENT: &str = "Outpost";

/// An outpost as it was built. It is some thousand elements and only looked
/// at when the player goes there, so it is kept packed.
#[derive(Clone, PartialEq)]
pub struct Building(Arc<[u8]>);

impl std::fmt::Debug for Building {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Building({} bytes)", self.0.len())
    }
}

impl Building {
    /// Packs the element.
    pub fn new(el: RawElement) -> Self {
        Self(gzip(&RawDocument::bare(el).to_bytes()).into())
    }

    /// The element.
    pub fn element(&self) -> Option<RawElement> {
        let read = abyssal_formats::save::inflate(&self.0).map_err(|e| e.to_string());
        let doc = read.and_then(|b| RawDocument::parse_bytes(&b).map_err(|e| e.to_string()));
        match doc {
            Ok(d) => Some(d.root),
            Err(e) => {
                tracing::error!("the player's outpost cannot be read: {e}");
                None
            }
        }
    }
}

/// The parts of a round an outpost is written from.
pub struct Built<'a> {
    /// The content.
    pub content: &'a RoundContent,
    /// The simulation.
    pub sim: &'a Simulation,
    /// The loaded map entities.
    pub records: &'a World,
    /// The items.
    pub items: &'a ItemIndex,
    /// The state of their components.
    pub live: &'a Live<'a>,
    /// Source elements of items.
    pub sources: &'a HashMap<EntityId, RawElement>,
    /// What was ordered: devices that become others, modules that move.
    pub orders: &'a super::orders::Orders,
}

/// Writes the outpost; `before` is what the round loaded it from.
pub fn build(
    round: &Built<'_>,
    outpost: &GeneratedOutpost,
    before: Option<&Building>,
) -> Result<Building, String> {
    let index = outpost.submarine;
    let subs = &round.records.submarines;
    let record = subs.get(index).ok_or("the outpost is not there")?;
    let prefabs = &round.content.prefabs;
    let loaded = before
        .filter(|_| outpost.loaded)
        .and_then(Building::element);
    let file = outpost.prebuilt.as_ref().and_then(|name| {
        let files = &round.content.outposts.outposts;
        files.iter().find(|f| f.name == *name)
    });
    let (mut root, fresh) = match file {
        Some(f) => (raw(&f.root()), false),
        None => (
            document(round.content, record, outpost, loaded.as_ref()),
            true,
        ),
    };
    let old: Vec<usize> = root
        .elements()
        .filter(|(_, e)| e.is(MODULE))
        .map(|(i, _)| i)
        .collect();
    for i in old.into_iter().rev() {
        root.take_element(i);
    }
    root.drop_holes();
    root.set_name(ELEMENT);
    header(&mut root, record);
    let tags = |id: &str| round.live.prefab_tags(id);
    let written = Written {
        subs,
        items: round.items,
        sources: round.sources,
        prefabs: Some(prefabs),
        prefab_tags: &tags,
    };
    let off: HashSet<EntityId> = record
        .entities
        .iter()
        .filter(|e| e.disabled)
        .map(|e| e.id)
        .collect();
    let mut edit = |mut doc: capture::Doc<'_>| {
        if doc.sub == index {
            switch(doc.root, doc.ids, &off);
        }
        round.live.write(&mut doc);
        crate::campaign::header::write(&mut doc, round.sim, subs, round.items);
    };
    let (ids, _) = capture::regenerate_root(&mut root, index, fresh, &written, &mut edit)?;
    let none = IdMap::default();
    let ids = ids.get(&index).unwrap_or(&none);
    let written = |id: EntityId| ids.0.get(&id).copied();
    let members = Members::of(round, record, outpost);
    let marks = round.orders.exchanges.iter().filter_map(|(id, new)| {
        let mark = Marks {
            pending: Some(new.clone()),
            ..Marks::default()
        };
        Some((written(*id)?, mark))
    });
    let marks: BTreeMap<i64, Marks> = marks.collect();
    if !marks.is_empty() {
        document::write_marks(&mut root, &marks, prefabs);
        let mut issues = Vec::new();
        document::swap_items(&mut root, prefabs, Supplies::InDocument, &mut issues);
        for i in issues {
            tracing::error!("the player's outpost: {i}");
        }
    }
    let (own, hallway) = (&members.own, &members.hallway);
    let shifts = Shifts::new(record, outpost, &round.orders.moves, own, hallway);
    if let Some(s) = &shifts {
        let all = |of: &[Vec<EntityId>]| -> Vec<Vec<i64>> {
            let ids = |ids: &Vec<EntityId>| ids.iter().filter_map(|i| written(*i)).collect();
            of.iter().map(ids).collect()
        };
        // Doors and ladders belong to the walls.
        let fixed: HashSet<i64> = { record.entities.iter() }
            .filter(|e| match &e.kind {
                EntityKind::Item(i) => { prefabs.items.get(i.prefab) }
                    .is_some_and(|p| p.door.is_some() || p.ladder.is_some()),
                _ => false,
            })
            .filter_map(|e| written(e.id))
            .collect();
        s.carry_out(&mut root, &all(own), &all(hallway), &|i| fixed.contains(&i));
    }
    for (k, m) in outpost.modules.iter().enumerate() {
        let by = shifts.as_ref().map_or([0.0; 2], |s| s.module(k));
        let m = &PlacedModuleInfo {
            category: super::shop::category(round.content, m).to_owned(),
            offset: [m.offset[0] + by[0], m.offset[1] + by[1]],
            moved: [m.moved[0] + by[0], m.moved[1] + by[1]],
            ..m.clone()
        };
        let passage = match &shifts {
            Some(s) if s.anew(k) => &[][..],
            _ => &hallway[k],
        };
        let el = module_element(m, &own[k], passage, &written);
        root.insert(k, el);
    }
    root.reset_layout();
    Ok(Building::new(root))
}

/// Notes what is switched off now.
fn switch(root: &mut RawElement, ids: &IdMap, off: &HashSet<EntityId>) {
    let off: HashSet<i64> = off.iter().filter_map(|id| ids.0.get(id).copied()).collect();
    for child in root.children_mut() {
        let RawNode::Element(el) = &mut child.node else {
            continue;
        };
        let id = el.attr("ID").and_then(|v| v.trim().parse::<i64>().ok());
        let Some(id) = id else { continue };
        let now = off.contains(&id);
        let was = el
            .attr("isdisabled")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
        if now != was {
            el.set_attr("IsDisabled", bool_s(now));
        }
    }
}

/// What the loader reads of the root.
fn header(root: &mut RawElement, record: &Submarine) {
    let hulls = record.entities.iter();
    let rects = hulls.filter(|e| matches!(e.kind, EntityKind::Hull(_)));
    let rects: Vec<Rect> = rects.map(|e| e.rect).collect();
    let span = |low: &dyn Fn(&Rect) -> i32, high: &dyn Fn(&Rect) -> i32| {
        let low = rects.iter().map(low).min().unwrap_or(0);
        rects.iter().map(high).max().unwrap_or(0) - low
    };
    let size = [
        span(&|r| r.x, &|r| r.x + r.w),
        span(&|r| r.bottom(), &|r| r.y),
    ];
    for (name, value) in [
        ("name", record.name.clone()),
        ("description", String::new()),
        ("price", "0".to_owned()),
        ("initialsuppliesspawned", "true".to_owned()),
        ("noitems", "false".to_owned()),
        ("type", "Outpost".to_owned()),
        ("ismanuallyoutfitted", "false".to_owned()),
        ("tags", "None".to_owned()),
        ("outposttags", String::new()),
        ("triggeroutpostmissionevents", String::new()),
        ("dimensions", format!("{},{}", size[0], size[1])),
    ] {
        root.set_attr(name, value);
    }
    // Everything below is brought up to this version.
    root.set_attr("gameversion", crate::campaign::TARGET_VERSION);
}

/// The document of an outpost that was made of module files or `loaded`,
/// with the ids of the round.
fn document(
    content: &RoundContent,
    record: &Submarine,
    outpost: &GeneratedOutpost,
    loaded: Option<&RawElement>,
) -> RawElement {
    let own: Vec<&RawElement> = { loaded.into_iter() }
        .flat_map(|l| l.elements().map(|(_, e)| e))
        .collect();
    let mut files: HashMap<u32, (Arc<Element>, Version)> = HashMap::default();
    let mut root = RawElement::new(ELEMENT);
    let there: HashSet<EntityId> = record.entities.iter().map(|e| e.id).collect();
    let mut entities: Vec<&MapEntity> = record.entities.iter().collect();
    entities.sort_by_key(|e| e.id.0);
    for e in entities {
        let el = match outpost.elements.get(&e.id) {
            Some(&(OWN, child)) => match own.get(child as usize) {
                Some(el) => (*el).clone(),
                None => continue,
            },
            Some(&(module, child)) => {
                let (file, version) = files.entry(module).or_insert_with(|| {
                    let f = content.outposts.modules.get(module as usize);
                    let root = f.map(|f| f.root()).unwrap_or_default();
                    let version = root.attr("gameversion").and_then(parse_version);
                    (root, version.unwrap_or_default())
                });
                let Some(source) = file.children.get(child as usize) else {
                    continue;
                };
                let mut el = raw(source);
                capture::update_old(&mut el, &content.prefabs, *version);
                el
            }
            // Items without one are written like others that came later.
            None => match e.kind {
                EntityKind::WayPoint(_) => RawElement::new("WayPoint"),
                _ => continue,
            },
        };
        root.push(as_built(el, e, &content.prefabs, &there));
    }
    for f in &content.outposts.modules {
        f.pack();
    }
    root
}

/// The element of an entity where the generator put it, with what the
/// generator changed.
fn as_built(
    mut el: RawElement,
    e: &MapEntity,
    prefabs: &MapPrefabs,
    there: &HashSet<EntityId>,
) -> RawElement {
    el.set_attr("ID", e.id.0.to_string());
    let links: Vec<String> = e
        .links
        .iter()
        .filter(|l| there.contains(l))
        .map(|l| l.0.to_string())
        .collect();
    let same = |id: Option<EntityId>| id.filter(|i| there.contains(i));
    match &e.kind {
        EntityKind::WayPoint(w) => {
            el.retain_attrs(|a| !a.name.to_ascii_lowercase().starts_with("linkedto"));
            el.set_attr("x", e.rect.x.to_string());
            el.set_attr("y", e.rect.y.to_string());
            el.set_attr("spawn", w.spawn.clone());
            for (name, id) in [("gap", same(w.gap)), ("ladders", same(w.ladder))] {
                match id {
                    Some(id) => el.set_attr(name, id.0.to_string()),
                    None => {
                        el.remove_attr(name);
                    }
                }
            }
            for (i, l) in links.into_iter().enumerate() {
                el.set_attr(&format!("linkedto{i}"), l);
            }
            return el;
        }
        EntityKind::Gap(_) => {}
        _ if links.is_empty() => {
            el.remove_attr("linked");
        }
        _ => el.set_attr("linked", links.join(",")),
    }
    // Sizes that cannot be changed are written as the file has them.
    let old = el.attr("rect").and_then(Rect::parse);
    let mut rect = e.rect;
    let resize = match &e.kind {
        EntityKind::Structure(s) => prefabs.structures.get(s.prefab).map(|p| p.resize),
        EntityKind::Item(i) => prefabs.items.get(i.prefab).map(|p| p.resize),
        _ => None,
    };
    if let (Some(old), Some(resize)) = (old, resize) {
        if !resize[0] {
            rect.w = old.w;
        }
        if !resize[1] {
            rect.h = old.h;
        }
    }
    let text = format!("{},{},{},{}", rect.x, rect.y, rect.w, rect.h);
    el.set_attr("rect", text);
    match &e.kind {
        EntityKind::Structure(s) => {
            let [x, y] = s.texture_offset;
            if s.texture_offset != [0.0; 2] || el.attr("textureoffset").is_some() {
                el.set_attr("TextureOffset", format!("{},{}", float_s(x), float_s(y)));
            }
            if let Some(d) = e.sprite_depth {
                el.set_attr("SpriteDepth", float_s(d));
            }
        }
        EntityKind::Item(i) => {
            if i.non_interactable {
                el.set_attr("NonInteractable", "True");
            }
            if let Some(p) = prefabs.items.get(i.prefab) {
                lights_behind(&mut el, i, p);
            }
        }
        _ => {}
    }
    el
}

/// Lights of an outpost that is drawn behind the submarines.
fn lights_behind(el: &mut RawElement, item: &abyssal_sim::entities::Item, prefab: &ItemPrefab) {
    for (l, def) in item.lights.iter().zip(&prefab.lights) {
        if !l.draw_behind_subs || def.draw_behind_subs {
            continue;
        }
        let name = &prefab.components[def.component].name;
        let before = prefab.components[..def.component].iter();
        let nth = before.filter(|c| c.name == *name).count();
        let of_name = el.elements().filter(|(_, c)| c.name() == name);
        let at = of_name.map(|(i, _)| i).nth(nth);
        if let Some(RawNode::Element(c)) =
            at.and_then(|i| el.children_mut().get_mut(i).map(|c| &mut c.node))
        {
            c.set_attr("DrawBehindSubs", "True");
        }
    }
}

/// What belongs to each module when the round ends. Things that can be
/// carried belong where they are now.
struct Members {
    own: Vec<Vec<EntityId>>,
    hallway: Vec<Vec<EntityId>>,
}

impl Members {
    fn of(round: &Built<'_>, record: &Submarine, outpost: &GeneratedOutpost) -> Self {
        let items = round.items;
        let index = outpost.submarine;
        let mut own: Vec<Vec<EntityId>> = Vec::new();
        let mut hallway = Vec::new();
        for (m, ids) in outpost.modules.iter().zip(&outpost.record_entities) {
            let (a, b) = ids.split_at(m.entities.min(ids.len()));
            own.push(a.to_vec());
            hallway.push(b.to_vec());
        }
        let mut owner: HashMap<EntityId, usize> = HashMap::default();
        let mut passages: HashSet<EntityId> = HashSet::default();
        for (k, ids) in own.iter().enumerate() {
            owner.extend(ids.iter().map(|i| (*i, k)));
        }
        for ids in &hallway {
            passages.extend(ids.iter().copied());
        }
        let mut rooms: Vec<(Rect, usize)> = Vec::new();
        let mut walls: Vec<(Rect, usize)> = Vec::new();
        let mut off: HashSet<EntityId> = HashSet::default();
        let through = |id: EntityId| hallway.iter().position(|h: &Vec<_>| h.contains(&id));
        for e in &record.entities {
            if e.disabled {
                off.insert(e.id);
            }
            let of = |id| owner.get(&id).copied();
            match e.kind {
                EntityKind::Hull(_) => {
                    rooms.extend(of(e.id).or_else(|| through(e.id)).map(|m| (e.rect, m)));
                }
                EntityKind::Structure(_) => walls.extend(of(e.id).map(|m| (e.rect, m))),
                _ => {}
            }
        }
        let wires = round.live.wire_owners();
        // Contents and wires follow what they are in and on.
        let mut follow: Vec<(EntityId, EntityId)> = Vec::new();
        for it in items.iter() {
            if items.holder(it.id).is_some() || items.root_sub(it.id) != Some(index) {
                continue;
            }
            if passages.contains(&it.id) || off.contains(&it.id) {
                continue;
            }
            if let ItemPlace::Container { container, .. } = it.place {
                follow.push((it.id, root_of(items, container)));
                continue;
            }
            if let Some(on) = wires.get(&it.id) {
                follow.push((it.id, *on));
                continue;
            }
            let p = it.body.unwrap_or_else(|| it.rect.center());
            let now = owner.get(&it.id).copied();
            if now.is_some_and(|m| rooms.iter().any(|(r, k)| *k == m && r.contains(p))) {
                continue;
            }
            let prefab = round.content.prefabs.item(&it.identifier);
            let prefab = prefab.and_then(|i| round.content.prefabs.items.get(i));
            let carried = prefab
                .is_some_and(|p| !p.inventory.pickables.is_empty() && p.door.is_none())
                || it.body.is_some();
            let room = rooms.iter().find(|(r, _)| r.contains(p));
            // What the player put up belongs to nobody yet.
            let new = match room.filter(|_| carried || now.is_none()) {
                Some((_, m)) => Some(*m),
                // On the outside of a wall.
                None if now.is_none() => {
                    let wall = walls.iter().find(|(r, _)| r.contains(p));
                    wall.map(|(_, m)| *m)
                }
                None => None,
            };
            if let Some(m) = new {
                owner.insert(it.id, m);
            }
        }
        for (id, on) in follow {
            if let Some(m) = owner.get(&on).copied() {
                owner.insert(id, m);
            }
        }
        // In their old order; what came later is last.
        let mut last: Vec<EntityId> = owner.keys().copied().collect();
        last.sort_unstable_by_key(|i| i.0);
        for (k, ids) in own.iter_mut().enumerate() {
            ids.retain(|i| owner.get(i) == Some(&k));
            let had: HashSet<EntityId> = ids.iter().copied().collect();
            let new = last.iter().filter(|i| owner[*i] == k && !had.contains(i));
            ids.extend(new);
        }
        Self { own, hallway }
    }
}

/// The outermost container.
fn root_of(items: &ItemIndex, mut id: EntityId) -> EntityId {
    for _ in 0..64 {
        match items.get(id).map(|i| i.place) {
            Some(ItemPlace::Container { container, .. }) => id = container,
            _ => break,
        }
    }
    id
}
