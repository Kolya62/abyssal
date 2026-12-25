// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What mission mode adds to a lobby round: the draw of the mission, the places it is between, and
//! what it wants of the level.
//!
//! Rules: `docs/specs/net-missions.md` §2, §3; `docs/specs/random.md` §6.2 (dummy locations).

use std::sync::Arc;

use abyssal_content::events::actions::TeamId;
use abyssal_content::jobs::Team;
use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_core::random::{GameRng, MtRandom, random_index, string_to_int, weighted_index};
use abyssal_sim::outpost::GeneratedOutpost;
use abyssal_sim::sim::info::SpawnPoint;
use abyssal_sim::{Simulation, World};

use super::{
    BuiltRound, RoundContent, RoundLevel, data, level_location, npcs, outpost_crew_points,
};
use crate::flow::BuildError;
use crate::level;
use crate::map::content::{FactionSpec, LocationTypeDef};
use crate::map::missions::Mission;
use crate::map::names::{StoreTexts, display_name, random_name};
use crate::map::rules::random_faction;
use crate::map::{CampaignMap, LevelData, Location};
use crate::missions::encounter::{self, Loaded};
use crate::missions::{self, playable};

/// The identifier of mission mode.
pub const MISSION: &str = "mission";
/// The setting that stands for every mission type.
pub const ALL_TYPES: &str = "all";
/// The mode is played with the missions the lobby names: mission mode, or two teams.
#[must_use]
pub fn has_missions(mode: &str) -> bool {
    mode.eq_ignore_ascii_case(MISSION) || mode.eq_ignore_ascii_case(super::duel::PVP)
}

/// The types nobody can choose.
const HIDDEN_TYPES: [&str; 2] = ["goto", "end"];
/// The location type that stands for every one with an outpost (`Tags.AnyOutpost`).
const ANY_OUTPOST: &str = "anyoutpost";

/// Stands for an outpost that is put together for the round.
pub const GENERATED_OUTPOST: &str = "procedurallygenerated";

/// A mission type a lobby can choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectableType {
    /// The type.
    pub identifier: String,
    /// It has missions for one crew.
    pub coop: bool,
    /// It has missions for two teams.
    pub pvp: bool,
}

/// The mission types a lobby can choose, by name.
#[must_use]
pub fn selectable_types(content: &RoundContent) -> Vec<SelectableType> {
    let mut types: Vec<SelectableType> = Vec::new();
    for p in &content.map.missions.prefabs {
        let hidden = { HIDDEN_TYPES.iter() }.any(|h| p.mission_type.eq_ignore_ascii_case(h));
        if p.commonness <= 0 || p.campaign_only || p.singleplayer_only || hidden {
            continue;
        }
        let same = |t: &SelectableType| t.identifier.eq_ignore_ascii_case(&p.mission_type);
        let at = types.iter().position(same).unwrap_or_else(|| {
            types.push(SelectableType {
                identifier: p.mission_type.clone(),
                coop: false,
                pvp: false,
            });
            types.len() - 1
        });
        types[at].coop |= playable(p);
        types[at].pvp |= p.class == Some(MissionClass::Combat);
    }
    types.sort_by(|a, b| a.identifier.cmp(&b.identifier));
    types
}

/// Every mission of these types is played without submarines: what is for submarines (every one of
/// the vanilla perks) can neither be chosen nor costs anything.
#[must_use]
pub fn never_with_submarines(content: &RoundContent, types: &[String], pvp: bool) -> bool {
    let named = |p: &MissionPrefab| {
        { types.iter() }
            .any(|t| t.eq_ignore_ascii_case(ALL_TYPES) || t.eq_ignore_ascii_case(&p.mission_type))
    };
    let ours = |p: &&Arc<MissionPrefab>| (p.class == Some(MissionClass::Combat)) == pvp && named(p);
    let mut missions = content.map.missions.prefabs.iter().filter(ours);
    missions.all(|p| !p.level.load_submarines)
}

