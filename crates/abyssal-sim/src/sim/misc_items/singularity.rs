// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A singularity (`SingularityComponent`, Home & Harbor): as large as it is
//! strong, held in place by its reactor or wandering about on its own.
//!
//! Rules: `docs/specs/home-harbor/10-singularity.md` §2.

use abyssal_core::perlin::noise_map;
use abyssal_physics::{BodyHandle, Vec2};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{MiscKind, MiscParts, STEP, attr, f32_attr, gid};
use crate::EntityId;
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::ai::items;
use crate::sim::effects::{ApplyArgs, PropBags, Target, Value, apply_item_effects};
use crate::sim::inventory::Placements;
use crate::sim::lights::ItemLights;
use crate::sim::power::math::lerp;
use crate::sim::{EntityOrder, ItemRef, LocalRect, Physics, Simulation};
use abyssal_content::status_effects::ActionType;

/// The strongest there can be.
const MOST: f32 = 100.0;
/// Reach of its light at strength 0 and at full strength (px).
const LIGHT: [f32; 2] = [100.0, 2048.0];
/// The data's speeds of turning are in tenths.
const TURNING: f32 = 0.1;
/// The second reading of the noise is that much slower.
const SLOWER: f32 = 0.25;

/// A value at no strength and at full strength.
type Span = [f32; 2];

/// A singularity.
#[derive(Debug, Clone, PartialEq)]
pub struct Singularity {
    strength: f32,
    /// Something holds it.
    held: bool,
    size: Span,
    speed: Span,
    turning: Span,
    /// So far from a wall it turns back (px), and how hard.
    shy: f32,
    push: Span,
    /// Drawing depth on its own and while it is held.
    depth: [f32; 2],
    /// The particle that comes off it.
    pub particle: String,
    time: f32,
    velocity: [f32; 2],
}

impl Singularity {
    /// Instance attributes over the prefab's.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let f = |name: &str, d: f32| f32_attr(prefab, saved, name, d);
        // Matches original behaviour: the defaults of its properties.
        Self {
            strength: f("strength", 50.0).clamp(0.0, MOST),
            held: false,
            size: [f("minscale", 0.01), f("maxscale", 3.0)],
            speed: [f("minwanderspeed", 1.0), f("maxwanderspeed", 100.0)],
            turning: [
                f("minchangedirectionspeed", 10.0),
                f("maxchangedirectionspeed", 0.2),
            ],
            shy: f("wallavoidancedistance", 10.0),
            push: [
                f("minwallavoidancestrength", 10.0),
                f("maxwallavoidancestrength", 0.2),
            ],
            depth: [
                f("spritedepthwhenescaped", 0.0),
                f("spritedepthwhencontained", 0.7),
            ],
            particle: attr(prefab, saved, "particleprefab")
                .unwrap_or("singularity")
                .to_owned(),
            time: 0.0,
            velocity: [0.0; 2],
        }
    }

    /// Its strength (0–100).
    pub fn strength(&self) -> f32 {
        self.strength
    }

    /// Something holds it.
    pub fn held(&self) -> bool {
        self.held
    }

    /// Its movement timer and velocity (px/s), while nothing holds it.
    pub fn drift(&self) -> (f32, [f32; 2]) {
        (self.time, self.velocity)
    }

    /// Goes on moving like this.
    pub(crate) fn set_drift(&mut self, time: f32, velocity: [f32; 2]) {
        if time.is_finite() && velocity.iter().all(|v| v.is_finite()) {
            (self.time, self.velocity) = (time, velocity);
        }
    }

    /// Strength as a part of the most.
    fn part(&self) -> f32 {
        self.strength / MOST
    }

    fn at(&self, [low, high]: Span) -> f32 {
        lerp(low, high, self.part())
    }

    /// The next velocity (px/s) of one that wanders; `beside` tells on which
    /// side of it a wall is near, per axis: −1, 0 or 1.
    fn wander(&mut self, dt: f32, beside: [f32; 2]) -> [f32; 2] {
        let fastest = self.at(self.speed);
        self.time += dt;
        let a = self.time * self.at(self.turning) * TURNING;
        let b = a * SLOWER;
        let map = noise_map();
        let turn = [map.sample(a, b) - 0.5, map.sample(b, a) - 0.5];
        let away = self.at(self.push);
        for k in 0..2 {
            let v = self.velocity[k] + turn[k] * fastest - beside[k] * away;
            self.velocity[k] = v.clamp(-fastest, fastest);
        }
        self.velocity
    }
}

/// Something that bends the picture around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distortion {
    amount: f32,
    radius: f32,
    /// It does now.
    pub active: bool,
}

