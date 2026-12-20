// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `Controller` component's character side: select, pick (buttons,
//! switches), the per-tick update with its user (release, walking to the
//! user position, pose), use and secondary use (focus target, view target,
//! rotation on `position_out`), stop using. The signal outputs of toggles
//! are `signals::panels::Controller`.
//! Rules: `docs/specs/interaction.md` §9; `docs/specs/signal-components.md`
//! §25.4.

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::interaction::{ControllerDef, UsableIn};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::reach::{self, Spaces};
use super::{CameraHook, InteractionEvent, Interactor, act, emit};
use crate::sim::characters::{AnimState, Character, Ragdoll, anim};
use crate::sim::power::PowerNet;
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::signals::text::float_text;
use crate::sim::signals::{self, Signal};
use crate::sim::{GameId, ItemCondition, Physics, TickCount};

/// One tick (s).
const DT: f32 = crate::sim::clock::STEP as f32;
// Matches original behaviour: controller constants (§1.4, §9.4, §9.5).
const RECHECK_INTERVAL: f32 = 1.0;
const TOGGLE_SPACING: f64 = 0.1;
const FLIP_LOCK: f64 = 0.5;
const WATER_POSITION_MARGIN: f32 = 30.0;
const LAND_POSITION_MARGIN: f32 = 10.0;

fn now(world: &World) -> f64 {
    world
        .get_resource::<TickCount>()
        .map_or(0.0, |t| t.0 as f64 * crate::sim::clock::STEP)
}

fn def(world: &World, item: Entity, k: usize) -> Option<ControllerDef> {
    world
        .get::<ItemInteract>(item)?
        .components
        .get(k)?
        .controller
        .clone()
}

fn logic_index(world: &World, item: Entity, k: usize) -> Option<usize> {
    world.get::<ItemInteract>(item)?.controller(k)?.logic
}

/// The signal part (toggle state, outputs) of controller `k`.
fn signal_part(world: &World, item: Entity, k: usize) -> Option<signals::panels::Controller> {
    let index = logic_index(world, item, k)?;
    match &world.get::<LogicParts>(item)?.0.get(index)?.kind {
        Logic::Controller(c) => Some(c.clone()),
        _ => None,
    }
}

fn with_signal_part<R>(
    world: &mut World,
    item: Entity,
    k: usize,
    f: impl FnOnce(&mut bool, &mut signals::panels::Controller) -> R,
) -> Option<R> {
    let index = logic_index(world, item, k)?;
    let mut parts = world.get_mut::<LogicParts>(item)?;
    let slot = parts.0.get_mut(index)?;
    let active = &mut slot.active;
    match &mut slot.kind {
        Logic::Controller(c) => Some(f(active, c)),
        _ => None,
    }
}

fn set_active(world: &mut World, item: Entity, k: usize, on: bool) {
    with_signal_part(world, item, k, |active, _| *active = on);
}

fn out_of_power(world: &World, item: Entity, k: usize) -> bool {
    let Some(c) = signal_part(world, item, k) else {
        return false;
    };
    world
        .get_resource::<PowerNet>()
        .is_some_and(|net| c.out_of_power(net))
}

fn power_index(world: &World, item: Entity) -> Option<usize> {
    let id = world.get::<GameId>(item)?.0;
    world.get_resource::<PowerNet>()?.item_index(id)
}

fn send(world: &mut World, item: Entity, connection: &str, value: String, sender: Option<Entity>) {
    if let Some(p) = power_index(world, item) {
        signals::send_named(world, p, connection, Signal::from_sender(value, sender));
    }
}

fn user(world: &World, item: Entity, k: usize) -> Option<Entity> {
    world.get::<ItemInteract>(item)?.controller(k)?.user
}

fn set_user(world: &mut World, item: Entity, k: usize, who: Option<Entity>) {
    if let Some(mut ii) = world.get_mut::<ItemInteract>(item)
        && let Some(c) = ii.controller_mut(k)
    {
        c.user = who;
        if who.is_none() {
            c.user_in_position = false;
        }
    }
}

