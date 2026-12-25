// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the client's gameplay camera reads from the simulation: the
//! controlled character's camera inputs (offset amount cases, pressure
//! zoom, the visibility ray to the cursor) and the submarine impacts that
//! shake and spin it. The camera itself is client view state.
//!
//! Rules: `docs/specs/camera.md` §4 (character camera inputs), §5 (view
//! target), §8 (controllers, aim offsets), §11 (shake and spin sources).

use bevy_ecs::prelude::{Entity, Resource};

use crate::EntityId;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{Target, Value};
use crate::sim::interaction::Interactor;
use crate::sim::interaction::reach::{Spaces, ray};
use crate::sim::inventory::Inventories;
use crate::sim::level::LevelState;
use crate::sim::{EntityIndex, HullState, Physics, Simulation};

/// Components that carry `cameraaimoffset` (the Holdable family).
const HOLDABLE_FAMILY: [&str; 5] = [
    "holdable",
    "meleeweapon",
    "rangedweapon",
    "repairtool",
    "throwable",
];

/// One character knocked by a submarine impact (`physics.md` §6.7.7,
/// `camera.md` §11): the client shakes and spins the camera when it is
/// the controlled character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraImpact {
    /// The knocked character (its knockback cooldown was ≤ 0).
    pub character: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Impact strength (before the 0.5 impulse factor).
    pub impact: f32,
    /// Impact point (solver space, m).
    pub point: [f32; 2],
    /// Impulse applied to the crew (solver units).
    pub impulse: [f32; 2],
    /// Submarine body centre (solver space, m).
    pub body_center: [f32; 2],
    /// The hit also tilts the view.
    pub tilts: bool,
}

/// Name of the property effects shake the view with.
const SHAKE: &str = "camerashake";

/// Impacts of the ticks since the client last took them.
#[derive(Resource, Debug, Default)]
pub struct CameraImpacts(pub Vec<CameraImpact>);

/// The camera inputs of a character for one tick (`camera.md` §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraInputs {
    /// Humanoid (offset base 250).
    pub humanoid: bool,
    /// Ragdoll mass (non-humanoid offset base).
    pub mass: f32,
    /// Alive (a dead character's local control does not run, §9.1).
    pub alive: bool,
    /// Incapacitated (unconscious or paralysed).
    pub incapacitated: bool,
    /// A controller focuses a `focusonselected` item: the view target's
    /// position (world px; turrets: the barrel pivot) and its
    /// `offsetonselected` (§5, §8; the item and component multipliers are
    /// not modelled yet and count as 1).
    pub focus: Option<([f32; 2], f32)>,
    /// The largest `cameraaimoffset` (> 0) of the held Holdable-family
    /// components while `Aim` is held (§4.2 case 3); 0 otherwise.
    pub aim_offset: f32,
    /// World position of the active collider (px): the follow target when
    /// the view target is the character (§5).
    pub position: [f32; 2],
    /// World position of the first limb (px).
    pub first_limb: [f32; 2],
    /// Pressure zoom (§4.1): the lethal pressure when the character is
    /// not protected and is outside (100) or in a hull whose lethal
    /// pressure is > 0.
    pub pressure: Option<f32>,
    /// The health pressure timer (implosion at 100, §4.1).
    pub pressure_timer: f32,
}

/// Inserts the resources.
pub(crate) fn insert_resources(world: &mut bevy_ecs::world::World) {
    world.insert_resource(CameraImpacts::default());
}

impl Simulation {
    /// What a character's own body does to the view of whoever controls it
    /// this tick (`camera.md` §11).
    pub fn jolt(&self, id: EntityId) -> crate::sim::characters::Jolt {
        self.character(id).map(|(c, _)| c.jolt).unwrap_or_default()
    }

    /// Takes the camera shake an effect has set on a character (§11, status
    /// effect `camerashake`).
    pub fn take_effect_shake(&mut self, id: EntityId) -> Option<f32> {
        let world = self.world_mut();
        let e = world.get_resource::<EntityIndex>()?.get(id)?;
        let mut bags = world.get_resource_mut::<crate::sim::effects::PropBags>()?;
        match bags.0.remove(&(Target::Character(e), SHAKE.to_owned()))? {
            Value::Float(v) => Some(v).filter(|v| v.is_finite()),
            _ => None,
        }
    }

