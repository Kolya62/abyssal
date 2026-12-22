// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Crew spawning: spawn points, job items, spawning a character from an
//! info, the sub editor test-mode crew and the console `spawn human`.
//! Rules: docs/specs/character-info.md §6, §7, §8, §10.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::appearance::HeadLooks;
use abyssal_content::jobs::info::{JobChoice, NewInfo, has_specifier_tags};
use abyssal_content::jobs::{CharacterInfo, JobPrefab, Team};
use abyssal_core::random::{GameRng, range_i32, shuffle};
use bevy_ecs::prelude::{Mut, Resource, World};

use super::idcard::{IdCard, add_spawn_point_tags, cards_of, init_card};
use super::{Crew, Info, InfoLibrary, SubAccess, SyncedRng, entity_of, game_id};
use crate::EntityId;
use crate::sim::characters::SpawnError;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::{Simulation, Unsynced};

/// A waypoint as the crew spawner sees it (`character-info.md` §7).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnPoint {
    /// Game id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Position in the submarine's frame (px): the rect's centre.
    pub local: [f32; 2],
    /// Spawn type exactly `Human`.
    pub human: bool,
    /// `job` as written.
    pub job: Option<String>,
    /// ID card tags.
    pub id_card_tags: Vec<String>,
    /// ID card description.
    pub id_card_desc: String,
    /// `tags`.
    pub tags: Vec<String>,
}

/// Every waypoint in the global waypoint list order (submarines in load
/// order, entities in creation order).
#[derive(Resource, Debug, Default, Clone)]
pub struct WayPoints(pub Vec<SpawnPoint>);

impl WayPoints {
    /// Collects the waypoints of the loaded submarines.
    pub fn build(records: &crate::World) -> Self {
        let mut out = Vec::new();
        for (sub, s) in records.submarines.iter().enumerate() {
            for e in &s.entities {
                if let crate::EntityKind::WayPoint(w) = &e.kind {
                    out.push(SpawnPoint {
                        id: e.id,
                        sub,
                        local: [e.rect.x as f32 + 8.0, e.rect.y as f32 - 8.0],
                        human: w.is_human_spawn(),
                        job: w.job.clone(),
                        id_card_tags: w.id_card_tags.clone(),
                        id_card_desc: w.id_card_desc.clone(),
                        tags: w.tags.clone(),
                    });
                }
            }
        }
        Self(out)
    }
}

/// Chooses crew spawn points (§7.1 steps 2–6) among `points` (one
/// submarine's waypoints in global order): returns an index into `points`
/// per member (`None` only without any waypoint). `jobs` are the members'
/// job identifiers in crew order; `point_job` resolves a point's job
/// (unknown jobs count as none).
pub fn select_crew_points(
    points: &[SpawnPoint],
    jobs: &[Option<String>],
    point_job: &dyn Fn(&SpawnPoint) -> Option<String>,
    unsynced: &mut impl GameRng,
    synced: &mut impl GameRng,
) -> Vec<Option<usize>> {
    let mut candidates: Vec<usize> = (0..points.len()).collect();
    shuffle(unsynced, &mut candidates);
    let point_jobs: Vec<Option<String>> = points.iter().map(point_job).collect();
    let same = |p: usize, job: &Option<String>| match (&point_jobs[p], job) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    };
    let humans: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&p| points[p].human)
        .collect();
    let mut unassigned = humans.clone();
    let mut out: Vec<Option<usize>> = vec![None; jobs.len()];
    for (i, job) in jobs.iter().enumerate() {
        if let Some(k) = unassigned.iter().position(|&p| same(p, job)) {
            out[i] = Some(unassigned.remove(k));
        }
    }
    for (i, job) in jobs.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        if let Some(&p) = humans.iter().find(|&&p| same(p, job)) {
            out[i] = Some(p);
            continue;
        }
        let jobless: Vec<usize> = humans
            .iter()
            .copied()
            .filter(|&p| point_jobs[p].is_none())
            .collect();
        if !jobless.is_empty() {
            let n = jobless.len() as i32;
            let k = range_i32(synced, 0, n).clamp(0, n - 1);
            out[i] = Some(jobless[k as usize]);
            continue;
        }
        let any: Vec<usize> = (0..points.len()).filter(|&p| points[p].human).collect();
        if !any.is_empty() {
            let n = any.len() as i32;
            let k = range_i32(synced, 0, n).clamp(0, n - 1);
            out[i] = Some(any[k as usize]);
            continue;
        }
        if !points.is_empty() {
            tracing::warn!("couldn't find a waypoint for crew member {i}");
            out[i] = Some(0);
        }
    }
    out
}

