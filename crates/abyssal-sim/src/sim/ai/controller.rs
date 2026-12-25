// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The human AI controller update and its integration with the crew:
//! creation, the per-tick decision, reports, order replies, the control
//! switch reset.
//!
//! Rules: docs/specs/ai-core.md §2.3–§2.5 (when the decision runs), §3.3
//! (visible-hull cadence), §3.6 (steering manager choice);
//! docs/specs/ai-human.md §3 (update steps), §4.4 (unsafe hulls and
//! propagation), §5 (reporting, own issues), §6.2 (spotting enemies),
//! §8 (crouching, movement post-processing, facing), §11.8 (controller reset), §11.9 (set order, self-dismissal).
//!
//! Held items and diving gear are put away in
//! the react cycle (`unequip`); the ship's commander is `sim::ship_command`.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::body::Body;
use super::brain::Brain;
use super::hulls;
use super::manager::{Manager, RUN_PRIORITY};
use super::objective::{Cx, Kind, OrderFacts, Tag};
use super::objectives::loops::{LoopKind, LoopTag, valid_target};
use super::steering::Steering;
use super::summary::Summary;
use super::{HumanAis, Reported, WaypointGraph};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::crew::{CrewState, CurrentOrders, Order, OrderTarget};
use crate::sim::interaction::Interactor;
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, STEP};

// Matches original behaviour: controller timers (ai-human.md §2, §21).
const SORT_INTERVAL: f32 = 1.0;
const REPORT_INTERVAL: f32 = 1.0;
const CLEAR_INTERVAL: f32 = 30.0;
const FLIP_INTERVAL: f32 = 0.5;
const VISIBLE_RESET: f32 = 0.5;

/// A human AI controller.
#[derive(Debug, Clone)]
pub struct Controller {
    /// State outside the manager.
    pub brain: Brain,
    /// The objective manager.
    pub manager: Manager,
    /// The autonomous objectives were created.
    pub started: bool,
}

pub(crate) fn reaction_time(world: &mut World) -> f32 {
    0.3 * super::nav::rand(world, 0.75, 1.25)
}

impl Controller {
    /// A new controller with the construction draws (`ai-core.md` §2.2,
    /// `ai-human.md` §2).
    pub fn new(world: &mut World, e: Entity) -> Self {
        let wander = super::nav::rand(world, 0.0, std::f32::consts::TAU);
        let path_timer = super::nav::rand(world, 0.0, 1.0);
        let react = reaction_time(world);
        let sort = super::nav::rand(world, 0.0, 1.0);
        let report = super::nav::rand(world, 0.0, 1.0);
        // Outpost NPCs take their human prefab's behaviour
        // (`outpost-generation.md` §18.4 step 5).
        let idle = match world.get::<crate::sim::npcs::OutpostNpc>(e) {
            Some(n) => n.behavior,
            None => crate::sim::info::info_of(world, e)
                .and_then(|i| i.job.as_ref().map(|j| j.prefab.idle_behavior))
                .unwrap_or_default(),
        };
        Self {
            brain: Brain::new(Steering::new(wander, path_timer), sort, report, react, idle),
            manager: Manager::default(),
            started: false,
        }
    }
}

/// Characters that get a human AI: humans of the crew and outpost NPCs
/// (`ai-core.md` §2.1: the single-player crew is created with AI, NPCs are
/// spawned with it, `outpost-generation.md` §18.4 step 3; `usehumanai` is
/// not parsed yet, and other humans — test and debug characters — stay
/// without AI).
fn wants_human_ai(world: &World, e: Entity) -> bool {
    let Some(c) = world.get::<Character>(e) else {
        return false;
    };
    c.species.eq_ignore_ascii_case("human")
        && c.humanoid
        && (world.get::<crate::sim::npcs::OutpostNpc>(e).is_some()
            || world
                .get_resource::<CrewState>()
                .is_some_and(|s| s.members.contains(&c.id)))
}

/// The character is player-controlled now.
fn controlled(world: &World, e: Entity) -> bool {
    let ch = world.get::<Character>(e);
    if ch.is_some_and(|c| c.input.is_some()) {
        return true;
    }
    let id = ch.map(|c| c.id);
    world
        .get_resource::<CrewState>()
        .is_some_and(|s| s.controlled.is_some() && s.controlled == id)
}