/// The names of the outposts a lobby can choose for the missions of these types; one of them is
/// [`GENERATED_OUTPOST`] if the usual ones do as well.
#[must_use]
pub fn selectable_outposts(content: &RoundContent, types: &[String], pvp: bool) -> Vec<String> {
    let wanted = |p: &&Arc<MissionPrefab>| {
        !p.singleplayer_only && (p.class == Some(MissionClass::Combat)) == pvp && { types.iter() }
            .any(|t| t.eq_ignore_ascii_case(&p.mission_type))
    };
    let (mut tags, mut generated) = (Vec::new(), false);
    for p in content.map.missions.prefabs.iter().filter(wanted) {
        let tag = p.level.outpost_selection_tag.as_str();
        generated |=
            p.level.outpost_selection_generated || tag.eq_ignore_ascii_case(GENERATED_OUTPOST);
        if !tag.is_empty() {
            tags.push(tag);
        }
    }
    let mut names: Vec<String> = Vec::new();
    for o in &content.outposts.outposts {
        if tags.iter().any(|t| o.has_tag(t)) && !names.contains(&o.name) {
            names.push(o.name.clone());
        }
    }
    if generated {
        names.push(GENERATED_OUTPOST.to_owned());
    }
    names
}

/// Draws the mission of a round (§2): one of the `types` that suits the difficulty, or if there is
/// none, any of the types. The level seed decides.
#[must_use]
pub fn draw_mission(
    content: &RoundContent,
    types: &[String],
    level_seed: &str,
    difficulty: f32,
    pvp: bool,
) -> Option<Arc<MissionPrefab>> {
    let playable = |p: &MissionPrefab| match p.class {
        Some(MissionClass::Combat) => pvp,
        _ => !pvp && playable(p),
    };
    let all = &content.map.missions.prefabs;
    let of = |p: &MissionPrefab, ty: &str| p.mission_type.eq_ignore_ascii_case(ty.trim());
    // A type nobody can play in this mode does not count.
    let types: Vec<&String> = types
        .iter()
        .filter(|t| {
            all.iter()
                .any(|p| !p.campaign_only && playable(p) && of(p, t))
        })
        .collect();
    let mut allowed: Vec<&Arc<MissionPrefab>> = all
        .iter()
        .filter(|p| types.iter().any(|t| of(p, t)) && playable(p))
        .filter(|p| !p.campaign_only && !p.singleplayer_only)
        .collect();
    allowed.sort_by_key(|p| p.numeric_id);
    let pick = |list: &[&Arc<MissionPrefab>]| {
        let mut rng = MtRandom::new(string_to_int(level_seed)).ok()?;
        let weights: Vec<f32> = list.iter().map(|p| p.commonness as f32).collect();
        weighted_index(&mut rng, &weights).map(|i| Arc::clone(list[i]))
    };
    let suitable: Vec<_> = { allowed.iter().copied() }
        .filter(|p| p.allows_difficulty(difficulty))
        .collect();
    pick(&suitable).or_else(|| {
        tracing::warn!("no mission of the types {types:?} suits the difficulty {difficulty}");
        pick(&allowed)
    })
}

/// Two places that exist only for a lobby round (`random.md` §6.2). `forced`: both are of this type,
/// and their factions are not drawn.
pub(super) fn places(
    content: &RoundContent,
    seed: &str,
    forced: Option<&LocationTypeDef>,
    factions: bool,
) -> Result<[Location; 2], BuildError> {
    let map = &content.map;
    let types: Vec<usize> = map
        .types_by_numeric_id()
        .into_iter()
        .filter(|&i| {
            let t = &map.location_types[i];
            t.has_outpost && t.allow_in_random_levels
        })
        .collect();
    if types.is_empty() && forced.is_none() {
        return Err(data("no location type can appear in random levels"));
    }
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let mut rng = MtRandom::new(string_to_int(seed)).map_err(data)?;
    let mut place = || {
        // A map position nobody looks at.
        let position = [rng.next_double(), rng.next_double()].map(|v| (v * 10_000.0) as f32);
        let ty = match forced {
            Some(ty) => ty,
            None => {
                let pick = rng.next_int() as usize % types.len();
                &map.location_types[types[pick]]
            }
        };
        let name = random_name(ty, &mut rng, &[], &[], &texts);
        let mut place = Location::new(&ty.identifier, position);
        place.display_name = display_name(
            Some(ty),
            &name.name_identifier,
            name.raw_name.as_deref(),
            name.format_index.unwrap_or(-1),
            &texts,
        );
        place.name_identifier = name.name_identifier;
        place.raw_name = name.raw_name;
        place
    };
    let mut places = [place(), place()];
    if factions {
        for place in &mut places {
            place.faction = random_faction(map, &mut rng, false);
            place.secondary_faction = random_faction(map, &mut rng, true);
        }
    }
    Ok(places)
}

