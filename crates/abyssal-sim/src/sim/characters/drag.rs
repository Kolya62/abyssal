// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One character holding another: who may grab or treat whom, the
//! selected-character relation and its bookkeeping, the reach check, and
//! the drag step of the animation controllers.
//!
//! Rules: docs/specs/cpr-and-dragging.md §1 (predicates), §2 (selecting,
//! holding, release causes, the reach check), §3 (humanoid drag step);
//! docs/specs/animation.md §16.8 (non-humanoid dragging and eating).
//!
//! Design: the relation lives in [`Interactor::selected_character`] and
//! [`Interactor::selected_by`]; every change goes through [`select`],
//! [`release`] or [`clear`]. The controllers pass needs both bodies at
//! once, so [`prepare`] collects every hold before the pass ([`Hold`]:
//! the target, the facts that need the world, and the authority
//! line-of-sight results), the pass hands the target's components to the
//! holder's controller ([`Held`]), and [`finish`] applies the releases the
//! drag step asked for afterwards.

use abyssal_core::collections::HashMap;

use abyssal_content::characters::LimbType;
use abyssal_content::talents::program::Trigger;
use abyssal_physics::{JointKind, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, Mut, World};

use super::anim::{Animator, enable_pull, lerp_v, limb_any, set_pull_target};
use super::math::{dot, len, mul};
use super::ragdoll::{Limb, Ragdoll, pose};
use super::update::{Cx, sign};
use super::{Character, DISPLAY_TO_SIM};
use crate::sim::interaction::reach::{self, Spaces};
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::talents::{AbilityObject, raise};
use crate::sim::{EntityOrder, Physics};

/// Max hold distance between the two characters (px, §2.5).
// Matches original behaviour: 200 px, with the closest-limb fallback.
pub const MAX_HOLD_DISTANCE: f32 = 200.0;
/// The closest-limb fallback of the reach check (m, §2.5).
pub const CLOSEST_LIMB_RANGE: f32 = 2.0;
/// A conscious target breaks free beyond this distance (m, §3.3 step 4).
pub const BREAK_FREE_DISTANCE: f32 = 1.4;
/// Health-key reach (px, §1 `CanBeHealedBy`).
pub const HEAL_REACH: f32 = 160.0;
/// Max force of the holder's pulling hands and forearm targets (§3.3).
const HAND_FORCE: f32 = 5000.0;
/// Max force pulling a target's torso or main limb (§3.3 step 2.6).
const TORSO_TARGET_FORCE: f32 = 200.0;
/// Max force of the ladder drag (§3.2).
const LADDER_FORCE: f32 = 5000.0;
/// Ladder drag offsets (m, §3.2).
const LADDER_OFFSET: f32 = 0.2;
/// A dragged bot steps this far beside the holder (m, §3.3 step 6).
const BOT_SIDE: f32 = 0.5;
/// … unless the step is shorter than this (squared m).
const BOT_DEAD_ZONE_SQ: f32 = 0.01;
/// Flip lock of a dragged bot facing the holder (s).
const FLIP_LOCK: f64 = 0.5;

// ---------------------------------------------------------------------------
// §1 predicates.

/// Incapacitated: unconscious or paralysed; dead characters count too.
pub fn incapacitated(ch: &Character) -> bool {
    !ch.alive || ch.incapacitated
}

/// Knocked down: stun above 1 s or incapacitated (a short stun does not
/// count, §10 quirk 7).
pub fn knocked_down(ch: &Character) -> bool {
    ch.stun > 1.0 || incapacitated(ch)
}

/// Knocked down or ragdolled (ropes do not exist yet).
pub fn knocked_down_or_ragdolled(ch: &Character) -> bool {
    ch.ragdolled || knocked_down(ch)
}

/// Hands locked (handcuffs, §2.6).
pub fn hands_locked(rd: &Ragdoll) -> bool {
    rd.hands_locked()
}

/// At least one hand limb is left.
pub fn has_hand(rd: &Ragdoll) -> bool {
    !reach::hands_lost(rd)
}

/// `IsDraggable`: not removed, or the ragdoll param `draggable` (always
/// true for a live character, §10 quirk 4).
pub fn is_draggable(ch: &Character, rd: &Ragdoll) -> bool {
    !ch.removed || rd.params.draggable
}

/// A bot (a human AI character nobody controls).
fn is_bot(world: &World, e: Entity) -> bool {
    world.get::<Character>(e).is_some_and(|c| c.input.is_none())
        && world
            .get_resource::<crate::sim::ai::HumanAis>()
            .is_some_and(|a| a.0.contains_key(&e))
}

/// `CanBeDraggedBy(target, holder)` (§1). The friendly-access rule needs
/// behaviour that does not exist yet (hook: false).
pub fn can_be_dragged_by(world: &World, target: Entity, holder: Entity) -> bool {
    let (Some(tch), Some(trd)) = (world.get::<Character>(target), world.get::<Ragdoll>(target))
    else {
        return false;
    };
    let Some(hrd) = world.get::<Ragdoll>(holder) else {
        return false;
    };
    if target == holder || !is_draggable(tch, trd) || !has_hand(hrd) {
        return false;
    }
    // A friendly pet, unless it is up to something (`pets.md` §5).
    let teams = [holder, target].map(|c| crate::sim::info::team_of(world, c));
    if crate::sim::talents::is_pet(world, target)
        && crate::sim::ai::hulls::teams_friendly(teams[0], teams[1])
    {
        return world
            .get_resource::<crate::sim::ai::enemy::EnemyAis>()
            .and_then(|a| a.0.get(&target))
            .is_none_or(|en| !crate::sim::pets::aggressive(en.state));
    }
    knocked_down_or_ragdolled(tch)
        || hands_locked(trd)
        || (is_bot(world, target)
            && crate::sim::info::team_of(world, target) == crate::sim::info::team_of(world, holder))
}