/// The AI stage: one decision per AI character in list order.
pub(crate) fn decisions(world: &mut World) {
    if !world.contains_resource::<HumanAis>() {
        return;
    }
    super::graph::track_floor_gaps(world);
    let disabled = world
        .get_resource::<super::AiSettings>()
        .is_some_and(|s| s.disable_crew_ai);
    let chars = world.resource::<EntityOrder>().characters.clone();
    // Create controllers for new human characters.
    for &e in &chars {
        if wants_human_ai(world, e) && !world.resource::<HumanAis>().0.contains_key(&e) {
            let c = Controller::new(world, e);
            world.resource_mut::<HumanAis>().0.insert(e, c);
        }
    }
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    // Attack results (`ai-human.md` §6.4), players included.
    let attacks = world
        .get_resource_mut::<super::HumanAttacked>()
        .map(|mut q| std::mem::take(&mut q.0))
        .unwrap_or_default();
    for (victim, attacker, damage) in attacks {
        let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&victim) else {
            continue;
        };
        super::reactions::on_attacked(world, victim, &mut c, attacker, damage);
        world.resource_mut::<HumanAis>().0.insert(victim, c);
    }
    // Deaths by a killer of another team (`ai-human.md` §6.8) and items
    // taken (§6.7).
    super::reactions::deaths(world, &chars);
    super::theft::process(world);
    super::vandalism::process(world);
    let mut summaries: Vec<Summary> = chars
        .iter()
        .filter_map(|&e| {
            let c = world.resource::<HumanAis>().0.get(&e)?;
            Some(Summary::of(e, &c.manager, controlled(world, e)))
        })
        .collect();
    for &e in &chars {
        let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&e) else {
            continue;
        };
        if !disabled && !controlled(world, e) {
            attack_steps(world, e, &mut c);
            decide(world, e, &mut c, &graph, &summaries);
            super::mind::update(world, e, &mut c);
            for enemy in std::mem::take(&mut c.brain.spotted) {
                super::reactions::react_to_intruder(world, e, &mut c, enemy);
            }
            if let Some(dragger) = c.brain.body_dragger.take() {
                super::reactions::react_to_dragged_body(world, e, &mut c, dragger);
            }
            if let Some(p) = c.brain.hold_still.take()
                && let Some(other) = world.resource_mut::<HumanAis>().0.get_mut(&p)
            {
                other.brain.freeze = true;
            }
        }
        for o in std::mem::take(&mut c.brain.follow_ups) {
            c.manager.add(o);
            c.brain.sort_timer = 0.0;
        }
        if let Some(s) = summaries.iter_mut().find(|s| s.e == e) {
            *s = Summary::of(e, &c.manager, controlled(world, e));
        }
        world.resource_mut::<HumanAis>().0.insert(e, c);
    }
    dismiss_abandoned(world);
}

fn order_facts(m: &Manager) -> OrderFacts {
    let current = m.current_objective();
    OrderFacts {
        orders: m
            .orders
            .iter()
            .map(|(o, _)| (o.identifier().to_owned(), o.option.clone()))
            .collect(),
        current_order: m.current_order().map(|o| o.identifier().to_owned()),
        has_orders: !m.orders.is_empty(),
        current_ignores_unsafe: current.is_some_and(|c| {
            let mut all = Vec::new();
            c.walk(&mut all);
            all.iter().any(|o| o.ignores_unsafe())
        }),
        current_identifier: current.map(|c| c.identifier.clone()).unwrap_or_default(),
        current_priority: m.current_priority(),
        goto: m.current_order_objective().and_then(|o| match &o.kind {
            Kind::GoTo(g) => Some(g.clone()),
            _ => None,
        }),
    }
}

