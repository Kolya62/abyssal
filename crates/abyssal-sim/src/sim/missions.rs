// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What missions need from the simulation: cargo containers and mission
//! items, monsters that wait for their wave or for the crew to come near,
//! and humans from human prefabs (escortees) with their team changes. The
//! missions themselves — which of these to use and when — live in
//! `abyssal-world` (`crate` knows no campaign).
//!
//! Rules: `docs/specs/missions.md` §6.3.1, §6.9, §7.1–§7.3, §7.8;
//! `docs/specs/level-creatures.md` (enabling by distance);
//! `docs/specs/ai-objectives.md` §16 (escape handcuffs).

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::ai::AiState;
use abyssal_content::jobs::{CharacterInfo, Team};
use abyssal_content::outposts::npcs::{HumanPrefab, NpcItem};
use abyssal_content::status_effects::StatusEffectDef;
use abyssal_core::random::{random_index, range_f32};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::EntityId;
use crate::sim::ai::conduct;
use crate::sim::ai::enemy::EnemyAis;
use crate::sim::ai::items::{entity_of, id_of, world_pos};
use crate::sim::characters::{Character, SpawnError};
use crate::sim::creatures::Presence;
use crate::sim::info::{SpawnPoint, SyncedRng};
use crate::sim::inventory::{Inventories, InventoryDefs};
use crate::sim::supplies::PlacedOrigin;
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition, Simulation, SubIndex, Unsynced};

/// The team changes a character can have at the same time (§7.8, `ai-human.md`
/// "Team change"): the newest one decides; without any it has its original
/// team again.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct TeamChanges {
    /// The team before the first change.
    pub original: Team,
    /// Identifier and team, oldest first.
    pub changes: Vec<(String, Team)>,
}

/// A place for cargo (§7.3 "cargo containers").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CargoContainer {
    /// The container item.
    pub item: EntityId,
    /// Slots.
    pub capacity: usize,
    /// Empty slots.
    pub free: i32,
}

/// A place the round's missions mark on the sonar
/// (`sonar-level-content.md` §8.5).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionMarker {
    /// What it marks: the same number for the same thing every tick, so
    /// that a remembered distance stays with it.
    pub key: u64,
    /// The entrance of a cave: at the rim of the display, not inside it.
    pub cave: bool,
    /// Label (resolved text).
    pub label: String,
    /// Sonar icon identifier (may be empty).
    pub icon: String,
    /// World position.
    pub position: [f32; 2],
}

/// A target of a mission that gets an icon in the HUD
/// (`character-hud.md` §11.3).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionTarget {
    /// The mission prefab (icon, colour, distance).
    pub mission: String,
    /// World position.
    pub position: [f32; 2],
    /// The submarine it is in.
    pub sub: Option<usize>,
}

/// How far a mission is, for its bar in the HUD (`character-hud.md` §15).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionStand {
    /// Its place in the round's list.
    pub key: usize,
    /// The mission prefab (label, colour, numbers).
    pub mission: String,
    /// Its state.
    pub state: i32,
    /// It failed.
    pub failed: bool,
}

/// What the HUD shows of the missions now.
#[derive(Resource, Debug, Clone, Default)]
struct MissionHud {
    targets: Vec<MissionTarget>,
    stands: Vec<MissionStand>,
}

/// The markers now, in display order.
#[derive(Resource, Debug, Clone, Default)]
struct MissionMarkers(Vec<MissionMarker>);

/// Name colours missions gave to characters (`UniqueNameColor`).
#[derive(Resource, Debug, Clone, Default)]
struct NameColors(abyssal_core::collections::HashMap<EntityId, [u8; 4]>);

/// Items a mission waits for somebody to interact with (§7.1), and those
/// somebody did.
#[derive(Resource, Debug, Clone, Default)]
struct WatchedItems {
    wanted: Vec<EntityId>,
    touched: Vec<EntityId>,
}

/// Notes which watched items somebody interacted with in this tick.
pub(crate) fn note_interactions(world: &mut World) {
    use crate::sim::interaction::{InteractionEvent, InteractionEvents};
    let Some(watched) = world
        .get_resource::<WatchedItems>()
        .filter(|w| !w.wanted.is_empty())
    else {
        return;
    };
    let touched: Vec<EntityId> = world
        .get_resource::<InteractionEvents>()
        .map(|e| {
            e.pending
                .iter()
                .filter_map(|e| match e {
                    InteractionEvent::Interacted { item, .. } => id_of(world, *item),
                    _ => None,
                })
                .filter(|i| watched.wanted.contains(i) && !watched.touched.contains(i))
                .collect()
        })
        .unwrap_or_default();
    if let Some(mut w) = world.get_resource_mut::<WatchedItems>() {
        w.touched.extend(touched);
    }
}

/// Why a mission item could not be placed (§6.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CargoError {
    /// The submarine has no cargo waypoint.
    #[error("no waypoints marked as Cargo were found")]
    NoWaypoint,
    /// The waypoint is in no hull.
    #[error("waypoints marked as Cargo must be placed inside a room")]
    NotInHull,
    /// No free entity id or unknown prefab.
    #[error("the item cannot be created")]
    NotCreated,
}

/// How a mission item stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissionItemState {
    /// Condition.
    pub condition: f32,
    /// Its submarine, else the submarine of what holds it.
    pub sub: Option<usize>,
    /// The character that carries it (at any depth).
    pub holder: Option<EntityId>,
    /// The item it sits in directly.
    pub container: Option<EntityId>,
    /// It is in some inventory.
    pub contained: bool,
    /// World position of the outermost holder.
    pub position: [f32; 2],
}