/// May `who` use the inventory of `owner`, distance aside (`inventory.md`
/// §6.13, level "bots and pets")? The friendly-access rule needs behaviour
/// that does not exist yet (hook: false).
pub fn inventory_open_to(world: &World, owner: Entity, who: Entity) -> bool {
    let (Some(ch), Some(rd)) = (world.get::<Character>(owner), world.get::<Ragdoll>(owner)) else {
        return false;
    };
    let slots = world
        .get_resource::<crate::sim::inventory::Inventories>()
        .and_then(|s| s.get(s.character_inventory(ch.id)?))
        .and_then(|i| match &i.kind {
            crate::sim::inventory::Kind::Character(slots) => Some(slots),
            crate::sim::inventory::Kind::Item(_) => None,
        });
    let Some(slots) = slots.filter(|_| !ch.removed) else {
        return false;
    };
    if !slots.accessible_when_alive && ch.alive {
        return owner == who && slots.accessible_by_owner;
    }
    let teams = [owner, who].map(|c| crate::sim::info::team_of(world, c));
    owner == who
        || !ch.alive
        || knocked_down_or_ragdolled(ch)
        || reach::hands_disabled(rd)
        || (is_bot(world, owner) && teams[0] == teams[1])
        || (crate::sim::talents::is_pet(world, owner)
            && crate::sim::ai::hulls::friendly(world, who, owner))
}

impl crate::sim::Simulation {
    /// [`inventory_open_to`] for ids.
    pub fn inventory_open_to(&self, owner: crate::EntityId, who: crate::EntityId) -> bool {
        let world = self.world();
        let index = world.resource::<crate::sim::EntityIndex>();
        match (index.get(owner), index.get(who)) {
            (Some(o), Some(w)) => inventory_open_to(world, o, w),
            _ => false,
        }
    }
}

/// `CanBeHealedBy(target, healer)` (§1): the healer can act with a hand
/// and is not climbing; the target has an enabled health window and is
/// friendly or draggable; within 160 px (no sight check).
pub fn can_be_healed_by(world: &World, target: Entity, healer: Entity) -> bool {
    if target == healer {
        return false;
    }
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, healer, &spaces) else {
        return false;
    };
    let Some(hrd) = world.get::<Ragdoll>(healer) else {
        return false;
    };
    if hrd.anim.state.climbing() || !who.can_interact || !has_hand(hrd) {
        return false;
    }
    let Some(id) = world.get::<Character>(target).map(|c| c.id) else {
        return false;
    };
    let window = world
        .get_resource::<super::health::Healths>()
        .and_then(|h| h.0.get(&id))
        .is_some_and(|h| h.params.use_health_window);
    // Service NPCs have their health window disabled
    // (`npc-interactions.md` §2.1 step 3).
    if !window || crate::sim::npcs::health_window_disabled(world, target) {
        return false;
    }
    let friendly = crate::sim::ai::hulls::friendly(world, target, healer);
    if !friendly && !can_be_dragged_by(world, target, healer) {
        return false;
    }
    crate::sim::interaction::act::within(world, &who, target, &spaces, HEAL_REACH)
}

/// An ability flag of a character's health (talents, afflictions).
pub(crate) fn ability_flag(world: &World, e: Entity, flag: &str) -> bool {
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return false;
    };
    let (Some(h), Some(reg)) = (
        world.get_resource::<super::health::Healths>(),
        world.get_resource::<super::health::AfflictionRegistry>(),
    ) else {
        return false;
    };
    h.0.get(&id).is_some_and(|h| h.has_flag(&reg.0, flag))
}

/// The holder may move normally while dragging (`MoveNormallyWhileDragging`
/// or "allow running while encumbered").
fn moves_normally(world: &World, holder: Entity) -> bool {
    ability_flag(world, holder, "movenormallywhiledragging")
        || ability_flag(world, holder, "allowrunningwhileencumbered")
}

/// `CanRunWhileDragging(holder)` (§1).
pub fn can_run_while_dragging(world: &World, holder: Entity) -> bool {
    let Some(t) = selected(world, holder) else {
        return true;
    };
    let (Some(tch), Some(trd)) = (world.get::<Character>(t), world.get::<Ragdoll>(t)) else {
        return true;
    };
    if !is_draggable(tch, trd) {
        return true;
    }
    if !incapacitated(tch) && tch.stun <= 0.0 {
        return false;
    }
    moves_normally(world, holder)
}

// ---------------------------------------------------------------------------
// §2 the relation.

/// The character `holder` holds.
pub fn selected(world: &World, holder: Entity) -> Option<Entity> {
    world.get::<Interactor>(holder)?.selected_character
}

/// §2.3: sets the holder's selected character with the bookkeeping of the
/// selected-by side.
fn set_relation(world: &mut World, holder: Entity, new: Option<Entity>) {
    let Some(old) = world
        .get::<Interactor>(holder)
        .map(|s| s.selected_character)
    else {
        return;
    };
    if old == new {
        return;
    }
    use crate::sim::scripting::{Arg, SELECT_CHARACTER, Target, around};
    let this = |_: &World| {
        let value = Arg::from(new.map(Target::Character));
        (
            Arg::Thing(Target::Character(holder)),
            vec![("value", value)],
        )
    };
    around(world, SELECT_CHARACTER, this, |world, _| {
        relate(world, holder, old, new);
    });
}