fn wrong_environment(d: &ControllerDef, in_water: bool) -> bool {
    match d.usable_in {
        UsableIn::Both => false,
        UsableIn::Air => in_water,
        UsableIn::Water => !in_water,
    }
}

fn is_bot(world: &World, e: Entity) -> bool {
    world.get::<Character>(e).is_some_and(|c| c.input.is_none())
}

/// `Controller.Select` (§9.2).
pub(crate) fn select(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    let Some(d) = def(world, item, k) else {
        return false;
    };
    let removed = world.get::<Character>(e).is_none_or(|c| c.removed);
    let broken = world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0);
    let updates_broken = logic_index(world, item, k)
        .and_then(|i| {
            world
                .get::<LogicParts>(item)?
                .0
                .get(i)
                .map(|s| s.update_when_broken)
        })
        .unwrap_or(false);
    let in_water = world.get::<Ragdoll>(e).is_some_and(|rd| rd.in_water);
    // 1.
    if removed || (broken && !updates_broken) || wrong_environment(&d, in_water) {
        return false;
    }
    // 2. Someone uses it.
    if let Some(u) = user(world, item, k)
        && world.get::<Character>(u).is_some_and(|c| !c.removed)
    {
        if u == e || d.selecting_kicks_character_out {
            set_active(world, item, k, false);
            stop_using(world, item, k);
            set_user(world, item, k, None);
            return false;
        }
        if is_bot(world, u) && !is_bot(world, e) && d.allow_selecting_when_selected_by_bot {
            stop_using(world, item, k);
            set_user(world, item, k, Some(e));
            set_active(world, item, k, true);
            return true;
        }
        return d.allow_selecting_when_selected_by_other;
    }
    // 3. Putting a dragged character in needs dragging (hook).
    // 4. Use it yourself.
    if d.can_be_selected_by_characters {
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            st.selected_character = None;
        }
        set_user(world, item, k, Some(e));
        set_active(world, item, k, true);
    }
    // 5.
    if out_of_power(world, item, k) {
        return false;
    }
    // 6.
    if let Some(c) = signal_part(world, item, k)
        && !c.output.is_empty()
    {
        send(world, item, "signal_out", c.output, Some(e));
    }
    true
}

/// `Controller.Pick` (§9.3): buttons and switches.
pub(crate) fn pick(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    if out_of_power(world, item, k) {
        return false;
    }
    let Some(c) = signal_part(world, item, k) else {
        return false;
    };
    if c.is_toggle {
        with_signal_part(world, item, k, |active, c| {
            c.state = !c.state;
            *active = true;
        });
    } else if !c.output.is_empty() {
        send(world, item, "signal_out", c.output, Some(e));
    }
    emit(
        world,
        InteractionEvent::Used {
            character: Some(e),
            item,
            component: k,
            secondary: false,
            dt: 1.0,
            delete: false,
        },
    );
    true
}

/// The item position (world px).
fn item_position(world: &World, item: Entity, spaces: &Spaces) -> Option<[f32; 2]> {
    reach::item_geo(world, item, spaces).map(|g| g.position)
}