/// How many targets every salvage mission has and how many kinds every mineral mission wants (0 for
/// others): a client has to know that to read what the server tells of them.
pub fn target_counts(
    content: &RoundContent,
    prefabs: &[Arc<MissionPrefab>],
) -> Result<Vec<usize>, BuildError> {
    let [first, _] = places(content, "", None, false)?;
    Ok({ prefabs.iter() }
        .map(|p| match p.class {
            Some(MissionClass::Salvage) => {
                missions::salvage::targets(p, &first.name_identifier).len()
            }
            Some(MissionClass::Mineral) => missions::mineral::wanted(p).len(),
            _ => 0,
        })
        .collect())
}

/// The missions of a lobby round and what they make of it.
#[derive(Debug, Clone)]
pub(super) struct Plan {
    missions: Vec<Mission>,
    /// The places the missions name in their texts. They are not the ends of the level when the
    /// mission takes place at an outpost.
    between: Arc<CampaignMap>,
    /// The ends of the level.
    pub ends: [Location; 2],
    /// The level is an outpost's.
    pub outpost: bool,
}

/// The location type an outpost mission takes place at (§3.1).
fn outpost_type<'a>(
    content: &'a RoundContent,
    prefab: &MissionPrefab,
    level_seed: &str,
) -> Result<&'a LocationTypeDef, BuildError> {
    let map = &content.map;
    let wanted = |t: &LocationTypeDef| {
        prefab.allowed_locations.iter().any(|a| {
            a.eq_ignore_ascii_case(&t.identifier)
                || (a.eq_ignore_ascii_case(ANY_OUTPOST) && t.has_outpost)
        })
    };
    let types: Vec<usize> = map
        .types_by_numeric_id()
        .into_iter()
        .filter(|&i| map.location_types[i].allow_in_random_levels)
        .filter(|&i| wanted(&map.location_types[i]))
        .collect();
    let mut rng = MtRandom::new(string_to_int(level_seed)).map_err(data)?;
    random_index(&mut rng, types.len())
        .map(|i| &map.location_types[types[i]])
        .ok_or_else(|| {
            data(format!(
                "no location type suits the mission \"{}\"",
                prefab.identifier
            ))
        })
}

