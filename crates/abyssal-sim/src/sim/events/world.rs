// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What events read from the simulation: entity lists in list order,
//! players and bots, item identifiers and tags, hulls, waypoints with
//! their tags and spawn types, submarine types, and the shared filters of
//! `TagAction`.
//!
//! Rules: `docs/specs/events.md` §9.4; `docs/specs/event-actions.md`
//! §9.25 (shared filters), §6.4 (spawn point data).

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Entity, Resource, World};

use super::targets::Target;
use crate::sim::characters::Character;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::components::{EntityIndex, EntityOrder, GameId, ItemRef, StructureRef, SubIndex};
use crate::sim::water::HullState;
use crate::{EntityId, EntityKind};

/// One waypoint as events see it.
#[derive(Debug, Clone)]
pub struct EventWayPoint {
    /// Game id.
    pub id: EntityId,
    /// Submarine index (waypoints of level geometry do not exist yet).
    pub sub: Option<usize>,
    /// Sub-local position.
    pub local: [f32; 2],
    /// `SpawnType` flags (`Path` = 0).
    pub spawn: u8,
    /// Tags, lower-cased.
    pub tags: Vec<String>,
    /// Disabled.
    pub disabled: bool,
    /// On a door (gap) or a ladder.
    pub door_or_ladder: bool,
}

/// Static data events need from the loaded records.
#[derive(Resource, Debug, Default, Clone)]
pub struct EventWorld {
    /// Waypoints in list order.
    pub waypoints: Vec<EventWayPoint>,
    /// Submarine type of every loaded submarine (`sub_type` as written).
    pub sub_types: Vec<String>,
    /// Their names.
    pub sub_names: Vec<String>,
    /// Hull room-name text keys by hull game id.
    pub room_names: HashMap<EntityId, String>,
    /// Structure prefab identifiers by prefab index.
    pub structure_ids: Vec<String>,
    /// The outpost module tags of hulls, lower-cased, by hull game id
    /// (`outpost-generation.md`: every hull carries its module's flags).
    pub module_tags: HashMap<EntityId, Vec<String>>,
}

/// Whether the hull carries one of the outpost module tags (lower case).
pub fn hull_in_module(world: &World, hull: Entity, wanted: &[String]) -> bool {
    let id = world.get::<GameId>(hull).map(|g| g.0);
    id.zip(world.get_resource::<EventWorld>())
        .and_then(|(id, w)| w.module_tags.get(&id))
        .is_some_and(|tags| tags.iter().any(|t| wanted.contains(t)))
}

/// Outpost NPCs registered by spawning (`events.md` §9.4.2): key = the
/// human prefab identifier, lower-cased.
#[derive(Resource, Debug, Default, Clone)]
pub struct OutpostNpcs(pub HashMap<String, Vec<Entity>>);

/// Builds the resources from the loaded records.
pub fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    let mut out = EventWorld {
        structure_ids: prefabs
            .structures
            .iter()
            .map(|s| s.identifier.clone())
            .collect(),
        ..EventWorld::default()
    };
    for (sub, s) in records.submarines.iter().enumerate() {
        out.sub_types.push(s.sub_type.clone());
        out.sub_names.push(s.name.clone());
        for e in &s.entities {
            match &e.kind {
                EntityKind::WayPoint(wp) => out.waypoints.push(EventWayPoint {
                    id: e.id,
                    sub: Some(sub),
                    local: [
                        e.rect.x as f32 + e.rect.w as f32 / 2.0,
                        e.rect.y as f32 - e.rect.h as f32 / 2.0,
                    ],
                    spawn: spawn_flags(&wp.spawn),
                    tags: wp.tags.iter().map(|t| t.to_lowercase()).collect(),
                    disabled: e.disabled,
                    door_or_ladder: wp.gap.is_some() || wp.ladder.is_some(),
                }),
                EntityKind::Hull(h) => {
                    out.room_names.insert(e.id, h.room_name.clone());
                }
                _ => {}
            }
        }
    }
    world.insert_resource(out);
    world.insert_resource(OutpostNpcs::default());
}