/// The controller's update with its user (§9.4 steps 1, 3–10), called by
/// the item loop after the signal part's update (step 2).
pub(crate) fn item_update(world: &mut World, item: Entity, logic: usize) {
    let Some(k) = world
        .get::<ItemInteract>(item)
        .and_then(|ii| ii.controllers.iter().find(|c| c.logic == Some(logic)))
        .map(|c| c.component)
    else {
        return;
    };
    let active = world
        .get::<LogicParts>(item)
        .and_then(|p| p.0.get(logic))
        .is_some_and(|s| s.active);
    if !active {
        return;
    }
    let broken = world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0);
    let updates_broken = world
        .get::<LogicParts>(item)
        .and_then(|p| p.0.get(logic))
        .is_some_and(|s| s.update_when_broken);
    if broken && !updates_broken {
        return;
    }
    let Some(d) = def(world, item, k) else {
        return;
    };
    let current = user(world, item, k);
    let attached = d.force_user_to_stay_attached && current.is_some();
    // 1., 4.
    let recheck = {
        let Some(mut ii) = world.get_mut::<ItemInteract>(item) else {
            return;
        };
        let Some(c) = ii.controller_mut(k) else {
            return;
        };
        if !attached {
            c.user_in_position = false;
        }
        c.recheck -= DT;
        c.recheck
    };
    // 5. Release.
    if !keeps_user(world, item, k, &d, current, recheck) {
        stop_using(world, item, k);
        set_user(world, item, k, None);
        let keep_signalling =
            signal_part(world, item, k).is_some_and(|c| c.is_toggle && c.has_connections);
        if !keep_signalling {
            set_active(world, item, k, false);
        }
        return;
    }
    let Some(u) = current else {
        return;
    };
    // 6. The attached teleport needs attached users (boarding pods,
    // deconstructors): hook.
    // 7.
    start_using(world, u);
    // 8. Walk to the user position.
    let spaces = Spaces::capture(world);
    if !walk_to_user_position(world, item, k, &d, u, &spaces) {
        return;
    }
    // 9.
    emit(
        world,
        InteractionEvent::ControllerActive {
            item,
            component: k,
            user: u,
        },
    );
    // 10.
    if d.controls_pose() {
        pose(world, item, k, &d, u, &spaces);
    }
}

/// §9.4 step 5: false when the user must be released.
fn keeps_user(
    world: &mut World,
    item: Entity,
    k: usize,
    d: &ControllerDef,
    current: Option<Entity>,
    recheck: f32,
) -> bool {
    let Some(u) = current else {
        return false;
    };
    let Some(ch) = world.get::<Character>(u) else {
        return false;
    };
    if ch.removed {
        return false;
    }
    let free = ch.stun <= 0.0 && !ch.ragdolled && !ch.incapacitated;
    let in_water = world.get::<Ragdoll>(u).is_some_and(|rd| rd.in_water);
    if free || !d.force_user_to_stay_attached {
        let selects = world
            .get::<Interactor>(u)
            .is_some_and(|s| s.is_selected(item));
        if !selects {
            return false;
        }
        if recheck <= 0.0 {
            if let Some(mut ii) = world.get_mut::<ItemInteract>(item)
                && let Some(c) = ii.controller_mut(k)
            {
                c.recheck = RECHECK_INTERVAL;
            }
            let spaces = Spaces::capture(world);
            let reachable = reach::who(world, u, &spaces).is_some_and(|who| {
                reach::can_interact_with(world, &who, item, &spaces, true).is_some()
            });
            if !reachable {
                return false;
            }
        }
    }
    if reach::parent_inventory(world, item).is_some() && !d.force_user_to_stay_attached {
        return false;
    }
    // The spawn check (`SpawnItemOnSelected`) needs item spawning: hook.
    !wrong_environment(d, in_water)
}

fn start_using(world: &mut World, u: Entity) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(u) {
        let anim = &mut rd.anim;
        anim.state = match anim.state {
            AnimState::Climbing | AnimState::UsingItemWhileClimbing => {
                AnimState::UsingItemWhileClimbing
            }
            _ => AnimState::UsingItem,
        };
        // `animation.md` §12.1: the use-item timer.
        anim.use_item_timer = 0.05;
    }
}