/// Sets the job vitality modifier of a character's health container
/// (`character-health.md` §4.1).
pub(crate) fn apply_vitality_modifier(world: &mut World, character: EntityId, m: Option<f32>) {
    let reg = world
        .get_resource::<AfflictionRegistry>()
        .map(|r| r.0.clone());
    let Some(mut healths) = world.get_resource_mut::<Healths>() else {
        return;
    };
    let Some(h) = healths.0.get_mut(&character) else {
        return;
    };
    h.job_vitality_modifier = m;
    let Some(reg) = reg else { return };
    h.max_vitality = h.compute_max_vitality(&reg);
    let max = h.max_vitality;
    if let Some(e) = entity_of(world, character)
        && let Some(mut ch) = world.get_mut::<crate::sim::characters::Character>(e)
    {
        ch.max_vitality = max;
    }
}

impl Simulation {
    /// Every waypoint (global list order).
    pub fn waypoints(&self) -> &[SpawnPoint] {
        self.world()
            .get_resource::<WayPoints>()
            .map_or(&[], |w| w.0.as_slice())
    }

    /// The world position of a spawn point (its submarine's current frame).
    pub fn spawn_point_position(&self, point: &SpawnPoint) -> [f32; 2] {
        let o = crate::sim::weapons::sub_origin(self.world(), point.sub);
        [o[0] + point.local[0], o[1] + point.local[1]]
    }

    /// Creates a new character info on the unsynced stream (§5).
    pub fn create_info(
        &mut self,
        characters: &CharacterPrefabs,
        species: &str,
        job: Option<(Arc<JobPrefab>, i32)>,
        name: &str,
    ) -> CharacterInfo {
        let content = self.crew_content();
        let pvp = self.world().resource::<Crew>().pvp;
        let prefab = characters.get(species);
        let specifier = prefab.is_some_and(|p| has_specifier_tags(&p.element));
        let looks = prefab
            .filter(|p| p.has_character_info)
            .and_then(|p| HeadLooks::read(&p.element));
        let species_id = prefab.map_or(species.to_owned(), |p| p.identifier.clone());
        let new = NewInfo {
            species: &species_id,
            has_specifier_tags: specifier,
            looks: looks.as_ref(),
            head: None,
            names: content.names(&species_id),
            traits: &content.traits,
            name,
            original_name: "",
            job: match job {
                Some((p, v)) => JobChoice::Prefab(p, v),
                None => JobChoice::Random(&content.jobs),
            },
            pvp,
        };
        let world = self.world_mut();
        let mut ids = world.resource::<Crew>().ids;
        let info = {
            let mut rng = world.resource_mut::<Unsynced>();
            CharacterInfo::create(new, &mut ids, &mut rng.0)
        };
        world.resource_mut::<Crew>().ids = ids;
        info
    }

    /// Spawns a character from an info at a world position (§6): the
    /// species from the info, inventory (seed = the name), the info
    /// attached. Job items are the caller's ([`Self::give_job_items`]).
    pub fn spawn_with_info(
        &mut self,
        characters: &CharacterPrefabs,
        info: CharacterInfo,
        position: [f32; 2],
    ) -> Result<EntityId, SpawnError> {
        let id = self.spawn_character(characters, &info.species, position)?;
        let seed = info.name.clone();
        self.set_character_info(id, info);
        self.create_character_inventory(characters, id, &seed);
        Ok(id)
    }

    /// Gives a character its job's items (§8) at spawn point `point`
    /// (`None` = no point): creation order depth-first, equip or put,
    /// ID cards initialised, children combined into their parents.
    pub fn give_job_items(&mut self, character: EntityId, point: Option<&SpawnPoint>) {
        let Some(info) = self.character_info(character).cloned() else {
            return;
        };
        let Some(job) = &info.job else { return };
        let Ok(variant) = usize::try_from(job.variant) else {
            return;
        };
        let Some(set) = job.prefab.item_sets.get(variant).cloned() else {
            return;
        };
        let team2 = info.team == Team::Team2;
        for (k, item) in set.items.iter().enumerate() {
            if item.parent.is_none() {
                for _ in 0..item.amount.max(0) {
                    self.create_job_item(character, &set, k, None, team2, point);
                }
            }
        }
        // Traitor guidelines for security officers: traitors are phase 5.
    }

