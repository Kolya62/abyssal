// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Submarine encounters: pirates to fight, transports and other vessels
//! with a crew of their own.
//!
//! Rules: `docs/specs/missions.md` §7.9 (§6.5 for the conditions); the
//! commander is `docs/specs/ship-command.md`.
//!
//! [`load`] puts the submarines into the round before the level is
//! generated; [`Encounter::start`] places and crews them.
//!
//! The faction of the vessel itself decides only which of its layers are
//! shown: the original reads it for the turrets of outposts alone.

use abyssal_content::jobs::{InfoIdCounter, Team};
use abyssal_content::level_subs::EnemySubFile;
use abyssal_content::missions::prefab::ResultCondition;
use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_core::random::{GameRng, MtRandom, string_to_int};
use abyssal_sim::outpost::dock::{SpawnLevel, docked_borders, find_spawn_pos};
use abyssal_sim::sim::missions::MissionHuman;
use abyssal_sim::sim::ship_command::{CLOSE_ENOUGH, CommandSetup, Vessel};
use abyssal_sim::{EntityId, EntityKind, Simulation, World};
use abyssal_xml::{Element, values};
use std::sync::Arc;

use super::elements::{flag, float, int, item_prefab, text};
use super::place::{Place, put_back, synced, unsynced_amount, unsynced_index};
use super::positions::{self, Query, flag as type_flag, interesting_position};
use crate::level::PositionType;
use crate::level::math::Vec2;
use crate::map::missions::Mission;
use crate::map::{CampaignMap, LevelData};
use crate::round::RoundContent;

/// The crew was found.
pub const FOUND: i32 = 1;
/// It is beaten.
pub const DONE: i32 = 2;

// Matches original behaviour: §7.9.
const SONAR_RANGE: f32 = 10_000.0;
const THANKS_PER_DAMAGE: f32 = 0.025;
const MAX_THANKS: f32 = 2.0;
/// A hidden submarine waits this far above the level.
const ABOVE_LEVEL: f32 = 1000.0;
/// An outpost is destroyed with fewer of its people left, or more water.
const DWELLERS_LEFT: f32 = 0.1;
const OUTPOST_FLOODED: f32 = 0.8;
const FROM_OUTPOSTS: f32 = 5000.0;
const SUB_RANDOMNESS: f32 = 15.0;
const CREW_RANDOMNESS: f32 = 25.0;
const SPAWN_MARGIN: i32 = 500;
const DEPTH_MARGIN: f32 = 1000.0;
const SIGHTING_INTERVAL: f32 = 30.0;
/// Seconds aboard until the crew warns, warns again and attacks.
const BOARDING: [f32; 3] = [0.0, 10.0, 20.0];
const UNDER_ATTACK_INTERVAL: f32 = 60.0;
/// Where a submarine waits until the level is there (px).
const WAITING: [f32; 2] = [0.0, 300_000.0];
/// §6.5: flooded, with too few left.
const FLOODED: f32 = 0.5;
const CREW_LEFT: f32 = 0.2;

/// What the submarine is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncounterType {
    /// It goes back and forth.
    #[default]
    Patrol,
    /// It crosses the level.
    Transport,
    /// It lies near a cave.
    Cave,
    /// It lies near a wreck.
    Wreck,
}

impl EncounterType {
    fn parse(s: &str) -> Option<Self> {
        [
            ("patrol", Self::Patrol),
            ("transport", Self::Transport),
            ("cave", Self::Cave),
            ("wreck", Self::Wreck),
        ]
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(s))
        .map(|(_, t)| t)
    }

    fn of(prefab: &MissionPrefab) -> Self {
        Self::parse(text(&prefab.element, "encountertype"))
            .or_else(|| Self::parse(&prefab.mission_type))
            .unwrap_or_default()
    }
}

/// A submarine that was loaded for a mission.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// Its index.
    pub sub: usize,
    /// The reward of a mission that names none.
    pub reward: i32,
    /// The faction of the vessel and its crew (may be empty).
    pub faction: String,
    /// The mission's difficulty.
    pub difficulty: f32,
    /// The level's seed.
    pub seed: String,
}

fn generator(seed: &str) -> MtRandom {
    MtRandom::new(string_to_int(seed)).unwrap_or_else(|_| MtRandom::from_u32(0))
}

/// How well something suits a difficulty: less is better.
fn suits(preferred: f32, difficulty: f32, spread: f32, rng: &mut MtRandom) -> f32 {
    let t = rng.next_double() as f32;
    (difficulty - preferred + (-spread + 2.0 * spread * t)).abs()
}

/// The child that suits a difficulty best.
fn pick_element<'a>(
    parent: &'a Element,
    difficulty: f32,
    spread: f32,
    seed: &str,
) -> Option<&'a Element> {
    let mut rng = generator(seed);
    let mut best = None;
    let mut least = f32::MAX;
    for c in &parent.children {
        let common = float(c, "commonness", 100.0);
        if common <= 0.0 {
            continue;
        }
        let v = suits(
            float(c, "preferreddifficulty", 0.0),
            difficulty,
            spread,
            &mut rng,
        ) / common;
        if v < least {
            least = v;
            best = Some(c);
        }
    }
    best
}

/// A random submarine that shares a tag with the mission.
fn pick_sub<'a>(
    files: &'a [EnemySubFile],
    tags: &[String],
    difficulty: f32,
    seed: &str,
) -> Option<&'a EnemySubFile> {
    let mut rng = generator(seed);
    let mut best = None;
    let mut least = f32::MAX;
    for f in files {
        let shared = f
            .mission_tags
            .iter()
            .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)));
        if f.commonness <= 0.0 || !shared {
            continue;
        }
        let v = suits(f.preferred_difficulty, difficulty, SUB_RANDOMNESS, &mut rng) / f.commonness;
        if v < least {
            least = v;
            best = Some(f);
        }
    }
    if best.is_none() {
        tracing::error!("no submarine with an AI crew has one of the mission tags {tags:?}");
    }
    best.or_else(|| files.first())
}