/// How a mission's creature stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissionCreatureState {
    /// Waits for its wave.
    pub held: bool,
    /// Removed or dead.
    pub gone: bool,
    /// Removed, dead or fleeing (§7.2 "eliminated").
    pub eliminated: bool,
    /// World position.
    pub position: [f32; 2],
}

/// A human a mission creates (§6.3.1).
#[derive(Debug, Clone)]
pub struct MissionHuman {
    /// The human prefab.
    pub prefab: Arc<HumanPrefab>,
    /// Its info, made by the caller on the synced stream.
    pub info: CharacterInfo,
    /// Its team.
    pub team: Team,
    /// Where it appears and stays, with the world position.
    pub point: Option<(SpawnPoint, [f32; 2])>,
    /// The position without a spawn point.
    pub fallback: [f32; 2],
}

/// The unsynced stream.
fn unsynced(world: &mut World) -> bevy_ecs::world::Mut<'_, Unsynced> {
    world.resource_mut::<Unsynced>()
}

fn item_sub(world: &World, item: EntityId) -> Option<usize> {
    world.get::<SubIndex>(entity_of(world, item)?).map(|s| s.0)
}

/// The change that decides takes effect (the original's `UpdateTeam`).
fn apply_team(world: &mut World, e: Entity) {
    let Some(t) = world.get::<TeamChanges>(e) else {
        return;
    };
    let team = t.changes.last().map_or(t.original, |(_, t)| *t);
    if let Some(mut i) = world.get_mut::<crate::sim::info::Info>(e) {
        i.0.team = team;
    }
}

/// The character has this team change.
pub fn has_team_change(world: &World, e: Entity, identifier: &str) -> bool {
    world
        .get::<TeamChanges>(e)
        .is_some_and(|t| t.changes.iter().any(|(i, _)| i == identifier))
}

/// Adds a team change. False when it already has it.
pub fn add_team_change(world: &mut World, e: Entity, identifier: &str, team: Team) -> bool {
    if has_team_change(world, e, identifier) {
        return false;
    }
    if world.get::<TeamChanges>(e).is_none() {
        let original = crate::sim::info::team_of(world, e);
        world.entity_mut(e).insert(TeamChanges {
            original,
            changes: Vec::new(),
        });
    }
    if let Some(mut t) = world.get_mut::<TeamChanges>(e) {
        t.changes.push((identifier.to_owned(), team));
    }
    apply_team(world, e);
    true
}

/// Takes a team change back.
pub fn remove_team_change(world: &mut World, e: Entity, identifier: &str) {
    if let Some(mut t) = world.get_mut::<TeamChanges>(e) {
        t.changes.retain(|(i, _)| i != identifier);
        apply_team(world, e);
    }
}

impl Simulation {
    /// The campaign sets what the sonar marks for its missions.
    pub fn set_mission_markers(&mut self, markers: Vec<MissionMarker>) {
        self.world_mut().insert_resource(MissionMarkers(markers));
    }

    /// The campaign sets what the HUD shows of its missions.
    pub fn set_mission_hud(&mut self, targets: Vec<MissionTarget>, stands: Vec<MissionStand>) {
        self.world_mut()
            .insert_resource(MissionHud { targets, stands });
    }

    /// The targets that get an icon and the missions that can have a bar.
    pub fn mission_hud(&self) -> (&[MissionTarget], &[MissionStand]) {
        self.world()
            .get_resource::<MissionHud>()
            .map_or((&[], &[]), |h| (&h.targets, &h.stands))
    }

    /// Gives a character a name colour of its own, or takes it back.
    pub fn set_name_color(&mut self, character: EntityId, color: Option<[u8; 4]>) {
        let world = self.world_mut();
        let mut colors = world.get_resource_or_insert_with(NameColors::default);
        match color {
            Some(c) => colors.0.insert(character, c),
            None => colors.0.remove(&character),
        };
    }

    /// The name colour of its own a character has.
    pub fn name_color(&self, character: EntityId) -> Option<[u8; 4]> {
        self.world()
            .get_resource::<NameColors>()?
            .0
            .get(&character)
            .copied()
    }

    /// What the sonar marks for the missions.
    pub fn mission_markers(&self) -> &[MissionMarker] {
        self.world()
            .get_resource::<MissionMarkers>()
            .map_or(&[], |m| &m.0)
    }

    // ---- items ---------------------------------------------------------------------------

    /// The item prefab an element names (§6.9): by identifier, else a random
    /// one with the tag (unsynced).
    pub fn mission_item_prefab(&mut self, identifier: &str, tag: &str) -> Option<usize> {
        let world = self.world_mut();
        let defs = &world.get_resource::<InventoryDefs>()?.0;
        if !identifier.is_empty() {
            return defs
                .iter()
                .position(|d| d.identifier.eq_ignore_ascii_case(identifier));
        }
        let tagged: Vec<usize> = defs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
            .map(|(i, _)| i)
            .collect();
        random_index(&mut unsynced(world).0, tagged.len()).map(|i| tagged[i])
    }

    /// The item prefab an element names, without a random pick: the first
    /// one with the tag (previews).
    pub fn preview_item_prefab(&self, identifier: &str, tag: &str) -> Option<usize> {
        let defs = &self.world().get_resource::<InventoryDefs>()?.0;
        defs.iter().position(|d| {
            if identifier.is_empty() {
                d.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
            } else {
                d.identifier.eq_ignore_ascii_case(identifier)
            }
        })
    }

