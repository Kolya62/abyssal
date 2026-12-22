// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Prostheses: fitting an item in a prosthetic slot (un-severing and
//! replacing the limbs it serves), removing it (the limbs are severed again
//! without effects), losing it when its joint breaks, and the saved
//! `severedjoints` list.
//!
//! Rules: `docs/specs/prosthetics.md` §5.1–§5.6 (what a prosthesis is,
//! fitting, mechanics, removing, losing it by severing), §8 (the install
//! sound is the wearable's `OnEquippedAsProsthetic` sound: reported as a
//! [`ProstheticEvent`] for the client), §9 (save and load),
//! `docs/specs/ragdoll.md` §3.4 (un-severing a limb).
//!
//! Fitting is reconciled once per tick before the characters update
//! (`TickSet::Level`): items that entered a prosthetic slot are fitted,
//! items that left one are removed. What a character wears when it first
//! appears (a load, its own equipment) is fitted without effects. Not yet
//! (hooks): the wearable's `OnSevered` effects on removal (no vanilla prosthesis has any), joint
//! flipping to the ragdoll's facing on un-severing.

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::inventory::{PickableKind, slot};
use abyssal_content::status_effects::ActionType;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ragdoll::{Ragdoll, pose};
use super::sever::further_limbs;
use super::{Character, for_characters};
use crate::EntityId;
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::inventory::{InventoryDefs, with_world_inventories};
use crate::sim::{EntityIndex, EntityOrder, ItemRef, TickCount};

/// A fitted prosthesis.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    /// The item.
    pub item: EntityId,
    /// Its wearable component.
    pub component: usize,
    /// The wearer.
    pub character: EntityId,
    /// The limbs it serves (`L` of each listed type, §5.3 step 2).
    pub limbs: Vec<usize>,
    /// The limbs it replaces (the further limbs of each `L`).
    pub replaced: Vec<usize>,
}

/// The limb whose natural presence closes a prosthetic slot type.
pub fn slot_limb(t: u32) -> Option<LimbType> {
    Some(match t {
        slot::LEFT_LEG_PROSTHETIC => LimbType::LeftLeg,
        slot::RIGHT_LEG_PROSTHETIC => LimbType::RightLeg,
        slot::LEFT_HAND_PROSTHETIC => LimbType::LeftHand,
        slot::RIGHT_HAND_PROSTHETIC => LimbType::RightHand,
        _ => return None,
    })
}

/// Every fitted prosthesis.
#[derive(Resource, Debug, Default)]
pub struct Prostheses(pub Vec<Fitted>);

impl Prostheses {
    /// Is limb `limb` of `character` replaced by a prosthesis?
    pub fn replaced(&self, character: EntityId, limb: usize) -> bool {
        self.0
            .iter()
            .any(|f| f.character == character && f.replaced.contains(&limb))
    }
}

/// What the client plays and shows.
#[derive(Debug, Clone, PartialEq)]
pub enum ProstheticEvent {
    /// A prosthesis was fitted with effects: its wearable's
    /// `OnEquippedAsProsthetic` sound plays at the item.
    Fitted {
        /// The item.
        item: EntityId,
        /// The wearable component.
        component: usize,
        /// The wearer.
        character: EntityId,
    },
}

/// This tick's prosthetic events (replaced at the next tick).
#[derive(Resource, Debug, Default)]
pub struct ProstheticEvents {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events.
    pub events: Vec<ProstheticEvent>,
}

/// Does a limb type have this name (case-insensitive)?
fn is_type(t: LimbType, name: &str) -> bool {
    format!("{t:?}").eq_ignore_ascii_case(name.trim())
}

/// The prosthetic wearable of an item in slot type `slot_flags`: its
/// component and the limb types it replaces.
fn prosthetic_wearable(
    world: &World,
    prefab: usize,
    slot_flags: u32,
) -> Option<(usize, Vec<String>)> {
    let def = world.get_resource::<InventoryDefs>()?.0.get(prefab)?;
    def.pickables.iter().find_map(|p| {
        if p.kind != PickableKind::Wearable || p.prosthetic_limb_types.is_empty() {
            return None;
        }
        if !p.combinations.iter().any(|&c| c & slot_flags != 0) {
            return None;
        }
        Some((p.component, p.prosthetic_limb_types.clone()))
    })
}