/// The submarine file, its reward and the mission's faction.
fn choose<'a>(
    prefab: &MissionPrefab,
    files: &'a [EnemySubFile],
    difficulty: f32,
    seed: &str,
) -> Option<(&'a EnemySubFile, i32, String)> {
    let el = &prefab.element;
    let faction = text(el, "faction").to_owned();
    let Some(types) = el.child("submarinetypes") else {
        let f = pick_sub(files, &prefab.tags, difficulty, seed)?;
        return Some((f, f.reward as i32, faction));
    };
    let c = pick_element(types, difficulty, SUB_RANDOMNESS, seed)?;
    let reward = int(c, "alternatereward", prefab.reward);
    let path = text(c, "path").replace('\\', "/").to_lowercase();
    let wanted = path.trim_start_matches("%moddir%/");
    let file = files.iter().find(|f| {
        let own = f.file.path.to_string_lossy().replace('\\', "/");
        !wanted.is_empty() && own.to_lowercase().ends_with(wanted)
    });
    if file.is_none() {
        tracing::error!(
            "mission \"{}\": no submarine file \"{path}\"",
            prefab.identifier
        );
    }
    let faction = match text(c, "faction") {
        "" => faction,
        f => f.to_owned(),
    };
    Some((file?, reward, faction))
}

/// The data of the level a mission is about (§7.9 "Loading").
fn level_data<'a>(map: &'a CampaignMap, m: &Mission, round: &'a LevelData) -> &'a LevelData {
    let Some(origin) = m.origin else {
        return round;
    };
    // Matches original behaviour: for a mission at one place that is the
    // first connection.
    let connection = map
        .connections
        .iter()
        .find(|c| c.locations.contains(&origin) && c.locations.contains(&m.locations[1]))
        .and_then(|c| c.level.as_ref());
    connection
        .or_else(|| map.locations.get(origin)?.level.as_ref())
        .unwrap_or(round)
}

fn wall_health(el: &Element, difficulty: f32) -> f32 {
    let Some(w) = el.child("submarinewallmodifier") else {
        return 1.0;
    };
    let own = float(w, "healthmultiplier", 1.0);
    w.children_named("override")
        .find(|o| {
            difficulty >= float(o, "mindifficulty", 0.0)
                && difficulty <= float(o, "maxdifficulty", f32::MAX)
        })
        .map_or(own, |o| float(o, "healthmultiplier", own))
}

/// Loads the submarines of the round's encounters, in the order of its
/// missions; their level comes after them. `end` = where the level leads.
pub fn load(
    content: &RoundContent,
    missions: &[Mission],
    map: &CampaignMap,
    round: Option<&LevelData>,
    end: Option<usize>,
    world: &mut World,
) -> Vec<Option<Loaded>> {
    let mut out: Vec<Option<Loaded>> = vec![None; missions.len()];
    let Some(round) = round else {
        return out;
    };
    let is = |m: &Mission| m.prefab.class == Some(MissionClass::SubmarineEncounter);
    let alone = |m: &Mission| {
        flag(
            &m.prefab.element,
            "disallowsubspawnwithmissionsofsametype",
            true,
        )
    };
    for (i, m) in missions.iter().enumerate().filter(|(_, m)| is(m)) {
        let taken = alone(m)
            && missions.iter().enumerate().any(|(k, o)| {
                k != i
                    && is(o)
                    && o.prefab.same_type(&m.prefab)
                    && (out[k].is_some()
                        || o.steps_since_unlocked > m.steps_since_unlocked
                        || !alone(o))
            });
        if taken {
            tracing::info!(
                "mission {}: another one of its type has a submarine here",
                m.prefab.identifier
            );
            continue;
        }
        let data = level_data(map, m, round);
        let el = &m.prefab.element;
        let difficulty = data.difficulty.clamp(
            float(el, "minforceddifficulty", 0.0),
            float(el, "maxforceddifficulty", 100.0).max(float(el, "minforceddifficulty", 0.0)),
        );
        let files = &content.outposts.level_subs.enemies;
        let Some((file, reward, faction)) = choose(&m.prefab, files, difficulty, &data.seed) else {
            tracing::error!("mission \"{}\": no submarine", m.prefab.identifier);
            continue;
        };
        let sub = match world.load_submarine(&file.file.root(), &content.prefabs, WAITING) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("loading {}: {e}", file.file.stem);
                continue;
            }
        };
        tracing::info!(
            "mission {}: submarine {}",
            m.prefab.identifier,
            file.file.stem
        );
        layers(content, el, &faction, &mut world.submarines[sub]);
        let health = wall_health(el, data.difficulty);
        for e in &mut world.submarines[sub].entities {
            if let EntityKind::Structure(w) = &mut e.kind
                && !w.indestructible
                && content
                    .prefabs
                    .structures
                    .get(w.prefab)
                    .is_some_and(|p| p.body)
            {
                w.max_health *= health;
            }
        }
        // A transport that goes the crew's way looks the way it was built.
        let along = EncounterType::of(&m.prefab) == EncounterType::Transport
            && round.level_type != crate::map::LevelType::Outpost
            && Some(m.locations[0]) != end;
        if !along {
            if world.connected_at_load(sub).len() > 1 {
                tracing::warn!(
                    "{} is not mirrored: something is docked to it",
                    file.file.stem
                );
            } else {
                abyssal_sim::flip_x(&mut world.submarines[sub], &content.prefabs);
            }
        }
        out[i] = Some(Loaded {
            sub,
            reward,
            faction,
            difficulty,
            seed: data.seed.clone(),
        });
    }
    out
}

