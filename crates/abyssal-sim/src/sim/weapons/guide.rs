// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The line a turret points with, and torpedoes that follow it (Home &
//! Harbor).
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §1, §2.

use std::f32::consts::{PI, TAU};

use abyssal_content::prefabs::weapons::{
    LineDef, LineLook, ProjectileDef, Propulsion, RangedWeaponDef, WeaponDefs,
};
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Component, Entity, World};

use super::projectile::{Contacted, cast_space, with_state};
use super::{DT, Weapon, turret};
use crate::EntityId;
use crate::sim::characters::Character;
use crate::sim::{Physics, Simulation, Unsynced};

/// The line of a turret now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Somebody switched it on.
    pub on: bool,
    /// Where it starts (world px).
    pub from: [f32; 2],
    /// Where it ends.
    pub to: [f32; 2],
    /// How long it is (px).
    pub reach: f32,
    /// Ticks since a torpedo followed it, counted down.
    pub followed: u8,
}

/// How long a followed line counts as such (ticks; 0.1 s).
const FOLLOWED: u8 = 6;

/// The line of a turret for the client.
#[derive(Debug, Clone, PartialEq)]
pub struct LineView {
    /// The turret.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// The component of the line.
    pub component: usize,
    /// Where it starts and ends (world px).
    pub ends: [[f32; 2]; 2],
    /// The gunner, while somebody uses the turret.
    pub gunner: Option<EntityId>,
    /// A torpedo follows it.
    pub followed: bool,
    /// Its line looks like this with the ammunition in use.
    pub look: Option<LineLook>,
}

fn line_def(world: &World, e: Entity) -> Option<LineDef> {
    world.get::<Weapon>(e)?.defs.defs.line.clone()
}

/// Points the line of a turret: along the barrel up to what stops it, or to
/// the gunner's cursor. Without a gunner it stays as it was.
pub(super) fn point(world: &mut World, e: Entity) {
    let Some(def) = line_def(world, e) else {
        return;
    };
    let Some((user, used, old)) = world.get::<Weapon>(e).and_then(|w| {
        let t = w.turret.as_ref()?;
        Some((t.user, t.actively_used(), t.line))
    }) else {
        return;
    };
    let Some(m) = turret::mount(world, e) else {
        return;
    };
    let on = old.map_or(def.on, |l| l.on);
    let from = m.muzzle;
    let (sin, cos) = (m.angle - def.rotation).sin_cos();
    let end = |r: f32| [from[0] + cos * r, from[1] + sin * r];
    let mut reach = old.map_or(def.range, |l| l.reach);
    if let Some(user) = user.filter(|_| used) {
        let cursor = world.get::<Character>(user).and_then(|c| c.cursor);
        reach = def.range;
        if def.stops_at_cursor
            && let Some(c) = cursor
        {
            reach = reach.min((c[0] - from[0]).hypot(c[1] - from[1]));
        }
        let sim = |p| super::to_space(world, None, p);
        let hits = cast_space(world, e, None, sim(from), sim(end(reach)), &[]);
        let stops = |t: &Contacted| match t {
            Contacted::Limb(..) | Contacted::Collider(_) => def.blocked_by_characters,
            _ => def.blocked_by_walls,
        };
        let own = |t: &Contacted| matches!(t, Contacted::Item(i) if *i == e);
        let first = hits.iter().filter(|h| stops(&h.target) && !own(&h.target));
        if let Some(part) = first.map(|h| h.fraction).min_by(f32::total_cmp) {
            reach *= part;
        }
    }
    let line = Line {
        on,
        from,
        to: end(reach),
        reach,
        followed: old.map_or(0, |l| l.followed.saturating_sub(1)),
    };
    turret::with_turret(world, e, |t| t.line = Some(line));
}

/// The line of a turret is switched on (`isactive`), or also somebody
/// is at the turret it is part of (`ison`).
pub(crate) fn shines(world: &World, e: Entity, property: &str) -> Option<bool> {
    let w = world.get::<Weapon>(e)?;
    let (def, t) = (w.defs.defs.line.as_ref()?, w.turret.as_ref()?);
    let on = t.line.map_or(def.on, |l| l.on);
    match property {
        "isactive" => Some(on),
        "ison" => {
            let manned = def.parent.is_none() || t.user.is_some() || t.auto_operate;
            Some(on && manned)
        }
        _ => None,
    }
}

/// An effect switches the line; a light inside it follows.
pub(crate) fn switch(world: &mut World, e: Entity, on: bool) {
    let Some(k) = line_def(world, e).map(|d| d.component) else {
        return;
    };
    let before = shines(world, e, "isactive");
    turret::with_turret(world, e, |t| {
        let line = t.line.get_or_insert(Line {
            on,
            from: [0.0; 2],
            to: [0.0; 2],
            reach: 0.0,
            followed: 0,
        });
        line.on = on;
    });
    if before != Some(on) {
        crate::sim::lights::parent_changed(world, e, k, on);
    }
}

/// A launch: the engine starts, the target of the last flight is forgotten.
pub(super) fn launched(world: &mut World, e: Entity, def: &ProjectileDef) {
    if def.propulsion.is_none() {
        return;
    }
    // Not every torpedo sways in the same way.
    let phase = {
        let mut rng = world.resource_mut::<Unsynced>();
        range_f32(&mut rng.0, 0.0, 100.0)
    };
    with_state(world, e, |s| {
        s.tracked = None;
        s.phase = phase;
    });
}

