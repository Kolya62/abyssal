// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creatures in the level: made with what their species carries, held back
//! until their event or wave wants them, switched off far away from the
//! crew, and the removal of corpses.
//!
//! Rules: `docs/specs/game-loop.md` §4.1 (switching off by distance),
//! `docs/specs/events.md` §10.2 ("disabled by event"), §10.8 (corpses),
//! `docs/specs/inventory.md` §6.1 (what a species carries).
//!
//! A held creature is in no list: nothing updates, targets, counts, draws
//! or saves it. Its id is taken already.

use abyssal_content::characters::inventory::InitialItem;
use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::ai::enemy::EnemyAis;
use super::ai::items::{entity_of, held, id_of, inventory_items, world_pos};
use super::characters::health::CauseOfDeathType;
use super::characters::{Character, CharacterSession, SpawnError};
use super::info::InfoLibrary;
use super::inventory::{PutOptions, create_character_inventory, with_world_inventories};
use super::weapons::spawn::{Place, create_item, spawn_item};
use super::{EntityIndex, EntityOrder, Physics, STEP, Simulation};
use crate::EntityId;

// Matches original behaviour: a creature out of range is enabled again
// within this part of its disable distance (`game-loop.md` §4.1).
const ENABLE_AGAIN: f32 = 0.9;
// The original's default settings (`events.md` §10.8).
/// Seconds until a corpse despawns.
const CORPSE_DELAY: f32 = 600.0;
/// Corpses a submarine keeps.
const CORPSES_KEPT: usize = 5;
/// A corpse far from everybody goes within this time (s).
const FAR_CORPSE: f32 = 60.0;
/// The corpses of creatures go this much faster.
const CREATURE_HASTE: f32 = 2.0;
/// Item that holds what a despawned character carried, when its species
/// names none that exists.
const FALLBACK_CONTAINER: &str = "metalcrate";
const HUMAN_CONTAINER: &str = "despawncontainer";

/// Whether a character takes part in the round.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Presence {
    /// Waits for its event or wave ("disabled by event").
    pub held: bool,
    /// Never switched off by distance.
    pub always_enabled: bool,
    /// `disabledistance` of its species.
    pub disable_distance: f32,
    /// Its corpse stays (`EnableDespawn` false).
    pub keep_corpse: bool,
    /// Identifier or tag of the item that takes over its belongings.
    container: String,
    /// Time as a corpse (s).
    corpse_timer: f32,
}

/// The seed a creature was made with: it picks among the inventories of its
/// species and is saved with it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct Seed(pub String);

/// A creature that is gone when the round ends (`save-format.md` §5.8).
#[derive(Component, Debug, Clone, Copy)]
pub struct Unsaved;

/// A character was created.
pub(crate) fn on_spawn(world: &mut World, prefab: &CharacterPrefab, e: Entity) {
    if prefab.disable_creature_saving {
        world.entity_mut(e).insert(Unsaved);
    }
    let container = if prefab.identifier.eq_ignore_ascii_case("human") {
        HUMAN_CONTAINER
    } else {
        prefab.element.attr("despawncontainer").unwrap_or("").trim()
    };
    world.entity_mut(e).insert(Presence {
        held: false,
        always_enabled: false,
        disable_distance: prefab.params.disable_distance,
        keep_corpse: false,
        container: container.to_owned(),
        corpse_timer: 0.0,
    });
}

/// Takes a character out of the round until its event wants it, or puts it
/// in (at the end of the character list, as in the original).
pub(crate) fn hold(sim: &mut Simulation, id: EntityId, on: bool) {
    let Some(e) = entity_of(sim.world(), id) else {
        return;
    };
    match sim.world_mut().get_mut::<Presence>(e) {
        Some(mut p) if p.held != on => p.held = on,
        _ => return,
    }
    if on {
        sim.set_character_enabled(id, false);
    }
    let mut order = sim.world_mut().resource_mut::<EntityOrder>();
    order.characters.retain(|&c| c != e);
    if !on {
        order.characters.push(e);
    }
    let mut held = sim
        .world_mut()
        .get_resource_or_insert_with(HeldCreatures::default);
    held.0.retain(|&c| c != e);
    if on {
        held.0.push(e);
    }
}

