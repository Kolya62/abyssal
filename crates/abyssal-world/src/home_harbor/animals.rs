// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creatures that live in an outpost: they are there again at the next
//! visit, and those in pens grow, multiply, starve.
//!
//! Rules: `docs/specs/home-harbor/09-animals.md` §4, §5.

use abyssal_content::home_harbor::animals::{Animals, Beast, compound};
use abyssal_core::collections::HashMap;
use abyssal_core::random::{MtRandom, random_index, range_f32, value};
use abyssal_formats::save::session as saved;
use abyssal_sim::EntityId;
use abyssal_sim::outpost::PlacedModuleInfo;
use abyssal_sim::sim::makers::animals::Pen;
use abyssal_xml::{RawElement, values};

use super::dwellers::job_names;
use crate::campaign::capture::{ItemIndex, Records};
use crate::campaign::creatures;
use crate::campaign::live::Live;
use crate::campaign::origins::OriginMarks;
use crate::map::save::cut;
use crate::round::{RoundContent, RoundView};

/// The element in the save.
pub(super) const ELEMENT: &str = "OutpostCreatureManager";
const LIST: &str = "SavedCreatures";
const ONE: &str = "OutpostCreatureInfo";
const BODY: &str = "Character";
/// Starving kills with an affliction this strong.
const DEADLY: f32 = 1000.0;

/// A creature of the outpost.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Resident {
    /// It, while the player is there.
    character: Option<EntityId>,
    record: saved::Creature,
    /// Its module (-1: none) and where in it.
    module: i32,
    at: [f32; 2],
    /// World steps it has been there.
    steps: i32,
    /// How many of them it had been there when its last young was born; -1:
    /// it had none.
    birth: i32,
    source: Option<RawElement>,
}

/// The creatures of an outpost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Creatures {
    /// The world step they were counted in last.
    last_step: Option<i32>,
    list: Vec<Resident>,
    source: Option<RawElement>,
}

impl Resident {
    fn new(record: saved::Creature) -> Self {
        Self {
            character: None,
            record,
            module: -1,
            at: [0.0; 2],
            steps: 0,
            birth: -1,
            source: None,
        }
    }

    fn read(mut el: RawElement, errors: &mut Vec<String>) -> Option<Self> {
        let body = cut(&mut el, |e| e.is(BODY)).into_iter().next();
        let record = body.map(saved::Creature::from_element);
        let record = match record {
            Some(Ok(Some(r))) => r,
            Some(Err(e)) => {
                errors.push(format!("creature of an outpost: {e}"));
                return None;
            }
            _ => {
                errors.push("creature of an outpost without data".to_owned());
                return None;
            }
        };
        let int = |name: &str, d: i32| {
            let v = el.attr(name).and_then(|v| values::parse_i32(v).ok());
            v.unwrap_or(d)
        };
        let at = el.attr("PositionRelativeToModule");
        Some(Self {
            module: int("ModuleIndex", -1),
            at: at
                .and_then(|v| values::parse_vec2(v).ok())
                .unwrap_or_default(),
            steps: int("WorldStepsInOutpost", 0),
            birth: int("LastReproductionWorldStep", -1),
            source: Some(el),
            ..Self::new(record)
        })
    }

    fn write(&self) -> RawElement {
        let mut el = self.source.clone().unwrap_or_else(|| RawElement::new(ONE));
        el.set_attr("WorldStepsInOutpost", self.steps.to_string());
        el.set_attr("LastReproductionWorldStep", self.birth.to_string());
        if self.module >= 0 {
            let at = self.at.map(abyssal_xml::format::float_s).join(",");
            el.set_attr("ModuleIndex", self.module.to_string());
            el.set_attr("PositionRelativeToModule", at);
        } else {
            el.remove_attr("ModuleIndex");
            el.remove_attr("PositionRelativeToModule");
        }
        let mut body = self.record.to_element();
        if !body.is(BODY) {
            body.set_name(BODY);
        }
        el.push(body);
        el
    }

    /// World steps since its last young, or since it came.
    fn waited(&self) -> i32 {
        if self.birth < 0 {
            self.steps
        } else {
            self.steps - self.birth
        }
    }
}