    /// A submarine and everything docked to it, at any depth.
    pub fn connected_submarines(&self, sub: usize) -> Vec<usize> {
        let mut out = vec![sub];
        if let Some(d) = self
            .world()
            .get_resource::<crate::sim::docking::DockedSubs>()
        {
            out.extend(d.connected(sub).into_iter().filter(|s| *s != sub));
        }
        out
    }

    /// The cargo containers of a submarine and the connected ones of the
    /// same type, in item list order (§7.3).
    pub fn cargo_containers(&self, sub: usize) -> Vec<CargoContainer> {
        use crate::sim::events::world as w;
        let world = self.world();
        let own_type = w::submarine_type(world, sub)
            .unwrap_or("")
            .to_ascii_lowercase();
        let subs: Vec<usize> = self
            .connected_submarines(sub)
            .into_iter()
            .filter(|&s| {
                w::submarine_type(world, s).is_some_and(|t| t.eq_ignore_ascii_case(&own_type))
            })
            .collect();
        let (Some(order), Some(store)) = (
            world.get_resource::<EntityOrder>(),
            world.get_resource::<Inventories>(),
        ) else {
            return Vec::new();
        };
        order
            .items
            .iter()
            .copied()
            .filter(|&e| {
                world
                    .get::<SubIndex>(e)
                    .is_some_and(|s| subs.contains(&s.0))
            })
            .filter(|&e| {
                w::item_has_tag(world, e, "cargocontainer")
                    && !w::item_has_tag(world, e, "disallowcargo")
                    && world
                        .get::<crate::sim::interaction::ItemInteract>(e)
                        .is_some_and(|i| !i.non_interactable && !i.hidden)
            })
            .filter_map(|e| {
                let item = id_of(world, e)?;
                let inv = store.get(*store.owned_by(item).first()?)?;
                Some(CargoContainer {
                    item,
                    capacity: inv.slots.len(),
                    free: inv.slots.iter().filter(|s| s.is_empty()).count() as i32,
                })
            })
            .collect()
    }

    /// The container "can probably" take an item of the prefab
    /// (`inventory.md` §3.5).
    pub fn container_takes_prefab(&self, container: EntityId, prefab: usize) -> bool {
        let world = self.world();
        let (Some(facts), Some(store), Some(defs)) = (
            crate::sim::inventory::EcsFacts::new(world),
            world.get_resource::<Inventories>(),
            world.get_resource::<InventoryDefs>(),
        ) else {
            return false;
        };
        let (Some(&inv), Some(def)) = (store.owned_by(container).first(), defs.0.get(prefab))
        else {
            return false;
        };
        store.prefab_fits(&facts, def, inv)
    }

    /// Creates a mission item in the cargo room of a submarine (§6.9
    /// "Cargo spawn position": two synced draws) and puts it into `parent`
    /// when that holds items.
    pub fn spawn_mission_cargo(
        &mut self,
        sub: usize,
        prefab: usize,
        parent: Option<EntityId>,
        tags: &[String],
    ) -> Result<EntityId, CargoError> {
        let world = self.world_mut();
        let points: Vec<[f32; 2]> = world
            .get_resource::<crate::sim::supplies::CargoPoints>()
            .map(|c| {
                c.0.iter()
                    .filter(|(s, _)| *s == sub)
                    .map(|(_, p)| *p)
                    .collect()
            })
            .unwrap_or_default();
        let picked = {
            let mut rng = world.resource_mut::<SyncedRng>();
            random_index(&mut rng.0, points.len())
        };
        let local = points[picked.ok_or(CargoError::NoWaypoint)?];
        let origin = crate::sim::weapons::sub_origin(world, sub);
        let point = [origin[0] + local[0], origin[1] + local[1]];
        let hull = crate::sim::effects::target::hull_at(world, point)
            .and_then(|h| world.get::<HullState>(h))
            .map(|h| (h.sub, h.rect.bottom() as f32))
            .ok_or(CargoError::NotInHull)?;
        let x = local[0] + range_f32(&mut world.resource_mut::<SyncedRng>().0, -20.0, 20.0);
        let height = world
            .get_resource::<crate::sim::supplies::SupplyLibrary>()
            .and_then(|l| l.prefabs.get(prefab))
            .map_or(0.0, |p| p.height);
        let origin = crate::sim::weapons::sub_origin(world, hull.0);
        let at = [origin[0] + x, origin[1] + hull.1 + height / 2.0];
        let e = crate::sim::supplies::create_synced(world, prefab, Some(hull.0), at)
            .ok_or(CargoError::NotCreated)?;
        let id = id_of(world, e).ok_or(CargoError::NotCreated)?;
        crate::sim::supplies::item_loaded(world, id);
        self.mark_mission_item(id, tags);
        let put = parent.is_some_and(|p| {
            self.world()
                .get_resource::<Inventories>()
                .is_some_and(|s| !s.owned_by(p).is_empty())
                && self.combine_items(p, id, None)
        });
        if !put {
            crate::sim::item_bodies::ensure_body(self.world_mut(), id, None, 0.0);
        }
        Ok(id)
    }

    /// A mission's item: extra tags, and taking it is stealing (§7.3).
    pub fn mark_mission_item(&mut self, item: EntityId, tags: &[String]) {
        let world = self.world_mut();
        let Some(e) = entity_of(world, item) else {
            return;
        };
        for t in tags {
            crate::sim::info::idcard::add_tag(world, e, t);
        }
        world.entity_mut(e).insert(PlacedOrigin {
            spawned_in_non_player: true,
            allow_stealing: false,
            module_index: -1,
            container_index: -1,
        });
    }