/// §9.4 step 8; false when the update stops here (still walking).
fn walk_to_user_position(
    world: &mut World,
    item: Entity,
    k: usize,
    d: &ControllerDef,
    u: Entity,
    spaces: &Spaces,
) -> bool {
    let flipped = world
        .get::<ItemInteract>(item)
        .map_or([false; 2], |i| i.flipped);
    let mut user_pos = d.user_pos;
    if flipped[0] {
        user_pos[0] = -user_pos[0];
    }
    if flipped[1] {
        user_pos[1] = -user_pos[1];
    }
    if user_pos == [0.0, 0.0] {
        return true;
    }
    let (Some(ip), Some(who)) = (
        item_position(world, item, spaces),
        reach::who(world, u, spaces),
    ) else {
        return true;
    };
    let diff = [
        ip[0] + user_pos[0] - who.pos[0],
        ip[1] + user_pos[1] - who.pos[1],
    ];
    let other_secondary = world
        .get::<Interactor>(u)
        .and_then(|s| s.secondary)
        .is_some_and(|s| s != item);
    let mut in_position = true;
    let mut go_on = true;
    if let Some(mut rd) = world.get_mut::<Ragdoll>(u) {
        if rd.in_water {
            if diff[0].hypot(diff[1]) > WATER_POSITION_MARGIN {
                let m = Vec2::new(
                    (diff[0] * 0.01).clamp(-1.0, 1.0),
                    (diff[1] * 0.01).clamp(-1.0, 1.0),
                );
                anim::write_target_movement(&mut rd, m);
                if diff[0] != 0.0 {
                    rd.anim.target_dir = diff[0].signum();
                }
                in_position = false;
            }
        } else if !other_secondary {
            if diff[0].abs() > LAND_POSITION_MARGIN {
                anim::write_target_movement(&mut rd, Vec2::new(diff[0].signum(), 0.0));
                rd.anim.target_dir = diff[0].signum();
                in_position = false;
                go_on = false;
            } else {
                anim::write_target_movement(&mut rd, Vec2::ZERO);
            }
        }
    }
    if let Some(mut ii) = world.get_mut::<ItemInteract>(item)
        && let Some(c) = ii.controller_mut(k)
    {
        c.user_in_position = in_position;
    }
    go_on
}

fn is_lower_body(t: LimbType) -> bool {
    t.is_leg_part() || matches!(t, LimbType::Waist | LimbType::Tail | LimbType::Legs)
}

fn is_right_arm(t: LimbType) -> bool {
    matches!(
        t,
        LimbType::RightHand | LimbType::RightForearm | LimbType::RightArm
    )
}

fn is_left_arm(t: LimbType) -> bool {
    matches!(
        t,
        LimbType::LeftHand | LimbType::LeftForearm | LimbType::LeftArm
    )
}

/// §9.4 step 10: the user's limbs pulled to the limb positions.
fn pose(world: &mut World, item: Entity, _k: usize, d: &ControllerDef, u: Entity, spaces: &Spaces) {
    let Some(geo) = reach::item_geo(world, item, spaces) else {
        return;
    };
    let (scale, flipped) = world
        .get::<ItemInteract>(item)
        .map_or((1.0, [false; 2]), |i| (i.scale, i.flipped));
    let st = world.get::<Interactor>(u).cloned().unwrap_or_default();
    let other_secondary = st.secondary.is_some_and(|s| s != item);
    let arms_blocked = st.secondary == Some(item) && st.selected.is_some();
    let held = {
        let id = world.get::<GameId>(u).map(|g| g.0);
        world
            .get_resource::<crate::sim::inventory::Inventories>()
            .zip(id)
            .map(|(s, id)| hand_items(s, id))
            .unwrap_or([false; 2])
    };
    let rect = geo.rect;
    let cx = rect.center()[0];
    let cy = rect.center()[1];
    let targets: Vec<(LimbType, [f32; 2], bool)> = d
        .limb_positions
        .iter()
        .map(|lp| {
            let mut x = rect.left + lp.position[0] * scale;
            // §9.9: mirrored about the rect centre; flip Y is not scaled.
            let mut y = rect.top + lp.position[1] * scale;
            if flipped[0] {
                x = 2.0 * cx - x;
            }
            if flipped[1] {
                y = 2.0 * cy - (rect.top + lp.position[1]);
            }
            (lp.limb, [x, y], lp.allow_using_limb)
        })
        .collect();
    let direction = if flipped[0] {
        -d.direction
    } else {
        d.direction
    };
    world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
        let Some(mut rd) = world.get_mut::<Ragdoll>(u) else {
            return;
        };
        let solver = physics.0.solver_mut();
        let rd = &mut *rd;
        start_using_anim(&mut rd.anim);
        rd.anim.crouching = false;
        let lower_only = st.selected.is_some();
        for l in &rd.limbs {
            if (!lower_only || is_lower_body(l.limb_type))
                && let Some(j) = l.pull_joint
            {
                let anchor = anim::pull_point(solver, l);
                let _ = solver.set_mouse_target(j, anchor);
                let _ = solver.set_joint_enabled(j, false);
            }
        }
        if direction != 0 {
            rd.anim.target_dir = f32::from(direction);
        }
        if rd.anim.disabled.len() != rd.limbs.len() {
            rd.anim.clear_disabled(rd.limbs.len());
        }
        let offset = spaces.position(rd.sub);
        for (t, target, allow) in &targets {
            let Some(i) = rd.limb_of_type(*t) else {
                continue;
            };
            let limb = &rd.limbs[i];
            if limb.severed || !solver.body(limb.body).is_some_and(|b| b.is_enabled()) {
                continue;
            }
            if other_secondary && is_lower_body(*t) {
                continue;
            }
            if arms_blocked && abyssal_content::prefabs::interaction::is_arm(*t) {
                continue;
            }
            if *allow && ((is_right_arm(*t) && held[0]) || (is_left_arm(*t) && held[1])) {
                continue;
            }
            let goal = Vec2::new(
                (target[0] - offset[0]) * crate::physics::DISPLAY_TO_SIM,
                (target[1] - offset[1]) * crate::physics::DISPLAY_TO_SIM,
            );
            let position = solver.body(limb.body).map_or(goal, |b| b.position());
            let anchor = anim::pull_point(solver, limb);
            let pull = anchor + (goal - position);
            anim::set_pull_target(solver, limb, pull);
            rd.anim.disabled[i] = true;
        }
    });
}

