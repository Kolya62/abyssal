// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The application pipeline: owners' target building, the single-target
//! and list entries, the core apply, intervals, lifetime and one-shot,
//! positions, property writes, afflictions and the enqueue of delayed
//! effects.
//! Rules: `docs/specs/status-effects.md` §4.1–§4.10, §5.1–§5.7, §6.4–§6.7,
//! §7, §9.1–§9.2, §10, §11, §13; decisions D1 and D2 of §19.

use std::sync::Arc;

use abyssal_content::status_effects::{
    ActionType, AfflictionTemplate, PropertyValue, RelatedItemType, RequiredItem, StatusEffectDef,
    TargetFlags as F, effect_conditions_pass,
};
use abyssal_core::random::{GameRng, MtRandom, range_f32, range_i32, value};
use bevy_ecs::prelude::{Entity, World};

use super::env::WorldEnv;
use super::props::{self, PropType, Value, WriteOutcome};
use super::target::{self, Target};
use super::{
    DelayEntry, DurationEntry, EffectHook, EffectLists, EffectRef, EffectState, EffectStates,
    HookKind, ItemFx, StateKey, push_hook, report,
};
use crate::EntityId;
use crate::sim::characters::Character;
use crate::sim::characters::health::{
    AfflictionRegistry, AttackAffliction, Blow, Healths, LimbHit, deal_with, with_healths,
};
use crate::sim::components::{GameId, ItemCondition, ItemRef, StructureRef, Unsynced};
use crate::sim::fire::{self, FireStart};
use crate::sim::inventory::{Inventories, InventoryDefs, Placements};
use crate::sim::machines::ItemLinks;
use crate::sim::scripting;

/// Arguments of one application by an owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApplyArgs {
    /// Delta time.
    pub dt: f32,
    /// The character involved (user, wearer, owner of the inventory).
    pub character: Option<Entity>,
    /// The character to blame; set on the effect object (§1.2).
    pub user: Option<EntityId>,
    /// A limb (Target::Limb).
    pub limb: Option<Target>,
    /// The use target.
    pub use_target: Option<Target>,
    /// A world position.
    pub position: Option<[f32; 2]>,
    /// Applied from a network event (skips the condition check).
    pub network: bool,
    /// Attack multiplier for this application.
    pub attack_multiplier: f32,
}

impl ApplyArgs {
    /// Defaults with delta time `dt`.
    pub fn new(dt: f32) -> Self {
        Self {
            dt,
            character: None,
            user: None,
            limb: None,
            use_target: None,
            position: None,
            network: false,
            attack_multiplier: 1.0,
        }
    }
}

// ---------------------------------------------------------------------
// State
// ---------------------------------------------------------------------

pub(crate) fn with_state<R>(
    world: &mut World,
    key: StateKey,
    f: impl FnOnce(&mut EffectState) -> R,
) -> R {
    let mut states = world.get_resource_or_insert_with(EffectStates::default);
    f(states.0.entry(key).or_default())
}

fn state_user(world: &World, key: StateKey) -> Option<EntityId> {
    world
        .get_resource::<EffectStates>()
        .and_then(|s| s.0.get(&key))
        .and_then(|s| s.user)
}

fn disabled(world: &World, key: StateKey) -> bool {
    world
        .get_resource::<EffectStates>()
        .and_then(|s| s.0.get(&key))
        .is_some_and(|s| s.disabled)
}

fn entity_removed(world: &World, e: Entity) -> bool {
    world.get_entity(e).is_err() || world.get::<Character>(e).is_some_and(|c| c.removed)
}

/// The interval gate (§5.5): true = go.
pub(crate) fn gate(world: &mut World, eff: &EffectRef, entity: Option<Entity>, dt: f32) -> bool {
    let interval = eff.def.interval;
    let Some(e) = entity else {
        return true;
    };
    if interval <= 0.0 {
        return true;
    }
    let known: Option<Vec<Entity>> = world
        .get_resource::<EffectStates>()
        .and_then(|s| s.0.get(&eff.key))
        .and_then(|s| s.intervals.as_ref())
        .map(|m| m.iter().map(|(x, _)| *x).collect());
    match known {
        Some(entities) => {
            let removed: Vec<Entity> = entities
                .into_iter()
                .filter(|&x| entity_removed(world, x))
                .collect();
            with_state(world, eff.key, |s| {
                let Some(map) = s.intervals.as_mut() else {
                    return true;
                };
                if let Some((_, rem)) = map.iter_mut().find(|(x, _)| *x == e) {
                    *rem -= dt;
                    if *rem > 0.0 {
                        return false;
                    }
                }
                map.retain(|(x, _)| !removed.contains(x));
                true
            })
        }
        None if eff.def.randomize_initial_interval => {
            let id = target::game_id(world, e).map_or(0, |i| i.0);
            // Matches original behaviour: a fresh Mersenne Twister seeded
            // with the entity id, one draw.
            let start = MtRandom::new(i32::from(id))
                .map(|mut mt| (mt.next_double() * f64::from(interval)) as f32)
                .unwrap_or(0.0);
            with_state(world, eff.key, |s| s.intervals = Some(vec![(e, start)]));
            false
        }
        None => true,
    }
}

fn reset_interval(world: &mut World, eff: &EffectRef, entity: Option<Entity>) {
    let interval = eff.def.interval;
    let Some(e) = entity.filter(|_| interval > 0.0) else {
        return;
    };
    with_state(world, eff.key, |s| {
        let map = s.intervals.get_or_insert_with(Vec::new);
        match map.iter_mut().find(|(x, _)| *x == e) {
            Some((_, rem)) => *rem = interval,
            None => map.push((e, interval)),
        }
    });
}

// ---------------------------------------------------------------------
// Validity, required items, conditions
// ---------------------------------------------------------------------

fn listed(def: &StatusEffectDef, name: &str) -> bool {
    def.target_identifiers
        .iter()
        .any(|t| t.eq_ignore_ascii_case(name))
}

fn item_identifier(world: &World, e: Entity) -> Option<String> {
    let prefab = world.get::<ItemRef>(e)?.prefab;
    Some(
        world
            .get_resource::<InventoryDefs>()?
            .0
            .get(prefab)?
            .identifier
            .clone(),
    )
}

/// The item's tags (instance tags, else the prefab's).
pub(crate) fn item_tags(world: &World, e: Entity) -> Vec<String> {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return Vec::new();
    };
    match world
        .get_resource::<Placements>()
        .and_then(|p| p.0.get(&id))
    {
        Some(p) => p.tags.clone(),
        None => props::prefab_tags(world, e),
    }
}

fn inside_outside_ok(def: &StatusEffectDef, hull: Option<Entity>) -> bool {
    !(def.only_inside && hull.is_none()) && !(def.only_outside && hull.is_some())
}

fn item_listed(world: &World, def: &StatusEffectDef, e: Entity) -> bool {
    item_tags(world, e).iter().any(|t| listed(def, t))
        || item_identifier(world, e).is_some_and(|id| listed(def, &id))
}

/// Target validity (§4.8).
pub(crate) fn valid(world: &World, def: &StatusEffectDef, t: Target) -> bool {
    let none = def.target_identifiers.is_empty();
    match t {
        Target::Item(e) => {
            if (def.only_inside || def.only_outside)
                && !inside_outside_ok(def, target::item_hull(world, e))
            {
                return false;
            }
            none || listed(def, "item") || item_listed(world, def, e)
        }
        Target::Component(e, k) => {
            if (def.only_inside || def.only_outside)
                && !inside_outside_ok(def, target::item_hull(world, e))
            {
                return false;
            }
            if !def.target_item_component.is_empty() {
                let name = target::component_name(world, e, k).unwrap_or_default();
                if !name.eq_ignore_ascii_case(def.target_item_component.trim()) {
                    return false;
                }
            }
            none || listed(def, "itemcomponent") || item_listed(world, def, e)
        }
        Target::Character(e) => {
            if (def.only_inside || def.only_outside)
                && !inside_outside_ok(def, target::entity_hull(world, e))
            {
                return false;
            }
            if none || listed(def, "character") {
                return true;
            }
            let Some(ch) = world.get::<Character>(e) else {
                return false;
            };
            if listed(def, "monster") {
                return !ch.species.eq_ignore_ascii_case("human")
                    && !super::species_group(world, &ch.species).eq_ignore_ascii_case("human");
            }
            listed(def, &ch.species)
        }
        // Structure prefab identifiers and names are not kept in the
        // simulation yet: only the `structure` keyword matches.
        Target::Structure(_) => none || listed(def, "structure"),
        Target::Hull(_) => none || listed(def, "hull"),
        Target::Limb(e, k) => {
            none || world
                .get::<crate::sim::characters::Ragdoll>(e)
                .and_then(|rd| rd.limbs.get(k as usize))
                .is_some_and(|l| listed(def, &format!("{:?}", l.limb_type)))
        }
    }
}

