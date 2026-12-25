// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions during a round: starting them with their cargo, monsters and
//! passengers, their update, state changes with messages and trigger
//! events, how they end, and what the result brings.
//!
//! Rules: `docs/specs/missions.md` §5.2 (the round's list), §6, §7, §9.3,
//! §9.4, §9.5.
//!
//! Which missions exist and are offered is `crate::map::missions`. While a
//! round runs, [`RoundMissions`] owns its missions; the copies in the
//! locations' lists get the state back after every change ([`sync`]).
//!
//! Combat missions are only for the mode `pvp` ([`combat`]). A class nobody
//! knows runs as [`Runtime::Later`]: such a mission starts, does nothing, is
//! neither completed nor failed by itself and stays available.

pub mod beacon;
pub mod cargo;
pub mod combat;
mod elements;
pub mod eliminate;
pub mod encounter;
pub mod end;
pub mod escort;
pub mod mineral;
pub mod monster;
pub mod nest;
pub mod outpost;
pub mod people;
pub mod place;
pub mod positions;
pub mod result;
pub mod salvage;
pub mod scan;
pub mod served;
pub mod texts;
pub mod told;

use abyssal_content::missions::{CompletionCondition, MissionClass, MissionPrefab};
use abyssal_content::talents::program::Trigger;
use abyssal_core::random::range_f32;
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::missions::{MissionMarker, MissionStand, MissionTarget};
use abyssal_sim::{EntityId, Simulation};

use crate::campaign::TransitionKind;
use crate::campaign::round_state::{BoxIcon, NoticeBox, RoundNotice, drain_events, exit_input};
use crate::map::LevelType;
use crate::map::missions::Mission;
use crate::round::{RoundContent, RoundView};
use beacon::Beacon;
use cargo::Cargo;
use combat::Combat;
use eliminate::Eliminate;
use encounter::Encounter;
use end::End;
use escort::Escort;
use mineral::Mineral;
use monster::Monster;
use nest::Nest;
use outpost::Outpost;
use place::Place;
use salvage::Salvage;
use scan::Scan;
use texts::Reward;

pub use told::last_id;

/// The running part of a mission, by class.
#[derive(Debug, Clone)]
pub enum Runtime {
    /// Cargo (§7.3).
    Cargo(Cargo),
    /// Monsters (§7.2).
    Monster(Box<Monster>),
    /// Passengers (§7.8).
    Escort(Box<Escort>),
    /// Items to find (§7.1).
    Salvage(Box<Salvage>),
    /// A beacon station to repair (§7.4).
    Beacon(Box<Beacon>),
    /// Eggs to destroy (§7.5).
    Nest(Box<Nest>),
    /// Minerals to collect (§7.6).
    Mineral(Box<Mineral>),
    /// An abandoned outpost (§7.7).
    Outpost(Box<Outpost>),
    /// A ruin to scan (§7.10).
    Scan(Box<Scan>),
    /// A place to clear (§7.11).
    Eliminate(Box<Eliminate>),
    /// The final boss (§7.14).
    End(Box<End>),
    /// A submarine with a crew of its own (§7.9).
    Encounter(Box<Encounter>),
    /// Reach a place (§7.12).
    GoTo,
    /// Decided by its state (§7.13).
    Custom,
    /// Two teams against each other (`net-pvp.md` §3).
    Combat(Box<Combat>),
    /// Not playable.
    Later,
}

/// One mission of a round.
#[derive(Debug, Clone)]
pub struct RoundMission {
    /// The mission.
    pub mission: Mission,
    /// Its class's part.
    pub runtime: Runtime,
    /// The in-round messages shown, as (header, text).
    pub shown: Vec<(String, String)>,
    /// What it paid when it was completed.
    pub final_reward: Option<i32>,
    /// Trigger events waiting: (index in the prefab, seconds left).
    delayed: Vec<(usize, f32)>,
}

impl RoundMission {
    /// A mission that waits for its class.
    pub fn new(mission: Mission) -> Self {
        Self {
            mission,
            runtime: Runtime::Later,
            shown: Vec::new(),
            final_reward: None,
            delayed: Vec::new(),
        }
    }

    /// The base reward (§3.3), when the class can tell it.
    pub fn base_reward(&self) -> Option<i32> {
        match &self.runtime {
            Runtime::Cargo(c) => Some(c.plan.reward),
            Runtime::Encounter(e) => Some(e.reward),
            _ => Some(self.mission.prefab.reward),
        }
    }

    /// The reward in a campaign with this reward multiplier.
    pub fn reward(&self, multiplier: f32) -> Option<Reward> {
        match &self.runtime {
            Runtime::Cargo(c) => Some(Reward::of_plan(&c.plan, multiplier)),
            _ => self.base_reward().map(|b| Reward {
                total: texts::scaled(b, multiplier),
                cargo: None,
            }),
        }
    }

    /// What the lists show while the round runs: completed (true), failed
    /// (false) or nothing (§7, "Display").
    pub fn display(&self) -> Option<bool> {
        let (m, p) = (&self.mission, &self.mission.prefab);
        match &self.runtime {
            Runtime::Monster(_) => (m.state >= monster::DONE).then_some(true),
            Runtime::Escort(_) => (m.state == escort::FAILED).then_some(false),
            Runtime::GoTo => (m.state >= p.presentation.max_progress_state
                && (m.completed || p.complete_check.is_none()))
            .then_some(true),
            Runtime::Custom => {
                let (success, failure) = custom_states(p);
                if m.state == success {
                    Some(true)
                } else {
                    (m.state == failure).then_some(false)
                }
            }
            Runtime::Beacon(_) | Runtime::Eliminate(_) => (m.state > 0).then_some(true),
            Runtime::Nest(n) => n.display(m.state),
            Runtime::Outpost(o) => o.display(m.state),
            Runtime::Encounter(_) => (m.state > encounter::FOUND).then_some(true),
            Runtime::Cargo(_)
            | Runtime::Salvage(_)
            | Runtime::Mineral(_)
            | Runtime::Scan(_)
            | Runtime::End(_)
            | Runtime::Combat(_)
            | Runtime::Later => None,
        }
    }

