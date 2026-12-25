// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outposts that a save keeps as they were built (Home & Harbor): the
//! records of their modules, and loading one instead of generating it.
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md` §5.

use abyssal_core::collections::{HashMap, HashSet};
use abyssal_core::random::GameRng;
use abyssal_xml::format::float_s;
use abyssal_xml::{Element, RawElement, values};

use super::build::{Builder, Meta, ModBuild};
use super::extend::{Addition, Changes};
use super::geometry::BRect;
use super::select::PickContext;
use super::{GeneratedOutpost, OutpostError, OutpostRequest, PlacedModuleInfo};
use super::{apply_faction_layers, available_modules, hide_subcategories, next_hidden_position};
use crate::entities::{EntityKind, Rect};
use crate::submarine::file_id;
use crate::{EntityId, IdRemap, World};
use abyssal_content::outposts::modules::{Sides, id_eq};
use abyssal_content::outposts::params::LocationType;

/// Stands for the saved outpost itself in [`GeneratedOutpost::elements`].
pub const OWN: u32 = u32::MAX;
/// The element of a module's record.
pub const MODULE: &str = "PlacedModule";
/// The names of the sides in a save.
const SIDES: [(Sides, &str); 4] = [
    (Sides::RIGHT, "Right"),
    (Sides::LEFT, "Left"),
    (Sides::TOP, "Top"),
    (Sides::BOTTOM, "Bottom"),
];

fn sides_text(sides: Sides) -> String {
    let named = SIDES.iter().filter(|(s, _)| sides.0 & s.0 != 0);
    let names: Vec<&str> = named.map(|(_, n)| *n).collect();
    if names.is_empty() {
        return "None".to_owned();
    }
    names.join(", ")
}

fn sides_of(text: &str) -> Sides {
    let mut out = 0;
    for name in text.split(',').map(str::trim) {
        for (side, _) in SIDES.iter().filter(|(_, n)| id_eq(n, name)) {
            out |= side.0;
        }
    }
    Sides(out)
}

fn pair(v: [f32; 2]) -> String {
    format!("{},{}", float_s(v[0]), float_s(v[1]))
}

fn rect_text(r: &Rect) -> String {
    format!("{},{},{},{}", r.x, r.y, r.w, r.h)
}

fn bounds_text(b: &BRect) -> String {
    format!("{},{},{},{}", b.x, b.y, b.w, b.h)
}

fn bounds_of(text: Option<&str>) -> BRect {
    let r = text.and_then(Rect::parse).unwrap_or_default();
    BRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}

/// The record of a module for a save. `entities` and `hallway` are what
/// belongs to it, `written` gives the ids they have there.
pub fn module_element(
    module: &PlacedModuleInfo,
    entities: &[EntityId],
    hallway: &[EntityId],
    written: &dyn Fn(EntityId) -> Option<i64>,
) -> RawElement {
    let mut el = RawElement::new(MODULE);
    let list = |ids: &[EntityId]| {
        let ids: Vec<String> = ids
            .iter()
            .filter_map(|i| written(*i).map(|w| w.to_string()))
            .collect();
        ids.join(",")
    };
    let gap = |id: Option<EntityId>| id.and_then(written).unwrap_or(0).to_string();
    let index = |i: Option<usize>| i.map_or_else(|| "-1".to_owned(), |i| i.to_string());
    for (name, value) in [
        ("EntityIds", list(entities)),
        ("HallwayEntityIds", list(hallway)),
        ("Category", module.category.clone()),
        ("SubmarineInfo", module.file.clone()),
        ("Index", index(Some(module.index))),
        ("PreviousModuleIndex", index(module.previous)),
        ("ThisGapPosition", sides_text(module.own_side)),
        ("UsedGapPositions", sides_text(module.used_sides)),
        ("Offset", pair(module.offset)),
        ("ThisGapId", gap(module.this_gap)),
        ("PreviousGapId", gap(module.previous_gap)),
        ("PositionRelativeToSub", pair(module.moved)),
        ("Bounds", bounds_text(&module.walls)),
        ("HullBounds", bounds_text(&module.hulls)),
        ("VisibleEntityBounds", bounds_text(&module.visible)),
    ] {
        el.set_attr(name, value);
    }
    for (id, rect) in &module.gaps {
        let mut g = RawElement::new("GapInfo");
        g.set_attr("GapId", gap(Some(*id)));
        g.set_attr("Rect", rect_text(rect));
        el.push(g);
    }
    el
}

/// A module's record with the ids of the round.
struct Record {
    info: PlacedModuleInfo,
    file: usize,
    entities: Vec<EntityId>,
    hallway: Vec<EntityId>,
}

fn ids_of(text: Option<&str>) -> Vec<i64> {
    let ids = text.unwrap_or("").split(',');
    ids.filter_map(|v| v.trim().parse().ok()).collect()
}

fn read_module(el: &Element, file: usize, remap: &IdRemap) -> Record {
    let id = |v: i64| Some(remap.get(v)).filter(|i| !i.is_null());
    let one = |name: &str| el.attr(name).and_then(|v| id(v.trim().parse().ok()?));
    let many = |name: &str| -> Vec<EntityId> {
        let ids = ids_of(el.attr(name)).into_iter();
        ids.filter_map(id).collect()
    };
    let int = |name: &str| el.attr(name).and_then(|v| v.trim().parse::<usize>().ok());
    let vector = |name: &str| {
        let v = el.attr(name).map(values::parse_vec2);
        v.and_then(Result::ok).unwrap_or_default()
    };
    let sides = |name: &str| sides_of(el.attr(name).unwrap_or(""));
    let gaps = el.children_named("gapinfo").filter_map(|g| {
        let gap = id(g.attr("gapid")?.trim().parse().ok()?)?;
        Some((gap, g.attr("rect").and_then(Rect::parse)?))
    });
    let entities = many("entityids");
    let hallway = many("hallwayentityids");
    Record {
        info: PlacedModuleInfo {
            file: el.attr("submarineinfo").unwrap_or("").to_owned(),
            index: int("index").unwrap_or(0),
            previous: int("previousmoduleindex"),
            own_side: sides("thisgapposition"),
            offset: vector("offset"),
            entities: entities.len(),
            hallway: hallway.len(),
            used_sides: sides("usedgappositions"),
            this_gap: one("thisgapid"),
            previous_gap: one("previousgapid"),
            moved: vector("positionrelativetosub"),
            walls: bounds_of(el.attr("bounds")),
            hulls: bounds_of(el.attr("hullbounds")),
            visible: bounds_of(el.attr("visibleentitybounds")),
            gaps: gaps.collect(),
            category: el.attr("category").unwrap_or("").to_owned(),
        },
        file,
        entities,
        hallway,
    }
}

/// Loads the outpost `saved` instead of generating one, with the changes
/// that were ordered. `rng` is the synced stream (hallways).
pub fn load(
    world: &mut World,
    rng: &mut impl GameRng,
    saved: &Element,
    req: &OutpostRequest<'_>,
    changes: &Changes,
) -> Result<GeneratedOutpost, OutpostError> {
    let mut issues = Vec::new();
    let mut root = saved.clone();
    let mut modules = Vec::new();
    root.children.retain_mut(|c| {
        if c.is(MODULE) {
            modules.push(std::mem::take(c));
            return false;
        }
        true
    });
    modules.retain(|m| {
        let name = m.attr("submarineinfo").unwrap_or("");
        let known = req.content.modules.iter().any(|f| f.name == name);
        if !known {
            issues.push(format!("no outpost module \"{name}\""));
        }
        known
    });
    if req.only_entrance
        && let Some(first) = modules.first()
    {
        let own: HashSet<i64> = ids_of(first.attr("entityids")).into_iter().collect();
        let stays = |c: &Element| file_id(c).is_none_or(|i| i <= 0 || own.contains(&i));
        root.children.retain(stays);
        modules.truncate(1);
    }
    let failed = |e: String| OutpostError::Load(e);
    let hidden = next_hidden_position(world, req.prefabs, req.level_height);
    let first = world.submarines.len();
    let index = world
        .load_submarine(&root, req.prefabs, hidden)
        .map_err(|e| failed(e.to_string()))?;
    crate::draw_wearables(world, first, req.prefabs, rng);
    let sub = &mut world.submarines[index];
    sub.sub_type = "Outpost".to_owned();
    // What was in it was put there when it was built.
    sub.initial_supplies_spawned = true;
    if let Some(name) = req.location.as_ref().and_then(|l| l.display_name.clone()) {
        sub.name = name;
    }
    let remap = IdRemap::new(root.children.iter().map(file_id), sub.id_offset)
        .map_err(|e| failed(e.to_string()))?;
    let kept_when_joined: HashSet<EntityId> = root
        .children
        .iter()
        .filter(|c| {
            let v = c.attr("removeiflinkedoutpostdoorinuse");
            v.is_some_and(|v| values::parse_bool(v).is_ok_and(|v| !v))
        })
        .filter_map(|c| file_id(c).map(|i| remap.get(i)))
        .collect();
    let records: Vec<Record> = modules
        .iter()
        .filter_map(|m| {
            let name = m.attr("submarineinfo")?;
            let file = req.content.modules.iter().position(|f| f.name == name)?;
            Some(read_module(m, file, &remap))
        })
        .collect();
    let gap = |id: i64| Some(remap.get(id)).filter(|i| !i.is_null());
    let additions = changes.additions.iter();
    let work = Loaded {
        records,
        kept_when_joined,
        elements: { saved.children.iter().enumerate() }
            .filter_map(|(k, c)| Some((gap(file_id(c)?)?, (OWN, k as u32))))
            .collect(),
        additions: if req.only_entrance {
            Vec::new()
        } else {
            additions.map(|a| (gap(a.gap), a)).collect()
        },
        removals: if req.only_entrance {
            &[]
        } else {
            &changes.removals
        },
        nothing_above: &changes.nothing_above,
        hidden,
    };
    let mut out = finish(world, rng, index, req, work);
    let asked = changes.gaps.iter();
    out.gaps = asked.filter_map(|&g| Some((g, gap(g)?))).collect();
    out.issues.append(&mut issues);
    Ok(out)
}

/// Finds out how far each module stands from where its file has it, and
/// where its joining gaps are there.
fn measure(b: &mut Builder<'_>) {
    let in_file = |b: &Builder<'_>, m: usize, g: Option<usize>| {
        let id = b.entities[g?].id;
        let of = b.mods[m].file_gaps.iter().find(|(i, _)| *i == id);
        of.map(|(_, r)| r.center())
    };
    for m in 0..b.mods.len() {
        let here = { b.mods[m].file_gaps.iter() }.find_map(|(id, r)| {
            let now = b.entities[b.index_of(*id)?].rect;
            Some([(now.x - r.x) as f32, (now.y - r.y) as f32])
        });
        let this = in_file(b, m, b.mods[m].this_gap);
        let prev = b.mods[m]
            .prev
            .and_then(|p| in_file(b, p, b.mods[m].prev_gap));
        let module = &mut b.mods[m];
        module.offset = here.unwrap_or(module.offset);
        module.this_gap_center = this.unwrap_or_default();
        module.prev_gap_center = prev.unwrap_or_default();
    }
}

/// What [`load`] has read.
struct Loaded<'a> {
    records: Vec<Record>,
    /// Entities that stay when a module is joined at their door.
    kept_when_joined: HashSet<EntityId>,
    elements: HashMap<EntityId, (u32, u32)>,
    /// Modules to join and the gaps they join.
    additions: Vec<(Option<EntityId>, &'a Addition)>,
    removals: &'a [usize],
    nothing_above: &'a [usize],
    hidden: [f32; 2],
}

/// What is done with every loaded outpost: the oxygen generators find their
/// vents again, doors that lead nowhere are closed.
fn finish(
    world: &mut World,
    rng: &mut impl GameRng,
    index: usize,
    req: &OutpostRequest<'_>,
    work: Loaded<'_>,
) -> GeneratedOutpost {
    let Loaded {
        records,
        kept_when_joined,
        elements,
        additions,
        removals,
        nothing_above,
        hidden,
    } = work;
    let available = available_modules(req.content, &req.params);
    let entities = std::mem::take(&mut world.submarines[index].entities);
    let mut b = Builder {
        prefabs: req.prefabs,
        modules: &req.content.modules,
        params: &req.params,
        ctx: PickContext {
            modules: &req.content.modules,
            location_type: req.location_type.as_deref().map(LocationType::module_ref),
        },
        available: &available,
        offset: world.submarines[index].id_offset,
        hidden: [0.0; 2],
        ids: std::mem::take(&mut world.ids),
        entities: Vec::with_capacity(entities.len()),
        meta: Vec::with_capacity(entities.len()),
        by_id: HashMap::default(),
        mods: Vec::new(),
        issues: Vec::new(),
        hull_decals: Vec::new(),
        module_tags: Vec::new(),
        gap_hulls: HashMap::default(),
        module_index: HashMap::default(),
        max_moves: 2000,
        door_map: HashMap::default(),
        elements,
        wearables: 0,
    };
    for e in entities {
        let meta = Meta {
            remove_if_linked: !kept_when_joined.contains(&e.id),
            ..Meta::default()
        };
        b.push(e, meta);
    }
    b.map_doors(0);
    for r in &records {
        let at = |ids: &[EntityId]| -> Vec<usize> {
            ids.iter().filter_map(|i| b.index_of(*i)).collect()
        };
        let gap = |g: Option<EntityId>| g.and_then(|g| b.index_of(g));
        let before = |p: usize| records.iter().position(|o| o.info.index == p);
        let module = ModBuild {
            rec: None,
            index: r.info.index,
            module: r.file,
            prev: r.info.previous.and_then(before),
            own_side: r.info.own_side,
            gaps: at(&r.info.gaps.iter().map(|(g, _)| *g).collect::<Vec<_>>()),
            entities: at(&r.entities),
            offset: r.info.offset,
            temp: [0.0; 2],
            hull_bounds: r.info.hulls,
            wall_bounds: r.info.walls,
            this_gap: gap(r.info.this_gap),
            prev_gap: gap(r.info.previous_gap),
            this_gap_center: [0.0; 2],
            prev_gap_center: [0.0; 2],
            hallway: at(&r.hallway),
            wires: Vec::new(),
            downward: false,
            visible: r.info.visible,
            file_gaps: r.info.gaps.clone(),
        };
        let flags = &req.content.modules[r.file].info.flags;
        for &i in &module.entities {
            let e = &b.entities[i];
            match e.kind {
                EntityKind::Hull(_) => b.module_tags.push((e.id, flags.clone())),
                EntityKind::Item(_) => {
                    b.module_index.insert(e.id, r.info.index);
                }
                _ => {}
            }
        }
        b.mods.push(module);
    }
    measure(&mut b);
    b.relink_gaps();
    let mut issues = Vec::new();
    let mut changed = req.only_entrance;
    if !req.only_entrance {
        for x in 0..b.mods.len() {
            // Hallways that lead elsewhere since a module was moved.
            if b.mods[x].prev.is_some() && b.mods[x].hallway.is_empty() {
                b.new_hallway(x, rng);
                changed |= !b.mods[x].hallway.is_empty();
            }
        }
    }
    let mut bought: HashMap<usize, String> = HashMap::default();
    for (gap, a) in additions {
        let done = gap.ok_or_else(|| "the gap to join is unknown".to_owned());
        match done.and_then(|g| b.attach(a, g, nothing_above, rng)) {
            Ok(()) => {
                if let Some(m) = b.mods.last() {
                    bought.insert(m.index, a.category.clone());
                }
                changed = true;
            }
            Err(e) => issues.push(e),
        }
    }
    for &index in removals {
        if b.detach(index) {
            changed = true;
        } else {
            issues.push(format!("there is no module {index} to take down"));
        }
    }
    b.unlink_oxygen();
    b.link_oxygen();
    if changed {
        b.relink_gaps();
        b.lock_unused_doors();
        b.align_ladders();
    }
    let record_entities = b.record_entities();
    let mut modules = b.placed_modules(&req.content.modules);
    for m in &mut modules {
        m.moved = [m.moved[0] + hidden[0], m.moved[1] + hidden[1]];
        if let Some(r) = records.iter().find(|r| r.info.index == m.index) {
            m.offset = r.info.offset;
            m.category.clone_from(&r.info.category);
        } else if let Some(category) = bought.remove(&m.index) {
            m.category = category;
        }
    }
    let mut entities = b.finish();
    hide_subcategories(&mut entities, req);
    let made = GeneratedOutpost {
        submarine: index,
        params: req.params.identifier.clone(),
        modules,
        module_tags: b.module_tags,
        module_index: b.module_index,
        record_entities,
        elements: b.elements,
        issues,
        loaded: true,
        ..GeneratedOutpost::default()
    };
    world.ids = b.ids;
    let sub = &mut world.submarines[index];
    sub.entities = entities;
    sub.issues.append(&mut b.issues);
    apply_faction_layers(sub, req);
    made
}