/// `SpawnType` flags from the written names.
pub fn spawn_flags(value: &str) -> u8 {
    let mut out = 0;
    for part in value.split(',') {
        let p = part.trim().to_ascii_lowercase();
        if let Some((_, v)) = abyssal_content::events::actions::SPAWN_TYPES
            .iter()
            .find(|(n, _)| *n == p)
        {
            out |= v;
        }
    }
    out
}

/// Characters in list order (not removed).
pub fn characters(world: &World) -> Vec<Entity> {
    world
        .get_resource::<EntityOrder>()
        .map(|o| {
            o.characters
                .iter()
                .copied()
                .filter(|&e| world.get::<Character>(e).is_some_and(|c| !c.removed))
                .collect()
        })
        .unwrap_or_default()
}

/// Items in list order.
pub fn items(world: &World) -> Vec<Entity> {
    world
        .get_resource::<EntityOrder>()
        .map(|o| o.items.clone())
        .unwrap_or_default()
}

/// Structures in list order.
pub fn structures(world: &World) -> Vec<Entity> {
    world
        .get_resource::<EntityOrder>()
        .map(|o| o.structures.clone())
        .unwrap_or_default()
}

/// Hulls in list order.
pub fn hulls(world: &World) -> Vec<Entity> {
    world
        .get_resource::<EntityOrder>()
        .map(|o| o.hulls.clone())
        .unwrap_or_default()
}

/// Loaded submarine count.
pub fn submarine_count(world: &World) -> usize {
    world
        .get_resource::<EventWorld>()
        .map_or(0, |w| w.sub_types.len())
}

/// A submarine's type as written.
pub fn submarine_type(world: &World, sub: usize) -> Option<&str> {
    world
        .get_resource::<EventWorld>()?
        .sub_types
        .get(sub)
        .map(String::as_str)
}

/// A removed (or never valid) target.
pub fn removed(world: &World, t: Target) -> bool {
    match t {
        Target::Character(e) => world.get::<Character>(e).is_none_or(|c| c.removed),
        Target::Item(e) => world.get::<ItemRef>(e).is_none(),
        Target::Hull(e) => world.get::<HullState>(e).is_none(),
        Target::Structure(e) => world.get::<StructureRef>(e).is_none(),
        Target::WayPoint(_) => false,
        Target::Submarine(s) => s >= submarine_count(world),
    }
}

/// An entity by game id.
pub fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// An entity as a target; `None` for what events cannot target.
pub fn target_of(world: &World, e: Entity) -> Option<Target> {
    if world.get::<Character>(e).is_some() {
        Some(Target::Character(e))
    } else if world.get::<ItemRef>(e).is_some() {
        Some(Target::Item(e))
    } else if world.get::<HullState>(e).is_some() {
        Some(Target::Hull(e))
    } else {
        let wall = world.get::<StructureRef>(e).is_some();
        wall.then_some(Target::Structure(e))
    }
}

/// The game id of an entity.
pub fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The controlled character.
pub fn controlled(world: &World) -> Option<Entity> {
    let id = world
        .get_resource::<crate::sim::crew::CrewState>()?
        .controlled?;
    entity(world, id)
}

/// The players' characters (single player: the controlled one).
pub use crate::sim::net::players::{is_player, players};

/// A bot: an AI-controlled human that is not a player.
pub fn is_bot(world: &World, e: Entity) -> bool {
    !is_player(world, e)
        && world
            .get_resource::<crate::sim::ai::HumanAis>()
            .is_some_and(|h| h.0.contains_key(&e))
}

/// Player and bot counts (`events.md` §9.4.3).
pub fn player_and_bot_counts(world: &World) -> (usize, usize) {
    let mut p = 0;
    let mut b = 0;
    for e in characters(world) {
        if is_player(world, e) {
            p += 1;
        } else if is_bot(world, e) {
            b += 1;
        }
    }
    (p, b)
}

/// The hulls one can walk to from a hull without a door between.
pub fn linked_hulls(world: &World, hull: Entity) -> Vec<Entity> {
    let state = world.get::<HullState>(hull);
    state.map(|s| s.linked.clone()).unwrap_or_default()
}

