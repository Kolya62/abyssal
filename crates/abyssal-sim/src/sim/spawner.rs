// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Characters that come and go in the middle of a tick: the queue that
//! status effects (`<SpawnCharacter>`, `<RemoveCharacter>`) and husk
//! infections fill, and the team of characters without an info.
//!
//! Rules: `docs/specs/status-effects.md` §10.2, §11.4,
//! `docs/specs/afflictions.md` §7.2 (on death), `docs/specs/game-loop.md`
//! §3.7 (the queue runs after the items).
//!
//! The queue is worked off in order in [`super::TickSet::SpawnQueue`],
//! after the queued items; what it queues itself runs in the same tick.

use std::collections::VecDeque;
use std::sync::Arc;

use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_content::jobs::Team;
use abyssal_content::status_effects::{SpawnCharacter, StatusEffectDef};
use abyssal_core::random::{range_i32, vector};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::ai::items::{entity_of, id_of, inventory_items, item_tags, world_pos};
use super::characters::health::{AttackAffliction, with_healths};
use super::characters::{Character, Ragdoll};
use super::effects::{EffectHook, Target};
use super::info::{info_of, team_of};
use super::inventory::{
    Inventories, InventoryDefs, Placements, PutOptions, with_world_inventories,
};
use super::misc_items::nest::FromNest;
use super::weapons::spawn::{Place, spawn_item};
use super::{EntityOrder, Simulation, SubIndex, Unsynced};
use crate::EntityId;

/// Letters and digits of a random seed.
const SEED_CHARS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
/// Length of the seed of a character that effects create.
const SEED_LENGTH: usize = 8;
/// Vitality at which afflictions are applied unscaled.
const PLAIN_VITALITY: f32 = 100.0;

/// The character prefabs, for characters that appear during a round.
#[derive(Resource, Clone)]
pub struct CharacterContent(pub Arc<CharacterPrefabs>);

/// The team of a character without an info (monsters, pets, robots).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatureTeam(pub Team);

/// The species group a character is a friend of whatever its own is
/// (`forcefriendlywithgroup`).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct FriendOfGroup(pub String);

/// The characters one `<SpawnCharacter>` entry creates.
#[derive(Debug, Clone)]
struct Batch {
    effect: Arc<StatusEffectDef>,
    entry: usize,
    /// Where each of them appears.
    positions: Vec<[f32; 2]>,
    /// The team they join.
    team: Option<Team>,
    /// The character that had the spawning item before: a pet's owner.
    owner: Option<Entity>,
    /// The entity that spawns them.
    source: Option<Entity>,
    /// The effect's character targets.
    targets: Vec<Entity>,
}

#[derive(Debug, Clone)]
enum Request {
    Spawn(Box<Batch>),
    Remove(Entity),
    /// A creature of a species, by an item (`misc-item-components.md` §13).
    Creature(String, [f32; 2]),
    /// Vermin from the nest of an item (`home-harbor/08-devices.md` §7).
    Vermin(String, [f32; 2], Entity),
    /// A dead character with a husk affliction rises.
    Rise(Entity, String),
}

/// What waits for its turn.
#[derive(Resource, Debug, Default)]
pub(crate) struct CharacterQueue(VecDeque<Request>);

/// Changes of the controlled character the client has to follow: from, to.
#[derive(Resource, Debug, Default)]
pub struct ControlTransfers(pub Vec<(EntityId, EntityId)>);

/// Inserts the resources.
pub(crate) fn build(world: &mut World) {
    world.insert_resource(CharacterQueue::default());
    world.insert_resource(ControlTransfers::default());
}

/// The character prefabs of the round.
pub(crate) fn content(world: &World) -> Option<Arc<CharacterPrefabs>> {
    world
        .get_resource::<CharacterContent>()
        .map(|c| c.0.clone())
}

/// A random seed of eight characters: eight draws of the unsynced stream.
pub(crate) fn random_seed(world: &mut World) -> String {
    let mut rng = world.resource_mut::<Unsynced>();
    (0..SEED_LENGTH)
        .map(|_| {
            let i = range_i32(&mut rng.0, 0, SEED_CHARS.len() as i32);
            char::from(SEED_CHARS[i.clamp(0, SEED_CHARS.len() as i32 - 1) as usize])
        })
        .collect()
}

/// Queues the removal of a character.
pub(crate) fn queue_removal(world: &mut World, e: Entity) {
    if is_leaving(world, e) {
        return;
    }
    if let Some(mut q) = world.get_resource_mut::<CharacterQueue>() {
        q.0.push_back(Request::Remove(e));
    }
}

