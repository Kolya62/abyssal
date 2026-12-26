// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What mods may ask about bodies, and do to them.

use std::sync::Arc;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use crate::sim::ai::{enemy, hulls};
use crate::sim::characters::health::Healths;
use crate::sim::characters::ragdoll::{self, Pose};
use crate::sim::characters::{Character, Ragdoll, drag, for_characters};
use crate::sim::components::Physics;
use crate::sim::items::RuntimePrefabs;
use crate::sim::level::LevelState;
use crate::sim::weapons::explosion;
use crate::sim::{effects::target, talents};

/// How a limb lies and moves, in metres; `None`: there is none of this number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimbPose {
    /// Where it is, in the space of its submarine.
    pub position: [f32; 2],
    /// Its angle.
    pub rotation: f32,
    /// How fast it goes.
    pub velocity: [f32; 2],
}

/// The pose of a limb.
#[must_use]
pub fn limb_pose(world: &World, character: Entity, limb: usize) -> Option<LimbPose> {
    let body = world.get::<Ragdoll>(character)?.limbs.get(limb)?.body;
    let solver = world.get_resource::<Physics>()?.0.solver();
    let Pose { position, angle } = ragdoll::pose(solver, body);
    let velocity = ragdoll::velocity(solver, body);
    Some(LimbPose {
        position: [position.x, position.y],
        rotation: angle,
        velocity: [velocity.x, velocity.y],
    })
}

/// Puts a limb somewhere else, or with `None` only stops it.
pub fn place_limb(
    world: &mut World,
    character: Entity,
    limb: usize,
    place: Option<([f32; 2], f32)>,
) -> bool {
    let mut done = false;
    for_characters(world, &[character], |cx, _, rd| {
        let Some(limb) = rd.limbs.get_mut(limb) else {
            return;
        };
        match place {
            Some(([x, y], angle)) => {
                let position = Vec2 { x, y };
                ragdoll::set_pose(cx.solver, limb.body, &mut limb.prev, position, angle);
            }
            None => ragdoll::reset_dynamics(cx.solver, limb.body),
        }
        done = true;
    });
    done
}

/// Whether a limb has been cut off.
#[must_use]
pub fn is_severed(world: &World, character: Entity, limb: usize) -> bool {
    { world.get::<Ragdoll>(character) }
        .and_then(|r| r.limbs.get(limb))
        .is_some_and(|l| l.severed)
}

/// Cuts a limb off at the joint that holds it to the rest of the body.
pub fn sever_limb(world: &mut World, character: Entity, limb: usize) -> bool {
    let mut done = false;
    for_characters(world, &[character], |cx, _, rd| {
        let holds = |j: &Option<ragdoll::LimbJoint>| j.as_ref().is_some_and(|j| j.limb_b == limb);
        if let Some(joint) = rd.joints.iter().position(holds) {
            done = rd.sever(cx.solver, joint, cx.rng).is_some();
        }
    });
    done
}

/// The pairs of limbs that hang together.
#[must_use]
pub fn joints(world: &World, character: Entity) -> Vec<(usize, usize)> {
    let body = world.get::<Ragdoll>(character);
    { body.into_iter().flat_map(|r| r.joints.iter().flatten()) }
        .map(|j| (j.limb_a, j.limb_b))
        .collect()
}

/// Stuns a character for some seconds; a shorter stun only when it may.
pub fn set_stun(world: &mut World, character: Entity, seconds: f32, allow_shorter: bool) {
    for_characters(world, &[character], |cx, ch, rd| {
        if ch.set_stun(seconds, allow_shorter, cx.dt) {
            rd.reset_pull_joints(cx.solver);
        }
    });
}

/// Brings a character back to life (`character-health.md` §11.4).
pub fn revive(world: &mut World, character: Entity, remove_injuries: bool) {
    super::super::characters::health::revive(world, character, remove_injuries);
}

/// Who has hurt a character last.
#[must_use]
pub fn last_attacker(world: &World, character: Entity) -> Option<Entity> {
    let monster = { world.get_resource::<enemy::EnemyAis>() }.and_then(|a| a.0.get(&character));
    let attackers = match monster {
        Some(ai) => &ai.attackers,
        None => world
            .get_resource::<enemy::HumanAttackers>()?
            .0
            .get(&character)?,
    };
    attackers.last().map(|a| a.0)
}

