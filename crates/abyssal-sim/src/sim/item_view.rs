// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Read-only views of items for the client's item drawing: where each item
//! is (free, in a container, in a character inventory), its pose, condition
//! and placement, and the evaluation of decorative-sprite conditionals
//! against the simulated state.
//!
//! Rules: `docs/specs/item-sprites.md` §4.2 (conditionals with item
//! matching), §4.4 (properties read by vanilla conditionals), §6.1 (active
//! sprite inputs); `docs/specs/inventory.md`, `docs/specs/item-containers.md`
//! §8 (positions).

use abyssal_content::status_effects::{Comparison, LogicOp, item_matches_all};
use bevy_ecs::prelude::{Entity, World};

use super::characters::Character;
use super::components::NO_SUB;
use super::effects::{Target, WorldEnv};
use super::interaction::{Interactor, ItemInteract};
use super::inventory::{Inventories, Owner, Placements};
use super::machines::{EngineState, VentState};
use super::signals::logic::{Logic, LogicParts};
use super::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Physics};
use super::{Simulation, SubIndex, TickCount};
use crate::physics::ItemTransform;
use crate::{EntityId, Rect};

/// Where an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPlace {
    /// In no inventory: drawn at its body pose or rect.
    Free,
    /// In slot `slot` of the `index`-th container of `container`.
    Container {
        /// The container item.
        container: EntityId,
        /// Index among the container item's `ItemContainer`s.
        index: usize,
        /// Slot index.
        slot: usize,
    },
    /// In slot `slot` of a character's inventory.
    Character {
        /// The character.
        character: EntityId,
        /// Slot index.
        slot: usize,
    },
}

/// What the client needs to draw one item after a tick.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDrawState {
    /// Game id.
    pub id: EntityId,
    /// Prefab index.
    pub prefab: usize,
    /// Submarine index ([`NO_SUB`] outside every submarine: the positions
    /// are world coordinates).
    pub sub: usize,
    /// Rect in sub-local display units (x left, y top, Y up).
    pub rect: Rect,
    /// Pose of the item's physics body when it has one that is enabled
    /// (sub-local display units).
    pub body: Option<ItemTransform>,
    /// The item has a physics body (enabled or not).
    pub has_body: bool,
    /// Instance scale.
    pub scale: f32,
    /// Instance flips.
    pub flipped: [bool; 2],
    /// Instance rotation (radians).
    pub rotation: f32,
    /// Condition and maximum condition, as they look to the player (a
    /// psychosis shows devices as broken).
    pub condition: (f32, f32),
    /// Where it is.
    pub place: ItemPlace,
    /// An attachable holdable attached to a wall.
    pub attached: bool,
    /// The depth its picture is drawn at, when that is not the item's own.
    pub depth: Option<f32>,
}

impl Simulation {
    /// Every item in item list order, as drawn after the last tick.
    pub fn item_draw_states(&self) -> Vec<ItemDrawState> {
        self.item_draw_states_of(0..self.item_count(), &[])
    }

    /// How many items there are.
    pub fn item_count(&self) -> usize {
        self.world().resource::<EntityOrder>().items.len()
    }

    /// [`Self::item_draw_states`] of a range of the item list, which may
    /// reach beyond its end, without the items of the submarines `without`
    /// (by index) says. It only reads, so several threads can share the work.
    pub fn item_draw_states_of(
        &self,
        range: std::ops::Range<usize>,
        without: &[bool],
    ) -> Vec<ItemDrawState> {
        let world = self.world();
        let order = world.resource::<EntityOrder>();
        let end = range.end.min(order.items.len());
        let items = &order.items[range.start.min(end)..end];
        let wanted = |e: &&Entity| {
            let sub = world.get::<SubIndex>(**e).map(|s| s.0);
            !sub.is_some_and(|s| without.get(s) == Some(&true))
        };
        let states = items.iter().filter(wanted);
        states.filter_map(|&e| draw_state(world, e)).collect()
    }

    /// One item's draw state.
    pub fn item_draw_state(&self, id: EntityId) -> Option<ItemDrawState> {
        let world = self.world();
        draw_state(world, world.resource::<EntityIndex>().get(id)?)
    }

    /// Whether all comparisons hold for item `id` with item matching
    /// (`item-sprites.md` §2.2, `conditionals.md` §7): the decorative-sprite
    /// conditionals. An empty list holds; an unknown item fails.
    pub fn item_conditionals_hold(&self, id: EntityId, list: &[Comparison]) -> bool {
        if list.is_empty() {
            return true;
        }
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let env = WorldEnv { world };
        item_matches_all(&env, Target::Item(e), list, LogicOp::And)
    }

    /// The character holds the `Aim` input and may act on input
    /// (`item-sprites.md` §17.2: aiming suppresses highlights unless a
    /// non-sprayer item is held).
    pub fn aim_held(&self, character: EntityId) -> bool {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(character) else {
            return false;
        };
        world.get::<Interactor>(e).is_some_and(|i| i.input.aim.held)
            && world
                .get::<Character>(e)
                .is_some_and(Character::input_allowed)
    }
}

/// What the client needs to draw and aim a turret (`turrets.md` §13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurretView {
    /// Barrel rotation (rad, clockwise convention, `turrets.md` §3.1).
    pub rotation: f32,
    /// Rotation limits (rad).
    pub limits: [f32; 2],
    /// Charge (s).
    pub charge: f32,
    /// Reload timer (s).
    pub reload: f32,
    /// The operator.
    pub user: Option<EntityId>,
    /// Operated within the last second (§4.2).
    pub actively_used: bool,
    /// Barrel pivot (world px, §3.2).
    pub pivot: [f32; 2],
    /// Own projectiles still active.
    pub active_projectiles: usize,
}