/// Shows the parts of the submarine that belong to its faction, and the
/// layers the mission names.
fn layers(content: &RoundContent, el: &Element, faction: &str, sub: &mut abyssal_sim::Submarine) {
    let factions = &content.outposts.factions;
    let on: Vec<&str> = values::identifier_list(text(el, "enablelayers")).collect();
    for e in sub.entities.iter_mut().filter(|e| !e.layer.is_empty()) {
        if factions.iter().any(|f| f.eq_ignore_ascii_case(&e.layer)) {
            e.disabled = !e.layer.eq_ignore_ascii_case(faction);
        }
        if on.iter().any(|l| l.eq_ignore_ascii_case(&e.layer)) {
            e.disabled = false;
        }
    }
}

/// An item that comes back when it is used up.
#[derive(Debug, Clone)]
struct Supply {
    prefab: usize,
    item: EntityId,
    container: Option<EntityId>,
}

/// An encounter during a round.
#[derive(Debug, Clone, Default)]
pub struct Encounter {
    /// The submarine (none when another mission has one).
    pub sub: Option<usize>,
    /// Its crew.
    pub crew: Vec<EntityId>,
    /// The number of its commander ([`Simulation::ship_command`]).
    pub command: Option<usize>,
    /// Where it was expected.
    pub patrol: Vec<[f32; 2]>,
    /// The base reward.
    pub reward: i32,
    /// The faction of its crew (may be empty).
    pub faction: String,
    ignores_hostility: bool,
    /// Reputation gained by helping it.
    thanks: f32,
    /// Where it appears when an event shows it (`ShouldSubmarineStartHidden`).
    hidden: Option<[f32; 2]>,
    /// The start outpost's reactor and its people at the first update.
    outpost: Option<(Option<EntityId>, usize)>,
    name: String,
    kind: EncounterType,
    team: Option<Team>,
    delay: f32,
    in_range: bool,
    sighting: Option<[f32; 2]>,
    sighting_timer: f32,
    aboard: f32,
    warnings: usize,
    items_spawned: bool,
    supplies: Vec<Supply>,
    failed: bool,
}

/// The level for the search of a free place, during the round.
struct SearchView<'a> {
    level: &'a crate::level::Level,
    sim: &'a Simulation,
}

impl SpawnLevel for SearchView<'_> {
    fn size(&self) -> [f32; 2] {
        [self.level.width as f32, self.level.height as f32]
    }

    fn ray_level(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        crate::level::rays::ray_in_round(self.sim, self.level, from, to, false)
    }

    fn ray_level_wall(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        crate::level::rays::ray_in_round(self.sim, self.level, from, to, true)
    }

    fn cells(&self) -> Vec<abyssal_sim::outpost::dock::LevelCell> {
        self.level.spawn_cells()
    }

    fn ruins(&self) -> Vec<[i32; 4]> {
        self.level.ruin_areas()
    }
}

