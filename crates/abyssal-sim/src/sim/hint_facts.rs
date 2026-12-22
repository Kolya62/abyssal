// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the in-game hints want to know about the controlled character's
//! situation. The hints themselves are the client's.
//!
//! Rules: `docs/specs/hints.md` §3.

use abyssal_content::prefabs::inventory::slot;

use bevy_ecs::prelude::{Entity, World};

use super::ai::items as ai_items;
use super::characters::Character;
use super::components::GameId;
use super::doors::DoorState;
use super::inventory::Inventories;
use super::water::{GapState, HullState};
use super::{EntityIndex, ItemCondition, Simulation};
use crate::EntityId;

// Matches original behaviour: hints.md §3.
const DOOR_RANGE: f32 = 400.0;
const HIGH_PRESSURE: f32 = 5.0;
const MUCH_WATER: f32 = 75.0;
const LOW_FUEL: f32 = 1.0;
/// The order to take the marked items apart.
const DECONSTRUCT: &str = "deconstructitems";

/// The situation of a character.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HintFacts {
    /// Worn diving gear with nothing left to breathe.
    pub empty_diving_gear: bool,
    /// In a suit that does not stand the pressure outside a near door.
    pub weak_suit: bool,
    /// A near door leads to a room under high pressure.
    pub pressure_behind_door: bool,
    /// A near door leads to a flooded room.
    pub water_behind_door: bool,
    /// The selected reactor runs with more than one rod.
    pub extra_rods: bool,
    /// A reactor of the player's submarine is out of fuel.
    pub reactor_empty: bool,
    /// Ballast flora has broken through in the character's room.
    pub flora: bool,
    /// The sonar the character works shows something hostile.
    pub sonar_enemy: bool,
    /// A radio it carries ready is jammed.
    pub radio_jammed: bool,
    /// The hands are locked.
    pub handcuffed: bool,
    /// A toolbelt is worn in the bag slot.
    pub toolbelt: bool,
    /// The autopilot of its submarine is on the last node of the way to the
    /// level's end (`true`) or start (`false`).
    pub autopilot_arrived: Option<bool>,
    /// Items wait to be brought to the player's submarine, or a crew bot
    /// takes things apart aboard an outpost and what comes out will.
    pub relocating: bool,
    /// Number of items marked for deconstruction.
    pub marked: usize,
    /// Somebody has the order to deconstruct the marked items.
    pub deconstruct_order: bool,
    /// Everything the character carries: item and prefab index.
    pub carried: Vec<(EntityId, usize)>,
    /// What it wears and holds.
    pub equipped: Vec<EntityId>,
}

/// Where the autopilot of a submarine of `team` has arrived.
fn own_autopilot(world: &World, team: abyssal_content::jobs::Team) -> Option<bool> {
    let items = &world.get_resource::<super::EntityOrder>()?.items;
    items.iter().find_map(|&e| {
        let s = world.get::<super::SteeringState>(e)?;
        let sub = super::ai::conduct::sub_of(world, e)?;
        let outpost = world
            .get_resource::<super::info::SubAccess>()
            .and_then(|a| a.0.get(sub))
            .is_some_and(|s| s.outpost);
        let level = s.level_end_selected() || s.level_start_selected();
        let on = s.autopilot() && !s.maintain_pos() && level && !outpost;
        (on && super::ai::conduct::sub_team(world, sub) == team && s.nav.at_last_node(world))
            .then(|| s.level_end_selected())
    })
}

/// A bot works at a deconstructor of an outpost.
fn bot_deconstructs(world: &World) -> bool {
    let Some(order) = world.get_resource::<super::EntityOrder>() else {
        return false;
    };
    let controlled = world
        .get_resource::<super::crew::CrewState>()
        .and_then(|c| c.controlled);
    order.items.iter().any(|&e| {
        let Some(d) = world.get::<super::fabricators::DeconstructorState>(e) else {
            return false;
        };
        let user = d.user.filter(|_| d.active);
        user.and_then(|u| world.get::<GameId>(u))
            .is_some_and(|u| Some(u.0) != controlled)
            && super::ai::conduct::sub_of(world, e)
                .and_then(|s| world.get_resource::<super::info::SubAccess>()?.0.get(s))
                .is_some_and(|s| s.outpost)
    })
}