/// Those that wait for their event or wave: they are in no other list.
#[derive(Resource, Debug, Default)]
struct HeldCreatures(Vec<Entity>);

/// The distance of a point to the closest of some others.
fn closest(p: [f32; 2], to: &[[f32; 2]]) -> f32 {
    to.iter()
        .map(|n| (n[0] - p[0]).hypot(n[1] - p[1]))
        .fold(f32::MAX, f32::min)
}

/// What one tick decides for a character.
enum Change {
    Enable(bool),
    Remove,
    Despawn,
}

/// One tick (`game-loop.md` §4.1): everybody but the player and living
/// people is switched off beyond the disable distance; corpses go.
pub(crate) fn update(sim: &mut Simulation) {
    let world = sim.world();
    // Without a submarine there is no distance to measure.
    let Some(main) = super::events::actions::main_sub(world).and_then(|s| {
        world
            .get_resource::<Physics>()?
            .0
            .submarine_world_position(s)
    }) else {
        return;
    };
    let controlled = super::events::world::controlled(world);
    let me = controlled.and_then(|c| world_pos(world, c));
    let near: Vec<[f32; 2]> = std::iter::once(main).chain(me).collect();
    let mut changes = Vec::new();
    let mut corpses = Vec::new();
    for &e in &world.resource::<EntityOrder>().characters {
        if Some(e) == controlled {
            continue;
        }
        let (Some(c), Some(presence)) = (world.get::<Character>(e), world.get::<Presence>(e))
        else {
            continue;
        };
        if c.removed {
            continue;
        }
        let creature = world
            .get_resource::<EnemyAis>()
            .is_some_and(|a| a.0.contains_key(&e));
        let distance = world_pos(world, e).map_or(0.0, |p| closest(p, &near));
        let far = distance > presence.disable_distance;
        let person = !creature && super::npcs::has_human_ai(world, e);
        let want = if presence.always_enabled || (c.alive && person) {
            true
        } else if far {
            if !c.alive && creature {
                changes.push((c.id, Change::Remove));
                continue;
            }
            false
        } else {
            c.enabled || distance < presence.disable_distance * ENABLE_AGAIN
        };
        if want != c.enabled {
            changes.push((c.id, Change::Enable(want)));
        }
        if !c.alive && !presence.keep_corpse {
            corpses.push((e, c.id, creature, far));
        }
    }
    age_corpses(sim, &corpses, &mut changes);
    for (id, change) in changes {
        match change {
            Change::Enable(on) => {
                sim.set_character_enabled(id, on);
            }
            Change::Remove => {
                sim.remove_character(id);
            }
            Change::Despawn => despawn(sim, id),
        }
    }
}

/// The corpse timers (`events.md` §10.8).
fn age_corpses(
    sim: &mut Simulation,
    corpses: &[(Entity, EntityId, bool, bool)],
    changes: &mut Vec<(EntityId, Change)>,
) {
    if corpses.is_empty() {
        return;
    }
    let world = sim.world_mut();
    if super::pvp::bodies_vanish(world) {
        for &(e, id, ..) in corpses {
            let dragged = { world.get::<super::interaction::Interactor>(e) }
                .is_some_and(|i| i.selected_by.is_some());
            let Some(mut p) = world.get_mut::<Presence>(e) else {
                continue;
            };
            p.corpse_timer = if dragged {
                0.0
            } else {
                p.corpse_timer + STEP as f32
            };
            if p.corpse_timer >= super::pvp::CORPSE_DELAY {
                changes.push((id, Change::Despawn));
            }
        }
        return;
    }
    // Every corpse of a submarine counts, also those that stay.
    let mut per_sub = abyssal_core::collections::HashMap::<usize, usize>::default();
    for &e in &world.resource::<EntityOrder>().characters {
        if world.get::<Character>(e).is_some_and(|c| !c.alive)
            && let Some(s) = super::ai::conduct::sub_of(world, e)
        {
            *per_sub.entry(s).or_default() += 1;
        }
    }
    for &(e, id, creature, far) in corpses {
        let dragged = world
            .get::<super::interaction::Interactor>(e)
            .is_some_and(|i| i.selected_by.is_some());
        let count =
            super::ai::conduct::sub_of(world, e).map(|s| per_sub.get(&s).copied().unwrap_or(0));
        let Some(mut p) = world.get_mut::<Presence>(e) else {
            continue;
        };
        if dragged {
            p.corpse_timer = 0.0;
            continue;
        }
        let mut haste = 1.0;
        if let Some(n) = count {
            if n < CORPSES_KEPT {
                continue;
            }
            haste += (n - CORPSES_KEPT) as f32 / CORPSES_KEPT as f32;
        }
        if far {
            p.corpse_timer = p.corpse_timer.max(CORPSE_DELAY - FAR_CORPSE);
        }
        if creature {
            haste *= CREATURE_HASTE;
        }
        p.corpse_timer += STEP as f32 * haste;
        if p.corpse_timer >= CORPSE_DELAY {
            changes.push((id, Change::Despawn));
        }
    }
}

