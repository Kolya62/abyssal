// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of the player's outposts: kept between visits, put to work,
//! learning while they work.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §5–§6.

use abyssal_content::jobs::InfoIdCounter;
use abyssal_content::jobs::SkillSettings;
use abyssal_core::collections::HashMap;
use abyssal_core::random::{MtRandom, weighted_index};
use abyssal_formats::save::session::{CharacterInfo, Skill};
use abyssal_sim::sim::events::world::EventWorld;
use abyssal_sim::{EntityId, Simulation, World};
use abyssal_xml::format::float_s;
use abyssal_xml::{RawElement, values};

use crate::campaign::capture::{self, ItemIndex, Records};
use crate::campaign::live::Live;
use crate::campaign::origins::OriginMarks;
use crate::map::{CampaignMap, Location};
use crate::round::crew::{self, record_from_info};
use crate::round::npcs::npc_info;
use crate::round::{RoundContent, RoundView};

/// The element in a save.
pub(crate) const ELEMENT: &str = "OutpostDwellerManager";
const PERSON: &str = "OutpostDwellerInfo";
/// The job of inhabitants without one of their own.
const COMMON_JOB: &str = "outpostdweller";
/// The people that come to an outpost of the player.
const NEWCOMERS: &str = "playeroutpostnpcs";
/// Whoever comes when nobody is defined for that.
const ANYBODY: (&str, &str) = ("outpostnpcs1", "commoner");
/// Matches original behaviour: a skill grows by no more than this in a
/// world step.
const MOST_GAIN: f32 = 2.0;
/// Nobody learns more than this by working.
const MOST_SKILL: f32 = 100.0;

/// An inhabitant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dweller {
    /// The person.
    pub person: CharacterInfo,
    /// The id of the workstation they work at; 0: none.
    pub station: i32,
    /// World steps for which they do not work; below 0: until told
    /// otherwise.
    pub off_work: i32,
    /// Why (text); empty: the ordinary one.
    pub reason: String,
    /// The skill the work teaches, and how much of it in a world step.
    pub learns: (String, f32),
    source: Option<RawElement>,
}

/// The inhabitants of an outpost.
#[derive(Debug, Clone, PartialEq)]
pub struct Dwellers {
    /// They are not known yet: the first visit makes them.
    pub unknown: bool,
    /// The people.
    pub list: Vec<Dweller>,
    /// People who have come, and of whom nothing is known yet.
    newcomers: i32,
    /// The player is there; how many should live there when they leave.
    wanted: Option<i32>,
    /// The element they were loaded from, without them.
    source: Option<RawElement>,
}

impl Default for Dwellers {
    fn default() -> Self {
        Self {
            unknown: true,
            list: Vec::new(),
            newcomers: 0,
            wanted: None,
            source: None,
        }
    }
}

impl Dweller {
    /// Somebody who has just moved in.
    pub(super) fn new(person: CharacterInfo) -> Self {
        Self {
            person,
            ..Self::default()
        }
    }

    fn read(mut el: RawElement, errors: &mut Vec<String>) -> Option<Self> {
        let person = crate::map::save::cut(&mut el, |e| e.is("Character")).pop();
        let person = match person.map(CharacterInfo::from_element) {
            Some(Ok(p)) => p,
            Some(Err(e)) => {
                errors.push(format!("an inhabitant: {e}"));
                return None;
            }
            None => {
                errors.push("an inhabitant without a person".to_owned());
                return None;
            }
        };
        let text = |name: &str| el.attr(name).unwrap_or("").trim().to_owned();
        let int = |name: &str| values::parse_i32(&text(name)).unwrap_or(0);
        Some(Self {
            person,
            station: int("assignedworkstationid"),
            off_work: int("workshiftsunavailable"),
            reason: text("unavailabilityreason"),
            learns: (
                text("skilltogainperworldstep"),
                text("skillincreaseperworldstep").parse().unwrap_or(0.0),
            ),
            source: Some(el),
        })
    }