    /// The round summary lists it although menus do not (§9.4).
    pub fn end_message_shows(&self) -> bool {
        match self.mission.prefab.presentation.end_message {
            CompletionCondition::Always => true,
            CompletionCondition::Never => false,
            CompletionCondition::OnlyWhenCompleted => self.mission.completed,
            CompletionCondition::OnlyWhenFailed => self.mission.failed,
        }
    }
}

/// The missions of a round in session order.
#[derive(Debug, Clone, Default)]
pub struct RoundMissions {
    /// The missions.
    pub list: Vec<RoundMission>,
    /// The main submarine's recommended crew (min, max).
    pub crew_size: Option<[i32; 2]>,
    /// Who plays whom on a server (the character, the client's number).
    pub clients: Vec<(EntityId, u8)>,
}

impl RoundMissions {
    /// Some mission keeps the crew from leaving (§3.5).
    pub fn disallow_leaving(&self) -> bool {
        self.list
            .iter()
            .any(|m| m.mission.prefab.level.disallow_leaving_location && !m.mission.completed)
    }

    /// Some mission forbids saving (§3.5).
    pub fn disallow_saving(&self) -> bool {
        self.list
            .iter()
            .any(|m| m.mission.prefab.level.disallow_saving && !m.mission.completed)
    }

    /// Something a salvage mission wants in the submarine is not there yet
    /// (`round-flow.md` §7.6).
    pub fn salvage_missing(&self) -> bool {
        self.list
            .iter()
            .any(|m| matches!(&m.runtime, Runtime::Salvage(s) if s.missing_in_sub()))
    }

    /// How often a character's player, or a bot, has died and killed in the fight.
    pub fn tally_of(&self, sim: &Simulation, id: EntityId) -> Option<combat::Tally> {
        let client = self.clients.iter().find(|(c, _)| *c == id);
        let who = match client {
            Some((_, n)) => combat::Party::Client(*n),
            None => combat::Party::Bot(sim.info_number(id)?),
        };
        let (_, fight) = self.combat()?;
        let mut all = fight.standing.tallies.iter();
        all.find(|t| t.who == who).copied()
    }

    /// The fight of the round and its mission.
    pub fn combat(&self) -> Option<(&MissionPrefab, &Combat)> {
        self.list.iter().find_map(|m| match &m.runtime {
            Runtime::Combat(x) => Some((&*m.mission.prefab, &**x)),
            _ => None,
        })
    }

    /// A mission ends the round by itself (§7.14).
    pub fn level_is_over(&self) -> bool {
        self.list
            .iter()
            .any(|m| matches!(&m.runtime, Runtime::End(e) if e.over(m.mission.state)))
    }

    /// What the client shows of the last mission (§7.14).
    pub fn end_scene(&self) -> Option<end::EndScene<'_>> {
        self.list.iter().find_map(|m| match &m.runtime {
            Runtime::End(e) => Some(e.scene(m.mission.state, &m.mission.prefab)),
            _ => None,
        })
    }

    /// The music type a mission forces in its state (§2.7).
    pub fn music(&self) -> Option<&str> {
        self.list.iter().find_map(|m| {
            m.mission
                .prefab
                .presentation
                .override_music
                .iter()
                .find(|(s, _)| *s == m.mission.state)
                .map(|(_, t)| t.as_str())
        })
    }
}

/// One crew can play the mission.
pub fn playable(prefab: &MissionPrefab) -> bool {
    !matches!(prefab.class, None | Some(MissionClass::Combat))
}

/// What the round's missions want of the level's wrecks and its beacon
/// station (§6.1).
pub fn level_requests(
    content: &RoundContent,
    missions: &[Mission],
    level: Option<&crate::map::LevelData>,
) -> (crate::level::WreckRequest, crate::level::BeaconRequest) {
    let subs = &content.outposts.level_subs;
    let any = |f: fn(&abyssal_content::missions::prefab::LevelEffects) -> bool| {
        missions.iter().any(|m| f(&m.prefab.level))
    };
    let forced = |files, tags: &[String], p: &MissionPrefab| {
        let l = level?;
        let files = subs.in_saved_order(files);
        place::sub_by_tags(&files, tags, l.difficulty, &l.seed, &p.identifier)
    };
    let mut ordered: Vec<&MissionPrefab> = missions.iter().map(|m| &*m.prefab).collect();
    ordered.sort_by_key(|p| p.numeric_id);
    let specific: Vec<(&MissionPrefab, Vec<String>)> = ordered
        .iter()
        .filter(|p| p.class == Some(MissionClass::Salvage))
        .map(|p| (*p, salvage::wreck_tags(p)))
        .filter(|(_, t)| !t.is_empty())
        .collect();
    let wrecks = crate::level::WreckRequest {
        forced: specific
            .iter()
            .find_map(|(p, tags)| forced(&subs.wrecks, tags, p)),
        specific: specific.len(),
        any: ordered
            .iter()
            .any(|p| p.level.require_wreck && !specific.iter().any(|(s, _)| std::ptr::eq(*s, *p))),
        thalamus: any(|l| l.require_thalamus_wreck),
        ..Default::default()
    };
    let beacon = crate::level::BeaconRequest {
        required: any(|l| l.require_beacon_station),
        in_middle: any(|l| l.require_beacon_station && l.beacon_station_in_middle),
        forced: ordered
            .iter()
            .filter(|p| p.class == Some(MissionClass::Beacon))
            .find_map(|p| {
                let tags: Vec<String> =
                    abyssal_xml::values::identifier_list(elements::text(&p.element, "beacontags"))
                        .map(str::to_owned)
                        .collect();
                (!tags.is_empty()).then(|| forced(&subs.beacons, &tags, p))?
            }),
    };
    (wrecks, beacon)
}

/// Success and failure state of a custom mission.
fn custom_states(p: &MissionPrefab) -> (i32, i32) {
    (
        elements::int(&p.element, "successstate", 1),
        elements::int(&p.element, "failurestate", -1),
    )
}

/// Facts of the round every class may need.
struct Facts {
    players: usize,
    main_sub: usize,
    outpost_level: bool,
    difficulty: f32,
    route: Option<[[f32; 2]; 2]>,
    crew_size: Option<[i32; 2]>,
    /// Player submarines.
    player_subs: Vec<usize>,
    /// The ones of the player's team.
    own_subs: Vec<usize>,
}