/// A corpse goes; what it carried stays in a container (§10.8).
fn despawn(sim: &mut Simulation, id: EntityId) {
    pack(sim, id);
    sim.remove_character(id);
}

/// Puts what a corpse carried into a container beside it (§10.8). Whoever has only left the server
/// finds their things again when they come back, so those disappear.
pub(crate) fn pack(sim: &mut Simulation, id: EntityId) {
    let health = sim.character_health(id);
    let cause = health.and_then(|h| h.cause_of_death.as_ref());
    let left = cause.is_some_and(|c| c.kind == CauseOfDeathType::Disconnected);
    let world = sim.world_mut();
    let Some(e) = entity_of(world, id) else {
        return;
    };
    if left {
        remove_belongings(world, e);
        return;
    }
    let wanted = world
        .get::<Presence>(e)
        .map(|p| p.container.clone())
        .unwrap_or_default();
    if wanted.is_empty() || super::pvp::bodies_vanish(world) {
        return;
    }
    let prefab = {
        let defs = &world.resource::<super::inventory::InventoryDefs>().0;
        let by_id = |id: &str| {
            defs.iter()
                .position(|d| d.identifier.eq_ignore_ascii_case(id))
        };
        by_id(&wanted)
            .or_else(|| {
                defs.iter()
                    .position(|d| d.tags.iter().any(|t| t.eq_ignore_ascii_case(&wanted)))
            })
            .or_else(|| by_id(FALLBACK_CONTAINER))
    };
    let position = world_pos(world, e).unwrap_or_default();
    let container = prefab.and_then(|p| {
        let sub = super::ai::conduct::sub_of(world, e);
        let c = spawn_item(world, p, Place::World { position, sub })?;
        id_of(world, c)
    });
    let Some(container) = container else { return };
    super::genetics::body_removed(world, e);
    for i in sim.held_and_worn_items(id) {
        if !sim.put_in_container(container, 0, i, None) {
            sim.drop_item(i, Some(id));
        }
    }
}

/// What a removed character carried goes with it, except what it had in
/// its hands (dropped); its inventory is retired, for its id can be used
/// again.
pub(crate) fn remove_belongings(world: &mut World, e: Entity) {
    let Some(id) = id_of(world, e) else {
        return;
    };
    for item in held(world, e) {
        super::ai::items::drop_item(world, e, item);
    }
    // Contents first: a removed container would drop them.
    for item in inventory_items(world, e).into_iter().rev() {
        super::weapons::spawn::remove_item(world, item);
    }
    if let Some(mut store) = world.get_resource_mut::<super::inventory::Inventories>() {
        store.retire_owned(id);
    }
}

/// What creatures of a multiplayer round are going to carry.
#[derive(Resource, Debug, Default)]
struct LateItems(Vec<LateBelongings>);

#[derive(Debug)]
struct LateBelongings {
    owner: EntityId,
    species: String,
    position: [f32; 2],
    items: Vec<InitialItem>,
}

/// Gives the creatures that have appeared since the last tick what they carry.
pub(crate) fn hand_out(world: &mut World) {
    let late = world.get_resource_mut::<LateItems>();
    for b in late
        .map(|mut l| std::mem::take(&mut l.0))
        .unwrap_or_default()
    {
        if world.resource::<EntityIndex>().get(b.owner).is_some() {
            give_belongings(world, b.owner, &b.species, b.position, b.items);
        }
    }
}