fn relate(world: &mut World, holder: Entity, old: Option<Entity>, new: Option<Entity>) {
    if let Some(mut st) = world.get_mut::<Interactor>(holder) {
        st.selected_character = new;
    }
    if let Some(t) = old {
        // The first other character (list order) that still holds it.
        let order = world
            .get_resource::<EntityOrder>()
            .map(|o| o.characters.clone())
            .unwrap_or_default();
        let other = order.into_iter().find(|&c| {
            c != holder
                && world
                    .get::<Interactor>(c)
                    .is_some_and(|s| s.selected_character == Some(t))
        });
        if let Some(mut st) = world.get_mut::<Interactor>(t) {
            st.selected_by = other;
        }
    }
    if let Some(n) = new
        && let Some(mut st) = world.get_mut::<Interactor>(n)
    {
        st.selected_by = Some(holder);
    }
    let mut about = AbilityObject {
        character: new,
        ..AbilityObject::default()
    };
    raise(world, holder, Trigger::OnLootCharacter, &mut about);
    if let Some(body) = new {
        crate::sim::purse::loot(world, holder, body);
    }
}

/// `select(holder, target)` (§2.2): nothing for none or oneself.
pub fn select(world: &mut World, holder: Entity, target: Entity) {
    if target == holder || world.get::<Character>(target).is_none() {
        return;
    }
    set_relation(world, holder, Some(target));
}

/// `release(holder)` (§2.2): a target without input gets its pull joints
/// reset (a conscious one keeps them).
pub fn release(world: &mut World, holder: Entity) {
    let Some(t) = selected(world, holder) else {
        return;
    };
    let reset = world
        .get::<Character>(t)
        .is_some_and(|c| !c.input_allowed());
    if reset && world.contains_resource::<Physics>() {
        world.resource_scope(|world, mut physics: Mut<Physics>| {
            if let Some(rd) = world.get::<Ragdoll>(t) {
                rd.reset_pull_joints(physics.0.solver_mut());
            }
        });
    }
    set_relation(world, holder, None);
}

/// The "cannot act" path (§2.4: the holder ragdolls, dies, is stunned or
/// incapacitated): the relation is cleared without touching the joints
/// (§10 quirk 5).
pub fn clear(world: &mut World, holder: Entity) {
    set_relation(world, holder, None);
}

/// Every holder of a removed character lets go (§2.4).
pub fn release_holders_of(world: &mut World, target: Entity) {
    let order = world
        .get_resource::<EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default();
    for c in order {
        if selected(world, c) == Some(target) {
            set_relation(world, c, None);
        }
    }
}

/// The body's max extent from its origin (m): the reach check's limb size.
fn max_extent(l: &Limb) -> f32 {
    if l.radius > 0.0 {
        l.width.max(l.height) / 2.0 + l.radius
    } else {
        (l.width / 2.0).hypot(l.height / 2.0)
    }
}

/// Distance from a point (the ragdoll's space, m) to the closest
/// non-severed limb, minus that limb's extent; 0 at the first limb that
/// contains it (§2.5).
pub fn closest_limb_distance(solver: &Solver, rd: &Ragdoll, point: Vec2) -> f32 {
    let mut best = f32::INFINITY;
    for l in rd.limbs.iter().filter(|l| !l.severed) {
        let d = len(point - pose(solver, l.body).position) - max_extent(l);
        if d <= 0.0 {
            return 0.0;
        }
        best = best.min(d);
    }
    best
}

/// The reach check of every holder (§2.5, the character `Control` step):
/// a removed target, or one farther than 200 px whose closest limb is
/// farther than 2 m, is released.
pub(crate) fn reach_check(world: &mut World) {
    let order = world
        .get_resource::<EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default();
    let spaces = Spaces::capture(world);
    let mut releases = Vec::new();
    {
        let Some(physics) = world.get_resource::<Physics>() else {
            return;
        };
        let solver = physics.0.solver();
        for &c in &order {
            let Some(t) = selected(world, c) else {
                continue;
            };
            let removed = world.get::<Character>(t).is_none_or(|ch| ch.removed);
            if removed {
                releases.push(c);
                continue;
            }
            let (Some(crd), Some(trd)) = (world.get::<Ragdoll>(c), world.get::<Ragdoll>(t)) else {
                continue;
            };
            let (Some(cp), Some(tp)) = (crd.collider_pose(solver), trd.collider_pose(solver))
            else {
                continue;
            };
            let cw = spaces.to_world(cp.position, crd.sub);
            let tw = spaces.to_world(tp.position, trd.sub);
            let d2 = (cw[0] - tw[0]).powi(2) + (cw[1] - tw[1]).powi(2);
            if d2 <= MAX_HOLD_DISTANCE * MAX_HOLD_DISTANCE {
                continue;
            }
            let local = spaces.to_solver(cw, trd.sub);
            if closest_limb_distance(solver, trd, local) > CLOSEST_LIMB_RANGE {
                releases.push(c);
            }
        }
    }
    for c in releases {
        release(world, c);
    }
}

/// Writes `CanRunWhileDragging` of every character for the control step.
pub(crate) fn refresh_run_flags(world: &mut World) {
    let order = world
        .get_resource::<EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default();
    let flags: Vec<(Entity, bool)> = order
        .iter()
        .map(|&c| (c, can_run_while_dragging(world, c)))
        .collect();
    for (c, f) in flags {
        if let Some(mut rd) = world.get_mut::<Ragdoll>(c) {
            rd.anim.run_while_dragging = f;
        }
    }
}

// ---------------------------------------------------------------------------
// The controllers pass.