impl Distortion {
    /// Instance attributes over the prefab's.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        Self {
            amount: f32_attr(prefab, saved, "distortamount", 50.0).clamp(-100.0, 100.0),
            radius: f32_attr(prefab, saved, "radius", 1.0),
            active: super::bool_attr(prefab, saved, "isactive", false),
        }
    }
}

/// What bends the picture now, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistortionView {
    /// The item.
    pub item: EntityId,
    /// Its centre (world px).
    pub position: [f32; 2],
    /// Above 0 it draws the picture together, below it blows it up.
    pub strength: f32,
    /// How far it reaches (px, roughly).
    pub radius: f32,
}

fn find(world: &World, e: Entity) -> Option<&Singularity> {
    let parts = world.get::<MiscParts>(e)?;
    parts.0.iter().find_map(|s| match &s.kind {
        MiscKind::Singularity(s) => Some(&**s),
        _ => None,
    })
}

fn with<R>(world: &mut World, e: Entity, f: impl FnOnce(&mut Singularity) -> R) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    let mut all = parts.0.iter_mut();
    all.find_map(|s| match &mut s.kind {
        MiscKind::Singularity(s) => Some(s),
        _ => None,
    })
    .map(|s| f(s))
}

/// Reads a property: `Ok` a switch, `Err` a number.
pub(crate) fn read(world: &World, e: Entity, name: &str) -> Option<Result<bool, f32>> {
    let s = find(world, e)?;
    match name {
        "isactive" => Some(Ok(true)),
        "iscontained" => Some(Ok(s.held)),
        "strength" => Some(Err(s.strength)),
        "normalizedstrength" => Some(Err(s.part())),
        _ => None,
    }
}

/// How strong the singularity `e` is; `None`: it is none.
pub(crate) fn strength(world: &World, e: Entity) -> Option<f32> {
    find(world, e).map(|s| s.strength)
}

/// Where it is on its way (`net-client-simulation.md`).
pub(crate) fn set_drift(world: &mut World, e: Entity, time: f32, velocity: [f32; 2]) {
    with(world, e, |s| s.set_drift(time, velocity));
}

/// Makes it stronger or weaker.
pub(crate) fn set_strength(world: &mut World, e: Entity, to: f32) {
    if to.is_finite() {
        with(world, e, |s| s.strength = to.clamp(0.0, MOST));
    }
}

/// Something takes hold of it or lets it go: then it is a danger, and its
/// effects of a failure run.
pub(crate) fn hold(world: &mut World, e: Entity, held: bool) {
    let changed = with(world, e, |s| std::mem::replace(&mut s.held, held) != held);
    if changed != Some(true) {
        return;
    }
    if let Some(mut bags) = world.get_resource_mut::<PropBags>() {
        let key = (Target::Item(e), "isdangerous".to_owned());
        bags.0.insert(key, Value::Bool(!held));
    }
    if !held {
        apply_item_effects(world, e, ActionType::OnFailure, &ApplyArgs::new(1.0));
    }
}

/// The body that carries the item: a shot has one of its own.
fn body(world: &World, e: Entity) -> Option<BodyHandle> {
    let own = world.get::<crate::sim::weapons::Weapon>(e);
    if let Some(b) = own.and_then(|w| w.body) {
        return Some(b.handle);
    }
    world.get_resource::<Physics>()?.0.body(gid(world, e)?)
}

/// Its velocity (m/s).
pub(crate) fn set_velocity(world: &mut World, e: Entity, v: [f32; 2]) {
    if let Some(b) = body(world, e)
        && let Some(mut p) = world.get_resource_mut::<Physics>()
    {
        let _ =
            p.0.solver_mut()
                .set_linear_velocity(b, Vec2::new(v[0], v[1]));
    }
}

/// On which side of it a wall of its room is near, per axis.
fn walls(world: &World, e: Entity, near: f32) -> [f32; 2] {
    let room = crate::sim::effects::target::item_hull(world, e);
    let rect = room.and_then(|h| world.get::<LocalRect>(h)).map(|r| r.0);
    let at = crate::sim::effects::target::item_local_position(world, e);
    let (Some(r), Some(p)) = (rect, at) else {
        return [0.0; 2];
    };
    let side = |p: f32, low: f32, high: f32| {
        if p < low + near {
            -1.0
        } else if p > high - near {
            1.0
        } else {
            0.0
        }
    };
    [
        side(p[0], r.x as f32, (r.x + r.w) as f32),
        side(p[1], r.bottom() as f32, r.y as f32),
    ]
}

