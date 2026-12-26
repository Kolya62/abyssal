// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What players do in a round that Steam has an achievement or a number for.
//!
//! Rules: `docs/specs/achievements.md` §2–§4.
//!
//! The simulation tells what happened and who it counts for. It knows nothing of Steam, and collects
//! nothing unless somebody has asked for it: a player's own game, or a server for its clients.

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::jobs::Team;
use abyssal_core::collections::{HashMap, HashSet};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::enemy::EnemyAis;
use super::ai::{conduct, items};
use super::characters::Character;
use super::characters::health::{AfflictionRegistry, CauseOfDeathType, CharacterHealth, Healths};
use super::components::{EntityOrder, ItemCondition, Physics, TickCount};
use super::level::LevelState;
use super::machines::reactor::ReactorState;
use super::music::Intensity;
use super::net::players::{players, session_crew};
use super::spawner::CharacterContent;
use super::{Simulation, equipped, events, info, machines};
use crate::EntityId;

/// The achievements Steam has for the game, in the order of the alphabet.
pub const KNOWN: [&str; 76] = [
    "abandonedoutpostassassinate",
    "abandonedoutpostdestroyhumans",
    "abandonedoutpostdestroymonsters",
    "abandonedoutpostrescue",
    "abyssbeckons",
    "ancientnovelty",
    "artifactmission",
    "ascension",
    "assistantround",
    "beaconmission",
    "campaigncompleted",
    "campaignmetadata_clownspecialhire1_hired_true",
    "campaignmetadata_coalitionspecialhire1_hired_true",
    "campaignmetadata_coalitionspecialhire2_hired_true",
    "campaignmetadata_huskcultspecialhire1_hired_true",
    "campaignmetadata_pathofthebikehorn_7",
    "campaignmetadata_separatistspecialhire1_hired_true",
    "campaignmetadata_separatistspecialhire2_hired_true",
    "captainround",
    "cargomission",
    "clearruin",
    "clowncostume",
    "combatmission1",
    "combatmission2",
    "combatmissioncoalitionvsseparatists",
    "combatmissionseparatistsvscoalition",
    "crewaway",
    "discovercoldcaverns",
    "discovereuropanridge",
    "discoverhydrothermalwastes",
    "discovertheaphoticplateau",
    "discoverthegreatsea",
    "engineerround",
    "escortmission",
    "europasfinest",
    "genocide",
    "getoutalive",
    "healcrit",
    "healhusk",
    "healopiateaddiction",
    "killcharybdis",
    "killclown",
    "killcrawlerbroodmother",
    "killendworm",
    "killhammerhead",
    "killlatcher",
    "killmantis",
    "killmoloch",
    "killnuke",
    "killpoison",
    "killspineling_giant",
    "killtool",
    "killtraitor",
    "kingofthehull",
    "lastmanstanding",
    "lonesailor",
    "maxintensity",
    "mechanicround",
    "medicaldoctorround",
    "miningmission",
    "nestmission",
    "nodamagerun",
    "repairdevice",
    "salvagewreckmission",
    "scanruin",
    "securityofficerround",
    "subdeep",
    "subeditor24h",
    "subhighvelocity",
    "survivecrushdepth",
    "survivereactormeltdown",
    "traitorwin",
    "travel10",
    "travel100",
    "whatsmirksbelow",
    "xenocide",
];

// Matches original behaviour: achievements.md §3.3.
/// Seconds between two looks at how things stand.
const LOOK: f32 = 1.0;
/// Seconds of a round in which depth does not count yet.
const SETTLING: f64 = 30.0;
/// The intensity that counts as the highest.
const TENSE: f32 = 0.99;
/// Metres above the crush depth where one is safe again.
const SAFE_ABOVE: f32 = 500.0;
/// Kilometres an hour.
const FAST: f32 = 50.0;
/// Metres.
const DEEP: f32 = 5000.0;
/// Pixels from the submarine that are 500 m.
const AWAY: f32 = 500.0 * PIXELS_PER_METRE;
/// Pixels of a metre.
pub const PIXELS_PER_METRE: f32 = 100.0;
/// Pixels an end of a way moves before the way is looked up again.
const MOVED: f32 = 500.0;
/// Seconds a way is good for at least. Abyssal: the original draws 1 to 5.
const WAY_AGE: f64 = 3.0;