/// Items an item contains.
fn contents(world: &World, id: EntityId) -> Vec<Entity> {
    world
        .get_resource::<EntityIndex>()
        .and_then(|index| index.get(id))
        .map_or_else(Vec::new, |e| ai_items::contained(world, e))
}

/// The item worn in the slot kind `kind`.
fn worn_in(world: &World, character: EntityId, kind: u32) -> Option<EntityId> {
    let store = world.get_resource::<Inventories>()?;
    let inv = store.get(store.character_inventory(character)?)?;
    inv.slots
        .iter()
        .enumerate()
        .find(|(k, _)| inv.slot_type(*k) == Some(kind))
        .and_then(|(_, s)| s.first().copied())
}

fn fuel_left(world: &World, gear: EntityId) -> bool {
    contents(world, gear)
        .into_iter()
        .any(|e| world.get::<ItemCondition>(e).is_some_and(|c| c.value > 0.0))
}

/// The active sonar `sonar` has a hostile creature in range.
// Abyssal: the original waits for the ping to pass it, at most a second or
// two later.
fn sonar_shows_enemy(world: &World, sonar: Entity, user: Entity) -> bool {
    let Some(state) = world.get::<super::SonarState>(sonar).filter(|s| s.active) else {
        return false;
    };
    let range = state.range();
    let Some(at) = super::ai::conduct::position(world, user) else {
        return false;
    };
    let characters = &world.resource::<super::EntityOrder>().characters;
    characters.iter().any(|&c| {
        c != user
            && world
                .get::<Character>(c)
                .is_some_and(|ch| ch.alive && ch.enabled && !ch.removed && ch.hull.is_none())
            && !super::ai::hulls::friendly(world, user, c)
            && super::ai::conduct::position(world, c)
                .is_some_and(|p| (p[0] - at[0]).hypot(p[1] - at[1]) < range)
    })
}

impl Simulation {
    /// An item of an outpost holds something that may not be taken.
    pub fn looting_is_stealing(&self, id: EntityId) -> bool {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let outpost = super::ai::conduct::sub_of(world, e)
            .and_then(|s| world.get_resource::<super::info::SubAccess>()?.0.get(s))
            .is_some_and(|s| s.outpost);
        outpost
            && ai_items::contained(world, e)
                .into_iter()
                .any(|i| super::ai::theft::illegitimate(world, i))
    }