/// Runs `f` with a decision context for bot `e`.
pub(crate) fn with_cx<R>(
    world: &mut World,
    e: Entity,
    c: &mut Controller,
    graph: &super::pathfinder::Graph,
    others: &[Summary],
    f: impl FnOnce(&mut Manager, &mut Cx<'_>) -> R,
) -> Option<R> {
    let body = Body::read(world, e)?;
    let mut manager = std::mem::take(&mut c.manager);
    let facts = order_facts(&manager);
    let mut uids = c.brain.uids;
    let r = {
        let mut cx = Cx {
            world,
            body,
            brain: &mut c.brain,
            graph,
            others,
            orders: &facts,
            dt: STEP as f32,
            uids: &mut uids,
        };
        f(&mut manager, &mut cx)
    };
    c.brain.uids = uids;
    c.manager = manager;
    Some(r)
}

/// The decision (`ai-human.md` §3).
fn decide(
    world: &mut World,
    e: Entity,
    c: &mut Controller,
    graph: &super::pathfinder::Graph,
    others: &[Summary],
) {
    let Some(ch) = world.get::<Character>(e) else {
        return;
    };
    // `ai-core.md` §2.4: no decision while disabled, dead, incapacitated or
    // stunned.
    if !ch.enabled || ch.removed || !ch.alive || ch.incapacitated || ch.stun > 0.0 {
        return;
    }
    let dt = STEP as f32;
    // Clear the inputs (`ai-core.md` §2.5).
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.input.aim.held = false;
        st.input.shoot.held = false;
        st.input.use_key.held = false;
    }
    if c.brain.pause > 0.0 {
        c.brain.pause -= dt;
        return;
    }
    with_cx(world, e, c, graph, others, |m, cx| {
        // The bot's gear facts: pressure protection and ignore-oxygen for
        // the safety view (§4.2 step 1, §4.3).
        super::gear::refresh(m, cx);
        // Step 3: visible hulls, refreshed every 2nd decision.
        if cx.brain.visible_counter > 0.0 {
            cx.brain.visible_counter -= 1.0;
        } else {
            cx.brain.visible_counter = VISIBLE_RESET;
            cx.brain.visible = hulls::visible(cx.world, cx.body.hull, cx.body.pos);
        }
        if cx.brain.visible.is_empty() {
            cx.brain.visible = hulls::visible(cx.world, cx.body.hull, cx.body.pos);
        }
        // Step 4–5.
        for k in &mut cx.brain.known {
            k.2 -= dt;
        }
        cx.brain.clear_timer -= dt;
        if cx.brain.clear_timer <= 0.0 {
            cx.brain.unreachable.clear();
            cx.brain.ignored_items.clear();
            cx.brain.clear_timer = CLEAR_INTERVAL;
        }
        // Start: the autonomous objectives.
        if !c_started(m) {
            m.create_autonomous(cx);
            m.sort(cx);
        }
        // Step 7: enemies outside.
        super::spotting::look_outside(m, cx);
        // Step 8: steering manager choice (`ai-core.md` §3.6).
        super::outside::update(m, cx);
        // The bot's safety flags (§4.3).
        flags(m, cx);
        // Old quarrels are forgotten.
        cx.brain.attacks.forgive(dt);
        // Step 9: low ceilings.
        super::spotting::check_ceiling(cx);
        // Step 12: held by a stranger.
        super::spotting::refuse_dragging(cx);
        // Step 10–11.
        if cx.brain.sort_timer > 0.0 {
            cx.brain.sort_timer -= dt;
        } else {
            m.sort(cx);
            cx.brain.sort_timer = SORT_INTERVAL;
        }
        m.update(cx);
        // Step 13–14.
        if cx.brain.report_timer > 0.0 {
            cx.brain.report_timer -= dt;
        }
        if cx.brain.react_timer > 0.0 {
            cx.brain.react_timer -= dt;
        } else {
            react(cx);
            if cx.brain.report_timer <= 0.0 {
                report(m, cx);
                cx.brain.report_timer = REPORT_INTERVAL;
            }
            super::spotting::own_issues(cx);
            // Step 14.5: unequip unnecessary diving gear (§7.4).
            super::unequip::run(m, cx);
            cx.brain.react_timer = reaction_time(cx.world);
        }
        // Step 15–16.
        if m.current.is_none() {
            return;
        }
        cx.brain.treating = m
            .current_objective()
            .is_some_and(|c| c.any_active(&|o| matches!(o.kind, Kind::Rescue(_))));
        m.do_current(cx);
        if std::mem::take(&mut cx.brain.freeze) {
            cx.brain.steering.reset();
        }
        // Step 17: run decision.
        let current = m.current_objective();
        let force_walk = current.is_some_and(|c| {
            let mut all = Vec::new();
            c.walk(&mut all);
            all.iter().any(|o| o.force_walk)
        });
        let run = match current.map(|c| &c.kind) {
            Some(Kind::GoTo(g)) => g.run(cx),
            _ => {
                !force_walk
                    && (current.is_some_and(|c| c.force_run())
                        || m.current_priority() > RUN_PRIORITY)
            }
        };
        // Step 18: the steering update.
        let speed = cx.body.speeds[usize::from(run)];
        let inverted = super::steering_inverted(cx.world, cx.me());
        let steering = cx.brain.steering.update(speed, inverted);
        let door_settled = super::nav::door_settled(cx.world, &cx.brain.steering);
        if cx.brain.steering.indoor {
            cx.brain.steering.indoor_timers(door_settled);
        }
        // Step 19: post-processing (§8.2) and facing (§8.3).
        post_process(cx, steering, speed);
        super::spotting::crouch(cx);
    });
    c.started = true;
}

/// §3 steps 1–2: the incapacitated pool and the freeze flag, then the
/// once-per-second answer of the active pool.
fn attack_steps(world: &mut World, e: Entity, c: &mut Controller) {
    let Some(ch) = world.get::<Character>(e).cloned() else {
        return;
    };
    if ch.removed {
        return;
    }
    if ch.incapacitated {
        return;
    }
    c.brain.attacks.frozen = false;
    c.brain.attacks.incapacitated.clear();
    c.brain.attacks.was_dead = false;
    if ch.alive {
        super::reactions::respond_timer(world, e, c, STEP as f32);
    }
}

/// Recreates the autonomous objectives (§11.3) and sorts.
pub(crate) fn recreate_autonomous(world: &mut World, e: Entity, c: &mut Controller) {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    let others = summaries(world);
    with_cx(world, e, c, &graph, &others, |m, cx| {
        m.create_autonomous(cx);
        m.sort(cx);
    });
}

fn c_started(m: &Manager) -> bool {
    !m.objectives.is_empty() || !m.orders.is_empty() || !m.delayed.is_empty()
}

/// The bot's own safety flags (§4.3).
fn flags(m: &Manager, cx: &mut Cx<'_>) {
    let current = m.current_objective();
    let extinguishing = cx.orders.has("extinguishfires")
        || current.is_some_and(|c| {
            let mut all = Vec::new();
            c.walk(&mut all);
            all.iter().any(|o| o.tag() == Tag::ExtinguishFire)
        });
    let fighting = m.has_tag(Tag::Loop(LoopTag::FightIntruders));
    cx.brain.flags = hulls::SafetyFlags {
        water: false,
        oxygen: cx.brain.gear.ignores_oxygen,
        fire: extinguishing,
        enemies: fighting,
    };
}

