// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creatures that travel with the crew: pets, and whatever else is alive
//! in a player submarine when a round ends.
//!
//! Rules: `docs/specs/save-format.md` §5.8, `docs/specs/pets.md` §10,
//! `docs/specs/round-flow.md` §5.4 step 2f.
//!
//! What a record holds beyond the known data is written back unchanged. A
//! creature whose species is not there (a mod is off) stays in the save; the
//! original drops it. The seat of a creature in a machine is not kept.

use abyssal_core::collections::HashMap;

use abyssal_content::jobs::{InfoIdCounter, Team};
use abyssal_core::random::range_i32;
use abyssal_formats::save::session as saved;
use abyssal_sim::sim::Unsynced;
use abyssal_sim::sim::ai::enemy::SubInfo;
use abyssal_sim::submarine::Version;
use abyssal_sim::{EntityId, Simulation, World};
use abyssal_xml::RawElement;

use super::capture::{Records, health_record, inventory_record, team_name};
use crate::round::{RoundContent, crew};
use crate::session::GameSession;

/// The saved creatures of a round.
#[derive(Debug, Clone, Default)]
pub struct CreatureRecords {
    /// The record each creature was restored from.
    of: HashMap<EntityId, saved::Creature>,
    /// Records nobody could be made from.
    lost: Vec<saved::Creature>,
}

fn team_of(name: &str) -> Team {
    match name.trim().to_ascii_lowercase().as_str() {
        "team1" => Team::Team1,
        "team2" => Team::Team2,
        "friendlynpc" => Team::FriendlyNpc,
        _ => Team::None,
    }
}

/// Writes the creatures of the round into the session.
pub(super) fn capture(
    sim: &Simulation,
    subs: &World,
    records: &CreatureRecords,
    written: &Records<'_>,
    job_name: &dyn Fn(&str) -> String,
) -> Vec<saved::Creature> {
    let mut out = Vec::new();
    for id in sim.creatures_to_save() {
        let old = records.of.get(&id).cloned().unwrap_or_default();
        out.extend(record_of(sim, subs, id, old, written, job_name));
    }
    out.extend(records.lost.iter().cloned());
    out
}

/// The record of a creature as it is now; `old` keeps what is not known.
pub(crate) fn record_of(
    sim: &Simulation,
    subs: &World,
    id: EntityId,
    old: saved::Creature,
    written: &Records<'_>,
    job_name: &dyn Fn(&str) -> String,
) -> Option<saved::Creature> {
    let identity = |id: EntityId| sim.character_info(id).map_or(0, |i| i.identity_hash());
    let brief = sim.character_brief(id)?;
    let mut c = old;
    c.species_name = brief.species;
    c.seed = sim.creature_seed(id).unwrap_or_else(|| "123".to_owned());
    c.team = team_name(brief.team).to_owned();
    let sub = brief.sub.and_then(|s| Some((s, subs.submarines.get(s)?)));
    if let Some((index, sub)) = sub {
        let at = sim
            .physics()
            .submarine_world_position(index)
            .unwrap_or(sub.position);
        c.save_position = Some([brief.position[0] - at[0], brief.position[1] - at[1]]);
        c.save_submarine = Some(sub.name.clone());
    }
    c.controller_id = sim.uses_something(id).then_some(0);
    if let Some(pet) = sim.pet(id) {
        c.owner_hash = Some(sim.pet_owner(id).map_or(0, identity));
        let state = c.pet.get_or_insert_with(saved::PetBehavior::default);
        state.hunger = pet.hunger;
        state.happiness = pet.happiness;
    }
    if let Some(info) = sim.character_info(id) {
        let fresh = crew::record_from_info(info, 0, job_name);
        c.character_info = Some(match c.character_info.take() {
            Some(mut old) => {
                old.name = fresh.name;
                old
            }
            None => fresh,
        });
    }
    if let Some(h) = sim.health_save(id) {
        let fresh = health_record(&h);
        match &mut c.health {
            Some(old) => old.replace_keeping_unresolved(fresh),
            None => c.health = Some(fresh),
        }
    }
    if let Some(inv) = inventory_record(sim, id, written) {
        match &mut c.inventory {
            Some(old) => {
                for issue in old.replace_keeping_unresolved(inv.items) {
                    tracing::warn!("save: {}: {issue:?}", c.species_name);
                }
            }
            None => c.inventory = Some(inv),
        }
    }
    Some(c)
}