/// Pixels as kilometres.
#[must_use]
pub fn kilometres(pixels: i32) -> f32 {
    pixels as f32 / PIXELS_PER_METRE / 1000.0
}

/// The achievement of this name, if Steam has one.
#[must_use]
pub fn known(name: &str) -> Option<&'static str> {
    let name = name.trim();
    KNOWN.iter().find(|k| k.eq_ignore_ascii_case(name)).copied()
}

/// Whose rules apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judge {
    /// The player is alone; `campaign`: in a campaign.
    Alone {
        /// It is a campaign round.
        campaign: bool,
    },
    /// A server; `permadeath`: whoever dies is gone for good.
    Server {
        /// It is a campaign round.
        campaign: bool,
        /// The respawn mode *Permadeath*.
        permadeath: bool,
    },
}

/// Who gets an achievement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Share {
    /// Every player.
    Everybody,
    /// Every player who has a character, dead or alive.
    WithCharacter,
    /// Whoever plays one of these characters.
    These(Vec<EntityId>),
}

impl Share {
    /// Whether a player with this character gets it.
    #[must_use]
    pub fn includes(&self, character: Option<EntityId>) -> bool {
        match self {
            Self::Everybody => true,
            Self::WithCharacter => character.is_some(),
            Self::These(list) => character.is_some_and(|c| list.contains(&c)),
        }
    }
}

/// Something worth telling Steam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Feat {
    /// An achievement.
    Achievement {
        /// Its name at Steam.
        name: &'static str,
        /// Who gets it.
        to: Share,
    },
    /// Somebody has killed.
    Kill {
        /// Who.
        by: EntityId,
        /// A human, no monster.
        human: bool,
    },
    /// A player who is alone has reached the end of a level that is so many pixels wide.
    Travelled(i32),
}

/// What last harmed somebody, as far as it matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Harm {
    Tool,
    Poison,
    Nuke,
}

/// The way from somebody outside to the submarine.
#[derive(Debug, Clone, Copy)]
struct Way {
    ends: [[f32; 2]; 2],
    /// `None`: there is none.
    length: Option<f32>,
    since: f64,
}

/// What has been done since somebody last asked, and what the round remembers.
#[derive(Resource, Debug)]
struct Feats {
    judge: Judge,
    list: Vec<Feat>,
    timer: f32,
    /// The reactors of the players' submarines that worked when it began.
    reactors: Vec<Entity>,
    too_deep: HashSet<EntityId>,
    witnesses: HashSet<EntityId>,
    /// Those of the crew who have died.
    casualties: HashSet<EntityId>,
    harms: HashMap<EntityId, Harm>,
    /// Those with a traitor's task of their own.
    traitors: Vec<EntityId>,
    /// The end of the round has been told.
    over: bool,
    ways: HashMap<EntityId, Way>,
}

fn wanted(world: &World) -> bool {
    world.contains_resource::<Feats>()
}

fn alone(world: &World) -> bool {
    { world.get_resource::<Feats>() }.is_some_and(|f| matches!(f.judge, Judge::Alone { .. }))
}

fn tell(world: &mut World, name: &str, to: Share) {
    let Some(name) = known(name) else {
        return;
    };
    // Alone, only the character the player controls now can earn something.
    if alone(world) {
        let me = players(world).first().and_then(|e| items::id_of(world, *e));
        if !to.includes(me) {
            return;
        }
    }
    if let Some(mut feats) = world.get_resource_mut::<Feats>() {
        let feat = Feat::Achievement { name, to };
        if !feats.list.contains(&feat) {
            feats.list.push(feat);
        }
    }
}

fn tell_one(world: &mut World, who: Entity, name: &str) {
    if let Some(id) = items::id_of(world, who) {
        tell(world, name, Share::These(vec![id]));
    }
}

fn health_of(world: &World, who: Entity) -> Option<&CharacterHealth> {
    let id = items::id_of(world, who)?;
    world.get_resource::<Healths>()?.0.get(&id)
}

fn alive(world: &World, who: Entity) -> bool {
    { world.get::<Character>(who) }.is_some_and(|c| c.alive && !c.removed)
}

fn conscious(world: &World, who: Entity) -> bool {
    let reg = world.get_resource::<AfflictionRegistry>();
    let out = match (health_of(world, who), reg) {
        (Some(h), Some(r)) => h.unconscious(&r.0),
        _ => false,
    };
    alive(world, who) && !out
}