impl Facts {
    fn of(round: &RoundView<'_>, crew_size: Option<[i32; 2]>) -> Self {
        let data = round.campaign.level.data.as_ref();
        let player_subs: Vec<usize> = round
            .records
            .submarines
            .iter()
            .enumerate()
            .filter(|(_, s)| s.sub_type.eq_ignore_ascii_case("player"))
            .map(|(i, _)| i)
            .collect();
        let main_sub = round.info.main_sub;
        let own_subs = player_subs
            .iter()
            .copied()
            .filter(|&i| {
                i == main_sub
                    || round.records.submarines.get(i).and_then(|s| s.parent) == Some(main_sub)
            })
            .collect();
        Self {
            main_sub,
            outpost_level: data.is_some_and(|d| d.level_type == LevelType::Outpost),
            difficulty: data.map_or(0.0, |d| d.difficulty),
            route: round.sim.level_route().map(|r| [r.start_exit, r.end_exit]),
            crew_size,
            players: round.campaign.players.max(1),
            player_subs,
            own_subs,
        }
    }

    fn positions(&self, sim: &Simulation, subs: &[usize]) -> Vec<[f32; 2]> {
        Place::positions(sim, subs)
    }

    /// The round as the mission classes see it.
    fn place<'a>(
        &'a self,
        content: &'a RoundContent,
        records: &'a abyssal_sim::World,
        level: &'a crate::round::RoundLevel,
    ) -> Place<'a> {
        Place {
            content,
            records,
            level: level.level.as_deref(),
            round_level: level,
            main_sub: self.main_sub,
            player_subs: &self.player_subs,
            own_subs: &self.own_subs,
            outpost_level: self.outpost_level,
            difficulty: self.difficulty,
            players: self.players,
        }
    }
}

/// Runs `f` with the counter of character infos: the session's, or in a round
/// without one the simulation's.
fn with_ids<R>(
    session: Option<&mut crate::session::GameSession>,
    sim: &mut Simulation,
    f: impl FnOnce(&mut abyssal_content::jobs::InfoIdCounter, &mut Simulation) -> R,
) -> R {
    match session {
        Some(s) => f(&mut s.info_ids, sim),
        None => {
            let mut ids = sim.info_ids();
            let out = f(&mut ids, sim);
            sim.set_info_ids(ids);
            out
        }
    }
}

/// The places of the round's missions: the campaign map, or the two places of
/// a lobby round.
pub fn places<'a>(round: &'a RoundView<'_>) -> Option<&'a crate::map::CampaignMap> {
    { round.session.as_deref().map(|s| &s.map) }.or(round.campaign.between.as_deref())
}

/// The generator text of a salvage mission's targets (`random.md` §6.2).
fn salvage_seed(round: &RoundView<'_>, m: &Mission) -> String {
    places(round).map_or_else(String::new, |map| salvage_seed_on(map, m))
}

/// [`salvage_seed`] before there is a round.
pub(crate) fn salvage_seed_on(map: &crate::map::CampaignMap, m: &Mission) -> String {
    let at = |i: usize| map.locations.get(i);
    let seed = |i: usize| at(i).and_then(|l| l.level.as_ref()).map(|l| l.seed.clone());
    let [a, b] = m.locations;
    seed(a).unwrap_or_else(|| {
        let name = at(a).map_or("", |l| &l.name_identifier);
        // Matches original behaviour: two places without levels leave the name
        // of the first.
        format!("{name}{}", seed(b).unwrap_or_default())
    })
}

/// Takes over the round's missions and starts them in session order (§6.2),
/// then shows the start messages.
pub fn start(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    list: Vec<Mission>,
    crew_size: Option<[i32; 2]>,
) {
    start_with(round, content, list, &[], crew_size);
}

/// [`start`] with the submarines that [`encounter::load`] gave the missions.
pub fn start_with(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    list: Vec<Mission>,
    submarines: &[Option<encounter::Loaded>],
    crew_size: Option<[i32; 2]>,
) {
    let mut missions = RoundMissions {
        list: list.into_iter().map(RoundMission::new).collect(),
        crew_size,
        clients: Vec::new(),
    };
    let facts = Facts::of(round, crew_size);
    for i in 0..missions.list.len() {
        let prefab = std::sync::Arc::clone(&missions.list[i].mission.prefab);
        {
            let m = &mut missions.list[i];
            m.mission.state = 0;
            m.mission.completed = false;
            m.mission.failed = false;
        }
        unhide(round, content, &prefab);
        // Trigger events of state 0 always wait for the first update.
        queue_triggers(round, &mut missions.list[i], i);
        let loaded = submarines.get(i).and_then(Option::as_ref);
        let runtime = start_class(round, content, &missions, i, &facts, loaded);
        tracing::info!(
            "mission {} started ({})",
            prefab.identifier,
            if matches!(runtime, Runtime::Later) {
                "it cannot be played yet: it stays available"
            } else {
                "playing"
            }
        );
        missions.list[i].runtime = runtime;
    }
    // Side objectives last (stable).
    let mut order: Vec<usize> = (0..missions.list.len()).collect();
    order.sort_by_key(|&i| missions.list[i].mission.prefab.side_objective);
    for i in order {
        start_message(round, content, &mut missions.list[i]);
    }
    round.campaign.missions = missions;
    sync(round);
}

/// §6.2 step 2.
fn unhide(round: &mut RoundView<'_>, content: &RoundContent, prefab: &MissionPrefab) {
    let wanted = &prefab.level.unhide_subcategories;
    if wanted.is_empty() {
        return;
    }
    let prefabs: Vec<usize> = content
        .prefabs
        .items
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.attributes.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("subcategory")
                    && wanted.iter().any(|w| w.eq_ignore_ascii_case(v.trim()))
            })
        })
        .map(|(i, _)| i)
        .collect();
    let n = round.sim.unhide_items(&prefabs);
    tracing::debug!("mission {}: {n} hidden items appear", prefab.identifier);
}