/// The react cycle (§3 step 14.2): propagate or refresh hull safety.
fn react(cx: &mut Cx<'_>) {
    if cx.body.hull.is_some() {
        let me = cx.me();
        let pos = cx.body.pos;
        let visible = cx.brain.visible.clone();
        let player_team = crate::sim::pvp::plays(cx.world, crate::sim::info::team_of(cx.world, me));
        for &h in &visible {
            cx.brain.refresh(cx.world, me, h, pos);
            cx.brain.dirty.retain(|d| *d != h);
        }
        // Own hull safety with the visible list.
        let s = cx
            .brain
            .safety(cx.world, me, cx.body.hull, Some(&visible), pos);
        cx.brain.current_safety = s;
        if player_team {
            // Propagation to the crew (§4.4): every other crew bot
            // refreshes the hulls this bot sees for itself.
            let team = crate::sim::info::team_of(cx.world, me);
            propagate(cx.world, Some(me), team, &visible);
        }
        let dirty = std::mem::take(&mut cx.brain.dirty);
        for h in dirty {
            cx.brain.refresh(cx.world, me, h, pos);
        }
    }
    cx.brain.dirty.clear();
}

/// Propagation (§4.4): every bot of the crew of `team` other than the
/// seer (active, not incapacitated, AI-controlled; a seeing bot has
/// already refreshed) refreshes each hull with its own flags, cache, dirty
/// set and position. Nothing of the seer's verdict is copied.
pub(crate) fn propagate(
    world: &mut World,
    seer: Option<Entity>,
    team: abyssal_content::jobs::Team,
    hulls: &[Entity],
) {
    world.resource_scope(|world, mut ais: bevy_ecs::world::Mut<HumanAis>| {
        for (&bot, c) in ais.0.iter_mut() {
            if Some(bot) == seer
                || crate::sim::info::team_of(world, bot) != team
                || controlled(world, bot)
            {
                continue;
            }
            let active = world
                .get::<Character>(bot)
                .is_some_and(|ch| ch.alive && !ch.incapacitated && !ch.removed && ch.enabled);
            if !active {
                continue;
            }
            let Some(body) = Body::read(world, bot) else {
                continue;
            };
            for &h in hulls {
                c.brain.refresh(world, bot, h, body.pos);
            }
        }
    });
}