/// What the drag step needs about one hold that only the world knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Hold {
    /// The held character.
    pub target: Entity,
    /// The target's selected or secondary item is a pose-controlling
    /// controller (§3.1 step 4).
    pub pose_controlled: bool,
    /// The target is an AI character nobody controls locally.
    pub target_ai: bool,
    /// The holder moves normally while dragging (ability flags).
    pub move_normally: bool,
    /// The target is unconscious (health; CPR's stop check).
    pub target_unconscious: bool,
    /// Authority line of sight from each pulling hand (left, right) to its
    /// target limb is blocked (§3.3 step 2.3).
    pub blocked: [bool; 2],
    /// Authority line of sight from a non-humanoid holder's mouth to the
    /// target is blocked (`animation.md` §16.8).
    pub mouth_blocked: bool,
    /// The holder may eat the target (species `caneat`).
    pub can_eat: bool,
    /// The holder's `eatingspeed`.
    pub eating_speed: f32,
}

/// The target's components, lent to the holder's controller.
pub struct Held<'a> {
    /// The hold facts.
    pub hold: &'a Hold,
    /// The target.
    pub ch: &'a mut Character,
    /// The target's body.
    pub rd: &'a mut Ragdoll,
}

/// What the pass asks of the world afterwards.
#[derive(Debug, Default)]
pub(crate) struct PassResult {
    /// Holders whose hold broke (released with [`release`]).
    pub releases: Vec<Entity>,
    /// CPR ticks to finish on the health side, in order.
    pub cpr: Vec<super::cpr::CprTick>,
    /// Eating ticks to finish on the health side, in order.
    pub eating: Vec<EatTick>,
}

/// One tick of eating a dead target (the health side of
/// `animation.md` §16.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EatTick {
    /// The eater.
    pub holder: Entity,
    /// The eaten.
    pub target: Entity,
    /// `eatingspeed` / (√max(target mass, 1)·10).
    pub speed: f32,
    /// A bite this tick (`bite`).
    pub bite: bool,
}

/// The target limbs of a drag (§3.1 step 2): left and right grab limbs
/// (forearms, else torso, else main limb) and the torso.
pub(crate) fn grab_limbs(trd: &Ragdoll) -> (Option<usize>, Option<usize>, Option<usize>) {
    let torso = limb_any(trd, LimbType::Torso).or_else(|| trd.main_limb());
    let left = limb_any(trd, LimbType::LeftForearm).or(torso);
    let right = limb_any(trd, LimbType::RightForearm).or(torso);
    (left, right, torso)
}

/// The limb hand `i` pulls (§3.3 step 2.1).
pub(crate) fn pulled_limb(
    trd: &Ragdoll,
    i: usize,
    left: Option<usize>,
    right: Option<usize>,
    torso: Option<usize>,
) -> Option<usize> {
    let ok = |l: Option<usize>| l.filter(|&l| trd.limbs.get(l).is_some_and(|x| !x.severed));
    let (a, b) = if i == 0 { (left, right) } else { (right, left) };
    ok(a).or(ok(b)).or(torso)
}

/// What the controllers need of held and used items.
fn in_hand(world: &World, e: Entity, spaces: &Spaces) -> super::anim::InHand {
    let Some(st) = world.get::<Interactor>(e) else {
        return super::anim::InHand::default();
    };
    let held = crate::sim::weapons::hold::hand_items(world, e);
    let seat = st.secondary.and_then(|s| world.get::<ItemInteract>(s));
    let seated = st.selected.is_some()
        && seat.is_some_and(|s| {
            s.def.first_controller().is_some_and(|c| c.controls_pose())
                && s.controllers.first().is_some_and(|c| c.user_in_position)
        });
    super::anim::InHand {
        aim: st.input.aim.held,
        full: held.map(|i| i.is_some()),
        controls_pose: held.map(|i| {
            i.is_some_and(|i| {
                crate::sim::weapons::hold::holdable_def(world, i).is_some_and(|d| d.control_pose)
            })
        }),
        used: st
            .selected
            .and_then(|i| reach::item_geo(world, i, spaces))
            .map(|g| g.rect.center()),
        seated,
        rope: world
            .get::<crate::sim::ropes::RopeFlags>(e)
            .is_some_and(|f| f.holding),
    }
}

/// Collects every hold before the controllers pass, marks held ragdolls,
/// and runs the authority line-of-sight checks.
pub(crate) fn prepare(world: &mut World, entities: &[Entity]) -> HashMap<Entity, Hold> {
    let mut dragged = Vec::new();
    for &e in entities {
        let held = world
            .get::<Interactor>(e)
            .and_then(|s| s.selected_by)
            .is_some_and(|h| selected(world, h) == Some(e));
        dragged.push((e, held));
    }
    for (e, d) in dragged {
        if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
            rd.dragged = d;
        }
    }
    let spaces = Spaces::capture(world);
    for &e in entities {
        let hand = in_hand(world, e, &spaces);
        if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
            rd.anim.hand = hand;
        }
    }
    let mut out = HashMap::default();
    for &e in entities {
        let Some(t) = selected(world, e) else {
            continue;
        };
        if t == e || world.get::<Character>(t).is_none() {
            continue;
        }
        let pose_controlled = world.get::<Interactor>(t).is_some_and(|s| {
            [s.selected, s.secondary].into_iter().flatten().any(|i| {
                world
                    .get::<ItemInteract>(i)
                    .and_then(|ii| ii.def.first_controller().map(|c| c.controls_pose()))
                    .unwrap_or(false)
            })
        });
        let target_ai = world.get::<Character>(t).is_some_and(|c| c.input.is_none());
        let target_unconscious = world
            .get::<Character>(t)
            .and_then(|c| {
                let h = world
                    .get_resource::<super::health::Healths>()?
                    .0
                    .get(&c.id)?;
                let reg = world.get_resource::<super::health::AfflictionRegistry>()?;
                Some(h.unconscious(&reg.0))
            })
            .unwrap_or_else(|| world.get::<Character>(t).is_some_and(incapacitated));
        let (blocked, mouth_blocked) = sight(world, e, t, &spaces);
        let can_eat = world.get::<Interactor>(e).is_some_and(|s| s.can_eat_param);
        let eating_speed = world.get::<Interactor>(e).map_or(0.0, |s| s.eating_speed);
        out.insert(
            e,
            Hold {
                target: t,
                pose_controlled,
                target_ai,
                move_normally: moves_normally(world, e),
                target_unconscious,
                blocked,
                mouth_blocked,
                can_eat,
                eating_speed,
            },
        );
    }
    out
}