/// Where a restored creature appears (§5.8 "Placement").
fn place(
    sim: &mut Simulation,
    subs: &World,
    main: usize,
    rec: &saved::Creature,
    owner: Option<EntityId>,
) -> [f32; 2] {
    let origin = subs.submarines[main].position;
    let same = rec
        .save_submarine
        .as_deref()
        .is_some_and(|n| !n.is_empty() && n == subs.submarines[main].name);
    if same {
        let p = rec.save_position.unwrap_or_default();
        return [origin[0] + p[0], origin[1] + p[1]];
    }
    let players: Vec<usize> = sim
        .world()
        .get_resource::<SubInfo>()
        .map_or_else(Vec::new, |i| {
            (0..i.subs.len()).filter(|&s| i.subs[s].player).collect()
        });
    let owner = owner
        .and_then(|o| sim.character_brief(o))
        .filter(|b| b.sub.is_some_and(|s| players.contains(&s)));
    if let Some(o) = owner {
        return o.position;
    }
    let points: Vec<_> = sim
        .waypoints()
        .iter()
        .filter(|p| p.human)
        .cloned()
        .collect();
    let of_main: Vec<_> = points.iter().filter(|p| p.sub == main).cloned().collect();
    let list: Vec<_> = if of_main.is_empty() {
        points
            .into_iter()
            .filter(|p| players.contains(&p.sub))
            .collect()
    } else {
        of_main
    };
    if list.is_empty() {
        return origin;
    }
    let i = {
        let mut rng = sim.world_mut().resource_mut::<Unsynced>();
        range_i32(&mut rng.0, 0, list.len() as i32)
    };
    sim.spawn_point_position(&list[i.clamp(0, list.len() as i32 - 1) as usize])
}

/// Brings the saved creatures into a new round, after its crew.
#[allow(clippy::too_many_arguments)]
pub(crate) fn restore(
    content: &RoundContent,
    session: &mut GameSession,
    sim: &mut Simulation,
    subs: &World,
    main: usize,
    crew_ids: &[EntityId],
    sources: &mut HashMap<EntityId, RawElement>,
    issues: &mut Vec<String>,
) -> CreatureRecords {
    let mut out = CreatureRecords::default();
    let list = session
        .campaign()
        .map(|c| c.creatures.list.clone())
        .unwrap_or_default();
    for rec in list {
        let hash = rec.owner_hash.unwrap_or(0);
        let owner = crew_ids.iter().copied().find(|&c| {
            hash != 0
                && sim
                    .character_info(c)
                    .is_some_and(|i| i.identity_hash() == hash)
        });
        let at = place(sim, subs, main, &rec, owner);
        let version = session.saved_version();
        let from = (&mut session.info_ids, version);
        match revive(content, from, sim, &rec, at, owner, sources, issues) {
            Some(id) => {
                out.of.insert(id, rec);
            }
            None => out.lost.push(rec),
        }
    }
    out
}

/// A creature of a save comes back at a place (world px); `None` when it
/// cannot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn revive(
    content: &RoundContent,
    (info_ids, version): (&mut InfoIdCounter, Version),
    sim: &mut Simulation,
    rec: &saved::Creature,
    at: [f32; 2],
    owner: Option<EntityId>,
    sources: &mut HashMap<EntityId, RawElement>,
    issues: &mut Vec<String>,
) -> Option<EntityId> {
    let name = &rec.species_name;
    let made = sim.restore_creature(&content.characters, name, at, &rec.seed);
    let id = match made {
        Ok(id) => id,
        Err(e) => {
            issues.push(format!("saved creature \"{name}\": {e}"));
            return None;
        }
    };
    if let Some(r) = &rec.character_info {
        let mut rng = sim
            .world()
            .get_resource::<Unsynced>()
            .map(|u| u.0.clone())
            .unwrap_or_else(|| abyssal_core::random::MtRandom::from_u32(0));
        let info = crew::info_from_record(
            r,
            &content.characters,
            &content.crew,
            info_ids,
            &mut rng,
            issues,
        );
        sim.world_mut().insert_resource(Unsynced(rng));
        sim.set_character_info(id, info);
    }
    let team = team_of(&rec.team);
    if team != Team::None {
        sim.set_character_team(id, team);
    }
    sim.set_pet_owner(id, owner);
    if let (Some(p), Some(pet)) = (&rec.pet, sim.pet_mut(id)) {
        pet.hunger = 0.0;
        pet.happiness = 0.0;
        pet.add(p.hunger, p.happiness);
    }
    if let Some(h) = &rec.health {
        let problems =
            sim.load_saved_health(id, &crew::saved_afflictions(h), &crew::severed_joints(h));
        issues.extend(problems.into_iter().map(|e| format!("{name}: {e}")));
    }
    if let Some(inv) = rec.inventory.as_ref().filter(|i| !i.items.is_empty()) {
        let sub = sim.character_brief(id).and_then(|b| b.sub);
        let from = crew::SavedFrom {
            prefabs: &content.prefabs,
            version,
        };
        let problems = crew::restore_inventory(sim, id, inv, from, sub, at, sources);
        issues.extend(problems.into_iter().map(|e| format!("{name}: {e}")));
    }
    Some(id)
}