fn give_belongings(
    world: &mut World,
    id: EntityId,
    species: &str,
    position: [f32; 2],
    items: Vec<InitialItem>,
) {
    for item in items {
        let prefab = world
            .get_resource::<InfoLibrary>()
            .and_then(|l| l.find(&item.identifier));
        let Some(prefab) = prefab else {
            tracing::error!("{species} carries an unknown item \"{}\"", item.identifier);
            continue;
        };
        for _ in 0..item.amount {
            let Some(made) = create_item(world, prefab, None, position) else {
                continue;
            };
            let Some(i) = id_of(world, made) else {
                continue;
            };
            let slots = [item.slot];
            let wanted = (item.slot != slot::NONE).then_some(&slots[..]);
            let put = with_world_inventories(world, |s, f| {
                s.character_inventory(id)
                    .is_some_and(|inv| s.put_auto(f, i, inv, None, wanted, PutOptions::default()))
            });
            if put != Some(true) {
                tracing::error!("{species} cannot carry its \"{}\"", item.identifier);
                super::weapons::spawn::remove_item(world, made);
            }
        }
    }
}

/// [`Simulation::spawn_creature`] in the world.
pub(crate) fn spawn(
    world: &mut World,
    characters: &CharacterPrefabs,
    species: &str,
    position: [f32; 2],
    seed: &str,
) -> Result<EntityId, SpawnError> {
    let id = spawn_bare(world, characters, species, position, seed)?;
    super::info::crew::own_info(world, characters, id, species);
    let items = characters
        .get(species)
        .and_then(|p| p.inventory_layout(seed))
        .map(|l| l.items)
        .unwrap_or_default();
    // In a multiplayer round they come with the next tick, after everything the round is built of:
    // its ids are the same for everybody, and the server tells of these items by themselves.
    let multiplayer = { world.get_resource::<CharacterSession>() }.is_some_and(|s| s.multiplayer);
    if multiplayer {
        let mut late = world.get_resource_or_insert_with(LateItems::default);
        late.0.push(LateBelongings {
            owner: id,
            species: species.to_owned(),
            position,
            items,
        });
    } else {
        give_belongings(world, id, species, position, items);
    }
    Ok(id)
}

/// A creature with its inventory but without the items of its species.
pub(crate) fn spawn_bare(
    world: &mut World,
    characters: &CharacterPrefabs,
    species: &str,
    position: [f32; 2],
    seed: &str,
) -> Result<EntityId, SpawnError> {
    let id = super::characters::spawn(world, characters, species, position, None)?;
    if let Some(e) = entity_of(world, id) {
        world.entity_mut(e).insert(Seed(seed.to_owned()));
    }
    create_character_inventory(world, characters, id, seed);
    Ok(id)
}

impl Simulation {
    /// Creates a creature with its inventory and what its species carries
    /// (`inventory.md` §6.1); `seed` picks among the species' inventories.
    pub fn spawn_creature(
        &mut self,
        characters: &CharacterPrefabs,
        species: &str,
        position: [f32; 2],
        seed: &str,
    ) -> Result<EntityId, SpawnError> {
        spawn(self.world_mut(), characters, species, position, seed)
    }

    /// A creature without the items of its species, as a save restores it
    /// (`save-format.md` §5.8).
    pub fn restore_creature(
        &mut self,
        characters: &CharacterPrefabs,
        species: &str,
        position: [f32; 2],
        seed: &str,
    ) -> Result<EntityId, SpawnError> {
        spawn_bare(self.world_mut(), characters, species, position, seed)
    }

    /// The seed a creature was made with.
    pub fn creature_seed(&self, id: EntityId) -> Option<String> {
        let e = entity_of(self.world(), id)?;
        self.world().get::<Seed>(e).map(|s| s.0.clone())
    }

    /// The character is in a machine or at a device.
    pub fn uses_something(&self, id: EntityId) -> bool {
        entity_of(self.world(), id)
            .and_then(|e| self.world().get::<super::interaction::Interactor>(e))
            .is_some_and(|i| i.selected.is_some())
    }

