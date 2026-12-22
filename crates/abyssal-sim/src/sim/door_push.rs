// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What stands in a closing doorway: characters are pushed out, another
//! submarine keeps the door open.
//!
//! Rules: `docs/specs/doors.md` §9 and §10.

use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::characters::{Character, CharacterEvent, CharacterEvents, Ragdoll};
use super::docking::DockedSubs;
use super::doors::DoorState;
use super::interaction::reach::Spaces;
use super::water::{GapState, HullState};
use super::weapons::{MAX_VELOCITY, attack::capped_impulse};
use super::{EntityOrder, LocalRect, Physics, SubIndex};

// Matches original behaviour: doors.md §1.2.
const THRESHOLD: f32 = 0.9;
const IMPULSE: f32 = 2.0;
const IMPULSE_ALONG: f32 = 1.0;
const STUN: f32 = 0.2;
const STUN_AFTER_REPAIR: f32 = 1.0;
const SOUND_COOLDOWN: f32 = 0.5;
const TELEPORT: [f32; 2] = [1.2, 2.0];

/// The part of the doorway the leaf covers, in the door's body space (m).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Leaf {
    /// Hatch: the push axis is Y.
    horizontal: bool,
    /// Centre of the item.
    centre: Vec2,
    /// Left and top edge.
    corner: Vec2,
    /// Width and height.
    size: Vec2,
    /// The door's target is "open".
    open: bool,
}

/// What happens to one body.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Push {
    /// Moved here first.
    teleport: Option<Vec2>,
    /// Pushed with this (N·s).
    impulse: Option<Vec2>,
}

fn sign(v: f32) -> f32 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

impl Leaf {
    /// The side of the door (−1, 0, 1) a point is on.
    fn side(&self, p: Vec2) -> f32 {
        sign(if self.horizontal {
            p.y - self.centre.y
        } else {
            p.x - self.centre.x
        })
    }

    /// The push of a body at `p` whose character is on side `dir`.
    fn push(&self, p: Vec2, dir: f32) -> Option<Push> {
        let (along, start, length, across, thickness) = if self.horizontal {
            (
                p.x,
                self.corner.x,
                self.size.x,
                p.y - self.centre.y,
                self.size.y,
            )
        } else {
            let bottom = self.corner.y - self.size.y;
            (p.y, bottom, self.size.y, p.x - self.centre.x, self.size.x)
        };
        if !p.is_valid() || along < start || along > start + length {
            return None;
        }
        let wrong_side = sign(across) != dir;
        let across = if wrong_side {
            dir * TELEPORT[usize::from(self.horizontal)] * thickness
        } else {
            across
        };
        let teleport = wrong_side.then(|| {
            if self.horizontal {
                Vec2::new(p.x, self.centre.y + across)
            } else {
                Vec2::new(self.centre.x + across, p.y)
            }
        });
        let along = if self.open { 0.0 } else { IMPULSE_ALONG };
        let impulse = (across.abs() <= thickness * 0.5).then(|| {
            if self.horizontal {
                Vec2::new(along, dir * IMPULSE)
            } else {
                Vec2::new(dir * IMPULSE, -along)
            }
        });
        Some(Push { teleport, impulse })
    }
}

/// While closing (§4.1 step 5): pushes characters below the threshold and
/// reopens for another submarine.
pub(crate) fn while_closing(world: &mut World, e: Entity) {
    if world
        .get::<DoorState>(e)
        .is_some_and(|d| d.amount < THRESHOLD)
    {
        push_characters(world, e);
    }
    if other_sub_in_doorway(world, e)
        && let Some(mut d) = world.get_mut::<DoorState>(e)
    {
        d.open = true;
    }
}