/// Dead, unconscious or paralysed (the incapacitation rule of §9.25).
pub fn incapacitated(world: &World, e: Entity) -> bool {
    let Some(c) = world.get::<Character>(e) else {
        return true;
    };
    if !c.alive {
        return true;
    }
    let (Some(h), Some(reg)) = (
        world.get_resource::<Healths>().and_then(|h| h.0.get(&c.id)),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return c.incapacitated;
    };
    h.dead || h.incapacitated(&reg.0)
}

/// Dead.
pub fn dead(world: &World, e: Entity) -> bool {
    world.get::<Character>(e).is_none_or(|c| !c.alive)
}

/// The character's team.
pub fn team(world: &World, e: Entity) -> abyssal_content::jobs::Team {
    crate::sim::info::team_of(world, e)
}

/// World position of a target (px).
pub fn position(world: &World, t: Target) -> Option<[f32; 2]> {
    match t {
        Target::WayPoint(id) => {
            let w = world.get_resource::<EventWorld>()?;
            let wp = w.waypoints.iter().find(|p| p.id == id)?;
            let o = crate::sim::effects::target::sub_origin(world, wp.sub.unwrap_or(0));
            Some([wp.local[0] + o[0], wp.local[1] + o[1]])
        }
        Target::Submarine(s) => Some(crate::sim::effects::target::sub_origin(world, s)),
        other => crate::sim::effects::target::target_position(world, other.effect_target()?),
    }
}

/// The current hull of an item or character.
pub fn hull_of(world: &World, t: Target) -> Option<Entity> {
    match t {
        Target::Character(e) | Target::Item(e) => {
            crate::sim::effects::target::entity_hull(world, e)
        }
        Target::Hull(e) => Some(e),
        Target::WayPoint(_) => {
            position(world, t).and_then(|p| crate::sim::effects::target::hull_at(world, p))
        }
        _ => None,
    }
}

/// The submarine an entity belongs to.
pub fn submarine_of(world: &World, t: Target) -> Option<usize> {
    match t {
        Target::Submarine(s) => Some(s),
        Target::WayPoint(id) => {
            world
                .get_resource::<EventWorld>()?
                .waypoints
                .iter()
                .find(|p| p.id == id)?
                .sub
        }
        Target::Hull(e) => world.get::<HullState>(e).map(|h| h.sub),
        Target::Character(e) => {
            let hull = crate::sim::effects::target::entity_hull(world, e)?;
            world.get::<HullState>(hull).map(|h| h.sub)
        }
        Target::Item(e) | Target::Structure(e) => world.get::<SubIndex>(e).map(|s| s.0),
    }
}

/// An item's prefab identifier.
pub fn item_identifier(world: &World, e: Entity) -> Option<String> {
    crate::sim::ai::items::identifier(world, e)
}

/// An item has a tag (instance tags, else the prefab's).
pub fn item_has_tag(world: &World, e: Entity, tag: &str) -> bool {
    crate::sim::ai::items::has_tag(world, e, tag)
}

/// A structure's prefab identifier.
pub fn structure_identifier(world: &World, e: Entity) -> Option<String> {
    let prefab = world.get::<StructureRef>(e)?.prefab;
    world
        .get_resource::<EventWorld>()?
        .structure_ids
        .get(prefab)
        .cloned()
}

/// A structure's special tag. Structure instances do not keep it yet
/// (`SpecialTag` is not read by the submarine loader): never matches.
pub fn structure_special_tag(_world: &World, _e: Entity) -> Option<String> {
    None
}

/// A hull's room-name text key.
pub fn hull_room_name(world: &World, e: Entity) -> Option<String> {
    let id = game_id(world, e)?;
    world
        .get_resource::<EventWorld>()?
        .room_names
        .get(&id)
        .cloned()
}

/// Waypoints carrying a tag (lower-cased), in list order.
pub fn waypoints_with_tag(world: &World, tag: &str) -> Vec<EntityId> {
    world
        .get_resource::<EventWorld>()
        .map(|w| {
            w.waypoints
                .iter()
                .filter(|p| p.tags.iter().any(|t| t == tag))
                .map(|p| p.id)
                .collect()
        })
        .unwrap_or_default()
}

/// Outpost NPCs registered under a key.
pub fn outpost_npcs(world: &World, key: &str) -> Vec<Entity> {
    world
        .get_resource::<OutpostNpcs>()
        .and_then(|n| n.0.get(key).cloned())
        .unwrap_or_default()
}