fn start_class(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    missions: &RoundMissions,
    index: usize,
    facts: &Facts,
    loaded: Option<&encounter::Loaded>,
) -> Runtime {
    let mission = &missions.list[index].mission;
    let prefab = &mission.prefab;
    if prefab.class == Some(MissionClass::Combat) {
        let place = facts.place(content, round.records, round.level);
        return start_combat(prefab, round.sim, &place);
    }
    let others = || {
        missions
            .list
            .iter()
            .enumerate()
            .filter(move |(i, _)| *i != index)
            .map(|(_, m)| m)
    };
    match prefab.class {
        Some(MissionClass::Cargo) => {
            // The missions before this one that go the same way. Quirk: their
            // crates are on board already and count again (§7.3).
            let prior: Vec<&cargo::Plan> = missions.list[..index]
                .iter()
                .filter(|m| m.mission.locations[1] == mission.locations[1])
                .filter_map(|m| match &m.runtime {
                    Runtime::Cargo(c) => Some(&c.plan),
                    _ => None,
                })
                .collect();
            Runtime::Cargo(Cargo::start(prefab, round.sim, facts.main_sub, &prior))
        }
        Some(MissionClass::Monster) => {
            let used: Vec<Vec<[f32; 2]>> = others()
                .filter_map(|m| match &m.runtime {
                    Runtime::Monster(m) => Some(m.positions.clone()),
                    _ => None,
                })
                .collect();
            let subs = facts.positions(round.sim, &facts.player_subs);
            let setting = monster::Setting {
                level: round.level.level.as_deref(),
                outpost_level: facts.outpost_level,
                player_subs: &subs,
                main_sub: facts
                    .positions(round.sim, &[facts.main_sub])
                    .first()
                    .copied()
                    .unwrap_or_default(),
                others: &used,
                characters: &content.characters,
            };
            Runtime::Monster(Box::new(Monster::start(prefab, round.sim, &setting)))
        }
        Some(MissionClass::Escort) => {
            let setting = escort_setting(content, facts);
            let session = round.session.as_deref_mut();
            Runtime::Escort(Box::new(with_ids(session, round.sim, |ids, sim| {
                Escort::start(prefab, sim, ids, &setting)
            })))
        }
        Some(MissionClass::Salvage) => {
            let taken: Vec<EntityId> = others()
                .filter_map(|m| match &m.runtime {
                    Runtime::Salvage(s) => Some(s.items().collect::<Vec<_>>()),
                    _ => None,
                })
                .flatten()
                .collect();
            let seed = salvage_seed(round, mission);
            let place = facts.place(content, round.records, round.level);
            let session = round.session.as_deref_mut();
            Runtime::Salvage(Box::new(with_ids(session, round.sim, |ids, sim| {
                Salvage::start(prefab, &seed, sim, ids, &place, &taken)
            })))
        }
        Some(MissionClass::AbandonedOutpost) => {
            let place = facts.place(content, round.records, round.level);
            let tried = mission.times_attempted > 0;
            let session = round.session.as_deref_mut();
            Runtime::Outpost(Box::new(with_ids(session, round.sim, |ids, sim| {
                Outpost::start(prefab, sim, ids, &place, tried)
            })))
        }
        Some(MissionClass::Beacon) => Runtime::Beacon(Box::new(Beacon::start(prefab))),
        Some(MissionClass::Nest) => {
            let place = facts.place(content, round.records, round.level);
            Runtime::Nest(Box::new(Nest::start(prefab, round.sim, &place)))
        }
        Some(MissionClass::Mineral) => {
            let place = facts.place(content, round.records, round.level);
            Runtime::Mineral(Box::new(Mineral::start(prefab, round.sim, &place)))
        }
        Some(MissionClass::Scan) => {
            let place = facts.place(content, round.records, round.level);
            Runtime::Scan(Box::new(Scan::start(prefab, round.sim, &place)))
        }
        Some(MissionClass::EliminateTargets) => {
            let place = facts.place(content, round.records, round.level);
            Runtime::Eliminate(Box::new(Eliminate::start(prefab, round.sim, &place)))
        }
        Some(MissionClass::End) => {
            let place = facts.place(content, round.records, round.level);
            Runtime::End(Box::new(End::start(prefab, round.sim, &place)))
        }
        Some(MissionClass::SubmarineEncounter) => {
            let journey = encounter_journey(mission, round.campaign.level.end);
            let place = facts.place(content, round.records, round.level);
            let session = round.session.as_deref_mut();
            Runtime::Encounter(Box::new(with_ids(session, round.sim, |ids, sim| {
                Encounter::start(prefab, loaded, journey, sim, ids, &place)
            })))
        }
        Some(MissionClass::GoTo) => Runtime::GoTo,
        Some(MissionClass::Custom) => Runtime::Custom,
        _ => Runtime::Later,
    }
}

/// A combat mission on either side; without two teams there is nobody to fight.
fn start_combat(prefab: &MissionPrefab, sim: &Simulation, place: &Place<'_>) -> Runtime {
    let combat = { sim.duel() }.and_then(|d| Combat::start(prefab, d.win_score, place));
    combat.map_or(Runtime::Later, |c| Runtime::Combat(Box::new(c)))
}

/// Which way a mission's submarine goes; `end` = where the level leads.
fn encounter_journey(mission: &Mission, end: Option<usize>) -> encounter::Journey {
    let limit = mission.prefab.time_limit;
    encounter::Journey {
        back: Some(mission.locations[0]) == end,
        late: limit == -1 || mission.steps_since_unlocked as f32 / limit as f32 >= 0.5,
    }
}

fn escort_setting<'a>(content: &'a RoundContent, facts: &Facts) -> escort::Setting<'a> {
    escort::Setting {
        content,
        main_sub: facts.main_sub,
        crew_size: facts.crew_size,
        route: facts.route,
    }
}

/// Objects the missions put into the level at their start, for the round's
/// level.
pub fn take_level_objects(missions: &mut RoundMissions) -> Vec<crate::level::objects::LevelObject> {
    missions
        .list
        .iter_mut()
        .filter_map(|m| match &mut m.runtime {
            Runtime::Nest(n) => Some(std::mem::take(&mut n.objects)),
            _ => None,
        })
        .flatten()
        .collect()
}

