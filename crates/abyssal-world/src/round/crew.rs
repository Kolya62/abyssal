// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign crew between the save and the simulation: saved
//! `<Character>` records turned into character infos and back, new infos,
//! and restoring a spawned member's saved health and inventory.
//!
//! Rules: `docs/specs/character-info.md` §5 (new infos), §12.1–§12.2
//! (reading and writing the record), §10.4 (initialising a spawned
//! member); `docs/specs/save-format.md` §5.9.4 (inventories), §5.9.5
//! (health); `docs/specs/character-health.md` §17.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::appearance::{AttachmentKind, HeadChoice, HeadLooks};
use abyssal_content::jobs::info::{
    InfoHead, InfoIdCounter, Job, JobChoice, NewInfo, Skill, has_specifier_tags,
};
use abyssal_content::jobs::{CharacterInfo, CrewContent, JobPrefab};
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_content::talents::TalentContent;
use abyssal_content::talents::record::{MAX_POINTS, TalentRecord};
use abyssal_content::talents::stats::{StatChange, StatType};
use abyssal_core::random::{GameRng, MtRandom, range_i32};
use abyssal_formats::save::session as saved;
use abyssal_sim::sim::characters::health::saved::SavedAffliction;
use abyssal_sim::sim::info::SpawnPoint;
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_sim::submarine::Version;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::RawElement;

use super::RoundContent;
use crate::campaign::capture;

/// A new character info (`character-info.md` §5) without a simulation:
/// every draw on `rng`.
pub fn create_info(
    characters: &CharacterPrefabs,
    crew: &CrewContent,
    species: &str,
    job: Option<(Arc<JobPrefab>, i32)>,
    name: &str,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
) -> CharacterInfo {
    create_info_with_head(characters, crew, species, job, name, None, ids, rng)
}

/// [`create_info`] with a ready head (the New Game panel's appearance,
/// `campaign-setup.md` §6.4): no head draws when `head` is given.
#[allow(clippy::too_many_arguments)]
pub fn create_info_with_head(
    characters: &CharacterPrefabs,
    crew: &CrewContent,
    species: &str,
    job: Option<(Arc<JobPrefab>, i32)>,
    name: &str,
    head: Option<HeadChoice>,
    ids: &mut InfoIdCounter,
    rng: &mut MtRandom,
) -> CharacterInfo {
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
        head,
        names: crew.names(&species_id),
        traits: &crew.traits,
        name,
        original_name: "",
        job: match job {
            Some((p, v)) => JobChoice::Prefab(p, v),
            None => JobChoice::Random(&crew.jobs),
        },
        pvp: false,
    };
    CharacterInfo::create(new, ids, rng)
}

/// A uniform variant of a job (`campaign-setup.md` §6.1 step 1).
pub fn random_variant(job: &JobPrefab, rng: &mut impl GameRng) -> i32 {
    range_i32(rng, 0, job.variant_count() as i32)
}

/// Turns a saved `<Character>` record into an info (`character-info.md`
/// §12.1–§12.2). Problems are returned as messages; the record never
/// fails here (a missing species was refused by the save reader).
pub fn info_from_record(
    rec: &saved::CharacterInfo,
    characters: &CharacterPrefabs,
    crew: &CrewContent,
    ids: &mut InfoIdCounter,
    unsynced: &mut MtRandom,
    issues: &mut Vec<String>,
) -> CharacterInfo {
    let prefab = characters.get(&rec.species_name);
    if prefab.is_none() {
        issues.push(format!(
            "{}: unknown species \"{}\"",
            rec.name, rec.species_name
        ));
    }
    let specifier = prefab.is_some_and(|p| has_specifier_tags(&p.element));
    let looks = prefab
        .filter(|p| p.has_character_info)
        .and_then(|p| HeadLooks::read(&p.element));
    let species = prefab.map_or(rec.species_name.clone(), |p| p.identifier.clone());
    let head = match (&rec.head, &looks) {
        (Some(h), Some(looks)) if !looks.presets.is_empty() => {
            Some(head_from_record(h, looks, unsynced))
        }
        _ => None,
    };
    let job = rec
        .job
        .as_ref()
        .map(|j| job_from_record(j, crew, &rec.name, unsynced, issues));
    let personality = rec.personality.as_ref().and_then(|p| {
        if p.is_empty() {
            return None;
        }
        match crew.traits.get(p) {
            Some(t) => Some(t.identifier.clone()),
            None => {
                issues.push(format!("{}: unknown personality trait \"{p}\"", rec.name));
                None
            }
        }
    });
    CharacterInfo {
        id: ids.loaded_info(),
        species,
        has_specifier_tags: specifier,
        head,
        name: rec.name.clone(),
        original_name: rec.original_name.clone(),
        job,
        salary: rec.salary,
        personality,
        team: abyssal_content::jobs::Team::None,
        start_items_given: rec.start_items_given,
        experience: rec.experience_points.max(0),
        additional_talent_points: rec.additional_talent_points.clamp(0, MAX_POINTS),
        talents: talents_from_record(rec, &crew.talents),
    }
}

