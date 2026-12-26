// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Crew spawning: spawn points, job items, spawning a character from an
//! info, the sub editor test-mode crew and the console `spawn human`.
//! Rules: docs/specs/character-info.md §6, §7, §8, §10.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::appearance::HeadLooks;
use abyssal_content::jobs::info::{JobChoice, NewInfo, has_specifier_tags};
use abyssal_content::jobs::{CharacterInfo, InfoIdCounter, JobPrefab, Team};
use abyssal_core::random::{GameRng, random_index, range_i32, shuffle};
use bevy_ecs::prelude::{Mut, Resource, World};

use super::idcard::{IdCard, add_spawn_point_tags, cards_of, init_card};
use super::{Crew, Info, InfoLibrary, SubAccess, SyncedRng, entity_of, game_id};
use crate::EntityId;
use crate::sim::characters::SpawnError;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::{Simulation, Unsynced};

/// Somebody of a crew that has just appeared.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrival {
    /// The character.
    pub id: EntityId,
    /// Their spawn point in the submarine they belong to.
    pub home: Option<SpawnPoint>,
}

/// Whose crew appears where.
#[derive(Debug, Clone, Copy)]
pub struct Muster<'a> {
    /// Their team.
    pub team: Team,
    /// The submarine they belong to; `None`: they live where they appear.
    pub home: Option<usize>,
    /// Where they appear if there are no `places`.
    pub sub: usize,
    /// The spawn points they appear at (in an outpost).
    pub places: &'a [SpawnPoint],
}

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

/// Creates a new character info on the unsynced stream (§5).
pub(crate) fn new_info(
    world: &mut World,
    characters: &CharacterPrefabs,
    species: &str,
    job: Option<(Arc<JobPrefab>, i32)>,
    name: &str,
) -> CharacterInfo {
    let content = world.resource::<Crew>().content.clone();
    let pvp = world.resource::<Crew>().pvp;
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
    let mut ids = world.resource::<Crew>().ids;
    let info = {
        let mut rng = world.resource_mut::<Unsynced>();
        CharacterInfo::create(new, &mut ids, &mut rng.0)
    };
    world.resource_mut::<Crew>().ids = ids;
    info
}