/// One session update of every mission, last to first (§6.4).
pub fn update(round: &mut RoundView<'_>, content: &RoundContent, dt: f32) {
    if round.campaign.missions.list.is_empty() {
        return;
    }
    let mut missions = std::mem::take(&mut round.campaign.missions);
    let facts = Facts::of(round, missions.crew_size);
    let mut changed = false;
    let clients = std::mem::take(&mut missions.clients);
    for i in (0..missions.list.len()).rev() {
        let m = &mut missions.list[i];
        let mut k = m.delayed.len();
        while k > 0 {
            k -= 1;
            m.delayed[k].1 -= dt;
            if m.delayed[k].1 <= 0.0 {
                let (t, _) = m.delayed.remove(k);
                trigger(round, m, i, t);
            }
        }
        let state = match &mut m.runtime {
            Runtime::Combat(x) => x.update(round.sim, m.mission.state, &clients, dt),
            _ => update_class(round, content, m, &facts, dt),
        };
        changed |= set_state(round, content, m, i, state);
    }
    missions.clients = clients;
    // Matches original behaviour: monsters and encounter vessels that are
    // not dealt with keep bots from exploring around the outpost.
    let danger = facts.outpost_level
        && missions.list.iter().any(|m| match &m.runtime {
            Runtime::Monster(_) => m.mission.state < monster::DONE,
            Runtime::Encounter(x) => m.mission.state < encounter::DONE && x.sub.is_some(),
            _ => false,
        });
    round.sim.forbid_trips(danger);
    round.campaign.missions = missions;
    if changed {
        sync(round);
    }
}

/// The player's side hit a monster that is after something in submarine
/// `prey`: the faction of an encounter there is thankful (§7.9 "Character
/// attacked").
pub fn encounter_helped(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    attacker: EntityId,
    damage: f32,
    prey: usize,
) {
    let team = abyssal_content::jobs::Team::Team1;
    let able = round
        .sim
        .character_brief(attacker)
        .is_some_and(|b| b.alive && !b.incapacitated && !b.removed && b.team == team);
    if !able {
        return;
    }
    let mut missions = std::mem::take(&mut round.campaign.missions);
    for m in &mut missions.list {
        let Runtime::Encounter(x) = &mut m.runtime else {
            continue;
        };
        let Some((faction, gain)) = x.helped(round.sim, prey, damage) else {
            continue;
        };
        let Some(f) = content.map.faction(faction) else {
            continue;
        };
        let crew = crate::store::CrewStats::of(round.sim);
        let campaign = round.session.as_deref_mut().and_then(|s| s.campaign_mut());
        let change = campaign
            .and_then(|c| crate::campaign::reputation::add(c, &crew, f, gain, f32::MAX, 0.0));
        if change.is_some() {
            round.campaign.helped = Some(f.identifier.clone());
        }
        if let Some(ch) = change.filter(|c| c.increase() != 0) {
            round.campaign.notices.push(RoundNotice::Reputation(ch));
        }
    }
    round.campaign.missions = missions;
}

/// The faction of a vessel met on the way.
pub(crate) fn vessel_faction(round: &RoundView<'_>, sub: usize) -> Option<String> {
    round.campaign.missions.list.iter().find_map(|m| {
        let Runtime::Encounter(x) = &m.runtime else {
            return None;
        };
        x.faction_of(sub).map(str::to_owned)
    })
}

/// `UnhideSubmarineEncounterAction` (`event-actions.md` §10.23).
pub fn unhide_encounters(round: &mut RoundView<'_>, content: &RoundContent) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    let facts = Facts::of(round, missions.crew_size);
    for (i, m) in missions.list.iter_mut().enumerate() {
        let shown = match &mut m.runtime {
            Runtime::Encounter(x) => {
                let place = facts.place(content, round.records, round.level);
                x.unhide(round.sim, &place)
            }
            _ => false,
        };
        if shown {
            set_state(round, content, m, i, encounter::FOUND);
        }
    }
    round.campaign.missions = missions;
    sync(round);
}

/// The class update; the new state.
fn update_class(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    m: &mut RoundMission,
    facts: &Facts,
    dt: f32,
) -> i32 {
    let state = m.mission.state;
    let RoundMission {
        runtime, mission, ..
    } = m;
    // Only these two ask in every state after the first.
    let at_exit = state == 1 && matches!(runtime, Runtime::Nest(_) | Runtime::Mineral(_)) && {
        let exits = exit_input(round);
        exits.at_start_exit(facts.main_sub) || exits.at_end_exit(facts.main_sub)
    };
    let place = facts.place(content, round.records, round.level);
    match runtime {
        Runtime::Beacon(x) => x.update(round.sim, state, &place, dt),
        Runtime::Nest(x) => x.update(round.sim, state, &place, at_exit),
        Runtime::Mineral(x) => x.update(round.sim, state, &place, at_exit),
        Runtime::Outpost(x) => {
            let next = x.update(round.sim, state, &place);
            if next == outpost::HOSTAGES_KILLED && next != state {
                class_message(round, content, mission, "hostageskilledmessage");
            }
            next
        }
        Runtime::Scan(x) => x.update(round.sim, state),
        Runtime::Eliminate(x) => x.update(round.sim, state),
        Runtime::Encounter(x) => x.update(&mission.prefab, round.sim, state, &place, dt),
        Runtime::End(x) => {
            let next = x.update(round.sim, state, &place, dt);
            if next != state {
                x.changed(next);
            }
            next
        }
        Runtime::Monster(x) => {
            let reference = monster::reference(round.sim, facts.main_sub);
            let done = x.update(round.sim, state, reference, dt);
            if done { monster::DONE } else { state }
        }
        Runtime::Escort(e) => e.update(
            round.sim,
            state,
            &escort_setting(content, facts),
            facts.difficulty,
        ),
        Runtime::Salvage(s) => {
            let (state, messages) = s.update(round.sim, state, &place);
            for message in messages {
                salvage_message(round, content, mission, message);
            }
            state
        }
        Runtime::GoTo if facts.outpost_level => state.max(1),
        Runtime::Cargo(_)
        | Runtime::GoTo
        | Runtime::Custom
        | Runtime::Combat(_)
        | Runtime::Later => state,
    }
}

/// The class messages of a salvage mission (§7.1).
fn salvage_message(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
    message: salvage::Message,
) {
    let attribute = match message {
        salvage::Message::PickedUp => "pickedupmessage",
        salvage::Message::Partial => "partiallyretrievedmessage",
        salvage::Message::All => "allretrievedmessage",
    };
    class_message(round, content, mission, attribute);
}

