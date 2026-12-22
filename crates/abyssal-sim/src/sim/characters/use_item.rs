// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Using an item with both hands at a world position (the hands reach for
//! it, optionally walking there first), and stopping that pose. Callers:
//! the repair fix animation (`repair.md` §3 step 7.1, §7.7); the reach for
//! an item that is being picked up or has been opened ([`Reach`]).
//! Rules: `docs/specs/animation.md` §12.1.

use abyssal_content::characters::LimbType;
use abyssal_physics::{Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::anim::{self, AnimState};
use super::{Character, Ragdoll};
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::interaction::reach::{self, Spaces};
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::{GameId, Physics};

// Matches original behaviour: the use-item timer and the reach clamp
// (`animation.md` §12.1, §17).
const USE_ITEM_TIMER: f32 = 0.05;
const REACH: f32 = 0.9;
/// Hand motion of a timed pick (px per 10 s).
const PICK_MOTION: f32 = 100.0;

/// The hands' target of this tick, set by the interaction stage and carried
/// out by the animation (§12.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    /// Where the hands go (world px).
    pub hands: [f32; 2],
    /// Extra motion of the hands (px).
    pub motion: [f32; 2],
    /// The character may walk on.
    pub allow_movement: bool,
    /// A timed pick; else an opened item, which waits while climbing or
    /// reviving somebody.
    pub picking: bool,
    /// The hands' target in the character's space (m).
    pub target: Vec2,
}

/// §12.1 last item: who picks something for a while reaches for it, and who
/// has opened a cabinet holds on to it.
pub(crate) fn plan_reach(world: &mut World, character: Entity, spaces: &Spaces) {
    let reach = wanted_reach(world, character, spaces);
    if let Some(mut rd) = world.get_mut::<Ragdoll>(character)
        && rd.anim.reach != reach
    {
        rd.anim.reach = reach;
    }
}

fn wanted_reach(world: &World, character: Entity, spaces: &Spaces) -> Option<Reach> {
    let st = world.get::<Interactor>(character)?;
    let rd = world.get::<Ragdoll>(character)?;
    let picking = st.picking;
    let item = picking.map(|p| p.item).or(st.selected)?;
    let interact = world.get::<ItemInteract>(item)?;
    let id = world.get::<GameId>(item)?.0;
    let physics = &world.get_resource::<Physics>()?.0;
    let loose = physics
        .body(id)
        .and_then(|b| physics.solver().body(b))
        .is_some_and(|b| b.is_enabled());
    let grabs = interact.def.grab_when_selected && !loose;
    let climbing = rd.anim.state.climbing();
    let input = world.get::<Character>(character)?.input.unwrap_or_default();
    let tries_to_move =
        input.left || input.right || ((rd.in_water || climbing) && (input.up || input.down));
    if picking.is_none()
        && (!grabs
            || tries_to_move
            || reach::parent_inventory(world, item).is_some()
            || world
                .get::<crate::sim::repair::ItemRepair>(item)
                .is_some_and(|r| r.units.iter().any(|u| u.fixer == Some(character))))
    {
        return None;
    }
    let geo = reach::item_geo(world, item, spaces)?;
    let mut hands = geo.position;
    if grabs {
        // Half an arm below the middle, not below the bottom edge.
        let arm = rd.anim.lengths.upper_arm + rd.anim.lengths.forearm;
        hands[1] = (hands[1] - arm / DISPLAY_TO_SIM / 2.0).max(geo.rect.top - geo.rect.height);
    }
    let motion = picking.map_or(0.0, |p| PICK_MOTION * ((p.elapsed / 10.0) % 0.1));
    let offset = spaces.position(rd.sub);
    Some(Reach {
        hands,
        motion: [0.0, motion],
        allow_movement: picking.is_some() && !climbing && (!grabs || tries_to_move),
        picking: picking.is_some(),
        target: Vec2::new(
            (hands[0] - offset[0]) * DISPLAY_TO_SIM,
            (hands[1] - offset[1]) * DISPLAY_TO_SIM,
        ),
    })
}