/// One tick.
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(s) = find(world, e) else {
        return;
    };
    let (size, part, held, shy) = (s.at(s.size), s.part(), s.held, s.shy);
    if let Some(id) = gid(world, e)
        && let Some(mut all) = world.get_resource_mut::<Placements>()
        && let Some(p) = all.0.get_mut(&id)
    {
        p.scale = size;
    }
    if !held {
        let beside = walls(world, e, shy);
        let v = with(world, e, |s| s.wander(STEP, beside)).unwrap_or_default();
        set_velocity(world, e, v.map(|v| v * DISPLAY_TO_SIM));
    }
    shine(world, e, part);
}

/// The first light of it reaches as far and is as bright as it is strong.
fn shine(world: &mut World, e: Entity, part: f32) {
    let Some(mut lights) = world.get_mut::<ItemLights>(e) else {
        return;
    };
    let Some(l) = lights.0.first_mut() else {
        return;
    };
    l.range = lerp(LIGHT[0], LIGHT[1], part);
    l.alpha = Some(part);
}

/// What is drawn of a singularity besides its item.
#[derive(Debug, Clone, PartialEq)]
pub struct SingularityView {
    /// The item.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// Its centre (world px).
    pub position: [f32; 2],
    /// Its velocity (px/s) while it wanders.
    pub velocity: [f32; 2],
    /// Strength as a part of the most.
    pub strength: f32,
    /// The size its pictures are drawn at.
    pub scale: f32,
    /// Something holds it.
    pub held: bool,
    /// The particle that comes off it; none: empty.
    pub particle: String,
}

/// The drawing depth its picture has now.
pub(crate) fn depth(world: &World, e: Entity) -> Option<f32> {
    let s = find(world, e)?;
    Some(s.depth[usize::from(s.held)])
}

impl Simulation {
    /// What bends the picture around it now. A singularity does while
    /// nothing holds it, as far as it is strong.
    pub fn distortions(&self) -> Vec<DistortionView> {
        let world = self.world();
        let items = &world.resource::<EntityOrder>().items;
        let mut out = Vec::new();
        for e in crate::sim::having::having::<MiscParts>(world, items) {
            let parts = world.get::<MiscParts>(e).map_or(&[][..], |p| &p.0);
            let one = parts.iter().find_map(|s| match &s.kind {
                MiscKind::Distortion(d) => Some(*d),
                _ => None,
            });
            let Some(d) = one else { continue };
            let (active, radius) = match find(world, e) {
                Some(s) => (!s.held, d.radius * s.part()),
                None => (d.active, d.radius),
            };
            if active
                && let (Some(item), Some(position)) = (gid(world, e), items::world_pos(world, e))
            {
                out.push(DistortionView {
                    item,
                    position,
                    strength: d.amount,
                    radius,
                });
            }
        }
        out
    }

    /// The singularities there are.
    pub fn singularities(&self) -> Vec<SingularityView> {
        let world = self.world();
        let items = &world.resource::<EntityOrder>().items;
        crate::sim::having::having::<MiscParts>(world, items)
            .filter_map(|e| {
                let s = find(world, e)?;
                Some(SingularityView {
                    item: gid(world, e)?,
                    prefab: world.get::<ItemRef>(e)?.prefab,
                    position: items::world_pos(world, e)?,
                    velocity: s.velocity,
                    strength: s.part(),
                    scale: s.at(s.size),
                    held: s.held,
                    particle: s.particle.clone(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(xml: &str) -> Singularity {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        Singularity::load(&doc.root, None)
    }

    #[test]
    fn it_is_as_large_as_it_is_strong() {
        let mut s = made(r#"<SingularityComponent MinScale="0.1" MaxScale="0.5" Strength="250"/>"#);
        assert_eq!(s.strength(), 100.0);
        assert_eq!(s.at(s.size), 0.5);
        s.strength = 25.0;
        assert!((s.at(s.size) - 0.2).abs() < 1e-6);
    }

    #[test]
    fn it_wanders_no_faster_than_it_may_and_turns_at_walls() {
        let mut s = made(
            r#"<SingularityComponent MinWanderSpeed="50" MaxWanderSpeed="200" Strength="100"
                MinWallAvoidanceStrength="100" MaxWallAvoidanceStrength="100"/>"#,
        );
        for _ in 0..600 {
            let v = s.wander(1.0 / 60.0, [0.0; 2]);
            assert!(v[0].abs() <= 200.0 && v[1].abs() <= 200.0);
        }
        // A wall on the right and one below push it to the left and up.
        for _ in 0..10 {
            s.wander(1.0 / 60.0, [1.0, -1.0]);
        }
        assert!(
            s.velocity[0] < 0.0 && s.velocity[1] > 0.0,
            "{:?}",
            s.velocity
        );
    }
}
