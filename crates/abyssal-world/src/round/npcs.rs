// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPCs at the round start: the prefab list of the start outpost,
//! the character infos on the synced stream (killed characters, base and
//! initial population, extra NPCs), the spawn point search and the
//! spawning through [`Simulation::spawn_outpost_npc`]; the killed NPCs at
//! save and quit.
//!
//! Rules: `docs/specs/outpost-generation.md` §18.1–§18.3, §18.7, §19
//! (draw order); `docs/specs/campaign-map.md` §9.3 (killed characters,
//! population); `docs/specs/round-flow.md` §9.1 step 4.
//!
//! Not done: custom `character` elements of a prefab (the weighted pick
//! is drawn, then a random info is made; no vanilla outpost NPC has one),
//! NPC ids on the info, experience (talents), the commander (§18.5).
//! Rounds whose missions forbid outpost NPCs do not call this.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::info::{DEFAULT_MAX_SKILL, InfoIdCounter};
use abyssal_content::jobs::{CharacterInfo, CrewContent};
use abyssal_content::outposts::modules::id_eq;
use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_content::outposts::params::OutpostGenerationParams;
use abyssal_core::random::{GameRng, MtRandom, random_index, range_i32, string_to_int};
use abyssal_sim::outpost::{GeneratedOutpost, OutpostLocation};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::events::world::{EventWayPoint, EventWorld, spawn_flags};
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::sim::npcs::NpcSpawn;
use abyssal_sim::{EntityId, EntityKind, Simulation, World};

use super::RoundContent;
use crate::map::Location;
use crate::map::model::KilledCharacter;

// Matches original behaviour: the killed-character replacement loop
// makes 100 infos (`outpost-generation.md` §18.2 step 5b).
const REPLACEMENT_TRIES: usize = 100;

/// What the NPC spawn did (round info, tests).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NpcReport {
    /// Spawned NPCs in spawn order: (character, prefab identifier).
    pub spawned: Vec<(EntityId, String)>,
    /// Problems (also logged).
    pub issues: Vec<String>,
}

/// One planned NPC: its prefab and info (§18.2 steps 3–7).
#[derive(Debug, Clone)]
pub struct PlannedNpc {
    /// The human prefab.
    pub prefab: Arc<HumanPrefab>,
    /// The info.
    pub info: CharacterInfo,
}

/// A location's population facts (`campaign-map.md` §9 derived values).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Population {
    /// `ReplaceKilledCharactersAfter` of the location type.
    pub replace_after: i32,
    /// `InsufficientPopulationThreshold` of the location type.
    pub threshold: f32,
}

impl Population {
    /// Population = base − recently killed (−1 and 0 pass through).
    pub fn population(&self, loc: &Location) -> i32 {
        if loc.base_population <= 0 {
            return loc.base_population;
        }
        let recent = loc
            .killed_characters
            .iter()
            .filter(|k| k.world_steps_since_killed < self.replace_after)
            .count() as i32;
        (loc.base_population - recent).max(0)
    }

    /// Below the threshold: initial population known and population /
    /// base below the type's threshold.
    pub fn below_threshold(&self, loc: &Location) -> bool {
        if loc.initial_population < 0 {
            return false;
        }
        let fraction = if loc.base_population < 0 {
            1.0
        } else if loc.base_population == 0 {
            0.0
        } else {
            self.population(loc) as f32 / loc.base_population as f32
        };
        fraction < self.threshold
    }
}