fn matches_rule(world: &World, rule: &RequiredItem, item: Entity) -> bool {
    let id = item_identifier(world, item).unwrap_or_default();
    let tags = item_tags(world, item);
    let has = |list: &[String], n: &str| list.iter().any(|x| x.eq_ignore_ascii_case(n));
    if has(&rule.excluded, &id) || tags.iter().any(|t| has(&rule.excluded, t)) {
        return false;
    }
    if let Some(c) = world.get::<ItemCondition>(item) {
        if rule.exclude_broken && !rule.require_empty && c.value <= 0.0 {
            return false;
        }
        if rule.exclude_full_condition && crate::sim::inventory::nearly_equal(c.value, c.max) {
            return false;
        }
    }
    if has(&rule.identifiers, &id) || tags.iter().any(|t| has(&rule.identifiers, t)) {
        return true;
    }
    rule.allow_variants
        && world
            .get::<ItemRef>(item)
            .and_then(|r| world.get_resource::<InventoryDefs>()?.0.get(r.prefab))
            .and_then(|d| d.variant_of.clone())
            .is_some_and(|v| has(&rule.identifiers, &v))
}

fn rule_passes(world: &World, rule: &RequiredItem, entity: Option<Entity>) -> bool {
    let Some(e) = entity else {
        return true;
    };
    let is_char = world.get::<Character>(e).is_some();
    match rule.kind {
        RelatedItemType::None | RelatedItemType::Invalid => true,
        RelatedItemType::Contained => {
            if is_char {
                return false;
            }
            let mut items = Vec::new();
            target::contained_items(world, e, true, &mut items);
            if rule.target_slot >= 0 {
                items.retain(|&i| target::slot_in(world, e, i) == Some(rule.target_slot as usize));
            }
            if items.is_empty() {
                return rule.match_on_empty || rule.require_empty;
            }
            if rule.require_empty {
                return false;
            }
            items.iter().any(|&i| matches_rule(world, rule, i))
        }
        RelatedItemType::Container => {
            let container = (!is_char).then(|| target::container_item(world, e));
            match container.flatten() {
                Some(c) => matches_rule(world, rule, c),
                None => rule.match_on_empty || rule.require_empty,
            }
        }
        RelatedItemType::Equipped | RelatedItemType::Picked => {
            if !is_char {
                return false;
            }
            let Some(cid) = target::game_id(world, e) else {
                return false;
            };
            let empty_will_do = rule.match_on_empty || rule.require_empty;
            let picked = rule.kind == RelatedItemType::Picked;
            let store = world.get_resource::<Inventories>();
            let mut items = target::character_items(world, e);
            if picked && rule.target_slot >= 0 {
                items.retain(|&i| target::slot_in(world, e, i) == Some(rule.target_slot as usize));
            }
            if picked && items.is_empty() {
                return empty_will_do;
            }
            let found = items.into_iter().find(|&i| {
                let worn = || {
                    target::game_id(world, i)
                        .zip(store)
                        .is_some_and(|(iid, s)| s.has_equipped(cid, iid, None))
                };
                (picked || worn()) && matches_rule(world, rule, i)
            });
            match found {
                Some(i) => {
                    let used_up = world.get::<ItemCondition>(i).is_none_or(|c| c.value <= 0.0);
                    !rule.require_empty || used_up
                }
                None => !picked && empty_will_do,
            }
        }
    }
}

/// Required items (§4.10).
pub(crate) fn required_items_pass(
    world: &World,
    def: &StatusEffectDef,
    entity: Option<Entity>,
) -> bool {
    def.required_items
        .iter()
        .all(|r| rule_passes(world, r, entity))
}

/// Conditions (§5.7).
pub(crate) fn conditions_pass(world: &World, def: &StatusEffectDef, targets: &[Target]) -> bool {
    if def.conditionals.is_empty() {
        return true;
    }
    if targets.is_empty()
        && !def.required_items.is_empty()
        && def.required_items.iter().all(|r| r.match_on_empty)
    {
        return true;
    }
    effect_conditions_pass(
        &WorldEnv { world },
        &def.conditionals,
        def.conditional_comparison,
        targets,
    )
}

// ---------------------------------------------------------------------
// Position
// ---------------------------------------------------------------------

/// The effect position (§5.4) with its two unsynced draws.
pub(crate) fn position(
    world: &mut World,
    def: &StatusEffectDef,
    entity: Option<Entity>,
    targets: &[Target],
    given: Option<[f32; 2]>,
) -> [f32; 2] {
    let mut p = given
        .or_else(|| entity.and_then(|e| target::entity_position(world, e)))
        .unwrap_or([0.0; 2]);
    if given.is_none() {
        let living_char = entity.filter(|&e| world.get::<Character>(e).is_some_and(|c| !c.removed));
        if let Some(e) = living_char.filter(|_| !def.target_limbs.is_empty()) {
            if let Some(lp) = first_listed_limb(world, def, e)
                .and_then(|k| target::limb_world_position(world, e, k))
            {
                p = lp;
            }
        } else if def.targets.any(F::CONTAINED) {
            if let Some(ip) = targets
                .iter()
                .find_map(|t| t.item())
                .map(|i| target::item_world_position(world, i))
            {
                p = ip;
            }
        } else if let Some(lp) = targets.iter().find_map(|&t| match t {
            Target::Limb(e, k) => target::limb_world_position(world, e, k),
            Target::Character(e) if !def.target_limbs.is_empty() => {
                first_listed_limb(world, def, e)
                    .and_then(|k| target::limb_world_position(world, e, k))
            }
            _ => None,
        }) {
            p = lp;
        }
    }
    let mut offset = def.offset;
    if def.offset_copies_entity_transform
        && let Some(e) = entity.filter(|&e| world.get::<ItemRef>(e).is_some())
        && let Some(id) = target::game_id(world, e)
        && let Some(pl) = world
            .get_resource::<Placements>()
            .and_then(|p| p.0.get(&id))
    {
        offset = [offset[0] * pl.scale, offset[1] * pl.scale];
        if pl.flipped[0] {
            offset[0] = -offset[0];
        }
        if pl.flipped[1] {
            offset[1] = -offset[1];
        }
        let (s, c) = (-pl.rotation).sin_cos();
        offset = [offset[0] * c - offset[1] * s, offset[0] * s + offset[1] * c];
    }
    let dir = match world.get_resource_mut::<Unsynced>() {
        Some(mut rng) => {
            let len = range_f32(&mut rng.0, 0.0, def.random_offset);
            abyssal_core::random::vector(&mut rng.0, len)
        }
        None => [0.0; 2],
    };
    [p[0] + offset[0] + dir[0], p[1] + offset[1] + dir[1]]
}

fn first_listed_limb(world: &World, def: &StatusEffectDef, e: Entity) -> Option<u16> {
    let rd = world.get::<crate::sim::characters::Ragdoll>(e)?;
    def.target_limbs.iter().find_map(|lt| {
        rd.limbs
            .iter()
            .position(|l| l.limb_type == *lt)
            .map(|k| k as u16)
    })
}

// ---------------------------------------------------------------------
// Owners
// ---------------------------------------------------------------------

