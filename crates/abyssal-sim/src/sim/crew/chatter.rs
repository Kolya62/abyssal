// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Small talk: conversations the crew and outpost people start by
//! themselves, and the welcome an outpost NPC gives a visitor.
//!
//! Rules: docs/specs/ai-human.md §17.2. The texts are the install's
//! (`abyssal_content::conversations`); the client hands over those of the
//! game's language. Lines are spoken like any other (`chat.md` §4.2).

use std::collections::VecDeque;
use std::sync::Arc;

use abyssal_content::conversations::Talk;
use abyssal_content::jobs::Team;
use abyssal_core::random::{random_index, range_f32, weighted_index};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::CrewState;
use crate::EntityId;
use crate::sim::ai::objective::Kind;
use crate::sim::ai::{HumanAis, conduct, items};
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::events::MetaValue;
use crate::sim::info::{SubAccess, info_of, team_of};
use crate::sim::level::{LevelRoute, LevelState};
use crate::sim::sub_level::SubDepths;
use crate::sim::{EntityOrder, Physics, STEP, Simulation, TickCount, Unsynced};

// Matches original behaviour: `ai-human.md` §17.2.
const FIRST: [f32; 2] = [5.0, 10.0];
const INTERVAL: [f32; 2] = [100.0, 180.0];
const LINE_TIME: [f32; 2] = [1.0, 5.0];
const TIME_PER_LETTER: f32 = 0.1;
const REMEMBERED: usize = 20;
const JUST_LEFT: f64 = 30.0;
const JUST_ARRIVED: f64 = 120.0;
const CALM: f32 = 0.2;
const OPINION: [f32; 2] = [0.2, 0.8];

/// What the round knows about where it takes place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatterPlace {
    /// The location's type identifier.
    pub location_type: String,
    /// Too few people live here.
    pub population_low: bool,
    /// Radiation has reached the location.
    pub radiated: bool,
    /// The level belongs to the last biome.
    pub end_biome: bool,
}

/// The state of the small talk.
#[derive(Resource, Debug, Default)]
pub struct Chatter {
    talks: Arc<Vec<Talk>>,
    /// `None` = nobody chats (test mode).
    place: Option<ChatterPlace>,
    timer: Option<f32>,
    line_timer: f32,
    pending: VecDeque<(EntityId, String)>,
    /// Who welcomed the crew.
    greeter: Option<EntityId>,
    /// Indices of the last conversations, the latest first.
    last: VecDeque<usize>,
}

/// One conversation being put together.
struct Cast<'a> {
    world: &'a World,
    place: &'a ChatterPlace,
    /// A campaign fact is true.
    fact: &'a dyn Fn(&str) -> bool,
    intensity: f32,
    now: f64,
    free: Vec<Entity>,
    taken: Vec<(i32, Entity)>,
}