    /// The situation of character `id` (`None`: unknown).
    pub fn hint_facts(&self, id: EntityId) -> Option<HintFacts> {
        let world = self.world();
        let index = world.get_resource::<EntityIndex>()?;
        let e = index.get(id)?;
        let ch = world.get::<Character>(e)?;
        let mut out = HintFacts {
            handcuffed: self.hands_locked(id),
            radio_jammed: super::crew::radio_jammed(world, id),
            equipped: self.equipped_items(id),
            ..HintFacts::default()
        };
        for i in ai_items::inventory_items(world, e) {
            if let (Some(g), Some(r)) = (world.get::<GameId>(i), world.get::<super::ItemRef>(i)) {
                out.carried.push((g.0, r.prefab));
            }
        }
        out.autopilot_arrived = own_autopilot(world, super::info::team_of(world, e));
        out.relocating = bot_deconstructs(world) || self.items_left_behind() > 0;
        out.marked = world
            .get_resource::<super::crew::CrewState>()
            .map_or(0, |c| c.deconstruct.len());
        out.deconstruct_order = self.crew_members().into_iter().any(|c| {
            let orders = self.character_orders(c);
            let is = |o: &super::crew::Order| o.identifier().eq_ignore_ascii_case(DECONSTRUCT);
            orders.iter().any(is)
        });
        let tagged = |item: EntityId, tag: &str| {
            index
                .get(item)
                .is_some_and(|e| ai_items::has_tag(world, e, tag))
        };
        let suit = worn_in(world, id, slot::OUTER_CLOTHES);
        out.empty_diving_gear = suit.is_some_and(|s| tagged(s, "diving") && !fuel_left(world, s));
        out.toolbelt = worn_in(world, id, slot::BAG)
            .and_then(|b| index.get(b))
            .and_then(|b| super::events::world::item_identifier(world, b))
            .is_some_and(|b| b.eq_ignore_ascii_case("toolbelt"));
        let heavy = suit.is_some_and(|s| tagged(s, "deepdiving"));
        if let Some(hull) = ch.hull {
            self.doors_nearby(e, hull, heavy, id, &mut out);
            out.flora = world
                .get::<HullState>(hull)
                .is_some_and(|h| super::ballast_flora::hull_needs_report(world, hull, h.sub));
        }
        out.sonar_enemy = self
            .interaction(id)
            .and_then(|v| index.get(v.selected?))
            .is_some_and(|sonar| sonar_shows_enemy(world, sonar, e));
        if let Some(r) = self.interaction(id).and_then(|v| v.selected)
            && self.reactor(r).is_some_and(|r| r.power_on)
        {
            let rods = contents(world, r)
                .into_iter()
                .filter(|&i| ai_items::has_tag(world, i, "reactorfuel"));
            out.extra_rods = rods.count() > 1;
        }
        let own = |item: EntityId| {
            index
                .get(item)
                .and_then(|e| super::ai::conduct::sub_of(world, e))
                .is_some_and(|s| {
                    super::ai::conduct::sub_team(world, s) == super::info::team_of(world, e)
                })
        };
        out.reactor_empty = super::machines::devices::reactor_snapshots(world)
            .iter()
            .filter(|r| own(r.id))
            .filter_map(|r| self.reactor(r.id))
            .any(|r| r.power_on && r.available_fuel < LOW_FUEL);
        Some(out)
    }

    /// The hints about doors of the character's room.
    fn doors_nearby(
        &self,
        character: Entity,
        hull: Entity,
        heavy: bool,
        id: EntityId,
        out: &mut HintFacts,
    ) {
        let world = self.world();
        let Some(room) = world.get::<HullState>(hull) else {
            return;
        };
        let Some(at) = super::ai::conduct::position(world, character) else {
            return;
        };
        let team = super::info::team_of(world, character);
        let sub_team = super::ai::conduct::sub_team(world, room.sub);
        let friendly = sub_team == team || sub_team == abyssal_content::jobs::Team::FriendlyNpc;
        let protected = self.protected_from_pressure(id);
        let doors = world
            .get_resource::<super::EntityOrder>()
            .into_iter()
            .flat_map(|o| &o.items)
            .filter_map(|&e| Some((e, world.get::<DoorState>(e)?)))
            .filter(|(_, d)| !d.impassable);
        for (door, state) in doors {
            let Some(gap) = state
                .gap
                .filter(|g| room.gaps.contains(g))
                .and_then(|g| world.get::<GapState>(g))
            else {
                continue;
            };
            let near = super::ai::conduct::position(world, door)
                .is_some_and(|p| (p[0] - at[0]).hypot(p[1] - at[1]) <= DOOR_RANGE);
            if !near {
                continue;
            }
            if gap.links.len() != 2 {
                out.weak_suit |= heavy && !protected;
                continue;
            }
            if !friendly || heavy {
                continue;
            }
            for next in gap.links.iter().filter(|&&h| h != hull) {
                let Some(h) = world.get::<HullState>(*next) else {
                    continue;
                };
                out.pressure_behind_door |= h.lethal > HIGH_PRESSURE;
                // Ballast is meant to be flooded.
                out.water_behind_door |= h.water_percentage() > MUCH_WATER && !h.is_wet_room;
            }
        }
    }

    /// The character's protection reaches the depth it is at.
    fn protected_from_pressure(&self, id: EntityId) -> bool {
        let depth = self
            .character_brief(id)
            .and_then(|b| self.real_world_depth(b.position[1]))
            .unwrap_or(super::level::DEPTH_WITHOUT_LEVEL);
        self.character_health(id)
            .is_some_and(|h| h.pressure_protection >= depth)
    }
}
