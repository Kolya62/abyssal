// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Holding items: who holds an item, the per-tick hold requests of every
//! holdable, the placement of held items after physics (item transform,
//! hand IK, aiming flags), worn holdables, and wall attaching.
//!
//! Rules: `docs/specs/holdable.md` §4 (equip), §5 (update and hold
//! requests, worn placement, swing noise, equip rotation), §6 (placement
//! after physics: [`place`]), §8 (wall attaching: [`attach`]), §10–§12
//! (dropping, sounds, saving). `docs/specs/animation.md` §12.2 (aim source).
//!
//! Design: every item whose prefab has a holdable-family component carries a
//! [`super::Weapon`] (its [`HoldState`] is the holdable's runtime state).
//! The item stage queues one [`HoldRequest`] per item and character in
//! [`HoldQueue`] (a later request replaces the values but keeps the
//! place); `TickSet::PostPhysics` places them in order. Held items have no
//! enabled body in Abyssal, so the "item body angle" of the spec is
//! [`HoldState::rotation`]; a melee weapon's own swing body follows the
//! placement.

pub mod attach;
pub mod place;
pub(crate) mod pusher;
#[cfg(test)]
mod tests;

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::prefabs::weapons::HoldableDef;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

pub use place::{HandFrame, HoldRequest, PlaceInput, Placement};

use super::{Weapon, entity_of, gid, rotate, scale, to_space, to_world};
use crate::EntityId;
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::characters::anim::pull_point;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::inventory::Inventories;
use crate::sim::{LocalRect, Physics, SubIndex};

/// Hand IK max angular velocity (rad/s).
// Matches original behaviour: hold placement IK limit (`holdable.md` §6.2 step 11).
const IK_MAX_OMEGA: f32 = 15.0;

/// A held item's pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldPose {
    /// Space of the holder.
    pub space: Option<usize>,
    /// Item centre (sim).
    pub position: Vec2,
    /// Body angle (rad); the sprite is mirrored when `dir` < 0.
    pub angle: f32,
    /// The holder's aim source (sim).
    pub aim_source: Vec2,
    /// The holder's facing (+1 right, −1 left).
    pub dir: f32,
    /// Placed in the aim branch this tick.
    pub aiming: bool,
}

impl HeldPose {
    /// The aim angle (rad, the direction the item points): the body angle,
    /// plus π when facing left.
    pub fn aim_angle(&self) -> f32 {
        if self.dir < 0.0 {
            self.angle + std::f32::consts::PI
        } else {
            self.angle
        }
    }

    /// An offset from the item centre in item px (x forward in sprite
    /// space, mirrored when facing left) → sim point (`handheld-weapons.md`
    /// §3.3: barrel offset rotated by the body angle, x mirrored when the
    /// body direction is negative, × scale).
    pub fn point(&self, offset_px: [f32; 2], item_scale: f32) -> Vec2 {
        let x = if self.dir < 0.0 {
            -offset_px[0]
        } else {
            offset_px[0]
        };
        let local = Vec2::new(
            x * item_scale * DISPLAY_TO_SIM,
            offset_px[1] * item_scale * DISPLAY_TO_SIM,
        );
        self.position + rotate(local, self.angle)
    }
}

/// Where a held item is (world px) and points (rad): what its holder aims
/// with.
pub(crate) fn pointing(world: &World, holder: Entity, item: Entity) -> Option<([f32; 2], f32)> {
    let p = pose(world, holder, item)?;
    Some((to_world(world, p.space, p.position), p.aim_angle()))
}

/// Holding state of an item (`holdable.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HoldState {
    /// The character holding it in a hand.
    pub holder: Option<Entity>,
    /// Equip rotation timer (s, §5.5).
    pub equip_time: f32,
    /// The pose of the last placement (held) or teleport (worn).
    pub pose: Option<HeldPose>,
    /// The pose before the last placement, for interpolated drawing
    /// (`item-sprites.md` §6.10 step 3): equal to `pose` after a snap
    /// (equip, worn teleport).
    pub prev_pose: Option<HeldPose>,
    /// The item body angle (rad) the next placement starts from.
    pub rotation: f32,
    /// Scaled handles of the last held update (sim; zero before the
    /// first, §2.3).
    pub scaled_handles: [Vec2; 2],
    /// Swing noise phase (0..1, §5.4).
    pub swing_phase: f32,
    /// The holdable component's active flag (§4.1): equipped in one of the
    /// holdable's own slot combinations. Not saved.
    pub active: bool,
}

/// The hold requests of this tick, per character in request order
/// (`holdable.md` §6.1).
#[derive(Resource, Debug, Default)]
pub struct HoldQueue(pub Vec<(Entity, Vec<(Entity, HoldRequest)>)>);

impl HoldQueue {
    /// Queues a request: a later one for the same item replaces the values
    /// and keeps the place.
    pub fn push(&mut self, character: Entity, item: Entity, req: HoldRequest) {
        let list = match self.0.iter().position(|(c, _)| *c == character) {
            Some(i) => &mut self.0[i].1,
            None => {
                self.0.push((character, Vec::new()));
                let last = self.0.len() - 1;
                &mut self.0[last].1
            }
        };
        match list.iter_mut().find(|(i, _)| *i == item) {
            Some(slot) => slot.1 = req,
            None => list.push((item, req)),
        }
    }
}

/// Queues a hold request of `item` for `character`.
pub(crate) fn queue(world: &mut World, character: Entity, item: Entity, req: HoldRequest) {
    if let Some(mut q) = world.get_resource_mut::<HoldQueue>() {
        q.push(character, item, req);
    }
}