/// The authority sight checks of one hold: from each pulling hand to its
/// target limb (humanoids) and from the mouth to the target's main limb
/// (others), in the holder's space, ignoring submarines.
fn sight(world: &World, e: Entity, t: Entity, spaces: &Spaces) -> ([bool; 2], bool) {
    let mut blocked = [false; 2];
    let mut mouth = false;
    let (Some(rd), Some(trd), Some(physics)) = (
        world.get::<Ragdoll>(e),
        world.get::<Ragdoll>(t),
        world.get_resource::<Physics>(),
    ) else {
        return (blocked, mouth);
    };
    let solver = physics.0.solver();
    let into_holder = |p: Vec2| spaces.to_solver(spaces.to_world(p, trd.sub), rd.sub);
    let humanoid = world.get::<Character>(e).is_some_and(|c| c.humanoid);
    if humanoid {
        let (left, right, torso) = grab_limbs(trd);
        for (i, hand) in [LimbType::LeftHand, LimbType::RightHand]
            .into_iter()
            .enumerate()
        {
            let (Some(h), Some(l)) = (
                rd.limb_of_type(hand),
                pulled_limb(trd, i, left, right, torso),
            ) else {
                continue;
            };
            let from = pose(solver, rd.limbs[h].body).position;
            let to = into_holder(pose(solver, trd.limbs[l].body).position);
            blocked[i] = reach::ray(world, from, to).is_some();
        }
    } else {
        let from = if rd.simple_physics {
            rd.collider_pose(solver).map(|p| p.position)
        } else {
            rd.limb_of_type(LimbType::Head)
                .map(|h| pose(solver, rd.limbs[h].body).position)
        };
        let to = trd
            .main_limb()
            .map(|m| into_holder(pose(solver, trd.limbs[m].body).position));
        if let (Some(a), Some(b)) = (from, to) {
            mouth = reach::ray(world, a, b).is_some();
        }
    }
    (blocked, mouth)
}

/// Applies the releases the pass asked for.
pub(crate) fn finish(world: &mut World, result: &PassResult) {
    for &h in &result.releases {
        release(world, h);
    }
}

/// The bite boundary of the eat timer (`animation.md` §16.8): an integer
/// was just crossed with the previous fraction strictly above 0.5, both
/// fractions in f32 (`step` = dt × eat speed).
pub fn bite(timer: f32, step: f32) -> bool {
    let frac = |v: f32| v - v.floor();
    frac(timer) < 0.5 && frac(timer - step) > 0.5
}

/// The joints a bite may sever: not severed, `canbesevered`, both limbs
/// still attached.
fn severable_joints(rd: &Ragdoll) -> Vec<usize> {
    rd.joints
        .iter()
        .enumerate()
        .filter_map(|(i, j)| {
            let j = j.as_ref()?;
            let attached = |l: usize| rd.limbs.get(l).is_some_and(|x| !x.severed);
            (j.can_be_severed && !j.severed && attached(j.limb_a) && attached(j.limb_b))
                .then_some(i)
        })
        .collect()
}

/// The health side of eating a dead target (`animation.md` §16.8), in
/// the draw order A, [A's hit], B, [B's hit], [sever]: gate A (< pf/6) is
/// a cosmetic `internaldamage` hit and gate B (< pf) a cosmetic `bleeding`
/// hit of `eatingspeed` on the main limb at the character's position. A
/// cosmetic hit draws and builds its result but never changes the health;
/// it is reported for the client's particles and blood decal
/// ([`super::health::HealthEvent::LimbHit`]). At a bite a random
/// severable joint is severed, or with none left the target is removed and
/// the eater lets go; a pet is fed (`pets.md` §7). Eating heals the eater.
pub(crate) fn finish_eating(world: &mut World, ticks: &[EatTick]) {
    use abyssal_core::random::value;
    for t in ticks {
        let eating_speed = world
            .get::<Interactor>(t.holder)
            .map_or(0.0, |s| s.eating_speed);
        let regeneration = world
            .get_resource::<crate::sim::ai::enemy::EnemyAis>()
            .and_then(|a| a.0.get(&t.holder))
            .map_or(0.0, |en| en.regen_when_eating);
        crate::sim::ai::enemy::eating::nourish(world, t.holder, regeneration);
        let pf = (t.speed / 2.0).clamp(0.02, 0.5);
        for (gate, affliction) in [(pf / 6.0, "internaldamage"), (pf, "bleeding")] {
            let hit = {
                let mut rng = world.resource_mut::<crate::sim::Unsynced>();
                value(&mut rng.0) < gate
            };
            if hit && eating_speed > 0.0 {
                cosmetic_hit(world, t.target, affliction, eating_speed);
            }
        }
        if !t.bite {
            continue;
        }
        let joints = world
            .get::<Ragdoll>(t.target)
            .map_or(Vec::new(), severable_joints);
        if joints.is_empty() {
            // Small monsters leave what the victim carried.
            let mass = |e| world.get::<Ragdoll>(e).map_or(0.0, |rd| rd.mass);
            if mass(t.holder) < mass(t.target) {
                for item in crate::sim::ai::items::inventory_items(world, t.target) {
                    crate::sim::ai::items::drop_item(world, t.target, item);
                }
            }
            release(world, t.holder);
            super::remove_entity(world, t.target);
            crate::sim::pets::ate_corpse(world, t.holder);
            continue;
        }
        let n = joints.len() as i32;
        let k = {
            let mut rng = world.resource_mut::<crate::sim::Unsynced>();
            abyssal_core::random::range_i32(&mut rng.0, 0, n).clamp(0, n - 1)
        };
        super::sever::break_joint(world, t.target, joints[k as usize]);
    }
}