    /// How a mission item stands; `None` = removed.
    pub fn mission_item(&self, item: EntityId) -> Option<MissionItemState> {
        let world = self.world();
        let e = entity_of(world, item)?;
        let store = world.get_resource::<Inventories>();
        let root = store.and_then(|s| s.root_container(item)).unwrap_or(item);
        let holder = store
            .and_then(|s| s.get(s.owning_character_inventory(item)?))
            .and_then(crate::sim::inventory::Inventory::owner_character);
        let holder_entity = holder.and_then(|h| entity_of(world, h));
        let sub = match holder_entity {
            Some(h) => conduct::sub_of(world, h),
            None => item_sub(world, root).or_else(|| item_sub(world, item)),
        };
        let outer = holder_entity
            .or_else(|| entity_of(world, root))
            .unwrap_or(e);
        Some(MissionItemState {
            condition: world.get::<ItemCondition>(e).map_or(0.0, |c| c.value),
            sub,
            holder,
            container: store.and_then(|s| s.container_of(item)),
            contained: store.is_some_and(|s| s.parent(item).is_some()),
            position: world_pos(world, outer).unwrap_or([0.0; 2]),
        })
    }

    /// Items with a tag, in item list order.
    pub fn items_with_tag(&self, tag: &str) -> Vec<EntityId> {
        let world = self.world();
        crate::sim::events::world::items(world)
            .into_iter()
            .filter(|&e| crate::sim::events::world::item_has_tag(world, e, tag))
            .filter_map(|e| id_of(world, e))
            .collect()
    }

    /// Creates an item in the level (§7.1): in the submarine it lands in, or
    /// outside of them, where it hangs still until somebody takes it.
    pub fn spawn_level_item(&mut self, prefab: usize, position: [f32; 2]) -> Option<EntityId> {
        self.spawn_level_item_at(prefab, position, 0.0)
    }

    /// The same with the angle of its body (radians, counter-clockwise).
    pub fn spawn_level_item_at(
        &mut self,
        prefab: usize,
        position: [f32; 2],
        angle: f32,
    ) -> Option<EntityId> {
        let world = self.world_mut();
        let sub = crate::sim::effects::target::hull_at(world, position)
            .and_then(|h| world.get::<HullState>(h))
            .map(|h| h.sub);
        let e = crate::sim::supplies::create_synced(world, prefab, sub, position)?;
        let id = id_of(world, e)?;
        crate::sim::supplies::item_loaded(world, id);
        crate::sim::item_bodies::ensure_body(world, id, None, angle);
        if sub.is_none() {
            self.hang_still(id);
        }
        Some(id)
    }

    /// Lets a loose item outside of the submarines hang where it is until
    /// somebody takes it.
    pub fn hang_still(&mut self, id: EntityId) {
        let world = self.world_mut();
        let outside = entity_of(world, id).is_some_and(|e| world.get::<SubIndex>(e).is_none());
        if outside
            && let Some(mut physics) = world.get_resource_mut::<crate::sim::Physics>()
            && let Some(b) = physics.0.body(id)
            && let Err(e) = physics.0.solver_mut().set_body_type(
                b,
                abyssal_physics::BodyType::Kinematic,
                &mut abyssal_physics::NoListener,
            )
        {
            tracing::warn!("item {}: it cannot hang still: {e}", id.0);
        }
    }