impl Cast<'_> {
    fn speaker(&self, index: i32) -> Option<Entity> {
        self.taken
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, e)| *e)
    }

    /// The flags that are true of a speaker now, lower case.
    fn flags(&self, e: Entity) -> Vec<String> {
        let w = self.world;
        let mut out: Vec<String> = Vec::new();
        let mut set = |name: &str, on: bool| {
            if on {
                out.push(name.to_lowercase());
            }
        };
        let hull = w.get::<Character>(e).and_then(|c| c.hull);
        let route = w.get_resource::<LevelRoute>().map(|r| r.connection);
        let deep = crate::sim::events::actions::main_sub(w).is_some_and(|m| looks_crushed(w, m));
        set("SubmarineDeep", deep);
        set("Initial", route == Some(true) && self.now < JUST_LEFT);
        if route == Some(false) {
            let mine = team_of(w, e);
            let visitor = hull.is_some()
                && w.resource::<EntityOrder>().characters.iter().any(|&c| {
                    team_of(w, c) != mine && w.get::<Character>(c).is_some_and(|c| c.hull == hull)
                });
            let liked = crate::sim::npcs::outpost_reputation(w).is_none_or(|r| r >= 0.0);
            set("EnterOutpost", self.now < JUST_ARRIVED && liked && visitor);
            set("EndLevel", self.place.end_biome);
        }
        set("Casual", route.is_some() && self.intensity <= CALM);
        set("InRadiation", self.place.radiated);
        set(
            "Underwater",
            w.get::<Ragdoll>(e).is_some_and(|r| r.in_water),
        );
        set(if hull.is_none() { "Outside" } else { "Inside" }, true);
        let controlled = w
            .get_resource::<CrewState>()
            .and_then(|c| c.controlled)
            .and_then(|c| items::entity_of(w, c));
        if let Some(c) = controlled.filter(|&c| suffers(w, c, "psychosis")) {
            set(if c == e { "PsychosisSelf" } else { "Psychosis" }, true);
        }
        for f in dialog_flags(w, e) {
            set(&f, true);
        }
        let team = team_of(w, e);
        let in_outpost = conduct::sub_of(w, e).is_some_and(|s| {
            w.get_resource::<SubAccess>()
                .and_then(|a| a.0.get(s))
                .is_some_and(|i| i.outpost)
        });
        if team == Team::FriendlyNpc && in_outpost {
            set("OutpostNPC", true);
            if let Some(f) = crate::sim::npcs::outpost_faction(w) {
                set(&format!("OutpostNPC{f}"), true);
            }
        }
        let service = crate::sim::npcs::interaction_type(w, e);
        if service != crate::sim::npcs::InteractionType::None {
            set(&format!("CampaignNPC.{}", service.name()), true);
        }
        if self.place.location_type.eq_ignore_ascii_case("abandoned") {
            set("Bandit", team == Team::None);
            set("Hostage", team == Team::FriendlyNpc);
        }
        set("PopulationLow", self.place.population_low);
        set("escort", conduct::is_escorted(w, e));
        out
    }

    fn all_true(&self, flags: &[String], e: Entity) -> bool {
        if flags.is_empty() {
            return true;
        }
        let now = self.flags(e);
        flags.iter().all(|f| now.contains(f))
    }

    /// The campaign facts a line asks for.
    fn facts_hold(&self, t: &Talk) -> bool {
        let is = |k: &String| (self.fact)(k);
        t.facts[0].iter().all(is) && !t.facts[1].iter().any(is)
    }

    fn intensity_fits(&self, t: &Talk) -> bool {
        t.intensity[0].is_none_or(|m| self.intensity >= m)
            && t.intensity[1].is_none_or(|m| self.intensity <= m)
    }

    /// `e` may say `t` to those who already take part.
    fn may_say(&self, e: Entity, t: &Talk, others: &[Entity]) -> bool {
        let w = self.world;
        let info = info_of(w, e);
        let job = info.and_then(|i| i.job.as_ref());
        if (job.is_some_and(|j| j.prefab.only_job_specific_dialog) || !t.jobs.is_empty())
            && !job.is_some_and(|j| t.jobs.contains(&j.identifier().to_lowercase()))
        {
            return false;
        }
        if !self.all_true(&t.flags, e) {
            return false;
        }
        if !others
            .iter()
            .all(|&o| conduct::sees(w, e, o) && super::hears(w, e, o))
        {
            return false;
        }
        let tags = info
            .and_then(|i| i.personality.as_deref())
            .and_then(|p| crate::sim::info::dialog_tags(w, p));
        match tags {
            Some(tags) => {
                let has = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
                if t.tags.is_empty() {
                    has("none")
                } else {
                    t.tags.iter().any(|t| has(t))
                }
            }
            None => t.tags.is_empty(),
        }
    }

    /// A line that must be answered has nobody to answer it.
    fn unanswered(&self, t: &Talk, speakers: &[Entity]) -> bool {
        t.needs_answer
            && !t
                .answers
                .iter()
                .filter(|a| self.facts_hold(a))
                .any(|a| self.free.iter().any(|&e| self.may_say(e, a, speakers)))
    }
}