/// The info of a creature that has one and was given none (`character-params.md` §4.4 step 7): a husk that has
/// not been anybody looks like one of those it could have been. It is on nobody's side.
pub(crate) fn own_info(
    world: &mut World,
    characters: &CharacterPrefabs,
    id: EntityId,
    species: &str,
) {
    let Some(prefab) = characters.get(species).filter(|p| p.has_character_info) else {
        return;
    };
    let Some(e) = entity_of(world, id) else {
        return;
    };
    if !world.contains_resource::<Crew>() || world.get::<Info>(e).is_some() {
        return;
    }
    let of = prefab.non_husked.as_deref().unwrap_or(&prefab.identifier);
    let mut info = new_info(world, characters, of, None, "");
    info.team = Team::None;
    let modifier = info.job.as_ref().map(|j| j.prefab.vitality_modifier);
    world.entity_mut(e).insert(Info(info));
    apply_vitality_modifier(world, id, modifier);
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
        new_info(self.world_mut(), characters, species, job, name)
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
        // In a duel the radios of the two teams do not hear each other.
        if pvp && let Some(info) = self.character_info(character) {
            let team = info.team;
            self.set_radio_team(id, team);
        }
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
        let job = self
            .character_info(owner)
            .and_then(|i| Some(i.job.as_ref()?.identifier().to_owned()));
        let point = self.crew_point(main_sub, job);
        let point = point.as_ref();
        let world = self.world_mut();
        world.entity_mut(e).insert(IdCard::from_element(&def));
        init_card(world, e, c, point);
    }

    /// A place in a submarine for one more of the crew with this job (§7.1).
    pub fn crew_point(&mut self, sub: usize, job: Option<String>) -> Option<SpawnPoint> {
        let all = self.waypoints().iter();
        let points: Vec<SpawnPoint> = all.filter(|p| p.sub == sub).cloned().collect();
        let world = self.world_mut();
        let chosen = world.resource_scope(|world, mut unsynced: Mut<Unsynced>| {
            let mut synced = world.resource_mut::<SyncedRng>();
            let own = |p: &SpawnPoint| p.job.clone();
            select_crew_points(&points, &[job], &own, &mut unsynced.0, &mut synced.0)
        });
        chosen.first().copied().flatten().map(|k| points[k].clone())
    }

    /// Initialises a spawned crew member (§10.4): job items at the point
    /// unless given before, every ID card unbound from submarines, spawn
    /// point tags, start items given.
    pub fn initialize_crew_member(&mut self, character: EntityId, point: Option<&SpawnPoint>) {
        self.equip_crew_member(character, point, point);
    }

    /// The same for somebody who appears at `point` but belongs to `home`: their belongings are
    /// those of the home spawn point, their card opens the doors of both.
    fn equip_crew_member(
        &mut self,
        character: EntityId,
        home: Option<&SpawnPoint>,
        point: Option<&SpawnPoint>,
    ) {
        let Some(c) = entity_of(self.world(), character) else {
            return;
        };
        let given = self
            .character_info(character)
            .is_some_and(|i| i.start_items_given);
        if !given {
            self.give_job_items(character, home);
            for card in cards_of(self.world(), c) {
                if let Some(mut k) = self.world_mut().get_mut::<IdCard>(card) {
                    k.submarine_specific_id = 0;
                }
            }
        }
        for p in [home, point].into_iter().flatten() {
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
        let infos: Vec<CharacterInfo> = crew
            .into_iter()
            .map(|(job, variant)| self.create_info(characters, "human", Some((job, variant)), ""))
            .collect();
        self.spawn_crew(characters, infos, main_sub, main_sub)
            .into_iter()
            .flatten()
            .collect()
    }

    /// The counter of the numbers new infos get.
    pub fn info_ids(&self) -> InfoIdCounter {
        self.world().resource::<Crew>().ids
    }

    /// Goes on counting from here.
    pub fn set_info_ids(&mut self, ids: InfoIdCounter) {
        self.world_mut().resource_mut::<Crew>().ids = ids;
    }

    /// Spawns a crew on `Team1` and gives everybody their belongings: the main submarine and the
    /// subs linked to it join the team, and the spawn points are chosen by §7.1. They appear in
    /// `sub`: the main submarine, or the shuttle that brings them back (`net-respawn.md` §4). One
    /// entry per info, `None` if it could not be spawned.
    pub fn spawn_crew(
        &mut self,
        characters: &CharacterPrefabs,
        infos: Vec<CharacterInfo>,
        main_sub: usize,
        sub: usize,
    ) -> Vec<Option<EntityId>> {
        {
            self.spawn_crew_at(characters, infos, main_sub, sub, &[])
                .into_iter()
        }
        .map(|a| a.map(|a| a.id))
        .collect()
    }

    /// Tags every ID card gets from now on with those of its owner's spawn
    /// point.
    pub fn set_card_tags(&mut self, tags: Vec<String>) {
        self.world_mut().resource_mut::<Crew>().card_tags = tags;
    }

    /// A crew's submarine and those linked to it are its team's. A client,
    /// which creates no crew, has to say so itself.
    pub fn claim_submarines(&mut self, home: usize, team: Team) {
        let mut access = self.world_mut().resource_mut::<SubAccess>();
        for (i, s) in access.0.iter_mut().enumerate() {
            if i == home || s.parent == Some(home) {
                s.team = team;
            }
        }
    }

    /// [`Simulation::spawn_crew`], but the crew appears at `places` if there
    /// are any (in an outpost); their belongings are those of their points in
    /// the submarine.
    pub fn spawn_crew_at(
        &mut self,
        characters: &CharacterPrefabs,
        infos: Vec<CharacterInfo>,
        main_sub: usize,
        sub: usize,
        places: &[SpawnPoint],
    ) -> Vec<Option<Arrival>> {
        let muster = Muster {
            team: Team::Team1,
            home: Some(main_sub),
            sub,
            places,
        };
        self.muster(characters, infos, &muster)
    }

    /// The spawn points for people of a crew that begins in an outpost, in their order: each one
    /// for their job, else one for nobody's, else any (`net-pvp.md` §2.2).
    pub fn draw_places(&mut self, infos: &[CharacterInfo], from: &[SpawnPoint]) -> Vec<SpawnPoint> {
        if from.is_empty() {
            return Vec::new();
        }
        let mut unsynced = self.world_mut().resource_mut::<Unsynced>();
        infos
            .iter()
            .filter_map(|info| {
                let job = info.job.as_ref().map(|j| j.identifier());
                let of = |f: &dyn Fn(Option<&str>) -> bool| -> Vec<&SpawnPoint> {
                    from.iter().filter(|p| f(p.job.as_deref())).collect()
                };
                let own = |p: Option<&str>| {
                    p.is_some_and(|p| job.is_some_and(|j| j.eq_ignore_ascii_case(p)))
                };
                let list = [of(&own), of(&|p| p.is_none()), of(&|_| true)]
                    .into_iter()
                    .find(|l| !l.is_empty())?;
                let i = random_index(&mut unsynced.0, list.len())?;
                Some(list[i].clone())
            })
            .collect()
    }

    /// Spawns a crew and gives everybody their belongings: those of their spawn point at home, else
    /// of the place where they appear. The submarines of their home join the team.
    pub fn muster(
        &mut self,
        characters: &CharacterPrefabs,
        mut infos: Vec<CharacterInfo>,
        muster: &Muster<'_>,
    ) -> Vec<Option<Arrival>> {
        let Muster {
            team,
            home,
            sub,
            places,
        } = *muster;
        let content = self.crew_content();
        if let Some(home) = home {
            self.claim_submarines(home, team);
        }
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
        let mut choose = |of: usize| -> Vec<Option<SpawnPoint>> {
            let all = self.waypoints().iter();
            let points: Vec<SpawnPoint> = all.filter(|p| p.sub == of).cloned().collect();
            let chosen = self
                .world_mut()
                .resource_scope(|world, mut unsynced: Mut<Unsynced>| {
                    let mut synced = world.resource_mut::<SyncedRng>();
                    select_crew_points(&points, &jobs, &point_job, &mut unsynced.0, &mut synced.0)
                });
            chosen
                .into_iter()
                .map(|k| k.and_then(|k| points.get(k)).cloned())
                .collect()
        };
        let aboard = if home.is_none() && !places.is_empty() {
            Vec::new()
        } else {
            choose(sub)
        };
        let homes = match home {
            Some(home) if home != sub => choose(home),
            _ => aboard.clone(),
        };
        let mut places = places.to_vec();
        if !places.is_empty() {
            // As many as there are people: too many go, too few serve twice.
            let mut unsynced = self.world_mut().resource_mut::<Unsynced>();
            while places.len() != infos.len() {
                let i = range_i32(&mut unsynced.0, 0, places.len() as i32) as usize;
                if places.len() > infos.len() {
                    places.remove(i);
                } else {
                    places.push(places[i].clone());
                }
                if places.is_empty() {
                    break;
                }
            }
        }
        let mut out = Vec::new();
        for (i, info) in infos.iter_mut().enumerate() {
            info.team = team;
            // Who has no submarine lives at the place.
            let lodging = places.get(i).filter(|_| home.is_none());
            let point = lodging.or_else(|| aboard.get(i).and_then(Option::as_ref));
            let home = lodging.or_else(|| homes.get(i).and_then(Option::as_ref));
            let at = places.get(i).or(point).map_or_else(
                || crate::sim::weapons::sub_origin(self.world(), sub),
                |p| self.spawn_point_position(p),
            );
            match self.spawn_with_info(characters, info.clone(), at) {
                Ok(id) => {
                    self.equip_crew_member(id, home, point);
                    out.push(Some(Arrival {
                        id,
                        home: home.cloned(),
                    }));
                }
                Err(e) => {
                    tracing::warn!("cannot spawn crew member {}: {e}", info.name);
                    out.push(None);
                }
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
