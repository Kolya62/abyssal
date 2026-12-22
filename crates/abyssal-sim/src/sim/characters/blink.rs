// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Limbs that blink: eyelids, eyes that look about, teeth that snap shut.
//! A blink turns the limb's body and can move its sprite's origin.
//!
//! Rules: `docs/specs/animation.md` §3.8.1.

use abyssal_content::characters::{BlinkParams, LimbParams};
use abyssal_physics::World as Solver;
use bevy_ecs::prelude::{Entity, World};

use super::anim::rotate;
use super::ragdoll::{Ragdoll, pose};
use crate::EntityId;
use crate::sim::Simulation;

/// Where a limb is in its blink.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Blink {
    /// Seconds until the pause after the blink is over: counts down from
    /// the frequency to −(time out + hold time).
    pub timer: f32,
    /// Seconds: above 0 it closes, then it holds, then it opens.
    pub phase: f32,
    /// The phase stands still (the sleeping boss).
    pub frozen: bool,
    /// The timer stands still (a creature that plays dead).
    pub paused: bool,
    /// The sprite's origin (0…1) a blink left behind.
    pub origin: Option<[f32; 2]>,
}

/// How far a blink turns the limb: target angle (rad, before the facing) and
/// share of the force.
fn step(b: &mut Blink, p: &BlinkParams, dt: f32) -> (f32, f32) {
    let after = p.duration_out + p.hold_time;
    if b.timer <= -after {
        if !b.frozen {
            b.phase = p.duration_in;
        }
        return (p.rotation_out, 1.0);
    }
    if !b.frozen {
        b.phase -= dt;
    }
    // The original's inverse lerp gives 0 for an empty range.
    let share = |t: f32, of: f32| {
        let v = t / of;
        if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
    };
    let between = |a: [f32; 2], b: [f32; 2], t: f32| [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
    if b.phase > 0.0 {
        let t = p.transition_in.at(1.0 - share(b.phase, p.duration_in));
        if let Some([shut, open]) = p.texture_offsets {
            b.origin = Some(between(open, shut, t));
        }
        (p.rotation_in, t)
    } else if b.phase.abs() < p.hold_time {
        (p.rotation_in, 1.0)
    } else {
        let t = p
            .transition_out
            .at(share(-b.phase - p.hold_time, p.duration_out));
        if let Some([shut, open]) = p.texture_offsets {
            b.origin = Some(between(shut, open, t));
        }
        (p.rotation_out, t)
    }
}

/// The parameters of limb `id`; the list is nearly always in that order.
pub(super) fn params(limbs: &[LimbParams], id: usize) -> Option<&LimbParams> {
    let is = |p: &&LimbParams| p.id as usize == id;
    let at_place = limbs.get(id).filter(is);
    at_place.or_else(|| limbs.iter().find(is))
}

/// The blinks of a character's limbs in its controller's tick, relative to
/// the main limb.
pub(super) fn animate(solver: &mut Solver, rd: &mut Ragdoll, dt: f32) {
    if rd.params.limbs.iter().all(|p| p.blink_frequency <= 0.0) {
        return;
    }
    let Some(main) = rd.main_limb() else { return };
    let main_angle = pose(solver, rd.limbs[main].body).angle;
    for i in 0..rd.limbs.len() {
        let l = &rd.limbs[i];
        if l.severed {
            continue;
        }
        let Some(p) = params(&rd.params.limbs, l.id).filter(|p| p.blink_frequency > 0.0) else {
            continue;
        };
        if p.blink.only_in_water && !l.in_water {
            continue;
        }
        let mut state = l.blink;
        let (angle, share) = step(&mut state, &p.blink, dt);
        let target = main_angle + angle.to_radians() * rd.dir;
        let force = l.mass * p.blink.force * share;
        let body = l.body;
        rd.limbs[i].blink = state;
        rotate(solver, body, target, force, true);
    }
}

/// The blink timer of a limb of a living character (`ragdoll.md` §3.3
/// step 4).
pub(super) fn tick(b: &mut Blink, p: &LimbParams, dt: f32) {
    if p.blink_frequency <= 0.0 || b.paused {
        return;
    }
    if b.timer > -(p.blink.duration_out + p.blink.hold_time) {
        b.timer -= dt;
    } else {
        b.timer = p.blink_frequency;
    }
}

/// An attack makes limbs blink (`ai-enemy.md` §4.1 `blink`): those it
/// pushes, else its own.
pub(crate) fn on_attack(world: &mut World, e: Entity, own: usize, pushed: &[i32]) {
    let Some(mut rd) = world.get_mut::<Ragdoll>(e) else {
        return;
    };
    let which: Vec<usize> = if pushed.is_empty() {
        vec![own]
    } else {
        let pushed = pushed.iter().filter_map(|&i| usize::try_from(i).ok());
        pushed.collect()
    };
    for i in which {
        let end = params(&rd.params.limbs, i).map(|p| -(p.blink.duration_out + p.blink.hold_time));
        if let (Some(l), Some(end)) = (rd.limbs.get_mut(i), end)
            && !l.severed
        {
            l.blink.timer = end;
        }
    }
}

/// A creature begins or ends playing dead: its limbs stop blinking.
pub(crate) fn pause(world: &mut World, e: Entity, paused: bool) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        for l in &mut rd.limbs {
            l.blink.paused = paused;
        }
    }
}

