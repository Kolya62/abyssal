// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where effects are triggered: the item update (Always, OnContained /
//! OnNotContained, per-component OnActive, OnWearing, InWater /
//! NotInWater, OnBroken), containers (OnActive, OnContaining, OnWearing,
//! OnInserted, OnRemoved), picking, fires (OnFire), characters (Always,
//! InWater / NotInWater, OnActive, OnDeath, OnSpawn with the affliction
//! cascade) and afflictions (active and periodic effects), and the speed
//! multiplier stack.
//! Rules: `docs/specs/status-effects.md` §3.2, §4.3–§4.6, §6.5;
//! `docs/specs/game-loop.md` §3.3, §3.6; `docs/specs/afflictions.md` §5.4.

use abyssal_content::status_effects::{ActionMask, ActionType, TargetFlags as F};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::apply::{
    ApplyArgs, apply_component_effects, apply_effect_list, apply_effect_single, apply_item_effects,
    with_state,
};
use super::target::{self, Target};
use super::{EffectLibrary, EffectRef, ItemFx, SpeedStack, StateKey};
use crate::sim::characters::health::{
    AfflictionEffectRequest, HealthEvent, HealthEvents, Healths, HuskStage,
};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::components::{ItemCondition, ItemRef};
use crate::sim::doors::DoorState;
use crate::sim::fire::{FireReach, Fires};
use crate::sim::inventory::{EffectKind, Inventories, InventoryEvent, InventoryHooks};
use crate::sim::items::{ItemParts, Part};
use crate::sim::machines::{PumpState, VentState};
use crate::sim::power::PowerNet;
use crate::sim::signals::logic::LogicParts;
use crate::sim::water::HullState;
use crate::sim::{EntityIndex, EntityOrder};

/// One tick in seconds as a 32-bit float.
const STEP: f32 = crate::sim::clock::STEP as f32;

fn fx(
    world: &World,
    e: Entity,
) -> Option<std::sync::Arc<abyssal_content::status_effects::ItemEffects>> {
    world.get::<ItemFx>(e).map(|f| f.effects.clone())
}

/// The action types of an item's effects.
fn mask_of(world: &World, e: Entity) -> Option<ActionMask> {
    world.get::<ItemFx>(e).map(|f| f.effects.mask)
}

