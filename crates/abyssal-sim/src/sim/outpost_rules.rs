// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What visitors may not do to an outpost: rewire its devices and take
//! them off the walls. The crew may in an outpost of its own.
//!
//! Rules: docs/specs/outpost-generation.md §17.2;
//! docs/specs/home-harbor/03-ownership.md §6.

use bevy_ecs::prelude::{Component, Entity, World};

use abyssal_content::jobs::Team;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::interaction::RequirementKind;

use super::docking::{DockedSubs, SubTypes};
use super::info::SubAccess;
use super::info::crew::WayPoints;
use super::interaction::ItemInteract;
use super::machines::reactor::ReactorState;
use super::wiring::PanelState;
use super::{EntityIndex, EntityOrder, ItemRef, Simulation, SubIndex};
use crate::EntityId;

/// What the ID cards of outpost people have besides the tags of their spawn
/// points.
const NPC_CARD: &str = "outpostnpc";
/// The tag of every ID card.
const ANY_CARD: &str = "idcard";
/// What some outpost modules set for their reactors.
const REACTOR: [&str; 3] = ["fuelconsumptionrate", "meltdowndelay", "firedelay"];

/// The item stays on its wall whoever wants to take it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fastened;

/// The items of a submarine and of what belongs to it.
fn items_of(world: &World, sub: usize) -> Vec<Entity> {
    let mut items = world.resource::<EntityOrder>().items.clone();
    items.retain(|&e| {
        world
            .get::<SubIndex>(e)
            .is_some_and(|s| s.0 == sub || super::ai::conduct::part_of(world, s.0, sub))
    });
    items
}

/// An attached item may be taken off its wall (`inventory.md` §7.4).
pub(crate) fn detachable(world: &World, item: Entity) -> bool {
    world.get::<Fastened>(item).is_none()
        && !world
            .get::<PanelState>(item)
            .is_some_and(PanelState::effectively_locked)
}

impl Simulation {
    /// The submarine is an outpost of an outpost level (not one beside the
    /// exits of an ordinary level).
    pub fn is_the_outpost(&self, sub: usize) -> bool {
        let world = self.world();
        world
            .get_resource::<super::npcs::NpcState>()
            .is_some_and(|n| n.outpost_level)
            && world
                .get_resource::<SubAccess>()
                .and_then(|a| a.0.get(sub))
                .is_some_and(|s| s.outpost)
    }

    /// Secures the devices of an outpost and of what belongs to it: they
    /// stay on their walls, and unless `rewireable` their wires stay put.
    pub fn secure_outpost(&mut self, sub: usize, rewireable: bool) {
        let world = self.world_mut();
        for e in items_of(world, sub) {
            if !rewireable && let Some(mut p) = world.get_mut::<PanelState>(e) {
                p.temp_locked = true;
            }
            let fastened = world.get::<ItemInteract>(e).is_some_and(|i| {
                i.attached && !i.components.iter().any(|c| c.name == "levelresource")
            });
            if fastened {
                world.entity_mut(e).insert(Fastened);
            }
        }
    }

    /// The character is in a submarine or an outpost whose team is friendly to
    /// theirs (`round-flow.md` §7.6).
    pub fn on_friendly_sub(&self, character: EntityId) -> bool {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(character) else {
            return false;
        };
        let sub = self.character_brief(character).and_then(|b| b.sub);
        sub.is_some_and(|s| {
            let own = super::info::team_of(world, e);
            let theirs = super::ai::conduct::sub_team(world, s);
            super::ai::hulls::teams_friendly(own, theirs)
        })
    }

    /// Tells whose an outpost is, with all that is docked to it except the
    /// player's own submarines.
    pub fn set_outpost_team(&mut self, sub: usize, team: Team) {
        let world = self.world_mut();
        let docked = world.get_resource::<DockedSubs>();
        let near = |s: usize| docked.map_or_else(Vec::new, |d| d.docked_to(s));
        let main = super::events::actions::main_sub(world);
        let types = world.get_resource::<SubTypes>();
        let of_the_crew = |s: usize| {
            let kind = types.and_then(|t| t.0.get(s));
            let own = kind.is_some_and(|t| t.eq_ignore_ascii_case("player"));
            Some(s) == main || own && main.is_some_and(|m| near(s).contains(&m))
        };
        let mut parts = vec![sub];
        let mut k = 0;
        while let Some(&s) = parts.get(k) {
            for other in near(s) {
                if !parts.contains(&other) && !of_the_crew(other) {
                    parts.push(other);
                }
            }
            k += 1;
        }
        if let Some(mut access) = world.get_resource_mut::<SubAccess>() {
            for s in parts {
                if let Some(i) = access.0.get_mut(s) {
                    i.team = team;
                }
            }
        }
    }

    /// Hands an outpost to the crew: its devices can be rewired, taken off
    /// and used, and any ID card opens what only its people could open.
    pub fn hand_over_outpost(&mut self, sub: usize, prefabs: &MapPrefabs) {
        let points = self.world().get_resource::<WayPoints>();
        let mut cards: Vec<String> = points
            .iter()
            .flat_map(|w| &w.0)
            .filter(|p| p.sub == sub)
            .flat_map(|p| &p.id_card_tags)
            .map(|t| t.to_ascii_lowercase())
            .collect();
        cards.push(NPC_CARD.to_owned());
        let world = self.world_mut();
        for e in items_of(world, sub) {
            world.entity_mut(e).remove::<Fastened>();
            if let Some(mut p) = world.get_mut::<PanelState>(e) {
                p.temp_locked = false;
            }
            if let Some(mut i) = world.get_mut::<ItemInteract>(e) {
                i.non_player_team_interactable = false;
                let picked = i.components.iter_mut().flat_map(|c| &mut c.required);
                for id in picked
                    .filter(|r| r.kind == RequirementKind::Picked)
                    .flat_map(|r| &mut r.identifiers)
                {
                    if cards.contains(id) {
                        ANY_CARD.clone_into(id);
                    }
                }
            }
            let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
                continue;
            };
            let Some(mut reactor) = world.get_mut::<ReactorState>(e) else {
                continue;
            };
            let parts = prefabs.items.get(prefab).map(|p| &p.components);
            let element = parts.into_iter().flatten().map(|c| &c.element);
            for el in element.filter(|e| e.attr("fuelconsumptionrate").is_some()) {
                for name in REACTOR {
                    if let Some(v) = el.attr(name) {
                        reactor.apply_attribute(name, v);
                    }
                }
            }
        }
    }
}