impl Creatures {
    /// From the location's element.
    pub(super) fn read(mut el: RawElement, errors: &mut Vec<String>) -> Self {
        let lists = cut(&mut el, |e| e.is(LIST));
        let all = lists.iter().flat_map(RawElement::elements);
        let list = all.filter_map(|(_, e)| Resident::read(e.clone(), errors));
        Self {
            list: list.collect(),
            last_step: el
                .attr("lastWorldStepCount")
                .and_then(|v| values::parse_i32(v).ok()),
            source: Some(el),
        }
    }

    /// The element for the save; none while there is nothing to say. The
    /// original writes the world step of the save instead of the one they
    /// were counted in, and so forgets steps when a game is loaded.
    pub(super) fn write(&self) -> Option<RawElement> {
        if self.source.is_none() && self.list.is_empty() {
            return None;
        }
        let source = self.source.clone();
        let mut el = source.unwrap_or_else(|| RawElement::new(ELEMENT));
        if let Some(step) = self.last_step {
            el.set_attr("lastWorldStepCount", step.to_string());
        }
        let mut list = RawElement::new(LIST);
        for r in &self.list {
            list.push(r.write());
        }
        el.push(list);
        Some(el)
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Nobody is there.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn of(&mut self, id: EntityId) -> &mut Resident {
        let known = self.list.iter().position(|r| r.character == Some(id));
        let i = known.unwrap_or_else(|| {
            self.list.push(Resident {
                character: Some(id),
                ..Resident::new(saved::Creature::default())
            });
            self.list.len() - 1
        });
        &mut self.list[i]
    }
}

/// The player comes: the creatures are where they were, and a while older.
pub(crate) fn arrive(round: &mut RoundView<'_>, content: &RoundContent) {
    let (Some(sub), Some(at)) = (round.level.start_outpost, round.campaign.level.start) else {
        return;
    };
    let modules = round.level.start_outpost_record();
    let modules: Vec<PlacedModuleInfo> = modules.map_or_else(Vec::new, |r| r.modules.clone());
    let origin = round.sim.physics().submarine_world_position(sub);
    let origin = origin.unwrap_or_default();
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let now = session.map.world_step_count;
    let version = session.saved_version();
    let Some(loc) = session.map.locations.get_mut(at) else {
        return;
    };
    let Some(all) = loc.outpost.as_mut().map(|o| &mut o.creatures) else {
        return;
    };
    let mut issues = Vec::new();
    let mut sources = std::mem::take(&mut round.campaign.item_sources);
    let points = round.sim.waypoints();
    let entry = { points.iter() }.find(|p| p.human && p.sub == sub).cloned();
    for r in &mut all.list {
        let home = usize::try_from(r.module).ok();
        let home = home.and_then(|m| modules.iter().find(|x| x.index == m));
        let (base, off) = match home {
            Some(m) => (m.moved, r.at),
            None => ([0.0; 2], r.record.save_position.unwrap_or_default()),
        };
        let place = [0, 1].map(|k| origin[k] + base[k] + off[k]);
        let info_ids = &mut session.info_ids;
        let sim = &mut *round.sim;
        let from = (info_ids, version);
        let made = creatures::revive(
            content,
            from,
            sim,
            &r.record,
            place,
            None,
            &mut sources,
            &mut issues,
        );
        r.character = made;
        // Its room may be gone.
        let lost = made.filter(|&id| sim.character_brief(id).is_some_and(|b| b.hull.is_none()));
        if let (Some(id), Some(p)) = (lost, &entry) {
            let to = sim.spawn_point_position(p);
            sim.teleport_character(id, to);
        }
    }
    let passed = all.last_step.map_or(0, |last| now - last);
    for r in &mut all.list {
        r.steps += passed;
    }
    all.last_step = Some(now);
    round.campaign.item_sources = sources;
    for i in issues {
        tracing::warn!("outpost creatures: {i}");
    }
    tend(round, content, now);
}

/// Every pen that has not been looked after in this world step.
fn tend(round: &mut RoundView<'_>, content: &RoundContent, now: i32) {
    let Some(sub) = round.level.start_outpost else {
        return;
    };
    let parts = super::counting::parts_of(round.sim, round.level, sub);
    let mut rng = round.sim.unsynced();
    for pen in round.sim.pens(&parts) {
        // Not in the original, where they get up angry when no world step
        // has passed.
        round.sim.quiet_pen(&pen);
        let passed = now - pen.step.unwrap_or(now);
        if passed <= 0 && pen.step.is_some() {
            continue;
        }
        if passed > 0 {
            grow(round, content, &pen, &mut rng);
        }
        // Who has come and gone since.
        let same = |p: &Pen| (p.item, p.part) == (pen.item, pen.part);
        let Some(pen) = round.sim.pens(&parts).into_iter().find(same) else {
            continue;
        };
        starve(round, content, &pen, (passed, now), &mut rng);
    }
    round.sim.set_unsynced(rng);
}

fn kind_of<'a>(
    def: &'a Animals,
    (_, species, group): &(EntityId, String, String),
) -> Option<&'a Beast> {
    def.kind(species, group)
}