/// The character holding an item in a hand slot, if any.
pub fn holder_of(world: &World, item: Entity) -> Option<Entity> {
    let id = gid(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.parent(id)?;
    let owner = store.get(inv)?.owner_character()?;
    store
        .held_items(owner)
        .contains(&id)
        .then(|| entity_of(world, owner))
        .flatten()
}

/// The character wearing a holdable in a head or clothes slot and the limb
/// it follows (`holdable.md` §5.3).
fn wearer_of(world: &World, item: Entity) -> Option<(Entity, LimbType)> {
    let id = gid(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.parent(id)?;
    let i = store.get(inv)?;
    let owner = i.owner_character()?;
    let mut types = 0u32;
    for (k, s) in i.slots.iter().enumerate() {
        if s.first() == Some(&id) {
            types |= i.slot_type(k).unwrap_or(0);
        }
    }
    let limb = if types & (slot::HEADSET | slot::HEAD | slot::HEALTH_INTERFACE) != 0 {
        LimbType::Head
    } else if types & (slot::INNER_CLOTHES | slot::OUTER_CLOTHES) != 0 {
        LimbType::Torso
    } else {
        return None;
    };
    Some((entity_of(world, owner)?, limb))
}

/// The item's holdable (`holdable.md` §2.2).
pub(crate) fn holdable_def(world: &World, item: Entity) -> Option<HoldableDef> {
    let mut def = holdable_ref(world, item)?.clone();
    // A blueprint is put up by the rules of what it is for.
    if let Some(b) = world.get::<crate::sim::misc_items::furnishing::Blueprint>(item) {
        def.attach = b.attach(&def.attach);
    }
    Some(def)
}

/// [`holdable_def`] without a copy, for what is asked of every item in
/// every tick.
fn holdable_ref(world: &World, item: Entity) -> Option<&HoldableDef> {
    world
        .get::<Weapon>(item)
        .and_then(|w| w.defs.defs.holdable())
}

/// Updates who holds the item; equipping clamps the reload timers
/// (`handheld-weapons.md` §3.2, §4.2), resets the equip rotation and
/// queues the equip request (`holdable.md` §4); unequipping ends a melee
/// hit.
pub(crate) fn sync_holder(world: &mut World, e: Entity) {
    let now = holder_of(world, e);
    let before = world.get::<Weapon>(e).and_then(|w| w.hold.holder);
    if now == before {
        return;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.hold.holder = now;
        w.hold.equip_time = 0.0;
        if now.is_none() {
            w.hold.pose = None;
        }
        let defs = w.defs.clone();
        if now.is_some() {
            if let (Some(st), Some(def)) = (w.ranged.as_mut(), defs.defs.ranged.as_ref()) {
                st.reload_timer = def.reload.min(1.0).max(st.reload_timer);
                st.active = true;
            }
            if let (Some(st), Some(def)) = (w.melee.as_mut(), defs.defs.melee.as_ref()) {
                st.reload_timer = def.reload.min(1.0).max(st.reload_timer);
            }
        }
    }
    if let Some(holder) = now {
        // §4: the equip request snaps the rotation (dt 1) with the possibly
        // stale scaled handles.
        if let (Some(def), Some(w)) = (holdable_def(world, e), world.get::<Weapon>(e)) {
            let handles = w.hold.scaled_handles;
            let e_off = place::equip_offset(def.equip_rotation, def.equip_rotation_duration, 0.0);
            let req = HoldRequest {
                dt: 1.0,
                handles,
                position: px(def.hold_pos),
                aim: false,
                hold_angle: def.hold_angle.to_radians(),
                relative_angle: e_off,
                melee_aim: false,
                target: None,
            };
            queue(world, holder, e, req);
        }
    } else {
        pusher::remove(world, e);
        super::melee::end_hit(world, e);
        // A held melee body goes away with the hand.
        if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body)
            && world.get::<Weapon>(e).is_some_and(|w| w.melee.is_some())
        {
            super::spawn::destroy_body(world, b.handle);
            if let Some(mut w) = world.get_mut::<Weapon>(e) {
                w.body = None;
            }
        }
    }
}

/// Is the item equipped in one of its holdable's own slot combinations
/// (`holdable.md` §4.1 rule 1–3): every slot of a non-`Any` combination
/// of the holdable's `slots` holds the item, in the character inventory
/// it is in, and the prefab has a body. Melee weapons and throwables
/// count only their hand slots (`handheld-weapons.md` §4, §5).
pub(crate) fn equipped_in_own_slots(world: &World, e: Entity) -> bool {
    let Some(def) = holdable_ref(world, e) else {
        return false;
    };
    let Some(w) = world.get::<Weapon>(e) else {
        return false;
    };
    let has_body = world
        .get_resource::<super::WeaponLibrary>()
        .and_then(|l| l.facts.get(w.prefab))
        .is_some_and(|f| f.body.is_some());
    if !has_body {
        return false;
    }
    let (Some(id), Some(store)) = (gid(world, e), world.get_resource::<Inventories>()) else {
        return false;
    };
    let Some(i) = store.parent(id).and_then(|inv| store.get(inv)) else {
        return false;
    };
    if i.owner_character().is_none() {
        return false;
    }
    let mut types = 0u32;
    for (k, s) in i.slots.iter().enumerate() {
        if s.first() == Some(&id) {
            types |= i.slot_type(k).unwrap_or(0);
        }
    }
    types &= !slot::ANY;
    if types == 0 {
        return false;
    }
    let hands_only = def.name != "holdable";
    let Some(prefab) = world
        .get_resource::<crate::sim::items::RuntimePrefabs>()
        .and_then(|p| p.0.get(w.prefab).cloned())
    else {
        return false;
    };
    prefab
        .inventory
        .pickables
        .iter()
        .filter(|p| p.component == def.component)
        .flat_map(|p| p.combinations.iter().copied())
        .any(|c| {
            let c = if hands_only {
                c & (slot::RIGHT_HAND | slot::LEFT_HAND)
            } else {
                c
            };
            c != 0 && c & slot::ANY == 0 && c & types == c
        })
}

/// Updates the holdable's active flag (§4.1) and, on a change, the child
/// components that inherit it (`misc-item-components.md` §1.3,
/// `light-component.md` §4.2). Inactive → the worn pose is dropped.
pub(crate) fn sync_active(world: &mut World, e: Entity) {
    let Some(component) = holdable_ref(world, e).map(|d| d.component) else {
        return;
    };
    let now = equipped_in_own_slots(world, e);
    let before = world.get::<Weapon>(e).is_some_and(|w| w.hold.active);
    if now == before {
        return;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.hold.active = now;
        if !now {
            w.hold.pose = None;
        }
    }
    crate::sim::lights::parent_changed(world, e, component, now);
    crate::sim::misc_items::children_follow(world, e, component, now);
}

/// The holdable component's active flag of `item`, when `k` is its
/// holdable component.
pub(crate) fn component_active(world: &World, e: Entity, k: usize) -> Option<bool> {
    let w = world.get::<Weapon>(e)?;
    let def = w.defs.defs.holdable()?;
    (def.component == k).then_some(w.hold.active)
}

/// px → sim.
fn px(v: [f32; 2]) -> Vec2 {
    Vec2::new(v[0] * DISPLAY_TO_SIM, v[1] * DISPLAY_TO_SIM)
}

/// *Can aim* (`holdable.md` §5.2 step 3, §6.9): no primary selection, or
/// one whose first controller allows aiming (a selected item without a
/// controller forbids it); not knocked down (stun > 1 s or incapacitated);
/// not ragdolled, unless holding and hanging on a rope (`ropes.md` §8).
pub fn can_aim(world: &World, holder: Entity) -> bool {
    let Some(ch) = world.get::<Character>(holder) else {
        return false;
    };
    let on_rope = world
        .get::<crate::sim::ropes::RopeFlags>(holder)
        .is_some_and(|f| f.holding && f.hanging);
    if ch.removed || !ch.alive || ch.incapacitated || ch.stun > 1.0 || (ch.ragdolled && !on_rope) {
        return false;
    }
    match world.get::<Interactor>(holder).and_then(|i| i.selected) {
        None => true,
        Some(s) => first_controller_allows(world, s) == Some(true),
    }
}

/// The "allows aiming" flag of an item's first controller (§6.9); `None`
/// without a controller.
fn first_controller_allows(world: &World, item: Entity) -> Option<bool> {
    let ii = world.get::<ItemInteract>(item)?;
    let k = ii.first_controller()?;
    ii.components
        .get(k)?
        .controller
        .as_ref()
        .map(|c| c.allows_aiming)
}

/// *Using a controller* (§6.2 step 3, §6.9): the controller is the primary
/// selection's first controller, else the secondary selection's; it is
/// "used" when it forbids aiming.
pub fn using_controller(world: &World, holder: Entity) -> bool {
    let Some(i) = world.get::<Interactor>(holder) else {
        return false;
    };
    let primary = i.selected.and_then(|s| first_controller_allows(world, s));
    let flag = primary.or_else(|| i.secondary.and_then(|s| first_controller_allows(world, s)));
    flag == Some(false)
}

/// Does the holder aim the item (§5.2 step 3: Aim held, `aimpos` set, can
/// aim, not disabled by a held ranged weapon)?
pub fn is_aiming(world: &World, holder: Entity, item: Entity) -> bool {
    let input = world
        .get::<Interactor>(holder)
        .is_some_and(|i| i.input.aim.held);
    let Some(def) = holdable_def(world, item) else {
        return false;
    };
    input
        && def.aim_pos != [0.0; 2]
        && can_aim(world, holder)
        && !super::item_use::disabled_by_ranged(world, holder, item)
}

/// The aim source of a character (`animation.md` §12.2): collider
/// position + up(collider angle) × shoulder height (collider height ÷ 2,
/// + 0.4 in water, − 0.15 crouching).
pub fn aim_source(world: &World, ch: Entity) -> Option<(Option<usize>, Vec2, f32)> {
    let rd = world.get::<Ragdoll>(ch)?;
    let physics = world.get_resource::<Physics>()?;
    aim_source_in(rd, physics.0.solver())
}

/// [`aim_source`] with the solver given.
pub fn aim_source_in(
    rd: &Ragdoll,
    solver: &abyssal_physics::World,
) -> Option<(Option<usize>, Vec2, f32)> {
    let c = rd.collider()?;
    let b = solver.body(c.body)?;
    let mut h = c.height / 2.0;
    if rd.in_water {
        h += 0.4;
    } else if rd.anim.crouching {
        h -= 0.15;
        if rd.target_movement.x.abs() < 1e-4 {
            h -= rd.anim.crouch_drop();
        }
    }
    let a = b.angle();
    let up = Vec2::new(-a.sin(), a.cos());
    Some((rd.sub, b.position() + scale(up, h), a))
}

/// The handles of an item in sim units, x negated when the item is
/// flipped (§2.3), unscaled.
fn handles(world: &World, item: Entity, def: &HoldableDef, dir: f32) -> [Vec2; 2] {
    let flip = dir < 0.0 && can_flip_x(world, item);
    let f = |h: [f32; 2]| {
        let v = px(h);
        if flip { Vec2::new(-v.x, v.y) } else { v }
    };
    [f(def.handle1), f(def.handle2_or_1())]
}

/// The prefab may flip horizontally.
fn can_flip_x(world: &World, item: Entity) -> bool {
    world
        .get::<Weapon>(item)
        .and_then(|w| {
            world
                .get_resource::<super::WeaponLibrary>()?
                .facts
                .get(w.prefab)
                .map(|f| f.can_flip_x)
        })
        .unwrap_or(true)
}

/// The unscaled (melee, throwable) or scaled (holdable) handles of an
/// item held by `holder`.
pub(crate) fn hold_handles(world: &World, item: Entity, holder: Entity, scaled: bool) -> [Vec2; 2] {
    let Some(def) = holdable_def(world, item) else {
        return [Vec2::ZERO; 2];
    };
    let dir = world.get::<Ragdoll>(holder).map_or(1.0, |r| r.dir);
    let h = handles(world, item, &def, dir);
    if !scaled {
        return h;
    }
    let s = super::item_scale(world, item);
    [s * h[0], s * h[1]]
}

/// Advances the swing phase and returns the offset (`holdable.md` §5.4).
pub(crate) fn swing(world: &mut World, item: Entity, holder: Entity, def: &HoldableDef) -> Vec2 {
    if def.swing_amount == [0.0; 2] {
        return Vec2::ZERO;
    }
    let able = world
        .get::<Character>(holder)
        .is_some_and(|c| c.alive && !c.incapacitated && c.stun_value() <= 0.0);
    if !able {
        return Vec2::ZERO;
    }
    let (aim, shoot) = world
        .get::<Interactor>(holder)
        .map_or((false, false), |i| (i.input.aim.held, i.input.shoot.held));
    let Some(mut w) = world.get_mut::<Weapon>(item) else {
        return Vec2::ZERO;
    };
    let phase = (w.hold.swing_phase + super::DT) % 1.0;
    w.hold.swing_phase = phase;
    let [holding, aiming, using] = def.swing_when;
    if holding || (aiming && aim) || (using && aim && shoot) {
        place::swing_offset(px(def.swing_amount), def.swing_speed, phase)
    } else {
        Vec2::ZERO
    }
}

/// The holdable update of an item in the item stage (`holdable.md` §5):
/// the hold request of plain holdables (melee weapons and throwables queue
/// their own), worn placement in head and clothes slots.
pub(crate) fn update(world: &mut World, e: Entity) {
    if holdable_ref(world, e).is_none() {
        return;
    }
    let Some(holder) = world.get::<Weapon>(e).and_then(|w| w.hold.holder) else {
        // `ropes.md` §7.2: equipped outside the hands, or dropped, snaps
        // the last projectile's rope; a plain inventory slot does not.
        let in_inventory = gid(world, e).is_some_and(|id| {
            world
                .get_resource::<Inventories>()
                .is_some_and(|s| s.parent(id).is_some())
        });
        if !in_inventory || wearer_of(world, e).is_some() {
            crate::sim::ropes::holdable_check(world, e, false, false);
        }
        // §5.1 gate: only an active holdable updates (worn in one of its
        // own head or clothes slots, §5.3).
        if world.get::<Weapon>(e).is_some_and(|w| w.hold.active) {
            if let Some(def) = holdable_def(world, e) {
                place_worn(world, e, &def);
            }
        } else if let Some(mut w) = world.get_mut::<Weapon>(e) {
            w.hold.pose = None;
        }
        return;
    };
    let Some(def) = holdable_def(world, e) else {
        return;
    };
    // `ropes.md` §7.2: not aiming snaps the last projectile's rope.
    let aiming = is_aiming(world, holder, e);
    crate::sim::ropes::holdable_check(world, e, aiming, true);
    if def.name != "holdable" {
        return;
    }
    let offset = swing(world, e, holder, &def);
    let e_off = advance_equip(world, e, &def);
    let handles = hold_handles(world, e, holder, true);
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.hold.scaled_handles = handles;
    }
    let aim = is_aiming(world, holder, e);
    let req = if aim {
        HoldRequest {
            dt: super::DT,
            handles,
            position: px(def.aim_pos) + offset,
            aim: true,
            hold_angle: def.hold_angle.to_radians(),
            relative_angle: def.aim_angle.to_radians() + e_off,
            melee_aim: false,
            target: None,
        }
    } else {
        HoldRequest {
            dt: super::DT,
            handles,
            position: px(def.hold_pos) + offset,
            aim: false,
            hold_angle: def.hold_angle.to_radians(),
            relative_angle: e_off,
            melee_aim: false,
            target: None,
        }
    };
    queue(world, holder, e, req);
}