impl Simulation {
    /// A turret's drawing and aiming state.
    pub fn turret_view(&self, id: EntityId) -> Option<TurretView> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        if world.get::<super::Disabled>(e).is_some() {
            return None;
        }
        let t = world.get::<super::weapons::Weapon>(e)?.turret.as_ref()?;
        Some(TurretView {
            rotation: t.rotation,
            limits: t.limits,
            charge: t.charge,
            reload: t.reload,
            user: t.user.and_then(|u| world.get::<GameId>(u).map(|g| g.0)),
            actively_used: t.actively_used(),
            pivot: super::weapons::turret::barrel_pivot(world, e)?,
            active_projectiles: t.active_projectiles.len(),
        })
    }
}

impl Simulation {
    /// The battery status a turret's operator HUD shows
    /// (`turret-hud.md` §4.2).
    pub fn turret_hud_power(&mut self, id: EntityId) -> Option<super::weapons::turret::HudPower> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        super::weapons::turret::hud_power(self.world_mut(), e)
    }
}

fn draw_state(world: &World, e: Entity) -> Option<ItemDrawState> {
    let r = world.get_entity(e).ok()?;
    if r.contains::<super::Disabled>() {
        return None;
    }
    // Used up and waiting for its removal: hidden.
    if r.get::<super::weapons::Weapon>()
        .and_then(|w| w.projectile.as_ref())
        .is_some_and(|p| p.removal_pending)
    {
        return None;
    }
    let id = r.get::<GameId>()?.0;
    let prefab = r.get::<ItemRef>()?.prefab;
    let rect = r.get::<LocalRect>()?.0;
    let sub = r.get::<SubIndex>().map_or(NO_SUB, |s| s.0);
    let condition = r
        .get::<ItemCondition>()
        .map_or((100.0, 100.0), |c| (c.value, c.max));
    let condition = if super::psychosis::looks_broken(world, e) {
        (0.0, condition.1)
    } else {
        condition
    };
    let placement = world
        .get_resource::<Placements>()
        .and_then(|p| p.0.get(&id));
    let (body, has_body) = match world.get_resource::<Physics>() {
        Some(p) => match p.0.body(id) {
            Some(h) => {
                let enabled = p.0.solver().body(h).is_some_and(|b| b.is_enabled());
                (
                    if enabled {
                        p.0.item_transform(id)
                    } else {
                        None
                    },
                    true,
                )
            }
            None => (None, false),
        },
        None => (None, false),
    };
    let place = world
        .get_resource::<Inventories>()
        .and_then(|store| {
            let inv = store.get(store.parent(id)?)?;
            let slot = inv.find(id).unwrap_or(0);
            Some(match inv.owner {
                Owner::Item { item, index } => ItemPlace::Container {
                    container: item,
                    index,
                    slot,
                },
                Owner::Character(character) => ItemPlace::Character { character, slot },
            })
        })
        .unwrap_or(ItemPlace::Free);
    Some(ItemDrawState {
        id,
        prefab,
        sub,
        rect,
        body,
        has_body,
        scale: placement.map_or(1.0, |p| p.scale),
        flipped: placement.map_or([false; 2], |p| p.flipped),
        rotation: placement.map_or(0.0, |p| p.rotation),
        condition,
        place,
        attached: r.get::<ItemInteract>().is_some_and(|i| i.attached),
        depth: super::misc_items::singularity::depth(world, e)
            .or_else(|| super::misc_items::furnishing::depth(world, e)),
    })
}

/// Component properties read by decorative-sprite conditionals that the
/// status-effect property table does not model (`item-sprites.md` §4.4):
/// `SmoothedTotalOxygenFlow` (vent), `CurrentBrokenVolume` (engine),
/// `State` and `CanBePicked` (controller). `None` = not such a component.
pub(crate) fn visual_property(
    world: &World,
    e: Entity,
    k: usize,
    name: &str,
) -> Option<VisualValue> {
    if let Some(v) = world.get::<VentState>(e).filter(|v| v.component == k)
        && name == "smoothedtotaloxygenflow"
    {
        return Some(VisualValue::Float(v.smoothed_flow));
    }
    if let Some(s) = world.get::<EngineState>(e).filter(|s| s.component == k)
        && name == "currentbrokenvolume"
    {
        // engine-steering.md §4: 0 above 10 % condition, else
        // |target force| / 100 × (1 − condition % / 10).
        let pct = world.get::<ItemCondition>(e).map_or(100.0, |c| {
            if c.max > 0.0 {
                c.value / c.max * 100.0
            } else {
                0.0
            }
        });
        return Some(VisualValue::Float(if pct > 10.0 {
            0.0
        } else {
            s.target_force.abs() / 100.0 * (1.0 - pct / 10.0)
        }));
    }
    let ii = world.get::<ItemInteract>(e)?;
    let c = ii.controller(k)?;
    match name {
        "state" => {
            let parts = world.get::<LogicParts>(e)?;
            match &parts.0.get(c.logic?)?.kind {
                Logic::Controller(p) => Some(VisualValue::Bool(p.state)),
                _ => None,
            }
        }
        "canbepicked" => {
            // item-sprites.md §10: false for 0.5 s after each use.
            let now = world
                .get_resource::<TickCount>()
                .map_or(0.0, |t| t.0 as f64 * super::clock::STEP);
            let recent = c.last_use.is_some_and(|t| now - t < 0.5);
            let pickable = ii.components.get(k).is_some_and(|d| d.can_be_picked);
            Some(VisualValue::Bool(pickable && !recent))
        }
        _ => None,
    }
}

/// A value of [`visual_property`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VisualValue {
    /// A float.
    Float(f32),
    /// A boolean.
    Bool(bool),
}