/// Problem reports (§5.1–§5.3): adds targets to the crew and speaks the
/// report line once while the crew-wide report is active.
fn report(m: &Manager, cx: &mut Cx<'_>) {
    // Escortees leave the reports to the crew (`missions.md` §7.8).
    if super::conduct::is_escorted(cx.world, cx.me()) {
        return;
    }
    if cx.body.hull.is_none() {
        return;
    }
    let me = cx.me();
    let visible = cx.brain.visible.clone();
    let mut first: Option<(&'static str, Entity)> = None;
    let mut mad = false;
    let active = |f: &dyn Fn(&Kind) -> bool| {
        m.current_objective()
            .is_some_and(|c| c.any_active(&|o| f(&o.kind)))
    };
    let fighting = active(&|k| matches!(k, Kind::Combat(_)));
    let fleeing = active(&|k| matches!(k, Kind::FindSafety(_)));
    let rescuing = active(&|k| matches!(k, Kind::Rescue(_)));
    let repairing = active(&|k| matches!(k, Kind::RepairItem(_)));
    let medic = super::objectives::rescue::is_medic(cx.world, me);
    let mut broken: Option<Vec<(Entity, Option<Entity>)>> = None;
    for &h in &visible {
        // Intruders.
        for enemy in hulls::enemies_in(cx.world, me, h) {
            if add_targets(cx, LoopKind::FightIntruders { anywhere: false }, enemy)
                && first.is_none()
            {
                first = Some(("reportintruders", h));
            }
            // Somebody out of their mind is announced as such, and the
            // report stays unsaid.
            if first.is_some_and(|(id, _)| id == "reportintruders")
                && !super::mind::unstable(cx.world, me)
                && super::mind::unstable(cx.world, enemy)
            {
                mad = true;
            }
            // §5.1 step 1: an immediate combat objective (applied after
            // the decision, where the manager is reachable).
            if !fighting && !cx.brain.spotted.contains(&enemy) {
                cx.brain.spotted.push(enemy);
            }
        }
        // Fire.
        if add_targets(cx, LoopKind::Extinguish, h) && first.is_none() {
            first = Some(("reportfire", h));
        }
        // Ballast flora (`ballast-flora.md` §14).
        if first.is_none()
            && let Some(sub) = cx.body.sub
            && crate::sim::ballast_flora::hull_needs_report(cx.world, h, sub)
        {
            first = Some(("reportballastflora", h));
        }
        if fighting {
            continue;
        }
        // Leaks.
        let gaps = cx
            .world
            .get::<HullState>(h)
            .map(|s| s.gaps.clone())
            .unwrap_or_default();
        for g in gaps {
            if add_targets(cx, LoopKind::FixLeaks { prioritized: None }, g)
                && first.is_none()
                && cx
                    .world
                    .get::<crate::sim::water::GapState>(g)
                    .is_some_and(|gs| !gs.is_room_to_room())
            {
                first = Some(("reportbreach", h));
            }
        }
        if fleeing {
            continue;
        }
        if cx.brain.body_dragger.is_none() {
            cx.brain.body_dragger = super::reactions::body_dragger(cx.world, me);
        }
        // The wounded.
        let wounded: Vec<Entity> = cx
            .world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .copied()
            .filter(|&t| {
                cx.world
                    .get::<Character>(t)
                    .is_some_and(|c| c.hull == Some(h))
            })
            .collect();
        for t in wounded {
            if super::objectives::rescue::valid_for_report(cx, t)
                && add_targets(cx, LoopKind::Rescue, t)
                && first.is_none()
                && (!medic || t == me)
                && !rescuing
            {
                first = Some(("requestfirstaid", h));
            }
        }
        // Broken devices below the repair-icon threshold (half the repair
        // threshold).
        let broken = broken.get_or_insert_with(|| broken_devices(cx.world));
        for &(i, hull) in &*broken {
            if hull != Some(h) {
                continue;
            }
            if add_targets(
                cx,
                LoopKind::Repair {
                    skill: None,
                    prioritized: None,
                },
                i,
            ) && first.is_none()
                && !repairing
            {
                first = Some(("reportbrokendevices", h));
            }
        }
    }
    let Some((id, hull)) = first else {
        return;
    };
    // Crew-wide active order (fade-out from the prefab).
    let prefab = cx
        .world
        .get_resource::<CrewState>()
        .and_then(|c| c.prefabs.get(id).cloned());
    let Some(prefab) = prefab else {
        return;
    };
    let Some(hull_id) = super::items::id_of(cx.world, hull) else {
        return;
    };
    let fade = prefab.fade_out_time;
    let mut order = Order::new(prefab);
    order.giver = Some(cx.id());
    order.target = OrderTarget::Entity(hull_id);
    let mut new = false;
    if let Some(mut state) = cx.world.get_resource_mut::<CrewState>() {
        new = !state
            .active
            .iter()
            .any(|a| a.order.identifier() == id && a.order.target_entity() == Some(hull_id));
        crate::sim::crew::orders::add_active(&mut state.active, order, Some(fade), &|_, _| false);
    }
    if new {
        let line = if mad {
            "OrderDialog.mentalcase".to_owned()
        } else {
            format!("OrderDialog.{id}")
        };
        cx.say_at(&line, &[], Some(hull), 0.0, 0.0);
    }
}

/// The devices worn below half their repair threshold and the hulls they are
/// in, in list order. Few of the thousands of items, so these are looked up
/// first and their hulls after.
fn broken_devices(world: &World) -> Vec<(Entity, Option<Entity>)> {
    use crate::sim::repair::{ItemRepair, percent_of_default_max};
    crate::sim::having::having::<ItemRepair>(world, &world.resource::<EntityOrder>().items)
        .filter(|&i| {
            let percent = percent_of_default_max(world, i).unwrap_or(100.0);
            world.get::<ItemRepair>(i).is_some_and(|r| {
                r.units
                    .iter()
                    .any(|u| percent < u.def.repair_threshold / 2.0)
            })
        })
        .map(|i| (i, super::objectives::item_hull(world, i)))
        .collect()
}

/// `AddTargets` (§5.3): the first crew bot (list order) whose loop of this
/// type accepts the target receives it. Returns whether anyone did.
fn add_targets(cx: &mut Cx<'_>, kind: LoopKind, target: Entity) -> bool {
    let tag = match kind {
        LoopKind::FixLeaks { .. } => LoopTag::FixLeaks,
        LoopKind::Extinguish => LoopTag::Extinguish,
        LoopKind::Repair { .. } => LoopTag::Repair,
        LoopKind::PumpWater { .. } => LoopTag::PumpWater,
        LoopKind::FightIntruders { .. } => LoopTag::FightIntruders,
        LoopKind::Rescue => LoopTag::Rescue,
        _ => return false,
    };
    let me = cx.me();
    let team = crate::sim::info::team_of(cx.world, me);
    for s in cx.others {
        if s.controlled || !s.loops.contains(&tag) {
            continue;
        }
        if crate::sim::info::team_of(cx.world, s.e) != team {
            continue;
        }
        let active = cx
            .world
            .get::<Character>(s.e)
            .is_some_and(|c| c.alive && !c.incapacitated && !c.removed && c.enabled);
        if !active {
            continue;
        }
        let sub = cx.world.get::<Ragdoll>(s.e).and_then(|r| r.sub);
        let accepts = if tag == LoopTag::Rescue {
            super::objectives::rescue::accepts(cx.world, cx.others, s, target)
        } else {
            valid_target(cx.world, s.e, sub, &kind, target, &[])
        };
        if !accepts {
            continue;
        }
        let Some(mut rep) = cx.world.get_resource_mut::<Reported>() else {
            return false;
        };
        let list = rep.0.entry((s.e, tag)).or_default();
        if list.contains(&target) {
            continue;
        }
        list.push(target);
        return true;
    }
    false
}

/// Movement post-processing (§8.2) and facing (§8.3).
fn post_process(cx: &mut Cx<'_>, steering: Vec2, speed: f32) {
    let me = cx.me();
    let path_node = cx
        .brain
        .steering
        .path
        .as_ref()
        .and_then(|p| p.current())
        .map(|n| cx.graph.nodes[n].clone());
    let next_same_ladder =
        cx.brain
            .steering
            .path
            .as_ref()
            .is_some_and(|p| match (p.current(), p.next()) {
                (Some(a), Some(b)) => {
                    cx.graph.nodes[a].ladder.is_some()
                        && cx.graph.nodes[a].ladder == cx.graph.nodes[b].ladder
                }
                _ => false,
            });
    let mut tm = steering;
    let mut ignore = tm.y < -0.5 && tm.y.abs() > tm.x.abs();
    if cx.brain.steering.indoor
        && let Some(n) = &path_node
        && n.pos[1] < cx.body.bottom
    {
        let d = (cx.body.pos[1] - n.pos[1]) * 0.01;
        ignore = d < cx.body.impact_tolerance / 2.0;
    }
    if cx.body.climbing && next_same_ladder {
        tm = Vec2::new(0.0, if tm.y == 0.0 { 0.0 } else { tm.y.signum() });
    }
    if !cx.body.in_water {
        tm.y = tm.y.clamp(-1.0, 1.0);
    }
    // Movement limits (`animation.md` §4.2) after the accumulator clamp:
    // normalised in water, × the current speed, clamped to the temporary
    // limit of injuries, × the speed multiplier.
    let slow = cx.world.get::<Ragdoll>(me).map_or([0.0, 1.0], |rd| {
        [rd.anim.penalties.reduction, rd.anim.speed_multiplier]
    });
    tm = ai_movement(tm, speed, cx.body.in_water, cx.body.humanoid, slow);
    let dt = cx.dt;
    let flip = cx.brain.flip_timer <= 0.0;
    let keep_facing = std::mem::take(&mut cx.brain.keep_facing);
    let aiming = cx
        .world
        .get::<Interactor>(me)
        .is_some_and(|s| s.input.aim.held);
    if let Some(mut rd) = cx.world.get_mut::<Ragdoll>(me) {
        crate::sim::characters::anim::write_target_movement(&mut rd, tm);
        rd.ignore_platforms = ignore || rd.anim.state.climbing();
        if flip && !aiming && !keep_facing && tm.x.abs() > 0.1 && !rd.in_water {
            let dir = tm.x.signum();
            if rd.anim.target_dir != dir {
                rd.anim.target_dir = dir;
                cx.brain.flip_timer = FLIP_INTERVAL;
            }
        }
    }
    cx.brain.flip_timer -= dt;
}

/// The AI's movement limits (`ai-human.md` §8.2 step 2, `animation.md`
/// §4.1–§4.2): the clamped steering through the common limits with the
/// current speed; `slow` = the reduction by injuries, the speed multiplier.
pub fn ai_movement(
    steering: Vec2,
    speed: f32,
    in_water: bool,
    humanoid: bool,
    [reduction, mult]: [f32; 2],
) -> Vec2 {
    let max_reduction = match (humanoid, in_water) {
        (true, false) => 0.8,
        (true, true) | (false, false) => 0.5,
        (false, true) => 0.9,
    };
    crate::sim::characters::anim::movement_limits(
        steering,
        speed,
        in_water,
        reduction,
        max_reduction,
        mult,
    )
}

// ---------------------------------------------------------------------------
// Crew integration.

/// Gives a bot a task of its own; `make` gets the objective's number, which
/// is returned.
pub(crate) fn add_task(
    world: &mut World,
    e: Entity,
    make: impl FnOnce(u64) -> super::objective::Objective,
) -> Option<u64> {
    let mut ais = world.get_resource_mut::<HumanAis>()?;
    let c = ais.0.get_mut(&e)?;
    c.brain.uids += 1;
    let uid = c.brain.uids;
    c.manager.add(make(uid));
    c.brain.sort_timer = 0.0;
    Some(uid)
}

/// The bot still has this task.
pub(crate) fn has_task(world: &World, e: Entity, uid: u64) -> bool {
    world
        .get_resource::<HumanAis>()
        .and_then(|a| a.0.get(&e))
        .is_some_and(|c| c.manager.objectives.iter().any(|o| o.uid == uid))
}

/// Changes a bot's mind.
pub(crate) fn with_brain(world: &mut World, e: Entity, f: impl FnOnce(&mut Brain)) {
    if let Some(mut ais) = world.get_resource_mut::<HumanAis>()
        && let Some(c) = ais.0.get_mut(&e)
    {
        f(&mut c.brain);
    }
}

/// The objective manager sets an order (`ai-human.md` §11.9, §12.6 step 7)
/// and the bot replies.
pub(crate) fn set_order(world: &mut World, character: Entity, order: &Order) {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    if !world.resource::<HumanAis>().0.contains_key(&character) {
        if !wants_human_ai(world, character) {
            return;
        }
        let c = Controller::new(world, character);
        world.resource_mut::<HumanAis>().0.insert(character, c);
    }
    let list = world
        .get::<CurrentOrders>(character)
        .map(|o| o.0.clone())
        .unwrap_or_default();
    let is_bot = !controlled(world, character);
    let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&character) else {
        return;
    };
    let others = summaries(world);
    let reply = with_cx(world, character, &mut c, &graph, &others, |m, cx| {
        if !c_started(m) {
            m.create_autonomous(cx);
        }
        m.set_order(cx, order, &list)
    })
    .flatten();
    world.resource_mut::<HumanAis>().0.insert(character, c);
    dismiss_abandoned(world);
    if is_bot && let Some(line) = reply {
        let id = world.get::<Character>(character).map(|c| c.id);
        if let Some(id) = id {
            super::say(world, id, line, &[], 1.0, 0.0);
        }
    }
}