impl Plan {
    /// Plans a round of the game mode `mode`.
    pub fn new(
        content: &RoundContent,
        mode: &str,
        prefabs: &[Arc<MissionPrefab>],
        level_seed: &str,
    ) -> Result<Self, BuildError> {
        let map = |places: &[Location; 2]| Arc::new(CampaignMap::of_places(places.to_vec()));
        if !has_missions(mode) {
            let ends = places(content, level_seed, None, true)?;
            return Ok(Self {
                missions: Vec::new(),
                between: map(&ends),
                ends,
                outpost: false,
            });
        }
        // Matches original behaviour: the missions are made before the level has a seed, so their
        // places come from an empty one.
        let between = places(content, "", None, false)?;
        let mut ends = between.clone();
        let at_an_outpost = |p: &&Arc<MissionPrefab>| {
            !p.allowed_locations.is_empty() && p.allowed_connections.is_empty()
        };
        let local = prefabs.iter().find(at_an_outpost);
        if let Some(prefab) = local {
            let ty = outpost_type(content, prefab, level_seed)?;
            ends = places(content, level_seed, Some(ty), false)?;
            let known = |f: &str| content.map.faction(f).map(|f| f.identifier.clone());
            let named = |spec: &FactionSpec| match spec {
                FactionSpec::Named(f) => known(f),
                _ => None,
            };
            let required = known(&prefab.required_location_faction);
            for place in &mut ends {
                if required.is_some() {
                    place.faction.clone_from(&required);
                } else {
                    place.faction = named(&ty.faction);
                    place.secondary_faction = named(&ty.secondary_faction);
                }
            }
        }
        Ok(Self {
            missions: { prefabs.iter().enumerate() }
                .map(|(i, p)| Mission {
                    in_round: true,
                    round_slot: Some(i),
                    ..Mission::new(p, [0, 1])
                })
                .collect(),
            between: map(&between),
            ends,
            outpost: local.is_some(),
        })
    }

    /// The missions.
    pub fn missions(&self) -> impl Iterator<Item = Mission> {
        self.missions.iter().cloned()
    }

    /// What the missions are.
    pub fn prefabs(&self) -> impl Iterator<Item = &MissionPrefab> {
        self.missions.iter().map(|m| &*m.prefab)
    }

    /// The round has missions.
    pub fn has_missions(&self) -> bool {
        !self.missions.is_empty()
    }

    fn any(&self, f: impl Fn(&MissionPrefab) -> bool) -> bool {
        self.missions.iter().any(|m| f(&m.prefab))
    }

    /// Changes the level's data for the missions (`AdjustLevelData`).
    pub fn adjust(&self, data: &mut level::LevelData) {
        if self.any(|p| p.class == Some(MissionClass::Beacon)) {
            data.has_beacon_station = true;
            data.is_beacon_active = false;
        }
    }

    /// Loads the submarines that come with the missions, before the level (`missions.md` §7.9).
    pub fn load_encounters(
        &self,
        content: &RoundContent,
        data: &level::LevelData,
        world: &mut World,
    ) -> Vec<Option<Loaded>> {
        if !self.has_missions() {
            return Vec::new();
        }
        let data = LevelData::of_generation(data);
        let between = &self.between;
        encounter::load(
            content,
            &self.missions,
            between,
            Some(&data),
            Some(1),
            world,
        )
    }

    /// Writes what the missions want of the level into the request.
    pub fn request(&self, content: &RoundContent, input: &mut super::level::LevelInput<'_>) {
        let own = LevelData::of_generation(input.data);
        let place = |i: usize| level_location(content, &self.ends[i], &own);
        (input.start, input.end) = (Some(place(0)), Some(place(1)));
        if !self.has_missions() {
            return;
        }
        (input.wrecks, input.beacon) =
            missions::level_requests(content, &self.missions, Some(&own));
        input.requires_cave = self.any(|p| p.level.require_cave);
        input.requires_ruin = self.any(|p| p.level.require_ruin);
        let params = |m: &Mission| {
            let l = &m.prefab.level;
            let own = &l.force_outpost_params_mission_mode;
            let id = if own.is_empty() {
                &l.force_outpost_params
            } else {
                own
            };
            (!id.is_empty()).then(|| id.clone())
        };
        input.forced_outpost_params = { self.missions.iter().find_map(params) }
            .filter(|p| content.outposts.params_by_id(p).is_some());
        let ty = content.map.location_type(&self.ends[0].location_type);
        input.dock = self.outpost && !ty.is_some_and(|t| t.refuse_docking);
    }