    fn create_job_item(
        &mut self,
        character: EntityId,
        set: &abyssal_content::jobs::ItemSet,
        k: usize,
        parent: Option<EntityId>,
        team2: bool,
        point: Option<&SpawnPoint>,
    ) {
        let pvp = self.world().resource::<Crew>().pvp;
        let ji = &set.items[k];
        let Some(identifier) = ji.effective_identifier(team2, pvp) else {
            return;
        };
        let job_id = self
            .character_info(character)
            .and_then(|i| i.job.as_ref())
            .map(|j| j.identifier().to_owned())
            .unwrap_or_default();
        let Some(prefab) = self.world().resource::<InfoLibrary>().find(identifier) else {
            tracing::error!(
                "tried to spawn \"{job_id}\" with the item \"{identifier}\", matching item prefab not found"
            );
            return;
        };
        let Some(c) = entity_of(self.world(), character) else {
            return;
        };
        let sub = self
            .world()
            .get::<crate::sim::characters::Ragdoll>(c)
            .and_then(|r| r.sub);
        let at = crate::sim::effects::target_position(
            self.world(),
            crate::sim::effects::Target::Character(c),
        )
        .unwrap_or([0.0; 2]);
        let Some(e) = crate::sim::weapons::spawn::create_item(self.world_mut(), prefab, sub, at)
        else {
            return;
        };
        let Some(id) = game_id(self.world(), e) else {
            return;
        };
        // Wearable variant: one synced draw per wearable item, then the
        // job variant interplay (§8.1 step 5).
        let wearables: Vec<i32> = self
            .world()
            .resource::<InfoLibrary>()
            .wearables
            .get(prefab)
            .map(|w| w.iter().map(|w| w.variants).collect())
            .unwrap_or_default();
        for w in wearables {
            let rolled = range_i32(
                &mut self.world_mut().resource_mut::<SyncedRng>().0,
                1,
                w + 1,
            );
            let j = self
                .character_info(character)
                .and_then(|i| i.job.as_ref())
                .map_or(0, |j| j.variant);
            let _variant = if j > 0 && j <= w { j } else { rolled };
            if w > 0
                && j == 0
                && let Some(mut info) = self.world_mut().get_mut::<Info>(c)
                && let Some(job) = info.0.job.as_mut()
            {
                job.variant = rolled;
            }
        }
        // Put it in the inventory (`inventory.md` §6.10, §6.4); a failed
        // put leaves it loose.
        let placed = if ji.equip {
            self.equip_item(character, id)
        } else {
            self.put_in_character(character, id, None, None)
        };
        if !placed {
            tracing::warn!(
                "job item \"{identifier}\" did not fit into character {}",
                character.0
            );
        }
        // ID card.
        let card = self
            .world()
            .resource::<InfoLibrary>()
            .id_cards
            .get(prefab)
            .cloned()
            .flatten();
        if let Some(def) = card {
            self.world_mut()
                .entity_mut(e)
                .insert(IdCard::from_element(&def));
            init_card(self.world_mut(), e, c, point);
        }
        // Wi-Fi components of runtime items are not in the signal bus yet:
        // their team is a hook.
        if let Some(parent) = parent {
            self.combine_items(parent, id, None);
        }
        for (child, item) in set.items.iter().enumerate() {
            if item.parent == Some(k) {
                for _ in 0..item.amount.max(0) {
                    self.create_job_item(character, set, child, Some(id), team2, point);
                }
            }
        }
    }

    /// Adds a spawn point's ID card tags to the character's own cards
    /// (§9.2).
    pub fn give_id_card_tags(&mut self, character: EntityId, point: &SpawnPoint) {
        if let Some(c) = entity_of(self.world(), character) {
            add_spawn_point_tags(self.world_mut(), c, point);
        }
    }

    /// Makes a bought ID card its buyer's (`store.md` §5.7): job and access
    /// tags of a spawn point of its job in the main submarine. Items that
    /// are no ID cards are left alone.
    pub fn initialize_bought_card(&mut self, card: EntityId, owner: EntityId, main_sub: usize) {
        let world = self.world_mut();
        let (Some(e), Some(c)) = (entity_of(world, card), entity_of(world, owner)) else {
            return;
        };
        let def = world.get::<crate::sim::ItemRef>(e).and_then(|r| {
            let library = world.get_resource::<InfoLibrary>()?;
            library.id_cards.get(r.prefab)?.clone()
        });
        let Some(def) = def else { return };
        let points: Vec<SpawnPoint> = self
            .waypoints()
            .iter()
            .filter(|p| p.sub == main_sub)
            .cloned()
            .collect();
        let job = self
            .character_info(owner)
            .and_then(|i| Some(i.job.as_ref()?.identifier().to_owned()));
        let world = self.world_mut();
        let chosen = world.resource_scope(|world, mut unsynced: Mut<Unsynced>| {
            let mut synced = world.resource_mut::<SyncedRng>();
            let own = |p: &SpawnPoint| p.job.clone();
            select_crew_points(&points, &[job], &own, &mut unsynced.0, &mut synced.0)
        });
        let point = chosen.first().copied().flatten().map(|k| &points[k]);
        world.entity_mut(e).insert(IdCard::from_element(&def));
        init_card(world, e, c, point);
    }