/// Sets (`Some`) or clears (`None`) a character's forced order
/// (`ai-human.md` §11.9), creating its controller when it has none yet.
/// `adjust` may tune the new objective. Returns false when the character
/// has no human AI or the order yields no objective.
pub(crate) fn set_forced_order(
    world: &mut World,
    character: Entity,
    order: Option<&Order>,
    adjust: impl FnOnce(&mut super::objective::Objective),
) -> bool {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return false;
    };
    if !world.resource::<HumanAis>().0.contains_key(&character) {
        if !wants_human_ai(world, character) {
            return false;
        }
        let c = Controller::new(world, character);
        world.resource_mut::<HumanAis>().0.insert(character, c);
    }
    let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&character) else {
        return false;
    };
    let others = summaries(world);
    let ok = with_cx(world, character, &mut c, &graph, &others, |m, cx| {
        if !c_started(m) {
            m.create_autonomous(cx);
        }
        match order {
            Some(o) => m.set_forced(cx, o, adjust),
            None => {
                m.clear_forced(cx);
                true
            }
        }
    })
    .unwrap_or(false);
    if ok && order.is_some() {
        c.started = true;
    }
    world.resource_mut::<HumanAis>().0.insert(character, c);
    ok
}

/// Lets `f` change what a character with a human AI is about to do; makes
/// the controller when there is none yet.
fn with_manager(world: &mut World, character: Entity, f: impl FnOnce(&mut Manager, &mut Cx<'_>)) {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    if !world.contains_resource::<HumanAis>() || !wants_human_ai(world, character) {
        return;
    }
    let known = world.resource_mut::<HumanAis>().0.remove(&character);
    let mut c = known.unwrap_or_else(|| Controller::new(world, character));
    let others = summaries(world);
    with_cx(world, character, &mut c, &graph, &others, |m, cx| {
        if !c_started(m) {
            m.create_autonomous(cx);
        }
        f(m, cx);
    });
    world.resource_mut::<HumanAis>().0.insert(character, c);
}

