// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The respawn shuttle as a thing of the simulation: held still above the level, made ready,
//! placed, sent away.
//!
//! Rules: `docs/specs/net-respawn.md` §3–§5. When any of it happens is the network layer's matter.

use abyssal_physics::{BodyType, NoListener, Vec2};
use bevy_ecs::prelude::Entity;

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::components::{EntityIndex, EntityOrder, GameId, ItemCondition, Physics, SubIndex};
use crate::sim::creatures;
use crate::sim::doors::DoorState;
use crate::sim::interaction::ItemInteract;
use crate::sim::items::RuntimePrefabs;
use crate::sim::level::DEFAULT_CRUSH_DEPTH;
use crate::sim::machines::steering::{Destination, SteeringState};
use crate::sim::power::{PowerNet, Role};
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::supplies::{SupplyLevel, SupplyMode};
use crate::sim::water::HullState;
use crate::sim::wiring::WireState;

/// The cabinets whose content comes anew with every trip.
const RESPAWN_CONTAINER: &str = "respawncontainer";
/// The team of a radio that only talks to its own kind.
const NEUTRAL_TEAM: &str = "FriendlyNPC";

impl Simulation {
    fn items_of(&self, sub: usize) -> Vec<Entity> {
        self.world()
            .resource::<EntityOrder>()
            .items
            .iter()
            .copied()
            .filter(|&e| self.world().get::<SubIndex>(e).is_some_and(|s| s.0 == sub))
            .collect()
    }

    /// Makes a submarine the respawn shuttle, as both sides do when they build the round: its radio
    /// does not reach the others, its wires cannot be taken out, and it waits at `place`.
    pub fn prepare_shuttle(&mut self, sub: usize, place: [f32; 2]) {
        for e in self.items_of(sub) {
            let world = self.world_mut();
            if let Some(mut parts) = world.get_mut::<LogicParts>(e) {
                for part in &mut parts.0 {
                    if let Logic::Wifi(radio) = &mut part.kind {
                        NEUTRAL_TEAM.clone_into(&mut radio.team);
                    }
                }
            }
            if let Some(mut wire) = world.get_mut::<WireState>(e) {
                wire.locked = true;
            }
        }
        self.place_submarine(sub, place);
        self.hold_submarine(sub, true);
    }

    /// Fixes a submarine where it is, or lets it go.
    pub fn hold_submarine(&mut self, sub: usize, hold: bool) {
        let kind = if hold {
            BodyType::Static
        } else {
            BodyType::Dynamic
        };
        let mut physics = self.world_mut().resource_mut::<Physics>();
        let Some(body) = physics.0.submarine_body(sub) else {
            return;
        };
        let solver = physics.0.solver_mut();
        if let Err(e) = solver.set_body_type(body, kind, &mut NoListener) {
            tracing::warn!("the submarine {sub} cannot be held or let go: {e}");
        }
    }

    /// Puts a submarine somewhere (px) with everything in it, at rest and not docked to anything.
    pub fn place_submarine(&mut self, sub: usize, place: [f32; 2]) {
        self.undock_submarine(sub);
        let mut physics = self.world_mut().resource_mut::<Physics>();
        let Some(now) = physics.0.submarine_world_position(sub) else {
            return;
        };
        physics
            .0
            .move_submarine(sub, [place[0] - now[0], place[1] - now[1]]);
        physics.0.set_submarine_velocity(sub, Vec2::ZERO);
    }

    fn undock_submarine(&mut self, sub: usize) {
        let ports: Vec<EntityId> = self
            .docking_ports()
            .iter()
            .filter(|p| p.sub == Some(sub) && p.docked)
            .map(|p| p.id)
            .collect();
        for port in ports {
            self.undock_port(port);
        }
    }

    /// Puts a submarine into the state it had when it was new: everything whole and charged, dry
    /// and with fresh air, holding its position.
    pub fn refurbish_submarine(&mut self, sub: usize) {
        self.repair_walls_of(&[sub]);
        self.repair_items_of(&[sub]);
        self.charge_batteries(sub);
        for e in self.items_of(sub) {
            let world = self.world();
            let whole = world.get::<ItemCondition>(e).map(|c| c.max);
            if let (Some(whole), Some(id)) = (whole, world.get::<GameId>(e).map(|g| g.0)) {
                self.set_item_condition(id, whole);
            }
            let world = self.world_mut();
            if let Some(mut door) = world.get_mut::<DoorState>(e) {
                door.set_stuck(0.0);
            }
            if let Some(mut steering) = world.get_mut::<SteeringState>(e) {
                steering.set_autopilot(true);
                steering.set_maintain_position();
            }
        }
        let rooms: Vec<Entity> = self.world().resource::<EntityOrder>().hulls.clone();
        for e in rooms {
            if let Some(mut room) = self.world_mut().get_mut::<HullState>(e)
                && room.sub == sub
            {
                room.water = 0.0;
                room.oxygen = room.volume();
            }
        }
    }

    fn charge_batteries(&mut self, sub: usize) {
        let items = self.items_of(sub);
        let ids: Vec<EntityId> = items
            .into_iter()
            .filter_map(|e| self.world().get::<GameId>(e).map(|g| g.0))
            .collect();
        let mut net = self.world_mut().resource_mut::<PowerNet>();
        let wanted: Vec<usize> = ids.iter().filter_map(|&id| net.item_index(id)).collect();
        for device in net.devices_mut() {
            if let Role::Battery(battery) = &mut device.role
                && wanted.contains(&device.item)
            {
                let full = battery.effective_capacity();
                battery.set_charge(full);
            }
        }
    }