/// Every registered outpost NPC, some more than once.
pub fn all_outpost_npcs(world: &World) -> Vec<Entity> {
    let all = world.get_resource::<OutpostNpcs>();
    all.map_or_else(Vec::new, |n| n.0.values().flatten().copied().collect())
}

/// Whether a character is a registered outpost NPC.
pub fn is_outpost_npc(world: &World, e: Entity) -> bool {
    world
        .get_resource::<OutpostNpcs>()
        .is_some_and(|n| n.0.values().any(|l| l.contains(&e)))
}

/// The shared filters of `TagAction` (§9.25).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Requirements {
    /// `IgnoreIncapacitatedCharacters`.
    pub ignore_incapacitated: bool,
    /// `Team` flags (0 = any).
    pub team: u8,
    /// `RequiredModuleTag`.
    pub module_tag: String,
    /// `SubmarineType` flags (0 = any).
    pub sub_type: u8,
    /// `AllowHiddenItems`.
    pub allow_hidden: bool,
    /// `AllowNonPlayerInteractableItems`.
    pub allow_non_interactable: bool,
    /// Only people of the player's outpost.
    pub residents: Option<abyssal_content::home_harbor::events::Residents>,
}

impl Requirements {
    /// The character filter.
    pub fn character_filter(&self, world: &World, e: Entity) -> bool {
        if self.ignore_incapacitated && incapacitated(world, e) {
            return false;
        }
        if let Some(r) = &self.residents
            && !super::residents::meant(world, e, r)
        {
            return false;
        }
        if self.team != 0 {
            use abyssal_content::jobs::Team;
            let flag = match team(world, e) {
                Team::None => 1,
                Team::Team1 => 2,
                Team::Team2 => 4,
                Team::FriendlyNpc => 8,
            };
            // An equality test: combined flags never match.
            if flag != self.team {
                return false;
            }
        }
        true
    }

    /// The module tag check: the entity's hull carries the required tag.
    pub fn module_ok(&self, world: &World, t: Target) -> bool {
        self.module_tag.is_empty()
            || hull_of(world, t)
                .is_some_and(|h| hull_in_module(world, h, &[self.module_tag.to_lowercase()]))
    }

    /// The submarine-type check.
    pub fn sub_ok(&self, world: &World, sub: Option<usize>) -> bool {
        if self.sub_type == 0 {
            return true;
        }
        let Some(sub) = sub else {
            return false;
        };
        let ty = submarine_type(world, sub)
            .unwrap_or("")
            .to_ascii_lowercase();
        let flag = match ty.as_str() {
            "player" => 1,
            "outpost" | "outpostmodule" => 2,
            "wreck" => 4,
            "beaconstation" => 8,
            "enemysubmarine" | "aicontrolled" => 16,
            "ruin" => 32,
            _ => 0,
        };
        self.sub_type & flag != 0
    }

    /// The "requirements" of general entities.
    pub fn general(&self, world: &World, t: Target) -> bool {
        if let Target::Character(e) = t
            && !self.character_filter(world, e)
        {
            return false;
        }
        if !self.module_ok(world, t) {
            return false;
        }
        if matches!(t, Target::Submarine(_)) && !self.module_tag.is_empty() {
            return false;
        }
        self.sub_ok(world, submarine_of(world, t))
    }

    /// A valid item.
    pub fn valid_item(&self, world: &World, e: Entity) -> bool {
        let Some(interact) = world.get::<crate::sim::interaction::ItemInteract>(e) else {
            return false;
        };
        if world.get::<crate::sim::components::Disabled>(e).is_some() {
            return false;
        }
        if interact.hidden && !self.allow_hidden {
            return false;
        }
        if (interact.non_interactable || interact.non_player_team_interactable)
            && !self.allow_non_interactable
        {
            return false;
        }
        if !self.module_ok(world, Target::Item(e)) {
            return false;
        }
        let sub = world.get::<SubIndex>(e).map(|s| s.0).or_else(|| {
            let hull = crate::sim::effects::target::entity_hull(world, e)?;
            world.get::<HullState>(hull).map(|h| h.sub)
        });
        self.sub_ok(world, sub)
    }
}