/// One cosmetic hit of eating (`animation.md` §16.8).
fn cosmetic_hit(world: &mut World, target: Entity, affliction: &str, strength: f32) {
    super::health::with_healths(world, &[target], |hc, _, rd, env, solver| {
        let (Some(limb), Some(prefab)) = (rd.main_limb(), hc.reg.index(affliction)) else {
            return;
        };
        let point = rd.collider_pose(solver).map(|p| {
            let o = env.sub_position(rd.sub);
            [
                p.position.x * super::SIM_TO_DISPLAY + o[0],
                p.position.y * super::SIM_TO_DISPLAY + o[1],
            ]
        });
        let hit = super::health::LimbHit {
            point,
            ..super::health::LimbHit::default()
        };
        let a = super::health::AttackAffliction::new(prefab, strength);
        hc.health
            .cosmetic_hit(hc.reg, hc.rng, hc.body, limb, &[a], &hit);
    });
}

// ---------------------------------------------------------------------------
// §3 the humanoid drag step.

/// Sets a limb's pull joint max force (kept afterwards, like the original).
pub(crate) fn set_pull_force(solver: &mut Solver, limb: &Limb, force: f32) {
    let Some(j) = limb.pull_joint else {
        return;
    };
    if let Some(joint) = solver.joint_mut(j)
        && let JointKind::Mouse(m) = joint.kind_mut()
    {
        m.set_max_force(force);
    }
}

/// Pull joint on, target and max force.
fn pull_to(solver: &mut Solver, limb: &Limb, target: Vec2, force: f32) {
    enable_pull(solver, limb);
    set_pull_target(solver, limb, target);
    set_pull_force(solver, limb, force);
}

/// Target space → holder space (m).
fn shift_of(cx: &Cx<'_>, rd: &Ragdoll, trd: &Ragdoll) -> Vec2 {
    let a = cx.env.sub_position(trd.sub);
    let b = cx.env.sub_position(rd.sub);
    Vec2::new(
        (a[0] - b[0]) * DISPLAY_TO_SIM,
        (a[1] - b[1]) * DISPLAY_TO_SIM,
    )
}

/// The world anchor of the joint linking a side's upper arm to the torso
/// (or waist): the shoulder.
fn shoulder(solver: &Solver, rd: &Ragdoll, arm: LimbType) -> Option<Vec2> {
    let a = rd.limb_of_type(arm)?;
    rd.joints.iter().flatten().find_map(|j| {
        let other = if j.limb_a == a {
            j.limb_b
        } else if j.limb_b == a {
            j.limb_a
        } else {
            return None;
        };
        let t = rd.limbs.get(other)?.limb_type;
        if matches!(t, LimbType::Torso | LimbType::Waist) {
            solver.joint_anchor_a(j.handle)
        } else {
            None
        }
    })
}

/// Marks a limb disabled for this tick's stance code.
fn disable(anim: &mut Animator, limbs: usize, i: usize) {
    if anim.disabled.len() != limbs {
        anim.clear_disabled(limbs);
    }
    if let Some(d) = anim.disabled.get_mut(i) {
        *d = true;
    }
}

/// Flips a held character to match (humanoids through their controller's
/// flip, others through the ragdoll).
pub(crate) fn flip_target(cx: &mut Cx<'_>, held: &mut Held<'_>) {
    if held.ch.humanoid {
        let mut anim = std::mem::take(&mut held.rd.anim);
        super::humanoid::flip(cx, held.rd, &mut anim);
        held.rd.anim = anim;
    } else {
        held.rd.flip(cx.solver);
    }
}