/// Advances the equip rotation timer and returns the offset e (§5.5).
pub(crate) fn advance_equip(world: &mut World, e: Entity, def: &HoldableDef) -> f32 {
    let Some(mut w) = world.get_mut::<Weapon>(e) else {
        return 0.0;
    };
    w.hold.equip_time += super::DT;
    place::equip_offset(
        def.equip_rotation,
        def.equip_rotation_duration,
        w.hold.equip_time,
    )
}

/// §5.3: a holdable worn in a head or clothes slot is teleported to the
/// limb; otherwise its pose is cleared.
fn place_worn(world: &mut World, e: Entity, def: &HoldableDef) {
    let worn = wearer_of(world, e).and_then(|(ch, limb)| {
        let rd = world.get::<Ragdoll>(ch)?;
        let l = rd.limbs.get(rd.limb_of_type(limb)?)?;
        let b = world.get_resource::<Physics>()?.0.solver().body(l.body)?;
        let (lp, la) = (b.position(), b.angle());
        let h = handles(world, e, def, rd.dir)[0];
        let s = super::item_scale(world, e);
        let source = aim_source(world, ch).map_or(lp, |a| a.1);
        Some(HeldPose {
            space: rd.sub,
            position: lp - rotate(s * h, la),
            angle: la + def.hold_angle.to_radians() * rd.dir,
            aim_source: source,
            dir: rd.dir,
            aiming: false,
        })
    });
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        if let Some(p) = worn {
            w.hold.rotation = p.angle;
        }
        // Teleported with the previous transform reset (§5.3).
        w.hold.prev_pose = worn;
        w.hold.pose = worn;
    }
    if let Some(p) = worn {
        move_rect(world, e, p);
    }
}