/// A character waits for its removal.
pub(crate) fn is_leaving(world: &World, e: Entity) -> bool {
    world.get_resource::<CharacterQueue>().is_some_and(|q| {
        q.0.iter()
            .any(|r| matches!(r, Request::Remove(x) if *x == e))
    })
}

/// The controlled character passes to another body.
pub(crate) fn transfer_control(world: &mut World, from: Entity, to: Entity) {
    let (Some(f), Some(t)) = (id_of(world, from), id_of(world, to)) else {
        return;
    };
    let controlled = world
        .get_resource::<super::crew::CrewState>()
        .and_then(|c| c.controlled);
    if controlled == Some(f)
        && let Some(mut c) = world.get_resource_mut::<ControlTransfers>()
    {
        c.0.push((f, t));
    }
}

/// Gives a character a team for good.
pub(crate) fn set_team(world: &mut World, e: Entity, team: Team) {
    if let Some(mut info) = world.get_mut::<super::info::Info>(e) {
        info.0.team = team;
    } else {
        world.entity_mut(e).insert(CreatureTeam(team));
    }
}

/// The character that had an item last.
fn last_holder(world: &World, item: Entity) -> Option<Entity> {
    let store = world.get_resource::<Inventories>()?;
    let inv = store.link(id_of(world, item)?).previous_parent?;
    entity_of(world, store.get(inv)?.owner_character()?)
}

/// The team a spawned character inherits (§10.2).
fn inherited_team(world: &World, source: Entity) -> Team {
    let of_sub = |sub: Option<usize>| {
        let sub = sub?;
        let team = super::ai::conduct::sub_team(world, sub);
        let outpost = world
            .get_resource::<super::info::SubAccess>()
            .and_then(|a| a.0.get(sub))
            .is_some_and(|s| s.outpost);
        // Bought in an outpost it still belongs to the crew.
        Some(if outpost && team == Team::FriendlyNpc {
            Team::Team1
        } else {
            team
        })
    };
    if world.get::<Character>(source).is_some() {
        return team_of(world, source);
    }
    let root = super::ai::items::root_of(world, source);
    let holder = world
        .get::<Character>(root)
        .map(|_| root)
        .or_else(|| last_holder(world, source));
    holder
        .map(|h| team_of(world, h))
        .or_else(|| of_sub(world.get::<SubIndex>(root).map(|s| s.0)))
        .unwrap_or(Team::Team1)
}

/// Queues a `<SpawnCharacter>` entry of an effect (§10.2).
pub(crate) fn queue_spawn(world: &mut World, hook: &EffectHook, entry: usize, targets: &[Target]) {
    let Some(def) = hook.effect.spawn_characters.get(entry).cloned() else {
        return;
    };
    let Some(source) = hook.entity else {
        return;
    };
    let team = def.inherit_team.then(|| inherited_team(world, source));
    let positions = (0..def.count.max(0))
        .map(|_| {
            let mut rng = world.resource_mut::<Unsynced>();
            let d = vector(&mut rng.0, def.spread);
            [
                hook.position[0] + d[0] + def.offset[0],
                hook.position[1] + d[1] + def.offset[1],
            ]
        })
        .collect();
    let batch = Batch {
        effect: Arc::clone(&hook.effect),
        entry,
        positions,
        team,
        owner: last_holder(world, source),
        source: Some(source),
        targets: targets
            .iter()
            .filter_map(|t| match t {
                Target::Character(e) => Some(*e),
                _ => None,
            })
            .collect(),
    };
    if let Some(mut q) = world.get_resource_mut::<CharacterQueue>() {
        q.0.push_back(Request::Spawn(Box::new(batch)));
    }
}

/// `<RemoveCharacter>` (§11.4): what the character carries can go into a
/// container that takes its place.
pub(crate) fn remove_by_effect(world: &mut World, e: Entity, container: &str) {
    if is_leaving(world, e) {
        return;
    }
    if !container.trim().is_empty() {
        move_belongings(world, e, container.trim());
    }
    queue_removal(world, e);
}