    /// Adds tags to an item.
    pub fn tag_item(&mut self, item: EntityId, tags: &[&str]) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, item) {
            for t in tags {
                crate::sim::info::idcard::add_tag(world, e, t);
            }
        }
    }

    /// Hangs new resources on the level's walls (`level-resources.md` §10);
    /// the records' ids are ignored. Returns the items.
    pub fn grow_resources(
        &mut self,
        mut items: Vec<crate::sim::level_items::LevelItemRecord>,
    ) -> Vec<EntityId> {
        items.retain_mut(|i| {
            let id = self
                .world_mut()
                .resource_mut::<crate::sim::walls::Ids>()
                .0
                .take_first_free(1);
            match id {
                Ok(id) => {
                    i.id = id;
                    true
                }
                Err(e) => {
                    tracing::error!("no entity id for a mission's resource: {e}");
                    false
                }
            }
        });
        self.add_level_items(&items);
        let ids: Vec<EntityId> = items.iter().map(|i| i.id).collect();
        self.add_mineral_cluster(ids.clone());
        ids
    }

    /// The same on a client: with the ids the server gave them.
    pub fn grow_told_resources(
        &mut self,
        mut items: Vec<crate::sim::level_items::LevelItemRecord>,
    ) {
        items.retain(|i| {
            let mut ids = self.world_mut().resource_mut::<crate::sim::walls::Ids>();
            let free = ids.0.take(i.id);
            if let Err(e) = &free {
                tracing::warn!("a mission's resource: {e}");
            }
            free.is_ok()
        });
        self.add_level_items(&items);
        self.add_mineral_cluster(items.iter().map(|i| i.id).collect());
    }

    /// The items of a prefab that nobody took from the open level yet:
    /// outside of submarines and inventories, on a wall if they can hang
    /// there (§7.6).
    pub fn wild_items(&self, prefab: usize) -> Vec<EntityId> {
        use crate::sim::interaction::{ItemInteract, reach};
        let world = self.world();
        let holdable = world
            .get_resource::<InventoryDefs>()
            .and_then(|d| d.0.get(prefab))
            .is_some_and(|d| {
                d.pickables
                    .iter()
                    .any(|p| p.kind == abyssal_content::prefabs::inventory::PickableKind::Holdable)
            });
        crate::sim::events::world::items(world)
            .into_iter()
            .filter(|&e| {
                world
                    .get::<crate::sim::ItemRef>(e)
                    .is_some_and(|r| r.prefab == prefab)
                    && world.get::<SubIndex>(e).is_none()
                    && reach::parent_inventory(world, e).is_none()
                    && (!holdable || world.get::<ItemInteract>(e).is_some_and(|i| i.attached))
            })
            .filter_map(|e| id_of(world, e))
            .collect()
    }

    /// Creates a projectile at a world point of the open level and lets it
    /// fly; `angle` in radians, `impulse` added to its own.
    pub fn launch_projectile(&mut self, prefab: usize, from: [f32; 2], angle: f32, impulse: f32) {
        let world = self.world_mut();
        let Some(e) = crate::sim::weapons::spawn::create_item(world, prefab, None, from) else {
            return;
        };
        crate::sim::weapons::projectile::launch_loose(world, e, from, angle, impulse);
    }

    /// Every creature that is no pet gets this much damage on all limbs
    /// (§7.14 phase "boss killed").
    pub fn damage_all_creatures(&mut self, amount: f32) {
        let world = self.world();
        let creatures: Vec<EntityId> = world
            .get_resource::<EnemyAis>()
            .map(|ais| {
                crate::sim::events::world::characters(world)
                    .into_iter()
                    .filter(|e| ais.0.get(e).is_some_and(|a| !a.params.pet))
                    .filter_map(|e| id_of(world, e))
                    .collect()
            })
            .unwrap_or_default();
        for c in creatures
            .into_iter()
            .filter(|c| self.character_alive(*c))
            .collect::<Vec<_>>()
        {
            let limbs = self.character(c).map_or(0, |(_, rd)| rd.limbs.len());
            for l in 0..limbs {
                self.apply_affliction(c, "internaldamage", amount, Some(l), false);
            }
        }
    }

    /// Every waypoint of a submarine with its world position.
    pub fn all_waypoints(&self, sub: usize) -> Vec<(EntityId, [f32; 2])> {
        let world = self.world();
        let o = crate::sim::weapons::sub_origin(world, sub);
        world
            .get_resource::<crate::sim::events::world::EventWorld>()
            .map(|w| {
                w.waypoints
                    .iter()
                    .filter(|p| p.sub == Some(sub))
                    .map(|p| (p.id, [o[0] + p.local[0], o[1] + p.local[1]]))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The submarine a waypoint is in and its world position.
    pub fn waypoint_place(&self, id: EntityId) -> Option<(usize, [f32; 2])> {
        let world = self.world();
        let points = &world
            .get_resource::<crate::sim::events::world::EventWorld>()?
            .waypoints;
        let p = points.iter().find(|w| w.id == id)?;
        let sub = p.sub?;
        let o = crate::sim::weapons::sub_origin(world, sub);
        Some((sub, [o[0] + p.local[0], o[1] + p.local[1]]))
    }

    /// World positions of a submarine's cargo waypoints.
    pub fn cargo_points(&self, sub: usize) -> Vec<[f32; 2]> {
        let world = self.world();
        let o = crate::sim::weapons::sub_origin(world, sub);
        world
            .get_resource::<crate::sim::supplies::CargoPoints>()
            .map(|c| {
                c.0.iter()
                    .filter(|(s, _)| *s == sub)
                    .map(|(_, p)| [o[0] + p[0], o[1] + p[1]])
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The player's crew can use the item.
    pub fn can_be_used(&self, item: EntityId) -> bool {
        let world = self.world();
        entity_of(world, item)
            .and_then(|e| world.get::<crate::sim::interaction::ItemInteract>(e))
            .is_some_and(|i| !i.non_interactable && !i.hidden && !i.non_player_team_interactable)
    }

    /// The point lies inside the borders of a submarine.
    pub fn inside_a_submarine(&self, p: [f32; 2]) -> bool {
        let physics = self.physics();
        (0..physics.submarine_count()).any(|s| {
            let (Some(o), Some(b)) = (
                physics.submarine_world_position(s),
                physics.submarine_borders(s),
            ) else {
                return false;
            };
            let (x, y) = (o[0] + b.x as f32, o[1] + b.y as f32);
            p[0] >= x && p[0] <= x + b.w as f32 && p[1] <= y && p[1] >= y - b.h as f32
        })
    }

    /// Waits for somebody to interact with the item.
    pub fn watch_item(&mut self, item: EntityId) {
        let world = self.world_mut();
        let mut w = world.get_resource_or_insert_with(WatchedItems::default);
        if !w.wanted.contains(&item) {
            w.wanted.push(item);
        }
    }

    /// Somebody interacted with a watched item.
    pub fn was_touched(&self, item: EntityId) -> bool {
        self.world()
            .get_resource::<WatchedItems>()
            .is_some_and(|w| w.touched.contains(&item))
    }

    /// The middle of a random room of a submarine (unsynced).
    pub fn random_room(&mut self, sub: usize) -> Option<[f32; 2]> {
        let world = self.world_mut();
        let origin = crate::sim::weapons::sub_origin(world, sub);
        let rooms: Vec<[f32; 2]> = world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&h| world.get::<HullState>(h))
            .filter(|h| h.sub == sub)
            .map(|h| {
                let c = h.rect.center();
                [origin[0] + c[0], origin[1] + c[1]]
            })
            .collect();
        let i = random_index(&mut unsynced(world).0, rooms.len())?;
        Some(rooms[i])
    }

    /// The room at a world point: its left and right side and its floor.
    pub fn room_at(&self, point: [f32; 2]) -> Option<[f32; 3]> {
        let world = self.world();
        let h = crate::sim::effects::target::hull_at(world, point)
            .and_then(|h| world.get::<HullState>(h))?;
        let o = crate::sim::weapons::sub_origin(world, h.sub);
        Some([
            o[0] + h.rect.x as f32,
            o[0] + (h.rect.x + h.rect.w) as f32,
            o[1] + h.rect.bottom() as f32,
        ])
    }

    /// The character gets the order to fight whoever it meets, from itself
    /// and with the highest priority (§7.7).
    pub fn order_to_fight(&mut self, id: EntityId) {
        let prefabs = self.order_prefabs();
        if let Some(p) = prefabs.get("fightintruders") {
            let mut order = crate::sim::crew::Order::new(Arc::clone(p));
            order.manual_priority = 3;
            order.giver = Some(id);
            self.set_character_order(id, order, true);
        }
    }

    /// A character's team for the rest of the round, without orders or a
    /// fight (§6.3 "Load human" step 3).
    pub fn set_mission_team(&mut self, id: EntityId, team: Team) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            add_team_change(world, e, "mission", team);
        }
    }

    /// The team of a submarine.
    pub fn submarine_team(&self, sub: usize) -> Team {
        conduct::sub_team(self.world(), sub)
    }

    /// Makes a character (not one of the crew's team) hostile to a team
    /// (`ai-human.md` §6.8).
    pub fn mark_team_hostile(&mut self, id: EntityId, team: Team) -> bool {
        let world = self.world_mut();
        entity_of(world, id).is_some_and(|e| conduct::try_mark_team_hostile(world, e, team))
    }

    /// A character treats a team as hostile.
    pub fn is_team_hostile(&self, id: EntityId, team: Team) -> bool {
        let world = self.world();
        entity_of(world, id).is_some_and(|e| conduct::team_hostile(world, e, team))
    }

    /// A human stays friendly whatever its faction thinks of the crew
    /// (`missions.md` §7.9 `ignoreFactionHostility`).
    pub fn ignore_faction_hostility(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            world
                .entity_mut(e)
                .insert(crate::sim::npcs::IgnoresFactionHostility);
        }
    }

    /// Monsters leave a character alone (`missions.md` §6.3 `ignorebyai`).
    pub fn ignored_by_enemies(&mut self, id: EntityId) {
        let healths = self
            .world_mut()
            .get_resource_mut::<crate::sim::characters::health::Healths>();
        if let Some(mut healths) = healths
            && let Some(h) = healths.0.get_mut(&id)
        {
            h.flags.push("ignoredbyenemyai".to_owned());
        }
    }

    /// The living people of the outpost's side (`missions.md` §6.5).
    pub fn outpost_dwellers(&self) -> usize {
        self.character_briefs()
            .iter()
            .filter(|b| {
                b.alive
                    && !b.removed
                    && b.team == Team::FriendlyNpc
                    && b.species.eq_ignore_ascii_case("human")
            })
            .count()
    }

    /// A character says one of the game's lines, at most once in
    /// `interval` seconds.
    pub fn crew_says(&mut self, id: EntityId, line: &str, args: &[(&str, String)], interval: f32) {
        crate::sim::ai::say(self.world_mut(), id, line, args, 0.0, interval);
    }

    /// A creature with the enemies' AI.
    pub fn is_creature(&self, id: EntityId) -> bool {
        entity_of(self.world(), id).is_some_and(|e| {
            self.world()
                .get_resource::<EnemyAis>()
                .is_some_and(|a| a.0.contains_key(&e))
        })
    }

    /// The way of a submarine between two points of the open level (world
    /// px); empty when there is none.
    pub fn submarine_way(&mut self, from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
        crate::sim::machines::autopilot::way(self.world_mut(), from, to)
    }

    /// Events find the character among the outpost's people under its
    /// prefab's identifier.
    pub fn register_outpost_npc(&mut self, id: EntityId, prefab: &str) {
        let world = self.world_mut();
        let Some(e) = entity_of(world, id) else {
            return;
        };
        if let Some(mut n) = world.get_resource_mut::<crate::sim::events::world::OutpostNpcs>() {
            let list = n.0.entry(prefab.to_lowercase()).or_default();
            if !list.contains(&e) {
                list.push(e);
            }
        }
    }

    /// It never turns on the player's team by itself (§7.7 rescue).
    pub fn set_never_hostile(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            conduct::set_never_mark_player_team(world, e, true);
        }
    }

    /// Kills a character without a word (§6.3 `corpse`).
    pub fn kill_silently(&mut self, id: EntityId) {
        self.kill_without_log(id);
    }

    /// Makes a creature play dead when a roll allows it (§6.3
    /// `playdeadprobability`).
    pub fn roll_play_dead(&mut self, id: EntityId, probability: f32) {
        let world = self.world_mut();
        let roll = range_f32(&mut unsynced(world).0, 0.0, 1.0);
        let e = entity_of(world, id);
        if let Some(mut ais) = world.get_resource_mut::<EnemyAis>()
            && let Some(ai) = e.and_then(|e| ais.0.get_mut(&e))
        {
            ai.can_play_dead = roll <= probability;
        }
    }

    /// Puts an item of a mission into the first slot of a container that
    /// takes it; false when none does.
    pub fn put_into(&mut self, container: EntityId, item: EntityId) -> bool {
        self.put_in_container(container, 0, item, None)
    }

    /// The characters of a submarine in list order: id and species.
    pub fn characters_in(&self, sub: usize) -> Vec<(EntityId, String)> {
        self.character_briefs()
            .into_iter()
            .filter(|b| b.sub == Some(sub) && !b.removed)
            .map(|b| (b.id, b.species))
            .collect()
    }

    /// The items of a submarine in list order: id and prefab identifier.
    pub fn items_in(&self, sub: usize) -> Vec<(EntityId, String)> {
        let world = self.world();
        crate::sim::events::world::items(world)
            .into_iter()
            .filter(|&e| world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub))
            .filter_map(|e| {
                Some((
                    id_of(world, e)?,
                    crate::sim::events::world::item_identifier(world, e)?,
                ))
            })
            .collect()
    }

    /// Nothing can damage these items any more (§7.4 step 1).
    pub fn make_invulnerable(&mut self, items: &[EntityId]) {
        let world = self.world_mut();
        for &i in items {
            if let Some(e) = entity_of(world, i)
                && let Some(mut d) = world.get_mut::<crate::sim::repair::Durability>(e)
            {
                d.invulnerable = true;
            }
        }
    }

    /// The devices of a submarine that keep its power and sonar going:
    /// reactors, power transfer, batteries, sonars.
    pub fn vital_devices(&self, sub: usize) -> Vec<EntityId> {
        let world = self.world();
        let net = world.resource::<crate::sim::power::PowerNet>();
        crate::sim::events::world::items(world)
            .into_iter()
            .filter(|&e| world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub))
            .filter(|&e| {
                world.get::<crate::sim::machines::ReactorState>(e).is_some()
                    || world
                        .get::<crate::sim::machines::sonar::SonarState>(e)
                        .is_some()
                    || id_of(world, e).is_some_and(|i| {
                        use crate::sim::power::{ConsumerKind, PoweredKind};
                        net.item_index(i).is_some_and(|k| {
                            net.items()[k].devices.iter().any(|&d| {
                                net.devices().get(d).is_some_and(|d| match d.role.kind() {
                                    PoweredKind::Consumer(c) => c == ConsumerKind::Sonar,
                                    _ => true,
                                })
                            })
                        })
                    })
            })
            .filter_map(|e| id_of(world, e))
            .collect()
    }

    /// Puts an item into a random container with a tag that takes it
    /// (unsynced). False when there is none.
    pub fn put_in_tagged_container(&mut self, item: EntityId, tag: &str) -> bool {
        let candidates: Vec<EntityId> = self
            .items_with_tag(tag)
            .into_iter()
            .filter(|&c| c != item && self.container_can_take(c, item))
            .collect();
        let picked = random_index(&mut unsynced(self.world_mut()).0, candidates.len());
        picked.is_some_and(|i| self.combine_items(candidates[i], item, None))
    }

    /// Removes a mission's item from the game.
    pub fn remove_mission_item(&mut self, item: EntityId) {
        if let Some(e) = entity_of(self.world(), item) {
            crate::sim::weapons::spawn::remove_item(self.world_mut(), e);
        }
    }

    // ---- creatures -----------------------------------------------------------------------

    /// Prepares the creatures a monster mission spawned (§7.2
    /// "initialise all monsters"): aggressive when their species wants it,
    /// one swarm, disabled until the crew is near — or, with `held`, until
    /// their wave comes.
    pub fn init_mission_creatures(&mut self, ids: &[EntityId], outpost_level: bool, held: bool) {
        for &id in ids {
            self.set_character_enabled(id, false);
            self.never_save_creature(id);
            let world = self.world_mut();
            let Some(e) = entity_of(world, id) else {
                continue;
            };
            if let Some(mut p) = world.get_mut::<Presence>(e) {
                p.always_enabled = outpost_level;
            }
            if let Some(mut ais) = world.get_resource_mut::<EnemyAis>()
                && let Some(ai) = ais.0.get_mut(&e)
                && ai.params.enforce_aggressive_behavior_for_missions
            {
                ai.params.flee_health_threshold = 0.0;
                let en = &mut *ai;
                for t in en.params.targets.iter_mut().chain(&mut en.original) {
                    if !t.tag.eq_ignore_ascii_case("engine")
                        && matches!(
                            t.state,
                            AiState::Avoid
                                | AiState::Escape
                                | AiState::Flee
                                | AiState::PassiveAggressive
                        )
                    {
                        t.state = AiState::Attack;
                    }
                }
            }
        }
        if !ids.is_empty() && self.world().contains_resource::<EnemyAis>() {
            self.set_swarm(ids);
        }
        if held {
            for &id in ids {
                self.hold_character(id, true);
            }
        }
    }

    /// A held creature's wave has come.
    pub fn release_mission_creature(&mut self, id: EntityId) {
        self.hold_character(id, false);
    }

    /// How a mission's creature stands (a removed one counts as gone).
    pub fn mission_creature(&self, id: EntityId) -> MissionCreatureState {
        let world = self.world();
        let e = entity_of(world, id);
        let gone = e
            .and_then(|e| world.get::<Character>(e))
            .is_none_or(|c| c.removed || !c.alive);
        let fleeing = e.is_some_and(|e| {
            world
                .get_resource::<EnemyAis>()
                .and_then(|a| a.0.get(&e))
                .is_some_and(|a| a.state == AiState::Flee)
        });
        MissionCreatureState {
            held: self.is_held(id),
            gone,
            eliminated: gone || fleeing,
            position: e.and_then(|e| world_pos(world, e)).unwrap_or([0.0; 2]),
        }
    }

    // ---- humans --------------------------------------------------------------------------

    /// Creates a mission's human (§6.3.1) with the items of its prefab
    /// (synced stream).
    pub fn spawn_mission_human(
        &mut self,
        characters: &CharacterPrefabs,
        human: MissionHuman,
    ) -> Result<EntityId, SpawnError> {
        let MissionHuman {
            prefab,
            mut info,
            team,
            point,
            fallback,
        } = human;
        info.team = team;
        info.start_items_given = true;
        let at = point.as_ref().map_or(fallback, |(_, p)| *p);
        let id = self.spawn_with_info(characters, info, at)?;
        self.init_prefab_human(id, &prefab, point.as_ref());
        self.give_prefab_items(id, &prefab, point.as_ref().map(|(p, _)| p), false);
        Ok(id)
    }

    /// Marks an escorted character (§7.8 step 6): the crew arrests it
    /// instead of killing it, and it never turns on the player's team by
    /// itself.
    pub fn set_escorted(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            conduct::set_escorted(world, e);
            world.entity_mut(e).insert(super::ai::mind::Mind::default());
            conduct::set_never_mark_player_team(world, e, true);
        }
    }

    /// Marks a hostile escortee (§7.8 step 5).
    pub fn set_hostile_escortee(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            conduct::set_hostile_escortee(world, e);
        }
    }

    /// The character has a team change with this identifier.
    pub fn has_team_change(&self, id: EntityId, identifier: &str) -> bool {
        entity_of(self.world(), id).is_some_and(|e| has_team_change(self.world(), e, identifier))
    }

    /// Turns a character to another team; an aggressive change makes it
    /// fight whoever is on board (`ai-human.md` "Team change").
    pub fn change_team(
        &mut self,
        id: EntityId,
        identifier: &str,
        team: Team,
        aggressive: bool,
    ) -> bool {
        let world = self.world_mut();
        let Some(e) = entity_of(world, id) else {
            return false;
        };
        if !add_team_change(world, e, identifier, team) {
            return false;
        }
        let prefabs = self.order_prefabs();
        let wanted = [
            prefabs.dismissal(),
            aggressive.then(|| prefabs.get("fightintruders")).flatten(),
        ];
        for p in wanted.into_iter().flatten() {
            let mut order = crate::sim::crew::Order::new(Arc::clone(p));
            order.manual_priority = 3;
            order.giver = Some(id);
            self.set_character_order(id, order, true);
        }
        true
    }

    /// The character starts to work on its handcuffs at once
    /// (`ai-objectives.md` §16).
    pub fn start_escaping(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            crate::sim::ai::controller::add_escape(world, e, false, true);
        }
    }

    /// Gives a character one item of an item list (human prefab item rules).
    pub fn give_npc_item(&mut self, id: EntityId, item: &NpcItem) {
        self.create_npc_item(id, item, None, None, false);
    }

    /// Every item a character carries, contents included.
    pub fn carried_items(&self, id: EntityId) -> Vec<EntityId> {
        let Some(store) = self.world().get_resource::<Inventories>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut stack: Vec<_> = store.character_inventory(id).into_iter().collect();
        while let Some(inv) = stack.pop() {
            let Some(i) = store.get(inv) else { continue };
            for item in i.all_items() {
                if !out.contains(&item) {
                    out.push(item);
                    stack.extend(store.owned_by(item));
                }
            }
        }
        out
    }

    /// The items directly in a character's inventory.
    pub fn held_and_worn_items(&self, id: EntityId) -> Vec<EntityId> {
        self.world()
            .get_resource::<Inventories>()
            .and_then(|s| s.get(s.character_inventory(id)?))
            .map(crate::sim::inventory::Inventory::all_items)
            .unwrap_or_default()
    }

    /// The character's hands are locked.
    pub fn hands_locked(&self, id: EntityId) -> bool {
        entity_of(self.world(), id)
            .and_then(|e| self.world().get::<crate::sim::characters::Ragdoll>(e))
            .is_some_and(crate::sim::characters::Ragdoll::hands_locked)
    }

    /// Applies a status effect of a mission element to a character or an
    /// item (its own effect type, one second).
    pub fn apply_mission_effect(&mut self, id: EntityId, effect: &Arc<StatusEffectDef>, key: u64) {
        use crate::sim::effects::{EffectRef, StateKey, Target};
        let world = self.world_mut();
        let Some(e) = entity_of(world, id) else {
            return;
        };
        let r = EffectRef {
            def: Arc::clone(effect),
            key: StateKey::External((0xE5C0 << 48) | (key & 0xFFFF_FFFF_FFFF)),
        };
        let at = world_pos(world, e);
        if world.get::<Character>(e).is_some() {
            crate::sim::effects::apply_effect_single(
                world,
                &r,
                effect.action,
                1.0,
                Some(e),
                Target::Character(e),
                at,
            );
        } else {
            let mut objects = Vec::new();
            crate::sim::effects::target::property_objects(world, e, &mut objects);
            crate::sim::effects::apply_effect_list(
                world,
                &r,
                effect.action,
                1.0,
                Some(e),
                objects,
                at,
            );
        }
    }

    /// Gives a character experience (`character-info.md` §14).
    pub fn give_experience(&mut self, id: EntityId, amount: i32) {
        if let Some(e) = entity_of(self.world(), id) {
            crate::sim::info::give_experience(self.world_mut(), e, amount);
        }
    }

    /// Enables (un-hides) every map entity whose prefab has one of the
    /// sub-categories (§6.2 step 2). Returns how many items there are.
    pub fn unhide_items(&mut self, prefabs: &[usize]) -> usize {
        let world = self.world_mut();
        let items = world
            .get_resource::<EntityOrder>()
            .map(|o| o.items.clone())
            .unwrap_or_default();
        let mut n = 0;
        for e in items {
            if world
                .get::<crate::sim::ItemRef>(e)
                .is_some_and(|r| prefabs.contains(&r.prefab))
            {
                if let Some(mut i) = world.get_mut::<crate::sim::interaction::ItemInteract>(e) {
                    i.hidden = false;
                }
                world
                    .entity_mut(e)
                    .remove::<crate::sim::components::Disabled>();
                n += 1;
            }
        }
        n
    }
}