/// The pose of `item` held by `holder`: the last placement with the
/// holder's current aim source; before the first placement the item hangs
/// at the holding hand.
pub fn pose(world: &World, holder: Entity, item: Entity) -> Option<HeldPose> {
    let (space, source, _) = aim_source(world, holder)?;
    let dir = world.get::<Ragdoll>(holder)?.dir;
    if let Some(mut p) = world.get::<Weapon>(item).and_then(|w| w.hold.pose) {
        p.aim_source = source;
        return Some(p);
    }
    let anchor = holding_hand_anchor(world, holder, item).unwrap_or(source);
    Some(HeldPose {
        space,
        position: anchor,
        angle: world.get::<Weapon>(item).map_or(0.0, |w| w.hold.rotation),
        aim_source: source,
        dir,
        aiming: false,
    })
}

/// The world pull anchor of the hand holding `item`.
fn holding_hand_anchor(world: &World, holder: Entity, item: Entity) -> Option<Vec2> {
    let (right, left) = hand_slots(world, holder, item);
    let rd = world.get::<Ragdoll>(holder)?;
    let side = if right {
        LimbType::RightHand
    } else if left {
        LimbType::LeftHand
    } else {
        return None;
    };
    let hand = rd.limbs.get(rd.limb_of_type(side)?)?;
    let physics = world.get_resource::<Physics>()?;
    Some(pull_point(physics.0.solver(), hand))
}

