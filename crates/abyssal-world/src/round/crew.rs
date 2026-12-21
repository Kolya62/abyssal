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

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::characters::appearance::{AttachmentKind, HeadChoice, HeadLooks};
use abyssal_content::jobs::info::{
    InfoHead, InfoIdCounter, Job, JobChoice, NewInfo, Skill, has_specifier_tags,
};
use abyssal_content::jobs::{CharacterInfo, CrewContent, JobPrefab};
use abyssal_core::random::{GameRng, MtRandom, range_i32};
use abyssal_formats::save::session as saved;
use abyssal_sim::sim::characters::health::saved::SavedAffliction;
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_sim::{EntityId, Simulation};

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
        additional_talent_points: rec.additional_talent_points.clamp(0, 100),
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
    saved::CharacterInfo {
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
    }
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

/// Restores a saved inventory into a spawned character (`save-format.md`
/// §5.9.4): every item is created as a new entity of its prefab at the
/// character (its saved id discarded), its saved `condition` applied, and
/// put into its first saved slot (else anywhere); nested `inventory`
/// elements fill the item's containers the same way. Unknown prefabs are
/// skipped. Returns the problems.
///
/// Partial: only the prefab, the condition and the slots are restored, not
/// the other saved component state of the items (needs the runtime item
/// loader); prosthetic-slot items are not placed first.
pub fn restore_inventory(
    sim: &mut Simulation,
    character: EntityId,
    inventory: &saved::Inventory,
    sub: Option<usize>,
    at: [f32; 2],
    sources: &mut std::collections::HashMap<EntityId, abyssal_xml::RawElement>,
) -> Vec<String> {
    let mut issues = Vec::new();
    let Some(inv) = sim
        .inventories()
        .and_then(|s| s.character_inventory(character))
    else {
        issues.push(format!("character {} has no inventory", character.0));
        return issues;
    };
    for item in &inventory.items {
        let Some(id) = create_saved_item(sim, item, sub, at, &mut issues, sources) else {
            continue;
        };
        let placed = item
            .slots
            .iter()
            .filter_map(|&s| usize::try_from(s).ok())
            .take(1)
            .any(|slot| sim.put_item_at(inv, slot, id, PutOptions::plain(None)))
            || sim.put_in_character(character, id, None, None);
        if !placed {
            issues.push(format!(
                "saved item \"{}\" did not fit into character {}",
                item.identifier(),
                character.0
            ));
        }
        fill_containers(sim, id, item, sub, at, &mut issues, sources);
    }
    issues
}

fn create_saved_item(
    sim: &mut Simulation,
    item: &saved::InventoryItem,
    sub: Option<usize>,
    at: [f32; 2],
    issues: &mut Vec<String>,
    sources: &mut std::collections::HashMap<EntityId, abyssal_xml::RawElement>,
) -> Option<EntityId> {
    let identifier = item.identifier();
    let Some(id) = sim.spawn_item_at(identifier, at, sub) else {
        issues.push(format!(
            "saved item \"{identifier}\": unknown prefab, skipped"
        ));
        return None;
    };
    let Some(el) = item.element() else {
        return Some(id);
    };
    // `submarine-format.md` §3.3 step 14: `conditionpercentage`, else the
    // legacy absolute `condition`.
    let max = sim.item_draw_state(id).map_or(100.0, |d| d.condition.1);
    let pct = el
        .attr("conditionpercentage")
        .and_then(abyssal_xml::format::parse_float_any);
    let condition = match pct {
        Some(p) => Some(p / 100.0 * max),
        None => el
            .attr("condition")
            .and_then(abyssal_xml::format::parse_float_any)
            .map(|c| c.clamp(0.0, max)),
    };
    if let Some(c) = condition {
        sim.set_item_condition(id, c);
    }
    let card = el.child("IdCard").map(abyssal_xml::RawElement::to_element);
    sim.apply_saved_item_state(id, el.attr("tags"), card.as_ref());
    sources.insert(id, el.clone());
    Some(id)
}

fn fill_containers(
    sim: &mut Simulation,
    container: EntityId,
    item: &saved::InventoryItem,
    sub: Option<usize>,
    at: [f32; 2],
    issues: &mut Vec<String>,
    sources: &mut std::collections::HashMap<EntityId, abyssal_xml::RawElement>,
) {
    let owned: Vec<_> = sim
        .inventories()
        .map(|s| s.owned_by(container).to_vec())
        .unwrap_or_default();
    for (k, inner) in item.inventories.iter().enumerate() {
        let Some(&inv) = owned.get(k) else {
            issues.push(format!(
                "saved item \"{}\" has no container {k}",
                item.identifier()
            ));
            continue;
        };
        for child in &inner.items {
            let Some(id) = create_saved_item(sim, child, sub, at, issues, sources) else {
                continue;
            };
            let placed = child
                .slots
                .iter()
                .filter_map(|&s| usize::try_from(s).ok())
                .take(1)
                .any(|slot| sim.put_item_at(inv, slot, id, PutOptions::plain(None)))
                || sim.put_in_container(container, k, id, None);
            if !placed {
                issues.push(format!(
                    "saved item \"{}\" did not fit into its container",
                    child.identifier()
                ));
            }
            fill_containers(sim, id, child, sub, at, issues, sources);
        }
    }
}