/// The holder's drag step (§3), every tick while it holds someone, before
/// the animation switch. Returns false when the hold broke this tick (the
/// release is queued in `out`).
pub(crate) fn humanoid_step(
    cx: &mut Cx<'_>,
    holder: Entity,
    rd: &mut Ragdoll,
    anim: &mut Animator,
    held: &mut Held<'_>,
    out: &mut PassResult,
) -> bool {
    // §3.1 step 1.
    let hands = [
        rd.limb_of_type(LimbType::LeftHand),
        rd.limb_of_type(LimbType::RightHand),
    ];
    if hands.iter().all(Option::is_none) {
        out.releases.push(holder);
        return false;
    }
    let torso = rd.limb_of_type(LimbType::Torso);
    // Step 2.
    let (left, right, ttorso) = grab_limbs(held.rd);
    // Step 3.
    let target_input = held.ch.input_allowed();
    if !target_input {
        held.rd.reset_pull_joints(cx.solver);
    }
    let pose_controlled = held.hold.pose_controlled;
    let shift = shift_of(cx, rd, held.rd);
    if anim.state.climbing() {
        return ladder_drag(cx, holder, rd, torso, held, out, target_input, shift);
    }
    // §3.3 step 1: hands.
    if rd.in_water {
        if let Some(h) = hands[0].or(hands[1]) {
            disable(anim, rd.limbs.len(), h);
        }
    } else {
        for h in hands.into_iter().flatten() {
            disable(anim, rd.limbs.len(), h);
        }
    }
    let can_run = !is_draggable(held.ch, held.rd)
        || (held.hold.move_normally && (incapacitated(held.ch) || held.ch.stun > 0.0));
    let main = held.rd.main_limb();
    // Step 2.
    for i in 0..2 {
        let Some(tl) = pulled_limb(held.rd, i, left, right, ttorso) else {
            continue;
        };
        let Some(hand) = hands[i] else {
            continue;
        };
        if held.hold.blocked[i] {
            out.releases.push(holder);
            return false;
        }
        if rd.in_water && i == 1 {
            continue;
        }
        let hand_pos = pose(cx.solver, rd.limbs[hand].body).position;
        let limb_pos = pose(cx.solver, held.rd.limbs[tl].body).position + shift;
        let diff = limb_pos - hand_pos;
        enable_pull(cx.solver, &rd.limbs[hand]);
        let (target_anchor, target_force);
        if Some(tl) == ttorso || Some(tl) == main {
            set_pull_force(cx.solver, &rd.limbs[hand], HAND_FORCE);
            if !can_run {
                let k = (rd.mass / held.rd.mass.max(f32::MIN_POSITIVE)).clamp(0.5, 1.0);
                rd.target_movement = mul(rd.target_movement, k);
            }
            let s = shoulder(cx.solver, rd, LimbType::RightArm).unwrap_or(hand_pos);
            let dist = len(limb_pos - s);
            let mut dir = mul(limb_pos - s, 1.0 / dist);
            if !dir.is_valid() {
                dir = Vec2::new(0.0, -1.0);
            }
            if !rd.in_water {
                dir = lerp_v(dir, Vec2::new(0.0, -1.0), 0.5);
            }
            let arm = anim.lengths.upper_arm + anim.lengths.forearm;
            let hand_target = s + mul(dir, dist.min(2.0 * arm));
            set_pull_target(cx.solver, &rd.limbs[hand], hand_target);
            target_anchor = s + mul(dir, arm) - shift;
            target_force = TORSO_TARGET_FORCE;
        } else {
            set_pull_target(cx.solver, &rd.limbs[hand], hand_pos + diff);
            set_pull_force(cx.solver, &rd.limbs[hand], HAND_FORCE);
            target_anchor = limb_pos - diff - shift;
            target_force = HAND_FORCE;
        }
        if !pose_controlled {
            pull_to(cx.solver, &held.rd.limbs[tl], target_anchor, target_force);
            let n = held.rd.limbs.len();
            disable(&mut held.rd.anim, n, tl);
            held.rd.movement = mul(diff, -1.0);
        }
    }
    // Steps 3–5.
    let own = rd.collider_pose(cx.solver).map(|p| p.position);
    let other = held.rd.collider_pose(cx.solver).map(|p| p.position + shift);
    let (Some(own), Some(other)) = (own, other) else {
        return true;
    };
    let away = other - own;
    let d = len(away);
    if d > BREAK_FREE_DISTANCE && target_input && dot(away, held.rd.target_movement) > 0.0 {
        out.releases.push(holder);
        return false;
    }
    if !can_run && dot(away, rd.target_movement) < 0.0 {
        rd.target_movement = mul(rd.target_movement, (1.5 - d).clamp(0.0, 1.0));
    }
    // Step 6.
    if !target_input {
        held.rd.stairs = rd.stairs;
        held.rd.ignore_platforms = rd.ignore_platforms;
        held.rd.target_movement = rd.target_movement;
    } else if held.hold.target_ai && !pose_controlled {
        let holder_right = own.x > other.x;
        if (held.rd.dir > 0.0) == holder_right {
            held.rd.anim.flip_lock_until = cx.time + FLIP_LOCK;
        } else {
            held.rd.anim.target_dir = if holder_right { 1.0 } else { -1.0 };
        }
        let spot = Vec2::new(own.x + BOT_SIDE * sign(other.x - own.x), own.y);
        let step = spot - other;
        held.rd.target_movement = if step.length_squared() < BOT_DEAD_ZONE_SQ {
            Vec2::ZERO
        } else {
            step
        };
    }
    true
}

/// §3.2: dragging up a ladder.
#[allow(clippy::too_many_arguments)]
fn ladder_drag(
    cx: &mut Cx<'_>,
    holder: Entity,
    rd: &Ragdoll,
    torso: Option<usize>,
    held: &mut Held<'_>,
    out: &mut PassResult,
    target_input: bool,
    shift: Vec2,
) -> bool {
    // 1. Conscious people cannot be dragged up ladders.
    if target_input {
        out.releases.push(holder);
        return false;
    }
    // 2.
    let Some(tt) = held
        .rd
        .limb_of_type(LimbType::Torso)
        .or_else(|| held.rd.main_limb())
    else {
        return true;
    };
    if held.rd.dir != rd.dir {
        flip_target(cx, held);
    }
    // 3.
    let Some(t) = torso.or_else(|| rd.main_limb()) else {
        return true;
    };
    let anchor = pose(cx.solver, rd.limbs[t].body).position - shift;
    let dir = rd.dir;
    // 4.
    pull_to(
        cx.solver,
        &held.rd.limbs[tt],
        anchor + Vec2::new(-dir * LADDER_OFFSET, 0.0),
        LADDER_FORCE,
    );
    // 5.
    let (left, right, _) = grab_limbs(held.rd);
    for l in [left, right].into_iter().flatten() {
        if held.rd.limbs[l].severed {
            continue;
        }
        let target = anchor + Vec2::new(dir * LADDER_OFFSET, LADDER_OFFSET);
        pull_to(cx.solver, &held.rd.limbs[l], target, LADDER_FORCE);
    }
    // 6.
    held.rd.ignore_platforms = true;
    true
}

// ---------------------------------------------------------------------------
// `animation.md` §16.8: non-humanoid holders.