/// Resolves an item effect's override (§2.12): the first override with the
/// effect's identifier in the item's contents, then in linked items'.
fn resolve_override(world: &mut World, item: Entity, eff: &EffectRef) -> EffectRef {
    if eff.def.identifier.is_empty() || eff.def.is_override {
        return eff.clone();
    }
    let mut owners = Vec::new();
    target::contained_items(world, item, false, &mut owners);
    if let Some(links) = world
        .get_resource::<ItemLinks>()
        .and_then(|l| l.0.get(&item))
    {
        for &l in links {
            if l != item {
                target::contained_items(world, l, false, &mut owners);
            }
        }
    }
    for o in owners {
        let Some(fx) = world.get::<ItemFx>(o) else {
            continue;
        };
        let Some(i) = fx.effects.override_named(&eff.def.identifier) else {
            continue;
        };
        let template = &fx.effects.effects[i as usize];
        let mut def = (**template).clone();
        def.action = eff.def.action;
        def.targets = eff.def.targets;
        def.target_item_component = eff.def.target_item_component.clone();
        def.target_identifiers = eff.def.target_identifiers.clone();
        def.target_particle_emitter = eff.def.target_particle_emitter.clone();
        return EffectRef {
            def: Arc::new(def),
            key: StateKey::Item(o, i),
        };
    }
    eff.clone()
}

/// One item applies one of its effects (§4.1).
pub(crate) fn apply_item_effect(
    world: &mut World,
    item: Entity,
    eff: &EffectRef,
    action: ActionType,
    args: &ApplyArgs,
    check_condition: bool,
) {
    let eff = resolve_override(world, item, eff);
    let def = eff.def.clone();
    if !gate(world, &eff, Some(item), args.dt) {
        return;
    }
    if !def.target_particle_emitter.is_empty() {
        // Client-only emitter retargeting: no emitter properties exist.
        return;
    }
    if !args.network
        && check_condition
        && world
            .get::<ItemCondition>(item)
            .is_some_and(|c| c.value <= 0.0)
        && !def.allow_when_broken
        && def.action != ActionType::OnBroken
    {
        return;
    }
    if def.action != action {
        return;
    }
    let mut has_targets = def.target_identifiers.is_empty();
    let mut targets: Vec<Target> = Vec::new();
    if def.targets.any(F::CONTAINED) {
        let mut items = Vec::new();
        target::contained_items(world, item, def.target_contained_recursively, &mut items);
        for c in items {
            if !def.target_identifiers.is_empty() && !item_listed(world, &def, c) {
                continue;
            }
            if def.target_slot >= 0
                && target::slot_in(world, item, c) != Some(def.target_slot as usize)
            {
                continue;
            }
            has_targets = true;
            target::property_objects(world, c, &mut targets);
        }
    }
    if def.targets.nearby() {
        let center = target::item_world_position(world, item);
        target::nearby(world, &def, center, &mut targets);
        if !targets.is_empty() {
            has_targets = true;
        }
    }
    if def.targets.any(F::USE_TARGET)
        && let Some(u) = args.use_target
    {
        targets.push(u);
        has_targets = true;
    }
    if def.targets.linked() {
        let parent_links = def.targets.any(F::PARENT_LINKED_ITEM_COMPONENT);
        let owner = if parent_links {
            target::container_item(world, item).unwrap_or(item)
        } else {
            item
        };
        let links = world
            .get_resource::<ItemLinks>()
            .and_then(|l| l.0.get(&owner).cloned())
            .unwrap_or_default();
        let component_flag = def
            .targets
            .any(F::LINKED_ITEM_COMPONENT.with(F::PARENT_LINKED_ITEM_COMPONENT));
        for l in links {
            if world.get::<ItemRef>(l).is_some() {
                if component_flag {
                    let n = target::component_count(world, l) as u16;
                    if let Some(k) = (0..n).find(|&k| {
                        target::component_name(world, l, k).is_some_and(|c| {
                            c.eq_ignore_ascii_case(def.target_item_component.trim())
                        })
                    }) {
                        targets.push(Target::Component(l, k));
                    }
                } else {
                    target::property_objects(world, l, &mut targets);
                }
            } else if def.targets.0 != F::LINKED_ITEM_COMPONENT.0 {
                if world.get::<crate::sim::water::HullState>(l).is_some() {
                    targets.push(Target::Hull(l));
                } else if world.get::<StructureRef>(l).is_some() {
                    targets.push(Target::Structure(l));
                }
            }
        }
    }
    if !has_targets {
        return;
    }
    if def.targets.any(F::HULL)
        && let Some(h) = target::item_hull(world, item)
    {
        targets.push(Target::Hull(h));
    }
    if def.targets.any(F::THIS) {
        target::property_objects(world, item, &mut targets);
    }
    if let Some(ch) = args.character {
        if def.targets.any(F::CHARACTER) {
            let owner = (action == ActionType::OnContained)
                .then(|| inventory_character(world, item))
                .flatten();
            targets.push(Target::Character(owner.unwrap_or(ch)));
        }
        if def.targets.any(F::ALL_LIMBS) {
            limbs_of(world, ch, |_| true, &mut targets);
        }
        if def.targets.any(F::LIMB) && args.limb.is_none() && !def.target_limbs.is_empty() {
            let wanted = def.target_limbs.clone();
            limbs_of(world, ch, |lt| wanted.contains(&lt), &mut targets);
        }
    }
    if def.targets.any(F::LIMB)
        && let Some(l) = args.limb
    {
        targets.push(l);
    }
    if def.targets.any(F::PARENT)
        && let Some(c) = target::container_item(world, item)
    {
        target::property_objects(world, c, &mut targets);
    }
    apply_effect_list(
        world,
        &eff,
        action,
        args.dt,
        Some(item),
        targets,
        args.position,
    );
}