/// The first item of the right and the left hand slot.
pub(crate) fn hand_items(world: &World, holder: Entity) -> [Option<Entity>; 2] {
    let slots = || {
        let store = world.get_resource::<Inventories>()?;
        store.get(store.character_inventory(gid(world, holder)?)?)
    };
    let Some(i) = slots() else {
        return [None; 2];
    };
    [slot::RIGHT_HAND, slot::LEFT_HAND].map(|t| {
        (0..i.slots.len())
            .find(|&k| i.slot_type(k) == Some(t))
            .and_then(|k| i.slots[k].first().copied())
            .and_then(|id| entity_of(world, id))
    })
}

/// Is the item the first `RightHand` / `LeftHand` slot's item?
pub(crate) fn hand_slots(world: &World, holder: Entity, item: Entity) -> (bool, bool) {
    let (Some(store), Some(hid), Some(iid)) = (
        world.get_resource::<Inventories>(),
        gid(world, holder),
        gid(world, item),
    ) else {
        return (false, false);
    };
    let Some(i) = store
        .character_inventory(hid)
        .and_then(|inv| store.get(inv))
    else {
        return (false, false);
    };
    let first = |t: u32| {
        (0..i.slots.len())
            .find(|&k| i.slot_type(k) == Some(t))
            .and_then(|k| i.slots[k].first().copied())
            == Some(iid)
    };
    (first(slot::RIGHT_HAND), first(slot::LEFT_HAND))
}