fn is_human(world: &World, who: Entity) -> bool {
    { world.get::<Character>(who) }.is_some_and(|c| c.species.eq_ignore_ascii_case("human"))
}

/// Whether somebody has this in a slot of the body, worn or in the hands.
fn wears(world: &World, who: Entity, wanted: &str) -> bool {
    let has = |id: EntityId| {
        { items::entity_of(world, id) }.is_some_and(|i| items::matches(world, i, wanted))
    };
    { items::id_of(world, who) }.is_some_and(|c| equipped::of(world, c).into_iter().any(has))
}

fn afflicted(world: &World, who: Entity, wanted: &str) -> bool {
    let Some(reg) = world.get_resource::<AfflictionRegistry>() else {
        return false;
    };
    let is = |i: usize| reg.0.prefabs[i].identifier.eq_ignore_ascii_case(wanted);
    health_of(world, who).is_some_and(|h| h.afflictions().any(|(a, _)| is(a.prefab)))
}

// ---- at once (§3.1) ----

/// A broken machine works again.
pub(crate) fn repaired(world: &mut World, fixer: Entity) {
    if wanted(world) {
        tell_one(world, fixer, "repairdevice");
    }
}

/// Somebody was brought back from the critical state.
pub(crate) fn revived(world: &mut World, by: Entity) {
    if wanted(world) {
        tell_one(world, by, "healcrit");
    }
}

/// A button terminal has sent its signal for somebody.
pub(crate) fn terminal_pressed(world: &mut World, item: Entity, by: Option<Entity>) {
    let Some(by) = by.filter(|_| wanted(world)) else {
        return;
    };
    let alien = items::identifier(world, item).is_some_and(|i| {
        ["alienterminal", "alienterminal_new"]
            .iter()
            .any(|a| i.eq_ignore_ascii_case(a))
    });
    let spent = { world.get::<ItemCondition>(item) }.is_some_and(|c| c.value <= 0.0);
    if alien && spent {
        tell_one(world, by, "ancientnovelty");
    }
}

/// The achievement an affliction gives when it comes (`received`) or goes.
pub(crate) fn of_affliction(
    reg: &AfflictionPrefabs,
    affliction: usize,
    received: bool,
) -> Option<&'static str> {
    let prefab = reg.prefabs.get(affliction)?;
    let name = if received {
        &prefab.achievement_on_received
    } else {
        &prefab.achievement_on_removed
    };
    known(name)
}

/// An affliction has come to somebody, or has left them.
pub(crate) fn afflicted_or_cured(world: &mut World, who: EntityId, name: &'static str) {
    if wanted(world) {
        tell(world, name, Share::These(vec![who]));
    }
}

// ---- death (§3.2) ----

/// Something is about to harm somebody: the item, or whatever it is. Unlike the last damage of the
/// health it counts even if nothing comes of it, and is known when the item is gone.
pub(crate) fn harmed(world: &mut World, victim: Entity, by: Option<Entity>) {
    if !wanted(world) {
        return;
    }
    let Some(id) = items::id_of(world, victim) else {
        return;
    };
    let harm = by.and_then(|item| {
        let name = items::identifier(world, item)?;
        let tags = items::prefab_tags(world, &name);
        if items::has_tag(world, item, "tool") {
            Some(Harm::Tool)
        } else if name.eq_ignore_ascii_case("morbusine") {
            Some(Harm::Poison)
        } else if { tags.iter() }.any(|t| t.eq_ignore_ascii_case("nuclearexplosive")) {
            Some(Harm::Nuke)
        } else {
            None
        }
    });
    if let Some(mut feats) = world.get_resource_mut::<Feats>() {
        match harm {
            Some(harm) => feats.harms.insert(id, harm),
            None => feats.harms.remove(&id),
        };
    }
}

/// Somebody has been given a traitor's task.
pub(crate) fn plots(world: &mut World, who: EntityId) {
    if let Some(mut feats) = world.get_resource_mut::<Feats>() {
        feats.traitors.push(who);
    }
}

/// `kill` with the names a species goes by.
fn kill_names(species: &str) -> Vec<String> {
    let species = species.to_ascii_lowercase();
    let mut out = vec![format!("kill{species}")];
    for part in ["boss", "_m"] {
        if species.ends_with(part) {
            out.push(format!("kill{}", species.replace(part, "")));
        }
    }
    out
}