/// The character has another job now: what it does by itself follows from
/// that.
pub(crate) fn begin_anew(world: &mut World, character: Entity) {
    with_manager(world, character, |m, cx| {
        m.clear_forced(cx);
        m.create_autonomous(cx);
    });
}

/// While idle the character stays in this room; `None`: it walks about
/// again.
pub(crate) fn stay_in(world: &mut World, character: Entity, hull: Option<Entity>) {
    use super::objective::Kind;
    use abyssal_content::jobs::IdleBehavior;
    with_manager(world, character, |m, _| {
        for o in &mut m.objectives {
            if let Kind::Idle(i) = &mut o.kind {
                i.behavior = match hull {
                    Some(_) => IdleBehavior::StayInHull,
                    None => IdleBehavior::Active,
                };
                i.stay_hull = hull;
                i.reset();
            }
        }
    });
}

/// The character puts these things away, and looks for something to wear
/// that is none of them.
pub(crate) fn put_back(world: &mut World, character: Entity, items: &[Entity]) {
    use super::manager::LOWEST_ORDER;
    use super::objective::{Kind, Objective};
    use super::objectives::{get_item::GetItem, stowing::StowItem};
    with_manager(world, character, |m, cx| {
        for &i in items {
            let uid = cx.uid();
            let mut o = StowItem::objective(uid, i, true);
            o.base_priority = LOWEST_ORDER + 1.0;
            m.add(o);
        }
        let mut g = GetItem::tags(&["clothing"], true);
        g.wear = true;
        g.ignored = items.to_vec();
        let uid = cx.uid();
        let mut o = Objective::new(uid, "getitem", Kind::GetItem(Box::new(g)));
        o.base_priority = LOWEST_ORDER;
        m.add(o);
    });
}

fn summaries(world: &World) -> Vec<Summary> {
    let chars = world.resource::<EntityOrder>().characters.clone();
    chars
        .iter()
        .filter_map(|&e| {
            let c = world.resource::<HumanAis>().0.get(&e)?;
            Some(Summary::of(e, &c.manager, controlled(world, e)))
        })
        .collect()
}

