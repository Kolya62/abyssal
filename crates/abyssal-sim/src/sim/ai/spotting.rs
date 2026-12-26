// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a bot notices about its surroundings and itself: enemies outside,
//! low ceilings, strangers dragging it, lack of air, bleeding, pressure.
//!
//! Rules: docs/specs/ai-human.md §6.2 (spotting enemies), §8.1 (crouching),
//! §5.5 (own issues), §3 step 12 (refusing to be dragged).

use abyssal_content::characters::LimbType;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::gear;
use super::manager::Manager;
use super::objective::{Cx, Kind};
use super::rays::{self, Hulls};
use super::{conduct, hulls, items};
use crate::physics::category;
use crate::sim::characters::health::treatment::Patient;
use crate::sim::characters::{Character, Ragdoll, drag};
use crate::sim::interaction::Interactor;
use crate::sim::{EntityOrder, Physics};

// Matches original behaviour: `ai-human.md` §6.2.
const CHECK: f32 = 0.2;
const RANGE_OUTSIDE: f32 = 800.0;
const RANGE_INSIDE: f32 = 1000.0;
/// Degrees from where the head points.
const VIEW: f32 = 70.0;
// Matches original behaviour: §8.1.
const CEILING_CHECK: f32 = 1.0;
const MARGIN: f32 = 0.1;
// Matches original behaviour: §5.5.
const LINE_INTERVAL: f32 = 30.0;
const LOW_OXYGEN: f32 = 30.0;
// Matches original behaviour: §3 step 12.
const DRAG_PATIENCE: [f32; 2] = [10.0, 0.5];
const DRAG_REFUSAL: f32 = 30.0;

/// Where the character's head points (unit vector).
fn gaze(world: &World, e: Entity) -> Option<Vec2> {
    let rd = world.get::<Ragdoll>(e)?;
    let solver = world.get_resource::<Physics>()?.0.solver();
    let head = rd.limbs.iter().find(|l| l.limb_type == LimbType::Head)?;
    let a = solver.body(head.body)?.angle();
    // A character that faces left is mirrored.
    Some(Vec2::new(a.cos() * rd.dir, a.sin() * rd.dir))
}