    fn write(&self) -> RawElement {
        let mut el = self
            .source
            .clone()
            .unwrap_or_else(|| RawElement::new(PERSON));
        let number = |n: i32| if n == 0 { String::new() } else { n.to_string() };
        for (name, value) in [
            ("AssignedWorkstationId", number(self.station)),
            ("WorkShiftsUnavailable", number(self.off_work)),
            ("UnavailabilityReason", self.reason.clone()),
            ("SkillToGainPerWorldStep", self.learns.0.clone()),
            (
                "SkillIncreasePerWorldStep",
                if self.learns.1 == 0.0 {
                    String::new()
                } else {
                    float_s(self.learns.1)
                },
            ),
        ] {
            if value.is_empty() {
                el.remove_attr(name);
            } else {
                el.set_attr(name, value);
            }
        }
        el.push(self.person.to_element());
        el
    }

    /// The level of a skill.
    pub fn skill(&self, name: &str) -> f32 {
        let skills = self.person.job.iter().flat_map(|j| &j.skills);
        { skills }
            .find(|s| s.identifier.eq_ignore_ascii_case(name))
            .map_or(0.0, |s| s.level)
    }

    /// A world step of work.
    fn learn(&mut self, settings: &SkillSettings) {
        let (skill, gain) = &self.learns;
        if skill.is_empty() || *gain <= 0.0 || self.off_work != 0 {
            return;
        }
        let level = self.skill(skill);
        let more = settings.increase(level, *gain, MOST_GAIN);
        let Some(job) = &mut self.person.job else {
            return;
        };
        let known = job.skills.iter_mut();
        match { known }.find(|s| s.identifier.eq_ignore_ascii_case(skill)) {
            Some(s) => s.level = (s.level + more).min(MOST_SKILL.max(s.level)),
            None => job.skills.push(Skill {
                identifier: skill.clone(),
                level: more,
                ..Skill::default()
            }),
        }
    }

    /// Their work is over for now.
    fn stop_working(&mut self) {
        self.station = 0;
        self.learns = Default::default();
    }
}

impl Dwellers {
    /// Reads the saved element.
    pub(crate) fn read(mut el: RawElement, errors: &mut Vec<String>) -> Self {
        let people = crate::map::save::cut(&mut el, |e| e.is(PERSON));
        let status = el.attr("npcspawnstatus").unwrap_or("").trim().to_owned();
        Self {
            unknown: status.is_empty() || status.eq_ignore_ascii_case("GenerateNPCs"),
            list: people
                .into_iter()
                .filter_map(|p| Dweller::read(p, errors))
                .collect(),
            newcomers: 0,
            wanted: None,
            source: Some(el),
        }
    }

    /// The element for a save.
    pub(crate) fn write(&self) -> RawElement {
        let source = self.source.clone();
        let mut el = source.unwrap_or_else(|| RawElement::new(ELEMENT));
        if self.unknown {
            el.remove_attr("NPCSpawnStatus");
        } else {
            el.set_attr("NPCSpawnStatus", "UseSavedNPCs");
        }
        for d in &self.list {
            el.push(d.write());
        }
        el
    }

    /// How many live there; none: nobody knows yet.
    pub fn count(&self) -> Option<i32> {
        (!self.unknown).then_some(match self.wanted {
            Some(n) => n,
            None => self.list.len() as i32 + self.newcomers,
        })
    }

    /// The player is there with so many people.
    pub(super) fn begin_visit(&mut self, count: i32) {
        self.unknown = false;
        self.wanted = Some(count);
    }

    /// Somebody moved in or out while the player is there.
    pub(super) fn visit_changed(&mut self, by: i32) {
        if let Some(wanted) = &mut self.wanted {
            *wanted = (*wanted + by).max(0);
        }
    }

    /// Changes how many live there. Those without work go first. While the
    /// player is there nobody comes or goes yet. Returns the workstations
    /// where nobody works any more.
    pub(super) fn set_count(&mut self, count: i32) -> Vec<i32> {
        let count = count.max(0);
        if self.unknown {
            return Vec::new();
        }
        if let Some(wanted) = &mut self.wanted {
            *wanted = count;
            return Vec::new();
        }
        let now = self.list.len() as i32 + self.newcomers;
        let mut idle = Vec::new();
        if count >= now {
            self.newcomers += count - now;
            return idle;
        }
        let mut fewer = now - count;
        let new = fewer.min(self.newcomers);
        self.newcomers -= new;
        fewer -= new;
        for _ in 0..fewer {
            let free = self.list.iter().rposition(|d| d.station == 0);
            let Some(k) = free.or_else(|| self.list.len().checked_sub(1)) else {
                break;
            };
            let gone = self.list.remove(k);
            if gone.station != 0 && !self.list.iter().any(|d| d.station == gone.station) {
                idle.push(gone.station);
            }
        }
        idle
    }

