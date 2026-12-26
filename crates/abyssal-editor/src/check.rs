// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What is likely wrong with a submarine: the report after saving.
//! Rules: `docs/specs/sub-editor/06-saving.md` §2.2.1, §3.

use std::collections::{HashMap, HashSet};

use abyssal_content::container_tags::ContainerTag;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_formats::sub_info::SubType;
use abyssal_sim::entities::Item;
use abyssal_sim::{EntityId, EntityKind, MapEntity, World};

/// More lights than this, or lights with shadows, and it is not saved.
pub const LIGHTS: [usize; 2] = [600, 100];
/// The oxygen a person needs.
const ENOUGH_OXYGEN: f32 = 700.0;
/// The largest submarine the last level has room for, in metres.
const END_SIZE: [f32; 2] = [80.0, 32.0];

/// Something to warn of: a text of the game and what stands in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// The key of the text; it also tells what kind of warning it is.
    pub key: &'static str,
    /// Names and values in it.
    pub args: Vec<(&'static str, String)>,
}

/// What is saved, and as what.
pub struct Subject<'a> {
    /// Its records.
    pub world: &'a World,
    /// The content.
    pub prefabs: &'a MapPrefabs,
    /// Tags of containers and how many of them a submarine should have.
    pub tags: &'a [ContainerTag],
    /// What the submarine is.
    pub kind: SubType,
    /// Its size.
    pub size: [i32; 2],
    /// The kinds of an outpost module.
    pub flags: &'a [String],
    /// All lights and those with shadows.
    pub lights: [usize; 2],
}

struct View<'a> {
    entities: &'a [MapEntity],
    prefabs: &'a MapPrefabs,
}

impl<'a> View<'a> {
    fn items(&self) -> impl Iterator<Item = (&'a MapEntity, &'a Item, &'a ItemPrefab)> + use<'a> {
        let prefabs = self.prefabs;
        self.entities.iter().filter_map(move |e| match &e.kind {
            EntityKind::Item(i) => Some((e, &**i, prefabs.items.get(i.prefab)?.as_ref())),
            _ => None,
        })
    }

    fn hulls(&self) -> impl Iterator<Item = &'a MapEntity> + use<'a> {
        self.entities
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
    }

    /// The room a point is in.
    fn hull_at(&self, [x, y]: [f32; 2]) -> Option<&'a MapEntity> {
        self.hulls().find(|h| {
            let r = &h.rect;
            x > r.x as f32 && x < (r.x + r.w) as f32 && y < r.y as f32 && y > (r.y - r.h) as f32
        })
    }
}

fn has(prefab: &ItemPrefab, component: &str) -> bool {
    prefab
        .components
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(component))
}

/// A value of a component: of the item, or else of its prefab.
fn value<'a>(
    item: &'a Item,
    prefab: &'a ItemPrefab,
    component: &str,
    name: &str,
) -> Option<&'a str> {
    let place = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(component))?;
    let own = item.components.get(place).and_then(Option::as_ref);
    own.and_then(|e| e.attr(name))
        .or_else(|| prefab.components[place].element.attr(name))
}