/// Remembers that somebody has hurt a character.
pub fn add_attacker(world: &mut World, character: Entity, attacker: Entity, damage: f32) {
    if let Some(mut monsters) = world.get_resource_mut::<enemy::EnemyAis>()
        && let Some(ai) = monsters.0.get_mut(&character)
    {
        enemy::add_attacker(&mut ai.attackers, attacker, damage);
    } else if let Some(mut humans) = world.get_resource_mut::<enemy::HumanAttackers>() {
        enemy::add_attacker(humans.0.entry(character).or_default(), attacker, damage);
    }
}

/// Whether a character has a talent.
#[must_use]
pub fn has_talent(world: &World, character: Entity, talent: &str) -> bool {
    talents::has_talent(world, character, talent)
}

/// The rooms a character can see into.
#[must_use]
pub fn visible_hulls(world: &World, character: Entity) -> Vec<Entity> {
    let hull = world.get::<Character>(character).and_then(|c| c.hull);
    let at = target::character_world_position(world, character).unwrap_or_default();
    hulls::visible(world, hull, at)
}

/// Whether a character cannot do anything; `(unconscious, incapacitated)`.
#[must_use]
pub fn helpless(world: &World, character: Entity) -> (bool, bool) {
    let found = || {
        let id = world.get::<Character>(character)?.id;
        let health = world.get_resource::<Healths>()?.0.get(&id)?;
        let registry =
            world.get_resource::<crate::sim::characters::health::AfflictionRegistry>()?;
        Some((
            health.unconscious(&registry.0),
            health.incapacitated(&registry.0),
        ))
    };
    found().unwrap_or_default()
}

/// How deep a place in the level is, in metres; `None` without a level.
#[must_use]
pub fn depth(world: &World, y: f32) -> Option<f32> {
    world
        .get_resource::<LevelState>()
        .map(|l| l.info.real_world_depth(y))
}

/// An explosion of a mod's.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Blast {
    /// How far it reaches.
    pub range: f32,
    /// How hard it pushes.
    pub force: f32,
    /// The harm to characters.
    pub damage: f32,
    /// The harm to walls.
    pub structure_damage: f32,
    /// The harm to items.
    pub item_damage: f32,
    /// How strong its pulse is, which stops machines.
    pub emp: f32,
    /// The harm to ballast flora.
    pub flora: f32,
}

/// Lets something explode at a point of the world.
pub fn explode(world: &mut World, position: [f32; 2], blast: &Blast) {
    let text = format!(
        r#"<Explosion range="{}" force="{}" structuredamage="{}" itemdamage="{}" empstrength="{}" ballastfloradamage="{}"><Affliction identifier="explosiondamage" strength="{}"/></Explosion>"#,
        blast.range,
        blast.force,
        blast.structure_damage,
        blast.item_damage,
        blast.emp,
        blast.flora,
        blast.damage
    );
    let Ok(doc) = abyssal_xml::Document::parse(&text) else {
        return;
    };
    let mut errors = Vec::new();
    let def = abyssal_content::prefabs::weapons::ExplosionDef::parse(&doc.root, &mut errors);
    let blast = explosion::Explosion {
        def: &def,
        effects: &[],
        position,
        source: None,
        attacker: None,
        ignored_cover: None,
        ignored_subs: &[],
        ignored_character: None,
    };
    explosion::explode(world, &blast);
}

/// Lets somebody hold somebody else, or let go.
pub fn hold(world: &mut World, holder: Entity, whom: Option<Entity>) {
    match whom {
        Some(whom) => drag::select(world, holder, whom),
        None => drag::release(world, holder),
    }
}

/// Gives an item other tags, separated by commas.
pub fn set_tags(world: &mut World, item: Entity, tags: &str) {
    crate::sim::effects::set_item_tags(world, item, tags);
}

/// Changes how many items of a prefab lie on one another: in general, in inventories of characters, and in what they hold
/// or wear (−1: as in general).
pub fn set_stack_size(world: &mut World, prefab: usize, every: i32, character: i32, holdable: i32) {
    let Some(mut prefabs) = world.get_resource_mut::<RuntimePrefabs>() else {
        return;
    };
    if let Some(prefab) = prefabs.0.get_mut(prefab) {
        let inventory = &mut Arc::make_mut(prefab).inventory;
        // Matches original behaviour: a slot takes at most 63.
        inventory.max_stack_size = every.clamp(1, 63);
        inventory.max_stack_size_character = character.min(63);
        inventory.max_stack_size_holdable = holdable.min(63);
    }
}