impl Simulation {
    /// Keeps a creature's blinking limbs shut, or lets them blink again
    /// (`missions.md` §7.14: the boss asleep).
    pub fn keep_eyes_shut(&mut self, id: EntityId, shut: bool) {
        let Some(e) = crate::sim::ai::items::entity_of(self.world(), id) else {
            return;
        };
        let Some(mut rd) = self.world_mut().get_mut::<Ragdoll>(e) else {
            return;
        };
        for i in 0..rd.limbs.len() {
            let id = rd.limbs[i].id;
            let Some(hold) = params(&rd.params.limbs, id)
                .filter(|p| p.blink_frequency > 0.0)
                .map(|p| p.blink.hold_time)
            else {
                continue;
            };
            let b = &mut rd.limbs[i].blink;
            b.frozen = shut;
            if shut {
                b.phase = -hold;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::characters::Easing;

    fn lid() -> BlinkParams {
        BlinkParams {
            duration_in: 0.5,
            duration_out: 1.0,
            hold_time: 0.25,
            rotation_in: -90.0,
            rotation_out: 0.0,
            force: 50.0,
            only_in_water: false,
            texture_offsets: Some([[0.5, 0.2], [0.5, 0.7]]),
            transition_in: Easing::Linear,
            transition_out: Easing::Linear,
        }
    }

    /// Closing, holding, opening, and the pause at the end that starts the
    /// next blink.
    #[test]
    fn a_blink_goes_through_its_phases() {
        let p = lid();
        let mut b = Blink {
            timer: 2.0,
            phase: 0.5,
            ..Blink::default()
        };
        assert_eq!(step(&mut b, &p, 0.25), (-90.0, 0.5));
        let origin = b.origin.unwrap();
        assert!((origin[1] - 0.45).abs() < 1e-6, "half shut: {origin:?}");
        assert_eq!(step(&mut b, &p, 0.375), (-90.0, 1.0), "held");
        let (angle, share) = step(&mut b, &p, 0.625);
        assert_eq!((angle, share), (0.0, 0.5), "half open");
        b.timer = -1.25;
        assert_eq!(step(&mut b, &p, 0.1), (0.0, 1.0));
        assert_eq!(b.phase, 0.5, "ready for the next one");
    }

    /// Frozen at the end of the hold time the lid stays shut.
    #[test]
    fn a_frozen_lid_stays_shut() {
        let p = lid();
        let mut b = Blink {
            timer: 2.0,
            phase: -p.hold_time,
            frozen: true,
            ..Blink::default()
        };
        for _ in 0..100 {
            step(&mut b, &p, 0.1);
        }
        assert_eq!(b.phase, -0.25);
        assert_eq!(b.origin, Some([0.5, 0.2]));
    }
}