/// The sprite orientation of a limb (rad): its own `spriteorientation`,
/// else the ragdoll's `spritesheetorientation` (§6.2 step 6).
fn sprite_orientation(rd: &Ragdoll, t: LimbType) -> f32 {
    rd.params
        .limbs
        .iter()
        .find(|l| l.limb_type == t)
        .and_then(|l| l.element.attr("spriteorientation"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(rd.params.spritesheet_orientation)
        .to_radians()
}

/// The world anchor A of a shoulder joint (§6.2 step 5): Torso–Arm, else
/// Head–Arm, else Arm–Forearm/Hand, else Torso–Hand.
pub(crate) fn shoulder(rd: &Ragdoll, solver: &abyssal_physics::World, right: bool) -> Option<Vec2> {
    let (arm, forearm, hand) = if right {
        (
            LimbType::RightArm,
            LimbType::RightForearm,
            LimbType::RightHand,
        )
    } else {
        (LimbType::LeftArm, LimbType::LeftForearm, LimbType::LeftHand)
    };
    let type_of = |id: usize| rd.limbs.get(id).map(|l| l.limb_type);
    let pairs: [(LimbType, &[LimbType]); 4] = [
        (LimbType::Torso, &[arm]),
        (LimbType::Head, &[arm]),
        (arm, &[forearm, hand]),
        (LimbType::Torso, &[hand]),
    ];
    for (a, bs) in pairs {
        let found = rd.joints.iter().flatten().find(|j| {
            if j.severed {
                return false;
            }
            let (ta, tb) = (type_of(j.limb_a), type_of(j.limb_b));
            let (Some(ta), Some(tb)) = (ta, tb) else {
                return false;
            };
            (ta == a && bs.contains(&tb)) || (tb == a && bs.contains(&ta))
        });
        if let Some(j) = found {
            return solver.joint_anchor_a(j.handle);
        }
    }
    None
}

/// The placement inputs of `item` held by `holder` (§6.2 step 3).
fn place_input(
    world: &World,
    holder: Entity,
    item: Entity,
    def: &HoldableDef,
) -> Option<PlaceInput> {
    let rd = world.get::<Ragdoll>(holder)?;
    let ch = world.get::<Character>(holder)?;
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let torso = rd
        .limb_of_type(LimbType::Torso)
        .or_else(|| rd.main_limb())?;
    let torso_angle = solver.body(rd.limbs[torso].body)?.angle();
    let (_, source, _) = aim_source_in(rd, solver)?;
    let (in_right, in_left) = hand_slots(world, holder, item);
    let hand = |t: LimbType, held: bool| -> Option<HandFrame> {
        if !held {
            return None;
        }
        let l = rd.limbs.get(rd.limb_of_type(t)?)?;
        Some(HandFrame {
            anchor: pull_point(solver, l),
            angle: solver.body(l.body)?.angle(),
            sprite_orientation: sprite_orientation(rd, t),
        })
    };
    let cursor = ch.cursor.map(|c| to_space(world, rd.sub, c));
    Some(PlaceInput {
        dir: rd.dir,
        torso_angle,
        aim_source: source,
        cursor,
        right_shoulder: shoulder(rd, solver, true),
        left_shoulder: shoulder(rd, solver, false),
        right_hand: hand(LimbType::RightHand, in_right),
        left_hand: hand(LimbType::LeftHand, in_left),
        stunned: ch.stun_value() > 0.0,
        incapacitated: ch.incapacitated || !ch.alive,
        climbing: rd.anim.state.climbing() && rd.target_movement.y.abs() > 0.01,
        using_controller: using_controller(world, holder),
        item_angle: world.get::<Weapon>(item).map_or(0.0, |w| w.hold.rotation),
        aimable: def.aimable,
        use_hand_rotation: def.use_hand_rotation_for_hold_angle,
        wobble: aim_wobble(world, holder, rd, [in_right, in_left]),
    })
}

/// The aim wobble (rad, `holdable.md` §6.6): noise as strong as the damage
/// of the holding hands and the wobble of what is worn on them.
fn aim_wobble(world: &World, holder: Entity, rd: &Ragdoll, held: [bool; 2]) -> f32 {
    let mut t = world
        .get_resource::<crate::sim::TickCount>()
        .map_or(0.0, |c| (c.0 as f64 * crate::sim::clock::STEP) as f32);
    let mut strength = 0.0;
    for (n, side, shift) in [(0, LimbType::RightHand, 5.0), (1, LimbType::LeftHand, 10.0)] {
        if held[n] && rd.limb_of_type(side).is_some() {
            strength += rd.anim.penalties.hand_damage[n]
                + crate::sim::info::skills::limb_stat(world, holder, side, "aimwobble");
            // The hands do not shake in step.
            t += shift;
        }
    }
    place::wobble(strength, t)
}

/// Moves the item's rect so effects at "This" happen at the item.
fn move_rect(world: &mut World, e: Entity, p: HeldPose) {
    let wp = to_world(world, p.space, p.position);
    let sub = p.space.unwrap_or(0);
    let o = super::sub_origin(world, sub);
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        let c = r.0.center();
        let dx = (wp[0] - o[0] - c[0]).round() as i32;
        let dy = (wp[1] - o[1] - c[1]).round() as i32;
        r.0.x += dx;
        r.0.y += dy;
    }
    world.entity_mut(e).insert(SubIndex(sub));
}

/// `TickSet::PostPhysics` (`holdable.md` §6.1): places every queued item,
/// per character in request order, then clears the queue.
pub(crate) fn place_held_items(world: &mut World) {
    let queue = world
        .get_resource_mut::<HoldQueue>()
        .map(|mut q| std::mem::take(&mut q.0))
        .unwrap_or_default();
    let order = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    for ch in order {
        let Some((_, list)) = queue.iter().find(|(c, _)| *c == ch) else {
            continue;
        };
        if world
            .get::<Character>(ch)
            .is_none_or(|c| !c.enabled || c.removed)
        {
            continue;
        }
        for (item, req) in list {
            if world.get_entity(*item).is_err() || holder_of(world, *item) != Some(ch) {
                continue;
            }
            place_one(world, ch, *item, req);
        }
    }
}

/// §6.2 for one item, with its side effects.
fn place_one(world: &mut World, ch: Entity, item: Entity, req: &HoldRequest) {
    let Some(def) = holdable_def(world, item) else {
        return;
    };
    // 1. Items without a body are not placed.
    let has_body = world
        .get::<Weapon>(item)
        .and_then(|w| {
            world
                .get_resource::<super::WeaponLibrary>()?
                .facts
                .get(w.prefab)
                .map(|f| f.body.is_some())
        })
        .unwrap_or(false);
    if !has_body {
        return;
    }
    if let Some(mut rd) = world.get_mut::<Ragdoll>(ch) {
        rd.anim.melee_aiming = req.melee_aim;
    }
    let Some(mut input) = place_input(world, ch, item, &def) else {
        return;
    };
    input.wobble = crate::sim::scripting::aim_wobble(world, ch, item, input.wobble);
    let Some(p) = place::place(&input, req) else {
        return;
    };
    let dir = input.dir;
    // 4. Pose-controlling items mark the character as aiming.
    if p.aim_branch && def.control_pose && !right_item_controls_pose(world, ch, item, &input) {
        damp_torso(world, ch);
        if let Some(mut rd) = world.get_mut::<Ragdoll>(ch) {
            rd.anim.aiming = true;
        }
    }
    // 7. Hands holding in the hold pose are disabled for the stance code.
    if p.hold_pose
        && let Some(mut rd) = world.get_mut::<Ragdoll>(ch)
    {
        let n = rd.limbs.len();
        let (r, l) = (
            rd.limb_of_type(LimbType::RightHand),
            rd.limb_of_type(LimbType::LeftHand),
        );
        if rd.anim.disabled.len() != n {
            rd.anim.clear_disabled(n);
        }
        if input.right_hand.is_some()
            && let Some(r) = r
        {
            rd.anim.disabled[r] = true;
        }
        if input.left_hand.is_some()
            && let Some(l) = l
        {
            rd.anim.disabled[l] = true;
        }
    }
    // 9. Rotation smoothing with the character's shared previous facing.
    let prev_dir = world
        .get::<Ragdoll>(ch)
        .map_or(0.0, |r| r.anim.hold_prev_dir);
    let r = place::smooth_rotation(input.item_angle, p.target_rotation, req.dt, prev_dir != dir);
    let space = world.get::<Ragdoll>(ch).and_then(|r| r.sub);
    let pose = HeldPose {
        space,
        position: p.centre,
        angle: r,
        aim_source: input.aim_source,
        dir,
        aiming: p.aim_branch,
    };
    if let Some(mut rd) = world.get_mut::<Ragdoll>(ch) {
        rd.anim.hold_prev_dir = dir;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(item) {
        // The hand placement keeps the previous transform: drawn gliding
        // between ticks like the limbs (`item-sprites.md` §6.10 step 3).
        // The first placement after an equip snaps.
        w.hold.prev_pose = w.hold.pose.filter(|p| p.space == space).or(Some(pose));
        w.hold.pose = Some(pose);
        w.hold.rotation = r;
    }
    move_rect(world, item, pose);
    follow_swing_body(world, item, pose);
    // 10. The body of a shield.
    if def.blocks_players && def.can_push {
        let able = world
            .get::<Character>(ch)
            .is_some_and(|c| c.alive && !c.incapacitated && c.stun_value() <= 0.0);
        pusher::place(world, item, ch, pose, able);
    }
    // 11. Hand IK.
    let (arm_k, hand_k) = world
        .get::<Ragdoll>(ch)
        .and_then(|rd| {
            let humanoid = world.get::<Character>(ch).is_some_and(|c| c.humanoid);
            rd.anim
                .current(humanoid, rd)
                .map(|a| (a.common.arm_ik_strength, a.common.hand_ik_strength))
        })
        .unwrap_or((1.0, 1.0));
    for (k, side) in [(0usize, LimbType::RightHand), (1, LimbType::LeftHand)] {
        let Some(target) = p.ik[k] else { continue };
        world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
            let Some(rd) = world.get::<Ragdoll>(ch) else {
                return;
            };
            let Some(hand) = rd.limb_of_type(side) else {
                return;
            };
            crate::sim::characters::anim::hand_ik(
                physics.0.solver_mut(),
                rd,
                &rd.anim,
                hand,
                target,
                arm_k,
                hand_k,
                IK_MAX_OMEGA,
            );
        });
    }
}