    /// The mean skill of those at a workstation.
    pub(super) fn skill_at(&self, station: i32, skill: &str) -> f32 {
        let here = self.list.iter().filter(|d| d.station == station);
        let levels: Vec<f32> = here.map(|d| d.skill(skill)).collect();
        if levels.is_empty() {
            return 0.0;
        }
        levels.iter().sum::<f32>() / levels.len() as f32
    }

    /// The end of a world step: who works learns, who rests has rested.
    pub(super) fn step(&mut self, settings: &SkillSettings) {
        for d in &mut self.list {
            d.learn(settings);
            if d.off_work > 0 {
                d.off_work -= 1;
                if d.off_work == 0 {
                    d.reason.clear();
                }
            }
        }
    }
}

/// An inhabitant while the player is there.
#[derive(Debug, Clone)]
pub struct Living {
    /// The character.
    pub character: EntityId,
    /// What is kept of them; the person as the visit began.
    pub data: Dweller,
}

/// Those who have come get names and faces.
pub fn introduce(
    content: &RoundContent,
    map: &mut CampaignMap,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
) {
    for loc in &mut map.locations {
        let Some(o) = loc.outpost.as_mut().filter(|o| o.player_owned) else {
            continue;
        };
        for _ in 0..std::mem::take(&mut o.dwellers.newcomers) {
            if let Some(d) = newcomer(content, ids, rng) {
                o.dwellers.list.push(d);
            }
        }
    }
}

/// Somebody as they are written down.
pub(super) fn record_of(
    content: &RoundContent,
    info: &abyssal_content::jobs::CharacterInfo,
    index: i32,
) -> CharacterInfo {
    record_from_info(info, index, &job_names(content))
}

pub(super) fn job_names(content: &RoundContent) -> impl Fn(&str) -> String + '_ {
    |id: &str| {
        let name = content.texts.current.get_pinned(&format!("JobName.{id}"));
        name.map_or_else(|| id.to_owned(), str::to_owned)
    }
}

fn newcomer(
    content: &RoundContent,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
) -> Option<Dweller> {
    let sets = &content.outposts.npc_sets;
    let all: Vec<_> = { sets.sets.iter() }
        .filter(|s| s.identifier.eq_ignore_ascii_case(NEWCOMERS))
        .flat_map(|s| &s.npcs)
        .collect();
    let weights: Vec<f32> = all.iter().map(|p| p.commonness).collect();
    let prefab = match weighted_index(rng, &weights) {
        Some(i) => all[i],
        None => sets.find(ANYBODY.0, ANYBODY.1)?,
    };
    let info = npc_info(content, prefab, ids, rng, &mut Vec::new());
    let mut person = record_from_info(&info, -1, &job_names(content));
    person.npc_set_id = Some(prefab.npc_set.clone());
    person.npc_id = Some(prefab.identifier.clone());
    Some(Dweller {
        person,
        ..Dweller::default()
    })
}

/// The inhabitants of the round's outpost become the player's people.
pub fn convert(round: &mut RoundView<'_>, content: &RoundContent) {
    let common = content.crew.jobs.get(COMMON_JOB).cloned();
    let mut living = Vec::new();
    for (id, _) in &round.info.npcs {
        if !round
            .sim
            .character_brief(*id)
            .is_some_and(|b| b.alive && !b.removed)
        {
            continue;
        }
        round.sim.make_dweller(*id, common.as_ref());
        if let Some(info) = round.sim.character_info(*id) {
            living.push(Living {
                character: *id,
                data: Dweller {
                    person: record_from_info(info, -1, &job_names(content)),
                    ..Dweller::default()
                },
            });
        }
    }
    let count = living.len() as i32;
    round.campaign.dwellers = living;
    if let Some(o) = here(round) {
        o.dwellers.begin_visit(count);
    }
}