/// Somebody has died.
pub(crate) fn died(
    world: &mut World,
    victim: Entity,
    killer: Option<Entity>,
    cause: CauseOfDeathType,
) {
    let Some(judge) = world.get_resource::<Feats>().map(|f| f.judge) else {
        return;
    };
    let (Some(id), Some(species)) = (
        items::id_of(world, victim),
        { world.get::<Character>(victim) }.map(|c| c.species.clone()),
    ) else {
        return;
    };
    let harm = match world.get_resource_mut::<Feats>() {
        Some(mut feats) => feats.harms.remove(&id),
        None => None,
    };
    let crew = session_crew(world);
    if crew.contains(&id)
        && let Some(mut feats) = world.get_resource_mut::<Feats>()
    {
        feats.casualties.insert(id);
    }
    if let Some(killer) = killer {
        if killer != victim {
            count_kill(world, killer, victim);
        }
        let by = items::id_of(world, killer);
        let for_all = by.is_some_and(|k| crew.contains(&k))
            && (judge == Judge::Alone { campaign: true } || shared_kill(world, &species));
        for name in kill_names(&species) {
            if for_all {
                tell(world, &name, Share::WithCharacter);
            } else {
                tell_one(world, killer, &name);
            }
        }
    }
    let (server, campaign, permadeath) = match judge {
        Judge::Alone { campaign } => (false, campaign, false),
        Judge::Server {
            campaign,
            permadeath,
        } => (true, campaign, permadeath),
    };
    if permadeath && campaign && species.eq_ignore_ascii_case("jove") {
        let living = of_players(world, alive);
        tell(world, "europasfinest", Share::These(living));
    }
    if let Some(killer) = killer {
        let clown = wears(world, victim, "clownmask") && wears(world, victim, "clowncostume");
        if clown && killer != victim {
            tell_one(world, killer, "killclown");
            if afflicted(world, victim, "psychosis") {
                tell_one(world, killer, "whatsmirksbelow");
            }
        }
        if afflicted(world, victim, "psychoclown") && in_beacon(world, victim) {
            tell_one(world, killer, "whatsmirksbelow");
        }
        if afflicted(world, victim, "morbusinepoisoning") {
            tell_one(world, killer, "killpoison");
        }
        match harm {
            Some(Harm::Tool) => tell_one(world, killer, "killtool"),
            Some(Harm::Poison) => tell_one(world, killer, "killpoison"),
            Some(Harm::Nuke) => tell_one(world, killer, "killnuke"),
            None => {}
        }
    }
    if permadeath && cause != CauseOfDeathType::Disconnected {
        tell_one(world, victim, "abyssbeckons");
    }
    let traitor = { world.get_resource::<Feats>() }.is_some_and(|f| f.traitors.contains(&id));
    if let Some(killer) = killer.filter(|_| server && traitor) {
        tell_one(world, killer, "killtraitor");
    }
}

fn count_kill(world: &mut World, killer: Entity, victim: Entity) {
    let human = is_human(world, victim);
    if players(world).contains(&killer)
        && let Some(by) = items::id_of(world, killer)
        && let Some(mut feats) = world.get_resource_mut::<Feats>()
    {
        feats.list.push(Feat::Kill { by, human });
    }
}

/// The whole crew gets the credit for a creature of this species.
fn shared_kill(world: &World, species: &str) -> bool {
    { world.get_resource::<CharacterContent>() }
        .and_then(|c| c.0.get(species))
        .is_some_and(|p| p.params.kill_counts_for_crew)
}

fn in_beacon(world: &World, who: Entity) -> bool {
    { world.get::<Character>(who) }.is_some_and(|c| c.hull.is_some()) && {
        conduct::sub_of(world, who)
    }
    .and_then(|s| events::world::submarine_type(world, s))
    .is_some_and(|t| t.eq_ignore_ascii_case("beaconstation"))
}

/// The players' characters that pass a test.
fn of_players(world: &World, passes: impl Fn(&World, Entity) -> bool) -> Vec<EntityId> {
    { players(world).into_iter() }
        .filter(|e| passes(world, *e))
        .filter_map(|e| items::id_of(world, e))
        .collect()
}

// ---- once a second (§3.3) ----

