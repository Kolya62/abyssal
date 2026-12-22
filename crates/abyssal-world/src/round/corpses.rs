// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Corpses in the wrecks at the round start: how many, where they lie and
//! what their jobs were.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §6. The money of a corpse
//! (step 5.9) waits for character wallets.

use std::sync::Arc;

use abyssal_content::jobs::{JobPrefab, JobPrefabs};
use abyssal_content::level_subs::CorpsePrefab;
use abyssal_core::random::{GameRng, MtRandom, range_i32, shuffle, value, weighted_index};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::corpses::CorpseSpawn;
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::sim::info::crew::SpawnPoint;
use abyssal_sim::{EntityId, EntityKind, Simulation, World};

use super::{RoundContent, RoundLevel};

/// Jobs of which a wreck has one corpse at most.
const SINGLE_JOBS: [&str; 4] = ["captain", "engineer", "medicaldoctor", "securityofficer"];

/// A place for a corpse.
#[derive(Debug, Clone)]
struct Place {
    point: SpawnPoint,
    job: Option<Arc<JobPrefab>>,
}

/// One planned corpse of a wreck.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    /// Index into the corpse prefabs.
    prefab: usize,
    job: Arc<JobPrefab>,
    /// The spawn point; `None` = the hull at this index.
    place: Result<EntityId, usize>,
}

/// The corpse pick (§6): prefabs for wrecks whose job is not used up.
fn pick_prefab(
    prefabs: &[CorpsePrefab],
    used: &[Arc<JobPrefab>],
    job: Option<&JobPrefab>,
    rng: &mut impl GameRng,
) -> Option<usize> {
    let fitting: Vec<usize> = (0..prefabs.len())
        .filter(|&i| {
            let p = &prefabs[i];
            let own = &p.human.job;
            p.in_wrecks
                && !used.iter().any(|j| j.identifier.eq_ignore_ascii_case(own))
                && job.is_none_or(|j| {
                    own.eq_ignore_ascii_case("any") || j.identifier.eq_ignore_ascii_case(own)
                })
        })
        .collect();
    let weights: Vec<f32> = fitting
        .iter()
        .map(|&i| prefabs[i].human.commonness)
        .collect();
    weighted_index(rng, &weights).map(|k| fitting[k])
}

/// The job of a corpse prefab: its own, or a random visible one that is not
/// used up.
fn job_of(
    prefab: &CorpsePrefab,
    jobs: &JobPrefabs,
    used: &[Arc<JobPrefab>],
    rng: &mut impl GameRng,
) -> Option<Arc<JobPrefab>> {
    if !prefab.human.job.eq_ignore_ascii_case("any") {
        return jobs.get(&prefab.human.job).cloned();
    }
    let free: Vec<Arc<JobPrefab>> = jobs
        .by_numeric_id()
        .into_iter()
        .filter(|j| !j.hidden && !used.iter().any(|u| u.identifier == j.identifier))
        .cloned()
        .collect();
    let i = abyssal_core::random::random_index(rng, free.len())?;
    Some(Arc::clone(&free[i]))
}

#[allow(clippy::too_many_arguments)]
/// §6 steps 3–5 for one wreck: `humans` and `corpses` are its spawn points
/// inside hulls in list order.
fn plan(
    count: i32,
    mut humans: Vec<Place>,
    corpses: Vec<Place>,
    hulls: usize,
    prefabs: &[CorpsePrefab],
    jobs: &JobPrefabs,
    synced: &mut impl GameRng,
    rng: &mut impl GameRng,
) -> Vec<Planned> {
    if humans.is_empty() && corpses.is_empty() {
        return Vec::new();
    }
    // Matches original behaviour: this shuffle uses the synced stream on the
    // authority only.
    shuffle(synced, &mut humans);
    let mut keyed: Vec<(bool, f32, Place)> = corpses
        .into_iter()
        .map(|p| (p.job.is_none(), value(rng), p))
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut corpses: Vec<Place> = keyed.into_iter().map(|(_, _, p)| p).collect();
    let mut used: Vec<Arc<JobPrefab>> = Vec::new();
    let mut out = Vec::new();
    let remove = |list: &mut Vec<Place>, id: EntityId| list.retain(|p| p.point.id != id);
    for _ in 0..count {
        let mut place = corpses.first().or_else(|| humans.first()).cloned();
        let mut job = place.as_ref().and_then(|p| p.job.clone());
        let mut prefab = pick_prefab(prefabs, &used, job.as_deref(), rng);
        if prefab.is_none()
            && job.is_some()
            && let Some(p) = &place
        {
            let id = p.point.id;
            remove(&mut corpses, id);
            remove(&mut humans, id);
            place = corpses
                .iter()
                .find(|p| p.job.is_none())
                .or_else(|| humans.iter().find(|p| p.job.is_none()))
                .cloned();
            prefab = pick_prefab(prefabs, &used, None, rng);
            if let Some(i) = prefab {
                job = job_of(&prefabs[i], jobs, &[], rng);
            }
        }
        let Some(prefab) = prefab else { continue };
        let at = match &place {
            Some(p) => {
                let id = p.point.id;
                remove(&mut corpses, id);
                remove(&mut humans, id);
                Ok(id)
            }
            None => match abyssal_core::random::random_index(rng, hulls) {
                Some(i) => Err(i),
                None => break,
            },
        };
        let Some(job) = job.or_else(|| job_of(&prefabs[prefab], jobs, &used, rng)) else {
            continue;
        };
        if SINGLE_JOBS
            .iter()
            .any(|j| job.identifier.eq_ignore_ascii_case(j))
        {
            used.push(Arc::clone(&job));
        }
        out.push(Planned {
            prefab,
            job,
            place: at,
        });
    }
    out
}