/// §18.3: a new NPC info on the synced stream.
pub fn create_npc_info(
    prefab: &HumanPrefab,
    characters: &CharacterPrefabs,
    crew: &CrewContent,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
    issues: &mut Vec<String>,
) -> CharacterInfo {
    // Step 1: custom character elements (one weighted draw when present).
    if !prefab.characters.is_empty() {
        let weights: Vec<f32> = prefab.characters.iter().map(|(w, _)| *w).collect();
        if abyssal_core::random::weighted_index(rng, &weights).is_some() {
            issues.push(format!(
                "NPC {}: custom character elements are not supported yet; a random info is used",
                prefab.identifier
            ));
        }
    }
    // Step 2: the job (`any`/empty: a random visible job, variant 0).
    let job = if prefab.job.trim().is_empty() || prefab.job.eq_ignore_ascii_case("any") {
        let visible: Vec<_> = crew
            .jobs
            .by_numeric_id()
            .into_iter()
            .filter(|j| !j.hidden)
            .cloned()
            .collect();
        random_index(rng, visible.len()).map(|i| (visible[i].clone(), 0))
    } else {
        match crew.jobs.get(&prefab.job) {
            Some(j) => Some((j.clone(), 0)),
            None => {
                issues.push(format!(
                    "NPC {}: unknown job \"{}\"",
                    prefab.identifier, prefab.job
                ));
                None
            }
        }
    };
    let mut info = super::crew::create_info(characters, crew, "human", job, "", ids, rng);
    // Step 3: skill multiplier.
    if (prefab.skill_multiplier - 1.0).abs() > f32::EPSILON
        && let Some(job) = info.job.as_mut()
    {
        for s in &mut job.skills {
            let raised = s.level + s.level * (prefab.skill_multiplier - 1.0);
            s.level = raised.min(DEFAULT_MAX_SKILL);
            s.highest_level = s.highest_level.max(s.level);
        }
    }
    // Step 4: salary.
    info.salary = info.compute_salary(prefab.base_salary as f32, prefab.salary_multiplier);
    // Step 5: experience.
    info.give_experience(prefab.experience_points, 0.0);
    info
}

/// §18.3 with `charactername.<npc>` replacing the generated name when the
/// text exists (`character-info.md` §5 step 8).
pub(crate) fn npc_info(
    content: &RoundContent,
    prefab: &HumanPrefab,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
    issues: &mut Vec<String>,
) -> CharacterInfo {
    let mut info = create_npc_info(prefab, &content.characters, &content.crew, ids, rng, issues);
    let key = format!("charactername.{}", prefab.identifier);
    if let Some(name) = content
        .texts
        .current
        .get(&key)
        .or_else(|| content.texts.english.get(&key))
        .filter(|n| !n.trim().is_empty())
    {
        info.name = name.to_owned();
        info.original_name = name.to_owned();
    }
    info
}