/// Puts what a character carries into a new container item.
fn move_belongings(world: &mut World, e: Entity, container: &str) {
    let prefab = {
        let defs = &world.resource::<InventoryDefs>().0;
        defs.iter()
            .position(|d| d.tags.iter().any(|t| t.eq_ignore_ascii_case(container)))
            .or_else(|| {
                defs.iter()
                    .position(|d| d.identifier.eq_ignore_ascii_case(container))
            })
    };
    let Some(prefab) = prefab else {
        super::effects::report(
            world,
            format!("remove character: no item prefab or tag \"{container}\" for the belongings"),
        );
        return;
    };
    let position = world_pos(world, e).unwrap_or_default();
    let sub = super::ai::conduct::sub_of(world, e);
    let Some(made) = spawn_item(world, prefab, Place::World { position, sub }) else {
        return;
    };
    let Some(made_id) = id_of(world, made) else {
        return;
    };
    let mut marks = Vec::new();
    if let Some(info) = info_of(world, e) {
        marks.push(format!("name:{}", info.name));
        if let Some(job) = &info.job {
            let key = format!("jobname.{}", job.identifier());
            let name = super::events::text(world, &key);
            marks.push(format!(
                "job:{}",
                name.unwrap_or_else(|| job.identifier().to_owned())
            ));
        }
    }
    if !marks.is_empty() {
        let mut tags = item_tags(world, made);
        tags.extend(marks);
        if let Some(p) = world.resource_mut::<Placements>().0.get_mut(&made_id) {
            p.tags = tags;
        }
    }
    for item in inventory_items(world, e) {
        let Some(id) = id_of(world, item) else {
            continue;
        };
        let put = with_world_inventories(world, |s, f| {
            let inv = s.owned_by(made_id).first().copied();
            inv.is_some_and(|inv| s.put_auto(f, id, inv, None, None, PutOptions::default()))
        });
        if put != Some(true) {
            super::ai::items::drop_item(world, e, item);
        }
    }
}

/// Works the queue off.
pub(crate) fn process(world: &mut World) {
    while let Some(request) = world
        .get_resource_mut::<CharacterQueue>()
        .and_then(|mut q| q.0.pop_front())
    {
        match request {
            Request::Remove(e) => super::characters::remove_entity(world, e),
            Request::Spawn(batch) => spawn_batch(world, &batch),
            Request::Creature(species, position) => {
                spawn_creature(world, &species, position);
            }
            Request::Vermin(species, position, nest) => {
                let made = spawn_creature(world, &species, position);
                if let Some(e) = made.and_then(|id| entity_of(world, id)) {
                    // There would be more of them after every round.
                    let marks = (super::creatures::Unsaved, FromNest(nest));
                    world.entity_mut(e).insert(marks);
                }
            }
            Request::Rise(e, affliction) => super::husks::transform(world, e, &affliction),
        }
    }
    super::husks::update(world);
}

/// Queues the transformation of a dead character into a husk. It waits for
/// the queue because the blow that killed it may still sever limbs.
pub(crate) fn queue_husk(world: &mut World, e: Entity, affliction: String) {
    if let Some(mut q) = world.get_resource_mut::<CharacterQueue>() {
        q.0.push_back(Request::Rise(e, affliction));
    }
}

/// Queues a creature that appears by itself.
pub(crate) fn queue_creature(world: &mut World, species: &str, position: [f32; 2]) {
    if let Some(mut q) = world.get_resource_mut::<CharacterQueue>() {
        q.0.push_back(Request::Creature(species.to_owned(), position));
    }
}

/// Queues a creature that comes out of a nest.
pub(crate) fn queue_vermin(world: &mut World, species: &str, at: [f32; 2], nest: Entity) {
    if let Some(mut q) = world.get_resource_mut::<CharacterQueue>() {
        q.0.push_back(Request::Vermin(species.to_owned(), at, nest));
    }
}

/// The species whose `Tags` contain `tag`.
pub(crate) fn species_tagged(world: &World, tag: &str) -> Vec<String> {
    let Some(prefabs) = content(world) else {
        return Vec::new();
    };
    let tagged = |p: &&CharacterPrefab| {
        let tags = p.element.attr("tags").unwrap_or_default();
        { tags.split(',') }.any(|t| t.trim().eq_ignore_ascii_case(tag))
    };
    let all = prefabs.species.iter().filter(tagged);
    all.map(|p| p.identifier.clone()).collect()
}

fn spawn_creature(world: &mut World, species: &str, position: [f32; 2]) -> Option<EntityId> {
    let seed = random_seed(world);
    let made = match content(world) {
        Some(prefabs) => super::creatures::spawn(world, &prefabs, species, position, &seed)
            .map_err(|e| e.to_string()),
        None => Err("no character prefabs".to_owned()),
    };
    match made {
        Ok(id) => Some(id),
        Err(e) => {
            super::effects::report(world, format!("creature spawner \"{species}\": {e}"));
            None
        }
    }
}