    /// Whose the outposts are, and what a crew that owns one may do there.
    pub fn assign_outposts(
        &self,
        content: &RoundContent,
        sim: &mut Simulation,
        level: &RoundLevel,
    ) {
        let ends = [level.start_outpost, level.end_outpost];
        for (place, sub) in self.ends.iter().zip(ends) {
            let ty = content.map.location_type(&place.location_type);
            if let (Some(sub), Some(ty)) = (sub, ty) {
                sim.set_outpost_team(sub, ty.outpost_team.into());
            }
        }
        let forced =
            { self.missions.iter() }.find_map(|m| m.prefab.level.force_outpost_team_mission_mode);
        let (Some(sub), Some(team), true) = (level.start_outpost, forced, self.outpost) else {
            return;
        };
        let team = match team {
            TeamId::None => Team::None,
            TeamId::Team1 => Team::Team1,
            TeamId::Team2 => Team::Team2,
            TeamId::FriendlyNpc => Team::FriendlyNpc,
        };
        sim.set_outpost_team(sub, team);
        if team == Team::Team1 {
            sim.hand_over_outpost(sub, &content.prefabs);
        }
    }

    /// Gives the round its missions' places, which the texts and the missions themselves read.
    pub fn settle(&self, round: &mut BuiltRound, data: &level::LevelData) {
        round.campaign.between = Some(Arc::clone(&self.between));
        round.campaign.level = crate::campaign::transition::LoadedLevel {
            data: Some(LevelData::of_generation(data)),
            start: Some(0),
            end: Some(1),
            has_start_outpost: round.level.start_outpost.is_some(),
            has_end_outpost: round.level.end_outpost.is_some(),
        };
        round.campaign.end_biome = round.level.end_biome;
    }

    /// Starts the missions on a server.
    pub fn start(
        &self,
        content: &RoundContent,
        round: &mut BuiltRound,
        encounters: &[Option<Loaded>],
        crew_size: [i32; 2],
    ) {
        if !self.has_missions() {
            return;
        }
        let tags = { self.missions.iter() }
            .flat_map(|m| m.prefab.level.id_card_tags_mission_mode.iter().cloned())
            .collect();
        round.sim.set_card_tags(tags);
        let list = self.missions.clone();
        missions::start_with(
            &mut round.view(),
            content,
            list,
            encounters,
            Some(crew_size),
        );
        let objects = missions::take_level_objects(&mut round.campaign.missions);
        round.level.keep_objects(objects);
    }

    /// The people of an outpost level.
    pub fn spawn_npcs(&self, content: &RoundContent, round: &mut BuiltRound, level_seed: &str) {
        if !self.outpost || self.any(|p| !p.level.allow_outpost_npcs) {
            return;
        }
        let mut place = self.ends[0].clone();
        let forced = { self.missions.iter() }
            .map(|m| m.prefab.level.force_outpost_faction_mission_mode.as_str())
            .rfind(|f| content.map.faction(f).is_some());
        if let Some(f) = forced {
            place.faction = Some(f.to_owned());
        }
        let mut ids = round.sim.info_ids();
        for outpost in round.level.generated_outposts.clone() {
            let report = npcs::spawn_outpost_npcs(
                content,
                &mut round.sim,
                &round.records,
                &outpost,
                level_seed,
                &mut place,
                &mut ids,
                false,
            );
            round.info.issues.extend(report.issues);
            round.info.npcs.extend(report.spawned);
        }
        round.sim.set_info_ids(ids);
    }

    /// Where the crew begins when it does not begin aboard (`ShouldSpawnCrewInsideOutpost`).
    pub fn crew_points(
        &self,
        content: &RoundContent,
        sim: &Simulation,
        records: &World,
        level: &RoundLevel,
        main: usize,
    ) -> Vec<SpawnPoint> {
        let inside = |o: &&GeneratedOutpost| {
            let params = content.outposts.params_by_id(&o.params);
            params.is_some_and(|p| p.spawn_crew_inside_outpost)
                && sim.connected_submarines(o.submarine).contains(&main)
        };
        if !self.outpost || self.any(|p| p.level.force_team_spawn_inside_sub[0]) {
            return Vec::new();
        }
        { level.start_outpost_record().filter(inside) }
            .map(|o| outpost_crew_points(sim, records, o))
            .unwrap_or_default()
    }
}