/// The talents and permanent stats of a saved record
/// (`talents/02-trees-and-unlocking.md` §9.1): the stats first, because the
/// migrations of the talents change them.
fn talents_from_record(rec: &saved::CharacterInfo, content: &TalentContent) -> TalentRecord {
    let mut out = TalentRecord {
        refund_points: rec.refund_points.min(MAX_POINTS),
        reset_count: rec.talent_reset_count.clamp(0, MAX_POINTS),
        missions_since_death: rec.missions_completed_since_death,
        ..TalentRecord::default()
    };
    for s in &rec.saved_stats.stats {
        // An unknown type stays in the record and is written back.
        let Some(stat) = StatType::parse(&s.stat_type) else {
            continue;
        };
        let change = StatChange {
            remove_on_death: s.remove_on_death,
            ..StatChange::add(s.value)
        };
        out.saved.change(stat, &s.identifier, change);
    }
    let version = rec.talents.version.map(|v| v.to_string());
    for t in &rec.talents.talents {
        out.load_talent(content, &t.identifier, t.resettable, version.as_deref());
    }
    out
}

/// Writes talents and permanent stats into a record
/// (`save-format.md` §5.9.1, §5.9.3), in the order the character has them.
/// What did not change keeps its source form.
pub fn talents_to_record(info: &CharacterInfo, rec: &mut saved::CharacterInfo) {
    let t = &info.talents;
    rec.talent_reset_count = t.reset_count;
    rec.refund_points = t.refund_points;
    rec.missions_completed_since_death = t.missions_since_death;
    let mut old = std::mem::take(&mut rec.talents.talents);
    for id in t.unlocked.iter() {
        let same = old
            .iter()
            .position(|o| o.identifier.eq_ignore_ascii_case(id));
        let mut talent = match same {
            Some(k) => old.remove(k),
            None => saved::Talent {
                identifier: id.to_owned(),
                ..Default::default()
            },
        };
        talent.resettable = t.resettable.contains(id);
        rec.talents.talents.push(talent);
    }
    let mut old = std::mem::take(&mut rec.saved_stats.stats);
    let mut stats = Vec::new();
    for (stat, s) in t.saved.iter().filter(|(_, s)| s.value != 0.0) {
        let same = old.iter().position(|o| {
            o.stat_type.eq_ignore_ascii_case(stat.name())
                && o.identifier.eq_ignore_ascii_case(&s.identifier)
        });
        let mut out = match same {
            Some(k) => old.remove(k),
            None => saved::SavedStat {
                stat_type: stat.name().to_owned(),
                identifier: s.identifier.clone(),
                ..Default::default()
            },
        };
        out.value = s.value;
        out.remove_on_death = s.remove_on_death;
        stats.push(out);
    }
    // Stat types this version does not know.
    stats.extend(
        old.into_iter()
            .filter(|o| StatType::parse(&o.stat_type).is_none()),
    );
    rec.saved_stats.stats = stats;
    // In another order the places in the source no longer hold.
    let place = |s: Option<usize>| s.unwrap_or(usize::MAX);
    if !rec.talents.talents.is_sorted_by_key(|x| place(x.slot)) {
        for x in &mut rec.talents.talents {
            x.slot = None;
        }
    }
    if !rec.saved_stats.stats.is_sorted_by_key(|x| place(x.slot)) {
        for x in &mut rec.saved_stats.stats {
            x.slot = None;
        }
    }
}