    /// Initialises a spawned crew member (§10.4): job items at the point
    /// unless given before, every ID card unbound from submarines, spawn
    /// point tags, start items given.
    pub fn initialize_crew_member(&mut self, character: EntityId, point: Option<&SpawnPoint>) {
        let Some(c) = entity_of(self.world(), character) else {
            return;
        };
        let given = self
            .character_info(character)
            .is_some_and(|i| i.start_items_given);
        if !given {
            self.give_job_items(character, point);
            for card in cards_of(self.world(), c) {
                if let Some(mut k) = self.world_mut().get_mut::<IdCard>(card) {
                    k.submarine_specific_id = 0;
                }
            }
        }
        if let Some(p) = point {
            // The main-sub point and the spawn point are the same here.
            self.give_id_card_tags(character, p);
            self.give_id_card_tags(character, p);
        }
        if let Some(mut info) = self.world_mut().get_mut::<Info>(c) {
            info.0.start_items_given = true;
        }
    }

    /// The sub editor test mode's crew (§10): one info per `initialcount`
    /// of the jobs sorted by identifier, the main submarine and the subs
    /// linked to it on `Team1`, spawn points chosen by §7.1, each member
    /// spawned and initialised. Returns the crew in crew order (the first
    /// is the one the player controls: the captain in vanilla).
    pub fn spawn_test_crew(
        &mut self,
        characters: &CharacterPrefabs,
        main_sub: usize,
    ) -> Vec<EntityId> {
        let content = self.crew_content();
        let crew = {
            let mut rng = self.world_mut().resource_mut::<Unsynced>();
            content.jobs.test_mode_crew(&mut rng.0)
        };
        let mut infos: Vec<CharacterInfo> = crew
            .into_iter()
            .map(|(job, variant)| self.create_info(characters, "human", Some((job, variant)), ""))
            .collect();
        {
            let mut access = self.world_mut().resource_mut::<SubAccess>();
            for (i, s) in access.0.iter_mut().enumerate() {
                if i == main_sub || s.parent == Some(main_sub) {
                    s.team = Team::Team1;
                }
            }
        }
        let points: Vec<SpawnPoint> = self
            .waypoints()
            .iter()
            .filter(|p| p.sub == main_sub)
            .cloned()
            .collect();
        let jobs: Vec<Option<String>> = infos
            .iter()
            .map(|i| i.job.as_ref().map(|j| j.identifier().to_owned()))
            .collect();
        let point_job = |p: &SpawnPoint| -> Option<String> {
            let id = p.job.as_ref()?;
            match content.jobs.get(id) {
                Some(j) => Some(j.identifier.clone()),
                None => {
                    tracing::error!(
                        "spawn point {}: couldn't find a job prefab \"{id}\"",
                        p.id.0
                    );
                    None
                }
            }
        };
        let chosen = {
            let world = self.world_mut();
            world.resource_scope(|world, mut unsynced: Mut<Unsynced>| {
                let mut synced = world.resource_mut::<SyncedRng>();
                select_crew_points(&points, &jobs, &point_job, &mut unsynced.0, &mut synced.0)
            })
        };
        let mut out = Vec::new();
        for (i, info) in infos.iter_mut().enumerate() {
            info.team = Team::Team1;
            let point = chosen[i].and_then(|k| points.get(k));
            let at = point.map_or_else(
                || crate::sim::weapons::sub_origin(self.world(), main_sub),
                |p| self.spawn_point_position(p),
            );
            match self.spawn_with_info(characters, info.clone(), at) {
                Ok(id) => {
                    self.initialize_crew_member(id, point);
                    out.push(id);
                }
                Err(e) => tracing::warn!("cannot spawn crew member {}: {e}", info.name),
            }
        }
        out
    }

    /// The console's `spawn human` (§10.5): a human with a random job,
    /// its job items and start items given.
    pub fn spawn_human(
        &mut self,
        characters: &CharacterPrefabs,
        position: [f32; 2],
    ) -> Result<EntityId, SpawnError> {
        let info = self.create_info(characters, "human", None, "");
        let id = self.spawn_with_info(characters, info, position)?;
        self.give_job_items(id, None);
        if let Some(c) = entity_of(self.world(), id)
            && let Some(mut info) = self.world_mut().get_mut::<Info>(c)
        {
            info.0.start_items_given = true;
        }
        Ok(id)
    }
}