/// The message a class shows for an attribute of its prefab: no header.
fn class_message(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
    attribute: &str,
) {
    let tag = elements::text(&mission.prefab.element, attribute);
    if tag.is_empty() {
        return;
    }
    let text = content.texts.lookup(tag).unwrap_or_else(|| tag.to_owned());
    let text = filled(round, content, mission, &text);
    notice(round, mission, String::new(), text);
}

fn filled(round: &RoundView<'_>, content: &RoundContent, mission: &Mission, text: &str) -> String {
    match places(round) {
        Some(map) => {
            let reward = texts::reward(round, mission);
            texts::fill(&content.texts, map, mission, reward, text)
        }
        None => text.to_owned(),
    }
}

fn notice(round: &mut RoundView<'_>, mission: &Mission, header: String, text: String) {
    round.campaign.notices.push(RoundNotice::Box(NoticeBox {
        header,
        text,
        icon: BoxIcon::Mission(mission.prefab.identifier.clone()),
    }));
}

/// Sets the state (§6.4 "Setting the state"); true when it changed.
pub fn set_state(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    m: &mut RoundMission,
    index: usize,
    state: i32,
) -> bool {
    if m.mission.state == state {
        return false;
    }
    tracing::info!(
        "mission {}: state {} → {state}",
        m.mission.prefab.identifier,
        m.mission.state
    );
    m.mission.state = state;
    queue_triggers(round, m, index);
    start_message(round, content, m);
    notice_state(round, content, m);
    true
}

/// The trigger events of the current state: at once, or later when they
/// have a delay or belong to state 0 (§6.4).
fn queue_triggers(round: &mut RoundView<'_>, m: &mut RoundMission, index: usize) {
    let prefab = std::sync::Arc::clone(&m.mission.prefab);
    for (t, e) in prefab.trigger_events.iter().enumerate() {
        if e.state != m.mission.state || (e.campaign_only && round.session.is_none()) {
            continue;
        }
        if e.delay > 0.0 || m.mission.state == 0 {
            if !m.delayed.iter().any(|(d, _)| *d == t) {
                m.delayed.push((t, e.delay));
            }
        } else {
            trigger(round, m, index, t);
        }
    }
}

/// "Trigger now" (§6.4).
fn trigger(round: &mut RoundView<'_>, m: &RoundMission, index: usize, event: usize) {
    let Some(e) = m.mission.prefab.trigger_events.get(event) else {
        return;
    };
    // The draw happens even for a sure event.
    let draw = {
        let mut u = round.sim.world_mut().resource_mut::<Unsynced>();
        range_f32(&mut u.0, 0.0, 1.0)
    };
    if draw > e.probability {
        return;
    }
    if let Err(problem) = round
        .sim
        .start_mission_event(&e.event_identifier, &e.event_tag, index)
    {
        tracing::error!(
            "mission {}: its event cannot start: {problem}",
            m.mission.prefab.identifier
        );
    }
}

/// The start message (§9.3), once per mission and session.
fn start_message(round: &mut RoundView<'_>, content: &RoundContent, m: &mut RoundMission) {
    let shown = &m.mission.prefab.presentation;
    if m.mission.start_message_shown
        || !shown.start_message
        || !(m.mission.shown_in_menus() || shown.start_message_when_hidden)
    {
        return;
    }
    let t = |tag: &str| content.texts.lookup(tag);
    let name = m.mission.prefab.display_name(&t);
    let text = m.mission.prefab.description_text(&t);
    if name.is_empty() && text.is_empty() {
        return;
    }
    let reward = m.reward(texts::reward_multiplier(round));
    let text = match places(round) {
        Some(map) => texts::fill(&content.texts, map, &m.mission, reward, &text),
        None => text,
    };
    let header = texts::header(&t, &m.mission.prefab);
    notice(round, &m.mission, header, text);
    m.mission.start_message_shown = true;
}

/// The message of a state (§9.3): pair state − 1.
fn notice_state(round: &mut RoundView<'_>, content: &RoundContent, m: &mut RoundMission) {
    let Ok(index) = usize::try_from(m.mission.state - 1) else {
        return;
    };
    let t = |tag: &str| content.texts.lookup(tag);
    let Some((header, text)) = m.mission.prefab.message_texts(&t).into_iter().nth(index) else {
        return;
    };
    if header.is_empty() && text.is_empty() {
        return;
    }
    let text = filled(round, content, &m.mission, &text);
    m.shown.push((header.clone(), text.clone()));
    notice(round, &m.mission, header, text);
}

/// Changes the state of missions for a `MissionStateAction`
/// (`event-actions.md` §10.27): every mission with the identifier, else the
/// one that triggered the event.
pub fn state_action(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    def: &abyssal_content::events::actions::MissionStateDef,
    triggered_by: Option<usize>,
) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    for (i, m) in missions.list.iter_mut().enumerate() {
        let wanted = if def.identifier.is_empty() {
            triggered_by == Some(i)
        } else {
            m.mission
                .prefab
                .identifier
                .eq_ignore_ascii_case(&def.identifier)
        };
        if !wanted {
            continue;
        }
        if let Some(f) = def.force_failure {
            m.mission.force_failure = f;
        }
        if let Some(r) = def.force_retry {
            m.mission.force_retry = r;
        }
        if let Some(s) = def.state {
            let state = if def.add {
                m.mission.state.saturating_add(s)
            } else {
                s
            };
            set_state(round, content, m, i, state);
        }
    }
    round.campaign.missions = missions;
    sync(round);
}

/// Writes the round's mission state back to the locations' lists.
pub fn sync(round: &mut RoundView<'_>) {
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let list = &round.campaign.missions.list;
    for l in &mut session.map.locations {
        l.missions
            .update_from(|slot| list.get(slot).map(|m| &m.mission));
    }
}