    /// The campaign never saves this creature.
    pub fn never_save_creature(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            world.entity_mut(e).insert(Unsaved);
        }
    }

    /// The creatures that live in these submarines, an outpost and what
    /// belongs to it: alive, not human, not gone with the round.
    pub fn creatures_of(&self, subs: &[usize]) -> Vec<EntityId> {
        let world = self.world();
        let order = world.resource::<EntityOrder>();
        let kept = |e: Entity| {
            let c = world.get::<Character>(e)?;
            let part = super::effects::Target::Character(e);
            let unsaved = super::effects::props::read(world, part, "disablecreaturesaving");
            let unsaved = matches!(unsaved, Some(super::effects::Value::Bool(true)))
                || world.get::<Unsaved>(e).is_some();
            let sub = world.get::<super::characters::Ragdoll>(e)?.sub?;
            let here = subs.contains(&sub) && c.alive && !c.removed && !unsaved;
            (here && !c.species.eq_ignore_ascii_case("human")).then_some(c.id)
        };
        order.characters.iter().filter_map(|&e| kept(e)).collect()
    }

    /// The creatures the campaign keeps (`save-format.md` §5.8): alive, not
    /// human, in a player submarine; the pets of outpost people stay there.
    pub fn creatures_to_save(&self) -> Vec<EntityId> {
        use super::ai::enemy::SubInfo;
        let world = self.world();
        let player_sub = |s: usize| {
            world
                .get_resource::<SubInfo>()
                .and_then(|i| i.subs.get(s))
                .is_some_and(|f| f.player)
        };
        let of_an_npc = |id: EntityId| {
            self.pet_owner(id)
                .and_then(|o| entity_of(world, o))
                .is_some_and(|o| {
                    let there = world
                        .get::<Character>(o)
                        .is_some_and(|c| c.alive && !c.removed);
                    there
                        && super::info::team_of(world, o)
                            == abyssal_content::jobs::Team::FriendlyNpc
                })
        };
        world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .filter(|&&e| {
                let Some(c) = world.get::<Character>(e) else {
                    return false;
                };
                let flagged = world.get::<Unsaved>(e).is_some()
                    || matches!(
                        super::effects::props::read(
                            world,
                            super::effects::Target::Character(e),
                            "disablecreaturesaving",
                        ),
                        Some(super::effects::Value::Bool(true))
                    );
                let sub = world
                    .get::<super::characters::Ragdoll>(e)
                    .and_then(|r| r.sub);
                c.alive
                    && !c.removed
                    && !flagged
                    && !c.species.eq_ignore_ascii_case("human")
                    && sub.is_some_and(player_sub)
                    && !of_an_npc(c.id)
            })
            .filter_map(|&e| id_of(world, e))
            .collect()
    }

    /// Keeps a character out of the round until its event or wave comes, or
    /// lets it in where it stands.
    pub fn hold_character(&mut self, id: EntityId, on: bool) {
        hold(self, id, on);
        if !on {
            self.set_character_enabled(id, true);
        }
    }

    /// The character's corpse never despawns (wreck corpses).
    pub fn keep_corpse(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id)
            && let Some(mut p) = world.get_mut::<Presence>(e)
        {
            p.keep_corpse = true;
        }
    }

    /// Every character there is, also those that wait for their event or wave: the clients of a
    /// server hear of them when they are made.
    #[must_use]
    pub fn all_character_ids(&self) -> Vec<EntityId> {
        let mut ids = self.character_ids();
        if let Some(held) = self.world().get_resource::<HeldCreatures>() {
            let there = |e: &Entity| {
                self.world()
                    .get::<Character>(*e)
                    .is_some_and(|c| !c.removed)
            };
            ids.extend(
                { held.0.iter() }
                    .filter(|e| there(e))
                    .filter_map(|&e| id_of(self.world(), e)),
            );
        }
        ids
    }

    /// The character waits for its event or wave.
    pub fn is_held(&self, id: EntityId) -> bool {
        entity_of(self.world(), id)
            .and_then(|e| self.world().get::<Presence>(e))
            .is_some_and(|p| p.held)
    }
}
