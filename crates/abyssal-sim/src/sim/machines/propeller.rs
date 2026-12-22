// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Running propellers cut whoever comes too near.
//!
//! Rules: `docs/specs/engine-steering.md` §4.5.

use std::sync::Arc;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::weapons::AttackDef;
use bevy_ecs::prelude::{Entity, World};

use crate::sim::characters::{Character, Ragdoll};
use crate::sim::weapons::attack::{Hit, attack_character};
use crate::sim::weapons::{CompiledAttack, WeaponLibrary, to_world};
use crate::sim::{EntityOrder, ItemRef, Physics};

/// State keys of the attacks' effects.
const KEY: u64 = 0x5052 << 48;

/// The `<propellerdamage>` attack of an engine prefab.
pub(crate) fn attack_of(prefab: &ItemPrefab, index: usize) -> Option<Arc<CompiledAttack>> {
    let el = prefab
        .components
        .iter()
        .filter(|c| c.name.eq_ignore_ascii_case("engine"))
        .find_map(|c| c.element.child("propellerdamage"))?;
    let mut errors = Vec::new();
    let def = AttackDef::parse(el, &mut errors);
    for e in errors {
        tracing::warn!("{}: propeller: {e}", prefab.identifier);
    }
    Some(Arc::new(CompiledAttack {
        def,
        effects: Vec::new(),
        key_base: KEY | ((index as u64) << 16),
    }))
}

/// One blow at everybody with a limb within `range` px of `centre`.
pub(crate) fn strike(world: &mut World, engine: Entity, centre: [f32; 2], range: f32) {
    let Some(attack) = world.get::<ItemRef>(engine).and_then(|r| {
        let lib = world.get_resource::<WeaponLibrary>()?;
        lib.facts.get(r.prefab)?.propeller.clone()
    }) else {
        return;
    };
    let near = |c: Entity| -> bool {
        let (Some(rd), Some(physics)) = (world.get::<Ragdoll>(c), world.get_resource::<Physics>())
        else {
            return false;
        };
        let solver = physics.0.solver();
        rd.limbs.iter().filter(|l| !l.severed).any(|l| {
            solver.body(l.body).is_some_and(|b| {
                let at = to_world(world, rd.sub, b.position());
                b.is_enabled() && (at[0] - centre[0]).hypot(at[1] - centre[1]) <= range
            })
        })
    };
    let struck: Vec<Entity> = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&c| world.get::<Character>(c).is_some_and(|c| !c.removed) && near(c))
        .collect();
    let hit = Hit {
        attack: &attack,
        multiplier: 1.0,
        attacker: None,
        source: Some(engine),
        penetration: 0.0,
        dt: 1.0,
    };
    for c in struck {
        attack_character(world, &hit, c, centre);
    }
}