fn start_using_anim(anim: &mut crate::sim::characters::Animator) {
    anim.state = match anim.state {
        AnimState::Climbing | AnimState::UsingItemWhileClimbing => {
            AnimState::UsingItemWhileClimbing
        }
        _ => AnimState::UsingItem,
    };
    anim.use_item_timer = 0.05;
}

/// Whether the right and left hands hold an item.
fn hand_items(store: &crate::sim::inventory::Inventories, id: crate::EntityId) -> [bool; 2] {
    use abyssal_content::prefabs::inventory::slot;
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return [false; 2];
    };
    let mut out = [false; 2];
    for (k, s) in inv.slots.iter().enumerate() {
        match inv.slot_type(k) {
            Some(t) if t == slot::RIGHT_HAND && !s.is_empty() => out[0] = true,
            Some(t) if t == slot::LEFT_HAND && !s.is_empty() => out[1] = true,
            _ => {}
        }
    }
    out
}

/// Stop using (§9.6): limbs released, flip lock, selection cleared, the
/// stored rotation sent once without a sender.
pub(crate) fn stop_using(world: &mut World, item: Entity, k: usize) {
    let Some(u) = user(world, item, k) else {
        return;
    };
    let Some(d) = def(world, item, k) else {
        return;
    };
    if world.get::<Character>(u).is_none_or(|c| c.removed) {
        return;
    }
    let time = now(world);
    let humanoid = world.get::<Character>(u).is_some_and(|c| c.humanoid);
    world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
        let Some(mut rd) = world.get_mut::<Ragdoll>(u) else {
            return;
        };
        let solver = physics.0.solver_mut();
        if let Some(c) = rd.collider() {
            let _ = solver.set_awake(c.body, true);
        }
        for lp in &d.limb_positions {
            if let Some(i) = rd.limb_of_type(lp.limb) {
                if let Some(j) = rd.limbs[i].pull_joint {
                    let _ = solver.set_joint_enabled(j, false);
                }
                if let Some(flag) = rd.anim.disabled.get_mut(i) {
                    *flag = false;
                }
            }
        }
        if humanoid {
            rd.anim.flip_lock_until = time + FLIP_LOCK;
        }
    });
    let st = world.get::<Interactor>(u).cloned();
    if let Some(st) = st {
        if st.selected == Some(item) {
            act::set_selected(world, u, None);
        }
        if st.secondary == Some(item) {
            act::set_secondary(world, u, None);
        }
    }
    if let Some(mut rd) = world.get_mut::<Ragdoll>(u) {
        rd.anim.state = match rd.anim.state {
            AnimState::UsingItemWhileClimbing => AnimState::Climbing,
            AnimState::UsingItem => AnimState::None,
            s => s,
        };
    }
    if let Some(mut st) = world.get_mut::<Interactor>(u)
        && st.view_target == Some(item)
    {
        st.view_target = None;
        st.camera = None;
    }
    // 5.
    let has_position_out = power_index(world, item).is_some_and(|p| {
        world
            .resource::<PowerNet>()
            .item_connection_named(p, "position_out")
            .is_some()
    });
    if !out_of_power(world, item, k) && has_position_out {
        let rotation = world
            .get::<ItemInteract>(item)
            .and_then(|i| i.controller(k).map(|c| c.target_rotation))
            .unwrap_or(0.0);
        send(
            world,
            item,
            "position_out",
            float_text(rotation.to_degrees()),
            None,
        );
    }
}