/// Items in a character's prosthetic slots: (item, slot type, wearable
/// component, limb types).
fn worn_prostheses(world: &World, id: EntityId) -> Vec<(EntityId, usize, Vec<String>)> {
    let Some(store) = world.get_resource::<crate::sim::inventory::Inventories>() else {
        return Vec::new();
    };
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return Vec::new();
    };
    let index = world.resource::<EntityIndex>();
    let mut out: Vec<(EntityId, usize, Vec<String>)> = Vec::new();
    for (k, s) in inv.slots.iter().enumerate() {
        let t = inv.slot_type(k).unwrap_or(0);
        if t & slot::PROSTHETICS == 0 {
            continue;
        }
        let Some(&item) = s.first() else { continue };
        if out.iter().any(|o| o.0 == item) {
            continue;
        }
        let Some(prefab) = index
            .get(item)
            .and_then(|e| world.get::<ItemRef>(e))
            .map(|r| r.prefab)
        else {
            continue;
        };
        if let Some((component, types)) = prosthetic_wearable(world, prefab, t) {
            out.push((item, component, types));
        }
    }
    out
}

/// The first limb of a type (lowest id, severed included).
fn first_limb(rd: &Ragdoll, t: &str) -> Option<usize> {
    rd.limbs
        .iter()
        .enumerate()
        .filter(|(_, l)| is_type(l.limb_type, t))
        .min_by_key(|(_, l)| l.id)
        .map(|(i, _)| i)
}

/// Un-severs a limb (`ragdoll.md` §3.4): back at the joint leading towards
/// the main limb, dynamics reset, body enabled, fade timer 0.
fn unsever_limb(rd: &mut Ragdoll, solver: &mut abyssal_physics::World, limb: usize) {
    let main = rd.main_limb();
    let Some(l) = rd.limbs.get(limb) else {
        return;
    };
    // The joint towards the main limb: its other limb is not on this
    // limb's side of the tree.
    let side = further_limbs(rd, limb);
    let parent_joint = main.and_then(|_| {
        rd.joints.iter().flatten().find(|j| {
            let other = if j.limb_a == limb {
                j.limb_b
            } else if j.limb_b == limb {
                j.limb_a
            } else {
                return false;
            };
            !side.contains(&other)
        })
    });
    if let Some(j) = parent_joint.cloned() {
        let (own_anchor, other, other_anchor) = if j.limb_a == limb {
            (j.anchor_a, j.limb_b, j.anchor_b)
        } else {
            (j.anchor_b, j.limb_a, j.anchor_a)
        };
        if let Some(o) = rd.limbs.get(other) {
            let op = pose(solver, o.body);
            let target = op.position + crate::sim::weapons::rotate(other_anchor, op.angle);
            let own_angle = pose(solver, l.body).angle;
            let position = target - crate::sim::weapons::rotate(own_anchor, own_angle);
            let _ = solver.set_transform(l.body, position, own_angle);
        }
    }
    let body = l.body;
    let _ = solver.set_linear_velocity(body, Vec2::ZERO);
    let _ = solver.set_angular_velocity(body, 0.0);
    let _ = solver.set_enabled(body, true, &mut abyssal_physics::NoListener);
    if let Some(l) = rd.limbs.get_mut(limb) {
        l.severed = false;
        l.fade_timer = 0.0;
    }
}

/// Un-severs a joint (enabled again).
fn unsever_joint(rd: &mut Ragdoll, solver: &mut abyssal_physics::World, joint: usize) {
    if let Some(Some(j)) = rd.joints.get_mut(joint) {
        if !j.severed {
            return;
        }
        j.severed = false;
        let _ = solver.set_joint_enabled(j.handle, true);
    }
}