fn tagged(item: &Item, tag: &str) -> bool {
    item.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

/// The whole report, in the original's order.
#[must_use]
pub fn report(of: &Subject<'_>) -> Vec<Warning> {
    let mut out = Vec::new();
    let mut warn = |key: &'static str, args: Vec<(&'static str, String)>| {
        out.push(Warning { key, args });
    };
    let Some(sub) = of.world.submarines.first() else {
        return out;
    };
    let view = View {
        entities: &sub.entities,
        prefabs: of.prefabs,
    };
    let points = || {
        view.entities.iter().filter_map(|e| match &e.kind {
            EntityKind::WayPoint(w) => Some((e, w)),
            _ => None,
        })
    };
    let player = of.kind == SubType::Player;
    if view.hulls().next().is_none() {
        warn("NoHullsWarning", vec![]);
    }
    let hallway = |f: &String| {
        f.eq_ignore_ascii_case("hallwayvertical") || f.eq_ignore_ascii_case("hallwayhorizontal")
    };
    let hallway = of.kind == SubType::OutpostModule && of.flags.iter().all(hallway);
    if !hallway && !points().any(|(_, w)| w.is_path()) {
        warn("NoWaypointsWarning", vec![]);
    }
    if let Some((e, _)) = points().find(|(e, _)| !e.layer.trim().is_empty()) {
        warn(
            "WaypointInLayerWarning",
            vec![("layername", e.layer.clone())],
        );
    }
    let wet = |e: &&MapEntity| matches!(&e.kind, EntityKind::Hull(h) if h.water > 0.0);
    if view.hulls().any(|e| wet(&e)) {
        warn("WaterInHullsWarning", vec![]);
    }
    let missing = missing_containers(&view, of);
    if !missing.is_empty() {
        warn(
            "ContainerTagUI.CountWarning",
            vec![("tags", missing.join("\n"))],
        );
    }
    if player {
        let alone = view.items().any(|(e, i, p)| {
            let by_tag = value(i, p, "Vent", "linkwithotherventsidortag");
            has(p, "Vent") && by_tag.is_none_or(|t| t.trim().is_empty()) && e.links.is_empty()
        });
        if alone {
            warn("DisconnectedVentsWarning", vec![]);
        }
        for room in short_of_oxygen(&view) {
            warn("LowOxygenOutputWarning", vec![("roomname", room)]);
        }
        let spawns = |name: &str| points().any(|(_, w)| w.spawn.trim() == name);
        if !points().any(|(_, w)| w.is_human_spawn()) {
            warn("NoHumanSpawnpointWarning", vec![]);
        }
        if !spawns("Cargo") {
            warn("NoCargoSpawnpointWarning", vec![]);
        }
        if !view
            .items()
            .any(|(_, i, p)| has(p, "Pump") && tagged(i, "ballast"))
        {
            warn("NoBallastTagsWarning", vec![]);
        }
        if !view.items().any(|(_, i, _)| tagged(i, "hidden")) {
            warn("NoHiddenContainersWarning", vec![]);
        }
        let metres = of.size.map(|s| s as f32 * 0.01);
        if metres[0] > END_SIZE[0] || metres[1] > END_SIZE[1] {
            warn("TooLargeForEndGameWarning", vec![]);
        }
    }
    if of.kind == SubType::OutpostModule {
        for [doors, free] in full_boxes(&view) {
            let args = vec![
                ("doorcount", doors.to_string()),
                ("freeconnectioncount", free.to_string()),
            ];
            warn("InsufficientFreeConnectionsWarning", args);
        }
    }
    let hulls: HashSet<EntityId> = view.hulls().map(|h| h.id).collect();
    let linked =
        |e: &MapEntity| e.links.iter().any(|l| hulls.contains(l)) || touches_a_hull(&view, e);
    if view
        .entities
        .iter()
        .any(|e| matches!(e.kind, EntityKind::Gap(_)) && !linked(e))
    {
        warn("NonLinkedGapsWarning", vec![]);
    }
    let items = view.items().count();
    let structures = view.entities.iter().filter_map(|e| match &e.kind {
        EntityKind::Structure(s) => {
            Some(of.prefabs.structures.get(s.prefab).is_some_and(|p| p.body))
        }
        EntityKind::LinkedSub(_) => Some(false),
        _ => None,
    });
    let (mut all, mut walls) = (0, 0);
    for wall in structures {
        all += 1;
        walls += usize::from(wall);
    }
    for (key, count, most) in [
        ("subeditor.itemcountwarning", items, 3750),
        ("subeditor.structurecountwarning", all, 1500),
        ("subeditor.wallcountwarning", walls, 1500),
        ("subeditor.lightcountwarning", of.lights[0], 450),
        ("subeditor.shadowcastinglightswarning", of.lights[1], 75),
    ] {
        if count > most {
            warn(key, vec![]);
        }
    }
    let paths: HashMap<EntityId, (&MapEntity, bool)> =
        points().map(|(e, w)| (e.id, (e, w.is_path()))).collect();
    if let Some((first, _)) = points().find(|(_, w)| w.is_path()) {
        let (mut seen, mut next) = (HashSet::from([first.id]), vec![first]);
        while let Some(e) = next.pop() {
            for (other, _) in e.links.iter().filter_map(|l| paths.get(l)) {
                if seen.insert(other.id) {
                    next.push(other);
                }
            }
        }
        if paths
            .iter()
            .any(|(id, (_, path))| *path && !seen.contains(id))
        {
            warn("subeditor.DisconnectedWaypointNetworksWarning", vec![]);
        }
    }
    out
}

/// A gap finds its rooms by lying at them.
fn touches_a_hull(view: &View<'_>, gap: &MapEntity) -> bool {
    let r = &gap.rect;
    let middle = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 - r.h as f32 / 2.0];
    let across = matches!(&gap.kind, EntityKind::Gap(g) if g.horizontal);
    let reach = if across {
        [r.w as f32 / 2.0 + 5.0, 0.0]
    } else {
        [0.0, r.h as f32 / 2.0 + 5.0]
    };
    [-1.0, 1.0].iter().any(|side| {
        let at = [middle[0] + side * reach[0], middle[1] + side * reach[1]];
        view.hull_at(at).is_some()
    })
}

/// The names of tags of which there are fewer containers than there should be; the texts are still keys.
fn missing_containers(view: &View<'_>, of: &Subject<'_>) -> Vec<String> {
    let fits = |category: &str| match category.to_ascii_lowercase().as_str() {
        "submarine" => of.kind == SubType::Player,
        "abandonedoutpost" | "ruin" => of.kind == SubType::OutpostModule,
        "enemy" => of.kind == SubType::AiControlled,
        other => crate::header::type_name(of.kind).eq_ignore_ascii_case(other),
    };
    let wanted = of
        .tags
        .iter()
        .filter(|t| t.warn_if_less && fits(&t.category));
    let short = wanted.filter(|t| {
        view.items()
            .filter(|(_, i, _)| tagged(i, &t.identifier))
            .count()
            < t.recommended_amount
    });
    short.map(|t| t.text_identifier().to_owned()).collect()
}