fn residents<'a>(round: &'a mut RoundView<'_>) -> Option<&'a mut Creatures> {
    let at = round.campaign.level.start?;
    let session = round.session.as_deref_mut()?;
    let outpost = session.map.locations.get_mut(at)?.outpost.as_mut()?;
    Some(&mut outpost.creatures)
}

/// A seed for a new creature.
fn seed(rng: &mut MtRandom) -> String {
    let letters = (0..8).map(|_| (b'A' + (value(rng) * 25.99) as u8) as char);
    letters.collect()
}

/// Young ones grow up, and there are new young ones.
fn grow(round: &mut RoundView<'_>, content: &RoundContent, pen: &Pen, rng: &mut MtRandom) {
    let mut herd = pen.beasts.clone();
    let mut grown = Vec::new();
    herd.retain(|b| {
        let into = kind_of(&pen.def, b).and_then(|k| k.grows.clone());
        let steps = residents(round).map_or(0, |r| r.of(b.0).steps);
        match into {
            Some((into, after)) if steps >= after => {
                grown.push((b.0, into));
                false
            }
            _ => true,
        }
    });
    for (id, into) in grown {
        let Some(at) = round.sim.character_brief(id).map(|b| b.position) else {
            continue;
        };
        if let Err(e) = round
            .sim
            .spawn_creature(&content.characters, &into, at, &seed(rng))
        {
            tracing::warn!("farm: \"{into}\": {e}");
            continue;
        }
        round.sim.remove_character(id);
    }
    for beast in &pen.def.beasts {
        let is = |b: &&(EntityId, String, String)| beast.is(&b.1, &b.2);
        let able: Vec<EntityId> = herd.iter().filter(is).map(|b| b.0).collect();
        for group in able.chunks_exact(beast.births.group.max(1)) {
            let waited = |r: &mut Creatures| group.iter().map(|&id| r.of(id).waited()).min();
            let waited = residents(round).and_then(waited).unwrap_or(0);
            let late = waited - beast.births.after;
            if late < 0 || value(rng) > compound(beast.births.chance, late) {
                continue;
            }
            let Some(at) = round.sim.character_brief(group[0]).map(|b| b.position) else {
                continue;
            };
            match round
                .sim
                .spawn_creature(&content.characters, &beast.species, at, &seed(rng))
            {
                Ok(young) => round.sim.welcome_beast(young),
                Err(e) => tracing::warn!("farm: \"{}\": {e}", beast.species),
            }
            if let Some(r) = residents(round) {
                for &id in group {
                    let r = r.of(id);
                    r.birth = r.steps;
                }
            }
        }
    }
}