/// The submarine is so deep that its walls creak.
fn looks_crushed(world: &World, sub: usize) -> bool {
    let level = world.get_resource::<LevelState>();
    let y = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.submarine_world_position(sub));
    let crush = world
        .get_resource::<SubDepths>()
        .and_then(|d| d.crush.get(sub).copied());
    match (level, y, crush) {
        (Some(l), Some(p), Some(c)) => l.info.at_cosmetic_damage_depth(p[1], c),
        _ => false,
    }
}

/// The character has an affliction of this identifier.
fn suffers(world: &World, e: Entity, identifier: &str) -> bool {
    let (Some(id), Some(reg)) = (
        items::id_of(world, e),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return false;
    };
    world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&id))
        .is_some_and(|h| {
            h.afflictions().any(|(a, _)| {
                reg.0.prefabs[a.prefab]
                    .identifier
                    .eq_ignore_ascii_case(identifier)
            })
        })
}

/// What a character's afflictions make it talk about.
fn dialog_flags(world: &World, e: Entity) -> Vec<String> {
    let (Some(id), Some(reg)) = (
        items::id_of(world, e),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return Vec::new();
    };
    world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&id))
        .map(|h| {
            h.afflictions()
                .filter_map(|(a, _)| a.active(&reg.0.prefabs[a.prefab]))
                .map(|f| f.dialog_flag.clone())
                .filter(|f| !f.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// How likely a conversation is: more for special occasions, much less for
/// one held lately.
fn weight(t: &Talk, ago: Option<usize>) -> f32 {
    let base = ((t.flags.len() + 1) as f32).powi(2);
    match ago {
        None => base * 10.0,
        Some(k) => base + 1.0 - 1.0 / (k as f32 + 1.0),
    }
}

/// Puts a conversation together out of `talks` (indices into the whole
/// list with their entries); returns the lines and the opening's index.
fn compose(
    cast: &mut Cast<'_>,
    rng: &mut abyssal_core::random::MtRandom,
    talks: &[(usize, &Talk)],
    last: &VecDeque<usize>,
) -> (Vec<(Entity, String)>, Option<usize>) {
    let mut lines = Vec::new();
    let mut opening = None;
    let mut options: Vec<(usize, &Talk)> = talks.to_vec();
    let mut first = true;
    // Conversations are trees; the depth is bounded by the file.
    while !options.is_empty() {
        let Some(k) = random_index(rng, options.len()) else {
            break;
        };
        let mut chosen = options[k];
        if chosen.1.line.is_empty() {
            break;
        }
        // Somebody who already talks goes on, when the line fits.
        let mut who = cast
            .speaker(chosen.1.speaker)
            .filter(|&e| cast.facts_hold(chosen.1) && cast.all_true(&chosen.1.flags, e));
        if who.is_none() {
            let mut left: Vec<(usize, &Talk)> = options
                .iter()
                .copied()
                .filter(|(_, t)| cast.intensity_fits(t) && cast.facts_hold(t))
                .collect();
            while !left.is_empty() {
                let pick = if first {
                    let w: Vec<f32> = left
                        .iter()
                        .map(|(i, t)| weight(t, last.iter().position(|l| l == i)))
                        .collect();
                    weighted_index(rng, &w)
                } else {
                    random_index(rng, left.len())
                };
                let Some(pick) = pick.filter(|&p| !left[p].1.line.is_empty()) else {
                    return (lines, opening);
                };
                chosen = left[pick];
                // A line of somebody who already talks but may not say what
                // was drawn first ends the conversation (quirk).
                if cast.speaker(chosen.1.speaker).is_some() {
                    return (lines, opening);
                }
                let others: Vec<Entity> = cast.taken.iter().map(|(_, e)| *e).collect();
                let able: Vec<Entity> = cast
                    .free
                    .iter()
                    .copied()
                    .filter(|&e| cast.may_say(e, chosen.1, &others))
                    .collect();
                if able.is_empty() || cast.unanswered(chosen.1, &able) {
                    left.remove(pick);
                    continue;
                }
                let e = able[random_index(rng, able.len()).unwrap_or(0)];
                cast.free.retain(|x| *x != e);
                cast.taken.push((chosen.1.speaker, e));
                who = Some(e);
                break;
            }
        }
        let Some(who) = who else {
            break;
        };
        if first {
            opening = Some(chosen.0);
            first = false;
        }
        lines.push((who, chosen.1.line.clone()));
        options = chosen.1.answers.iter().map(|t| (usize::MAX, t)).collect();
    }
    (lines, opening)
}

/// A husk infection that impedes speech, in whatever stage: nobody with one
/// chats, though it may still speak.
fn husk_on_the_tongue(world: &World, id: EntityId) -> bool {
    let (Some(healths), Some(reg)) = (
        world.get_resource::<Healths>(),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return false;
    };
    healths.0.get(&id).is_some_and(|h| {
        h.afflictions().any(|(a, _)| {
            let husk = reg.0.prefabs[a.prefab].husk.as_ref();
            husk.is_some_and(|h| h.cause_speech_impediment)
        })
    })
}

/// Everybody who may start talking: bots that are alive and can speak.
fn talkers(world: &World) -> Vec<Entity> {
    let Some(ais) = world.get_resource::<HumanAis>() else {
        return Vec::new();
    };
    world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|e| ais.0.contains_key(e))
        .filter(|&e| {
            world.get::<Character>(e).is_some_and(|c| {
                c.alive
                    && !c.removed
                    && super::impediment_of(world, c.id) <= 100.0
                    && !husk_on_the_tongue(world, c.id)
            })
        })
        .collect()
}

/// An outpost NPC with nothing more urgent to do and a visitor in its room.
fn meeting(world: &World) -> Option<(Entity, Entity)> {
    let chars = &world.resource::<EntityOrder>().characters;
    let able = |e: Entity| {
        world
            .get::<Character>(e)
            .filter(|c| c.alive && !c.removed && !c.incapacitated)
            .and_then(|c| c.hull)
    };
    chars.iter().copied().find_map(|npc| {
        let team = team_of(world, npc);
        let hull = able(npc).filter(|_| matches!(team, Team::FriendlyNpc | Team::None))?;
        let busy = world
            .get_resource::<HumanAis>()
            .and_then(|a| a.0.get(&npc))
            .and_then(|c| c.manager.current_objective())
            .is_some_and(|o| matches!(o.kind, Kind::FindSafety(_) | Kind::Combat(_)));
        if busy {
            return None;
        }
        chars
            .iter()
            .copied()
            .find(|&p| team_of(world, p) != team && able(p) == Some(hull))
            .map(|p| (npc, p))
    })
}

/// The flags a welcome must have.
fn welcome_flags(world: &World, npc: Entity, place: &ChatterPlace) -> Vec<String> {
    let mut out = vec!["enteroutpost".to_owned()];
    let abandoned = place.location_type.eq_ignore_ascii_case("abandoned");
    if !abandoned {
        out.push("outpostnpc".to_owned());
        if let Some(o) = crate::sim::npcs::outpost_opinion(world) {
            if o < OPINION[0] {
                out.push("lowreputation".to_owned());
            } else if o > OPINION[1] {
                out.push("highreputation".to_owned());
            }
        }
    }
    if let Some(n) = world.get::<crate::sim::npcs::OutpostNpc>(npc) {
        out.extend(n.tags.iter().map(|t| t.trim().to_lowercase()));
    }
    out
}

/// One tick of the small talk.
pub(crate) fn update(sim: &mut Simulation) {
    let Some(mut st) = sim.world_mut().remove_resource::<Chatter>() else {
        return;
    };
    step(sim, &mut st);
    sim.world_mut().insert_resource(st);
}

fn step(sim: &mut Simulation, st: &mut Chatter) {
    let Some(place) = st.place.clone() else {
        return;
    };
    if st.talks.is_empty() || !sim.world().contains_resource::<HumanAis>() {
        return;
    }
    let dt = STEP as f32;
    let mut rng = sim.world().resource::<Unsynced>().0.clone();
    let timer = st
        .timer
        .get_or_insert_with(|| range_f32(&mut rng, FIRST[0], FIRST[1]));
    *timer -= dt;
    let due = *timer <= 0.0;
    if due {
        st.timer = Some(range_f32(&mut rng, INTERVAL[0], INTERVAL[1]));
    }
    let talks = Arc::clone(&st.talks);
    let mut run = |sim: &Simulation, free: Vec<Entity>, wanted: &[String], st: &mut Chatter| {
        let options: Vec<(usize, &Talk)> = talks
            .iter()
            .enumerate()
            .filter(|(_, t)| wanted.iter().all(|f| t.flags.contains(f)))
            .collect();
        let fact = |k: &str| matches!(sim.event_metadata(k), Some(MetaValue::Bool(true)));
        let mut cast = Cast {
            world: sim.world(),
            place: &place,
            fact: &fact,
            intensity: sim.intensity().current,
            now: sim.world().resource::<TickCount>().0 as f64 * STEP,
            free,
            taken: Vec::new(),
        };
        let (lines, opening) = compose(&mut cast, &mut rng, &options, &st.last);
        if let Some(o) = opening {
            st.last.push_front(o);
            st.last.truncate(REMEMBERED);
        }
        for (e, text) in lines {
            if let Some(id) = items::id_of(sim.world(), e) {
                st.pending.push_back((id, text));
            }
        }
    };
    if due {
        run(sim, talkers(sim.world()), &[], st);
    }
    match st.greeter {
        None => {
            if let Some((npc, visitor)) = meeting(sim.world()) {
                let flags = welcome_flags(sim.world(), npc, &place);
                run(sim, vec![npc, visitor], &flags, st);
                st.greeter = items::id_of(sim.world(), npc);
            }
        }
        Some(g) => {
            if items::entity_of(sim.world(), g).is_none() {
                st.greeter = None;
            }
        }
    }
    sim.world_mut().resource_mut::<Unsynced>().0 = rng;
    // The lines, one after another.
    if st.pending.is_empty() {
        return;
    }
    st.line_timer -= dt;
    if st.line_timer > 0.0 {
        return;
    }
    let Some((who, line)) = st.pending.pop_front() else {
        return;
    };
    if super::impediment_of(sim.world(), who) >= 100.0 {
        st.pending.clear();
        return;
    }
    if !st.pending.is_empty() {
        let time = line.chars().count() as f32 * TIME_PER_LETTER;
        st.line_timer = time.clamp(LINE_TIME[0], LINE_TIME[1]);
    }
    sim.speak(who, &line, None, 0.0, None, 0.0);
}

impl Simulation {
    /// Whether a mission makes swimming around the outpost too dangerous for
    /// bots that explore (`ai-objectives.md` §17.7).
    pub fn forbid_trips(&mut self, forbidden: bool) {
        self.world_mut()
            .insert_resource(crate::sim::ai::objectives::trip::TripsForbidden(forbidden));
    }

    /// The conversations of the game's language.
    pub fn set_conversations(&mut self, talks: Vec<Talk>) {
        let mut st = self
            .world_mut()
            .remove_resource::<Chatter>()
            .unwrap_or_default();
        st.talks = Arc::new(talks);
        self.world_mut().insert_resource(st);
    }

    /// Lets the crew and outpost people chat during this round.
    pub fn allow_chatter(&mut self, place: ChatterPlace) {
        let mut st = self
            .world_mut()
            .remove_resource::<Chatter>()
            .unwrap_or_default();
        st.place = Some(place);
        self.world_mut().insert_resource(st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_and_new_conversations_are_preferred() {
        let plain = Talk::default();
        let special = Talk {
            flags: vec!["a".into(), "b".into()],
            ..Talk::default()
        };
        assert_eq!(weight(&plain, None), 10.0);
        assert_eq!(weight(&special, None), 90.0);
        assert_eq!(weight(&plain, Some(0)), 1.0);
        assert!((weight(&plain, Some(3)) - 1.75).abs() < 1e-6);
    }
}