/// The outpost is not the player's any more.
pub fn let_go(round: &mut RoundView<'_>) {
    for d in std::mem::take(&mut round.campaign.dwellers) {
        round.sim.set_workplace(d.character, None);
    }
}

fn here<'a>(round: &'a mut RoundView<'_>) -> Option<&'a mut super::Outpost> {
    let at = round.campaign.level.start?;
    let session = round.session.as_deref_mut()?;
    session.map.locations.get_mut(at)?.outpost.as_deref_mut()
}

/// A place to stand at an item.
fn beside(
    sim: &Simulation,
    item: EntityId,
    origin: [f32; 2],
    hulls: &[(EntityId, [f32; 4])],
) -> Option<[f32; 2]> {
    // Matches original behaviour: so high above the floor stand those who
    // come through a spawn point.
    const ABOVE_FLOOR: f32 = 110.0;
    let r = sim.item_draw_state(item)?.rect.center();
    let p = [origin[0] + r[0], origin[1] + r[1]];
    let room = hulls
        .iter()
        .find(|(_, h)| p[0] >= h[0] && p[0] <= h[0] + h[2] && p[1] <= h[1] && p[1] >= h[1] - h[3]);
    room.map(|(_, h)| [p[0], h[1] - h[3] + ABOVE_FLOOR])
}

/// Everybody who lives in the player's outpost comes into the round.
/// Returns them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn(
    content: &RoundContent,
    sim: &mut Simulation,
    world: &World,
    sub: usize,
    module_tags: &[(EntityId, Vec<String>)],
    location: &mut Location,
    ids: &mut InfoIdCounter,
    from: crew::SavedFrom<'_>,
    sources: &mut HashMap<EntityId, RawElement>,
    issues: &mut Vec<String>,
) -> Vec<Living> {
    let Some(outpost) = &mut location.outpost else {
        return Vec::new();
    };
    let hulls = crate::round::npcs::hull_rects(sim, world, &[sub]);
    let points = sim.world().get_resource::<EventWorld>();
    let points = points.map_or_else(Vec::new, |w| w.waypoints.clone());
    let origin = abyssal_sim::sim::weapons::sub_origin(sim.world(), sub);
    let place = |p: &abyssal_sim::sim::events::world::EventWayPoint| {
        [origin[0] + p.local[0], origin[1] + p.local[1]]
    };
    let mut rng = sim.unsynced();
    let mut out = Vec::new();
    for d in std::mem::take(&mut outpost.dwellers.list) {
        let p = &d.person;
        let mut problems = Vec::new();
        let characters = &content.characters;
        let info =
            crew::info_from_record(p, characters, &content.crew, ids, &mut rng, &mut problems);
        let prefab = p.npc_set_id.as_deref().zip(p.npc_id.as_deref());
        let prefab = prefab
            .and_then(|(set, id)| content.outposts.npc_sets.find(set, id))
            .cloned();
        let none = Vec::new();
        let (modules, tags) = prefab
            .as_ref()
            .map_or((&none, &none), |p| (&p.module_flags, &p.spawn_point_tags));
        let point = crate::round::npcs::find_spawn_point(
            &points,
            &place,
            &hulls,
            module_tags,
            &[sub],
            modules,
            tags,
            false,
            &mut rng,
        );
        let at = { points.iter() }
            .find(|w| Some(w.id) == point)
            .map(place)
            .or_else(|| {
                hulls
                    .first()
                    .map(|(_, r)| [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0])
            });
        let Some(mut at) = at else {
            issues.push("the outpost has no room for its people".to_owned());
            break;
        };
        // Who works is at work.
        let station = sim.workstation(d.station);
        if d.station != 0 && station.is_none() {
            problems.push(format!("there is no workstation {}", d.station));
        }
        if let Some(floor) = station.and_then(|s| beside(sim, s, origin, &hulls)) {
            at = floor;
        }
        sim.set_unsynced(rng.clone());
        let id = match sim.spawn_with_info(characters, info, at) {
            Ok(id) => id,
            Err(e) => {
                issues.push(format!("inhabitant {}: {e}", p.name));
                continue;
            }
        };
        if let Some(h) = &p.health {
            problems.extend(sim.load_saved_health(
                id,
                &crew::saved_afflictions(h),
                &crew::severed_joints(h),
            ));
        }
        match (&p.inventory, &prefab) {
            (Some(inv), _) => {
                problems.extend(crew::restore_inventory(
                    sim,
                    id,
                    inv,
                    from,
                    Some(sub),
                    at,
                    sources,
                ));
            }
            (None, Some(prefab)) => sim.initialize_hired_npc(id, prefab, None),
            (None, None) => sim.initialize_crew_member(id, None),
        }
        sim.make_dweller(id, None);
        if station.is_some() {
            sim.set_workplace(id, station);
        }
        for e in problems {
            tracing::warn!("inhabitant {}: {e}", p.name);
            issues.push(e);
        }
        rng = sim.unsynced();
        out.push(Living {
            character: id,
            data: Dweller {
                station: if station.is_some() { d.station } else { 0 },
                ..d
            },
        });
    }
    sim.set_unsynced(rng);
    outpost.dwellers.begin_visit(out.len() as i32);
    location.base_population = out.len() as i32;
    // How many there were at first is not asked of the player's outposts.
    location.initial_population = -1;
    out
}

