// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The fabricator and deconstructor updates and the `Simulation` calls of
//! their interfaces. Rules: `docs/specs/fabricators.md` §3.5–§3.13,
//! §4.3–§4.10.

use bevy_ecs::prelude::{Entity, World};

use super::logic::{self, Ingredient};
use super::{
    DeconstructorState, FabState, FabricationEvent, FabricationEvents, FabricationLibrary,
    FabricatorState, TableEntry,
};
use crate::EntityId;
use crate::sim::inventory::{
    Facts, InvId, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::machines::ItemLinks;
use crate::sim::power::PowerNet;
use crate::sim::repair::{ItemRepair, RepairStats};
use crate::sim::weapons::spawn::{Place, remove_item, spawn_item};
use crate::sim::{
    EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, Simulation, SubIndex, TickCount,
    Unsynced,
};

const STEP: f32 = crate::sim::clock::STEP as f32;

fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

fn prefab_of(world: &World, id: EntityId) -> Option<usize> {
    world.get::<ItemRef>(entity(world, id)?).map(|r| r.prefab)
}

fn now(world: &World) -> f64 {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    (tick + 1) as f64 * crate::sim::clock::STEP
}

/// A character's effective skill level (`character-info.md` §4.5; 0
/// without an info or a job).
pub(super) fn skill_level(world: &World, character: Entity, skill: &str) -> f32 {
    crate::sim::info::skills::skill_level(world, character, skill)
}

/// The item's `index`-th container inventory.
fn container(world: &World, item: EntityId, index: usize) -> Option<InvId> {
    let store = world.get_resource::<Inventories>()?;
    store
        .owned_by(item)
        .iter()
        .copied()
        .filter(|&i| store.get(i).and_then(|x| x.container()).is_some())
        .nth(index)
}

/// Voltage, min voltage (as read) and configured consumption of a
/// powered component.
fn power_of(world: &World, id: EntityId, component: usize) -> (f32, f32, f32) {
    let net = world.resource::<PowerNet>();
    match net.device_of(id, component) {
        Some(d) => {
            let v = if d.power_consumption <= 0.0 {
                1.0
            } else {
                net.voltage(d)
            };
            (v, d.min_voltage(), d.power_consumption)
        }
        None => (1.0, 0.0, 0.0),
    }
}

fn set_device_active(world: &mut World, id: EntityId, component: usize, active: bool) {
    world
        .resource_mut::<PowerNet>()
        .set_active(id, component, active);
}

fn condition(world: &World, id: EntityId) -> (f32, f32) {
    entity(world, id)
        .and_then(|e| world.get::<ItemCondition>(e))
        .map_or((100.0, 100.0), |c| (c.value, c.max))
}

fn percent(world: &World, id: EntityId) -> f32 {
    let (v, m) = condition(world, id);
    if m > 0.0 { v / m * 100.0 } else { 0.0 }
}

fn marks_in_use(world: &mut World, e: Entity) {
    let t = now(world) + logic::IN_USE_SECONDS;
    if let Some(mut r) = world.get_mut::<ItemRepair>(e) {
        for u in &mut r.units {
            u.last_active_time = t;
        }
    }
}

/// Ingredient facts of an item for the §3.6 ordering.
fn ingredient(world: &World, item: EntityId, input: Option<InvId>) -> Ingredient<EntityId> {
    let store = world.resource::<Inventories>();
    let lib = world.resource::<FabricationLibrary>();
    let parent = store.parent(item);
    let priority = if parent.is_some() && parent == input {
        3
    } else if parent.is_some_and(|p| store.get(p).is_some_and(|i| i.owner_character().is_some())) {
        2
    } else {
        1
    };
    let slot = parent
        .and_then(|p| store.get(p))
        .and_then(|i| i.find(item))
        .unwrap_or(0);
    let price = prefab_of(world, item)
        .and_then(|p| lib.prefabs.get(p))
        .map_or(0, |f| f.price);
    let (c, _) = condition(world, item);
    Ingredient {
        item,
        priority,
        price,
        condition: c,
        percent: percent(world, item),
        slot,
    }
}

/// Available ingredients (§3.5): groups by prefab with the inventories
/// they come from.
fn gather(
    world: &World,
    fab: Entity,
    input: Option<InvId>,
    user: Option<Entity>,
) -> (Vec<(usize, Vec<EntityId>)>, Vec<InvId>) {
    let Some(id) = gid(world, fab) else {
        return (Vec::new(), Vec::new());
    };
    let store = world.resource::<Inventories>();
    let mut items: Vec<EntityId> = input
        .and_then(|i| store.get(i))
        .map(|i| i.all_items())
        .unwrap_or_default();
    let mut linked: Vec<InvId> = Vec::new();
    if let Some(links) = world.get_resource::<ItemLinks>() {
        for &l in links.of(fab) {
            let Some(lid) = gid(world, l) else { continue };
            // Locked cabinets (required items) are not checked yet.
            let inv = if world.get::<DeconstructorState>(l).is_some() {
                container(world, lid, 1)
            } else {
                container(world, lid, 0)
            };
            let Some(inv) = inv else { continue };
            linked.push(inv);
            if let Some(i) = store.get(inv) {
                items.extend(i.all_items());
            }
        }
    }
    // Containers inside, to any depth over the items gathered so far.
    let mut k = 0;
    while k < items.len() {
        let it = items[k];
        if let Some(inv) = container(world, it, 0)
            && let Some(i) = store.get(inv)
        {
            items.extend(i.all_items());
        }
        k += 1;
    }
    // The user's own inventory when the user has this fabricator selected.
    let user_selected = user
        .and_then(|u| world.get::<crate::sim::interaction::Interactor>(u))
        .and_then(|i| i.selected);
    if let Some(u) = user
        && user_selected == Some(fab)
        && let Some(uid) = gid(world, u)
        && let Some(inv) = store.character_inventory(uid)
    {
        if let Some(i) = store.get(inv) {
            items.extend(i.all_items());
        }
        linked.push(inv);
    }
    // Characters standing at a linked cabinet.
    for &c in &world.resource::<EntityOrder>().characters {
        let Some(sel) = world
            .get::<crate::sim::interaction::Interactor>(c)
            .and_then(|i| i.selected)
        else {
            continue;
        };
        let Some(sel_id) = gid(world, sel) else {
            continue;
        };
        let Some(sel_inv) = container(world, sel_id, 0) else {
            continue;
        };
        if !linked.contains(&sel_inv) {
            continue;
        }
        let Some(cid) = gid(world, c) else { continue };
        let Some(inv) = store.character_inventory(cid) else {
            continue;
        };
        if linked.contains(&inv) {
            continue;
        }
        if let Some(i) = store.get(inv) {
            items.extend(i.all_items());
        }
        linked.push(inv);
    }
    let _ = id;
    let mut groups: Vec<(usize, Vec<EntityId>)> = Vec::new();
    for it in items {
        let Some(p) = prefab_of(world, it) else {
            continue;
        };
        match groups.iter_mut().find(|(g, _)| *g == p) {
            Some((_, v)) => {
                if !v.contains(&it) {
                    v.push(it);
                }
            }
            None => groups.push((p, vec![it])),
        }
    }
    for (_, v) in &mut groups {
        let mut ings: Vec<Ingredient<EntityId>> =
            v.iter().map(|&i| ingredient(world, i, input)).collect();
        logic::sort_ingredients(&mut ings);
        *v = ings.into_iter().map(|i| i.item).collect();
    }
    (groups, linked)
}

fn available_of(
    world: &World,
    groups: &[(usize, Vec<EntityId>)],
    input: Option<InvId>,
) -> impl Fn(usize) -> Vec<Ingredient<EntityId>> {
    let data: Vec<(usize, Vec<Ingredient<EntityId>>)> = groups
        .iter()
        .map(|(p, v)| (*p, v.iter().map(|&i| ingredient(world, i, input)).collect()))
        .collect();
    move |p| {
        data.iter()
            .find(|(g, _)| *g == p)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// §3.7 for a character (or none).
fn can_fabricate(
    world: &World,
    s: &FabricatorState,
    entry: &TableEntry,
    character: Option<Entity>,
    groups: &[(usize, Vec<EntityId>)],
    input: Option<InvId>,
) -> bool {
    let lib = world.resource::<FabricationLibrary>();
    let Some(r) = lib
        .prefabs
        .get(entry.prefab)
        .and_then(|p| p.recipes.get(entry.recipe))
    else {
        return false;
    };
    // Recipe unlocks are phase 5: nobody has them (§10).
    if r.requires_recipe && character.is_some() {
        return false;
    }
    let traitor = character
        .and_then(|c| world.get::<RepairStats>(c))
        .is_some_and(|s| s.traitor);
    if r.hide_for_non_traitors && !traitor {
        return false;
    }
    // Money: no campaign, so purchases are never possible (§3.7 rule 3).
    if r.required_money > 0 {
        return false;
    }
    if s.limits.get(&r.hash).is_some_and(|&l| l <= 0) {
        return false;
    }
    let available = available_of(world, groups, input);
    logic::ingredients_ok(&r.items, &entry.candidates, &available)
}

/// Required time of a recipe for a user (§3.8).
fn time_for(
    world: &World,
    s: &FabricatorState,
    entry: &TableEntry,
    user: Option<Entity>,
) -> (f32, f32) {
    let lib = world.resource::<FabricationLibrary>();
    let Some(r) = lib
        .prefabs
        .get(entry.prefab)
        .and_then(|p| p.recipes.get(entry.recipe))
    else {
        return (0.0, 0.0);
    };
    let d = match user {
        Some(u) => {
            let level = |skill: &str| skill_level(world, u, skill);
            logic::degree_of_success(&r.skills, s.skill_multiplier, Some(&level))
        }
        None => logic::degree_of_success(&r.skills, s.skill_multiplier, None),
    };
    (logic::required_time(r.required_time, s.speed, d, 0.0), d)
}

/// Can the output probably take the target (§3.9 step 1)?
fn output_fits(world: &World, output: Option<InvId>, target: usize) -> bool {
    let Some(out) = output else { return false };
    let Some(def) = world.resource::<InventoryDefs>().0.get(target) else {
        return false;
    };
    with_facts(world, |store, f| store.prefab_fits(f, def, out)).unwrap_or(false)
}

/// How many targets the output can take (§3.11 step 6).
fn output_fitting(world: &World, output: Option<InvId>, target: usize) -> usize {
    let Some(out) = output else { return 0 };
    let Some(def) = world.resource::<InventoryDefs>().0.get(target) else {
        return 0;
    };
    with_facts(world, |store, f| {
        let Some(inv) = store.get(out) else { return 0 };
        let Some(c) = inv.container() else { return 0 };
        let mut n = 0usize;
        for (k, slot) in inv.slots.iter().enumerate() {
            if !c.slot_matches(k, def, &def.tags) {
                continue;
            }
            let limit = store.slot_limit(f, def, out, k).max(0) as usize;
            if slot.is_empty() {
                n += limit;
            } else if slot.iter().all(|&x| {
                f.def(x)
                    .is_some_and(|d| d.identifier.eq_ignore_ascii_case(&def.identifier))
            }) {
                n += limit.saturating_sub(slot.len());
            }
        }
        n
    })
    .unwrap_or(0)
}

fn with_facts<R>(
    world: &World,
    op: impl FnOnce(&Inventories, &crate::sim::inventory::EcsFacts<'_>) -> R,
) -> Option<R> {
    let store = world.get_resource::<Inventories>()?;
    let f = crate::sim::inventory::EcsFacts::new(world)?;
    Some(op(store, &f))
}

/// Candidates of §3.9 "moving ingredients": items of every candidate
/// prefab that pass the condition test, re-sorted by §3.6.
fn ingredient_candidates(
    world: &World,
    entry: &TableEntry,
    groups: &[(usize, Vec<EntityId>)],
    input: Option<InvId>,
) -> Vec<Ingredient<EntityId>> {
    let lib = world.resource::<FabricationLibrary>();
    let Some(r) = lib
        .prefabs
        .get(entry.prefab)
        .and_then(|p| p.recipes.get(entry.recipe))
    else {
        return Vec::new();
    };
    let available = available_of(world, groups, input);
    let mut out = Vec::new();
    for (req, cands) in r.items.iter().zip(&entry.candidates) {
        for &p in cands {
            out.extend(
                available(p)
                    .into_iter()
                    .filter(|i| req.condition_ok(i.percent)),
            );
        }
    }
    logic::sort_ingredients(&mut out);
    out
}

fn matches_req(
    world: &World,
    req: &abyssal_content::prefabs::recipes::RequiredItem,
    item: EntityId,
) -> bool {
    let lib = world.resource::<FabricationLibrary>();
    prefab_of(world, item)
        .and_then(|p| lib.prefabs.get(p))
        .is_some_and(|f| req.matches(&f.identifier, &f.tags))
}

fn refresh(world: &mut World, e: Entity) {
    let Some(s) = world.get::<FabricatorState>(e) else {
        return;
    };
    let user = s.user;
    let Some(id) = gid(world, e) else { return };
    let input = container(world, id, 0);
    let (groups, linked) = gather(world, e, input, user);
    if let Some(mut s) = world.get_mut::<FabricatorState>(e) {
        s.available = groups;
        s.linked = linked;
    }
}

/// Starts fabricating (§3.9). Returns false when nothing started.
pub(super) fn start(world: &mut World, e: Entity, hash: u32, user: Option<Entity>) -> bool {
    let Some(id) = gid(world, e) else {
        return false;
    };
    let Some(s) = world.get::<FabricatorState>(e).cloned() else {
        return false;
    };
    if s.disabled {
        return false;
    }
    let Some(entry) = s.table.iter().find(|t| t.hash == hash).cloned() else {
        tracing::warn!("fabricator {}: unknown recipe {hash}", id.0);
        return false;
    };
    let (input, output) = (container(world, id, 0), container(world, id, 1));
    if !output_fits(world, output, entry.prefab) {
        return false;
    }
    set_device_active(world, id, s.component, true);
    if let Some(mut st) = world.get_mut::<FabricatorState>(e) {
        st.user = user;
        st.recipe = Some(hash);
    }
    refresh(world, e);
    // Move the ingredients into the input (§3.9 step 4).
    let groups = world
        .get::<FabricatorState>(e)
        .map(|s| s.available.clone())
        .unwrap_or_default();
    let candidates = ingredient_candidates(world, &entry, &groups, input);
    let reqs = {
        let lib = world.resource::<FabricationLibrary>();
        lib.prefabs
            .get(entry.prefab)
            .and_then(|p| p.recipes.get(entry.recipe))
            .map(|r| r.items.clone())
            .unwrap_or_default()
    };
    let mut chosen: Vec<EntityId> = Vec::new();
    for req in &reqs {
        for _ in 0..req.amount {
            let Some(c) = candidates
                .iter()
                .find(|c| !chosen.contains(&c.item) && matches_req(world, req, c.item))
                .map(|c| c.item)
            else {
                break;
            };
            if let Some(inv) = input {
                let in_input = world
                    .resource::<Inventories>()
                    .get(inv)
                    .is_some_and(|i| i.contains(c));
                if !in_input {
                    let chosen_now = chosen.clone();
                    with_world_inventories(world, |store, f| {
                        if store.container_find_slot(f, c, inv).is_none()
                            && let Some(drop) = store
                                .get(inv)
                                .map(|i| i.all_items())
                                .unwrap_or_default()
                                .into_iter()
                                .find(|x| !chosen_now.contains(x))
                        {
                            store.drop_item(f, drop, None, true, true);
                        }
                        store.put_auto(f, c, inv, None, None, PutOptions::default());
                    });
                }
            }
            chosen.push(c);
        }
    }
    refresh(world, e);
    let (time, _) = {
        let s = world.get::<FabricatorState>(e).cloned();
        match s {
            Some(s) => time_for(world, &s, &entry, user),
            None => (0.0, 0.0),
        }
    };
    if let Some(mut st) = world.get_mut::<FabricatorState>(e) {
        st.chosen = chosen;
        st.required_time = time;
        st.time_until_ready = time;
        st.state = FabState::Active;
    }
    with_world_inventories(world, |store, _| {
        for inv in [input, output].into_iter().flatten() {
            store.set_locked(inv, true);
        }
    });
    if let Some(u) = user.and_then(|u| gid(world, u)) {
        let name = world
            .resource::<FabricationLibrary>()
            .prefabs
            .get(entry.prefab)
            .map(|p| p.identifier.clone())
            .unwrap_or_default();
        world
            .resource_mut::<FabricationEvents>()
            .0
            .push(FabricationEvent::Log(format!(
                "character {} started fabricating {name} in {}",
                u.0, id.0
            )));
    }
    true
}

/// Cancels (§3.13).
pub(super) fn cancel(world: &mut World, e: Entity) {
    let Some(id) = gid(world, e) else { return };
    let Some(component) = world.get::<FabricatorState>(e).map(|s| s.component) else {
        return;
    };
    set_device_active(world, id, component, false);
    if let Some(mut s) = world.get_mut::<FabricatorState>(e) {
        s.user = None;
        s.progress = 0.0;
        s.time_until_ready = 0.0;
        s.state = FabState::Stopped;
        s.recipe = None;
        s.chosen.clear();
    }
    let (input, output) = (container(world, id, 0), container(world, id, 1));
    with_world_inventories(world, |store, _| {
        for inv in [input, output].into_iter().flatten() {
            store.set_locked(inv, false);
        }
    });
}

/// Completion (§3.11). Returns false when it cancelled instead.
fn complete(world: &mut World, e: Entity) {
    let Some(id) = gid(world, e) else { return };
    refresh(world, e);
    let Some(s) = world.get::<FabricatorState>(e).cloned() else {
        return;
    };
    let Some(entry) = s
        .recipe
        .and_then(|h| s.table.iter().find(|t| t.hash == h).cloned())
    else {
        cancel(world, e);
        return;
    };
    let (input, output) = (container(world, id, 0), container(world, id, 1));
    if !can_fabricate(world, &s, &entry, s.user, &s.available, input) {
        cancel(world, e);
        return;
    }
    let (recipe, target) = {
        let lib = world.resource::<FabricationLibrary>();
        let Some(p) = lib.prefabs.get(entry.prefab) else {
            return;
        };
        let Some(r) = p.recipes.get(entry.recipe) else {
            return;
        };
        (r.clone(), p.clone())
    };
    // Step 4: choose ingredients; partial use.
    let candidates = ingredient_candidates(world, &entry, &s.available, input);
    let mut consumed: Vec<EntityId> = Vec::new();
    let mut seen: Vec<EntityId> = Vec::new();
    for req in &recipe.items {
        for _ in 0..req.amount {
            let Some(c) = candidates
                .iter()
                .find(|c| !seen.contains(&c.item) && matches_req(world, req, c.item))
                .map(|c| c.item)
            else {
                break;
            };
            seen.push(c);
            let pct = percent(world, c);
            if req.use_condition && pct - req.min_condition * 100.0 > 0.0 {
                // Partial use: drained, not consumed.
                let health = prefab_of(world, c)
                    .and_then(|p| {
                        world
                            .resource::<FabricationLibrary>()
                            .prefabs
                            .get(p)
                            .map(|f| f.health)
                    })
                    .unwrap_or(100.0);
                if let Some(ce) = entity(world, c) {
                    let (v, _) = condition(world, c);
                    crate::sim::repair::set_condition(world, ce, v - health * req.min_condition);
                }
                continue;
            }
            consumed.push(c);
        }
    }
    for c in &consumed {
        if let Some(ce) = entity(world, *c) {
            remove_item(world, ce);
        }
    }
    // Steps 6–9: amount, limit, quality, spawns.
    let fitting = output_fitting(world, output, entry.prefab);
    let mut amount = recipe.amount.max(0);
    let user_skills: Vec<(f32, f32)> = match s.user {
        Some(u) => recipe
            .skills
            .iter()
            .map(|sk| (skill_level(world, u, &sk.identifier), sk.level as f32))
            .collect(),
        None => Vec::new(),
    };
    let stackable = target.max_stack > 1;
    let mut limit_left = None;
    if let Some(&l) = s.limits.get(&recipe.hash) {
        if amount > l {
            amount = l.max(0);
            limit_left = Some(0);
        } else {
            limit_left = Some(l - amount);
        }
    }
    if let (Some(l), Some(mut st)) = (limit_left, world.get_mut::<FabricatorState>(e)) {
        st.limits.insert(recipe.hash, l);
    }
    let (sub, position) = {
        let sub = world.get::<SubIndex>(e).map(|s| s.0);
        let audio = world
            .get::<crate::sim::LocalRect>(e)
            .map(|r| r.0.center())
            .unwrap_or([0.0; 2]);
        let origin = sub.map_or([0.0; 2], |s| crate::sim::weapons::sub_origin(world, s));
        (sub, [origin[0] + audio[0], origin[1] + audio[1]])
    };
    let user_id = s.user.and_then(|u| gid(world, u));
    for i in 0..amount as usize {
        let quality = match (recipe.quality, s.user) {
            (Some(q), _) => q,
            (None, Some(_)) => {
                let (p1, p2) = logic::quality_chances(&user_skills);
                let mut rng = world.resource_mut::<Unsynced>();
                let mut roll = || abyssal_core::random::range_i32(&mut rng.0, 0, 100);
                logic::roll_quality(0, p1, p2, stackable, &mut roll)
            }
            (None, None) => 0,
        };
        let place = if i < fitting {
            Place::Container(id, 1)
        } else {
            Place::World { position, sub }
        };
        let spawned = spawn_item(world, entry.prefab, place)
            .or_else(|| spawn_item(world, entry.prefab, Place::World { position, sub }));
        let Some(ne) = spawned else { continue };
        if let Some(mut c) = world.get_mut::<ItemCondition>(ne) {
            c.value = c.max * recipe.out_condition;
        }
        if target.has_quality {
            world
                .entity_mut(ne)
                .insert(ItemQuality(quality.clamp(0, 3)));
        }
        if let Some(nid) = gid(world, ne) {
            world
                .resource_mut::<FabricationEvents>()
                .0
                .push(FabricationEvent::Fabricated {
                    fabricator: id,
                    item: nid,
                    user: user_id,
                });
        }
    }
    // Step 10: skill gain through the character's gain rule (talent hook
    // neutral).
    if let (Some(u), Some(ue)) = (user_id, s.user) {
        let per = if world.contains_resource::<crate::sim::info::Crew>() {
            crate::sim::info::skills::site_gain(
                world,
                abyssal_content::jobs::settings::GainKind::FabricatorRequiredSkill,
            )
        } else {
            let lib = world.resource::<FabricationLibrary>();
            lib.skill_gain_per_level * lib.single_round_multiplier
        };
        for sk in &recipe.skills {
            let amount = sk.level as f32 * per;
            if world.contains_resource::<crate::sim::info::Crew>() {
                crate::sim::info::skills::apply_skill_gain(
                    world,
                    ue,
                    &sk.identifier,
                    amount,
                    abyssal_content::jobs::info::DEFAULT_MAX_GAIN,
                );
            }
            world
                .resource_mut::<FabricationEvents>()
                .0
                .push(FabricationEvent::SkillGain {
                    character: u,
                    skill: sk.identifier.clone(),
                    amount,
                });
        }
    }
    // Step 11: repeat.
    let user = s.user;
    cancel(world, e);
    let left = world
        .get_mut::<FabricatorState>(e)
        .map(|mut st| {
            st.amount_remaining -= 1;
            st.amount_remaining
        })
        .unwrap_or(0);
    if left > 0 {
        refresh(world, e);
        let ok = world
            .get::<FabricatorState>(e)
            .cloned()
            .is_some_and(|s| can_fabricate(world, &s, &entry, user, &s.available, input));
        if ok {
            start(world, e, recipe.hash, user);
        }
    }
}

/// The quality of an item made by a fabricator (no quality system yet:
/// stored for the interface and later systems).
#[derive(bevy_ecs::prelude::Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemQuality(pub i32);

fn update_fabricator(world: &mut World, e: Entity) {
    let Some(s) = world.get::<FabricatorState>(e) else {
        return;
    };
    if s.disabled || s.recipe.is_none() {
        return;
    }
    let Some(id) = gid(world, e) else { return };
    if condition(world, id).0 <= 0.0 {
        return;
    }
    // Step 1: ingredient refresh every second.
    let timer = s.refresh_timer;
    if timer <= 0.0 {
        refresh(world, e);
        if let Some(mut s) = world.get_mut::<FabricatorState>(e) {
            s.refresh_timer = logic::REFRESH_INTERVAL;
        }
    }
    if let Some(mut s) = world.get_mut::<FabricatorState>(e) {
        s.refresh_timer -= STEP;
    }
    let Some(s) = world.get::<FabricatorState>(e).cloned() else {
        return;
    };
    let Some(entry) = s
        .recipe
        .and_then(|h| s.table.iter().find(|t| t.hash == h).cloned())
    else {
        cancel(world, e);
        return;
    };
    let input = container(world, id, 0);
    // Step 2: the recipe must still be possible for the user.
    if !can_fabricate(world, &s, &entry, s.user, &s.available, input) {
        cancel(world, e);
        return;
    }
    // Step 3: progress.
    let progress = if s.required_time > 0.0 {
        (s.required_time - s.time_until_ready) / s.required_time
    } else {
        0.0
    };
    // Step 4: power.
    let (voltage, min_voltage, pc) = power_of(world, id, s.component);
    if voltage < min_voltage {
        if let Some(mut st) = world.get_mut::<FabricatorState>(e) {
            st.progress = progress;
            st.state = FabState::Paused;
        }
        return;
    }
    // Step 5: in use for the deterioration rule (tinkering: none yet).
    marks_in_use(world, e);
    // Step 8: the countdown.
    let factor = if pc <= 0.0 { 1.0 } else { voltage }.min(logic::MAX_VOLTAGE_FACTOR);
    let gone = s.chosen.iter().any(|&c| entity(world, c).is_none());
    let left = if let Some(mut st) = world.get_mut::<FabricatorState>(e) {
        st.progress = progress;
        st.state = FabState::Active;
        st.time_until_ready -= STEP * factor;
        st.time_until_ready
    } else {
        return;
    };
    // Step 9: an ingredient left the world.
    if gone {
        cancel(world, e);
        return;
    }
    if left <= 0.0 {
        complete(world, e);
    }
}

/// Moves items of the input towards its last slot (§4.10).
fn move_queue(world: &mut World, inv: InvId) {
    with_world_inventories(world, |store, f| {
        // The deconstructor moves its own locked input.
        let locked = store.get(inv).is_some_and(|i| i.locked);
        store.set_locked(inv, false);
        let n = store.get(inv).map_or(0, |i| i.slots.len());
        for i in (0..n.saturating_sub(1)).rev() {
            while let Some(&item) = store.get(inv).and_then(|x| x.slots[i].first()) {
                if !store.can_put_in_slot(f, item, inv, i + 1, false, false) {
                    break;
                }
                if !store.put_at(f, item, inv, i + 1, PutOptions::plain(None)) {
                    break;
                }
            }
        }
        store.set_locked(inv, locked);
    });
}

/// Puts the output into linked containers (§4.8).
fn move_output_to_links(world: &mut World, e: Entity, output: Option<InvId>) {
    let Some(out) = output else { return };
    let links: Vec<Entity> = world
        .get_resource::<ItemLinks>()
        .map(|l| l.of(e).to_vec())
        .unwrap_or_default();
    for l in links {
        if world.get::<FabricatorState>(l).is_some() {
            continue;
        }
        let Some(lid) = gid(world, l) else { continue };
        let Some(target) = container(world, lid, 0) else {
            continue;
        };
        let items = world
            .resource::<Inventories>()
            .get(out)
            .map(|i| i.all_items())
            .unwrap_or_default();
        with_world_inventories(world, |store, f| {
            for it in items {
                store.put_auto(f, it, target, None, None, PutOptions::default());
            }
        });
    }
}

/// Activation (§4.3).
pub(super) fn set_deconstructor_active(
    world: &mut World,
    e: Entity,
    active: bool,
    user: Option<Entity>,
) {
    let Some(id) = gid(world, e) else { return };
    let (input, output) = (container(world, id, 0), container(world, id, 1));
    move_output_to_links(world, e, output);
    let empty = input
        .and_then(|i| {
            world
                .resource::<Inventories>()
                .get(i)
                .map(|x| x.all_items().is_empty())
        })
        .unwrap_or(true);
    let active = active && !empty;
    let Some(component) = world.get::<DeconstructorState>(e).map(|s| s.component) else {
        return;
    };
    if let Some(mut s) = world.get_mut::<DeconstructorState>(e) {
        s.user = user;
        s.active = active;
        s.user_speed = 1.0;
        if !active {
            s.timer = 0.0;
            s.progress = 0.0;
        }
    }
    set_device_active(world, id, component, active);
    if let Some(inv) = input {
        with_world_inventories(world, |store, _| store.set_locked(inv, active));
    }
}

fn update_deconstructor(world: &mut World, e: Entity) {
    let Some(s) = world.get::<DeconstructorState>(e).cloned() else {
        return;
    };
    if s.disabled || !s.active {
        return;
    }
    let Some(id) = gid(world, e) else { return };
    if condition(world, id).0 <= 0.0 {
        return;
    }
    let (input, output) = (container(world, id, 0), container(world, id, 1));
    let Some(inv) = input else {
        set_deconstructor_active(world, e, false, None);
        return;
    };
    move_queue(world, inv);
    let items = world
        .resource::<Inventories>()
        .get(inv)
        .map(|i| i.all_items())
        .unwrap_or_default();
    if items.is_empty() {
        set_deconstructor_active(world, e, false, None);
        return;
    }
    let (voltage, min_voltage, pc) = power_of(world, id, s.component);
    if voltage < min_voltage {
        return;
    }
    marks_in_use(world, e);
    let factor = if pc <= 0.0 { 1.0 } else { voltage }.min(logic::MAX_VOLTAGE_FACTOR);
    let timer = s.timer + STEP * factor;
    let speed = s.speed * s.user_speed;
    let (identifier, tags) = {
        let lib = world.resource::<FabricationLibrary>();
        prefab_of(world, id)
            .and_then(|p| lib.prefabs.get(p))
            .map(|p| (p.identifier.clone(), p.tags.clone()))
            .unwrap_or_default()
    };
    let lib = world.resource::<FabricationLibrary>().clone();
    let time_of = |item: EntityId| -> (f32, bool) {
        let d = prefab_of(world, item)
            .and_then(|p| lib.prefabs.get(p))
            .and_then(|p| p.deconstruct.clone());
        match d {
            None => (1.0 / speed, true),
            Some(d) => {
                let valid = d.outputs.iter().any(|o| o.valid_for(&identifier, &tags));
                if d.outputs.is_empty() || valid {
                    (d.time / speed, true)
                } else {
                    // Matches original behaviour: outputs exist but none
                    // is for this deconstructor: 1 s flat.
                    (1.0, false)
                }
            }
        }
    };
    let (time, targets): (f32, Vec<EntityId>) = if s.simultaneous {
        (items.iter().map(|&i| time_of(i).0).sum(), items.clone())
    } else {
        let Some(&last) = items.last() else { return };
        (time_of(last).0, vec![last])
    };
    let progress = if time > 0.0 {
        (timer / time).min(1.0)
    } else {
        1.0
    };
    let done = timer > time;
    if let Some(mut st) = world.get_mut::<DeconstructorState>(e) {
        st.timer = if done { 0.0 } else { timer };
        st.progress = if done { 0.0 } else { progress };
    }
    if !done {
        return;
    }
    for t in targets {
        process(world, e, id, t, &identifier, &tags, output, inv, &items);
    }
    move_queue(world, inv);
    move_output_to_links(world, e, output);
}

/// Processes one item (§4.6–§4.7).
#[allow(clippy::too_many_arguments)]
fn process(
    world: &mut World,
    e: Entity,
    id: EntityId,
    item: EntityId,
    identifier: &str,
    tags: &[String],
    output: Option<InvId>,
    input: InvId,
    snapshot: &[EntityId],
) {
    let lib = world.resource::<FabricationLibrary>().clone();
    let facts = prefab_of(world, item).and_then(|p| lib.prefabs.get(p).cloned());
    let deconstruct = facts.as_ref().and_then(|f| f.deconstruct.clone());
    let (cond, max) = condition(world, item);
    let fraction = if max > 0.0 { cond / max } else { 0.0 };
    let mut outputs_spawned = Vec::new();
    let mut remove_ok = true;
    if let Some(d) = &deconstruct {
        let valid: Vec<&abyssal_content::prefabs::recipes::DeconstructOutput> = d
            .outputs
            .iter()
            .filter(|o| o.valid_for(identifier, tags))
            .filter(|o| {
                o.required_other_item.is_empty()
                    || snapshot.iter().any(|&other| {
                        other != item
                            && prefab_of(world, other)
                                .and_then(|p| lib.prefabs.get(p))
                                .is_some_and(|f| {
                                    o.required_other_item.iter().any(|r| {
                                        r.eq_ignore_ascii_case(&f.identifier)
                                            || f.tags.iter().any(|t| t.eq_ignore_ascii_case(r))
                                    })
                                })
                    })
            })
            .collect();
        remove_ok = !valid.is_empty() || d.outputs.is_empty();
        let products: Vec<&abyssal_content::prefabs::recipes::DeconstructOutput> =
            if d.choose_random {
                let weights: Vec<f32> = valid.iter().map(|o| o.commonness).collect();
                let n = d.random_amount();
                let picks = {
                    let mut rng = world.resource_mut::<Unsynced>();
                    logic::pick_distinct(&weights, n, &mut |w| {
                        abyssal_core::random::weighted_index(&mut rng.0, w)
                    })
                };
                picks.into_iter().map(|k| valid[k]).collect()
            } else {
                valid
            };
        for o in products {
            if fraction < o.min_condition || fraction > o.max_condition {
                continue;
            }
            let Some(p) = lib.prefab(&o.identifier) else {
                tracing::error!("deconstruct output \"{}\" not found", o.identifier);
                continue;
            };
            let health = lib.prefabs.get(p).map_or(100.0, |f| f.health);
            let condition_value = if o.copy_condition {
                fraction * health * o.out_condition[1]
            } else {
                let mut rng = world.resource_mut::<Unsynced>();
                health
                    * abyssal_core::random::range_f32(
                        &mut rng.0,
                        o.out_condition[0],
                        o.out_condition[1],
                    )
            };
            for _ in 0..o.amount.max(0) {
                let spawned = output
                    .and_then(|_| spawn_item(world, p, Place::Container(id, 1)))
                    .or_else(|| {
                        let sub = world.get::<SubIndex>(e).map(|s| s.0);
                        let at = world
                            .get::<crate::sim::LocalRect>(e)
                            .map(|r| r.0.center())
                            .unwrap_or([0.0; 2]);
                        let origin =
                            sub.map_or([0.0; 2], |s| crate::sim::weapons::sub_origin(world, s));
                        spawn_item(
                            world,
                            p,
                            Place::World {
                                position: [origin[0] + at[0], origin[1] + at[1]],
                                sub,
                            },
                        )
                    });
                if let Some(ne) = spawned {
                    if let Some(mut c) = world.get_mut::<ItemCondition>(ne) {
                        c.value = condition_value.min(c.max);
                    }
                    if let Some(nid) = gid(world, ne) {
                        outputs_spawned.push(nid);
                    }
                }
            }
        }
    }
    world
        .resource_mut::<FabricationEvents>()
        .0
        .push(FabricationEvent::Deconstructed {
            deconstructor: id,
            identifier: facts.map(|f| f.identifier).unwrap_or_default(),
            outputs: outputs_spawned,
        });
    // §4.7: removal or pass-through.
    if deconstruct.is_some() && remove_ok {
        // Contents of containers without `removecontaineditemsondeconstruct`
        // go to the output.
        let inner: Vec<EntityId> = {
            let store = world.resource::<Inventories>();
            store
                .owned_by(item)
                .iter()
                .filter_map(|&i| store.get(i))
                .filter(|i| {
                    i.container()
                        .is_some_and(|c| !c.def.remove_contained_items_on_deconstruct)
                })
                .flat_map(|i| i.all_items())
                .collect()
        };
        for it in inner {
            to_output(world, it, output);
        }
        if let Some(ie) = entity(world, item) {
            remove_item(world, ie);
        }
    } else {
        to_output(world, item, output);
    }
    let _ = input;
}

/// Puts an item into the output slots (or drops it, §4.7).
fn to_output(world: &mut World, item: EntityId, output: Option<InvId>) {
    let ok = output.is_some_and(|out| {
        with_world_inventories(world, |store, f| {
            store.put_auto(f, item, out, None, None, PutOptions::default())
        })
        .unwrap_or(false)
    });
    if !ok {
        with_world_inventories(world, |store, f| store.drop_item(f, item, None, true, true));
    }
}

/// The item-stage system: every fabricator and deconstructor in item-list
/// order.
pub fn update_all(world: &mut World) {
    if !world.contains_resource::<FabricationLibrary>() {
        return;
    }
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        if world.get::<crate::sim::Disabled>(e).is_some() {
            continue;
        }
        if world.get::<FabricatorState>(e).is_some() {
            update_fabricator(world, e);
        }
        if world.get::<DeconstructorState>(e).is_some() {
            update_deconstructor(world, e);
        }
    }
}

/// A fabricator's state for its interface.
#[derive(Debug, Clone, PartialEq)]
pub struct FabricatorView {
    /// Table (prefab index, recipe index, hash) in table order.
    pub table: Vec<(usize, usize, u32)>,
    /// State.
    pub state: FabState,
    /// The recipe being fabricated.
    pub recipe: Option<u32>,
    /// Progress 0…1.
    pub progress: f32,
    /// Time until ready.
    pub remaining: f32,
    /// Required time of the run.
    pub required: f32,
    /// Amount still to fabricate.
    pub amount_remaining: i32,
    /// Input and output inventories.
    pub input: Option<InvId>,
    /// Output inventory.
    pub output: Option<InvId>,
    /// The component index.
    pub component: usize,
    /// `createbuttontext`, `fabricationlimitreachedtext`.
    pub texts: (String, String),
    /// Interface switches (sort, available-only, categories).
    pub interface: [bool; 3],
    /// `skillrequirementmultiplier`.
    pub skill_multiplier: f32,
}

/// Per-recipe state for a viewing character.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RecipeStatus {
    /// §3.7 passes.
    pub can: bool,
    /// Degree of success.
    pub degree: f32,
    /// Required time for the viewer.
    pub time: f32,
    /// Limit ≤ 0.
    pub sold_out: bool,
    /// The output can probably take the target.
    pub fits: bool,
}

impl Simulation {
    fn fab_entity(&self, id: EntityId) -> Option<Entity> {
        self.world().resource::<EntityIndex>().get(id)
    }

    /// The recipe and item facts of fabrication.
    pub fn fabrication_library(&self) -> Option<&FabricationLibrary> {
        self.world().get_resource::<FabricationLibrary>()
    }

    /// A fabricator's state for its interface.
    pub fn fabricator_view(&self, id: EntityId) -> Option<FabricatorView> {
        let s = self.world().get::<FabricatorState>(self.fab_entity(id)?)?;
        Some(FabricatorView {
            table: s
                .table
                .iter()
                .map(|t| (t.prefab, t.recipe, t.hash))
                .collect(),
            state: s.state,
            recipe: s.recipe,
            progress: s.progress,
            remaining: s.time_until_ready,
            required: s.required_time,
            amount_remaining: s.amount_remaining,
            input: container(self.world(), id, 0),
            output: container(self.world(), id, 1),
            component: s.component,
            texts: (s.create_text.clone(), s.limit_text.clone()),
            interface: s.interface,
            skill_multiplier: s.skill_multiplier,
        })
    }

    /// Recipe states for a viewing character (§8.8: the interface
    /// refreshes the ingredients itself while idle). In table order.
    pub fn fabricator_recipe_states(
        &mut self,
        id: EntityId,
        viewer: Option<EntityId>,
    ) -> Vec<RecipeStatus> {
        let Some(e) = self.fab_entity(id) else {
            return Vec::new();
        };
        let viewer_e = viewer.and_then(|v| self.fab_entity(v));
        let world = self.world_mut();
        let Some(s) = world.get::<FabricatorState>(e).cloned() else {
            return Vec::new();
        };
        let input = container(world, id, 0);
        let output = container(world, id, 1);
        let user = s.user.or(viewer_e);
        let (groups, _) = gather(world, e, input, user);
        s.table
            .iter()
            .map(|entry| {
                let (time, degree) = time_for(world, &s, entry, viewer_e);
                RecipeStatus {
                    can: can_fabricate(world, &s, entry, viewer_e, &groups, input),
                    degree,
                    time,
                    sold_out: s.limits.get(&entry.hash).is_some_and(|&l| l <= 0),
                    fits: output_fits(world, output, entry.prefab),
                }
            })
            .collect()
    }

    /// Available ingredient prefab identifiers for a viewer (input
    /// highlights, §8.5).
    pub fn fabricator_available(
        &self,
        id: EntityId,
        viewer: Option<EntityId>,
    ) -> Vec<(usize, Vec<EntityId>)> {
        let Some(e) = self.fab_entity(id) else {
            return Vec::new();
        };
        let viewer_e = viewer.and_then(|v| self.fab_entity(v));
        let input = container(self.world(), id, 0);
        gather(self.world(), e, input, viewer_e).0
    }

    /// Starts fabricating a recipe for a user (`amount` times, §8.7).
    pub fn start_fabrication(
        &mut self,
        id: EntityId,
        hash: u32,
        user: Option<EntityId>,
        amount: i32,
    ) -> bool {
        let Some(e) = self.fab_entity(id) else {
            return false;
        };
        let user_e = user.and_then(|u| self.fab_entity(u));
        let world = self.world_mut();
        if let Some(mut s) = world.get_mut::<FabricatorState>(e) {
            s.amount_to_fabricate = amount.clamp(1, logic::MAX_AMOUNT);
            s.amount_remaining = s.amount_to_fabricate;
        }
        start(world, e, hash, user_e)
    }

    /// Cancels a fabrication.
    pub fn cancel_fabrication(&mut self, id: EntityId) {
        if let Some(e) = self.fab_entity(id) {
            cancel(self.world_mut(), e);
        }
    }

    /// A deconstructor's state.
    pub fn deconstructor(&self, id: EntityId) -> Option<&DeconstructorState> {
        self.world().get::<DeconstructorState>(self.fab_entity(id)?)
    }

    /// Activates or stops a deconstructor (§4.3).
    pub fn set_deconstructor_active(&mut self, id: EntityId, active: bool, user: Option<EntityId>) {
        let Some(e) = self.fab_entity(id) else { return };
        let user_e = user.and_then(|u| self.fab_entity(u));
        set_deconstructor_active(self.world_mut(), e, active, user_e);
    }

    /// The fabrication events since the last call.
    pub fn take_fabrication_events(&mut self) -> Vec<FabricationEvent> {
        self.world_mut()
            .get_resource_mut::<FabricationEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// The fabricator recipe of a target identifier first in table order
    /// (save resume, §3.16).
    pub fn fabricator_resume_recipe(&self, id: EntityId, target: &str) -> Option<u32> {
        let s = self.world().get::<FabricatorState>(self.fab_entity(id)?)?;
        let lib = self.fabrication_library()?;
        s.table
            .iter()
            .find(|t| {
                lib.prefabs
                    .get(t.prefab)
                    .is_some_and(|p| p.identifier.eq_ignore_ascii_case(target))
            })
            .map(|t| t.hash)
    }
}
