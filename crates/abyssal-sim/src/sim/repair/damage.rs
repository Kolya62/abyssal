// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The condition setter with its flags and follow-ups, and the damage
//! entry points (attacks, explosions, EMP) and restorers.
//! Rules: `docs/specs/repair.md` §1.2, §1.4, §5.1, §5.4–§5.5, §7.12.

use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, World};

use super::{Durability, ItemRepair};
use crate::sim::doors::DoorState;
use crate::sim::effects::{self, ApplyArgs};
use crate::sim::power::PowerNet;
use crate::sim::{GameId, ItemCondition, Unsynced};

/// Where an attack on an item comes from (§5.5): each is filtered by the
/// prefab's matching `damagedby*` flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageSource {
    /// An explosion (`damagedbyexplosions`, × `explosiondamagemultiplier`;
    /// the caller applies cover and falloff).
    Explosion,
    /// A projectile (`damagedbyprojectiles`).
    Projectile,
    /// A melee weapon (`damagedbymeleeweapons`).
    Melee,
    /// A repair tool (`damagedbyrepairtools`).
    RepairTool,
    /// A monster's attack (`damagedbymonsters`).
    Monster,
}

/// The item condition setter on the ECS (§1.2): indestructible items
/// ignore every write, invulnerable items every write that does not raise
/// the condition; then [`ItemCondition::set`]. A crossing of 0 flags the
/// power connections and, from > 0 to 0, runs the item's OnBroken effects
/// once. Returns true when the value crossed 0.
pub fn set_condition(world: &mut World, e: Entity, value: f32) -> bool {
    let Some(current) = world.get::<ItemCondition>(e).map(|c| c.value) else {
        return false;
    };
    if let Some(d) = world.get::<Durability>(e)
        && (d.indestructible || (d.invulnerable && value <= current))
    {
        return false;
    }
    // §1.2 step 4: a welded door's weld absorbs the drop first.
    let value = match world.get_mut::<DoorState>(e) {
        Some(mut door) => match door.absorb_damage(current, value) {
            Some(v) => v,
            None => return false,
        },
        None => value,
    };
    let Some(mut c) = world.get_mut::<ItemCondition>(e) else {
        return false;
    };
    let crossed = c.set(value);
    let now = c.value;
    if crossed {
        if let Some(id) = world.get::<GameId>(e).map(|g| g.0)
            && let Some(mut net) = world.get_resource_mut::<PowerNet>()
        {
            net.condition_changed(id, now);
        }
        effects::on_condition_changed(world, e);
        if now <= 0.0 {
            crate::sim::mod_components::tell_all(world, e, crate::sim::scripting::Moment::Broken);
        }
    }
    crossed
}

/// Recomputes the max condition after a factor changed (§1.1); the
/// condition itself is neither rescaled nor clamped.
pub(crate) fn set_repair_multiplier(world: &mut World, e: Entity, m: f32) {
    let max = {
        let Some(mut d) = world.get_mut::<Durability>(e) else {
            return;
        };
        if d.repair_multiplier == m.max(0.0) {
            return;
        }
        d.repair_multiplier = m.max(0.0);
        d.max_condition()
    };
    if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
        c.max = max;
    }
}

/// The attack entry point (§1.4): returns the condition removed.
pub(crate) fn attack(world: &mut World, e: Entity, source: DamageSource, amount: f32) -> f32 {
    let Some(d) = world.get::<Durability>(e).copied() else {
        return 0.0;
    };
    if d.indestructible || d.invulnerable {
        return 0.0;
    }
    let allowed = match source {
        DamageSource::Explosion => d.def.damaged_by_explosions,
        DamageSource::Projectile => d.def.damaged_by_projectiles,
        DamageSource::Melee => d.def.damaged_by_melee_weapons,
        DamageSource::RepairTool => d.def.damaged_by_repair_tools,
        DamageSource::Monster => d.def.damaged_by_monsters,
    };
    if !allowed {
        return 0.0;
    }
    let Some(before) = world.get::<ItemCondition>(e).map(|c| c.value) else {
        return 0.0;
    };
    // Explosions (§5.4) write the condition directly: `explosiondamage
    // multiplier` only, no `itemdamagemultiplier`, no OnDamaged.
    if source == DamageSource::Explosion {
        set_condition(
            world,
            e,
            before - amount * d.def.explosion_damage_multiplier,
        );
        return before - world.get::<ItemCondition>(e).map_or(before, |c| c.value);
    }
    let damage = amount * d.def.item_damage_multiplier;
    set_condition(world, e, before - damage);
    if damage >= d.def.on_damaged_threshold {
        effects::apply_item_effects(world, e, ActionType::OnDamaged, &ApplyArgs::new(1.0));
    }
    before - world.get::<ItemCondition>(e).map_or(before, |c| c.value)
}

/// EMP (§5.1): items whose first powered component is vulnerable and that
/// have a `Repairable` lose M × strength.
pub(crate) fn emp(world: &mut World, e: Entity, strength: f32) -> bool {
    if world.get::<ItemRepair>(e).is_none() {
        return false;
    }
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return false;
    };
    let vulnerable = {
        let net = world.resource::<PowerNet>();
        net.item_index(id)
            .and_then(|i| net.items()[i].devices.first().copied())
            .and_then(|d| net.devices().get(d))
            .is_some_and(|d| d.vulnerable_to_emp)
    };
    let Some(c) = world.get::<ItemCondition>(e).copied() else {
        return false;
    };
    if !vulnerable {
        return false;
    }
    set_condition(world, e, c.value - c.max * strength);
    true
}

/// Restores an item to full condition with new deterioration delays
/// (respawn reset, bought repairs, §7.12).
pub(crate) fn restore(world: &mut World, e: Entity) {
    let Some(max) = world.get::<ItemCondition>(e).map(|c| c.max) else {
        return;
    };
    set_condition(world, e, max);
    let ranges: Vec<(f32, f32)> = world
        .get::<ItemRepair>(e)
        .map(|r| {
            r.units
                .iter()
                .map(|u| (u.def.min_deterioration_delay, u.def.max_deterioration_delay))
                .collect()
        })
        .unwrap_or_default();
    let timers: Vec<f32> = {
        let mut rng = world.resource_mut::<Unsynced>();
        ranges
            .iter()
            .map(|&(a, b)| range_f32(&mut rng.0, a, b))
            .collect()
    };
    if let Some(mut r) = world.get_mut::<ItemRepair>(e) {
        for (u, t) in r.units.iter_mut().zip(timers) {
            u.deterioration_timer = t;
        }
    }
}