/// §6.2 step 4: the item is in the left hand while a different right-hand
/// item also controls the pose.
fn right_item_controls_pose(world: &World, ch: Entity, item: Entity, input: &PlaceInput) -> bool {
    if input.left_hand.is_none() || input.right_hand.is_some() {
        return false;
    }
    let (Some(store), Some(cid)) = (world.get_resource::<Inventories>(), gid(world, ch)) else {
        return false;
    };
    store
        .held_items(cid)
        .first()
        .and_then(|&r| entity_of(world, r))
        .filter(|&r| r != item)
        .and_then(|r| holdable_def(world, r))
        .is_some_and(|d| d.control_pose)
}

/// §6.2 step 4: with no target movement in water, the torso loses 10 % of
/// its angular velocity and is pulled with −0.5 × its velocity.
fn damp_torso(world: &mut World, ch: Entity) {
    let Some(rd) = world.get::<Ragdoll>(ch) else {
        return;
    };
    if rd.target_movement != Vec2::ZERO || !rd.in_water {
        return;
    }
    let Some(t) = rd.limb_of_type(LimbType::Torso) else {
        return;
    };
    let body = rd.limbs[t].body;
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let s = physics.0.solver_mut();
    let Some((w, v, c)) = s
        .body(body)
        .map(|b| (b.angular_velocity(), b.linear_velocity(), b.world_center()))
    else {
        return;
    };
    let _ = s.set_angular_velocity(body, w - 0.1 * w);
    let _ = s.apply_force(body, -0.5 * v, c);
}

/// A swinging melee weapon's own body follows the placed item (velocities
/// reset, §6.2 step 8).
fn follow_swing_body(world: &mut World, item: Entity, pose: HeldPose) {
    let Some(w) = world.get::<Weapon>(item) else {
        return;
    };
    let swinging = w.melee.as_ref().is_some_and(|m| m.swinging);
    let Some(b) = w.body.filter(|_| swinging) else {
        return;
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let s = physics.0.solver_mut();
        let _ = s.set_transform(b.handle, pose.position, pose.angle);
        let _ = s.set_linear_velocity(b.handle, Vec2::ZERO);
        let _ = s.set_angular_velocity(b.handle, 0.0);
        let _ = s.set_awake(b.handle, true);
    }
}