/// The class completion test (§7).
fn completed(
    round: &RoundView<'_>,
    m: &mut RoundMission,
    facts: &Facts,
    content: &RoundContent,
    at_end: bool,
    kind: TransitionKind,
) -> bool {
    let place = facts.place(content, round.records, round.level);
    let mission = &m.mission;
    match &mut m.runtime {
        Runtime::Encounter(e) => e.completed(&mission.prefab, round.sim, mission.state, &place),
        Runtime::Beacon(_) => round.sim.beacon_active(),
        Runtime::Nest(n) => n.taken(round.sim, &place),
        Runtime::Mineral(x) => x.completed(round.sim, mission.state, &place),
        Runtime::Outpost(_) => mission.state > 0 && mission.state != outpost::HOSTAGES_KILLED,
        Runtime::Scan(s) => s.completed(mission.state),
        // The crew has to be leaving, which it is when a round ends with a
        // transition.
        Runtime::Eliminate(_) => mission.state > 0 && (kind != TransitionKind::None || at_end),
        Runtime::End(e) => e.completed(mission.state),
        Runtime::Cargo(c) => at_end && c.delivered(round.sim, facts.main_sub),
        Runtime::Monster(_) => mission.state >= monster::DONE,
        Runtime::Escort(e) => at_end && e.arrived(round.sim, facts.main_sub),
        Runtime::Salvage(s) => s.delivered(round.sim),
        Runtime::GoTo => facts.outpost_level || kind == TransitionKind::Next,
        Runtime::Custom => {
            let p = &mission.prefab;
            mission.state == custom_states(p).0
                && (!elements::flag(&p.element, "requiredestinationreached", false)
                    || kind.progresses())
        }
        Runtime::Combat(x) => x.winner.is_some(),
        Runtime::Later => false,
    }
}

/// Ends every mission in session order (§6.6) with its rewards and actions.
pub fn end(round: &mut RoundView<'_>, content: &RoundContent, kind: TransitionKind) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    if missions.list.is_empty() {
        round.campaign.missions = missions;
        return;
    }
    let facts = Facts::of(round, missions.crew_size);
    let at_end = exit_input(round).at_end_exit(facts.main_sub);
    for i in 0..missions.list.len() {
        let done = {
            let m = &mut missions.list[i];
            !m.mission.force_failure
                && completed(round, m, &facts, content, at_end, kind)
                && m.mission
                    .prefab
                    .complete_check
                    .as_ref()
                    .is_none_or(|c| round.sim.mission_data_check(c))
        };
        missions.list[i].mission.completed = done;
        if done {
            // The location must see the result: a completed mission no
            // longer keeps its type.
            sync_one(round, &missions.list[i].mission);
            result::change_location(round, content, &missions.list[i].mission);
            missions.list[i].final_reward = result::complete(round, content, &missions.list[i]);
        }
        let m = &mut missions.list[i];
        m.mission.times_attempted = m.mission.times_attempted.saturating_add(1);
        end_class(round, content, m, &facts, done);
        if m.mission.force_failure {
            m.mission.failed = true;
        }
        tracing::info!(
            "mission {} ended: {}",
            m.mission.prefab.identifier,
            match (m.mission.completed, m.mission.failed) {
                (true, _) => "completed",
                (_, true) => "failed",
                _ => "neither completed nor failed",
            }
        );
        if m.mission.failed {
            result::fail(round, content, &m.mission);
        }
    }
    // `talents/03-abilities.md` §5.
    let completed = |r: &RoundMission| r.mission.completed;
    if missions.list.iter().any(completed) {
        round
            .sim
            .raise_crew_talents(Trigger::OnAnyMissionCompleted, None);
    }
    if missions.list.iter().all(completed) {
        round
            .sim
            .raise_crew_talents(Trigger::OnAllMissionsCompleted, None);
    }
    round.campaign.missions = missions;
    drain_events(round, content, None);
    sync(round);
}

fn sync_one(round: &mut RoundView<'_>, mission: &Mission) {
    if let Some(session) = round.session.as_deref_mut() {
        for l in &mut session.map.locations {
            l.missions
                .update_from(|slot| (mission.round_slot == Some(slot)).then_some(mission));
        }
    }
}

/// The class end (§7).
fn end_class(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    m: &mut RoundMission,
    facts: &Facts,
    done: bool,
) {
    let RoundMission {
        runtime, mission, ..
    } = m;
    let begun = !done && mission.state > 0;
    match runtime {
        Runtime::Beacon(_) => {
            if done {
                beacon_works(round);
            }
        }
        Runtime::Nest(n) => {
            n.end(round.sim);
            mission.failed = begun;
        }
        Runtime::Mineral(x) => {
            let place = facts.place(content, round.records, round.level);
            x.end(round.sim, done, &place);
            mission.failed = begun;
        }
        Runtime::Outpost(o) => mission.failed = o.end(round.sim, done),
        Runtime::Scan(s) => {
            s.end(round.sim);
            mission.failed = !done;
        }
        Runtime::Eliminate(_) => mission.failed = begun,
        Runtime::Encounter(e) => mission.failed = e.end(&mission.prefab, done),
        Runtime::Cargo(c) => {
            c.end(round.sim);
            mission.failed = !done;
        }
        Runtime::Monster(x) => {
            if done {
                if mission
                    .prefab
                    .has_tag(crate::map::round_list::HUNTING_GROUNDS)
                {
                    clear_hunting_grounds(round);
                }
            } else if x.fail_if_alive {
                mission.failed = true;
            }
        }
        Runtime::Escort(e) => {
            e.end(round.sim, facts.main_sub, done);
            mission.failed = !done;
        }
        Runtime::Salvage(s) => {
            mission.failed = s.end(round.sim, done, mission.prefab.allow_retry);
        }
        Runtime::End(_) | Runtime::GoTo | Runtime::Custom | Runtime::Combat(_) | Runtime::Later => {
        }
    }
}

/// The level loses its hunting grounds (§7.2 "End").
fn clear_hunting_grounds(round: &mut RoundView<'_>) {
    change_level_data(round, |l| l.has_hunting_grounds = false);
}

/// The level keeps its working beacon station (§7.4 "End").
fn beacon_works(round: &mut RoundView<'_>) {
    change_level_data(round, |l| l.is_beacon_active = true);
}

/// Changes the data of the round's level wherever it is kept.
fn change_level_data(round: &mut RoundView<'_>, change: impl Fn(&mut crate::map::LevelData)) {
    let ends = round.campaign.level.start.zip(round.campaign.level.end);
    if let Some(d) = round.campaign.level.data.as_mut() {
        change(d);
    }
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    if let Some(d) = session.round_level.as_mut() {
        change(d);
    }
    let level = ends
        .and_then(|(a, b)| session.map.connection_between(a, b))
        .and_then(|c| session.map.connections.get_mut(c))
        .and_then(|c| c.level.as_mut());
    if let Some(l) = level {
        change(l);
    }
}