/// The character owning the inventory an item is directly in.
fn parent_character(world: &World, item: Entity) -> Option<Entity> {
    let id = target::game_id(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.get(store.parent(id)?)?;
    world.resource::<EntityIndex>().get(inv.owner_character()?)
}

/// The character at the root of the item's inventory chain.
fn root_character(world: &World, item: Entity) -> Option<Entity> {
    let id = target::game_id(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.get(store.owning_character_inventory(id)?)?;
    world.resource::<EntityIndex>().get(inv.owner_character()?)
}

/// OnBroken on the crossing from > 0 to 0 (`game-loop.md` §3.4): run by
/// the condition setter of effects and checked around each item update for
/// other writers.
pub(crate) fn on_condition_changed(world: &mut World, e: Entity) {
    let Some(intact) = world.get::<ItemFx>(e).map(|f| f.intact) else {
        return;
    };
    let now = world.get::<ItemCondition>(e).is_none_or(|c| c.value > 0.0);
    if intact == now {
        return;
    }
    if let Some(mut f) = world.get_mut::<ItemFx>(e) {
        f.intact = now;
    }
    if intact && !now {
        apply_item_effects(world, e, ActionType::OnBroken, &ApplyArgs::new(1.0));
    }
}

/// Item update step 4 (`game-loop.md` §3.3): Always, then OnContained or
/// OnNotContained.
pub(crate) fn item_pre_components(world: &mut World, e: Entity) {
    let Some(mask) = mask_of(world, e) else {
        return;
    };
    on_condition_changed(world, e);
    if mask.contains(ActionType::Always) {
        let args = ApplyArgs {
            character: parent_character(world, e),
            ..ApplyArgs::new(STEP)
        };
        apply_item_effects(world, e, ActionType::Always, &args);
    }
    if !mask.contains(ActionType::OnContained) && !mask.contains(ActionType::OnNotContained) {
        return;
    }
    let contained = target::game_id(world, e)
        .and_then(|id| world.get_resource::<Inventories>()?.parent(id))
        .is_some();
    let kind = if contained {
        ActionType::OnContained
    } else {
        ActionType::OnNotContained
    };
    if mask.contains(kind) {
        let args = ApplyArgs {
            character: if contained {
                parent_character(world, e)
            } else {
                None
            },
            ..ApplyArgs::new(STEP)
        };
        apply_item_effects(world, e, kind, &args);
    }
}

/// Whether the item's component `k` updated as active this tick (OnActive
/// rules of `status-effects.md` §3.2).
fn component_active(world: &World, e: Entity, k: usize) -> bool {
    let slots = world.get::<ItemParts>(e).map_or(&[][..], |p| &p.slots);
    let parts = || slots.iter().filter(|s| s.component == k).map(|s| s.part);
    for part in parts() {
        match part {
            Part::Device(d) => {
                return world
                    .get_resource::<PowerNet>()
                    .and_then(|n| n.devices().get(d))
                    .is_some_and(|dev| dev.on_active);
            }
            Part::Pump => return world.get::<PumpState>(e).is_some_and(|p| p.on_active),
            Part::Vent => return world.get::<VentState>(e).is_some_and(|v| v.on_active),
            Part::Door => return world.get::<DoorState>(e).is_some(),
            _ => {}
        }
    }
    for part in parts() {
        if let Part::Logic(i) = part {
            return world
                .get::<LogicParts>(e)
                .and_then(|p| p.0.get(i))
                .is_some_and(|s| s.active);
        }
        if let Part::Container(_) = part {
            return true;
        }
    }
    matches!(
        super::props::read(world, Target::Component(e, k as u16), "isactive"),
        Some(super::Value::Bool(true))
    )
}

/// After component `k`'s update in the item loop: its OnActive effects
/// when it updated as active, and the OnWearing effects of a worn
/// wearable (every component except other wearables).
pub(crate) fn run_component_on_active(world: &mut World, e: Entity, k: usize) {
    // Runs for every component of every item in every tick: most have
    // nothing to do here.
    let Some((wearable, controller, active)) = world
        .get::<ItemFx>(e)
        .and_then(|f| f.effects.components.get(k))
        .map(|c| {
            (
                c.wearable,
                c.controller,
                c.mask.contains(ActionType::OnActive),
            )
        })
    else {
        return;
    };
    if wearable && let Some(fx) = fx(world, e) {
        wearing(world, e, k, &fx);
    }
    if !active {
        return;
    }
    // A controller's effects need its user and run with its own update
    // (`interaction.md` §9.4 step 9).
    if controller {
        return;
    }
    // The holdable (`holdable.md` §4.1): while active and its body is
    // enabled (held, or worn in one of its own head/clothes slots), also
    // when broken (its broken update is the normal update).
    if let Some(active) = crate::sim::weapons::hold::component_active(world, e, k) {
        let placed = world
            .get::<crate::sim::weapons::Weapon>(e)
            .is_some_and(|w| w.hold.pose.is_some());
        if active && placed {
            let args = ApplyArgs {
                character: root_character(world, e),
                ..ApplyArgs::new(STEP)
            };
            apply_component_effects(world, e, k, ActionType::OnActive, &args);
        }
        return;
    }
    if world
        .get::<ItemCondition>(e)
        .is_some_and(|c| c.value <= 0.0)
    {
        // A broken component runs its broken update instead.
        return;
    }
    // A projectile's own rule: its user, and what it last hit as the use
    // target (`projectiles.md` §7).
    if let Some(args) = crate::sim::weapons::projectile::active_args(world, e, k) {
        if let Some(args) = args {
            apply_component_effects(world, e, k, ActionType::OnActive, &args);
        }
        return;
    }
    if !component_active(world, e, k) {
        return;
    }
    let args = ApplyArgs {
        character: root_character(world, e),
        ..ApplyArgs::new(STEP)
    };
    apply_component_effects(world, e, k, ActionType::OnActive, &args);
}

fn wearing(
    world: &mut World,
    e: Entity,
    k: usize,
    fx: &abyssal_content::status_effects::ItemEffects,
) {
    let Some(ch) = parent_character(world, e) else {
        return;
    };
    // Only while this wearable is worn (`inventory.md` §6.9): a diving
    // suit held in both hands is equipped through its holdable, and its
    // wearable is not active.
    let worn = target::game_id(world, e)
        .zip(world.get_resource::<Inventories>())
        .zip(crate::sim::inventory::EcsFacts::new(world))
        .is_some_and(|((i, s), f)| s.is_worn(&f, i, Some(k)));
    if !worn {
        return;
    }
    let user = target::game_id(world, ch);
    for (j, c) in fx.components.iter().enumerate() {
        if j != k && c.wearable {
            continue;
        }
        if !c.mask.contains(ActionType::OnWearing) {
            continue;
        }
        let args = ApplyArgs {
            character: Some(ch),
            user,
            ..ApplyArgs::new(STEP)
        };
        apply_component_effects(world, e, j, ActionType::OnWearing, &args);
    }
}

/// Whether one of the item's containers (up the chain) is waterproof.
fn in_waterproof_container(world: &World, e: Entity) -> bool {
    let Some(lib) = world.get_resource::<EffectLibrary>() else {
        return false;
    };
    let mut current = e;
    for _ in 0..64 {
        let Some(c) = target::container_item(world, current) else {
            return false;
        };
        if world
            .get::<ItemRef>(c)
            .is_some_and(|r| lib.waterproof.get(r.prefab).copied().unwrap_or(false))
        {
            return true;
        }
        current = c;
    }
    false
}

/// Whether an item is in water (`status-effects.md` §3.2 "Item in water"):
/// not in a waterproof container chain, and outside every hull or, with
/// water in its hull, below the hull's simulated (eased) surface.
pub(crate) fn item_in_water(world: &World, e: Entity) -> bool {
    if in_waterproof_container(world, e) {
        return false;
    }
    let Some(h) = target::item_hull(world, e) else {
        return true;
    };
    let (Some(hull), Some(p)) = (
        world.get::<HullState>(h),
        target::item_local_position(world, e),
    ) else {
        return false;
    };
    hull.water > 0.0 && p[1] < hull.surface
}

/// Item update step 8: InWater / NotInWater while condition > 0, and the
/// OnBroken check for condition writers outside effects.
pub(crate) fn item_post_components(world: &mut World, e: Entity) {
    let Some(mask) = mask_of(world, e) else {
        return;
    };
    on_condition_changed(world, e);
    let water = mask.contains(ActionType::InWater) || mask.contains(ActionType::NotInWater);
    if !water
        || world
            .get::<ItemCondition>(e)
            .is_some_and(|c| c.value <= 0.0)
    {
        return;
    }
    // In a waterproof container without NotInWater effects the check
    // stops (no InWater/NotInWater at all).
    if !mask.contains(ActionType::NotInWater) && in_waterproof_container(world, e) {
        return;
    }
    let kind = if item_in_water(world, e) {
        ActionType::InWater
    } else {
        ActionType::NotInWater
    };
    let args = ApplyArgs {
        character: root_character(world, e),
        ..ApplyArgs::new(STEP)
    };
    apply_item_effects(world, e, kind, &args);
}

/// Items reached by this tick's fires run OnFire with the fire's dt
/// (`fire.md` §9.2).
pub(crate) fn fire_effects(world: &mut World) {
    let Some(areas) = world.get_resource::<Fires>().map(|f| {
        f.damage
            .iter()
            .filter(|a| a.reach == FireReach::Items)
            .copied()
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    if areas.is_empty() {
        return;
    }
    let items: Vec<Entity> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| {
            world
                .get::<ItemFx>(e)
                .is_some_and(|f| f.effects.mask.contains(ActionType::OnFire))
        })
        .collect();
    for area in areas {
        for &e in &items {
            if world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0) {
                continue;
            }
            if target::item_hull(world, e) != Some(area.hull) || fireproof(world, e) {
                continue;
            }
            let Some(p) = target::item_local_position(world, e) else {
                continue;
            };
            if p[0] < area.min[0] || p[0] > area.max[0] || p[1] < area.min[1] || p[1] > area.max[1]
            {
                continue;
            }
            apply_item_effects(world, e, ActionType::OnFire, &ApplyArgs::new(area.dt));
        }
    }
}

/// The item or a container up its chain is fire-proof.
fn fireproof(world: &World, e: Entity) -> bool {
    let mut cur = Some(e);
    let mut depth = 0;
    while let Some(i) = cur {
        let proof = world
            .get::<ItemRef>(i)
            .and_then(|r| {
                world
                    .get_resource::<EffectLibrary>()?
                    .fireproof
                    .get(r.prefab)
                    .copied()
            })
            .unwrap_or(false);
        if proof {
            return true;
        }
        depth += 1;
        if depth > 16 {
            break;
        }
        cur = target::container_item(world, i);
    }
    false
}

// ---------------------------------------------------------------------
// Inventory events
// ---------------------------------------------------------------------

/// How far the inventory hooks of the current tick were processed.
#[derive(Resource, Debug, Default)]
pub(crate) struct HookCursor {
    tick: u64,
    index: usize,
}

/// Runs the effects of inventory events not processed yet: containable
/// rules (§4.3) and OnPicked.
pub(crate) fn process_inventory_hooks(world: &mut World) {
    if world.get_resource::<EffectLibrary>().is_none() {
        return;
    }
    let Some((tick, events)) = world
        .get_resource::<InventoryHooks>()
        .map(|h| (h.tick, h.events.len()))
    else {
        return;
    };
    let start = {
        let mut cursor = world.get_resource_or_insert_with(HookCursor::default);
        if cursor.tick != tick || cursor.index > events {
            cursor.tick = tick;
            cursor.index = 0;
        }
        let start = cursor.index;
        cursor.index = events;
        start
    };
    let pending: Vec<InventoryEvent> =
        world.resource::<InventoryHooks>().events[start..events].to_vec();
    for ev in pending {
        match ev {
            InventoryEvent::ContainedEffect {
                container,
                component,
                contained,
                kind,
                effect,
                dt,
            } => containable_effect(world, container, component, contained, kind, effect, dt),
            InventoryEvent::Picked { item, character } => {
                let index = world.resource::<EntityIndex>();
                let (Some(i), ch) = (index.get(item), index.get(character)) else {
                    continue;
                };
                let args = ApplyArgs {
                    character: ch,
                    user: Some(character),
                    ..ApplyArgs::new(1.0)
                };
                apply_item_effects(world, i, ActionType::OnPicked, &args);
            }
            InventoryEvent::AutoInject { item, character } => inject(world, item, character),
            InventoryEvent::SetContainedActive { item, active } => {
                if let Some(i) = world.resource::<EntityIndex>().get(item) {
                    for k in 0..super::component_count(world, i) as u16 {
                        let _ = super::props::write(
                            world,
                            Target::Component(i, k),
                            "isactive",
                            super::Value::Bool(active),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// A worn container injects one of its items into its wearer
/// (`item-containers.md` §7.2).
fn inject(world: &mut World, item: crate::EntityId, character: crate::EntityId) {
    let index = world.resource::<EntityIndex>();
    let (Some(i), Some(c)) = (index.get(item), index.get(character)) else {
        return;
    };
    let args = ApplyArgs {
        character: Some(c),
        use_target: Some(Target::Character(c)),
        ..ApplyArgs::new(1.0)
    };
    for action in [ActionType::OnSuccess, ActionType::OnUse] {
        apply_item_effects(world, i, action, &args);
    }
}

/// The system form: inventory events from outside the item loop (API calls
/// between ticks, character actions).
pub(crate) fn container_events(world: &mut World) {
    process_inventory_hooks(world);
}

fn containable_effect(
    world: &mut World,
    container: crate::EntityId,
    component: usize,
    contained: crate::EntityId,
    kind: EffectKind,
    effect: (Option<usize>, usize, usize),
    dt: f32,
) {
    let (ce, item) = {
        let index = world.resource::<EntityIndex>();
        (index.get(container), index.get(contained))
    };
    let (Some(ce), Some(item)) = (ce, item) else {
        return;
    };
    let def = {
        let Some(store) = world.get_resource::<Inventories>() else {
            return;
        };
        let Some(c) = store
            .owned_by(container)
            .iter()
            .filter_map(|&inv| store.get(inv)?.container())
            .find(|c| c.def.component == component)
        else {
            return;
        };
        let Some(d) = c
            .list(effect.0)
            .get(effect.1)
            .and_then(|e| e.effect_defs.get(effect.2))
        else {
            return;
        };
        d.clone()
    };
    let action = match kind {
        EffectKind::OnActive => ActionType::OnActive,
        EffectKind::OnContaining => ActionType::OnContaining,
        EffectKind::OnWearing => ActionType::OnWearing,
        EffectKind::OnInserted => ActionType::OnInserted,
        EffectKind::OnRemoved => ActionType::OnRemoved,
    };
    if def.action != action {
        return;
    }
    let list = effect.0.map_or(0, |k| k + 1) as u16;
    let eff = EffectRef {
        def: def.clone(),
        key: StateKey::Containable(ce, component as u16, list, effect.1 as u16, effect.2 as u16),
    };
    let mut targets = Vec::new();
    if def.targets.any(F::THIS) {
        target::property_objects(world, ce, &mut targets);
    }
    if def.targets.any(F::CONTAINED) {
        target::property_objects(world, item, &mut targets);
    }
    if def.targets.any(F::HULL)
        && let Some(h) = target::item_hull(world, ce)
    {
        targets.push(Target::Hull(h));
    }
    if def.targets.any(F::CHARACTER)
        && let Some(ch) = parent_character(world, ce)
    {
        targets.push(Target::Character(ch));
    }
    if def.targets.nearby() {
        let center = target::item_world_position(world, ce);
        target::nearby(world, &def, center, &mut targets);
    }
    apply_effect_list(world, &eff, action, dt, Some(ce), targets, None);
}

// ---------------------------------------------------------------------
// Characters and afflictions
// ---------------------------------------------------------------------

/// A character applies its effects of `action` (§4.4) and the cascade to
/// its afflictions (every type except OnActive, delta time 1).
pub(crate) fn character_action(world: &mut World, e: Entity, action: ActionType, dt: f32) {
    use crate::sim::scripting::{Arg, STATUS_EFFECTS, around};
    let this = |_: &World| {
        let args = vec![
            ("actionType", Arg::Number(f64::from(action as u8))),
            ("deltaTime", Arg::Number(f64::from(dt))),
            ("targetLimb", Arg::Nil),
            ("useTarget", Arg::Nil),
        ];
        (Arg::Thing(Target::Character(e)), args)
    };
    around(world, STATUS_EFFECTS, this, |world, _| {
        own_action(world, e, action, dt);
    });
}

fn own_action(world: &mut World, e: Entity, action: ActionType, dt: f32) {
    let Some(species) = world.get::<Character>(e).map(|c| c.species.to_lowercase()) else {
        return;
    };
    let own = world
        .get_resource::<EffectLibrary>()
        .and_then(|l| l.characters.get(&species).cloned());
    if let Some(own) = own
        && own.effects.iter().any(|d| d.action == action)
    {
        for (i, def) in own.effects.iter().enumerate() {
            if def.action != action {
                continue;
            }
            let eff = EffectRef {
                def: def.clone(),
                key: StateKey::Character(e, i as u32),
            };
            character_effect(world, e, &eff, action, dt, None, None);
        }
        // The limbs join in when the character itself has something to do.
        if !matches!(action, ActionType::OnDamaged | ActionType::OnSevered) {
            super::limbs::all_limbs(world, e, action, dt);
        }
    }
    if action != ActionType::OnActive {
        affliction_cascade(world, e, action);
    }
}

/// One character effect (§4.4).
fn character_effect(
    world: &mut World,
    e: Entity,
    eff: &EffectRef,
    action: ActionType,
    dt: f32,
    limb: Option<u16>,
    use_target: Option<Target>,
) {
    let def = eff.def.clone();
    if action == ActionType::OnDamaged && !super::limbs::damage_passes(world, e, &def) {
        return;
    }
    let me = Target::Character(e);
    if def.targets.nearby() {
        let mut targets = Vec::new();
        if let Some(center) = target::character_world_position(world, e) {
            target::nearby(world, &def, center, &mut targets);
        }
        if !targets.is_empty() && def.targets.any(F::THIS.with(F::CHARACTER)) {
            targets.push(me);
        }
        apply_effect_list(world, eff, action, dt, Some(e), targets, None);
    } else if let Some(k) = limb.filter(|_| def.targets.any(F::LIMB)) {
        apply_effect_single(world, eff, action, dt, Some(e), Target::Limb(e, k), None);
    } else if !def.target_limbs.is_empty() {
        let limbs: Vec<(usize, abyssal_content::characters::LimbType, bool, bool)> = world
            .get::<Ragdoll>(e)
            .map(|rd| {
                rd.limbs
                    .iter()
                    .enumerate()
                    .map(|(k, l)| (k, l.limb_type, l.severed, l.hidden))
                    .collect()
            })
            .unwrap_or_default();
        for lt in &def.target_limbs {
            let of_type: Vec<_> = limbs.iter().filter(|l| l.1 == *lt).collect();
            let picked: Vec<usize> = if def.targets.any(F::ALL_LIMBS) {
                of_type.iter().filter(|l| !l.2).map(|l| l.0).collect()
            } else if def.targets.any(F::LIMB) {
                of_type.first().map(|l| l.0).into_iter().collect()
            } else if def.targets.any(F::LAST_LIMB) {
                of_type
                    .iter()
                    .rev()
                    .find(|l| !l.2 && !l.3)
                    .map(|l| l.0)
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            };
            for k in picked {
                apply_effect_single(
                    world,
                    eff,
                    action,
                    dt,
                    Some(e),
                    Target::Limb(e, k as u16),
                    None,
                );
            }
        }
    } else if def.targets.any(F::ALL_LIMBS) {
        let n: Vec<usize> = world
            .get::<Ragdoll>(e)
            .map(|rd| {
                rd.limbs
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| !l.severed)
                    .map(|(k, _)| k)
                    .collect()
            })
            .unwrap_or_default();
        for k in n {
            apply_effect_single(
                world,
                eff,
                action,
                dt,
                Some(e),
                Target::Limb(e, k as u16),
                None,
            );
        }
    }
    if def.targets.any(F::THIS.with(F::CHARACTER)) && !def.targets.nearby() {
        apply_effect_single(world, eff, action, dt, Some(e), me, None);
    }
    if def.targets.any(F::HULL)
        && let Some(h) = target::entity_hull(world, e)
    {
        apply_effect_single(world, eff, action, dt, Some(e), Target::Hull(h), None);
    }
    if def.targets.any(F::USE_TARGET)
        && let Some(u) = use_target
    {
        apply_effect_single(world, eff, action, dt, Some(e), u, None);
    }
    if def.targets.any(F::CONTAINED) {
        for item in target::character_items(world, e) {
            let mut targets = Vec::new();
            target::property_objects(world, item, &mut targets);
            apply_effect_list(world, eff, action, dt, Some(e), targets, None);
        }
    }
}

/// One affliction effect (§4.6, `afflictions.md` §5.4).
fn affliction_effect(
    world: &mut World,
    e: Entity,
    eff: &EffectRef,
    action: ActionType,
    dt: f32,
    limb: Option<usize>,
    source: Option<crate::EntityId>,
) {
    let def = eff.def.clone();
    if action == ActionType::OnDamaged && !super::limbs::damage_passes(world, e, &def) {
        return;
    }
    with_state(world, eff.key, |s| s.user = source);
    if def.targets.any(F::CHARACTER) {
        apply_effect_single(world, eff, action, dt, Some(e), Target::Character(e), None);
    }
    if def.targets.any(F::LIMB)
        && let Some(k) = limb
    {
        apply_effect_single(
            world,
            eff,
            action,
            dt,
            Some(e),
            Target::Limb(e, k as u16),
            None,
        );
    }
    if def.targets.any(F::ALL_LIMBS) {
        let n = world.get::<Ragdoll>(e).map_or(0, |rd| rd.limbs.len());
        let targets = (0..n).map(|k| Target::Limb(e, k as u16)).collect();
        apply_effect_list(world, eff, action, dt, Some(e), targets, None);
    }
    if def.targets.nearby() {
        let mut targets = Vec::new();
        if let Some(center) = target::character_world_position(world, e) {
            target::nearby(world, &def, center, &mut targets);
        }
        apply_effect_list(world, eff, action, dt, Some(e), targets, None);
    }
}

/// The afflictions' active effects of `action` with delta time 1.
fn affliction_cascade(world: &mut World, e: Entity, action: ActionType) {
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    let Some(fx) = world
        .get_resource::<EffectLibrary>()
        .and_then(|l| l.afflictions.as_ref().map(|(_, a)| a.clone()))
    else {
        return;
    };
    let active: Vec<(usize, usize, Option<crate::EntityId>, Option<usize>)> = world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&id))
        .map(|h| {
            h.afflictions()
                .filter_map(|(a, limb)| Some((a.prefab, a.effect?, a.source, limb)))
                .collect()
        })
        .unwrap_or_default();
    for (prefab, effect, source, limb) in active {
        let Some(list) = fx.active.get(prefab).and_then(|l| l.get(effect)) else {
            continue;
        };
        for (k, def) in list.iter().enumerate() {
            if def.action != action {
                continue;
            }
            let eff = EffectRef {
                def: def.clone(),
                key: StateKey::Affliction(prefab as u32, effect as u16, 0, k as u16),
            };
            affliction_effect(world, e, &eff, action, 1.0, limb, source);
        }
    }
}

fn affliction_request(world: &mut World, e: Entity, r: AfflictionEffectRequest) {
    let Some(fx) = world
        .get_resource::<EffectLibrary>()
        .and_then(|l| l.afflictions.as_ref().map(|(_, a)| a.clone()))
    else {
        return;
    };
    match (r.effect, r.periodic, r.status_effect) {
        (Some(effect), _, _) => {
            let Some(list) = fx.active.get(r.affliction).and_then(|l| l.get(effect)) else {
                return;
            };
            for (k, def) in list.iter().enumerate() {
                if def.action != ActionType::OnActive {
                    continue;
                }
                let eff = EffectRef {
                    def: def.clone(),
                    key: StateKey::Affliction(r.affliction as u32, effect as u16, 0, k as u16),
                };
                affliction_effect(world, e, &eff, ActionType::OnActive, r.dt, r.limb, r.source);
            }
        }
        (None, Some(p), Some(k)) => {
            let Some(def) = fx
                .periodic
                .get(r.affliction)
                .and_then(|l| l.get(p))
                .and_then(|l| l.get(k))
            else {
                return;
            };
            let eff = EffectRef {
                def: def.clone(),
                key: StateKey::Affliction(r.affliction as u32, u16::MAX, p as u16, k as u16),
            };
            affliction_effect(world, e, &eff, ActionType::OnActive, 1.0, r.limb, r.source);
        }
        _ => {}
    }
}

/// Health events not processed yet.
#[derive(Resource, Debug, Default)]
pub(crate) struct HealthCursor(usize);

/// Characters' per-tick effects (Always, also when dead; InWater /
/// NotInWater and OnActive while alive), the affliction effects the health
/// update requested and OnDeath. Runs right after the character stage.
pub(crate) fn character_effects(world: &mut World) {
    if world.get_resource::<EffectLibrary>().is_none() {
        return;
    }
    handle_health_events(world);
    let characters = world.resource::<EntityOrder>().characters.clone();
    for e in characters {
        let Some((alive, removed)) = world.get::<Character>(e).map(|c| (c.alive, c.removed)) else {
            continue;
        };
        if removed {
            continue;
        }
        character_action(world, e, ActionType::Always, STEP);
        if !alive {
            continue;
        }
        let in_water = world.get::<Ragdoll>(e).is_some_and(|rd| rd.in_water);
        let kind = if in_water {
            ActionType::InWater
        } else {
            ActionType::NotInWater
        };
        character_action(world, e, kind, STEP);
        character_action(world, e, ActionType::OnActive, STEP);
    }
}

/// Health events produced after the status-effect stage (impacts, fire).
pub(crate) fn late_health_events(world: &mut World) {
    if world.get_resource::<EffectLibrary>().is_some() {
        handle_health_events(world);
    }
}

fn handle_health_events(world: &mut World) {
    let mut hits = Vec::new();
    let mut husks = Vec::new();
    let mut notes = Vec::new();
    let warned = crate::sim::difficulty::rules(world).husk_warning;
    let player = world
        .get_resource::<crate::sim::crew::CrewState>()
        .and_then(|c| c.controlled);
    let mut growths = Vec::new();
    let (requests, deaths) = {
        let mut requests = Vec::new();
        let len = {
            let Some(mut events) = world.get_resource_mut::<HealthEvents>() else {
                return;
            };
            events.0.retain(|ev| match ev {
                HealthEvent::AfflictionEffects { character, request } => {
                    requests.push((*character, *request));
                    false
                }
                HealthEvent::Damaged { character, damage } => {
                    hits.push((*character, damage.clone()));
                    false
                }
                HealthEvent::HuskMessage { character, stage } => {
                    let told = warned || *stage != HuskStage::Dormant;
                    // The player reads about it in the HUD.
                    let own = player == Some(*character);
                    if told && !own {
                        notes.push((*character, *stage));
                    }
                    told && own
                }
                HealthEvent::HuskTransformation {
                    character,
                    affliction,
                } => {
                    husks.push((*character, affliction.clone()));
                    false
                }
                HealthEvent::HuskAppendage {
                    character,
                    affliction,
                    attach,
                } => {
                    growths.push((*character, affliction.clone(), *attach));
                    false
                }
                _ => true,
            });
            events.0.len()
        };
        let start = {
            let cursor = world.get_resource_or_insert_with(HealthCursor::default);
            if cursor.0 > len { 0 } else { cursor.0 }
        };
        let deaths: Vec<crate::EntityId> = world.resource::<HealthEvents>().0[start..len]
            .iter()
            .filter_map(|ev| match ev {
                HealthEvent::Died { character, .. } => Some(*character),
                _ => None,
            })
            .collect();
        world.resource_mut::<HealthCursor>().0 = len;
        (requests, deaths)
    };
    let index = |world: &World, id| world.resource::<EntityIndex>().get(id);
    for (character, request) in requests {
        if let Some(e) = index(world, character) {
            affliction_request(world, e, request);
        }
    }
    for character in deaths {
        if let Some(e) = index(world, character) {
            character_action(world, e, ActionType::OnBroken, 1.0);
            let_go(world, e);
        }
    }
    for (character, damage) in hits {
        if let Some(e) = index(world, character) {
            damaged(world, e, *damage);
        }
    }
    for (character, stage) in notes {
        complain_of_husk(world, character, stage);
    }
    for (character, affliction, attach) in growths {
        if let Some(e) = index(world, character) {
            crate::sim::husks::appendage(world, e, &affliction, attach);
        }
    }
    for (character, affliction) in husks {
        if let Some(e) = index(world, character) {
            crate::sim::spawner::queue_husk(world, e, affliction);
        }
    }
}

/// A bot tells of its infection (`afflictions.md` §7.2 "Messages").
fn complain_of_husk(world: &mut World, character: crate::EntityId, stage: HuskStage) {
    let line = match stage {
        HuskStage::Dormant => "dialoghuskdormant",
        HuskStage::Transition => "dialoghuskcantspeak",
        _ => return,
    };
    let bot = world
        .resource::<EntityIndex>()
        .get(character)
        .is_some_and(|e| crate::sim::events::world::is_bot(world, e));
    if bot {
        let mut rng = world.resource_mut::<crate::sim::Unsynced>();
        // Matches original behaviour: it needs a moment to notice.
        let delay = abyssal_core::random::range_f32(&mut rng.0, 0.5, 5.0);
        crate::sim::ai::say(world, character, line, &[], delay, 0.0);
    }
}

/// A hit did damage: the `OnDamaged` effects of the character, then of the
/// limb (§3.2). Several hits of a tick come one after the other, each with
/// its own result.
fn damaged(world: &mut World, e: Entity, damage: crate::sim::characters::health::LastDamage) {
    let limb = damage.limb;
    let id = world.get::<Character>(e).map(|c| c.id);
    if let Some(mut healths) = world.get_resource_mut::<Healths>()
        && let Some(h) = id.and_then(|id| healths.0.get_mut(&id))
    {
        let source = h.last_damage.as_ref().and_then(|l| l.source);
        h.last_damage = Some(crate::sim::characters::health::LastDamage { source, ..damage });
    }
    character_action(world, e, ActionType::OnDamaged, 1.0);
    super::limbs::limb_action(world, e, limb, ActionType::OnDamaged, 1.0);
}

/// A dead character lets go of what is in its hands (`physics.md` §6.9.5),
/// unless they are cuffed; what it wears at the same time stays on.
fn let_go(world: &mut World, e: Entity) {
    if world.get::<Ragdoll>(e).is_none_or(Ragdoll::hands_locked) {
        return;
    }
    let worn = crate::sim::ai::items::worn(world, e);
    for item in crate::sim::ai::items::held(world, e) {
        if !worn.contains(&item) {
            crate::sim::ai::items::drop_item(world, e, item);
        }
    }
}

/// Resolves the stacked speed multipliers before the movement update
/// (§6.5).
pub(crate) fn resolve_speed_stacks(world: &mut World) {
    let mut q = world.query::<(&mut SpeedStack, &mut Ragdoll)>();
    for (mut s, mut rd) in q.iter_mut(world) {
        rd.anim.speed_stack = [s.greatest, s.smallest];
        rd.anim.speed_multiplier = s.resolve();
    }
}