/// Rooms that a generator gives too little oxygen (§3 no. 8).
fn short_of_oxygen(view: &View<'_>) -> Vec<String> {
    let mut short = Vec::new();
    let by_id: HashMap<EntityId, (&MapEntity, &ItemPrefab)> =
        view.items().map(|(e, _, p)| (e.id, (e, p))).collect();
    for (e, i, p) in view.items().filter(|(_, _, p)| has(p, "OxygenGenerator")) {
        let amount = value(i, p, "OxygenGenerator", "generatedamount");
        let amount = amount
            .and_then(|a| a.trim().parse::<f32>().ok())
            .unwrap_or(100.0);
        let vents = { e.links.iter() }
            .filter_map(|l| by_id.get(l))
            .filter(|(_, p)| has(p, "Vent"));
        let rooms: Vec<&MapEntity> = vents
            .filter_map(|(v, _)| {
                let r = &v.rect;
                view.hull_at([r.x as f32 + r.w as f32 / 2.0, r.y as f32 - r.h as f32 / 2.0])
            })
            .collect();
        let volume = |h: &MapEntity| h.rect.w as f32 * h.rect.h as f32;
        let total: f32 = rooms.iter().map(|h| volume(h)).sum();
        let mut flows: Vec<(&MapEntity, f32)> = Vec::new();
        for room in rooms {
            let flow = amount * 100.0 * volume(room) / total.max(1.0);
            match flows.iter_mut().find(|(r, _)| r.id == room.id) {
                Some((_, sum)) => *sum += flow,
                None => flows.push((room, flow)),
            }
        }
        for (room, _) in flows.iter().filter(|(_, flow)| *flow < ENOUGH_OXYGEN) {
            if let EntityKind::Hull(h) = &room.kind {
                short.push(h.room_name.clone());
            }
        }
    }
    short
}

/// Junction boxes whose connections have too few free places for the doors at them (§3 no. 14).
fn full_boxes(view: &View<'_>) -> Vec<[usize; 2]> {
    let mut full = Vec::new();
    let is_door = |id: EntityId| {
        let e = view.entities.iter().find(|e| e.id == id);
        e.is_some_and(|e| match &e.kind {
            EntityKind::Gap(_) => true,
            EntityKind::Item(i) => view
                .prefabs
                .items
                .get(i.prefab)
                .is_some_and(|p| p.door.is_some()),
            _ => false,
        })
    };
    for (e, i, _) in view.items().filter(|(_, _, p)| has(p, "PowerTransfer")) {
        let to = e.links.iter().filter(|l| is_door(**l)).count();
        let from = view
            .items()
            .filter(|(o, ..)| o.links.contains(&e.id) && !e.links.contains(&o.id))
            .count();
        let doors = to + from;
        let tight = i
            .connections
            .iter()
            .find(|c| doors + c.wires.len() > c.max_wires);
        if let Some(c) = tight {
            full.push([doors, c.max_wires.saturating_sub(c.wires.len())]);
        }
    }
    full
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::session;

    #[test]
    fn the_test_submarine_lacks_a_lot() {
        let session = session();
        let tags = [("crate", 2, true), ("rare", 1, false)].map(|(id, amount, warn)| {
            let xml = format!(
                r#"<T><ContainerTag identifier="{id}" category="Submarine" recommendedamount="{amount}" warnifless="{warn}"/></T>"#
            );
            let mut all = Vec::new();
            let root = abyssal_xml::Document::parse(&xml).unwrap().root;
            abyssal_content::container_tags::parse_container_tags(&root, &mut all);
            all.remove(0)
        });
        let mut subject = Subject {
            world: &session.shapes().world,
            prefabs: session.prefabs(),
            tags: &tags,
            kind: SubType::Player,
            size: [9000, 1000],
            flags: &[],
            lights: [451, 3],
        };
        let keys = |s: &Subject<'_>| report(s).iter().map(|w| w.key).collect::<Vec<_>>();
        assert_eq!(
            keys(&subject),
            [
                "NoWaypointsWarning",
                "ContainerTagUI.CountWarning",
                "NoHumanSpawnpointWarning",
                "NoCargoSpawnpointWarning",
                "NoBallastTagsWarning",
                "NoHiddenContainersWarning",
                "TooLargeForEndGameWarning",
                "subeditor.lightcountwarning",
            ]
        );
        assert_eq!(report(&subject)[1].args, [("tags", "crate".to_owned())]);
        // A hallway needs no paths, and nobody starts in it.
        subject.kind = SubType::OutpostModule;
        subject.lights = [0, 0];
        assert!(keys(&subject).is_empty(), "{:?}", keys(&subject));
    }
}
