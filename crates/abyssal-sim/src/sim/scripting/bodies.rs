// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What mods may ask about bodies, and do to them.

use std::sync::Arc;

use abyssal_physics::{BodyHandle, Fixture, Shape, Vec2};
use bevy_ecs::prelude::{Entity, World};

use crate::physics::SIM_TO_DISPLAY;
use crate::sim::ai::{enemy, hulls};
use crate::sim::characters::health::Healths;
use crate::sim::characters::ragdoll::{self, Pose};
use crate::sim::characters::{Character, Ragdoll, drag, for_characters};
use crate::sim::components::{EntityIndex, EntityOrder, GameId, ItemRef, Physics};
use crate::sim::items::RuntimePrefabs;
use crate::sim::level::LevelState;
use crate::sim::weapons::{WeaponBodies, WeaponLibrary, explosion};
use crate::sim::{effects::target, mod_bodies, talents};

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

/// Something with a body in the solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solid {
    /// A limb of a character.
    Limb(Entity, usize),
    /// An item: loose, flying or fixed.
    Item(Entity),
    /// A submarine, by its number.
    Submarine(usize),
    /// A body a mod has made ([`crate::sim::mod_bodies`]).
    Own(u32),
}

/// How a body is and moves, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolidState {
    /// Where it is: things in a submarine in the space of that one.
    pub position: [f32; 2],
    /// Its angle.
    pub rotation: f32,
    /// How fast it goes.
    pub velocity: [f32; 2],
    /// How fast it turns.
    pub spin: f32,
    /// Its mass (kg).
    pub mass: f32,
    /// It takes part in the physics.
    pub enabled: bool,
    /// The box around its shapes as they lie unturned: width and height.
    pub size: [f32; 2],
    /// The radius of its first round shape.
    pub radius: f32,
}

fn handle(world: &World, solid: Solid) -> Option<BodyHandle> {
    let scene = &world.get_resource::<Physics>()?.0;
    match solid {
        Solid::Limb(e, k) => Some(world.get::<Ragdoll>(e)?.limbs.get(k)?.body),
        Solid::Item(e) => {
            { world.get::<GameId>(e).and_then(|id| scene.body(id.0)) }.or_else(|| {
                let shots = world.get_resource::<WeaponBodies>()?;
                shots
                    .0
                    .iter()
                    .find(|&(_, &item)| item == e)
                    .map(|(&b, _)| b)
            })
        }
        Solid::Submarine(i) => scene.submarine_body(i),
        Solid::Own(n) => mod_bodies::handle(world, n),
    }
}

/// How a body is and moves now; `None`: it has none.
#[must_use]
pub fn solid(world: &World, solid: Solid) -> Option<SolidState> {
    let solver = world.get_resource::<Physics>()?.0.solver();
    let body = solver.body(handle(world, solid)?)?;
    let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    let mut take = |p: Vec2, by: f32| {
        low = [low[0].min(p.x - by), low[1].min(p.y - by)];
        high = [high[0].max(p.x + by), high[1].max(p.y + by)];
    };
    let mut radius = 0.0;
    // The outline of a submarine is told of elsewhere.
    let shapes = { body.fixtures().iter() }.filter_map(|&f| solver.fixture(f));
    for shape in shapes.map(Fixture::shape) {
        match shape {
            Shape::Polygon(p) => p.vertices().iter().for_each(|&v| take(v, 0.0)),
            Shape::Circle(c) => {
                take(c.position, c.radius);
                if radius == 0.0 {
                    radius = c.radius;
                }
            }
            _ => {}
        }
    }
    let (at, v) = (body.position(), body.linear_velocity());
    Some(SolidState {
        position: [at.x, at.y],
        rotation: body.angle(),
        velocity: [v.x, v.y],
        spin: body.angular_velocity(),
        mass: body.mass(),
        enabled: body.is_enabled(),
        size: if low[0] <= high[0] {
            [high[0] - low[0], high[1] - low[1]]
        } else {
            [0.0; 2]
        },
        radius,
    })
}

/// What a mod does to a body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Push {
    /// Puts it somewhere, turned so.
    Place([f32; 2], f32),
    /// Lets it go so fast (m/s).
    Velocity([f32; 2]),
    /// Lets it turn so fast.
    Spin(f32),
    /// A blow (kg·m/s).
    Impulse([f32; 2]),
    /// A force for this tick (N).
    Force([f32; 2]),
}