/// §6: fills the wrecks of the round's level with corpses. Returns them in
/// creation order.
pub fn spawn_corpses(
    content: &RoundContent,
    sim: &mut Simulation,
    records: &World,
    round_level: &RoundLevel,
) -> Vec<EntityId> {
    let Some(level) = &round_level.level else {
        return Vec::new();
    };
    let prefabs = &content.outposts.level_subs.corpses;
    let params = &level.params;
    let mut out = Vec::new();
    for wreck in &level.contents.wrecks {
        let Some(sub) = records.submarines.get(wreck.submarine) else {
            continue;
        };
        let hulls: Vec<abyssal_sim::Rect> = sub
            .entities
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
            .map(|e| e.rect)
            .collect();
        let points = sim.waypoints().to_vec();
        let places = |kind: &str| -> Vec<Place> {
            sub.entities
                .iter()
                .filter_map(|e| {
                    let EntityKind::WayPoint(w) = &e.kind else {
                        return None;
                    };
                    let point = points.iter().find(|p| p.id == e.id)?;
                    let inside = hulls.iter().any(|h| h.contains(point.local));
                    if !inside || !w.spawn.trim().eq_ignore_ascii_case(kind) {
                        return None;
                    }
                    Some(Place {
                        job: w
                            .job
                            .as_ref()
                            .and_then(|j| content.crew.jobs.get(j))
                            .cloned(),
                        point: point.clone(),
                    })
                })
                .collect()
        };
        let world = sim.world();
        let mut unsynced = world
            .get_resource::<Unsynced>()
            .map_or_else(|| MtRandom::from_u32(0), |u| u.0.clone());
        let mut synced = world
            .get_resource::<SyncedRng>()
            .map_or_else(|| MtRandom::from_u32(0), |s| s.0.clone());
        let count = range_i32(
            &mut unsynced,
            params.min_corpse_count,
            params.max_corpse_count + 1,
        );
        let planned = plan(
            count,
            places("Human"),
            places("Corpse"),
            hulls.len(),
            prefabs,
            &content.crew.jobs,
            &mut synced,
            &mut unsynced,
        );
        sim.world_mut().insert_resource(Unsynced(unsynced));
        sim.world_mut().insert_resource(SyncedRng(synced));
        let origin = abyssal_sim::sim::weapons::sub_origin(sim.world(), wreck.submarine);
        let wanted = planned.len();
        let mut made = 0;
        for c in planned {
            let point = c
                .place
                .ok()
                .and_then(|id| points.iter().find(|p| p.id == id).cloned());
            let position = match (&point, c.place) {
                (Some(p), _) => sim.spawn_point_position(p),
                (None, Err(i)) => {
                    let p = hulls[i].center();
                    [origin[0] + p[0], origin[1] + p[1]]
                }
                (None, Ok(_)) => continue,
            };
            let variant = {
                let mut u = sim.world_mut().resource_mut::<Unsynced>();
                super::crew::random_variant(&c.job, &mut u.0)
            };
            let info = sim.create_info(&content.characters, "human", Some((c.job, variant)), "");
            let prefab = &prefabs[c.prefab];
            // Drawn in the original after the items; both streams are
            // unsynced there.
            let husk = {
                let mut u = sim.world_mut().resource_mut::<Unsynced>();
                value(&mut u.0) <= params.husk_probability && params.husk_probability > 0.0
            };
            let spawned = sim.spawn_corpse(
                &content.characters,
                CorpseSpawn {
                    prefab: Arc::clone(&prefab.human),
                    info,
                    position,
                    point,
                    husk,
                    money: prefab.money,
                },
            );
            match spawned {
                Ok(id) => {
                    made += 1;
                    out.push(id);
                }
                Err(e) => tracing::warn!("corpse in {}: {e}", wreck.file),
            }
        }
        tracing::info!("{made} of {wanted} corpses in the wreck {}", wreck.file);
    }
    out
}