/// What the sonar marks for the missions (`sonar-level-content.md` §8.3,
/// §8.5).
pub fn markers(round: &RoundView<'_>, content: &RoundContent) -> Vec<MissionMarker> {
    let t = |tag: &str| content.texts.lookup(tag);
    let mut out = Vec::new();
    let missions = &round.campaign.missions;
    let facts = Facts::of(round, missions.crew_size);
    let place = facts.place(content, round.records, round.level);
    let mut caves: Vec<usize> = Vec::new();
    for (index, m) in missions.list.iter().enumerate() {
        match &m.runtime {
            Runtime::Nest(n) if m.mission.state == 0 => caves.extend(n.cave),
            Runtime::Mineral(x) if m.mission.state == 0 => caves.extend(&x.caves),
            _ => {}
        }
        let p = &m.mission.prefab;
        if !p.presentation.sonar_labels {
            continue;
        }
        let own = p.sonar_label_text(&t).unwrap_or_default();
        // Which target, its label, where.
        let labels: Vec<(usize, String, [f32; 2])> = match &m.runtime {
            Runtime::Salvage(s) => s
                .labels(round.sim)
                .into_iter()
                .map(|(k, label, at)| {
                    let text = if label.is_empty() {
                        own.clone()
                    } else {
                        t(&format!("MissionSonarLabel.{label}"))
                            .or_else(|| t(&label))
                            .unwrap_or(label)
                    };
                    (k, text, at)
                })
                .collect(),
            Runtime::Beacon(_) => {
                let label = if own.is_empty() {
                    t("beaconstationsonarlabel").unwrap_or_default()
                } else {
                    own
                };
                (m.mission.state == 0)
                    .then(|| round.sim.beacon_station().map(|b| b.sub))
                    .flatten()
                    .and_then(|s| round.sim.physics().submarine_world_position(s))
                    .map(|at| (0, label, at))
                    .into_iter()
                    .collect()
            }
            Runtime::Combat(x) => {
                let at = |s: usize| round.sim.physics().submarine_world_position(s);
                let name = |s: usize| round.records.submarines.get(s).map(|s| s.name.clone());
                let tag = elements::text(&p.element, "targetsubmarinesonarlabel");
                { x.target.and_then(|s| Some((s, at(s)?))) }
                    .map(|(s, at)| (0, t(tag).or_else(|| name(s)).unwrap_or_default(), at))
                    .into_iter()
                    .collect()
            }
            _ => sonar_targets(round.sim, m, &place)
                .into_iter()
                .map(|(k, at)| (k, own.clone(), at))
                .collect(),
        };
        out.extend(labels.into_iter().filter(|(_, l, _)| !l.is_empty()).map(
            |(k, label, position)| MissionMarker {
                key: ((index as u64) << 32) | k as u64,
                cave: false,
                label: variables(round, content, &m.mission, &label),
                icon: p.sonar_icon.clone(),
                position,
            },
        ));
    }
    caves.sort_unstable();
    caves.dedup();
    let label = t("cave")
        .or_else(|| t("missiontype.nest"))
        .unwrap_or_default();
    if let Some(position) = missions.combat().and_then(|(_, x)| x.enemy_mark()) {
        out.push(MissionMarker {
            key: u64::MAX,
            cave: false,
            label: t("enemysubmarine").unwrap_or_default(),
            icon: "submarine".to_owned(),
            position,
        });
    }
    for c in caves {
        if let Some(cave) = place.level.and_then(|l| l.caves.get(c)) {
            out.push(MissionMarker {
                key: (u64::from(u32::MAX) << 32) | c as u64,
                cave: true,
                label: label.clone(),
                icon: "cave".to_owned(),
                position: [cave.start.x as f32, cave.start.y as f32],
            });
        }
    }
    out
}

/// A label with the mission's variables, when it has any.
fn variables(
    round: &RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
    label: &str,
) -> String {
    // The sonar draws no colours.
    let label = texts::plain(
        &|t| content.texts.lookup(t),
        &mission.prefab,
        label.to_owned(),
    );
    if label.contains('[') {
        filled(round, content, mission, &label)
    } else {
        label
    }
}

/// The places a mission marks with its own label: which one and where.
fn sonar_targets(sim: &Simulation, m: &RoundMission, place: &Place<'_>) -> Vec<(usize, [f32; 2])> {
    let first = m.mission.state == 0;
    let list = match &m.runtime {
        Runtime::Monster(x) if m.mission.state < monster::DONE => return x.shown.clone(),
        Runtime::Nest(n) if first => vec![n.position],
        Runtime::Mineral(x) => x.clusters(sim, place),
        Runtime::Outpost(o) if first => o.targets(sim),
        Runtime::Scan(s) => s.open(),
        Runtime::Eliminate(e) if first => e.targets(sim),
        Runtime::End(e) => e.targets(sim),
        Runtime::Encounter(e) => e.targets(&m.mission.prefab, sim, m.mission.state),
        _ => Vec::new(),
    };
    list.into_iter().enumerate().collect()
}

/// Hands the HUD the target icons and the state of the missions with a bar
/// (§9.5).
pub fn show_in_hud(round: &mut RoundView<'_>) {
    let list = &round.campaign.missions.list;
    let mut targets = Vec::new();
    let mut stands = Vec::new();
    for (key, m) in list.iter().enumerate() {
        let p = &m.mission.prefab;
        if p.presentation.progress_bar {
            stands.push(MissionStand {
                key,
                mission: p.identifier.clone(),
                state: m.mission.state,
                failed: m.mission.failed,
            });
        }
        if !p.presentation.target_hud_icons {
            continue;
        }
        let places: Vec<([f32; 2], Option<usize>)> = match &m.runtime {
            Runtime::Salvage(s) => s.open(round.sim),
            Runtime::Scan(s) => s.open().into_iter().map(|p| (p, s.ruin)).collect(),
            _ => Vec::new(),
        };
        targets.extend(places.into_iter().map(|(position, sub)| MissionTarget {
            mission: p.identifier.clone(),
            position,
            sub,
        }));
    }
    round.sim.set_mission_hud(targets, stands);
}