/// The mouth of a head limb (m, the ragdoll's space): `mouthpos` in half
/// sizes of the whole body, caps included.
pub(crate) fn mouth_position(solver: &Solver, rd: &Ragdoll, limb: usize) -> Vec2 {
    let l = &rd.limbs[limb];
    let p = pose(solver, l.body);
    let mp = rd
        .params
        .limbs
        .iter()
        .find(|p| p.id >= 0 && p.id as usize == l.id)
        .map_or([0.0; 2], |p| p.mouth_pos);
    let [w, h] = l.extent();
    let local = Vec2::new(mp[0] * w / 2.0 * l.dir, mp[1] * h / 2.0);
    p.position + super::anim::rotate_v(local, p.angle)
}

/// The non-humanoid drag and eating step (after the fish controller).
/// Returns false when the hold broke.
pub(crate) fn fish_step(
    cx: &mut Cx<'_>,
    holder: Entity,
    ch: &Character,
    rd: &mut Ragdoll,
    held: &mut Held<'_>,
    out: &mut PassResult,
) -> bool {
    let Some(head) = rd.limb_of_type(LimbType::Head) else {
        return true;
    };
    if held.hold.mouth_blocked {
        out.releases.push(holder);
        return false;
    }
    if !(held.hold.can_eat && ch.input_allowed()) {
        return true;
    }
    let shift = shift_of(cx, rd, held.rd);
    let head_params = rd
        .params
        .limbs
        .iter()
        .find(|p| p.id >= 0 && p.id as usize == rd.limbs[head].id)
        .cloned();
    let head_params = head_params.as_ref();
    let hp = pose(cx.solver, rd.limbs[head].body);
    let mouth = if rd.simple_physics {
        rd.collider_pose(cx.solver)
            .map_or(hp.position, |p| p.position)
    } else {
        mouth_position(cx.solver, rd, head)
    };
    let Some(tm) = held.rd.main_limb() else {
        return true;
    };
    let tpos = pose(cx.solver, held.rd.limbs[tm].body).position + shift;
    let extent = max_extent(&rd.limbs[head]).max(1.0);
    let too_far = if rd.in_water {
        len(tpos - mouth) > extent
    } else {
        (tpos.x - mouth.x).abs() > extent
    };
    if too_far {
        out.releases.push(holder);
        return false;
    }
    let speed = held.hold.eating_speed / (held.rd.mass.max(1.0).sqrt() * 10.0);
    rd.anim.eat_timer += cx.dt * speed;
    let timer = rd.anim.eat_timer;
    let drag = (10.0 * speed).clamp(0.0, 40.0);
    if drag > 0.1 {
        let angle = hp.angle;
        super::anim::rotate(cx.solver, held.rd.limbs[tm].body, angle, 2.0 * drag, true);
        let k = timer.sin() + drag;
        let target = mouth - shift;
        if !held.rd.simple_physics {
            super::anim::pull(cx.solver, held.rd.limbs[tm].body, target, k, None);
        }
        if let Some(c) = held.rd.collider().map(|c| c.body) {
            super::anim::pull(cx.solver, c, target, k, None);
        }
    }
    let head_body = rd.limbs[head].body;
    let head_mass = rd.limbs[head].mass;
    if rd.in_water {
        let f = mul(
            tpos - mouth,
            head_mass * 50.0 * timer.sin() * (0.5 * timer).sin().max(0.0),
        );
        if f.is_valid() {
            super::ragdoll::warn_err("force", cx.solver.apply_force_at_origin(head_body, f));
        }
    } else {
        let f = (100.0 * timer).sin() * head_mass;
        let impulse = Vec2::new(0.0, f * head_params.map_or(2.0, |p| p.eat_impulse));
        super::cpr::capped_impulse(cx.solver, head_body, impulse);
        super::anim::torque(
            cx.solver,
            head_body,
            -f * head_params.map_or(50.0, |p| p.eat_torque),
        );
    }
    if let Some(jaw) = rd.limb_of_type(LimbType::Jaw) {
        let j = &rd.limbs[jaw];
        super::anim::torque(cx.solver, j.body, -(150.0 * timer).sin() * j.mass * 25.0);
    }
    if !held.ch.alive {
        out.eating.push(EatTick {
            holder,
            target: held.hold.target,
            speed,
            bite: bite(timer, cx.dt * speed),
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knocked_down_needs_more_than_one_second_of_stun() {
        let mut ch = test_character();
        ch.stun = 1.0;
        assert!(!knocked_down(&ch));
        ch.stun = 1.01;
        assert!(knocked_down(&ch));
        ch.stun = 0.5;
        ch.ragdolled = true;
        assert!(knocked_down_or_ragdolled(&ch));
        ch.ragdolled = false;
        ch.incapacitated = true;
        assert!(knocked_down(&ch));
        ch.incapacitated = false;
        ch.alive = false;
        assert!(knocked_down(&ch));
    }

    fn test_character() -> Character {
        Character {
            id: crate::EntityId(1),
            species: "human".to_owned(),
            humanoid: true,
            alive: true,
            incapacitated: false,
            stun: 0.0,
            ragdolled: false,
            ragdoll_input: false,
            impact_damage_timer: 0.0,
            knockback_cooldown: 0.0,
            strongest_impact: 0.0,
            jolt: Default::default(),
            impact_tolerance: 0.0,
            max_vitality: 100.0,
            dead_buoyancy_multiplier: 1.0,
            simple_physics_indoors: 0.0,
            simple_physics_outdoors: 0.0,
            flow_resistance: 0.0,
            hull: None,
            enabled: true,
            removed: false,
            input: None,
            cursor: None,
            net_remote: false,
            ragdoll_lock: 0.0,
            armour: Default::default(),
        }
    }
}