/// §5.3 fit, step 2: un-severs and replaces the further limbs of each
/// listed type's first limb. Returns (served, replaced, connected).
fn fit_limbs(
    rd: &mut Ragdoll,
    solver: &mut abyssal_physics::World,
    types: &[String],
) -> (Vec<usize>, Vec<usize>, bool) {
    let mut served = Vec::new();
    let mut replaced = Vec::new();
    for t in types {
        let Some(l) = first_limb(rd, t) else { continue };
        for f in further_limbs(rd, l) {
            let joints: Vec<usize> = rd
                .joints
                .iter()
                .enumerate()
                .filter(|(_, j)| j.as_ref().is_some_and(|j| j.limb_a == f || j.limb_b == f))
                .map(|(i, _)| i)
                .collect();
            for j in joints {
                unsever_joint(rd, solver, j);
            }
            unsever_limb(rd, solver, f);
            if !replaced.contains(&f) {
                replaced.push(f);
            }
        }
        if !served.contains(&l) {
            served.push(l);
        }
    }
    // 3. Every served limb must be connected to the main limb.
    let connected = match rd.main_limb() {
        Some(m) => {
            let c = rd.connected(m);
            served.iter().all(|&l| c.get(l).copied().unwrap_or(false))
        }
        None => false,
    };
    (served, replaced, connected)
}

/// §5.5 step 1.1: the limbs a removed prosthesis served are severed again
/// and vanish at once; the joints touching them break without effects.
/// Returns the severed joints and their newly severed limbs.
fn unfit_limbs(
    rd: &mut Ragdoll,
    solver: &mut abyssal_physics::World,
    f: &Fitted,
    keep: &[usize],
) -> Vec<(usize, Vec<usize>)> {
    let mut out = Vec::new();
    let mut rng = abyssal_core::random::MtRandom::from_u32(0);
    for &l in &f.limbs {
        if keep.contains(&l) {
            continue;
        }
        for x in further_limbs(rd, l) {
            if let Some(limb) = rd.limbs.get_mut(x) {
                limb.severed = true;
                // Skips the fade-out: the natural limb was already gone.
                limb.fade_time = 0.0;
                limb.fade_timer = 0.0;
            }
        }
        let joints: Vec<usize> = rd
            .joints
            .iter()
            .enumerate()
            .filter(|(_, j)| {
                j.as_ref()
                    .is_some_and(|j| !j.severed && (j.limb_a == l || j.limb_b == l))
            })
            .map(|(i, _)| i)
            .collect();
        for j in joints {
            // The separation impulses apply; the direction needs no draw
            // unless the limbs overlap (then a fixed stream is used: no
            // effects, no synced state).
            if let Some(limbs) = rd.sever(solver, j, &mut rng) {
                out.push((j, limbs));
            }
        }
    }
    out
}

/// `TickSet::Level`: fits prostheses that entered a prosthetic slot and
/// removes those that left one.
pub(crate) fn reconcile(world: &mut World) {
    let tick = world.resource::<TickCount>().0;
    if let Some(mut ev) = world.get_resource_mut::<ProstheticEvents>()
        && ev.tick != tick
    {
        ev.tick = tick;
        ev.events.clear();
    }
    let order = world.resource::<EntityOrder>().characters.clone();
    for e in order {
        let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
            continue;
        };
        let known = world
            .get_resource_mut::<Known>()
            .is_some_and(|mut k| !k.0.insert(id));
        reconcile_character(world, e, id, known);
    }
}

/// Characters whose prostheses were looked at before.
#[derive(Resource, Debug, Default)]
pub(crate) struct Known(abyssal_core::collections::HashSet<EntityId>);

fn reconcile_character(world: &mut World, e: Entity, id: EntityId, effects: bool) {
    let now = worn_prostheses(world, id);
    let fitted: Vec<Fitted> = world
        .get_resource::<Prostheses>()
        .map(|p| p.0.iter().filter(|f| f.character == id).cloned().collect())
        .unwrap_or_default();
    for f in &fitted {
        if !now.iter().any(|n| n.0 == f.item) {
            remove(world, e, f);
        }
    }
    for (item, component, types) in now {
        if fitted.iter().any(|f| f.item == item) {
            continue;
        }
        fit(world, e, id, item, component, &types, effects);
    }
}