/// The holdable's saved attributes (`holdable.md` §12) for the save
/// writer: name and value in the original's spelling. The attached-state
/// message and required items are written by the generic item writer.
pub fn saved_attributes(world: &World, item: Entity) -> Vec<(&'static str, String)> {
    let Some(def) = holdable_def(world, item) else {
        return Vec::new();
    };
    let attached = world.get::<ItemInteract>(item).is_some_and(|i| i.attached);
    let b = |v: bool| if v { "true" } else { "false" }.to_owned();
    let a = &def.attach;
    vec![
        ("attached", b(attached)),
        ("aimable", b(def.aimable)),
        ("cameraaimoffset", format!("{}", def.camera_aim_offset)),
        ("canpush", b(def.can_push)),
        ("canbeunheld", b(def.can_be_unheld)),
        ("disallowattachingovertags", a.disallow_over_tags.join(",")),
        (
            "disallowattachingoversize",
            format!("{},{}", a.disallow_over_size[0], a.disallow_over_size[1]),
        ),
        ("msgwhendropped", a.msg_when_dropped.clone()),
    ]
}

/// An item in a character's hand, for drawing (`character-rendering.md`
/// §4.4).
#[derive(Debug, Clone, PartialEq)]
pub struct HeldItemSnapshot {
    /// Item.
    pub id: EntityId,
    /// Item prefab index.
    pub prefab: usize,
    /// Held in the right hand (the first `RightHand` slot); otherwise the
    /// left hand.
    pub right_hand: bool,
    /// Item scale.
    pub scale: f32,
    /// Where the item is (world px) and its body angle (rad), when it has
    /// been placed this tick; `None` for held items nothing places yet.
    pub pose: Option<HeldDrawPose>,
    /// Worn by its holdable in a head or clothes slot (`holdable.md`
    /// §5.3), not held in a hand.
    pub worn: bool,
}

/// The placed pose of a held item in world px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldDrawPose {
    /// Item centre (world px).
    pub position: [f32; 2],
    /// Body angle (rad, counter-clockwise).
    pub angle: f32,
    /// The holder's facing (+1 right, −1 left): the sprite mirrors when −1.
    pub dir: f32,
    /// Item centre at the previous placement (world px): the item is drawn
    /// at lerp(previous, current, α) (`item-sprites.md` §6.10 step 3).
    pub prev_position: [f32; 2],
    /// Body angle at the previous placement (rad).
    pub prev_angle: f32,
}

/// An item worn as a wearable, for drawing (`character-rendering.md` §5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WornItemSnapshot {
    /// Item.
    pub id: EntityId,
    /// Item prefab index.
    pub prefab: usize,
    /// Type flags of the first non-`Any` slot holding it.
    pub slot: u32,
    /// Type flags of all the slots holding it: which of its wearables are
    /// on ([`abyssal_content::prefabs::ItemPrefab::worn_parts`]).
    pub slots: u32,
}

/// The held items of a character in held order (right hand first).
pub(crate) fn held_snapshot(world: &World, character: EntityId) -> Vec<HeldItemSnapshot> {
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let held = store.held_items(character);
    let right = store.character_inventory(character).and_then(|inv| {
        let i = store.get(inv)?;
        (0..i.slots.len())
            .find(|&k| i.slot_type(k) == Some(slot::RIGHT_HAND))
            .and_then(|k| i.slots[k].first().copied())
    });
    // Holdables worn in a head or clothes slot (§5.3) are drawn with the
    // character too, unless a wearable of theirs is worn
    // (`item-sprites.md` §6.10 step 1).
    let facts = crate::sim::inventory::EcsFacts::new(world);
    let worn: Vec<EntityId> = store
        .character_inventory(character)
        .and_then(|inv| store.get(inv))
        .map(|i| i.all_items())
        .unwrap_or_default()
        .into_iter()
        .filter(|id| !held.contains(id))
        .filter(|&id| {
            entity_of(world, id)
                .and_then(|e| world.get::<Weapon>(e))
                .is_some_and(|w| w.hold.active && w.hold.pose.is_some())
                && !facts.as_ref().is_some_and(|f| store.is_worn(f, id, None))
        })
        .collect();
    held.into_iter()
        .map(|id| (id, false))
        .chain(worn.into_iter().map(|id| (id, true)))
        .filter_map(|(id, worn)| {
            let e = entity_of(world, id)?;
            let prefab = world.get::<crate::sim::ItemRef>(e)?.prefab;
            let w = world.get::<Weapon>(e);
            let pose = w.and_then(|w| w.hold.pose).map(|p| {
                let prev = w.and_then(|w| w.hold.prev_pose).unwrap_or(p);
                HeldDrawPose {
                    position: to_world(world, p.space, p.position),
                    angle: p.angle,
                    dir: p.dir,
                    prev_position: to_world(world, prev.space, prev.position),
                    prev_angle: prev.angle,
                }
            });
            Some(HeldItemSnapshot {
                id,
                prefab,
                right_hand: !worn && right == Some(id),
                scale: super::item_scale(world, e),
                pose,
                worn,
            })
        })
        .collect()
}

/// The worn items of a character in equip order.
pub(crate) fn worn_snapshot(world: &World, character: EntityId) -> Vec<WornItemSnapshot> {
    let (Some(store), Some(f)) = (
        world.get_resource::<Inventories>(),
        crate::sim::inventory::EcsFacts::new(world),
    ) else {
        return Vec::new();
    };
    store
        .worn_items(&f, character)
        .into_iter()
        .filter_map(|(id, slot)| {
            let e = entity_of(world, id)?;
            let prefab = world.get::<crate::sim::ItemRef>(e)?.prefab;
            Some(WornItemSnapshot {
                id,
                prefab,
                slot,
                slots: store.slots_holding(character, id),
            })
        })
        .collect()
}