/// Looks at how things stand, once a second.
pub(crate) fn update(world: &mut World, dt: f32) {
    let Some(mut feats) = world.get_resource_mut::<Feats>() else {
        return;
    };
    feats.timer -= dt;
    if feats.timer > 0.0 {
        return;
    }
    feats.timer = LOOK;
    let round = world.get_resource::<TickCount>().map_or(0, |t| t.0) as f64 * super::STEP;
    if world.contains_resource::<LevelState>() {
        if { world.get_resource::<Intensity>() }.is_some_and(|i| i.current > TENSE) {
            let awake = of_players(world, conscious);
            tell(world, "maxintensity", Share::These(awake));
        }
        if round > SETTLING {
            look_at_depths(world);
        }
        look_at_reactors(world);
        look_at_submarines(world, round);
    }
    for e in players(world) {
        if wears(world, e, "clownmask") && wears(world, e, "clowngear") {
            tell_one(world, e, "clowncostume");
        }
        if is_human(world, e)
            && conduct::sub_of(world, e).is_none()
            && far_away(world, e, round) == Some(true)
        {
            tell_one(world, e, "crewaway");
        }
    }
}

fn living(world: &World) -> Vec<Entity> {
    let all = world.get_resource::<EntityOrder>();
    { all.into_iter() }
        .flat_map(|o| o.characters.iter().copied())
        .filter(|e| alive(world, *e))
        .collect()
}

/// The height of a submarine.
fn height_of(world: &World, sub: usize) -> Option<f32> {
    let physics = world.get_resource::<Physics>()?;
    physics.0.submarine_world_position(sub).map(|p| p[1])
}

fn sub_too_deep(world: &World, sub: usize) -> bool {
    let depths = world.get_resource::<super::sub_level::SubDepths>();
    let stands = { depths.and_then(|d| d.crush.get(sub).copied()) }.unwrap_or(f32::INFINITY);
    let level = world.get_resource::<LevelState>();
    { level.zip(height_of(world, sub)) }.is_some_and(|(l, y)| l.info.at_damage_depth(y, stands))
}

fn look_at_depths(world: &mut World) {
    for e in living(world) {
        let (Some(id), Some(at)) = (items::id_of(world, e), conduct::position(world, e)) else {
            continue;
        };
        let Some((depth, crush)) = { world.get_resource::<LevelState>() }
            .map(|l| (l.info.real_world_depth(at[1]), l.info.crush_depth()))
        else {
            return;
        };
        let sub = conduct::sub_of(world, e);
        if depth > crush || sub.is_some_and(|s| sub_too_deep(world, s)) {
            if let Some(mut feats) = world.get_resource_mut::<Feats>() {
                feats.too_deep.insert(id);
            }
        } else if depth < crush - SAFE_ABOVE && { world.get_resource::<Feats>() }
            .is_some_and(|f| f.too_deep.contains(&id))
        {
            tell_one(world, e, "survivecrushdepth");
        }
    }
}

fn look_at_reactors(world: &mut World) {
    let Some(feats) = world.get_resource::<Feats>() else {
        return;
    };
    let gone = |e: &Entity| { world.get::<ItemCondition>(*e) }.is_some_and(|c| c.value <= 0.0);
    let subs: Vec<usize> = { feats.reactors.iter() }
        .filter(|e| gone(e))
        .filter_map(|e| conduct::sub_of(world, *e))
        .collect();
    if subs.is_empty() {
        return;
    }
    let inside: Vec<EntityId> = { living(world).into_iter() }
        .filter(|e| conduct::sub_of(world, *e).is_some_and(|s| subs.contains(&s)))
        .filter_map(|e| items::id_of(world, e))
        .collect();
    if let Some(mut feats) = world.get_resource_mut::<Feats>() {
        feats.witnesses.extend(inside);
    }
}

fn look_at_submarines(world: &mut World, round: f64) {
    let count = events::world::submarine_count(world);
    for sub in 0..count {
        let Some(physics) = world.get_resource::<Physics>() else {
            return;
        };
        // The solver's unit is a metre too.
        let speed = physics.0.submarine_velocity(sub).x * 3.6;
        let depth = { world.get_resource::<LevelState>() }
            .zip(height_of(world, sub))
            .map_or(0.0, |(l, y)| l.info.real_world_depth(y));
        let fast = speed.abs() > FAST;
        let deep = depth > DEEP && round > SETTLING;
        if !fast && !deep {
            continue;
        }
        let aboard = of_players(world, |w, e| {
            conscious(w, e) && conduct::sub_of(w, e) == Some(sub)
        });
        if fast {
            tell(world, "subhighvelocity", Share::These(aboard.clone()));
        }
        if deep {
            tell(world, "subdeep", Share::These(aboard));
        }
    }
}

