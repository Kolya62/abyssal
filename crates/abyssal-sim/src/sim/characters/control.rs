// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The body-related steps of the character update and the dispatch to the
//! animation controllers.
//!
//! Rules: docs/specs/ragdoll.md §9.1 (predicates), §9.3 (ragdolling
//! decision), §10 (simple physics switching), §13 (body steps of the
//! character update); docs/specs/animation.md §4 (control: input → target
//! movement) and §2 (which controller runs where).

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource};

use super::Character;
use super::DISPLAY_TO_SIM;
use super::anim::player_control;
use super::env::Env;
use super::ragdoll::{Ragdoll, velocity};
use super::update::Cx;

/// The health steps of the character update (`ragdoll.md` §13 steps 14–17);
/// returns false when the character has no health container.
pub(crate) type HealthHook<'a> =
    dyn FnMut(&mut abyssal_physics::World, &mut Character, &mut Ragdoll) -> bool + 'a;

/// Session settings the character update reads.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct CharacterSession {
    /// Where the simple-physics distance is measured from (the closest
    /// player, the controlled character or the camera, `ragdoll.md` §10).
    /// `None`: nothing is simplified.
    pub simple_physics_reference: Option<[f32; 2]>,
    /// A multiplayer session: frozen characters stay frozen (single player
    /// clears the flag every tick, §13 step 12).
    pub multiplayer: bool,
}

/// §13 body steps for one character, then the AI part's simple-physics
/// switching (step 22).
pub(crate) fn update_character(
    solver: &mut abyssal_physics::World,
    env: &Env,
    session: CharacterSession,
    dt: f32,
    ch: &mut Character,
    rd: &mut Ragdoll,
    health: &mut HealthHook<'_>,
) {
    let reference = session.simple_physics_reference;
    // 2. Knockback cooldown (no clamp).
    ch.knockback_cooldown -= dt;
    // 5. Disabled.
    if !ch.enabled || ch.removed {
        return;
    }
    // 8. Character-level hull at its world position.
    let world = rd.collider_pose(solver).map(|c| {
        let o = env.sub_position(rd.sub);
        [c.position.x * 100.0 + o[0], c.position.y * 100.0 + o[1]]
    });
    if let Some(p) = world {
        let current = ch.hull.and_then(|h| env.hull(h));
        ch.hull = env.find_hull(p, current).map(|h| env.hulls[h].entity);
    }
    let offset = env.sub_position(rd.sub);
    shared_part(solver, session.multiplayer, dt, offset, ch, rd, health);
    // 22. AI part: simple physics.
    let really_stunned = ch.stun > 0.0;
    if !ch.alive || ch.incapacitated || really_stunned {
        rd.set_simple_physics(solver, false);
        return;
    }
    let (Some(r), Some(p)) = (reference, world) else {
        return;
    };
    let limit = if ch.hull.is_some() {
        ch.simple_physics_indoors
    } else {
        ch.simple_physics_outdoors
    };
    let d = (p[0] - r[0]).hypot(p[1] - r[1]);
    if !rd.simple_physics && d > limit {
        rd.set_simple_physics(solver, true);
    } else if rd.simple_physics && d < 0.9 * limit {
        rd.set_simple_physics(solver, false);
    }
}