/// The closest enemy in view around the bot (§6.2).
fn enemy_in_view(cx: &Cx<'_>) -> Option<Entity> {
    let (w, me) = (&*cx.world, cx.me());
    let range = if cx.body.sub.is_none() {
        RANGE_OUTSIDE
    } else {
        RANGE_INSIDE
    };
    let gaze = gaze(w, me)?;
    let mut best: Option<(f32, Entity)> = None;
    for &c in &w.resource::<EntityOrder>().characters {
        let fit = w
            .get::<Character>(c)
            .is_some_and(|x| x.alive && !x.removed && !x.incapacitated);
        let hidden = w
            .get::<super::targets::AiTarget>(c)
            .is_some_and(super::targets::AiTarget::is_indetectable);
        if !fit
            || hidden
            || w.get::<Ragdoll>(c).map(|r| r.sub) != Some(cx.body.sub)
            || hulls::friendly(w, me, c)
        {
            continue;
        }
        let Some(p) = items::world_pos(w, c) else {
            continue;
        };
        let to = [p[0] - cx.body.world[0], p[1] - cx.body.world[1]];
        let d = to[0].hypot(to[1]);
        if d > range || best.is_some_and(|(b, _)| d >= b) {
            continue;
        }
        let cos = (to[0] * gaze.x + to[1] * gaze.y) / d.max(f32::EPSILON);
        let elsewhere = super::enemy::latch::attached(w, c).is_some_and(|who| who != Some(me));
        if cos.clamp(-1.0, 1.0).acos().to_degrees() > VIEW || elsewhere {
            continue;
        }
        if conduct::sees(w, me, c) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

/// Looks for enemies while outside or aboard an enemy's submarine (§6.2).
pub(crate) fn look_outside(m: &Manager, cx: &mut Cx<'_>) {
    let me = cx.me();
    let hostile_ground = cx.body.sub.is_some_and(|s| {
        cx.on_player_team()
            && !conduct::is_escorted(cx.world, me)
            && !hulls::teams_friendly(
                crate::sim::info::team_of(cx.world, me),
                conduct::sub_team(cx.world, s),
            )
    });
    if cx.body.sub.is_some() {
        cx.brain.peaceful_outside = false;
    }
    if !(cx.body.sub.is_none() || hostile_ground) {
        return;
    }
    cx.brain.enemy_check -= cx.dt;
    if cx.brain.enemy_check >= 0.0 {
        return;
    }
    cx.brain.enemy_check = CHECK * cx.rand(0.75, 1.25);
    let fighting = m
        .current_objective()
        .is_some_and(|c| c.any_active(&|o| matches!(o.kind, Kind::Combat(_))));
    if fighting || cx.brain.peaceful_outside {
        return;
    }
    if let Some(e) = enemy_in_view(cx)
        && !cx.brain.spotted.contains(&e)
    {
        cx.brain.spotted.push(e);
    }
}

/// §8.1: a wall close above where the bot is going makes it crouch.
pub(crate) fn check_ceiling(cx: &mut Cx<'_>) {
    let (timer, low) = cx.brain.ceiling;
    if timer > cx.dt {
        cx.brain.ceiling.0 = timer - cx.dt;
        return;
    }
    let below = {
        let w = &*cx.world;
        let Some(rd) = w.get::<Ragdoll>(cx.me()) else {
            return;
        };
        // The collider it stands with.
        let Some(c) = rd.colliders.first() else {
            return;
        };
        let margin = if low { 2.0 * MARGIN } else { MARGIN };
        let up = c.height / 2.0 + c.radius + margin;
        let spaces = crate::sim::interaction::reach::Spaces::capture(w);
        let mut from = spaces.to_solver(cx.body.world, cx.body.sub);
        from.x += rd.target_movement.x.clamp(-1.0, 1.0);
        rays::cast(
            w,
            from,
            from + Vec2::new(0.0, up),
            category::WALL,
            Hulls::Ignored,
            None,
        )
        .is_some()
    };
    cx.brain.ceiling = (CEILING_CHECK, below);
}

/// Crouches this tick when the ceiling is low or the objective asked for
/// it.
pub(crate) fn crouch(cx: &mut Cx<'_>) {
    let low = cx.brain.ceiling.1;
    if (std::mem::take(&mut cx.brain.crouch) || low)
        && cx.body.humanoid
        && let Some(mut rd) = cx.world.get_mut::<Ragdoll>(cx.body.e)
    {
        rd.anim.crouching = true;
    }
}

/// §3 step 12: a player of another team drags the bot no longer than it
/// lets them.
pub(crate) fn refuse_dragging(cx: &mut Cx<'_>) {
    let (w, me) = (&*cx.world, cx.me());
    let holder = w.get::<Interactor>(me).and_then(|s| s.selected_by);
    let team = |e| crate::sim::info::team_of(w, e);
    let stranger = holder.filter(|&h| super::reactions::is_player(w, h) && team(h) != team(me));
    if conduct::is_escorted(w, me) || super::objectives::combat::handcuffed(w, me) {
        return;
    }
    let Some(h) = stranger else {
        cx.brain.dragged[1] -= cx.dt;
        return;
    };
    cx.brain.dragged[0] += cx.dt;
    let patience = DRAG_PATIENCE[usize::from(cx.brain.dragged[1] > 0.0)];
    if cx.brain.dragged[0] > patience {
        cx.brain.dragged = [0.0, DRAG_REFUSAL];
        drag::release(cx.world, h);
        cx.say("dialogrefusedragging", &[], 0.5, 5.0);
    }
}

/// §5.5: what a bot says about its own state.
pub(crate) fn own_issues(cx: &mut Cx<'_>) {
    use crate::sim::scripting::{Arg, SPEAK_ABOUT_ISSUES, Target, after, before};
    let me = Arg::Thing(Target::Character(cx.me()));
    let this = |_: &World| (me, Vec::new());
    if let Some(Err(_)) = before(cx.world, SPEAK_ABOUT_ISSUES, this.clone()) {
        return;
    }
    say_own_issues(cx);
    after(cx.world, SPEAK_ABOUT_ISSUES, Arg::Nil, this);
}

fn say_own_issues(cx: &mut Cx<'_>) {
    if !cx.speaks() {
        return;
    }
    let me = cx.me();
    let Some((air, bleeding)) = Patient::read(cx.world, me).map(|p| (p.oxygen(), p.bleeds_badly()))
    else {
        return;
    };
    let mut lines: Vec<&str> = Vec::new();
    if air < LOW_OXYGEN {
        lines.push("DialogLowOxygen");
    }
    if bleeding && !super::objectives::rescue::is_medic(cx.world, me) {
        lines.push("DialogBleeding");
    }
    let lethal = cx
        .body
        .hull
        .and_then(|h| cx.world.get::<crate::sim::water::HullState>(h))
        .is_none_or(|h| h.lethal > 0.0);
    let gear = gear::Air::read(cx.world, me);
    if lethal && !gear.protected {
        if gear.protection > 0.0 {
            lines.push("DialogInsufficientPressureProtection");
        } else if cx.body.hull.is_some() {
            lines.push("DialogPressure");
        }
    }
    for l in lines {
        let delay = cx.rand(0.5, 2.0);
        cx.say(l, &[], delay, LINE_INTERVAL);
    }
}