/// The player leaves: who lives there is written down.
pub fn leave(round: &mut RoundView<'_>, content: &RoundContent) {
    let owned = here(round).is_some_and(|o| o.player_owned);
    if !owned || round.campaign.dwellers.is_empty() && !round.campaign.team1_outpost {
        return;
    }
    let items = ItemIndex::new(round.sim.item_saves());
    let live = Live::new(round.sim, &content.prefabs);
    let origins = OriginMarks::default();
    let records = Records {
        items: &items,
        sources: &round.campaign.item_sources,
        live: &live,
        origins: &origins,
    };
    let names = job_names(content);
    let mut list = Vec::new();
    for d in &round.campaign.dwellers {
        let id = d.character;
        let alive = round.sim.character_brief(id);
        if !alive.is_some_and(|b| b.alive && !b.removed) {
            continue;
        }
        let mut kept = d.data.clone();
        let info = round.sim.character_info(id).cloned().map(|mut i| {
            i.job = round.sim.own_job(id);
            i.start_items_given = true;
            i
        });
        let person = &mut kept.person;
        capture::update_person(person, round.sim, id, info.as_ref(), &records, &names);
        kept.station = round.sim.workplace(id).map_or(0, |(_, station)| station);
        if kept.station == 0 {
            kept.stop_working();
        } else if let Some(s) = round.sim.station_at(kept.station) {
            kept.learns = (s.skill.clone(), s.skill_gain);
        }
        list.push(kept);
    }
    let Some(o) = here(round) else { return };
    let wanted = o.dwellers.wanted.take();
    o.dwellers.list = list;
    o.dwellers.unknown = false;
    // What events of the round did to the population.
    if let Some(n) = wanted {
        let idle = o.dwellers.set_count(n);
        o.close_stations(&idle);
    }
    let count = o.dwellers.count().unwrap_or(0);
    if let Some(at) = round.campaign.level.start
        && let Some(s) = round.session.as_deref_mut()
        && let Some(l) = s.map.locations.get_mut(at)
    {
        l.base_population = count;
        l.initial_population = -1;
    }
}

/// Somebody who lived there died or left: they are not counted any more.
pub fn count_living(round: &mut RoundView<'_>) {
    let before = round.campaign.dwellers.len();
    let sim = &round.sim;
    round.campaign.dwellers.retain(|d| {
        let brief = sim.character_brief(d.character);
        brief.is_some_and(|b| b.alive && !b.removed)
    });
    let fewer = (before - round.campaign.dwellers.len()) as i32;
    if fewer > 0
        && let Some(o) = here(round)
        && let Some(w) = &mut o.dwellers.wanted
    {
        *w = (*w - fewer).max(0);
    }
}

impl super::Outpost {
    /// Nobody works at these stations any more.
    pub(super) fn close_stations(&mut self, ids: &[i32]) {
        for g in &mut self.generators {
            if ids.contains(&g.id) {
                g.active = false;
            }
        }
    }
}