    /// The submarine that is closest to a point; those that wait above the level do not count
    /// (the free camera goes with it, §3.1).
    pub fn closest_submarine(&self, point: [f32; 2]) -> Option<usize> {
        let level = self.world.get_resource::<LevelState>();
        let physics = self.physics();
        (0..physics.submarine_count())
            .filter_map(|sub| {
                let at = physics.submarine_world_position(sub)?;
                let below = !level.is_some_and(|l| l.info.above(at[1]));
                let distance = (at[0] - point[0]).powi(2) + (at[1] - point[1]).powi(2);
                below.then_some((sub, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(sub, _)| sub)
    }

    /// The camera inputs of character `id` after the last tick; `None` for
    /// unknown characters.
    pub fn camera_inputs(&self, id: EntityId) -> Option<CameraInputs> {
        let world = self.world();
        let e = world.get_resource::<EntityIndex>()?.get(id)?;
        let ch = world.get::<Character>(e)?;
        let rd = world.get::<Ragdoll>(e)?;
        let spaces = Spaces::capture(world);
        let body_position = |body| {
            let physics = world.get_resource::<Physics>()?;
            physics.0.solver().body(body).map(|b| b.position())
        };
        let first_limb = rd
            .limbs
            .first()
            .and_then(|l| body_position(l.body))
            .map_or([0.0; 2], |p| spaces.to_world(p, rd.sub));
        let position = rd
            .collider()
            .and_then(|c| body_position(c.body))
            .map_or(first_limb, |p| spaces.to_world(p, rd.sub));
        let health = world.get_resource::<Healths>().and_then(|h| h.0.get(&id));
        let registry = world.get_resource::<AfflictionRegistry>();
        let incapacitated = match (health, registry) {
            (Some(h), Some(r)) => h.incapacitated(&r.0),
            _ => !ch.alive,
        };
        let pressure = match (health, registry) {
            (Some(h), Some(r)) => {
                // Matches original behaviour: the affliction flag name.
                let immune = h.has_flag(&r.0, "immunetopressure") || h.god_mode || !h.needs_air;
                // `character-health.md` §12.1: the depth at the character.
                let depth = crate::sim::level::depth_at(world, position[1]);
                let protected = immune || h.pressure_protection >= depth;
                let lethal = match ch.hull {
                    None => Some(100.0),
                    Some(hull) => world
                        .get::<HullState>(hull)
                        .map(|s| s.lethal)
                        .filter(|l| *l > 0.0),
                };
                if protected { None } else { lethal }
            }
            _ => None,
        };
        let interactor = world.get::<Interactor>(e);
        let focus = interactor
            .and_then(|st| st.camera)
            .map(|c| (c.position, c.offset));
        let aim_held = interactor.is_some_and(|st| st.input.aim.held);
        let aim_offset = if aim_held {
            self.held_aim_offset(id)
        } else {
            0.0
        };
        Some(CameraInputs {
            humanoid: ch.humanoid,
            mass: rd.mass,
            alive: ch.alive,
            incapacitated,
            focus,
            aim_offset,
            position,
            first_limb,
            pressure,
            pressure_timer: health.map_or(0.0, |h| h.pressure_timer),
        })
    }

    /// The largest `cameraaimoffset` of the held items' Holdable-family
    /// components (§4.2 case 3, §8).
    fn held_aim_offset(&self, id: EntityId) -> f32 {
        let world = self.world();
        let Some(store) = world.get_resource::<Inventories>() else {
            return 0.0;
        };
        let Some(index) = world.get_resource::<EntityIndex>() else {
            return 0.0;
        };
        let mut best = 0.0f32;
        for item in store.held_items(id) {
            let Some(e) = index.get(item) else { continue };
            for k in 0..64u16 {
                let Some(name) = crate::sim::effects::component_name(world, e, k) else {
                    break;
                };
                if !HOLDABLE_FAMILY.iter().any(|f| name.eq_ignore_ascii_case(f)) {
                    continue;
                }
                if let Some(Value::Float(v)) =
                    self.effect_property(Target::Component(e, k), "cameraaimoffset")
                    && v.is_finite()
                {
                    best = best.max(v);
                }
            }
        }
        best
    }

    /// The camera's visibility ray from the first limb of `id` to the world
    /// point `to` (§4.2 case 6): the hit fraction and the hit body's game
    /// id; `None` when nothing is hit.
    pub fn camera_ray(&self, id: EntityId, to: [f32; 2]) -> Option<(f32, Option<EntityId>)> {
        let world = self.world();
        let e: Entity = world.get_resource::<EntityIndex>()?.get(id)?;
        let rd = world.get::<Ragdoll>(e)?;
        let physics = world.get_resource::<Physics>()?;
        let from = physics.0.solver().body(rd.limbs.first()?.body)?.position();
        let spaces = Spaces::capture(world);
        let end = spaces.to_solver(to, rd.sub);
        let hit = ray(world, from, end)?;
        let owner = physics
            .0
            .solver()
            .body(hit.body)
            .and_then(|b| u16::try_from(b.user_data).ok())
            .filter(|u| *u != 0)
            .map(EntityId);
        Some((hit.fraction, owner))
    }

    /// Takes the submarine impacts since the last call.
    pub fn take_camera_impacts(&mut self) -> Vec<CameraImpact> {
        self.world_mut()
            .get_resource_mut::<CameraImpacts>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }
}