/// Whether somebody outside is so far from the crew's submarine, straight on or on the way there.
fn far_away(world: &mut World, who: Entity, now: f64) -> Option<bool> {
    let id = items::id_of(world, who)?;
    let main = world
        .get_resource::<super::talents::RoundTalents>()?
        .main_sub?;
    let from = conduct::position(world, who)?;
    let to = { world.get_resource::<Physics>()? }
        .0
        .submarine_world_position(main)?;
    let apart = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    if apart(from, to) > AWAY {
        return Some(true);
    }
    let known = world.get_resource::<Feats>()?.ways.get(&id).copied();
    let good = known.is_some_and(|w| {
        now - w.since < WAY_AGE
            || (apart(w.ends[0], from) <= MOVED && apart(w.ends[1], to) <= MOVED)
    });
    let length = match known.filter(|_| good) {
        Some(way) => way.length,
        None => {
            let length = machines::autopilot::path_length(world, from, to);
            let way = Way {
                ends: [from, to],
                length,
                since: now,
            };
            world.get_resource_mut::<Feats>()?.ways.insert(id, way);
            length
        }
    };
    Some(length.is_some_and(|l| l > AWAY))
}

// ---- the end (§4) ----

/// The crew's submarine has reached the exit at the level's end.
fn arrived(world: &mut World, main: usize, outpost: Option<usize>) {
    let Some(feats) = world.get_resource::<Feats>() else {
        return;
    };
    let server = !matches!(feats.judge, Judge::Alone { .. });
    let witnesses: Vec<EntityId> = feats.witnesses.iter().copied().collect();
    let too_deep = feats.too_deep.clone();
    let casualties = { feats.casualties.iter() }
        .any(|id| items::entity_of(world, *id).is_none_or(|e| !alive(world, e)));
    let living_players = of_players(world, alive);
    if !casualties {
        let to = if server {
            Share::These(living_players.clone())
        } else {
            Share::Everybody
        };
        tell(world, "nodamagerun", to);
    }
    if !witnesses.is_empty() {
        let to = if server {
            let mut both = living_players;
            both.retain(|c| witnesses.contains(c));
            Share::These(both)
        } else {
            Share::Everybody
        };
        tell(world, "survivereactormeltdown", to);
    }
    let monster = |w: &World, e: Entity| {
        { w.get_resource::<EnemyAis>() }.is_some_and(|a| a.0.contains_key(&e))
    };
    let made_it: Vec<Entity> = { living(world).into_iter() }
        .filter(|e| {
            let sub = conduct::sub_of(world, *e);
            matches!(info::team_of(world, *e), Team::Team1 | Team::Team2)
                && !monster(world, *e)
                && (conduct::subs_connected(world, sub, Some(main))
                    || (sub.is_some() && sub == outpost))
        })
        .collect();
    if let [single] = made_it[..] {
        if casualties {
            tell_one(world, single, "lastmanstanding");
        } else if server {
            let team = info::team_of(world, single);
            let all = { world.get_resource::<EntityOrder>() }
                .map(|o| o.characters.clone())
                .unwrap_or_default();
            let others = all
                .into_iter()
                .any(|e| e != single && info::team_of(world, e) == team && !monster(world, e));
            if !others {
                tell_one(world, single, "lonesailor");
            }
        } else if session_crew(world).len() == 1 {
            tell_one(world, single, "lonesailor");
        }
    }
    for e in made_it {
        if items::id_of(world, e).is_some_and(|id| too_deep.contains(&id)) {
            tell_one(world, e, "survivecrushdepth");
        }
        let job = { info::info_of(world, e) }.and_then(|i| i.job.as_ref());
        if let Some(job) = job.map(|j| j.identifier().to_owned()) {
            tell_one(world, e, &format!("{job}round"));
        }
    }
}