/// §18.2 steps 2–7: the planned NPCs of an outpost (prefab list, infos,
/// killed characters, population). Updates the location's populations and
/// killed-character list.
#[allow(clippy::too_many_arguments)]
pub fn plan_npcs(
    content: &RoundContent,
    params: &OutpostGenerationParams,
    outpost: &abyssal_sim::Submarine,
    level_seed: &str,
    location: &mut Location,
    population: Population,
    ids: &mut InfoIdCounter,
    issues: &mut Vec<String>,
) -> Vec<PlannedNpc> {
    // Step 2.
    let mut synced = MtRandom::new(string_to_int(level_seed)).unwrap_or_else(|_| {
        issues.push(format!("level seed \"{level_seed}\" overflows"));
        MtRandom::from_u32(0)
    });
    // Step 3.
    let loc = OutpostLocation {
        display_name: Some(location.display_name.clone()),
        primary_faction: location.faction.clone(),
        secondary_faction: location.secondary_faction.clone(),
        difficulty: None,
        critically_irradiated: false,
    };
    let mut errors = Vec::new();
    let prefabs = abyssal_sim::outpost::npcs::npc_prefabs(
        &mut synced,
        params,
        &content.outposts.npc_sets,
        Some(&loc),
        outpost,
        &mut errors,
    );
    issues.extend(errors);
    // Step 4.
    if location.initial_population < 0 {
        location.initial_population = prefabs.len() as i32;
    }
    if location.base_population < 0 {
        location.base_population = prefabs.len() as i32;
    }
    // Step 5.
    let mut out: Vec<PlannedNpc> = Vec::new();
    let mut hashes: Vec<String> = Vec::new();
    for prefab in &prefabs {
        if out.len() as i32 >= location.base_population {
            break;
        }
        let info = npc_info(content, prefab, ids, &mut synced, issues);
        let hash = info.identity_hash().to_string();
        hashes.push(hash.clone());
        if let Some(k) = location.killed_characters.iter().find(|k| k.id == hash) {
            if k.world_steps_since_killed < population.replace_after
                || population.below_threshold(location)
            {
                continue;
            }
            // The replacement loop never succeeds; it only draws.
            for _ in 0..REPLACEMENT_TRIES {
                let _ = npc_info(content, prefab, ids, &mut synced, &mut Vec::new());
            }
        }
        out.push(PlannedNpc {
            prefab: Arc::clone(prefab),
            info,
        });
        if out.len() as i32 >= location.base_population {
            break;
        }
    }
    // Step 6.
    location
        .killed_characters
        .retain(|k: &KilledCharacter| hashes.contains(&k.id));
    // Step 7.
    let extra = population.population(location) - out.len() as i32;
    for _ in 0..extra.max(0) {
        let candidates: Vec<&Arc<HumanPrefab>> = prefabs
            .iter()
            .filter(|p| !p.has_interaction() && !p.job.eq_ignore_ascii_case("outpostmanager"))
            .collect();
        let Some(i) = random_index(&mut synced, candidates.len()) else {
            issues.push("no NPC prefab for the extra population".to_owned());
            break;
        };
        let prefab = Arc::clone(candidates[i]);
        let info = npc_info(content, &prefab, ids, &mut synced, issues);
        out.push(PlannedNpc { prefab, info });
    }
    out
}

/// Submarine indices of outpost subs (any sub typed as an outpost).
fn outpost_subs(world: &World) -> Vec<usize> {
    world
        .submarines
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.sub_type.eq_ignore_ascii_case("outpost")
                || s.sub_type.eq_ignore_ascii_case("outpostmodule")
        })
        .map(|(i, _)| i)
        .collect()
}

/// World rects (left, top, width, height) of the hulls of `subs`, in
/// record order.
pub fn hull_rects(sim: &Simulation, world: &World, subs: &[usize]) -> Vec<(EntityId, [f32; 4])> {
    let mut out = Vec::new();
    for &i in subs {
        let Some(s) = world.submarines.get(i) else {
            continue;
        };
        let o = abyssal_sim::sim::weapons::sub_origin(sim.world(), i);
        for e in &s.entities {
            if matches!(e.kind, EntityKind::Hull(_)) {
                out.push((
                    e.id,
                    [
                        o[0] + e.rect.x as f32,
                        o[1] + e.rect.y as f32,
                        e.rect.w as f32,
                        e.rect.h as f32,
                    ],
                ));
            }
        }
    }
    out
}

fn point_hull(world_rects: &[(EntityId, [f32; 4])], p: [f32; 2]) -> Option<EntityId> {
    world_rects
        .iter()
        .find(|(_, r)| p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] <= r[1] && p[1] >= r[1] - r[3])
        .map(|(h, _)| *h)
}