fn spawn_batch(world: &mut World, batch: &Batch) {
    let Some(def) = batch.effect.spawn_characters.get(batch.entry).cloned() else {
        return;
    };
    let Some(prefabs) = content(world) else {
        super::effects::report(
            world,
            format!("spawn character \"{}\": no character prefabs", def.species),
        );
        return;
    };
    let count = batch.positions.len();
    let mut made: Vec<Entity> = Vec::new();
    for &position in &batch.positions {
        let seed = random_seed(world);
        let id = match super::creatures::spawn(world, &prefabs, &def.species, position, &seed) {
            Ok(id) => id,
            Err(e) => {
                super::effects::report(world, format!("spawn character \"{}\": {e}", def.species));
                continue;
            }
        };
        if let Some(e) = entity_of(world, id) {
            arrive(world, batch, &def, e, &mut made, count);
        }
    }
}

/// What happens to a character an effect has created (§10.2).
fn arrive(
    world: &mut World,
    batch: &Batch,
    def: &SpawnCharacter,
    e: Entity,
    made: &mut Vec<Entity>,
    count: usize,
) {
    if !def.force_friendly_with_group.trim().is_empty() {
        world.entity_mut(e).insert(FriendOfGroup(
            def.force_friendly_with_group.trim().to_owned(),
        ));
    }
    if let Some(team) = batch.team {
        set_team(world, e, team);
    }
    if def.total_max_count > 0 && alike(world, e) > def.total_max_count as usize {
        queue_removal(world, e);
        return;
    }
    if let Some(owner) = batch.owner {
        super::pets::set_owner(world, e, Some(owner));
    }
    made.push(e);
    if made.len() == count {
        super::ai::enemy::form_swarm(world, made);
    }
    if !def.affliction_on_spawn.trim().is_empty() {
        let known = afflict(
            world,
            e,
            def.affliction_on_spawn.trim(),
            def.affliction_strength as f32,
        );
        if !known {
            super::effects::report(
                world,
                format!(
                    "spawn character \"{}\": no affliction \"{}\"",
                    def.species, def.affliction_on_spawn
                ),
            );
            return;
        }
    }
    if def.stun > 0 {
        stun(world, e, def.stun as f32);
    }
    for &old in &batch.targets {
        if world.get::<Character>(old).is_none() {
            continue;
        }
        if def.transfer_inventory {
            hand_over(world, old, e);
        }
        if def.transfer_buffs || def.transfer_afflictions {
            pass_afflictions(world, old, e, def.transfer_buffs, def.transfer_afflictions);
        }
        if def.transfer_control {
            transfer_control(world, old, e);
        }
        if def.remove_previous_character {
            queue_removal(world, old);
        }
    }
    if def.inherit_event_tags
        && let Some(source) = batch.source
    {
        super::events::effect_events::inherit_tags(world, source, e);
    }
}

/// Characters of the same species and team, itself included.
fn alike(world: &World, e: Entity) -> usize {
    let Some(species) = world.get::<Character>(e).map(|c| c.species.clone()) else {
        return 0;
    };
    let team = team_of(world, e);
    world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .filter(|&&c| {
            world
                .get::<Character>(c)
                .is_some_and(|x| x.species.eq_ignore_ascii_case(&species))
                && team_of(world, c) == team
        })
        .count()
}

fn main_limb(world: &World, e: Entity) -> Option<usize> {
    world.get::<Ragdoll>(e).and_then(Ragdoll::main_limb)
}

/// Applies an affliction to the main limb; false when it does not exist.
pub(crate) fn afflict(world: &mut World, e: Entity, identifier: &str, strength: f32) -> bool {
    let limb = main_limb(world, e);
    let mut known = true;
    with_healths(world, &[e], |hc, _, _, _, _| {
        let Some(prefab) = hc.reg.index(identifier) else {
            known = false;
            return;
        };
        let t = AttackAffliction::new(prefab, strength);
        hc.health
            .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, limb, &t, true);
    });
    known
}

/// Stuns a character unless it is stunned for longer.
pub(crate) fn stun(world: &mut World, e: Entity, seconds: f32) {
    with_healths(world, &[e], |hc, _, _, _, _| {
        hc.health.set_stun(hc.reg, seconds, false, hc.body, hc.out);
    });
}

/// Moves the inventory of one character to another slot by slot, when both
/// have as many slots.
fn hand_over(world: &mut World, from: Entity, to: Entity) {
    let (Some(a), Some(b)) = (id_of(world, from), id_of(world, to)) else {
        return;
    };
    let slots = |world: &World, id: EntityId| {
        let store = world.get_resource::<Inventories>()?;
        Some(store.get(store.character_inventory(id)?)?.slots.len())
    };
    let (Some(x), Some(y)) = (slots(world, a), slots(world, b)) else {
        return;
    };
    if x != y {
        tracing::warn!("spawn character: inventories of {x} and {y} slots, nothing is handed over");
        return;
    }
    move_slots(world, a, b, false);
}