/// What they eat may have run out: some of the hungry die, some get angry.
fn starve(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    pen: &Pen,
    (steps, now): (i32, i32),
    rng: &mut MtRandom,
) {
    let herd = pen.beasts.iter().filter_map(|b| kind_of(&pen.def, b));
    let eaten = pen.def.eaten(herd);
    let at = round.campaign.level.start;
    let have = round.session.as_deref().zip(at).and_then(|(s, at)| {
        let loc = s.map.locations.get(at)?;
        Some(loc.outpost.as_ref()?.amounts(&content.map, loc, at))
    });
    let have = have.unwrap_or_default();
    let of = |r: &str| {
        have.iter()
            .find(|(x, _)| x.eq_ignore_ascii_case(r))
            .map(|h| h.1)
    };
    let short = eaten
        .iter()
        .filter(|(r, need)| of(r).is_some_and(|have| have < *need));
    let short: Vec<String> = short.map(|(r, _)| r.clone()).collect();
    let hungry = |b: &&(EntityId, String, String)| {
        let eats = kind_of(&pen.def, b).and_then(|k| k.eats.as_ref());
        eats.is_some_and(|(r, _)| short.iter().any(|s| s.eq_ignore_ascii_case(r)))
    };
    let mut starving: Vec<EntityId> = pen.beasts.iter().filter(hungry).map(|b| b.0).collect();
    let some = |chance: f32, of: usize, rng: &mut MtRandom| -> usize {
        let of = of as f32;
        let n = of * compound(chance, steps) + range_f32(rng, -1.0, 1.0);
        n.min(of).max(0.0) as usize
    };
    for _ in 0..some(pen.def.kills, starving.len(), rng) {
        let Some(i) = random_index(rng, starving.len()) else {
            break;
        };
        let id = starving.remove(i);
        round.sim.starve_beast(id, DEADLY);
    }
    let mut calm = starving.clone();
    let mut angry = Vec::new();
    for _ in 0..some(pen.def.angers, starving.len(), rng) {
        let Some(i) = random_index(rng, calm.len()) else {
            break;
        };
        angry.push(calm.remove(i));
    }
    round.sim.tend_pen(pen, now, &starving, &angry);
}

/// The player leaves: whoever lives there is written down.
pub(crate) fn leave(round: &mut RoundView<'_>, content: &RoundContent) {
    if residents(round).is_none() {
        return;
    }
    let Some(sub) = round.level.start_outpost else {
        return;
    };
    let known: HashMap<EntityId, Resident> = residents(round)
        .map(|r| std::mem::take(&mut r.list))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| Some((r.character?, r)))
        .collect();
    let parts = super::counting::parts_of(round.sim, round.level, sub);
    let items = ItemIndex::new(round.sim.item_saves());
    let live = Live::new(round.sim, &content.prefabs);
    let origins = OriginMarks::default();
    let names = job_names(content);
    let modules = round.level.start_outpost_record();
    let modules: Vec<PlacedModuleInfo> = modules.map_or_else(Vec::new, |r| r.modules.clone());
    let origin = round.sim.physics().submarine_world_position(sub);
    let origin = origin.unwrap_or_default();
    let mut list = Vec::new();
    for id in round.sim.creatures_of(&parts) {
        let mut r = known
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Resident::new(saved::Creature::default()));
        let records = Records {
            items: &items,
            sources: &round.campaign.item_sources,
            live: &live,
            origins: &origins,
        };
        let old = std::mem::take(&mut r.record);
        let new = creatures::record_of(round.sim, round.records, id, old, &records, &names);
        let Some(new) = new else { continue };
        r.record = new;
        (r.module, r.at) = (-1, [0.0; 2]);
        let brief = round.sim.character_brief(id);
        if let Some(b) = brief.filter(|b| b.hull.is_some()) {
            let at = [b.position[0] - origin[0], b.position[1] - origin[1]];
            let inside = |m: &&PlacedModuleInfo| {
                let p = [at[0] - m.moved[0], at[1] - m.moved[1]].map(|v| v as i32);
                let h = &m.hulls;
                (h.x..=h.right()).contains(&p[0]) && (h.y..=h.top()).contains(&p[1])
            };
            if let Some(m) = modules.iter().find(inside) {
                r.module = m.index as i32;
                r.at = [at[0] - m.moved[0], at[1] - m.moved[1]];
            }
        }
        r.character = None;
        list.push(r);
    }
    let now = round.session.as_deref().map(|s| s.map.world_step_count);
    if let Some(r) = residents(round) {
        r.list = list;
        r.last_step = now.or(r.last_step);
    }
}