/// The head of a saved record (§12.1): the preset whose tag set equals the
/// saved tags; else, with exactly one saved tag, the first preset containing
/// it; else a random preset (unsynced). Saved list indices pick the
/// attachments (out of range or −1 = none).
fn head_from_record(h: &saved::Head, looks: &HeadLooks, unsynced: &mut MtRandom) -> InfoHead {
    let wanted: Vec<String> = h.tags.iter().map(|t| t.to_ascii_lowercase()).collect();
    let same_set =
        |tags: &[String]| tags.len() == wanted.len() && wanted.iter().all(|w| tags.contains(w));
    let preset = looks
        .presets
        .iter()
        .position(|p| same_set(&p.tags))
        .or_else(|| {
            (wanted.len() == 1)
                .then(|| {
                    looks
                        .presets
                        .iter()
                        .position(|p| p.tags.contains(&wanted[0]))
                })
                .flatten()
        })
        .unwrap_or_else(|| range_i32(unsynced, 0, looks.presets.len() as i32).max(0) as usize)
        .min(looks.presets.len() - 1);
    let head = &looks.presets[preset];
    let pick = |kind: AttachmentKind, index: i32| -> Option<usize> {
        let list = looks.attachment_list(&kind, head);
        usize::try_from(index)
            .ok()
            .and_then(|i| list.get(i))
            .and_then(|(a, _)| *a)
    };
    let choice = HeadChoice {
        preset,
        hair: pick(AttachmentKind::Hair, h.hair_index),
        beard: pick(AttachmentKind::Beard, h.beard_index),
        moustache: pick(AttachmentKind::Moustache, h.moustache_index),
        face_attachment: pick(AttachmentKind::FaceAttachment, h.face_attachment_index),
        hair_color: h.hair_color,
        facial_hair_color: h.facial_hair_color,
        skin_color: h.skin_color,
    };
    InfoHead::new(looks, choice)
}

/// The saved job (§12.2): an unknown identifier gives a random job
/// (unsynced); saved skills replace the rolled ones; no saved skills roll
/// the prefab's (unsynced). The variant is not saved (0).
fn job_from_record(
    j: &saved::Job,
    crew: &CrewContent,
    who: &str,
    unsynced: &mut MtRandom,
    issues: &mut Vec<String>,
) -> Job {
    let (prefab, variant) = match crew.jobs.get(&j.identifier) {
        Some(p) => (Arc::clone(p), 0),
        None => {
            issues.push(format!(
                "{who}: could not find the job \"{}\"; giving the character a random job",
                j.identifier
            ));
            match crew.jobs.random_job(unsynced) {
                Some((p, _)) => (p, 0),
                None => (Arc::new(JobPrefab::new(&j.identifier)), 0),
            }
        }
    };
    let saved_skills: Vec<&saved::Skill> = j
        .skills
        .iter()
        .filter(|s| !s.identifier.is_empty())
        .collect();
    if saved_skills.is_empty() {
        return Job::roll(prefab, variant, false, unsynced);
    }
    let mut skills: Vec<Skill> = Vec::new();
    for s in saved_skills {
        if skills
            .iter()
            .any(|k| k.identifier.eq_ignore_ascii_case(&s.identifier))
        {
            issues.push(format!(
                "{who}: duplicate skill \"{}\"; keeping the first",
                s.identifier
            ));
            continue;
        }
        let price = prefab
            .skill(&s.identifier)
            .map_or(1.0, |p| p.price_multiplier);
        skills.push(Skill {
            identifier: s.identifier.clone(),
            level: s.level,
            highest_level: s.level,
            price_multiplier: price,
        });
    }
    Job {
        prefab,
        variant,
        skills,
    }
}

/// A new record for an info created in this session (the crew of a new
/// campaign before its on-load save, `character-info.md` §12.1). `job_name`
/// gives the job's display name in the current language.
pub fn record_from_info(
    info: &CharacterInfo,
    crew_list_index: i32,
    job_name: &dyn Fn(&str) -> String,
) -> saved::CharacterInfo {
    let head = info.head.as_ref().map(|h| saved::Head {
        tags: h.tags.clone(),
        hair_index: h.list_indices[0],
        beard_index: h.list_indices[1],
        moustache_index: h.list_indices[2],
        face_attachment_index: h.list_indices[3],
        skin_color: h.choice.skin_color,
        hair_color: h.choice.hair_color,
        facial_hair_color: h.choice.facial_hair_color,
    });
    let job = info.job.as_ref().map(|j| saved::Job {
        name: job_name(j.identifier()),
        identifier: j.identifier().to_owned(),
        skills: j
            .skills
            .iter()
            .map(|s| saved::Skill {
                identifier: s.identifier.clone(),
                level: s.level,
                ..saved::Skill::default()
            })
            .collect(),
        ..saved::Job::default()
    });
    let mut rec = saved::CharacterInfo {
        name: info.name.clone(),
        original_name: info.original_name.clone(),
        species_name: info.species.clone(),
        salary: info.salary,
        experience_points: info.experience,
        additional_talent_points: info.additional_talent_points,
        start_items_given: info.start_items_given,
        personality: Some(info.personality.clone().unwrap_or_default()),
        last_reward_distribution: -1,
        head,
        job,
        crew_list_index,
        ..saved::CharacterInfo::default()
    };
    talents_to_record(info, &mut rec);
    rec
}