/// §18.7: the event spawn-point search for outpost NPCs (location
/// "outpost", type Human) with the prefab's module flags and spawn point
/// tags. Returns the chosen waypoint's id; `rng` is unsynced.
#[allow(clippy::too_many_arguments)]
pub fn find_spawn_point(
    points: &[EventWayPoint],
    point_world: &dyn Fn(&EventWayPoint) -> [f32; 2],
    hulls: &[(EntityId, [f32; 4])],
    module_tags: &[(EntityId, Vec<String>)],
    outposts: &[usize],
    module_flags: &[String],
    tags: &[String],
    require_tag: bool,
    rng: &mut impl GameRng,
) -> Option<EntityId> {
    let human = spawn_flags("Human");
    let wanted: Vec<String> = tags
        .iter()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let has_wanted = |p: &EventWayPoint| p.tags.iter().any(|t| wanted.contains(t));
    let hull_of = |p: &EventWayPoint| point_hull(hulls, point_world(p));
    let module_of = |h: Option<EntityId>| -> &[String] {
        h.and_then(|h| module_tags.iter().find(|(x, _)| *x == h))
            .map_or(&[], |(_, t)| t.as_slice())
    };
    // Steps 1–2.
    let mut c: Vec<&EventWayPoint> = points
        .iter()
        .filter(|p| p.sub.is_some_and(|s| outposts.contains(&s)))
        .filter(|p| hull_of(p).is_some() || has_wanted(p))
        .filter(|p| !p.door_or_ladder && !p.disabled)
        .collect();
    // Step 3.
    let typed: Vec<_> = c.iter().copied().filter(|p| p.spawn == human).collect();
    if !typed.is_empty() {
        c = typed;
    }
    // Step 4.
    let flags: Vec<&String> = module_flags
        .iter()
        .filter(|f| !f.trim().is_empty())
        .collect();
    if !flags.is_empty() {
        let flagged: Vec<_> = c
            .iter()
            .copied()
            .filter(|p| {
                let m = module_of(hull_of(p));
                flags
                    .iter()
                    .any(|f| m.iter().any(|t| id_eq(t, f)) || p.tags.iter().any(|t| id_eq(t, f)))
            })
            .collect();
        if !flagged.is_empty() {
            c = flagged;
        } else if !flags.iter().all(|f| id_eq(f, "none")) {
            tracing::debug!("no spawn point in a module with the flags {flags:?}");
        }
    }
    // Step 5.
    if !wanted.is_empty() {
        let tagged: Vec<_> = c.iter().copied().filter(|p| has_wanted(p)).collect();
        if !tagged.is_empty() || require_tag {
            c = tagged;
        } else {
            let untagged: Vec<_> = c.iter().copied().filter(|p| p.tags.is_empty()).collect();
            if !untagged.is_empty() {
                c = untagged;
            }
        }
    } else {
        let untagged: Vec<_> = c.iter().copied().filter(|p| p.tags.is_empty()).collect();
        if !untagged.is_empty() {
            c = untagged;
        }
    }
    // Step 6.
    if c.is_empty() {
        return None;
    }
    // Steps 7–8.
    let non_path: Vec<_> = c.iter().copied().filter(|p| p.spawn != 0).collect();
    if !non_path.is_empty() {
        c = non_path;
    }
    let not_airlock: Vec<_> = c
        .iter()
        .copied()
        .filter(|p| !module_of(hull_of(p)).iter().any(|t| id_eq(t, "airlock")))
        .collect();
    if !not_airlock.is_empty() {
        c = not_airlock;
    }
    if wanted.is_empty() {
        let untagged: Vec<_> = c.iter().copied().filter(|p| p.tags.is_empty()).collect();
        if !untagged.is_empty() {
            c = untagged;
        }
    }
    // Step 9 (unsynced).
    let i = range_i32(rng, 0, c.len() as i32).clamp(0, c.len() as i32 - 1) as usize;
    Some(c[i].id)
}