/// A free place for the submarine near a point.
fn free_place(
    sim: &Simulation,
    s: &Place<'_>,
    sub: usize,
    p: [f32; 2],
    size: [i32; 2],
    down: bool,
) -> [f32; 2] {
    let Some(level) = s.level else {
        return p;
    };
    find_spawn_pos(
        s.records,
        &s.content.prefabs,
        &SearchView { level, sim },
        sub,
        p,
        Some(size),
        0.0,
        if down { -1.0 } else { 0.0 },
    )
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The place on the main path closest to `p` that is farther than `min`.
fn on_main_path(level: &crate::level::Level, p: [f32; 2], min: f32) -> [f32; 2] {
    level
        .positions_of_interest
        .iter()
        .filter(|x| x.position_type == PositionType::MainPath)
        .map(positions::at)
        .filter(|&x| distance(x, p) > min)
        .reduce(|a, b| {
            if distance(b, p) < distance(a, p) {
                b
            } else {
                a
            }
        })
        .unwrap_or(p)
}

/// What decides where a transport is.
#[derive(Debug, Clone, Copy, Default)]
pub struct Journey {
    /// It goes against the crew's way.
    pub back: bool,
    /// More than half of its time is over, or it has all the time.
    pub late: bool,
}

/// One extra wall holds this point.
fn blocked(level: &crate::level::Level, p: [f32; 2]) -> bool {
    level.in_extra_wall(Vec2::new(p[0], p[1]))
}

impl Encounter {
    /// Places the submarine as a client can: its crew comes from the server,
    /// which also says where exactly the submarine is.
    pub fn expected(
        prefab: &MissionPrefab,
        loaded: Option<&Loaded>,
        journey: Journey,
        sim: &mut Simulation,
        s: &Place<'_>,
    ) -> Self {
        let el = &prefab.element;
        let mut out = Self {
            kind: EncounterType::of(prefab),
            team: super::people::team(text(el, "team")),
            delay: float(el, "startdelay", 0.0),
            reward: if el.attr("reward").is_some() {
                prefab.reward
            } else {
                loaded.map_or(0, |l| l.reward)
            },
            ..Self::default()
        };
        let Some(l) = loaded else {
            return out;
        };
        out.sub = Some(l.sub);
        out.faction.clone_from(&l.faction);
        out.ignores_hostility = flag(
            el,
            "ignorefactionhostility",
            out.team == Some(Team::FriendlyNpc),
        );
        out.name = s
            .records
            .submarines
            .get(l.sub)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let at = out.places(sim, s, l.sub, journey);
        if let Some(p) = sim.physics().submarine_world_position(l.sub) {
            for x in s.records.connected_at_load(l.sub) {
                sim.move_submarine(x, [at[0] - p[0], at[1] - p[1]]);
            }
        }
        let team = out.team.unwrap_or(Team::None);
        let own_cards = flag(el, "submarinespecificidcards", false);
        let deepest = out
            .patrol
            .iter()
            .filter_map(|p| sim.real_world_depth(p[1]))
            .fold(0.0, |a: f32, d| a.max(d + DEPTH_MARGIN));
        let main = sim.submarine_crush_depth(s.main_sub);
        sim.prepare_vessel(&Vessel {
            sub: l.sub,
            team,
            depth: if main.is_finite() {
                deepest.max(main)
            } else {
                deepest
            },
            own_cards,
            lock_panels: flag(el, "lockconnectionpanels", true),
            no_stealing: team == Team::FriendlyNpc,
        });
        out
    }

    /// Places and crews the submarine (§7.9 "Start").
    pub fn start(
        prefab: &MissionPrefab,
        loaded: Option<&Loaded>,
        journey: Journey,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
    ) -> Self {
        let el = &prefab.element;
        let mut out = Self::expected(prefab, loaded, journey, sim, s);
        let Some(l) = loaded else {
            return out;
        };
        let team = out.team.unwrap_or(Team::None);
        let own_cards = flag(el, "submarinespecificidcards", false);
        let commander = out.spawn_crew(prefab, l, sim, ids, s, own_cards);
        if s.outpost_level && team == Team::None && s.round_level.start_outpost.is_some() {
            for &c in &out.crew {
                sim.mark_team_hostile(c, Team::FriendlyNpc);
            }
        }
        match commander {
            Some(c) => out.command = Some(out.take_command(sim, s, l.sub, c)),
            None => tracing::warn!(
                "mission \"{}\": nobody commands the submarine",
                prefab.identifier
            ),
        }
        if flag(el, "shouldsubmarinestarthidden", false)
            && let Some(level) = s.level
            && let Some(now) = sim.physics().submarine_world_position(l.sub)
        {
            let high = docked_borders(s.records, &s.content.prefabs, l.sub).h as f32;
            let away = [
                level.start.x as f32,
                level.height as f32 + high + ABOVE_LEVEL,
            ];
            out.hidden = Some(now);
            Self::put(sim, s, l.sub, away);
        }
        out
    }

    /// Moves the submarine with everything docked to it.
    fn put(sim: &mut Simulation, s: &Place<'_>, sub: usize, at: [f32; 2]) {
        if let Some(p) = sim.physics().submarine_world_position(sub) {
            for x in s.records.connected_at_load(sub) {
                sim.move_submarine(x, [at[0] - p[0], at[1] - p[1]]);
            }
        }
    }

    /// An event shows the hidden submarine (`event-actions.md` §10.23); true
    /// when it was hidden: the mission's state becomes [`FOUND`].
    pub fn unhide(&mut self, sim: &mut Simulation, s: &Place<'_>) -> bool {
        let (Some(at), Some(sub)) = (self.hidden.take(), self.sub) else {
            return false;
        };
        Self::put(sim, s, sub, at);
        true
    }

    /// The start outpost is destroyed (§6.5). Why is recorded by servers
    /// only.
    fn outpost_destroyed(&self, sim: &Simulation, s: &Place<'_>) -> bool {
        let (Some(outpost), Some((reactor, people))) = (s.round_level.start_outpost, self.outpost)
        else {
            return false;
        };
        reactor.is_some_and(|r| sim.mission_item(r).is_none_or(|i| i.condition <= 0.0))
            || (people > 0 && (sim.outpost_dwellers() as f32 / people as f32) < DWELLERS_LEFT)
            || sim.flooded_share(outpost) > OUTPOST_FLOODED
    }

    /// §7.9 "Positions": the patrol, and where it begins.
    fn places(
        &mut self,
        sim: &mut Simulation,
        s: &Place<'_>,
        sub: usize,
        journey: Journey,
    ) -> [f32; 2] {
        let Some(level) = s.level else {
            return [0.0; 2];
        };
        let b = docked_borders(s.records, &s.content.prefabs, sub);
        let size = [b.w, b.h];
        let [start, end] = [level.start, level.end].map(|p| [p.x as f32, p.y as f32]);
        let mut preferred = end;
        let types = match self.kind {
            EncounterType::Cave => type_flag(PositionType::Cave),
            EncounterType::Wreck => type_flag(PositionType::Wreck),
            _ => type_flag(PositionType::MainPath),
        };
        let from_subs = (level.width as f32 * 0.3).max(b.w as f32);
        let players = Place::positions(sim, s.player_subs);
        let main = Place::positions(sim, &[s.main_sub]);
        let mut rng = synced(sim);
        let mut query =
            |types, filter: Option<&dyn Fn(&crate::level::PositionOfInterest) -> bool>| {
                let q = Query {
                    types,
                    min_sub_distance: from_subs,
                    player_subs: &players,
                    main_subs: &main,
                    filter,
                };
                match interesting_position(level, &q, &mut rng) {
                    (true, Some(p)) => Some(positions::at(&p)),
                    _ => {
                        tracing::warn!("no suitable place for a mission's submarine");
                        None
                    }
                }
            };
        let caves: Vec<[f32; 2]> = level
            .caves
            .iter()
            .filter(|c| !c.is_abyss)
            .map(|c| [c.start.x as f32, c.start.y as f32])
            .collect();
        let near_cave = self.kind == EncounterType::Cave && !level.caves.is_empty();
        let mut away = None;
        if !near_cave {
            preferred = query(types, None).unwrap_or(preferred);
            if self.kind == EncounterType::Patrol {
                let far = (level.width as f32 * 0.25).min(10_000.0);
                let from = preferred;
                away = query(
                    type_flag(PositionType::MainPath),
                    Some(&|p| distance(positions::at(p), from) > far),
                );
            }
        }
        put_back(sim, rng);
        let mut margin = 0;
        match self.kind {
            EncounterType::Cave | EncounterType::Wreck => {
                if near_cave && let Some(i) = unsynced_index(sim, caves.len()) {
                    let cave = caves[i];
                    preferred = level
                        .positions_of_interest
                        .iter()
                        .filter(|p| {
                            matches!(
                                p.position_type,
                                PositionType::MainPath | PositionType::SidePath
                            )
                        })
                        .map(positions::at)
                        .reduce(|a, b| {
                            if distance(b, cave) < distance(a, cave) {
                                b
                            } else {
                                a
                            }
                        })
                        .unwrap_or(preferred);
                }
                self.patrol = vec![preferred];
            }
            EncounterType::Patrol => {
                margin = SPAWN_MARGIN;
                let other = away.unwrap_or_else(|| on_main_path(level, end, FROM_OUTPOSTS));
                let other = free_place(sim, s, sub, other, size, false);
                self.patrol = vec![other, preferred];
                // Somewhere on the way, if there is one.
                let way: Vec<[f32; 2]> = sim
                    .submarine_way(other, preferred)
                    .into_iter()
                    .filter(|&p| !blocked(level, p))
                    .collect();
                if let Some(i) = unsynced_index(sim, way.len()) {
                    preferred = way[i];
                }
            }
            EncounterType::Transport => {
                margin = SPAWN_MARGIN;
                if !s.outpost_level {
                    let mut ends = [start, end].map(|p| on_main_path(level, p, FROM_OUTPOSTS));
                    if journey.back {
                        ends.reverse();
                    }
                    let mut p = ends[usize::from(journey.late)];
                    let clear = SONAR_RANGE * 1.2;
                    if distance(p, start) < clear {
                        let further = on_main_path(level, start, clear);
                        if distance(further, start) >= clear {
                            p = further;
                        }
                    }
                    preferred = free_place(sim, s, sub, p, size, false);
                    self.patrol = vec![ends[1]];
                }
            }
        }
        free_place(sim, s, sub, preferred, size.map(|x| x + margin), true)
    }

    /// §7.9 "Crew"; the commander.
    fn spawn_crew(
        &mut self,
        prefab: &MissionPrefab,
        l: &Loaded,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
        own_cards: bool,
    ) -> Option<EntityId> {
        let el = &prefab.element;
        let mission = &prefab.identifier;
        let Some(config) = el.child("characters") else {
            tracing::error!("mission \"{mission}\": no Characters");
            return None;
        };
        let per_player = float(el, "addedmissiondifficultyperplayer", 0.0);
        let difficulty = l.difficulty + s.players as f32 * per_player;
        let mut rng = generator(&l.seed);
        let mut commander = None;
        for c in &config.children {
            let (min, max) = (int(c, "minamount", 0), int(c, "maxamount", 0));
            let n = if min == 0 && max == 0 {
                1
            } else {
                amount(min, max, difficulty, rng.next_double() as f32)
            };
            for _ in 0..n.min(255) {
                let ty = text(c, "typeidentifier");
                let who = if ty.is_empty() {
                    c
                } else {
                    let kind = el.child("charactertypes").and_then(|t| {
                        t.children
                            .iter()
                            .find(|t| text(t, "typeidentifier").eq_ignore_ascii_case(ty))
                    });
                    let Some(kind) = kind else {
                        tracing::error!("mission \"{mission}\": no character type \"{ty}\"");
                        return commander;
                    };
                    let Some(v) = pick_element(kind, difficulty, CREW_RANDOMNESS, &l.seed) else {
                        continue;
                    };
                    v
                };
                let (id, from) = (text(who, "identifier"), text(who, "from"));
                let Some(human) = s.content.outposts.npc_sets.find(from, id) else {
                    tracing::error!(
                        "mission \"{mission}\": no character \"{id}\" in the NPC set \"{from}\""
                    );
                    continue;
                };
                let Some(made) = self.spawn_one(human, l.sub, sim, ids, s) else {
                    continue;
                };
                if let Some(v) = c.attr("color") {
                    sim.set_name_color(made, Some(abyssal_xml::color::parse_color_or_white(v)));
                }
                if flag(who, "iscommander", false) {
                    commander = Some(made);
                }
                for (k, e) in super::escort::effects(c).iter().enumerate() {
                    let key = (u64::from(prefab.numeric_id) << 16) | k as u64;
                    sim.apply_mission_effect(made, e, key);
                }
                sim.give_crew_cards(made, l.sub, own_cards);
                self.crew.push(made);
            }
        }
        commander
    }

    fn spawn_one(
        &self,
        human: &Arc<abyssal_content::outposts::npcs::HumanPrefab>,
        sub: usize,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
    ) -> Option<EntityId> {
        let mut issues = Vec::new();
        let mut rng = synced(sim);
        let info = crate::round::npcs::npc_info(s.content, human, ids, &mut rng, &mut issues);
        put_back(sim, rng);
        for i in issues {
            tracing::warn!("{}: {i}", human.identifier);
        }
        // A place for its job, else any for people.
        let job = human.job.trim();
        let point = super::escort::spawn_point(sim, sub, Some(job).filter(|j| !j.is_empty()))
            .or_else(|| super::escort::spawn_point(sim, sub, None));
        let point = point.map(|p| {
            let at = sim.spawn_point_position(&p);
            (p, at)
        });
        let fallback = match &point {
            Some((_, p)) => *p,
            None => sim.random_room(sub).unwrap_or_default(),
        };
        // People without a faction of their own belong to the vessel's.
        let mut human = Arc::clone(human);
        if human.faction.trim().is_empty() && !self.faction.is_empty() {
            let mut own = (*human).clone();
            own.faction.clone_from(&self.faction);
            human = Arc::new(own);
        }
        let made = sim
            .spawn_mission_human(
                &s.content.characters,
                MissionHuman {
                    prefab: Arc::clone(&human),
                    info,
                    team: self.team.unwrap_or(Team::None),
                    point,
                    fallback,
                },
            )
            .map_err(|e| tracing::error!("{}: {e}", human.identifier))
            .ok()?;
        if self.ignores_hostility {
            sim.ignore_faction_hostility(made);
        }
        Some(made)
    }

    /// The faction of the vessel, if this is its submarine.
    pub fn faction_of(&self, sub: usize) -> Option<&str> {
        (self.sub == Some(sub) && !self.faction.is_empty()).then_some(self.faction.as_str())
    }

    /// The player's side hit a monster that is after something in submarine
    /// `prey` (§7.9 "Character attacked"): how much the faction likes it,
    /// `None` when that does not count.
    pub fn helped(&mut self, sim: &Simulation, prey: usize, damage: f32) -> Option<(&str, f32)> {
        let lives = |c: &EntityId| {
            sim.character_brief(*c)
                .is_some_and(|b| b.alive && !b.removed)
        };
        if self.sub != Some(prey)
            || self.faction.is_empty()
            || self.thanks >= MAX_THANKS
            || !self.crew.iter().any(lives)
            || self
                .crew
                .iter()
                .any(|&c| sim.is_team_hostile(c, Team::Team1))
        {
            return None;
        }
        let gain = damage * THANKS_PER_DAMAGE;
        self.thanks += gain;
        Some((&self.faction, gain))
    }

    fn take_command(
        &self,
        sim: &mut Simulation,
        s: &Place<'_>,
        sub: usize,
        commander: EntityId,
    ) -> usize {
        let mut enemies = sim.connected_submarines(s.main_sub);
        if s.outpost_level {
            enemies.extend(s.round_level.start_outpost);
            enemies.sort_unstable();
            enemies.dedup();
        }
        sim.add_ship_command(CommandSetup {
            commander,
            crew: self.crew.clone(),
            sub,
            enemies,
            patrol: self.patrol.clone(),
            close_enough: match self.kind {
                EncounterType::Patrol => CLOSE_ENOUGH,
                EncounterType::Transport => 1000.0,
                EncounterType::Cave | EncounterType::Wreck => 0.0,
            },
            may_patrol: matches!(self.kind, EncounterType::Patrol | EncounterType::Transport),
            enabled: self.delay <= 0.0,
        })
    }

    /// Dead or captured (§6.5).
    fn beaten(sim: &Simulation, main: usize, c: EntityId) -> bool {
        sim.character_brief(c).is_none_or(|b| {
            b.removed
                || !b.alive
                || b.sub.is_none()
                || (b.sub == Some(main) && sim.hands_locked(c))
                || sim.member_state(c).is_some_and(|m| m.incapacitated)
        })
    }

    /// A result condition (§6.5) of this submarine and its crew.
    fn holds(&self, sim: &Simulation, condition: ResultCondition, s: &Place<'_>) -> bool {
        let left: Vec<EntityId> = self
            .crew
            .iter()
            .copied()
            .filter(|&c| !Self::beaten(sim, s.main_sub, c))
            .collect();
        let incapacitated = || {
            let Some(sub) = self.sub else {
                return true;
            };
            if sim.submarine_lost(sub, s.main_sub) || left.is_empty() {
                return true;
            }
            let boarding = left.iter().any(|&c| {
                sim.character_brief(c)
                    .and_then(|b| b.sub)
                    .is_some_and(|x| sim.submarine_team(x) != sim.submarine_team(sub))
            });
            let share = left.len() as f32 / self.crew.len().max(1) as f32;
            !boarding && share < CREW_LEFT && sim.flooded_share(sub) > FLOODED
        };
        match condition {
            ResultCondition::CrewEliminated => left.is_empty(),
            ResultCondition::AnyoneFromCrewSurvived => !left.is_empty(),
            ResultCondition::Never | ResultCondition::Always => false,
            ResultCondition::SubmarineIncapacitated => incapacitated(),
            ResultCondition::SubmarineNotIncapacitated => !incapacitated(),
            ResultCondition::OutpostDestroyed => self.outpost_destroyed(sim, s),
        }
    }

    /// One update; the new state.
    pub fn update(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        state: i32,
        s: &Place<'_>,
        dt: f32,
    ) -> i32 {
        let Some(sub) = self.sub else {
            return state;
        };
        // The outpost's people came after the mission's start.
        if self.outpost.is_none()
            && let Some(o) = s.round_level.start_outpost
        {
            let mut reactors = sim.items_with_tag("reactor");
            reactors.retain(|&r| sim.submarine_of_item(r) == Some(o));
            self.outpost = Some((reactors.first().copied(), sim.outpost_dwellers()));
        }
        if !self.items_spawned {
            self.items_spawned = true;
            self.spawn_items(prefab, sim, sub);
        }
        if state >= DONE {
            return state;
        }
        let at = |sim: &Simulation, x| {
            sim.physics()
                .submarine_world_position(x)
                .unwrap_or([f32::MAX; 2])
        };
        let (own, main) = (at(sim, sub), at(sim, s.main_sub));
        self.in_range = distance(own, main) < SONAR_RANGE;
        if self.delay > 0.0 {
            self.delay -= dt;
            if let (true, Some(c)) = (self.delay <= 0.0, self.command) {
                sim.enable_ship_command(c, true);
            }
        }
        if self.holds(sim, win_condition(prefab), s) {
            if win_condition(prefab) == ResultCondition::SubmarineIncapacitated
                && let Some(c) = self.command
            {
                sim.stop_ship_command_fighting(c);
            }
            return DONE;
        }
        self.replace_supplies(prefab, sim, sub);
        if flag(&prefab.element, "denyboarding", true) {
            self.watch_boarders(sim, sub, dt);
        }
        self.answer_attacks(sim);
        if state == 0 {
            self.patrol.retain(|&p| distance(p, main) >= SONAR_RANGE);
            let nowhere = self.kind == EncounterType::Patrol && self.patrol.is_empty();
            return if self.hidden.is_none() && (self.in_range || nowhere) {
                FOUND
            } else {
                state
            };
        }
        if self.in_range {
            self.sighting = Some(own);
            self.sighting_timer = 0.0;
        } else {
            self.sighting = self.sighting.filter(|&p| distance(p, main) >= SONAR_RANGE);
            self.sighting_timer -= dt;
            if self.sighting_timer < 0.0 {
                self.sighting_timer = SIGHTING_INTERVAL;
                self.sighting = Some(own);
            }
        }
        state
    }

    /// §7.9 "Items".
    fn spawn_items(&mut self, prefab: &MissionPrefab, sim: &mut Simulation, sub: usize) {
        let Some(items) = prefab.element.child("items") else {
            return;
        };
        let containers: Vec<EntityId> = sim
            .cargo_containers(sub)
            .into_iter()
            .map(|c| c.item)
            .collect();
        for i in &items.children {
            self.spawn_item(prefab, sim, sub, i, None, &containers);
        }
    }

    fn spawn_item(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        sub: usize,
        el: &Element,
        parent: Option<EntityId>,
        containers: &[EntityId],
    ) {
        let amount = int(el, "amount", 1);
        let range = [int(el, "minamount", amount), int(el, "maxamount", amount)];
        // Matches original behaviour: the contents of every copy go into
        // the first one.
        let mut first = None;
        for _ in 0..unsynced_amount(sim, range).min(1000) {
            let needed: Vec<&str> = values::identifier_list(text(el, "requireitemonsub")).collect();
            if !needed.is_empty() && !has_item(sim, sub, &needed) {
                return;
            }
            let Some(kind) = item_prefab(sim, el, &prefab.identifier) else {
                return;
            };
            let id = match sim.spawn_mission_cargo(sub, kind, parent, &prefab.tags) {
                Ok(id) => id,
                Err(e) => {
                    tracing::warn!("mission \"{}\": {e}", prefab.identifier);
                    return;
                }
            };
            if parent.is_none() {
                store(sim, id, containers);
            }
            if flag(el, "infinite", false) {
                self.supplies.push(Supply {
                    prefab: kind,
                    item: id,
                    container: sim.mission_item(id).and_then(|i| i.container),
                });
            }
            let first = *first.get_or_insert(id);
            for c in &el.children {
                if !text(c, "identifier").is_empty() || !text(c, "tag").is_empty() {
                    self.spawn_item(prefab, sim, sub, c, Some(first), containers);
                }
            }
        }
    }

    /// Used up supplies come back.
    fn replace_supplies(&mut self, prefab: &MissionPrefab, sim: &mut Simulation, sub: usize) {
        let gone =
            |sim: &Simulation, i: EntityId| sim.mission_item(i).is_none_or(|i| i.condition <= 0.0);
        for k in 0..self.supplies.len() {
            let old = self.supplies[k].clone();
            if !gone(sim, old.item) {
                continue;
            }
            let Ok(id) = sim.spawn_mission_cargo(sub, old.prefab, None, &prefab.tags) else {
                continue;
            };
            let kept = old
                .container
                .filter(|&c| !gone(sim, c))
                .is_some_and(|c| sim.put_into(c, id));
            if !kept {
                let list: Vec<EntityId> = sim
                    .cargo_containers(sub)
                    .into_iter()
                    .map(|c| c.item)
                    .collect();
                store(sim, id, &list);
            }
            self.supplies[k].item = id;
        }
    }

    /// §7.9 "Boarding".
    fn watch_boarders(&mut self, sim: &mut Simulation, sub: usize, dt: f32) {
        let team = self.team.unwrap_or(Team::None);
        let Some(me) = sim.controlled() else {
            return;
        };
        let Some(b) = sim
            .character_brief(me)
            .filter(|b| b.alive && b.sub == Some(sub))
        else {
            return;
        };
        if !abyssal_sim::sim::ai::hulls::teams_friendly(team, b.team) {
            return;
        }
        self.aboard += dt;
        let Some(&due) = BOARDING.get(self.warnings) else {
            return;
        };
        if self.aboard < due {
            return;
        }
        let nearest = self
            .crew
            .iter()
            .filter_map(|&c| Some((c, sim.character_brief(c)?)))
            .filter(|(c, x)| x.alive && sim.member_state(*c).is_some_and(|m| !m.incapacitated))
            .map(|(c, x)| (c, distance(x.position, b.position)))
            .reduce(|a, b| if b.1 < a.1 { b } else { a });
        if let Some((c, _)) = nearest {
            let line = ["first", "second", "turnhostile"][self.warnings];
            sim.crew_says(c, &format!("dialog.boardingwarning.{line}"), &[], 0.0);
        }
        self.warnings += 1;
        if self.warnings == BOARDING.len() {
            for &c in &self.crew {
                sim.mark_team_hostile(c, Team::Team1);
            }
        }
    }

    /// §7.9 "Structure damaged".
    fn answer_attacks(&self, sim: &mut Simulation) {
        let Some(attacker) = self.command.and_then(|c| sim.take_ship_attacker(c)) else {
            return;
        };
        let Some(b) = sim.character_brief(attacker) else {
            return;
        };
        let line = if sim.is_creature(attacker) {
            "dialogsubunderattackbymonsters"
        } else if b.team == Team::Team1 {
            "dialogsubunderattackbysub"
        } else {
            return;
        };
        let speaker = self.crew.iter().copied().find(|&c| {
            sim.member_state(c)
                .is_some_and(|m| m.alive && !m.incapacitated)
        });
        let name = Some(self.name.clone()).filter(|n| !n.is_empty());
        if let (Some(c), Some(name)) = (speaker, name) {
            sim.crew_says(c, line, &[("[submarine]", name)], UNDER_ATTACK_INTERVAL);
        }
    }

    /// The crew was beaten (§7.9 "Completion").
    pub fn completed(
        &mut self,
        prefab: &MissionPrefab,
        sim: &Simulation,
        state: i32,
        s: &Place<'_>,
    ) -> bool {
        if self.sub.is_none() {
            return false;
        }
        let f = prefab.failure_condition;
        if f == ResultCondition::Always || self.holds(sim, f, s) {
            self.failed = true;
            return false;
        }
        win_condition(prefab) == ResultCondition::Always || state == DONE
    }

    /// The end: true = failed.
    pub fn end(&mut self, prefab: &MissionPrefab, completed: bool) -> bool {
        self.crew.clear();
        self.supplies.clear();
        self.patrol.clear();
        if prefab.allow_retry || prefab.complete_on_time_limit {
            self.failed
        } else {
            !completed
        }
    }

    /// The marked places (§7.9 "Sonar").
    pub fn targets(&self, prefab: &MissionPrefab, sim: &Simulation, state: i32) -> Vec<[f32; 2]> {
        let behaviour = text(&prefab.element, "sonarmarkerbehavior").to_lowercase();
        let Some(sub) = self.sub.filter(|_| !self.in_range && behaviour != "hide") else {
            return Vec::new();
        };
        if behaviour == "accurate" || self.kind == EncounterType::Transport {
            return sim
                .physics()
                .submarine_world_position(sub)
                .into_iter()
                .collect();
        }
        match state {
            0 => self.patrol.clone(),
            FOUND => self.sighting.into_iter().collect(),
            _ => Vec::new(),
        }
    }
}

fn win_condition(prefab: &MissionPrefab) -> ResultCondition {
    prefab.win_condition
}

/// How many of a character there are: more in a harder level, even above
/// the maximum.
fn amount(min: i32, max: i32, difficulty: f32, t: f32) -> i32 {
    let d = difficulty + (-CREW_RANDOMNESS + 2.0 * CREW_RANDOMNESS * t);
    let n = f64::from(min) + f64::from((max - min) as f32 * d / 100.0);
    (n.round_ties_even() as i32).max(min)
}

fn has_item(sim: &Simulation, sub: usize, wanted: &[&str]) -> bool {
    let subs = sim.connected_submarines(sub);
    subs.iter().any(|&s| {
        sim.items_in(s)
            .iter()
            .any(|(_, id)| wanted.iter().any(|w| w.eq_ignore_ascii_case(id)))
    }) || wanted.iter().any(|t| {
        sim.items_with_tag(t).into_iter().any(|i| {
            sim.mission_item(i)
                .and_then(|i| i.sub)
                .is_some_and(|s| subs.contains(&s))
        })
    })
}

/// Into the first container that takes it.
fn store(sim: &mut Simulation, item: EntityId, containers: &[EntityId]) {
    for &c in containers {
        if sim.put_into(c, item) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::outposts::modules::SubFile;
    use abyssal_xml::Document;

    fn el(xml: &str) -> Element {
        Document::parse(xml).expect("xml").root
    }

    /// What an original server chose from three vessels (by path: `d`, `h`, `o`) for two level seeds.
    #[test]
    fn the_seed_chooses_the_vessel() {
        let file = |name: &str, preferred: i32| {
            let root = el(&format!(
                r#"<Submarine preferreddifficulty="{preferred}" missiontags="raiders"/>"#
            ));
            let path = format!("Content/{name}.sub").into();
            EnemySubFile::new(SubFile::new(path, 0, Arc::new(root)))
        };
        let files = [file("d", 10), file("h", 55), file("o", 30)];
        let tags = ["raiders".to_owned()];
        let chosen = |seed: &str| {
            let f = pick_sub(&files, &tags, 40.0, seed).expect("a vessel");
            f.file.stem.clone()
        };
        assert_eq!([chosen("rtXY82AA"), chosen("xZOz9Iyh")], ["o", "h"]);
    }

    #[test]
    fn harder_levels_have_bigger_crews() {
        assert_eq!(amount(2, 5, 0.0, 0.0), 2, "never below the minimum");
        assert_eq!(amount(2, 5, 50.0, 0.5), 4, "half of three rounds to even");
        assert_eq!(
            amount(2, 5, 100.0, 1.0),
            6,
            "it can be more than the maximum"
        );
    }

    #[test]
    fn the_variant_follows_the_difficulty() {
        let t = el(
            r#"<T><A preferreddifficulty="10"/><B preferreddifficulty="90"/><C commonness="0"/></T>"#,
        );
        let pick = |d| pick_element(&t, d, 15.0, "seed").map(|e| e.name.as_str());
        assert_eq!((pick(5.0), pick(95.0)), (Some("A"), Some("B")));
        assert_eq!(pick_element(&el("<T/>"), 5.0, 15.0, "seed"), None);
    }

    #[test]
    fn walls_get_stronger_with_the_level() {
        let m = el(
            r#"<M><SubmarineWallModifier HealthMultiplier="1.1"><Override MaxDifficulty="15" HealthMultiplier="1.0"/>
            <Override MinDifficulty="75" HealthMultiplier="2.0"/></SubmarineWallModifier></M>"#,
        );
        assert_eq!(
            [10.0, 50.0, 80.0].map(|d| wall_health(&m, d)),
            [1.0, 1.1, 2.0]
        );
        assert_eq!(wall_health(&el("<M/>"), 50.0), 1.0);
    }
}