/// Moves a body. Whether it could be done; numbers that are none do nothing.
pub fn push(world: &mut World, solid: Solid, how: Push) -> bool {
    if let (Solid::Limb(e, k), Push::Place(at, angle)) = (solid, how) {
        return place_limb(world, e, k, Some((at, angle)));
    }
    let Some(body) = handle(world, solid) else {
        return false;
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return false;
    };
    let solver = physics.0.solver_mut();
    let v = |[x, y]: [f32; 2]| Vec2 { x, y };
    let done = match how {
        // Submarines do not turn.
        Push::Place(at, angle) => {
            let angle = if matches!(solid, Solid::Submarine(_)) {
                0.0
            } else {
                angle
            };
            solver.set_transform(body, v(at), angle)
        }
        Push::Velocity(to) => solver.set_linear_velocity(body, v(to)),
        Push::Spin(to) => solver.set_angular_velocity(body, to),
        Push::Impulse(by) => solver.apply_linear_impulse_to_center(body, v(by)),
        Push::Force(by) => solver.apply_force_at_origin(body, v(by)),
    };
    done.inspect_err(|e| tracing::warn!("a mod moves a body: {e}"))
        .is_ok()
}

/// Whose body this is; `None`: the level's, or nobody's.
#[must_use]
pub fn owner(world: &World, body: BodyHandle) -> Option<Solid> {
    let scene = &world.get_resource::<Physics>()?.0;
    if let Some(i) = scene.submarine_of_body(body) {
        return Some(Solid::Submarine(i));
    }
    if let Some(&e) = { world.get_resource::<WeaponBodies>() }.and_then(|b| b.0.get(&body)) {
        return Some(Solid::Item(e));
    }
    let order = world.get_resource::<EntityOrder>()?;
    let limb = order.characters.iter().find_map(|&e| {
        let body_of = world.get::<Ragdoll>(e)?;
        let k = body_of.limbs.iter().position(|l| l.body == body);
        // The collider stands for the body's middle.
        let k = k.or_else(|| {
            body_of
                .colliders
                .iter()
                .any(|c| c.body == body)
                .then_some(0)
        })?;
        Some(Solid::Limb(e, k))
    });
    limb.or_else(|| {
        let index = world.get_resource::<EntityIndex>()?;
        let id = { scene.dynamic_items().chain(scene.kinematic_items()) }
            .find(|&id| scene.body(id) == Some(body))?;
        index.get(id).map(Solid::Item)
    })
}

/// The outline of a submarine around its middle (display units): the smallest convex shape around it.
#[must_use]
pub fn submarine_outline(world: &World, sub: usize) -> Vec<[f32; 2]> {
    let body = world.get_resource::<Physics>().and_then(|physics| {
        let solver = physics.0.solver();
        let body = solver.body(physics.0.submarine_body(sub)?)?;
        Some((solver, body))
    });
    let Some((solver, body)) = body else {
        return Vec::new();
    };
    let shapes = { body.fixtures().iter() }.filter_map(|&f| solver.fixture(f));
    let points = shapes.flat_map(|f| match f.shape() {
        Shape::Polygon(p) => p.vertices().to_vec(),
        Shape::Circle(c) => vec![c.position],
        _ => Vec::new(),
    });
    let points = points.map(|p| [p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY]);
    convex(points.collect())
}

/// The corners of the smallest convex shape around these points, counter-clockwise.
fn convex(mut points: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let half = |points: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut side: Vec<[f32; 2]> = Vec::new();
        for p in points {
            while let [.., a, b] = side[..]
                && turn(a, b, p) <= 0.0
            {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut all = half(&mut points.iter().copied());
    all.extend(half(&mut points.iter().rev().copied()));
    all
}

/// Whether items of this kind have a body at all, loose or not.
#[must_use]
pub fn has_solid(world: &World, item: Entity) -> bool {
    let prefab = world.get::<ItemRef>(item).map(|r| r.prefab);
    { world.get_resource::<WeaponLibrary>() }
        .zip(prefab)
        .and_then(|(l, p)| l.facts.get(p))
        .is_some_and(|f| f.body.is_some())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_leaves_out_what_lies_within() {
        let points = vec![
            [0.0, 0.0],
            [4.0, 0.0],
            [2.0, 1.0],
            [4.0, 3.0],
            [0.0, 3.0],
            [2.0, 0.0],
        ];
        let around = convex(points);
        assert_eq!(around, [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]);
    }
}