    /// Whether nobody alive is in a submarine.
    #[must_use]
    pub fn submarine_deserted(&self, sub: usize) -> bool {
        self.characters_in(sub)
            .into_iter()
            .all(|(c, _)| self.character_health(c).is_none_or(|h| h.dead))
    }

    /// What lies in the cabinets that are filled for every trip.
    #[must_use]
    pub fn respawn_cargo(&self, sub: usize) -> Vec<EntityId> {
        let Some(store) = self.inventories() else {
            return Vec::new();
        };
        let cabinets = self.respawn_cabinets(sub);
        self.items_of(sub)
            .into_iter()
            .filter_map(|e| self.world().get::<GameId>(e).map(|g| g.0))
            .filter(|&item| {
                let mut inside = item;
                // Bounded: a cabinet is never this deep.
                for _ in 0..16 {
                    let Some(holder) = store.container_of(inside) else {
                        return false;
                    };
                    if cabinets.contains(&holder) {
                        return true;
                    }
                    inside = holder;
                }
                false
            })
            .collect()
    }

    fn respawn_cabinets(&self, sub: usize) -> Vec<EntityId> {
        let index = self.world().resource::<EntityIndex>();
        let here = |id: &EntityId| {
            index
                .get(*id)
                .and_then(|e| self.world().get::<SubIndex>(e))
                .is_some_and(|s| s.0 == sub)
        };
        let mut found = self.items_with_tag(RESPAWN_CONTAINER);
        found.retain(here);
        found
    }

    /// Marks the cabinets of a shuttle for the round's missions, so that content can say what only
    /// belongs into them there (`net-pvp.md` §4).
    pub fn mark_respawn_cabinets<'a>(
        &mut self,
        sub: usize,
        mission_types: impl Iterator<Item = &'a str>,
    ) {
        let cabinets = self.respawn_cabinets(sub);
        for ty in mission_types {
            let tag = format!("{RESPAWN_CONTAINER}_{}", ty.to_ascii_lowercase());
            for &cabinet in &cabinets {
                let entity = self.world().resource::<EntityIndex>().get(cabinet);
                if let Some(e) = entity {
                    crate::sim::info::idcard::add_tag(self.world_mut(), e, &tag);
                }
            }
        }
    }

    /// Fills the cabinets that are filled for every trip.
    pub fn fill_respawn_cabinets(
        &mut self,
        sub: usize,
        mode: SupplyMode,
        level: Option<&SupplyLevel>,
    ) -> Vec<EntityId> {
        self.respawn_cabinets(sub)
            .into_iter()
            .flat_map(|cabinet| self.regenerate_loot(cabinet, 0, 0.0, mode, level))
            .collect()
    }

    /// Puts an item into the first container of a submarine that takes it.
    pub fn stow_item(&mut self, sub: usize, item: EntityId) -> bool {
        let holders: Vec<EntityId> = self
            .items_of(sub)
            .into_iter()
            .filter(|&e| {
                let shut = self.world().get::<ItemInteract>(e);
                shut.is_none_or(|i| !i.non_interactable && !i.non_player_team_interactable)
            })
            .filter_map(|e| self.world().get::<GameId>(e).map(|g| g.0))
            .filter(|&id| id != item && !self.net_containers(id).is_empty())
            .collect();
        holders
            .into_iter()
            .any(|holder| self.put_in_container(holder, 0, item, None))
    }

    /// Whether an item lies somewhere in a submarine, in nobody's hands or pockets.
    #[must_use]
    pub fn item_left_in(&self, item: EntityId, sub: usize) -> bool {
        let store = self.inventories();
        let carried = store.is_some_and(|s| s.owning_character_inventory(item).is_some());
        let root = store.and_then(|s| s.root_container(item)).unwrap_or(item);
        let here = self
            .world()
            .resource::<EntityIndex>()
            .get(root)
            .and_then(|e| self.world().get::<SubIndex>(e))
            .is_some_and(|s| s.0 == sub);
        here && !carried
    }

    /// Takes a character out of the round with everything they have.
    pub fn dismiss_character(&mut self, character: EntityId) {
        let Some(e) = self.character_entity(character) else {
            return;
        };
        creatures::remove_belongings(self.world_mut(), e);
        self.remove_character(character);
    }

    /// The first item prefab with a tag.
    #[must_use]
    pub fn tagged_prefab(&self, tag: &str) -> Option<String> {
        let prefabs = self.world().get_resource::<RuntimePrefabs>()?;
        let has = |tags: &[String]| tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
        let found = prefabs.0.iter().find(|p| has(&p.tags))?;
        Some(found.identifier.clone())
    }

    /// Whether a submarine is deeper than what an ordinary one can take.
    #[must_use]
    pub fn beyond_usual_depth(&self, sub: usize) -> bool {
        self.physics()
            .submarine_world_position(sub)
            .and_then(|p| self.real_world_depth(p[1]))
            .is_some_and(|depth| depth > DEFAULT_CRUSH_DEPTH)
    }

    /// Sends a submarine home: doors shut, undocked, on its way to the start of the level.
    pub fn send_submarine_home(&mut self, sub: usize) {
        self.undock_submarine(sub);
        for e in self.items_of(sub) {
            let world = self.world_mut();
            if let Some(mut door) = world.get_mut::<DoorState>(e)
                && door.open
            {
                door.set_state(false);
            }
            if let Some(mut steering) = world.get_mut::<SteeringState>(e) {
                steering.set_level_destination(Destination::LevelStart);
            }
        }
    }
}