/// Checks the caller for use and secondary use (§9.5): false (and the
/// user cleared when it no longer uses the item) when refused.
fn user_check(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    if user(world, item, k) != Some(e) {
        return false;
    }
    let selects = world
        .get::<Interactor>(e)
        .is_some_and(|s| s.is_selected(item));
    let removed = world.get::<Character>(e).is_none_or(|c| c.removed);
    let spaces = Spaces::capture(world);
    let reachable = reach::who(world, e, &spaces)
        .is_some_and(|who| reach::can_interact_with(world, &who, item, &spaces, true).is_some());
    if removed || !selects || !reachable {
        set_user(world, item, k, None);
        return false;
    }
    !out_of_power(world, item, k)
}

/// `Controller.Use` (§9.5).
pub(crate) fn use_controller(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    if !user_check(world, e, item, k) {
        return false;
    }
    emit(
        world,
        InteractionEvent::Used {
            character: Some(e),
            item,
            component: k,
            secondary: false,
            dt: 1.0,
            delete: false,
        },
    );
    let time = now(world);
    let last = world
        .get::<ItemInteract>(item)
        .and_then(|i| i.controller(k).and_then(|c| c.last_use));
    let Some(c) = signal_part(world, item, k) else {
        return false;
    };
    let spaced = last.is_none_or(|t| time - t > TOGGLE_SPACING);
    if c.is_toggle && spaced {
        with_signal_part(world, item, k, |active, c| {
            c.state = !c.state;
            *active = true;
        });
    } else if !c.output.is_empty() {
        send(world, item, "trigger_out", c.output, Some(e));
    }
    if let Some(mut ii) = world.get_mut::<ItemInteract>(item)
        && let Some(c) = ii.controller_mut(k)
    {
        c.last_use = Some(time);
    }
    true
}

/// Angle from `from` to `to` with y negated, wrapped to [0, 2π).
fn aim_angle(from: [f32; 2], to: [f32; 2]) -> f32 {
    let a = (-(to[1] - from[1])).atan2(to[0] - from[0]);
    a.rem_euclid(std::f32::consts::TAU)
}

/// The focus target of a controller (§9.5 step 1): among the recipients of
/// `position_out`, from the last backwards, the first live,
/// non-power, `focusonselected` item; else the first such item reached
/// recursively through connection panels.
fn focus_target(world: &World, item: Entity) -> Option<Entity> {
    let net = world.get_resource::<PowerNet>()?;
    let p = power_index(world, item)?;
    let conn = net.item_connection_named(p, "position_out")?;
    let good = |conn: crate::sim::power::ConnId, other: usize| -> Option<Entity> {
        let c = net.connections().get(conn.0 as usize)?;
        if c.is_power {
            return None;
        }
        let e = net.items().get(other)?.entity;
        let alive = world.get::<ItemCondition>(e).is_some_and(|c| c.value > 0.0);
        let focus = world
            .get::<ItemInteract>(e)
            .is_some_and(|i| i.def.focus_on_selected);
        (alive && focus).then_some(e)
    };
    let ends = net.far_ends(conn);
    if let Some(e) = ends.iter().rev().find_map(|&(c, o)| good(c, o)) {
        return Some(e);
    }
    // Forward search through connection panels.
    let mut seen = std::collections::HashSet::from([p]);
    let mut queue: std::collections::VecDeque<usize> = ends.iter().map(|&(_, o)| o).collect();
    while let Some(other) = queue.pop_front() {
        if !seen.insert(other) || seen.len() > 256 {
            continue;
        }
        for (i, c) in net.connections().iter().enumerate() {
            if c.item != other || !c.is_output || c.is_power {
                continue;
            }
            for (fc, fo) in net.far_ends(crate::sim::power::ConnId(i as u32)) {
                if let Some(e) = good(fc, fo) {
                    return Some(e);
                }
                queue.push_back(fo);
            }
        }
    }
    None
}