/// The shortest way from one angle to another.
fn turn(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

/// One tick of a flying torpedo: it turns to where its launcher points,
/// sways, and gets faster in the direction it looks.
pub(super) fn fly(world: &mut World, e: Entity, p: &Propulsion) {
    let Some((body, space, launcher)) = world.get::<Weapon>(e).and_then(|w| {
        let b = w.body?;
        Some((b.handle, b.space, w.projectile.as_ref()?.launcher))
    }) else {
        return;
    };
    let pointed = launcher
        .filter(|_| p.tracking > 0.0)
        .and_then(|l| world.get::<Weapon>(l)?.turret.as_ref())
        .filter(|t| t.user.is_some() || t.auto_operate)
        .and_then(|t| t.line)
        .map(|l| l.to);
    if let Some(l) = launcher.filter(|_| pointed.is_some()) {
        turret::with_turret(world, l, |t| {
            if let Some(line) = &mut t.line {
                line.followed = FOLLOWED;
            }
        });
    }
    let state = with_state(world, e, |s| {
        s.tracked = pointed.or(s.tracked);
        s.phase += DT;
        (s.tracked, s.phase)
    });
    let Some((tracked, phase)) = state else {
        return;
    };
    let Some((position, angle, spin, mass, speed)) =
        world.get_resource::<Physics>().and_then(|ph| {
            let b = ph.0.solver().body(body)?;
            let v = b.linear_velocity().length();
            Some((b.position(), b.angle(), b.angular_velocity(), b.mass(), v))
        })
    else {
        return;
    };
    let mut wanted = Vec::new();
    if let Some(to) = tracked {
        let at = super::to_world(world, space, position);
        let course = (to[1] - at[1]).atan2(to[0] - at[0]);
        wanted.push(angle + turn(angle, course) * (p.tracking * DT).min(1.0));
    }
    if p.oscillation > 0.0 && p.frequency > 0.0 {
        // Matches original behaviour: how much it sways.
        wanted.push(angle + (phase * TAU * p.frequency).sin() * p.oscillation * 0.005);
    }
    let torque: f32 = wanted
        .into_iter()
        // A tenth of what turns it there within a tick (`physics.md` §4.4).
        .map(|to| turn(angle + spin * DT, to) * 60.0 * 0.1 * mass)
        .sum();
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    if torque != 0.0 {
        let _ = solver.apply_torque(body, torque);
    }
    if p.acceleration > 0.0 {
        let step = p.acceleration * DT;
        let speed = if speed < p.max_speed {
            (speed + step).min(p.max_speed)
        } else {
            (speed - step).max(p.max_speed)
        };
        let _ = solver.set_linear_velocity(body, super::scale(super::dir(angle), speed));
    }
}

/// A turret with a line (`LineDrawer`): one in a thousand weapons, and asked
/// for in every frame.
#[derive(Component, Debug)]
pub struct HasLine;

/// A turret, or a gun that has to be charged: asked for in every tick by the
/// sounds.
#[derive(Component, Debug)]
pub struct TurretOrCharged;

/// Marks a new weapon with what it is, so that nobody has to look through all
/// weapons to find the few of a kind.
pub(super) fn mark(world: &mut World, e: Entity, defs: &WeaponDefs) {
    let charged = |r: &RangedWeaponDef| r.max_charge_time > 0.0;
    let mut weapon = world.entity_mut(e);
    if defs.line.is_some() {
        weapon.insert(HasLine);
    }
    if defs.turret.is_some() || defs.ranged.as_ref().is_some_and(charged) {
        weapon.insert(TurretOrCharged);
    }
}

impl Simulation {
    /// Somebody operates a turret now: control panels and tests.
    pub fn seat_gunner(&mut self, item: EntityId, user: EntityId) -> bool {
        let world = self.world_mut();
        let both = super::entity_of(world, item).zip(super::entity_of(world, user));
        let both = both.filter(|(t, _)| {
            let w = world.get::<Weapon>(*t);
            w.is_some_and(|w| w.turret.is_some())
        });
        if let Some((t, u)) = both {
            turret::take_seat(world, t, u);
        }
        both.is_some()
    }

    /// The lines that turrets show now.
    pub fn turret_lines(&self) -> Vec<LineView> {
        let world = self.world();
        let items = &world.resource::<crate::sim::EntityOrder>().items;
        let of = |e: Entity| {
            let w = world.get::<Weapon>(e)?;
            let (def, t) = (w.defs.defs.line.as_ref()?, w.turret.as_ref()?);
            let line = t.line?;
            let used = t.actively_used();
            if !shines(world, e, "ison")? || (def.hidden_unused && !used) {
                return None;
            }
            Some(LineView {
                item: super::gid(world, e)?,
                prefab: w.prefab,
                component: def.component,
                ends: [line.from, line.to],
                followed: line.followed > 0,
                gunner: t.user.filter(|_| used).and_then(|u| super::gid(world, u)),
                look: turret::active_ammo(world, e).map(|a| a.line.clone()),
            })
        };
        crate::sim::having::having::<HasLine>(world, items)
            .filter_map(of)
            .collect()
    }
}