/// §18.1–§18.4 for the start outpost of a campaign round: plans and spawns
/// the NPCs. `location` is the start location (populations and killed
/// characters are updated).
#[allow(clippy::too_many_arguments)]
pub fn spawn_outpost_npcs(
    content: &RoundContent,
    sim: &mut Simulation,
    world: &World,
    outpost: &GeneratedOutpost,
    level_seed: &str,
    location: &mut Location,
    ids: &mut InfoIdCounter,
    campaign: bool,
) -> NpcReport {
    let mut report = NpcReport::default();
    // Step 1.
    let Some(params) = content.outposts.params_by_id(&outpost.params).cloned() else {
        return report;
    };
    if !params.spawn_npcs {
        location.base_population = 0;
        location.initial_population = 0;
        return report;
    }
    let Some(sub) = world.submarines.get(outpost.submarine) else {
        return report;
    };
    let ty = content.map.location_type(&location.location_type);
    let population = Population {
        replace_after: ty.map_or(5, |t| t.replace_killed_characters_after),
        threshold: ty.map_or(0.25, |t| t.insufficient_population_threshold),
    };
    let planned = plan_npcs(
        content,
        &params,
        sub,
        level_seed,
        location,
        population,
        ids,
        &mut report.issues,
    );
    // Step 8.
    let subs = {
        let mut v = outpost_subs(world);
        if !v.contains(&outpost.submarine) {
            v.push(outpost.submarine);
        }
        v.sort_unstable();
        v
    };
    let hulls = hull_rects(sim, world, &subs);
    let points: Vec<EventWayPoint> = sim
        .world()
        .get_resource::<EventWorld>()
        .map(|w| w.waypoints.clone())
        .unwrap_or_default();
    let origins: Vec<[f32; 2]> = (0..world.submarines.len())
        .map(|i| abyssal_sim::sim::weapons::sub_origin(sim.world(), i))
        .collect();
    let point_world = |p: &EventWayPoint| {
        let o = p
            .sub
            .and_then(|s| origins.get(s))
            .copied()
            .unwrap_or([0.0; 2]);
        [o[0] + p.local[0], o[1] + p.local[1]]
    };
    let spawn_points = sim.waypoints().to_vec();
    let mut unsynced = sim
        .world()
        .get_resource::<Unsynced>()
        .map_or_else(|| MtRandom::from_u32(0), |u| u.0.clone());
    for npc in planned {
        let p = &npc.prefab;
        let found = find_spawn_point(
            &points,
            &point_world,
            &hulls,
            &outpost.module_tags,
            &subs,
            &p.module_flags,
            &p.spawn_point_tags,
            p.require_spawn_point_tag,
            &mut unsynced,
        );
        let point = found.and_then(|id| {
            let sp = spawn_points.iter().find(|s| s.id == id)?.clone();
            let ew = points.iter().find(|w| w.id == id)?;
            Some((sp, point_world(ew)))
        });
        sim.world_mut().insert_resource(Unsynced(unsynced.clone()));
        let name = npc.info.name.clone();
        match sim.spawn_outpost_npc(
            &content.characters,
            NpcSpawn {
                prefab: Arc::clone(p),
                info: npc.info,
                point,
                hulls: hulls.clone(),
                campaign,
                allow_stealing: params.allow_stealing,
            },
        ) {
            Ok(id) => report.spawned.push((id, p.identifier.clone())),
            Err(e) => report
                .issues
                .push(format!("outpost NPC {name} ({}): {e}", p.identifier)),
        }
        unsynced = sim
            .world()
            .get_resource::<Unsynced>()
            .map_or_else(|| MtRandom::from_u32(0), |u| u.0.clone());
    }
    sim.world_mut().insert_resource(Unsynced(unsynced));
    for i in &report.issues {
        tracing::warn!("outpost NPCs: {i}");
    }
    report
}

/// `round-flow.md` §9.1 step 4: dead or removed outpost NPCs are registered
/// as killed at the location (once per identity hash).
pub fn register_killed(sim: &mut Simulation, location: &mut Location) {
    for hash in sim.killed_outpost_npcs() {
        let id = hash.to_string();
        if !location.killed_characters.iter().any(|k| k.id == id) {
            location.killed_characters.push(KilledCharacter {
                id,
                world_steps_since_killed: 0,
            });
        }
    }
}

/// The synced stream after the NPCs (for the steps that follow).
pub fn synced_after(sim: &Simulation) -> Option<MtRandom> {
    sim.world().get_resource::<SyncedRng>().map(|s| s.0.clone())
}

#[cfg(test)]
mod tests;