/// The barrel pivot of a focus target (turret) or its rect centre.
fn pivot(world: &World, target: Entity, spaces: &Spaces) -> Option<[f32; 2]> {
    let geo = reach::item_geo(world, target, spaces)?;
    let ii = world.get::<ItemInteract>(target)?;
    Some(match ii.barrel {
        Some(b) => {
            let x = b[0] * ii.scale;
            let y = b[1] * ii.scale;
            let x = if ii.flipped[0] { geo.rect.width - x } else { x };
            [geo.rect.left + x, geo.rect.top - y]
        }
        None => geo.position,
    })
}

/// `Controller.SecondaryUse` (§9.5).
pub(crate) fn secondary_use(world: &mut World, e: Entity, item: Entity, k: usize) -> bool {
    if !user_check(world, e, item, k) {
        return false;
    }
    let spaces = Spaces::capture(world);
    let cursor = world.get::<Character>(e).and_then(|c| c.cursor);
    // 1. The stored rotation goes out first (one call late).
    let has_position_out = power_index(world, item).is_some_and(|p| {
        world
            .resource::<PowerNet>()
            .item_connection_named(p, "position_out")
            .is_some()
    });
    let mut target = None;
    if has_position_out {
        let rotation = world
            .get::<ItemInteract>(item)
            .and_then(|i| i.controller(k).map(|c| c.target_rotation))
            .unwrap_or(0.0);
        send(
            world,
            item,
            "position_out",
            float_text(rotation.to_degrees()),
            Some(e),
        );
        target = focus_target(world, item);
    }
    if let Some(mut ii) = world.get_mut::<ItemInteract>(item)
        && let Some(c) = ii.controller_mut(k)
    {
        c.focus_target = target;
    }
    let Some(target) = target else {
        // 2.
        if let (Some(cursor), Some(ip)) = (cursor, item_position(world, item, &spaces))
            && let Some(mut ii) = world.get_mut::<ItemInteract>(item)
            && let Some(c) = ii.controller_mut(k)
        {
            c.target_rotation = aim_angle(ip, cursor);
        }
        return false;
    };
    // 3. View target and camera hook.
    let p = pivot(world, target, &spaces);
    let offset = world
        .get::<ItemInteract>(target)
        .map_or(0.0, |i| i.def.offset_on_selected);
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.view_target = Some(target);
        st.camera = p.map(|position| CameraHook {
            target,
            position,
            offset,
        });
    }
    // 4.
    if let (Some(cursor), Some(p)) = (cursor, p)
        && let Some(mut ii) = world.get_mut::<ItemInteract>(item)
        && let Some(c) = ii.controller_mut(k)
    {
        c.target_rotation = aim_angle(p, cursor);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::aim_angle;

    #[test]
    fn aim_angle_negates_y_and_wraps() {
        let a = aim_angle([0.0, 0.0], [1.0, 0.0]);
        assert!(a.abs() < 1e-6);
        // Up in world (y up) → negated → −π/2 → wrapped 3π/2.
        let a = aim_angle([0.0, 0.0], [0.0, 1.0]);
        assert!((a - 3.0 * std::f32::consts::FRAC_PI_2).abs() < 1e-5, "{a}");
        let a = aim_angle([0.0, 0.0], [0.0, -1.0]);
        assert!((a - std::f32::consts::FRAC_PI_2).abs() < 1e-5, "{a}");
    }
}