/// Fits a prosthesis (§5.3). `effects`: `OnEquippedAsProsthetic` effects
/// and the install sound event.
pub(crate) fn fit(
    world: &mut World,
    e: Entity,
    id: EntityId,
    item: EntityId,
    component: usize,
    types: &[String],
    effects: bool,
) {
    let mut result = None;
    for_characters(world, &[e], |cx, _, rd| {
        result = Some(fit_limbs(rd, cx.solver, types));
    });
    let Some((served, replaced, connected)) = result else {
        return;
    };
    if let Some(mut p) = world.get_resource_mut::<Prostheses>() {
        p.0.push(Fitted {
            item,
            component,
            character: id,
            limbs: served,
            replaced,
        });
    }
    if !connected {
        tracing::warn!(
            "prosthesis {} cannot be fitted: its limbs are not connected to the main limb",
            item.0
        );
        with_world_inventories(world, |s, f| s.drop_item(f, item, Some(id), true, true));
        return;
    }
    if effects && let Some(ie) = world.resource::<EntityIndex>().get(item) {
        let args = ApplyArgs {
            character: Some(e),
            user: Some(id),
            ..ApplyArgs::new(1.0)
        };
        apply_component_effects(
            world,
            ie,
            component,
            ActionType::OnEquippedAsProsthetic,
            &args,
        );
        if let Some(mut ev) = world.get_resource_mut::<ProstheticEvents>() {
            ev.events.push(ProstheticEvent::Fitted {
                item,
                component,
                character: id,
            });
        }
    }
}

/// Removes a fitted prosthesis (§5.5).
fn remove(world: &mut World, e: Entity, f: &Fitted) {
    // Limbs another fitted prosthesis still serves are kept.
    let keep: Vec<usize> = world
        .get_resource::<Prostheses>()
        .map(|p| {
            p.0.iter()
                .filter(|o| o.character == f.character && o.item != f.item)
                .flat_map(|o| o.limbs.iter().copied())
                .collect()
        })
        .unwrap_or_default();
    if let Some(mut p) = world.get_resource_mut::<Prostheses>() {
        p.0.retain(|o| o.item != f.item);
    }
    let dead_character = world.get::<Character>(e).is_none_or(|c| c.removed);
    if dead_character {
        return;
    }
    // Severed again while restoring state: the events carry "disable
    // sever effects" (no blood, gibs or sounds; `ragdoll.md` §9.5).
    for_characters(world, &[e], |cx, ch, rd| {
        for (joint, limbs) in unfit_limbs(rd, cx.solver, f, &keep) {
            if let Some(ev) = super::sever::restored_event(cx, ch.id, rd, joint, limbs) {
                cx.out.events.push(ev);
            }
        }
    });
    // A hand that is now disconnected drops its item.
    let severed: Vec<usize> = world
        .get::<Ragdoll>(e)
        .map(|rd| {
            (0..rd.limbs.len())
                .filter(|&i| rd.limbs[i].severed)
                .collect()
        })
        .unwrap_or_default();
    drop_hand_items(world, e, &severed);
}

/// Drops the items of severed hands (`ragdoll.md` §9.5 step 4; not items
/// stuck in the hand).
pub(crate) fn drop_hand_items(world: &mut World, e: Entity, limbs: &[usize]) {
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let types: Vec<LimbType> = limbs
        .iter()
        .filter_map(|&i| rd.limbs.get(i).map(|l| l.limb_type))
        .collect();
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    for t in types {
        let slot = match t {
            LimbType::RightHand => slot::RIGHT_HAND,
            LimbType::LeftHand => slot::LEFT_HAND,
            _ => continue,
        };
        with_world_inventories(world, |s, f| {
            let Some(inv) = s.character_inventory(id) else {
                return;
            };
            let Some(i) = s.get(inv) else {
                return;
            };
            let item = (0..i.slots.len())
                .find(|&k| i.slot_type(k) == Some(slot))
                .and_then(|k| i.slots[k].first().copied());
            if let Some(item) = item {
                s.drop_item(f, item, Some(id), true, false);
            }
        });
    }
}