/// Pushes every character out of the closed part of the doorway (§9).
pub(crate) fn push_characters(world: &mut World, e: Entity) {
    let Some(sub) = world.get::<SubIndex>(e).map(|s| s.0) else {
        return;
    };
    let Some(rect) = world.get::<LocalRect>(e).map(|r| r.0) else {
        return;
    };
    let Some(d) = world.get::<DoorState>(e) else {
        return;
    };
    let (closed, stuns) = (1.0 - d.amount, d.since_broken > STUN_AFTER_REPAIR);
    let mut sound = d.damage_sound_cooldown <= 0.0;
    let (w, h) = if d.horizontal {
        (rect.w as f32 * closed, d.leaf[1])
    } else {
        (d.leaf[0], rect.h as f32 * closed)
    };
    let spaces = Spaces::capture(world);
    let origin = spaces.origin(sub);
    let at = |x: f32, y: f32| spaces.to_solver([origin[0] + x, origin[1] + y], Some(sub));
    let c = rect.center();
    let scale = at(1.0, 0.0).x - at(0.0, 0.0).x;
    let leaf = Leaf {
        horizontal: d.horizontal,
        centre: at(c[0], c[1]),
        corner: at(rect.x as f32, rect.y as f32),
        size: Vec2::new(w * scale, h * scale),
        open: d.open,
    };
    if !leaf.centre.is_valid() {
        return;
    }
    let mut played = false;
    let characters = world.resource::<EntityOrder>().characters.clone();
    for who in characters {
        // Bodies of other spaces never meet this door.
        let Some(rd) = world.get::<Ragdoll>(who).filter(|rd| rd.sub == Some(sub)) else {
            continue;
        };
        if world
            .get::<Character>(who)
            .is_none_or(|c| c.removed || !c.enabled)
            || super::interaction::act::attached_to_controller(world, who)
        {
            continue;
        }
        let limbs: Vec<BodyHandle> = rd
            .limbs
            .iter()
            .filter(|l| !l.severed)
            .map(|l| l.body)
            .collect();
        let Some(collider) = rd.collider().map(|c| c.body) else {
            continue;
        };
        let mut hit = false;
        let mut hit_at = None;
        {
            let solver = world.resource_mut::<Physics>().into_inner().0.solver_mut();
            let Some(own) = solver.body(collider).map(|b| b.position()) else {
                continue;
            };
            if !own.is_valid() {
                continue;
            }
            let dir = leaf.side(own);
            for (body, is_limb) in limbs
                .into_iter()
                .map(|b| (b, true))
                .chain([(collider, false)])
            {
                let Some((p, angle)) = solver.body(body).map(|b| (b.position(), b.angle())) else {
                    continue;
                };
                let Some(push) = leaf.push(p, dir) else {
                    continue;
                };
                if let Some(to) = push.teleport {
                    let _ = solver.set_transform_ignore_contacts(body, to, angle);
                }
                if let Some(impulse) = push.impulse {
                    let centre = push.teleport.unwrap_or(p);
                    capped_impulse(solver, body, impulse, centre, MAX_VELOCITY);
                    hit = true;
                    if is_limb && hit_at.is_none() {
                        hit_at = Some(centre);
                    }
                }
            }
        }
        if let Some(p) = hit_at.filter(|_| sound) {
            sound = false;
            played = true;
            let point = spaces.to_world(p, Some(sub));
            if let Some(id) = world.get::<Character>(who).map(|c| c.id)
                && let Some(mut events) = world.get_resource_mut::<CharacterEvents>()
            {
                events.0.push(CharacterEvent::PushedByDoor {
                    character: id,
                    point,
                });
            }
        }
        if hit && stuns {
            let changed = world
                .get_mut::<Character>(who)
                .is_some_and(|mut c| c.set_stun(STUN, false, super::clock::STEP as f32));
            if changed {
                reset_pull_joints(world, who);
            }
        }
    }
    if played && let Some(mut d) = world.get_mut::<DoorState>(e) {
        d.damage_sound_cooldown = SOUND_COOLDOWN;
    }
}

/// Stunned bodies go limp: their pull joints let go.
fn reset_pull_joints(world: &mut World, who: Entity) {
    world.resource_scope(|world, mut physics: bevy_ecs::prelude::Mut<'_, Physics>| {
        if let Some(rd) = world.get::<Ragdoll>(who) {
            rd.reset_pull_joints(physics.0.solver_mut());
        }
    });
}