/// `UpdateUseItem` (§12.1): starts (or keeps) the UsingItem state, pulls
/// both hands to `hand_pos` (world display units) plus `hand_move` (px),
/// clamped to 0.9 × the arm length from the shoulder, and crouches to reach
/// low targets. Without `allow_movement` the character stops, faces the
/// target and walks toward it while it is out of reach.
pub(crate) fn update_use_item(
    world: &mut World,
    character: Entity,
    allow_movement: bool,
    hand_pos: [f32; 2],
    hand_move: [f32; 2],
) {
    let Some(ch) = world.get::<Character>(character).cloned() else {
        return;
    };
    let spaces = Spaces::capture(world);
    world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
        let Some(mut rd) = world.get_mut::<Ragdoll>(character) else {
            return;
        };
        let rd = &mut *rd;
        let offset = spaces.position(rd.sub);
        let target = Vec2::new(
            (hand_pos[0] - offset[0]) * DISPLAY_TO_SIM,
            (hand_pos[1] - offset[1]) * DISPLAY_TO_SIM,
        );
        use_pose(
            physics.0.solver_mut(),
            &ch,
            rd,
            allow_movement,
            target,
            hand_move,
        );
    });
}

/// [`update_use_item`] for a target in the character's space (m).
pub(super) fn use_pose(
    solver: &mut Solver,
    ch: &Character,
    rd: &mut Ragdoll,
    allow_movement: bool,
    target: Vec2,
    hand_move: [f32; 2],
) {
    rd.anim.use_item_timer = USE_ITEM_TIMER;
    rd.anim.state = match rd.anim.state {
        AnimState::Climbing | AnimState::UsingItemWhileClimbing => {
            AnimState::UsingItemWhileClimbing
        }
        _ => AnimState::UsingItem,
    };
    let arm = rd.anim.lengths.upper_arm + rd.anim.lengths.forearm;
    let collider = rd.collider_pose(solver).map(|p| p.position);
    if !allow_movement && let Some(c) = collider {
        rd.target_movement = Vec2::ZERO;
        let dx = target.x - c.x;
        if dx != 0.0 {
            rd.anim.target_dir = dx.signum();
        }
        let far = if rd.in_water {
            (target - c).length()
        } else {
            dx.abs()
        };
        if far > arm {
            let speed =
                rd.anim.current_speed(ch.humanoid, rd, false) * rd.anim.speed_multiplier.max(1.0);
            let v = if rd.in_water {
                let d = target - c;
                let l = d.length();
                if l > 0.0 {
                    Vec2::new(d.x / l * speed, d.y / l * speed)
                } else {
                    Vec2::ZERO
                }
            } else {
                Vec2::new(dx.signum() * speed, 0.0)
            };
            anim::write_target_movement(rd, v);
        }
    }
    if !ch.alive || ch.stun > 0.0 || ch.ragdolled || ch.incapacitated {
        return;
    }
    let shoulder = crate::sim::weapons::hold::shoulder(rd, solver, true)
        .or_else(|| crate::sim::weapons::hold::shoulder(rd, solver, false))
        .or_else(|| {
            rd.main_limb()
                .and_then(|m| solver.body(rd.limbs[m].body).map(|b| b.position()))
        });
    let Some(shoulder) = shoulder else {
        return;
    };
    let reach = REACH * arm;
    let clamp = |p: Vec2| {
        let d = p - shoulder;
        let l = d.length();
        if l > reach && l > 0.0 {
            shoulder + Vec2::new(d.x / l * reach, d.y / l * reach)
        } else {
            p
        }
    };
    let hand = clamp(
        clamp(target) + Vec2::new(hand_move[0] * DISPLAY_TO_SIM, hand_move[1] * DISPLAY_TO_SIM),
    );
    if rd.anim.disabled.len() != rd.limbs.len() {
        rd.anim.clear_disabled(rd.limbs.len());
    }
    for t in [LimbType::RightHand, LimbType::LeftHand] {
        let Some(i) = rd.limb_of_type(t) else {
            continue;
        };
        rd.anim.disabled[i] = true;
        anim::set_pull_target(solver, &rd.limbs[i], hand);
    }
    // Reaching low: crouch when the item (not the hand, which cannot get
    // there) is more than an arm below the standing height; set
    // directly, not through input.
    if !rd.in_water
        && let Some(c) = collider
    {
        let drop = if rd.active_collider == 1 {
            rd.anim.crouch_drop()
        } else {
            0.0
        };
        if c.y + drop - target.y > arm {
            rd.anim.crouching = true;
        }
    }
}

/// Stops the item-use pose (`repair.md` §7.7): the UsingItem state ends
/// and the hands are released to the stance code.
pub(crate) fn stop_use_item(world: &mut World, character: Entity) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(character) {
        rd.anim.use_item_timer = 0.0;
        rd.anim.state = match rd.anim.state {
            AnimState::UsingItemWhileClimbing => AnimState::Climbing,
            AnimState::UsingItem => AnimState::None,
            s => s,
        };
    }
}