/// Adds an "escape from handcuffs" objective (`ai-objectives.md` §16),
/// creating the controller when the character has none yet.
pub(crate) fn add_escape(world: &mut World, character: Entity, switch: bool, instantly: bool) {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    if !world.resource::<HumanAis>().0.contains_key(&character) {
        if !wants_human_ai(world, character) {
            return;
        }
        let c = Controller::new(world, character);
        world.resource_mut::<HumanAis>().0.insert(character, c);
    }
    let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&character) else {
        return;
    };
    let others = summaries(world);
    with_cx(world, character, &mut c, &graph, &others, |m, cx| {
        if !c_started(m) {
            m.create_autonomous(cx);
        }
        let uid = cx.uid();
        m.add(super::objective::Objective::new(
            uid,
            "escape handcuffs",
            Kind::Escape(Box::new(super::objectives::escape::Escape::new(
                switch, instantly,
            ))),
        ));
    });
    world.resource_mut::<HumanAis>().0.insert(character, c);
}

/// Controller reset when the player leaves the character (§11.8).
pub(crate) fn controller_reset(world: &mut World, character: Entity) {
    let Some(graph) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&character) else {
        return;
    };
    let others = summaries(world);
    with_cx(world, character, &mut c, &graph, &others, |m, cx| {
        cx.brain.steering.reset();
        cx.brain.steering.reset_path();
        if c_started(m) {
            m.controller_reset(cx);
        }
    });
    world.resource_mut::<HumanAis>().0.insert(character, c);
}

/// Orders whose objective was abandoned or completed dismiss themselves
/// (§11.9 self-dismissal, single player: through the character without
/// speech).
pub(crate) fn take_self_dismissals(world: &mut World) -> Vec<(Entity, Order)> {
    let Some(mut ais) = world.get_resource_mut::<HumanAis>() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (e, c) in ais.0.iter_mut() {
        for o in c.manager.take_abandoned_orders() {
            out.push((*e, o));
        }
    }
    out.sort_by_key(|(e, _)| e.index());
    out
}

/// Applies the self-dismissals of abandoned or completed order objectives.
pub(crate) fn dismiss_abandoned(world: &mut World) {
    for (e, order) in take_self_dismissals(world) {
        crate::sim::crew::self_dismiss(world, e, &order);
    }
}

/// Player reports (§5.4): the report's hull feeds the crew's targets.
pub(crate) fn player_report(world: &mut World, identifier: &str, hull: Entity) {
    // Propagation of the hull's safety to the player's crew (§5.4, §4.4).
    use abyssal_content::jobs::Team;
    let sub = world.get::<HullState>(hull).map(|h| h.sub);
    let theirs = sub.map_or(Team::None, |s| super::conduct::sub_team(world, s));
    let duel = crate::sim::pvp::duel(world).is_some();
    let team = if duel && theirs == Team::Team2 {
        Team::Team2
    } else {
        Team::Team1
    };
    propagate(world, None, team, &[hull]);
    let kind = match identifier {
        "reportfire" => LoopKind::Extinguish,
        "reportbreach" => LoopKind::FixLeaks { prioritized: None },
        "reportbrokendevices" => LoopKind::Repair {
            skill: None,
            prioritized: None,
        },
        "reportintruders" => LoopKind::FightIntruders { anywhere: false },
        "requestfirstaid" => LoopKind::Rescue,
        _ => return,
    };
    let targets: Vec<Entity> = match &kind {
        LoopKind::Extinguish => vec![hull],
        LoopKind::FixLeaks { .. } => world
            .get::<HullState>(hull)
            .map(|s| s.gaps.clone())
            .unwrap_or_default(),
        LoopKind::Repair { .. } => world
            .resource::<EntityOrder>()
            .items
            .clone()
            .into_iter()
            .filter(|&i| super::objectives::item_hull(world, i) == Some(hull))
            .collect(),
        // Intruders and the wounded.
        _ => world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .copied()
            .filter(|&c| {
                world
                    .get::<Character>(c)
                    .is_some_and(|c| c.hull == Some(hull))
            })
            .collect(),
    };
    let tag = match kind {
        LoopKind::Extinguish => LoopTag::Extinguish,
        LoopKind::FixLeaks { .. } => LoopTag::FixLeaks,
        LoopKind::Repair { .. } => LoopTag::Repair,
        LoopKind::Rescue => LoopTag::Rescue,
        _ => LoopTag::FightIntruders,
    };
    let all = summaries(world);
    let bots: Vec<&Summary> = all
        .iter()
        .filter(|s| !s.controlled && s.loops.contains(&tag))
        .collect();
    for t in targets {
        for s in &bots {
            let b = s.e;
            let sub = world.get::<Ragdoll>(b).and_then(|r| r.sub);
            let accepts = if tag == LoopTag::Rescue {
                super::objectives::rescue::accepts(world, &all, s, t)
            } else {
                valid_target(world, b, sub, &kind, t, &[])
            };
            if !accepts {
                continue;
            }
            let mut rep = world.resource_mut::<Reported>();
            let list = rep.0.entry((b, tag)).or_default();
            if !list.contains(&t) {
                list.push(t);
            }
        }
    }
}