impl Simulation {
    /// Collects feats from now on. Asked again with the same judge it changes nothing.
    pub fn watch_feats(&mut self, judge: Judge) {
        let world = self.world_mut();
        if let Some(mut feats) = world.get_resource_mut::<Feats>() {
            feats.judge = judge;
            return;
        }
        let items = { world.get_resource::<EntityOrder>() }
            .map(|o| o.items.clone())
            .unwrap_or_default();
        let theirs = |e: &Entity| {
            world.get::<ReactorState>(*e).is_some()
                && { world.get::<ItemCondition>(*e) }.is_some_and(|c| c.value > 0.0)
                && { conduct::sub_of(world, *e) }
                    .and_then(|s| events::world::submarine_type(world, s))
                    .is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case("player"))
        };
        let reactors = items.into_iter().filter(theirs).collect();
        world.insert_resource(Feats {
            judge,
            list: Vec::new(),
            timer: 0.0,
            reactors,
            too_deep: HashSet::default(),
            witnesses: HashSet::default(),
            casualties: HashSet::default(),
            harms: HashMap::default(),
            traitors: Vec::new(),
            over: false,
            ways: HashMap::default(),
        });
    }

    /// The feats since the last call.
    pub fn take_feats(&mut self) -> Vec<Feat> {
        let feats = self.world_mut().get_resource_mut::<Feats>();
        feats.map_or_else(Vec::new, |mut f| std::mem::take(&mut f.list))
    }

    /// Whether anybody collects them.
    #[must_use]
    pub fn watches_feats(&self) -> bool {
        wanted(self.world())
    }

    /// Something outside the simulation has earned an achievement. Unknown names are dropped.
    pub fn tell_feat(&mut self, name: &str, to: Share) {
        if self.watches_feats() {
            tell(self.world_mut(), name, to);
        }
    }

    /// The round ends now: whose rules apply, or nothing if nobody collects feats or it has ended
    /// before.
    pub fn end_feats(&mut self) -> Option<Judge> {
        let mut feats = self.world_mut().get_resource_mut::<Feats>()?;
        let before = std::mem::replace(&mut feats.over, true);
        (!before).then_some(feats.judge)
    }

    /// The round has ended with the crew's submarine at the exit at the level's end, `width`
    /// pixels from its start; `outpost` is the submarine number of the outpost there.
    pub fn feats_on_arrival(&mut self, main: usize, outpost: Option<usize>, width: i32) {
        let world = self.world_mut();
        if alone(world)
            && let Some(mut feats) = world.get_resource_mut::<Feats>()
        {
            feats.list.push(Feat::Travelled(width));
        }
        arrived(world, main, outpost);
    }

    /// Whether a character is alive in the crew's submarine or in the outpost at the end: a client
    /// has travelled with it.
    #[must_use]
    pub fn has_travelled(&self, who: EntityId, main: usize, outpost: Option<usize>) -> bool {
        let world = self.world();
        items::entity_of(world, who).is_some_and(|e| {
            let sub = conduct::sub_of(world, e);
            alive(world, e) && sub.is_some() && (sub == Some(main) || sub == outpost)
        })
    }

    /// The players' characters of a team that are awake.
    #[must_use]
    pub fn awake_players(&self, team: Team) -> Vec<EntityId> {
        let world = self.world();
        of_players(world, |w, e| conscious(w, e) && info::team_of(w, e) == team)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_known_whatever_their_case() {
        assert!(KNOWN.is_sorted());
        assert_eq!(known("KillMoloch"), Some("killmoloch"));
        assert_eq!(known("killcrawler"), None);
        assert_eq!(known(""), None);
    }

    #[test]
    fn a_species_goes_by_several_names() {
        assert_eq!(kill_names("Crawler"), ["killcrawler"]);
        assert_eq!(kill_names("Molochboss"), ["killmolochboss", "killmoloch"]);
        assert_eq!(kill_names("Mantis_m"), ["killmantis_m", "killmantis"]);
    }

    #[test]
    fn a_share_knows_who_is_meant() {
        let [a, b] = [EntityId(1), EntityId(2)];
        assert!(Share::Everybody.includes(None));
        assert!(!Share::WithCharacter.includes(None) && Share::WithCharacter.includes(Some(a)));
        let one = Share::These(vec![a]);
        assert!(one.includes(Some(a)) && !one.includes(Some(b)) && !one.includes(None));
    }
}