/// The saved afflictions of a `<health>` record, whole body first, in
/// document order (`character-health.md` §17).
pub fn saved_afflictions(h: &saved::Health) -> Vec<SavedAffliction> {
    let mut out: Vec<SavedAffliction> = h
        .afflictions
        .iter()
        .map(|a| SavedAffliction {
            limb: None,
            identifier: a.identifier.clone(),
            strength: a.strength,
        })
        .collect();
    for l in &h.limbs {
        out.extend(l.afflictions.iter().map(|a| SavedAffliction {
            limb: Some(l.index),
            identifier: a.identifier.clone(),
            strength: a.strength,
        }));
    }
    out
}

/// The `severedjoints` text of a `<health>` record.
pub fn severed_joints(h: &saved::Health) -> String {
    h.severed_joints
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// The document a saved inventory is in.
#[derive(Clone, Copy)]
pub struct SavedFrom<'a> {
    /// Item prefabs.
    pub prefabs: &'a MapPrefabs,
    /// The version that wrote it.
    pub version: Version,
}

/// Where a member of the crew appears.
#[derive(Debug, Clone, Copy)]
pub struct Berth<'a> {
    /// Their spawn point aboard: whose belongings and access they get.
    pub home: Option<&'a SpawnPoint>,
    /// The submarine they are in.
    pub sub: usize,
    /// The place (px).
    pub at: [f32; 2],
}

/// Gives a member of the crew list who has just appeared what the record says they have, or
/// their first things (`character-info.md` §10.4). Returns the problems.
pub fn equip_member(
    content: &RoundContent,
    sim: &mut Simulation,
    character: EntityId,
    record: &saved::CharacterInfo,
    berth: &Berth<'_>,
    from: SavedFrom<'_>,
    sources: &mut HashMap<EntityId, RawElement>,
) -> Vec<String> {
    let name = &record.name;
    let mut issues = Vec::new();
    // Inventory data wins over "start items not given".
    if record.inventory.is_some() && !record.start_items_given {
        tracing::warn!("crew member {name} has saved items but no start items given");
    }
    if let Some(h) = &record.health {
        let severed = severed_joints(h);
        for e in sim.load_saved_health(character, &saved_afflictions(h), &severed) {
            tracing::error!("crew member {name}: {e}");
            issues.push(e);
        }
    }
    let Some(inventory) = &record.inventory else {
        // Somebody hired from a faction wears what its NPCs wear.
        let npc = { record.npc_set_id.as_deref() }.zip(record.npc_id.as_deref());
        let npc = npc.and_then(|(set, npc)| content.outposts.npc_sets.find(set, npc));
        match npc {
            Some(prefab) => sim.initialize_hired_npc(character, prefab, berth.home),
            None => sim.initialize_crew_member(character, berth.home),
        }
        return issues;
    };
    let (sub, at) = (Some(berth.sub), berth.at);
    for e in restore_inventory(sim, character, inventory, from, sub, at, sources) {
        tracing::warn!("crew member {name}: {e}");
        issues.push(e);
    }
    // Steps 5–6 without the job items (they came from the save).
    if let Some(p) = berth.home {
        sim.give_id_card_tags(character, p);
    }
    if let Some(mut info) = sim.character_info(character).cloned() {
        info.start_items_given = true;
        sim.set_character_info(character, info);
    }
    issues
}