/// §5.6: every worn item serving one of `limbs` as a prosthesis is
/// dropped (its removal re-severs the limbs at once).
pub(crate) fn drop_for_limbs(world: &mut World, e: Entity, limbs: &[usize]) {
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    let items: Vec<EntityId> = world
        .get_resource::<Prostheses>()
        .map(|p| {
            p.0.iter()
                .filter(|f| f.character == id && f.replaced.iter().any(|l| limbs.contains(l)))
                .map(|f| f.item)
                .collect()
        })
        .unwrap_or_default();
    for item in items {
        with_world_inventories(world, |s, f| s.drop_item(f, item, Some(id), true, true));
    }
}

impl crate::sim::Simulation {
    /// Fits what is in a character's prosthetic slots at once and without
    /// effects (§9: while its inventory is loaded, so that the hands it
    /// gives back can hold what comes next).
    pub fn fit_loaded_prostheses(&mut self, character: EntityId) {
        let world = self.world_mut();
        if let Some(e) = world.resource::<EntityIndex>().get(character) {
            reconcile_character(world, e, character, false);
        }
    }

    /// Is a limb of the character replaced by a prosthesis?
    pub fn limb_replaced(&self, character: EntityId, limb: usize) -> bool {
        self.world()
            .get_resource::<Prostheses>()
            .is_some_and(|p| p.replaced(character, limb))
    }

    /// The prosthetic slot types whose natural limb the character still has
    /// (§6).
    pub fn intact_prosthetic_slots(&self, character: EntityId) -> u32 {
        let world = self.world();
        let Some(rd) = world
            .resource::<EntityIndex>()
            .get(character)
            .and_then(|e| world.get::<Ragdoll>(e))
        else {
            return 0;
        };
        let p = world.get_resource::<Prostheses>();
        let intact = |t: LimbType| {
            rd.limbs.iter().enumerate().any(|(i, l)| {
                l.limb_type == t && !l.severed && !p.is_some_and(|p| p.replaced(character, i))
            })
        };
        slot::NAMES
            .iter()
            .filter(|(_, s)| slot_limb(*s).is_some_and(intact))
            .fold(0, |all, (_, s)| all | s)
    }
}

/// The saved `severedjoints` (§9): indices of joints that are severed or
/// touch a limb replaced by a prosthesis, comma separated.
pub fn severed_joints_attribute(world: &World, character: Entity) -> String {
    let (Some(rd), Some(id)) = (
        world.get::<Ragdoll>(character),
        world.get::<Character>(character).map(|c| c.id),
    ) else {
        return String::new();
    };
    let p = world.get_resource::<Prostheses>();
    let replaced = |l: usize| p.is_some_and(|p| p.replaced(id, l));
    rd.joints
        .iter()
        .enumerate()
        .filter_map(|(i, j)| {
            let j = j.as_ref()?;
            (j.severed || replaced(j.limb_a) || replaced(j.limb_b)).then(|| i.to_string())
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Loading `severedjoints` (§9): the joints are severed without effects and
/// the severed limbs skip their fade-out. Prostheses loaded afterwards are
/// fitted by [`crate::sim::Simulation::fit_loaded_prostheses`].
pub fn load_severed_joints(world: &mut World, character: Entity, value: &str) {
    let joints: Vec<usize> = value
        .split(',')
        .filter_map(|s| s.trim().parse::<usize>().ok())
        .collect();
    for_characters(world, &[character], |cx, ch, rd| {
        let mut rng = abyssal_core::random::MtRandom::from_u32(0);
        for &j in &joints {
            if let Some(newly) = rd.sever(cx.solver, j, &mut rng) {
                for &l in &newly {
                    if let Some(limb) = rd.limbs.get_mut(l) {
                        limb.fade_time = 0.0;
                    }
                }
                // Restored state: "disable sever effects" (§9.5).
                if let Some(ev) = super::sever::restored_event(cx, ch.id, rd, j, newly) {
                    cx.out.events.push(ev);
                }
            }
        }
    });
}