fn inventory_character(world: &World, item: Entity) -> Option<Entity> {
    let id = target::game_id(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.get(store.parent(id)?)?;
    world
        .resource::<crate::sim::EntityIndex>()
        .get(inv.owner_character()?)
}

fn limbs_of(
    world: &World,
    ch: Entity,
    want: impl Fn(abyssal_content::characters::LimbType) -> bool,
    out: &mut Vec<Target>,
) {
    if let Some(rd) = world.get::<crate::sim::characters::Ragdoll>(ch) {
        for (k, l) in rd.limbs.iter().enumerate() {
            if want(l.limb_type) {
                out.push(Target::Limb(ch, k as u16));
            }
        }
    }
}

/// An item applies every effect of `action` in its merged component lists
/// (the item-level entry point: no condition check).
pub fn apply_item_effects(world: &mut World, item: Entity, action: ActionType, args: &ApplyArgs) {
    let Some(fx) = world.get::<ItemFx>(item).map(|f| f.effects.clone()) else {
        return;
    };
    if !fx.mask.contains(action) {
        return;
    }
    let list: Vec<u32> = fx.merged().map(|(_, i)| i).collect();
    for i in list {
        let def = fx.effects[i as usize].clone();
        if def.action != action {
            continue;
        }
        if let Some(u) = args.user {
            with_state(world, StateKey::Item(item, i), |s| s.user = Some(u));
        }
        let eff = EffectRef {
            def,
            key: StateKey::Item(item, i),
        };
        apply_item_effect(world, item, &eff, action, args, false);
    }
}

/// A component applies its list for `action` (§4.2).
pub fn apply_component_effects(
    world: &mut World,
    item: Entity,
    component: usize,
    action: ActionType,
    args: &ApplyArgs,
) {
    let Some(fx) = world.get::<ItemFx>(item).map(|f| f.effects.clone()) else {
        return;
    };
    let Some(comp) = fx.components.get(component) else {
        return;
    };
    if !comp.mask.contains(action) {
        return;
    }
    let broken = world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0);
    let mut lowers = false;
    for &i in &comp.effects {
        let def = fx.effects[i as usize].clone();
        if def.action != action {
            continue;
        }
        if broken && !def.allow_when_broken && def.action != ActionType::OnBroken {
            continue;
        }
        let key = StateKey::Item(item, i);
        let user = args.user;
        let mult = args.attack_multiplier;
        with_state(world, key, |s| {
            if user.is_some() {
                s.user = user;
            }
            s.attack_multiplier = mult;
        });
        let mut a = *args;
        if let Some(u) = user
            && def.targets.any(F::CHARACTER)
            && !def.targets.any(F::USE_TARGET)
        {
            a.character = world
                .resource::<crate::sim::EntityIndex>()
                .get(u)
                .or(a.character);
        }
        lowers |= def.lowers_condition();
        let eff = EffectRef { def, key };
        apply_item_effect(world, item, &eff, action, &a, false);
        with_state(world, key, |s| s.attack_multiplier = 1.0);
    }
    if lowers
        && let Some(u) = args.user
        && action != ActionType::OnBroken
    {
        for c in &fx.components {
            for &i in &c.effects {
                if fx.effects[i as usize].action == ActionType::OnBroken {
                    with_state(world, StateKey::Item(item, i), |s| s.user = Some(u));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------
// Entries
// ---------------------------------------------------------------------

/// The list entry (§5.2), or the delayed list enqueue (§9.2).
pub fn apply_effect_list(
    world: &mut World,
    eff: &EffectRef,
    action: ActionType,
    dt: f32,
    entity: Option<Entity>,
    targets: Vec<Target>,
    position: Option<[f32; 2]>,
) {
    let def = eff.def.clone();
    if def.delay.is_some() {
        enqueue_list(world, eff, action, dt, entity, targets, position);
        return;
    }
    if disabled(world, eff.key) || def.action != action {
        return;
    }
    if !gate(world, eff, entity, dt) {
        return;
    }
    let filtered: Vec<Target> = targets
        .into_iter()
        .filter(|&t| valid(world, &def, t))
        .collect();
    if filtered.is_empty()
        && (!def.target_identifiers.is_empty() || def.only_inside || def.only_outside)
    {
        return;
    }
    if !required_items_pass(world, &def, entity) {
        if def.play_sound_on_required_item_failure && !def.sounds.is_empty() {
            let pos = self::position(world, &def, entity, &filtered, position);
            hook(world, eff, entity, pos, HookKind::Alarm);
        }
        return;
    }
    if !conditions_pass(world, &def, &filtered) {
        return;
    }
    if def.has_duration() && !def.stackable {
        let user = state_user(world, eff.key);
        let mut lists = world.get_resource_or_insert_with(EffectLists::default);
        if let Some(entry) = lists
            .duration
            .iter_mut()
            .find(|d| d.effect.key == eff.key && d.targets == filtered)
        {
            entry.timer = entry.timer.max(def.duration);
            entry.duration = entry.timer;
            entry.user = user;
            return;
        }
    }
    core_apply(world, eff, dt, entity, filtered, position);
}

/// The single-target entry (§5.1), or the delayed single enqueue (§9.1).
pub fn apply_effect_single(
    world: &mut World,
    eff: &EffectRef,
    action: ActionType,
    dt: f32,
    entity: Option<Entity>,
    target: Target,
    position: Option<[f32; 2]>,
) {
    let def = eff.def.clone();
    if def.delay.is_some() {
        enqueue_single(world, eff, action, entity, target, position);
        return;
    }
    if disabled(world, eff.key) || def.action != action {
        return;
    }
    if !required_items_pass(world, &def, entity) || !valid(world, &def, target) {
        return;
    }
    if def.has_duration() && !def.stackable {
        let user = state_user(world, eff.key);
        let mut lists = world.get_resource_or_insert_with(EffectLists::default);
        if let Some(entry) = lists
            .duration
            .iter_mut()
            .find(|d| d.effect.key == eff.key && d.targets.first() == Some(&target))
        {
            if def.reset_duration_when_reapplied {
                entry.timer = entry.timer.max(def.duration);
                entry.duration = entry.timer;
                entry.user = user;
            }
            return;
        }
    }
    let mut targets = Vec::new();
    match target {
        Target::Item(e) => target::property_objects(world, e, &mut targets),
        t => targets.push(t),
    }
    if !conditions_pass(world, &def, &targets) {
        return;
    }
    core_apply(world, eff, dt, entity, targets, position);
}

fn enqueue_single(
    world: &mut World,
    eff: &EffectRef,
    action: ActionType,
    entity: Option<Entity>,
    target: Target,
    position: Option<[f32; 2]>,
) {
    let def = eff.def.clone();
    if def.action != action || !required_items_pass(world, &def, entity) {
        return;
    }
    if !def.stackable
        && world.get_resource::<EffectLists>().is_some_and(|l| {
            l.delayed
                .iter()
                .any(|d| d.effect.key == eff.key && d.targets.first() == Some(&target))
        })
    {
        return;
    }
    if !valid(world, &def, target) {
        return;
    }
    let targets = vec![target];
    if !conditions_pass(world, &def, &targets) {
        return;
    }
    with_state(world, eff.key, |s| s.scratch = targets.clone());
    let follow = position.is_none();
    let pos = position.unwrap_or_else(|| self::position(world, &def, entity, &targets, None));
    let delay = def.delay.map_or(0.0, |d| d.seconds);
    world
        .resource_mut::<EffectLists>()
        .delayed
        .push(DelayEntry {
            effect: eff.clone(),
            entity,
            targets,
            delay,
            position: Some(pos),
            follow,
        });
}

fn enqueue_list(
    world: &mut World,
    eff: &EffectRef,
    action: ActionType,
    dt: f32,
    entity: Option<Entity>,
    targets: Vec<Target>,
    position: Option<[f32; 2]>,
) {
    let def = eff.def.clone();
    if def.action != action || disabled(world, eff.key) {
        return;
    }
    if !gate(world, eff, entity, dt) {
        return;
    }
    if !required_items_pass(world, &def, entity) {
        return;
    }
    if !def.stackable
        && world.get_resource::<EffectLists>().is_some_and(|l| {
            l.delayed
                .iter()
                .any(|d| d.effect.key == eff.key && d.targets == targets)
        })
    {
        return;
    }
    let filtered: Vec<Target> = targets
        .into_iter()
        .filter(|&t| valid(world, &def, t))
        .collect();
    if !conditions_pass(world, &def, &filtered) {
        return;
    }
    with_state(world, eff.key, |s| s.scratch = filtered.clone());
    let delay = def.delay.map_or(0.0, |d| d.seconds);
    world
        .resource_mut::<EffectLists>()
        .delayed
        .push(DelayEntry {
            effect: eff.clone(),
            entity,
            targets: filtered,
            delay,
            position,
            follow: false,
        });
}

// ---------------------------------------------------------------------
// Core apply
// ---------------------------------------------------------------------

fn hook(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    position: [f32; 2],
    kind: HookKind,
) {
    let user = state_user(world, eff.key);
    let source_limb = world
        .get_resource::<EffectStates>()
        .and_then(|s| s.0.get(&eff.key)?.source_limb);
    let h = EffectHook {
        effect: eff.def.clone(),
        key: eff.key,
        entity,
        user,
        source_limb,
        position,
        kind,
    };
    push_hook(world, h.clone());
    // Explosions, `<Use>`, `<Remove>` and item spawns are carried out by
    // the weapons module (`attacks-and-explosions.md` §8).
    crate::sim::weapons::effect_hook(world, &h);
    // The rest belongs to characters, events and the AI.
    super::actions::carry_out(world, &h);
}

/// The core apply (§5.3).
pub(crate) fn core_apply(
    world: &mut World,
    eff: &EffectRef,
    dt: f32,
    entity: Option<Entity>,
    targets: Vec<Target>,
    given: Option<[f32; 2]>,
) {
    let def = eff.def.clone();
    if disabled(world, eff.key) {
        return;
    }
    if !world.contains_resource::<Unsynced>() {
        // Worlds built without the simulation's streams (tools, tests).
        world.insert_resource(Unsynced(MtRandom::from_u32(0)));
    }
    if def.lifetime > 0.0 {
        let alive = with_state(world, eff.key, |s| {
            let t = s.lifetime.get_or_insert(def.lifetime);
            *t -= dt;
            *t > 0.0
        });
        if !alive {
            return;
        }
    }
    if !gate(world, eff, entity, dt) {
        return;
    }
    let hull = entity.and_then(|e| target::entity_hull(world, e));
    let mut pos = position(world, &def, entity, &targets, given);
    // Mods can end it here (`lua-mods.md` §4.1).
    for element in &def.mod_hooks {
        let name = element.attr("name").unwrap_or_default().to_owned();
        let stopped = scripting::stopped(world, &name, |_| {
            use scripting::Arg;
            vec![
                Arg::Text(format!("{:?}", def.action)),
                Arg::Number(f64::from(dt)),
                entity.map_or(Arg::Nil, Arg::Entity),
                Arg::Things(targets.clone()),
                Arg::Vector(pos),
                Arg::Element(Arc::clone(element)),
            ]
        });
        if stopped {
            return;
        }
    }
    // 6. Use.
    if let Some(u) = &def.use_item {
        let items: Vec<Target> = targets
            .iter()
            .copied()
            .filter(|t| matches!(t, Target::Item(_)))
            .collect();
        let use_target = targets
            .iter()
            .copied()
            .find(|t| matches!(t, Target::Character(_) | Target::Limb(..)));
        for _ in 0..u.count {
            hook(
                world,
                eff,
                entity,
                pos,
                HookKind::Use {
                    items: items.clone(),
                    use_target,
                    dt,
                },
            );
        }
    }
    // 7. Drop, remove, sever, hide.
    if def.drop_items {
        for &t in targets.iter().filter(|t| matches!(t, Target::Item(_))) {
            hook(world, eff, entity, pos, HookKind::DropItem(t));
        }
    }
    if def.drop_contained_items {
        for &t in targets
            .iter()
            .filter(|t| matches!(t, Target::Item(_) | Target::Character(_)))
        {
            hook(world, eff, entity, pos, HookKind::DropContained(t));
        }
    }
    if def.remove_items {
        for &t in targets.iter().filter(|t| matches!(t, Target::Item(_))) {
            hook(world, eff, entity, pos, HookKind::RemoveItem(t));
        }
    }
    if def.remove_character.is_some() {
        for &t in targets
            .iter()
            .filter(|t| matches!(t, Target::Character(_) | Target::Limb(..)))
        {
            hook(world, eff, entity, pos, HookKind::RemoveCharacter(t));
        }
    }
    if def.sever_limbs || def.hide_limb.is_some() {
        for &t in targets
            .iter()
            .filter(|t| matches!(t, Target::Character(_) | Target::Limb(..)))
        {
            if def.sever_limbs {
                hook(world, eff, entity, pos, HookKind::SeverLimbs(t));
            }
            if def.hide_limb.is_some() {
                hook(world, eff, entity, pos, HookKind::HideLimb(t));
            }
        }
    }
    // 8. Duration entry or immediate property changes.
    if def.has_duration() {
        let user = state_user(world, eff.key);
        world
            .resource_mut::<EffectLists>()
            .duration
            .push(DurationEntry {
                effect: eff.clone(),
                entity,
                targets: targets.clone(),
                duration: def.duration,
                timer: def.duration,
                user,
            });
    } else {
        for &t in &targets {
            if target::removed(world, t) {
                continue;
            }
            if let Target::Item(e) = t
                && def.random_condition != [0.0, 0.0]
            {
                let v = {
                    let mut rng = world.resource_mut::<Unsynced>();
                    range_f32(&mut rng.0, def.random_condition[0], def.random_condition[1])
                };
                let cur = world.get::<ItemCondition>(e).map_or(0.0, |c| c.value);
                let n = modified(&def, cur, v, dt);
                write_and_follow(world, t, "condition", Value::Float(n));
            }
            if let Target::Limb(e, k) = t
                && let Some(lp) = target::limb_world_position(world, e, k)
            {
                pos = [lp[0] + def.offset[0], lp[1] + def.offset[1]];
            }
            for pe in &def.property_effects {
                if let Target::Item(e) = t
                    && !def.target_item_component.is_empty()
                    && targets.iter().any(|o| {
                        matches!(o, Target::Component(oe, _) if *oe == e)
                            && props::read(world, *o, &pe.name).is_some()
                    })
                {
                    continue;
                }
                apply_property(world, &def, t, &pe.name, &pe.value, dt);
            }
        }
    }
    // 9. Explosions.
    for n in 0..def.explosions.len() {
        hook(world, eff, entity, pos, HookKind::Explosion(n));
    }
    // 10. Per-target actions.
    if !def.has_duration() {
        for &t in &targets {
            if !def.afflictions.is_empty() {
                afflictions_immediate(world, eff, entity, t, dt, pos);
            }
            if !def.reduce_afflictions.is_empty() {
                reductions(world, eff, entity, t, dt, false);
            }
            let ch_like = matches!(t, Target::Character(_) | Target::Limb(..));
            if !def.ai_triggers.is_empty() && ch_like {
                hook(world, eff, entity, pos, HookKind::AiTriggers(t));
            }
            if !def.talent_triggers.is_empty() && ch_like {
                hook(world, eff, entity, pos, HookKind::TalentTriggers(t));
                if let Some(c) = t.character().filter(|_| !target::removed(world, t)) {
                    crate::sim::talents::effect_triggers(world, c, &def.talent_triggers);
                }
            }
            if !def.trigger_animations.is_empty() && ch_like {
                trigger_animations(world, &def, t);
            }
            if let Target::Item(e) = t
                && (!def.add_tags.is_empty() || !def.remove_tags.is_empty())
            {
                edit_tags(world, e, &def);
            }
            if !def.force_say.is_empty() && ch_like {
                hook(world, eff, entity, pos, HookKind::ForceSay(t));
            }
            let authority = !def.give_experience.is_empty()
                || !def.give_skills.is_empty()
                || def.refund_talents > 0
                || !def.give_talent_infos.is_empty()
                || !def.event_targets.is_empty();
            if authority {
                hook(world, eff, entity, pos, HookKind::AuthorityActions(t));
            }
            // Experience, refund points and talents (§11.6).
            if authority && let Some(c) = t.character().filter(|_| !target::removed(world, t)) {
                crate::sim::talents::effect_gifts(world, c, &def);
            }
            // `<GiveSkill>` (§11.6, `character-info.md` §4.6).
            if !def.give_skills.is_empty()
                && let Some(c) = t.character()
            {
                crate::sim::info::skills::give_skills(world, c, &def.give_skills, dt);
            }
        }
    }
    // 11. Fire.
    if def.fire_size > 0.0 && entity.is_some() {
        let source = state_user(world, eff.key);
        let start = FireStart {
            hint: hull,
            size: Some([def.fire_size, 10.0]),
            source,
            ..FireStart::at(pos)
        };
        fire::start_fire(world, &start);
    }
    // 12. Recipes, events (authority).
    if !def.unlock_recipes.is_empty() {
        hook(world, eff, entity, pos, HookKind::UnlockRecipes);
        crate::sim::talents::unlock_recipes(world, &def.unlock_recipes);
    }
    if !def.trigger_events.is_empty() {
        let entities: Vec<Target> = targets.iter().copied().filter(|t| t.is_entity()).collect();
        hook(world, eff, entity, pos, HookKind::TriggerEvents(entities));
    }
    // 13. Spawns (authority, with an entity).
    if entity.is_some() {
        spawn_characters(world, eff, entity, &targets, pos);
        if !spawn_items(world, eff, entity, &targets, pos) {
            // Decision D1: a broken count range aborts the application.
            return;
        }
    }
    // 14. Presentation (client).
    if !def.sounds.is_empty() || !def.particle_emitters.is_empty() {
        hook(
            world,
            eff,
            entity,
            pos,
            HookKind::Presentation {
                play_sound: true,
                dt,
            },
        );
    }
    // 15–16.
    if def.one_shot {
        with_state(world, eff.key, |s| s.disabled = true);
    }
    reset_interval(world, eff, entity);
}

fn spawn_characters(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    targets: &[Target],
    pos: [f32; 2],
) {
    let def = &eff.def;
    if def.spawn_characters.is_empty() {
        return;
    }
    if def.spawn_character_randomly {
        let n = def.spawn_characters.len() as i32;
        let i = {
            let mut rng = world.resource_mut::<Unsynced>();
            range_i32(&mut rng.0, 0, n)
        };
        hook(
            world,
            eff,
            entity,
            pos,
            HookKind::SpawnCharacter {
                entry: i as usize,
                targets: targets.to_vec(),
            },
        );
    } else {
        for i in 0..def.spawn_characters.len() {
            let kind = HookKind::SpawnCharacter {
                entry: i,
                targets: targets.to_vec(),
            };
            hook(world, eff, entity, pos, kind);
        }
    }
}

/// Item spawns (§10.1): false when a count range is broken (the original
/// throws out of the application, decision D1).
fn spawn_items(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    targets: &[Target],
    pos: [f32; 2],
) -> bool {
    let def = eff.def.clone();
    if def.spawn_items.is_empty() {
        return true;
    }
    let entries: Vec<usize> = if def.spawn_item_randomly {
        let n = def.spawn_items.len() as i32;
        let mut rng = world.resource_mut::<Unsynced>();
        vec![range_i32(&mut rng.0, 0, n) as usize]
    } else {
        (0..def.spawn_items.len()).collect()
    };
    for i in entries {
        let s = &def.spawn_items[i];
        let upper = s.max_count.saturating_add(1);
        if upper < s.min_count {
            report(
                world,
                format!(
                    "spawn item \"{}\" (line {}): count range {}..{} is invalid; the rest of the effect is skipped",
                    s.identifier, def.line, s.min_count, s.max_count
                ),
            );
            return false;
        }
        let (count, roll) = {
            let mut rng = world.resource_mut::<Unsynced>();
            let c = range_i32(&mut rng.0, s.min_count, upper);
            (c, value(&mut rng.0))
        };
        if roll >= s.probability {
            continue;
        }
        if s.position == abyssal_content::status_effects::SpawnPosition::Target {
            for &t in targets.iter().filter(|t| t.is_entity()) {
                let tp = target::target_position(world, t).unwrap_or(pos);
                hook(
                    world,
                    eff,
                    entity,
                    tp,
                    HookKind::SpawnItem {
                        entry: i,
                        count,
                        target: Some(t),
                    },
                );
            }
        } else {
            hook(
                world,
                eff,
                entity,
                pos,
                HookKind::SpawnItem {
                    entry: i,
                    count,
                    target: None,
                },
            );
        }
    }
    true
}

fn edit_tags(world: &mut World, e: Entity, def: &StatusEffectDef) {
    let prefab = props::prefab_tags(world, e);
    let Some(p) = placement_with_tags(world, e) else {
        return;
    };
    for t in &def.add_tags {
        add_to(p, t);
    }
    for t in &def.remove_tags {
        if prefab.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            continue;
        }
        p.tags.retain(|x| !x.eq_ignore_ascii_case(t));
    }
}

/// Where an item keeps the tags of its own.
fn placement_with_tags(
    world: &mut World,
    e: Entity,
) -> Option<&mut crate::sim::inventory::Placement> {
    let id = target::game_id(world, e)?;
    let current = item_tags(world, e);
    let placements = world.get_resource_mut::<Placements>()?.into_inner();
    let new = || crate::sim::inventory::Placement {
        scale: 1.0,
        flipped: [false; 2],
        rotation: 0.0,
        tags: current,
    };
    Some(placements.0.entry(id).or_insert_with(new))
}

fn add_to(p: &mut crate::sim::inventory::Placement, tag: &str) {
    if !p.tags.iter().any(|x| x.eq_ignore_ascii_case(tag)) {
        p.tags.push(tag.to_owned());
    }
}

/// An item has these tags from now on, separated by commas.
pub(crate) fn set_item_tags(world: &mut World, e: Entity, tags: &str) {
    if let Some(p) = placement_with_tags(world, e) {
        p.tags.clear();
        for tag in tags.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            add_to(p, tag);
        }
    }
}

/// An item gets another tag.
pub(crate) fn add_item_tag(world: &mut World, e: Entity, tag: &str) {
    if let Some(p) = placement_with_tags(world, e) {
        add_to(p, tag);
    }
}

// ---------------------------------------------------------------------
// Property writes (§6.4)
// ---------------------------------------------------------------------

/// modified(cur, x, dt) (§6.4).
pub(crate) fn modified(def: &StatusEffectDef, cur: f32, x: f32, dt: f32) -> f32 {
    if def.set_value {
        x
    } else {
        let d = if def.disable_delta_time { 1.0 } else { dt };
        cur + x * d
    }
}

/// Writes a value and runs what the setter triggers (OnBroken).
fn write_and_follow(world: &mut World, t: Target, name: &str, v: Value) {
    match props::write(world, t, name, v) {
        Ok(WriteOutcome::ConditionCrossed) => {
            if let Some(e) = t.item() {
                super::triggers::on_condition_changed(world, e);
            }
        }
        Ok(WriteOutcome::Done) => {}
        Err(m) => report(world, m),
    }
}

/// One property effect on one target (§6.4).
pub(crate) fn apply_property(
    world: &mut World,
    def: &StatusEffectDef,
    t: Target,
    name: &str,
    v: &PropertyValue,
    dt: f32,
) {
    let Some((ty, cur)) = props::read_typed(world, t, name) else {
        return;
    };
    match v {
        PropertyValue::Int(_) | PropertyValue::Float(_) => {
            let x = v.number().unwrap_or(0.0);
            match ty {
                PropType::Float => {
                    let c = cur.as_f32().unwrap_or(0.0);
                    write_and_follow(world, t, name, Value::Float(modified(def, c, x, dt)));
                    return;
                }
                PropType::Int => {
                    let c = cur.as_f32().unwrap_or(0.0);
                    // Matches original behaviour: truncation toward zero.
                    let n = modified(def, c, x, dt) as i32;
                    write_and_follow(world, t, name, Value::Int(n));
                    return;
                }
                _ => {
                    report(
                        world,
                        format!("property \"{name}\" is not a number; read as 0"),
                    );
                }
            }
        }
        PropertyValue::Bool(b) => {
            if ty == PropType::Bool {
                write_and_follow(world, t, name, Value::Bool(*b));
            } else {
                report(world, format!("property \"{name}\" is not a bool"));
            }
            return;
        }
        PropertyValue::Str(_) => {}
    }
    // Generic write (§6.4 step 4).
    let text = v.text();
    match ty {
        PropType::Enum(_) | PropType::Text | PropType::Vec2 | PropType::Color => {
            match props::parse_as(ty, &text) {
                Some(val) => write_and_follow(world, t, name, val),
                None => report(
                    world,
                    format!("cannot convert \"{text}\" for property \"{name}\""),
                ),
            }
        }
        _ => report(
            world,
            format!("cannot convert \"{text}\" for property \"{name}\""),
        ),
    }
}

// ---------------------------------------------------------------------
// Afflictions (§7)
// ---------------------------------------------------------------------

fn character_stat(world: &World, ch: Entity, stat: &str) -> f32 {
    crate::sim::info::stat_value(world, ch, stat)
}

/// The multiplier of §7.1 for one template on one target character.
fn multiplier(
    world: &World,
    eff: &EffectRef,
    entity: Option<Entity>,
    template: Option<&AfflictionTemplate>,
    target_char: Entity,
    dt: f32,
) -> f32 {
    let def = &eff.def;
    let mut m = if def.set_value || def.disable_delta_time {
        1.0
    } else {
        dt
    };
    let user =
        state_user(world, eff.key).and_then(|u| world.resource::<crate::sim::EntityIndex>().get(u));
    let tags = entity
        .filter(|&e| world.get::<ItemRef>(e).is_some())
        .map(|e| item_tags(world, e))
        .unwrap_or_default();
    let tagged = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    if tagged("medical") {
        m *= 1.0 + character_stat(world, target_char, "medicalitemeffectivenessmultiplier");
        if let Some(u) = user {
            m *= 1.0 + character_stat(world, u, "medicalitemapplyingmultiplier");
        }
    } else if tagged("poison")
        && let Some(u) = user
    {
        m *= 1.0 + character_stat(world, u, "poisonmultiplier");
    }
    let Some(t) = template else {
        return m;
    };
    let reg = world.get_resource::<AfflictionRegistry>();
    let prefab = reg.as_ref().and_then(|r| r.0.get(&t.identifier));
    if prefab.is_some_and(|p| p.affected_by_attack_multipliers) {
        let a = world
            .get_resource::<EffectStates>()
            .and_then(|s| s.0.get(&eff.key))
            .map_or(1.0, |s| s.attack_multiplier);
        m *= a;
    }
    // A failed repair hurts more or less by the difficulty (`repair.md`
    // §7.2); its stun stays.
    if def.action == ActionType::OnFailure
        && prefab.is_some_and(|p| !p.is_type("stun"))
        && let StateKey::Item(item, i) = eff.key
        && let (Some(r), Some(fx)) = (
            world.get::<crate::sim::repair::ItemRepair>(item),
            world.get::<ItemFx>(item),
        )
        && fx
            .effects
            .components
            .iter()
            .enumerate()
            .any(|(k, c)| r.unit(k).is_some() && c.effects.contains(&i))
    {
        m *= crate::sim::difficulty::rules(world).repair_fail;
    }
    if def.multiply_afflictions_by_max_vitality {
        let id = world.get::<Character>(target_char).map(|c| c.id);
        let max = id
            .and_then(|id| {
                world
                    .get_resource::<Healths>()?
                    .0
                    .get(&id)
                    .map(|h| h.max_vitality)
            })
            .unwrap_or(100.0);
        m *= max / 100.0;
    }
    if let Some(u) = user
        && let Some(p) = prefab
    {
        if p.is_buff {
            m *= 1.0 + character_stat(world, u, "buffitemapplyingmultiplier");
        } else if p.identifier.eq_ignore_ascii_case("organdamage") && poisoned(world, target_char) {
            m *= 1.0 + character_stat(world, u, "poisonmultiplier");
        }
    }
    if t.divide_by_limb_count
        && let Some(rd) = world.get::<crate::sim::characters::Ragdoll>(target_char)
    {
        let n = rd
            .limbs
            .iter()
            .filter(|l| {
                !l.severed
                    && (def.target_limbs.is_empty() || def.target_limbs.contains(&l.limb_type))
            })
            .count();
        if n > 0 {
            m /= n as f32;
        }
    }
    m
}

/// Some active affliction effect is tagged `poisoned`.
fn poisoned(world: &World, ch: Entity) -> bool {
    let health = world
        .get::<Character>(ch)
        .and_then(|c| world.get_resource::<Healths>()?.0.get(&c.id));
    let reg = world.get_resource::<AfflictionRegistry>();
    health.zip(reg).is_some_and(|(h, r)| {
        h.afflictions()
            .filter_map(|(a, _)| a.active(r.0.prefabs.get(a.prefab)?))
            .any(|e| e.tag.eq_ignore_ascii_case("poisoned"))
    })
}

fn templates_for(
    world: &World,
    eff: &EffectRef,
    entity: Option<Entity>,
    target_char: Entity,
    dt: f32,
    source: Option<EntityId>,
) -> Vec<(AttackAffliction, bool)> {
    let Some(reg) = world.get_resource::<AfflictionRegistry>() else {
        return Vec::new();
    };
    eff.def
        .afflictions
        .iter()
        .filter_map(|t| {
            let prefab = reg.0.index(&t.identifier)?;
            let m = multiplier(world, eff, entity, Some(t), target_char, dt);
            let strength = if abyssal_content::status_effects::nearly_equal(m, 1.0) {
                t.strength
            } else {
                t.strength * m
            };
            Some((
                AttackAffliction {
                    prefab,
                    strength,
                    probability: t.probability,
                    multiply_by_max_vitality: t.multiply_by_max_vitality,
                    source,
                },
                reg.0.prefabs[prefab].limb_specific,
            ))
        })
        .collect()
}

/// Immediate afflictions on one target (§7.2).
fn afflictions_immediate(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    t: Target,
    dt: f32,
    _pos: [f32; 2],
) {
    let Some(ch) = t.character() else {
        return;
    };
    if target::removed(world, Target::Character(ch)) {
        return;
    }
    let user = state_user(world, eff.key);
    let templates = templates_for(world, eff, entity, ch, dt, user);
    if templates.is_empty() {
        return;
    }
    crate::sim::feats::harmed(world, ch, entity);
    let def = eff.def.clone();
    let allow_stacking = !def.set_value;
    let only_limb = match t {
        Target::Limb(_, k) => Some(k as usize),
        _ => None,
    };
    let rd_limbs: Vec<(abyssal_content::characters::LimbType, bool)> = world
        .get::<crate::sim::characters::Ragdoll>(ch)
        .map(|rd| rd.limbs.iter().map(|l| (l.limb_type, l.severed)).collect())
        .unwrap_or_default();
    let onsevered = def.action == ActionType::OnSevered;
    let attacker = user.and_then(|u| world.resource::<crate::sim::EntityIndex>().get(u));
    let mut hurt = 0.0;
    let mut landed = Vec::new();
    // The user's talents can change what each limb gets.
    if crate::sim::talents::change_damage_of(world, user) {
        for (template, limb_specific) in &templates {
            for (k, &(lt, severed)) in rd_limbs.iter().enumerate() {
                let valid = only_limb.is_none_or(|only| only == k)
                    && (!severed || (only_limb.is_some() && onsevered))
                    && (def.target_limbs.is_empty() || def.target_limbs.contains(&lt));
                if !valid {
                    continue;
                }
                let blow = Blow {
                    limb: k,
                    templates: std::slice::from_ref(template),
                    multiplier: 1.0,
                    attacker: user,
                    recalc: allow_stacking,
                    hit: LimbHit::default(),
                };
                deal_with(world, ch, &blow, 0.0, |_, r, _| {
                    hurt += r.damage;
                    landed.extend_from_slice(&r.afflictions);
                });
                if !limb_specific {
                    break;
                }
            }
        }
        report_hurt(world, ch, attacker, hurt, &landed);
        return;
    }
    // Damage that is left after resistances, per hit, for limbs that can
    // come off (`prosthetics.md` §2.2 effect route).
    let mut cuts: Vec<(usize, f32)> = Vec::new();
    let cuts_limbs = def.sever_limbs_probability > 0.0;
    with_healths(world, &[ch], |hc, _, _, _, _| {
        for (template, limb_specific) in &templates {
            for (k, &(lt, severed)) in rd_limbs.iter().enumerate() {
                if let Some(only) = only_limb
                    && only != k
                {
                    continue;
                }
                let valid = (!severed || (only_limb.is_some() && onsevered))
                    && (def.target_limbs.is_empty() || def.target_limbs.contains(&lt));
                if !valid {
                    continue;
                }
                let result = hc.health.damage_limb(
                    hc.reg,
                    hc.rng,
                    hc.body,
                    hc.out,
                    k,
                    std::slice::from_ref(template),
                    0.0,
                    1.0,
                    user,
                    allow_stacking,
                );
                hurt += result.damage;
                landed.extend_from_slice(&result.afflictions);
                if cuts_limbs && result.damage > 0.0 {
                    let left = hc
                        .health
                        .damage_after_resistances(hc.reg, &result, Some(lt));
                    cuts.push((k, left));
                }
                if !limb_specific {
                    break;
                }
            }
        }
    });
    report_hurt(world, ch, attacker, hurt, &landed);
    // Damage of a tick counts as damage of a second.
    let per = if def.disable_delta_time || dt <= 0.0 {
        1.0
    } else {
        1.0 / dt
    };
    for (limb, damage) in cuts.into_iter().filter(|(_, d)| *d > 0.0) {
        let attempt = crate::sim::characters::sever::Attempt {
            limb,
            probability: def.sever_limbs_probability,
            damage: damage * per,
            allow_beheading: def.allow_beheading,
            by_damage: true,
            attacker,
        };
        crate::sim::characters::sever::attempt(world, ch, &attempt);
    }
}

/// Tells the AI that an effect hurt a character: tools do their damage this
/// way (`ai-human.md` §6.4). What somebody does to themself is no attack.
/// `landed` are the afflictions that have come of it.
fn report_hurt(
    world: &mut World,
    victim: Entity,
    attacker: Option<Entity>,
    damage: f32,
    landed: &[(usize, f32)],
) {
    crate::sim::net::deeds::hurt(world, victim, attacker, damage, 0.0, landed);
    if damage > 0.0 && attacker != Some(victim) {
        crate::sim::ai::enemy::report_attack(world, victim, attacker, damage);
    }
}

/// Afflictions of a duration entry for one tick (§7.3).
pub(crate) fn afflictions_duration(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    t: Target,
    dt: f32,
    entry_user: Option<EntityId>,
) {
    let Some(ch) = t.character() else {
        return;
    };
    if target::removed(world, Target::Character(ch)) {
        return;
    }
    let templates = templates_for(world, eff, entity, ch, dt, entry_user);
    if templates.is_empty() {
        return;
    }
    let point = target::target_position(world, t);
    let limb = match t {
        Target::Limb(_, k) => Some(k as usize),
        _ => None,
    };
    let mut found = None;
    let mut hurt = 0.0;
    let mut landed = Vec::new();
    let list: Vec<AttackAffliction> = templates.iter().map(|(t, _)| t.clone()).collect();
    let talents = crate::sim::talents::change_damage_of(world, entry_user);
    with_healths(world, &[ch], |hc, _, _, _, _| {
        let k = match (limb, point) {
            (Some(k), _) => Some(k),
            (None, Some(p)) => {
                crate::sim::characters::health::CharacterHealth::closest_limb(hc.body, p)
            }
            (None, None) => hc.body.main_limb,
        };
        found = k;
        let Some(k) = k.filter(|_| !talents) else {
            return;
        };
        let r = hc.health.damage_limb(
            hc.reg, hc.rng, hc.body, hc.out, k, &list, 0.0, 1.0, entry_user, true,
        );
        hurt = r.damage;
        landed = r.afflictions;
    });
    if let Some(limb) = found.filter(|_| talents) {
        let blow = Blow {
            limb,
            templates: &list,
            multiplier: 1.0,
            attacker: entry_user,
            recalc: true,
            hit: LimbHit::default(),
        };
        deal_with(world, ch, &blow, 0.0, |_, r, _| {
            hurt = r.damage;
            landed.clone_from(&r.afflictions);
        });
    }
    let attacker = entry_user.and_then(|u| world.resource::<crate::sim::EntityIndex>().get(u));
    report_hurt(world, ch, attacker, hurt, &landed);
}

/// Reductions on one target (§7.4).
pub(crate) fn reductions(
    world: &mut World,
    eff: &EffectRef,
    entity: Option<Entity>,
    t: Target,
    dt: f32,
    duration_path: bool,
) {
    let Some(ch) = t.character() else {
        return;
    };
    if target::removed(world, Target::Character(ch)) {
        return;
    }
    if let Target::Limb(e, k) = t
        && !duration_path
        && world
            .get::<crate::sim::characters::Ragdoll>(e)
            .and_then(|rd| rd.limbs.get(k as usize))
            .is_none()
    {
        return;
    }
    let m = multiplier(world, eff, entity, None, ch, dt);
    let list: Vec<(String, f32)> = eff
        .def
        .reduce_afflictions
        .iter()
        .map(|r| (r.key.clone(), r.amount * m))
        .collect();
    let limb = match t {
        Target::Limb(_, k) => Some(k as usize),
        _ => None,
    };
    let healer =
        state_user(world, eff.key).and_then(|u| world.resource::<crate::sim::EntityIndex>().get(u));
    let list: Vec<(String, f32)> = list
        .into_iter()
        .map(|(key, amount)| {
            let place = match limb {
                Some(k) => LimbOf::Limb(k),
                None => LimbOf::All,
            };
            let amount = with_talents(world, healer, ch, &key, amount, place);
            (key, amount)
        })
        .collect();
    let mut healed = 0.0;
    with_healths(world, &[ch], |hc, _, _, _, _| {
        let before = hc.health.vitality;
        let health_index = limb
            .and_then(|k| hc.body.limbs.get(k))
            .and_then(|l| l.health_index);
        for (key, amount) in &list {
            match limb {
                Some(_) => {
                    if let Some(hi) = health_index {
                        hc.health
                            .reduce(hc.reg, *amount, Some(key), Some(hi), hc.out);
                    }
                }
                None => hc.health.reduce(hc.reg, *amount, Some(key), None, hc.out),
            }
        }
        healed = if hc.health.dead {
            0.0
        } else {
            hc.health.vitality - before
        };
    });
    // The AI's "healed by" notice is a hook; the medical skill
    // (`character-health.md` §15.4).
    if let Some(u) = healer.filter(|_| eff.def.can_give_medical_skill) {
        crate::sim::info::skills::healing_gain(world, u, ch, healed);
    }
    if duration_path || eff.def.can_give_medical_skill {
        crate::sim::net::deeds::hurt(world, ch, healer, -healed, 0.0, &[]);
    }
}

/// Where afflictions are reduced.
#[derive(Clone, Copy)]
enum LimbOf {
    All,
    Limb(usize),
}

/// What the healer's talents make of a reduction (`character-health.md`
/// §7.5): they see the share of each matching affliction.
fn with_talents(
    world: &mut World,
    healer: Option<Entity>,
    target: Entity,
    key: &str,
    amount: f32,
    place: LimbOf,
) -> f32 {
    use crate::sim::talents::{self, AbilityObject};
    use abyssal_content::talents::program::Trigger;
    let Some(healer) = healer.filter(|_| talents::wanted(world, Trigger::OnReduceAffliction))
    else {
        return amount;
    };
    let mut n = 0;
    with_healths(world, &[target], |hc, _, _, _, _| {
        let health_index = match place {
            LimbOf::All => None,
            LimbOf::Limb(k) => hc.body.limbs.get(k).and_then(|l| l.health_index),
        };
        n = hc
            .health
            .afflictions()
            .filter(|(a, l)| {
                let there = matches!(place, LimbOf::All) || (l.is_some() && *l == health_index);
                there && hc.reg.prefabs[a.prefab].matches(key)
            })
            .count();
    });
    if n == 0 || amount <= 0.0 {
        return amount;
    }
    let mut object = AbilityObject {
        character: Some(target),
        ..AbilityObject::value(amount / n as f32)
    };
    talents::raise(world, healer, Trigger::OnReduceAffliction, &mut object);
    object.value.unwrap_or_default() * n as f32
}

/// Reduces an affliction or a type of them on all limbs, by a character
/// whose talents may change the amount.
pub(crate) fn reduce_all_limbs(
    world: &mut World,
    target: Entity,
    key: &str,
    amount: f32,
    healer: Option<Entity>,
) {
    let amount = with_talents(world, healer, target, key, amount, LimbOf::All);
    with_healths(world, &[target], |hc, _, _, _, _| {
        hc.health.reduce(hc.reg, amount, Some(key), None, hc.out);
    });
}

/// `<TriggerAnimation>`s on a character (§11.6): requests the temporary
/// animations (`animation.md` §3.9). The species' files were loaded with the
/// content; a missing one was reported then.
pub(crate) fn trigger_animations(world: &mut World, def: &StatusEffectDef, t: Target) {
    let Some(mut rd) = t
        .character()
        .and_then(|e| world.get_mut::<crate::sim::characters::Ragdoll>(e))
    else {
        return;
    };
    for a in &def.trigger_animations {
        if let Some(kind) = abyssal_content::characters::AnimationType::parse_name(&a.kind) {
            rd.anim.request_animation(kind, &a.file, a.priority);
        }
    }
}