/// Restores a saved inventory into a spawned character (`save-format.md`
/// §5.9.4): every item is created as a new entity at the character (its
/// saved id discarded) with the state its element has, and put into its
/// saved slot (else anywhere); nested `inventory` elements fill the item's
/// containers the same way. Prostheses go first: other items may need them.
/// Unknown prefabs are skipped. Returns the problems.
pub fn restore_inventory(
    sim: &mut Simulation,
    character: EntityId,
    inventory: &saved::Inventory,
    from: SavedFrom<'_>,
    sub: Option<usize>,
    at: [f32; 2],
    sources: &mut HashMap<EntityId, RawElement>,
) -> Vec<String> {
    let Some(inv) = sim
        .inventories()
        .and_then(|s| s.character_inventory(character))
    else {
        return vec![format!("character {} has no inventory", character.0)];
    };
    let mut work = Restore {
        sim,
        from,
        sub,
        at,
        sources,
        issues: Vec::new(),
    };
    let first = |i: &&saved::InventoryItem| {
        let prefab = from.prefabs.item(i.identifier());
        prefab
            .and_then(|p| from.prefabs.items.get(p))
            .is_some_and(|p| is_prosthesis(p))
    };
    let (prostheses, others): (Vec<_>, Vec<_>) = inventory.items.iter().partition(first);
    let fitted = prostheses.len();
    for (k, item) in prostheses.into_iter().chain(others).enumerate() {
        if k == fitted {
            work.sim.fit_loaded_prostheses(character);
        }
        let Some(id) = work.create(item) else {
            continue;
        };
        let placed = first_slot(item)
            .is_some_and(|slot| work.sim.put_item_at(inv, slot, id, PutOptions::plain(None)))
            || work.sim.put_in_character(character, id, None, None);
        if !placed {
            work.issues.push(format!(
                "saved item \"{}\" did not fit into character {}",
                item.identifier(),
                character.0
            ));
        }
        work.fill(id, item);
    }
    work.issues
}

fn is_prosthesis(prefab: &ItemPrefab) -> bool {
    let mut slots = prefab
        .inventory
        .pickables
        .iter()
        .flat_map(|p| &p.combinations);
    slots.any(|s| s & slot::PROSTHETICS != 0)
}

fn first_slot(item: &saved::InventoryItem) -> Option<usize> {
    item.slots.iter().find_map(|&s| usize::try_from(s).ok())
}

struct Restore<'a> {
    sim: &'a mut Simulation,
    from: SavedFrom<'a>,
    sub: Option<usize>,
    at: [f32; 2],
    sources: &'a mut HashMap<EntityId, RawElement>,
    issues: Vec<String>,
}

impl Restore<'_> {
    fn create(&mut self, item: &saved::InventoryItem) -> Option<EntityId> {
        let identifier = item.identifier();
        let id = match item.element() {
            Some(el) => {
                let mut el = el.clone();
                let age = abyssal_sim::legacy::Age::saved(self.from.version);
                capture::update_old_item(&mut el, self.from.prefabs, age);
                let plain = el.to_element();
                let made = self.sim.spawn_saved_item(
                    self.from.prefabs,
                    &plain,
                    self.from.version,
                    self.at,
                    self.sub,
                );
                if let Some(id) = made {
                    self.sources.insert(id, el);
                }
                made
            }
            None => self.sim.spawn_item_at(identifier, self.at, self.sub),
        };
        if id.is_none() {
            self.issues.push(format!(
                "saved item \"{identifier}\": unknown prefab, skipped"
            ));
        }
        id
    }

    /// Puts the contents of an item back into it.
    fn fill(&mut self, container: EntityId, item: &saved::InventoryItem) {
        let owned: Vec<_> = self
            .sim
            .inventories()
            .map(|s| s.owned_by(container).to_vec())
            .unwrap_or_default();
        for (k, inner) in item.inventories.iter().enumerate() {
            let Some(&inv) = owned.get(k) else {
                self.issues.push(format!(
                    "saved item \"{}\" has no container {k}",
                    item.identifier()
                ));
                continue;
            };
            for child in &inner.items {
                let Some(id) = self.create(child) else {
                    continue;
                };
                // What was in there may be used up by now.
                let options = PutOptions {
                    ignore_condition: true,
                    ..PutOptions::plain(None)
                };
                let placed = first_slot(child)
                    .is_some_and(|slot| self.sim.put_item_at(inv, slot, id, options))
                    || self.sim.put_in_container(container, k, id, None);
                if !placed {
                    self.issues.push(format!(
                        "saved item \"{}\" did not fit into its container",
                        child.identifier()
                    ));
                }
                self.fill(id, child);
            }
        }
        if let Some(el) = self.sources.get(&container).map(RawElement::to_element) {
            self.sim.finish_saved_item(container, &el);
        }
    }
}