/// Another submarine's hull lies in the closed part of an outer doorway
/// (§10).
fn other_sub_in_doorway(world: &World, e: Entity) -> bool {
    let (Some(d), Some(rect), Some(sub)) = (
        world.get::<DoorState>(e),
        world.get::<LocalRect>(e).map(|r| r.0),
        world.get::<SubIndex>(e).map(|s| s.0),
    ) else {
        return false;
    };
    if d.gap
        .and_then(|g| world.get::<GapState>(g))
        .is_some_and(GapState::is_room_to_room)
    {
        return false;
    }
    let spaces = Spaces::capture(world);
    if spaces.world.len() < 2 {
        return false;
    }
    let docked: Vec<usize> = world
        .get_resource::<DockedSubs>()
        .map(|d| d.docked_to(sub).to_vec())
        .unwrap_or_default();
    let closed = 1.0 - d.amount;
    let (w, h) = if d.horizontal {
        ((rect.w as f32 * closed).trunc(), rect.h as f32)
    } else {
        (rect.w as f32, (rect.h as f32 * closed).trunc())
    };
    let o = spaces.origin(sub);
    let (left, top) = (o[0] + rect.x as f32, o[1] + rect.y as f32);
    world.resource::<EntityOrder>().hulls.iter().any(|&h2| {
        let Some(hull) = world.get::<HullState>(h2) else {
            return false;
        };
        if hull.sub == sub || docked.contains(&hull.sub) {
            return false;
        }
        let o = spaces.origin(hull.sub);
        let (x, y) = (o[0] + hull.rect.x as f32, o[1] + hull.rect.y as f32);
        // Touching edges count.
        x <= left + w
            && left <= x + hull.rect.w as f32
            && y >= top - h
            && top >= y - hull.rect.h as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door(open: bool) -> Leaf {
        Leaf {
            horizontal: false,
            centre: Vec2::new(1.0, 1.0),
            corner: Vec2::new(0.8, 2.0),
            size: Vec2::new(0.2, 1.0),
            open,
        }
    }

    #[test]
    fn a_body_in_the_leaf_is_pushed_to_its_characters_side() {
        let leaf = door(false);
        let p = leaf.push(Vec2::new(1.05, 1.5), 1.0).expect("in range");
        assert_eq!(p.teleport, None);
        assert_eq!(p.impulse, Some(Vec2::new(2.0, -1.0)));
        // Interrupted while closing: nothing along the door.
        let p = door(true).push(Vec2::new(0.95, 1.5), -1.0).expect("range");
        assert_eq!(p.impulse, Some(Vec2::new(-2.0, 0.0)));
    }

    #[test]
    fn below_the_leaf_and_beside_it_nothing_happens() {
        let leaf = door(false);
        // The leaf comes from the top edge: 2.0 down to 1.0.
        assert_eq!(leaf.push(Vec2::new(1.0, 0.9), 1.0), None);
        let beside = leaf.push(Vec2::new(1.2, 1.5), 1.0).expect("height fits");
        assert_eq!((beside.teleport, beside.impulse), (None, None));
    }

    #[test]
    fn a_limb_on_the_wrong_side_is_moved_across() {
        let p = door(false).push(Vec2::new(0.9, 1.5), 1.0).expect("range");
        let to = p.teleport.expect("moved");
        assert!((to.x - 1.24).abs() < 1e-6 && to.y == 1.5);
        // 1.2 leaf widths away is out of the leaf: no push.
        assert_eq!(p.impulse, None);
    }

    #[test]
    fn hatches_push_up_and_down() {
        let leaf = Leaf {
            horizontal: true,
            centre: Vec2::new(1.0, 1.0),
            corner: Vec2::new(0.0, 1.1),
            size: Vec2::new(1.0, 0.2),
            open: false,
        };
        let p = leaf.push(Vec2::new(0.5, 0.95), -1.0).expect("range");
        assert_eq!(p.impulse, Some(Vec2::new(1.0, -2.0)));
        assert_eq!(leaf.push(Vec2::new(1.5, 0.95), -1.0), None);
    }
}