/// §13 steps 11–20. `offset`: the submarine's position (px) of the
/// character's space.
fn shared_part(
    solver: &mut abyssal_physics::World,
    multiplayer: bool,
    dt: f32,
    offset: [f32; 2],
    ch: &mut Character,
    rd: &mut Ragdoll,
    health: &mut HealthHook<'_>,
) {
    // 11. Dead.
    if !ch.alive {
        return;
    }
    // 12. Single player clears the frozen flag.
    if !multiplayer {
        rd.set_frozen(solver, false, dt);
    }
    // 13. Impact-damage timer.
    ch.impact_damage_timer -= dt;
    // 14–17. Pressure, oxygen and the health update (`character-health.md`
    // §7.1 steps 4–9). Without a health container the stun affliction only
    // decays by 1 per second (§10.2).
    if !health(solver, ch, rd) && ch.stun > 0.0 {
        let next = (ch.stun - dt).max(0.0);
        if ch.set_stun(next, true, dt) {
            rd.reset_pull_joints(solver);
        }
    }
    if !ch.alive {
        return;
    }
    // 18. Incapacitated.
    if ch.incapacitated {
        let s = ch.stun.max(5.0);
        if ch.set_stun(s, false, dt) {
            rd.reset_pull_joints(solver);
        }
        rd.reset_pull_joints(solver);
        return;
    }
    // 19. Ragdolling decision.
    match ch.input {
        Some(input) => controlled_ragdolling(solver, dt, ch, rd, input.ragdoll),
        None => {
            // Not controlled: the ragdoll input, which AI must request every
            // tick.
            ch.ragdolled = ch.ragdoll_input;
            if ch.ragdolled {
                ch.ragdoll_input = false;
            }
        }
    }
    if ch.ragdolled || !ch.can_move(rd) {
        if ch.humanoid {
            rd.anim.crouching = false;
        }
        if ch.ragdolled {
            rd.ignore_platforms = true;
        }
        rd.reset_pull_joints(solver);
        return;
    }
    // A bot has no crouch key: reaching low (§12.1) crouches it again after
    // this, tick by tick.
    if ch.humanoid && ch.input.is_none() {
        rd.anim.crouching =
            rd.anim.forced == Some(abyssal_content::characters::AnimationType::Crouch);
    }
    // 20. Control (`animation.md` §4).
    if let Some(input) = ch.input {
        if ch.net_remote {
            // Client-remote (`net-character-control.md` §2, §6): the movement and facing were
            // applied from the network, so do not re-derive them from keys here; only the crouch
            // flag follows the sent key, matching the original's networked humanoid.
            if ch.humanoid {
                rd.anim.crouching = input.crouch
                    || rd.anim.forced == Some(abyssal_content::characters::AnimationType::Crouch);
            }
        } else {
            let cursor = ch.cursor.map(|c| {
                Vec2::new(
                    (c[0] - offset[0]) * DISPLAY_TO_SIM,
                    (c[1] - offset[1]) * DISPLAY_TO_SIM,
                )
            });
            let x = rd.collider_pose(solver).map_or(0.0, |p| p.position.x);
            player_control(ch, rd, input, cursor, x);
        }
    }
    rd.ignore_platforms = rd.target_movement.y < -0.1 || rd.anim.state.climbing();
}

/// The controlled character's ragdolling decision (`ragdoll.md` §9.3).
fn controlled_ragdolling(
    solver: &abyssal_physics::World,
    dt: f32,
    ch: &mut Character,
    rd: &Ragdoll,
    wanted: bool,
) {
    let cv = rd
        .collider()
        .map_or(Vec2::ZERO, |c| velocity(solver, c.body));
    let mv = rd
        .main_limb()
        .map_or(Vec2::ZERO, |m| velocity(solver, rd.limbs[m].body));
    let too_fast =
        cv.length_squared() > 64.0 || mv.length_squared() > 64.0 || (!rd.in_water && cv.y < -5.0);
    if ch.ragdoll_lock > 0.0 {
        ch.ragdoll_lock -= dt;
    } else if !too_fast {
        if wanted != ch.ragdolled {
            ch.ragdoll_lock = 0.2;
        }
        ch.ragdolled = wanted;
    }
    ch.ragdoll_input = ch.ragdolled;
}

/// One controller update (first pass of `TickSet::Animation`, §2): the
/// humanoid or the fish controller, with the character this one holds
/// (`cpr-and-dragging.md` §3, `animation.md` §16.8).
pub(crate) fn controller(
    cx: &mut Cx<'_>,
    me: Entity,
    ch: &mut Character,
    rd: &mut Ragdoll,
    held: Option<&mut super::drag::Held<'_>>,
    out: &mut super::drag::PassResult,
) {
    rd.anim.no_running = (rd.anim.no_running - cx.dt).max(0.0);
    rd.anim.update_swaps();
    if ch.humanoid {
        super::humanoid::update(cx, me, ch, rd, held, out);
    } else {
        super::fish::update(cx, ch, rd, held.is_some());
        if let Some(h) = held
            && ch.enabled
            && !ch.removed
        {
            super::drag::fish_step(cx, me, ch, rd, h, out);
        }
    }
}

/// Entities of characters in update order.
pub(crate) fn order(world: &bevy_ecs::world::World) -> Vec<Entity> {
    world
        .get_resource::<crate::sim::EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default()
}