/// Moves items slot by slot as far as both inventories go.
pub(crate) fn move_slots(world: &mut World, from: EntityId, to: EntityId, replace_limbs: bool) {
    with_world_inventories(world, |s, f| {
        let (Some(a), Some(b)) = (s.character_inventory(from), s.character_inventory(to)) else {
            return;
        };
        let count = s.get(b).map_or(0, |i| i.slots.len());
        let stacks: Vec<Vec<EntityId>> = s
            .get(a)
            .map(|i| i.slots.iter().take(count).map(|x| x.to_vec()).collect())
            .unwrap_or_default();
        let options = PutOptions {
            allow_combine: false,
            allow_replace_limb: replace_limbs,
            ..PutOptions::default()
        };
        for (slot, stack) in stacks.into_iter().enumerate() {
            for item in stack {
                // Something in two slots moves with the first of them.
                if s.parent(item) == Some(a) {
                    s.put_at(f, item, b, slot, options);
                }
            }
        }
    });
}

/// Copies afflictions to the matching limbs of another character, at their
/// strength whatever its vitality.
fn pass_afflictions(world: &mut World, from: Entity, to: Entity, buffs: bool, others: bool) {
    let max = world
        .get::<Character>(to)
        .map_or(PLAIN_VITALITY, |c| c.max_vitality);
    let list = afflictions(world, from);
    apply_all(
        world,
        to,
        list.into_iter()
            .filter(|a| if a.buff { buffs } else { others }),
        max / PLAIN_VITALITY,
    );
}

/// An affliction of a character to be copied.
pub(crate) struct Copied {
    prefab: usize,
    strength: f32,
    /// It is a buff.
    pub(crate) buff: bool,
    limb: Option<abyssal_content::characters::LimbType>,
}

/// Every affliction of a character with the kind of limb it is on.
pub(crate) fn afflictions(world: &World, e: Entity) -> Vec<Copied> {
    use super::characters::health::{AfflictionRegistry, Healths};
    let (Some(c), Some(rd)) = (world.get::<Character>(e), world.get::<Ragdoll>(e)) else {
        return Vec::new();
    };
    let (Some(healths), Some(reg)) = (
        world.get_resource::<Healths>(),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return Vec::new();
    };
    let Some(h) = healths.0.get(&c.id) else {
        return Vec::new();
    };
    let limb_of = |place: Option<usize>| {
        let i = match place {
            Some(p) => rd
                .params
                .limbs
                .iter()
                .position(|l| l.health_index == p as i32),
            None => rd.main_limb(),
        }?;
        rd.limbs.get(i).map(|l| l.limb_type)
    };
    h.afflictions()
        .filter(|(a, _)| a.strength > 0.0)
        .map(|(a, place)| Copied {
            prefab: a.prefab,
            strength: a.strength,
            buff: reg.0.prefabs[a.prefab].is_buff,
            limb: limb_of(place),
        })
        .collect()
}

/// Applies copied afflictions, their strength times `scale`.
pub(crate) fn apply_all(
    world: &mut World,
    e: Entity,
    list: impl Iterator<Item = Copied>,
    scale: f32,
) {
    let list: Vec<Copied> = list.collect();
    with_healths(world, &[e], |hc, _, rd, _, _| {
        for a in &list {
            let limb = a
                .limb
                .and_then(|t| rd.limb_of_type(t))
                .or_else(|| rd.main_limb());
            let t = AttackAffliction::new(a.prefab, a.strength * scale);
            hc.health
                .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, limb, &t, true);
        }
    });
}

impl Simulation {
    /// Gives the simulation the character prefabs, for characters that
    /// appear during the round (eggs, husks, bosses' helpers).
    pub fn set_character_content(&mut self, prefabs: Arc<CharacterPrefabs>) {
        self.world_mut().insert_resource(CharacterContent(prefabs));
    }

    /// Gives a character a team for good (loading).
    pub fn set_character_team(&mut self, id: EntityId, team: Team) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id) {
            set_team(world, e, team);
        }
    }

    /// Bodies the controlled character has passed to since the last call:
    /// (from, to).
    pub fn take_control_transfers(&mut self) -> Vec<(EntityId, EntityId)> {
        self.world_mut()
            .get_resource_mut::<ControlTransfers>()
            .map(|mut c| std::mem::take(&mut c.0))
            .unwrap_or_default()
    }
}
