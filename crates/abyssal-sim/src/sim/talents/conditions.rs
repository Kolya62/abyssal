// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The conditions of ability groups.
//! Rules: docs/specs/talents/03-abilities.md §4,
//! docs/specs/talents/04-catalogue.md part C.

use abyssal_content::jobs::Team;
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::status_effects::matches as conditional_matches;
use abyssal_content::talents::program::{
    CharacterTest, Condition, ConditionKind as K, ItemFilter, Placeholder, TargetType, weapon,
};
use abyssal_core::random::value;
use bevy_ecs::prelude::{Entity, World};

use super::hooks::{AbilityObject, AttackData};
use super::{
    Looted, RoundTalents, TalentLibrary, complain, friendly_crew, gid, has_talent, is_pet,
    saved_stat,
};
use crate::sim::ai::hulls::friendly;
use crate::sim::characters::health::{AfflictionRegistry, CharacterHealth, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::docking::SubTypes;
use crate::sim::effects::{EffectLists, Target, WorldEnv, item_world_position, target_position};
use crate::sim::info::{Info, SubAccess, skill_level, team_of};
use crate::sim::interaction::Interactor;
use crate::sim::inventory::Inventories;
use crate::sim::weapons::{Weapon, WeaponLibrary};
use crate::sim::{EntityIndex, EntityOrder, HullState, ItemRef, Physics, Unsynced};

/// Whether a condition holds for the talents of `who`. `event`: it is asked
/// because of a trigger (then a missing object is not a mistake).
pub(super) fn matches(
    world: &mut World,
    who: Entity,
    c: &Condition,
    object: Option<&AbilityObject>,
    event: bool,
) -> bool {
    if c.kind.needs_object() {
        let Some(o) = object else {
            if event {
                return c.invert;
            }
            complain(
                world,
                true,
                &format!("a talent asks for {:?} where nothing happened", c.kind),
            );
            return false;
        };
        let r = match about(world, who, &c.kind, o) {
            Some(r) => r,
            None => {
                complain(
                    world,
                    true,
                    &format!("a talent's condition cannot use its trigger: {:?}", c.kind),
                );
                false
            }
        };
        return r != c.invert;
    }
    if let K::ServerRandom(chance) = c.kind {
        let draw = value(&mut world.resource_mut::<Unsynced>().0);
        return (chance >= draw) != c.invert;
    }
    plain(world, who, &c.kind, object) != c.invert
}

/// [`matches`] for a preview: nothing is drawn (chance counts as luck) or
/// reported.
pub(super) fn holds(world: &World, who: Entity, c: &Condition, object: &AbilityObject) -> bool {
    let r = match &c.kind {
        K::ServerRandom(_) => return true,
        k if k.needs_object() => about(world, who, k, object).unwrap_or(false),
        k => plain(world, who, k, Some(object)),
    };
    r != c.invert
}

/// The conditions on an object; `None` = the object lacks what they test.
fn about(world: &World, who: Entity, kind: &K, o: &AbilityObject) -> Option<bool> {
    let any = |list: &[String], x: &str| list.iter().any(|i| i.eq_ignore_ascii_case(x));
    let affliction = || {
        let a = o.affliction.as_ref()?;
        world
            .get_resource::<AfflictionRegistry>()?
            .0
            .prefabs
            .get(a.prefab)
    };
    Some(match kind {
        K::Affliction { ids } => {
            let p = affliction()?;
            any(ids, &p.identifier) || any(ids, &p.affliction_type)
        }
        K::ReduceAffliction { types, identifier } => {
            let p = affliction()?;
            any(types, &p.affliction_type)
                && (identifier.is_empty() || p.identifier.eq_ignore_ascii_case(identifier))
        }
        K::AttackData {
            item,
            tags,
            weapons,
            ignore_harmless,
            ignore_own,
        } => {
            let a = o.attack.as_ref()?;
            if (*ignore_own && a.attacker == Some(who)) || (*ignore_harmless && !a.harmful) {
                return Some(false);
            }
            weapon_matches(world, a, item, tags, *weapons)
        }
        K::AttackResult {
            targets,
            afflictions,
        } => {
            let r = o.result.as_ref()?;
            r.target.is_some_and(|t| viable(world, who, targets, t))
                && (afflictions.is_empty() || afflictions.iter().any(|a| any(&r.afflictions, a)))
        }
        K::EvasiveManeuvers => {
            let (sub, attacker) = (o.submarine?, o.character?);
            let team = team_of(world, who);
            sub_team(world, sub) == Some(team)
                && sub_of(world, who) == Some(sub)
                && team_of(world, attacker) != team
        }
        K::GeneHarvester => {
            let killer = o.killer?;
            sub_of(world, killer).is_none_or(|s| sub_team(world, s) != Some(team_of(world, killer)))
        }
        K::Item(filter) => {
            let prefab = o.item_prefab.or_else(|| prefab_of(world, o.item?))?;
            item_matches(world, filter, prefab)
        }
        K::ItemIsStatic => {
            let prefab = prefab_of(world, o.item?)?;
            world
                .get_resource::<TalentLibrary>()
                .and_then(|l| l.items.get(prefab))
                .is_some_and(|f| !f.portable)
        }
        K::Location {
            has_outpost,
            types,
            positive_reputation,
        } => {
            let l = o.location.as_ref()?;
            !(*positive_reputation && !l.reputation.is_some_and(|r| r > 0.0))
                && (types.is_empty() || any(types, &l.kind))
                && has_outpost.is_none_or(|h| h == l.has_outpost)
        }
        K::Mission { types, affiliated } => {
            let m = o.mission.as_ref()?;
            (m.affiliated || !affiliated) && (types.is_empty() || any(types, &m.kind))
        }
        K::Skill(skill) => o.skill.as_ref()?.skill.eq_ignore_ascii_case(skill),
        K::StatusEffectIdentifier(id) => o.effect.as_ref()?.eq_ignore_ascii_case(id),
        _ => false,
    })
}

/// The weapon part of C.2.
fn weapon_matches(world: &World, a: &AttackData, item: &str, tags: &[String], kinds: u8) -> bool {
    let id = |e: Entity| -> Option<String> {
        let facts = &world.get_resource::<WeaponLibrary>()?.facts;
        Some(facts.get(prefab_of(world, e)?)?.identifier.clone())
    };
    if !item.is_empty()
        && !a
            .item
            .and_then(id)
            .is_some_and(|i| i.eq_ignore_ascii_case(item))
    {
        return false;
    }
    if !tags.is_empty() {
        let has = a.item.map(|e| item_tags(world, e)).unwrap_or_default();
        let all = tags
            .iter()
            .all(|t| has.iter().any(|h| h.eq_ignore_ascii_case(t)));
        if !all {
            return false;
        }
    }
    if kinds == 0 {
        return true;
    }
    let w = a.item.and_then(|e| world.get::<Weapon>(e));
    let melee = w.and_then(|w| w.melee.as_ref());
    let projectile = w.and_then(|w| w.projectile.as_ref());
    let launcher = projectile
        .and_then(|p| p.launcher)
        .and_then(|l| world.get::<Weapon>(l));
    // What flies is no melee weapon, what is being swung no projectile.
    (kinds & weapon::MELEE != 0 && melee.is_some() && !projectile.is_some_and(|p| p.active))
        || (kinds & weapon::RANGED != 0
            && projectile.is_some()
            && !melee.is_some_and(|m| m.swinging))
        || (kinds & weapon::HANDHELD_RANGED != 0
            && launcher.is_some_and(|l| !l.defs.defs.holdables.is_empty()))
        || (kinds & weapon::TURRET != 0 && launcher.is_some_and(|l| l.turret.is_some()))
        || (kinds & weapon::NO_WEAPON != 0 && a.item.is_none())
}

/// The conditions on the owner (or, for C.4 and its kind, the object's
/// character).
fn plain(world: &World, who: Entity, kind: &K, object: Option<&AbilityObject>) -> bool {
    let ch = world.get::<Character>(who);
    let rd = world.get::<Ragdoll>(who);
    let humanoid = ch.is_some_and(|c| c.humanoid);
    let near = |other: Entity, distance: f32| {
        distance_squared(world, who, other).is_some_and(|d| d < distance * distance)
    };
    match kind {
        K::Character {
            targets,
            conditionals,
            ability_target,
            test,
        } => {
            let from = object.and_then(|o| o.character).filter(|_| *ability_target);
            let target = from.unwrap_or(who);
            viable(world, who, targets, target)
                && conditionals.iter().all(|c| {
                    let target = Some(Target::Character(target));
                    conditional_matches(&WorldEnv { world }, c, target)
                })
                && character_test(world, test, target)
        }
        K::InSubmarine(kind) => match object.and_then(|o| o.item) {
            Some(item) => {
                let sub = world.get::<crate::sim::SubIndex>(item).map(|s| s.0);
                sub.is_some_and(|s| kind.as_ref().is_none_or(|k| is_sub_type(world, s, k)))
            }
            None => sub_of(world, who)
                .zip(kind.as_ref())
                .is_some_and(|(s, k)| is_sub_type(world, s, k)),
        },
        K::IsAiming {
            melee,
            hitting_counts,
        } => {
            let Some(a) = rd.map(|r| &r.anim).filter(|_| humanoid) else {
                return false;
            };
            held(world, who).into_iter().any(|item| {
                let w = world.get::<Weapon>(item);
                match melee {
                    Some(true) => w
                        .and_then(|w| w.melee.as_ref())
                        .is_some_and(|m| a.was_melee_aiming || (*hitting_counts && m.swinging)),
                    Some(false) => a.was_aiming && w.is_some_and(|w| w.ranged.is_some()),
                    None => a.was_aiming || a.was_melee_aiming,
                }
            })
        }
        K::AboveVitality(share) => vitality_share(world, who).is_some_and(|v| v > *share),
        K::AlliesAboveVitality(share) => friendly_crew(world, who)
            .into_iter()
            .all(|c| vitality_share(world, c).is_none_or(|v| v >= *share)),
        K::AllyHasTalent(t) => friendly_crew(world, who)
            .into_iter()
            .any(|c| has_talent(world, c, t)),
        K::AllyNearby { distance, wanted } => {
            let found = friendly_crew(world, who)
                .into_iter()
                .any(|c| c != who && near(c, *distance));
            found == *wanted
        }
        K::Coauthor(job) => {
            let selected = |e| {
                world
                    .get::<Interactor>(e)
                    .and_then(|i| i.selected_character)
            };
            selected(who).is_some_and(|other| {
                has_job(world, other, job)
                    && world
                        .get::<Interactor>(who)
                        .is_some_and(|i| i.selected_by == Some(other))
            })
        }
        K::CrewMemberUnconscious => friendly_crew(world, who)
            .into_iter()
            .any(|c| unconscious(world, c)),
        K::Crouched => humanoid && rd.is_some_and(|r| r.anim.crouching),
        K::HasAffliction { id, min } => {
            let Some((s, p)) = affliction(world, who, id) else {
                return false;
            };
            s >= p.activation_threshold && *min <= s / p.max_strength
        }
        K::HasDifferentJobs(n) => {
            let mut jobs: Vec<Option<String>> = Vec::new();
            for c in friendly_crew(world, who) {
                let job = job_of(world, c).map(str::to_lowercase);
                if !jobs.contains(&job) {
                    jobs.push(job);
                }
            }
            jobs.len() as i64 >= i64::from(*n)
        }
        K::HasItem { tags, all } => {
            let items = equipped(world, who);
            let has = |t: &String| items.iter().any(|&i| is_called(world, i, t));
            match (tags.is_empty(), all) {
                (true, _) => !items.is_empty(),
                (false, true) => tags.iter().all(has),
                (false, false) => tags.iter().any(has),
            }
        }
        K::HoldingItem(tags) => held(world, who)
            .into_iter()
            .any(|i| tags.is_empty() || tags.iter().any(|t| is_called(world, i, t))),
        K::LevelEquals(n) => level(world, who).is_some_and(|l| l == *n),
        K::LevelAtLeast(n) => level(world, who).is_some_and(|l| l >= *n),
        K::LevelAtMost(n) => level(world, who).is_some_and(|l| l <= *n),
        K::LevelsBehindHighest(n) => level(world, who).is_some_and(|own| {
            friendly_crew(world, who)
                .into_iter()
                .any(|c| level(world, c).is_some_and(|l| l - own >= *n))
        }),
        K::HasSkill { skill, min } => skill_level(world, who, skill) >= *min,
        K::HasStatusTag(tag) => !tag.is_empty() && has_status_tag(world, who, tag),
        K::HasTalent(t) => has_talent(world, who, t),
        K::HasVelocity(v) => rd
            .and_then(|r| r.collider())
            .and_then(|c| {
                let physics = world.get_resource::<Physics>()?;
                Some(physics.0.solver().body(c.body)?.linear_velocity().length())
            })
            .is_some_and(|s| s > *v),
        K::InFriendlySubmarine => in_own_team_sub(world, who),
        K::InHull => ch.is_some_and(|c| c.hull.is_some()),
        K::InWater => rd.is_some_and(|r| r.in_water),
        K::NearbyCharacterCount {
            distance,
            count,
            targets,
        } => {
            let sub = sub_of(world, who);
            let order = &world.resource::<EntityOrder>().characters;
            let found = order
                .iter()
                .filter(|&&c| {
                    sub_of(world, c) == sub && viable(world, who, targets, c) && near(c, *distance)
                })
                .take((*count).max(1) as usize)
                .count();
            found >= (*count).max(1) as usize
        }
        K::NoCrewDied {
            assistants_dont_count,
        } => {
            let team = team_of(world, who);
            let session = world
                .get_resource::<crate::sim::level::RoundRules>()
                .is_some_and(|r| r.session);
            let dead = world.get_resource::<RoundTalents>();
            session
                && !dead.is_some_and(|r| {
                    r.casualties.iter().any(|c| {
                        c.team == team
                            && !(*assistants_dont_count
                                && c.job
                                    .as_ref()
                                    .is_some_and(|j| j.eq_ignore_ascii_case("assistant")))
                    })
                })
        }
        K::OnMission => !world
            .get_resource::<crate::sim::npcs::NpcState>()
            .is_some_and(|s| s.outpost_level),
        K::Ragdolled => ch.is_some_and(|c| {
            let hanging = world
                .get::<crate::sim::ropes::RopeFlags>(who)
                .is_some_and(|f| f.hanging);
            (c.ragdolled && !hanging) || c.stun > 0.0 || c.incapacitated
        }),
        K::Running => humanoid && rd.is_some_and(|r| r.anim.moving_fast(r)),
        K::ShipFlooded(share) => {
            in_own_team_sub(world, who)
                && flooding(world, who).is_some_and(|(water, volume)| water / volume > *share)
        }
        _ => false,
    }
}

fn character_test(world: &World, test: &CharacterTest, target: Entity) -> bool {
    match test {
        CharacterTest::Any => true,
        CharacterTest::NotLooted(id) => !world
            .get::<Looted>(target)
            .is_some_and(|l| l.0.iter().any(|x| x.eq_ignore_ascii_case(id))),
        CharacterTest::Unconscious => unconscious(world, target),
        CharacterTest::PermanentStat {
            stat,
            identifier,
            min,
            placeholder,
        } => {
            world.get::<Info>(target).is_some() && {
                let id = fill_placeholder(world, *placeholder, identifier);
                saved_stat(world, target, *stat, &id) >= *min
            }
        }
        CharacterTest::LowestLevel => {
            let own = level(world, target).unwrap_or(0);
            !friendly_crew(world, target)
                .into_iter()
                .any(|c| c != target && level(world, c).is_some_and(|l| l < own))
        }
    }
}

/// The identifier of a permanent stat with the current location filled in
/// (`05` §2.4).
pub(super) fn fill_placeholder(world: &World, p: Placeholder, identifier: &str) -> String {
    let location = world
        .get_resource::<RoundTalents>()
        .and_then(|r| r.location.as_ref());
    let with = match (p, location) {
        (Placeholder::LocationName, Some((name, _))) => name.clone(),
        (Placeholder::LocationIndex, Some((_, i))) => i.to_string(),
        _ => return identifier.to_owned(),
    };
    const MARK: &str = "[placeholder]";
    match identifier.to_ascii_lowercase().find(MARK) {
        Some(at) => format!(
            "{}{with}{}",
            &identifier[..at],
            &identifier[at + MARK.len()..]
        ),
        None => identifier.to_owned(),
    }
}

/// Whether a character is of every wanted kind (§4.4).
pub(super) fn viable(world: &World, who: Entity, kinds: &[TargetType], target: Entity) -> bool {
    let ch = world.get::<Character>(target);
    ch.is_some()
        && kinds.iter().all(|k| match k {
            TargetType::Any => true,
            TargetType::Enemy => !friendly(world, who, target),
            TargetType::Ally => friendly(world, who, target),
            TargetType::NotSelf => target != who,
            TargetType::Alive => ch.is_some_and(|c| c.alive),
            TargetType::Monster => {
                !ch.is_some_and(|c| c.species.eq_ignore_ascii_case("human"))
                    && !is_pet(world, target)
            }
            TargetType::InFriendlySubmarine => {
                let team = sub_of(world, target).and_then(|s| sub_team(world, s));
                team == Some(team_of(world, who))
            }
        })
}

pub(super) fn item_matches(world: &World, f: &ItemFilter, prefab: usize) -> bool {
    let (Some(w), Some(t)) = (
        world.get_resource::<WeaponLibrary>(),
        world.get_resource::<TalentLibrary>(),
    ) else {
        return false;
    };
    let (Some(facts), Some(item)) = (w.facts.get(prefab), t.items.get(prefab)) else {
        return false;
    };
    f.matches(&facts.identifier, &facts.tags, item.categories)
}

pub(super) fn prefab_of(world: &World, item: Entity) -> Option<usize> {
    world.get::<ItemRef>(item).map(|r| r.prefab)
}

pub(super) fn item_tags(world: &World, item: Entity) -> Vec<String> {
    crate::sim::ai::items::item_tags(world, item)
}

/// An item has a tag or identifier.
pub(super) fn is_called(world: &World, item: Entity, name: &str) -> bool {
    let own = prefab_of(world, item).and_then(|p| {
        let facts = &world.get_resource::<WeaponLibrary>()?.facts;
        Some(facts.get(p)?.identifier.eq_ignore_ascii_case(name))
    });
    own == Some(true)
        || item_tags(world, item)
            .iter()
            .any(|t| t.eq_ignore_ascii_case(name))
}

fn held(world: &World, who: Entity) -> Vec<Entity> {
    let (Some(store), Some(index), Some(id)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<EntityIndex>(),
        gid(world, who),
    ) else {
        return Vec::new();
    };
    let items = store.held_items(id);
    items.into_iter().filter_map(|i| index.get(i)).collect()
}

/// Items in the slots that are not mere storage, hands included.
fn equipped(world: &World, who: Entity) -> Vec<Entity> {
    let (Some(store), Some(index), Some(id)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<EntityIndex>(),
        gid(world, who),
    ) else {
        return Vec::new();
    };
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return Vec::new();
    };
    inv.slots
        .iter()
        .enumerate()
        .filter(|(k, _)| inv.slot_type(*k).is_some_and(|t| t != slot::ANY))
        .filter_map(|(_, s)| index.get(*s.first()?))
        .collect()
}

pub(super) fn job_of(world: &World, who: Entity) -> Option<&str> {
    let job = world.get::<Info>(who)?.0.job.as_ref()?;
    Some(job.identifier())
}

pub(super) fn has_job(world: &World, who: Entity, job: &str) -> bool {
    job_of(world, who).is_some_and(|j| j.eq_ignore_ascii_case(job))
}

fn level(world: &World, who: Entity) -> Option<i32> {
    world.get::<Info>(who).map(|i| i.0.level())
}

pub(super) fn health(world: &World, who: Entity) -> Option<&CharacterHealth> {
    world.get_resource::<Healths>()?.0.get(&gid(world, who)?)
}

fn vitality_share(world: &World, who: Entity) -> Option<f32> {
    let h = health(world, who)?;
    Some(h.vitality_read() / h.max_vitality)
}

fn unconscious(world: &World, who: Entity) -> bool {
    match (
        health(world, who),
        world.get_resource::<AfflictionRegistry>(),
    ) {
        (Some(h), Some(r)) => h.unconscious(&r.0),
        _ => false,
    }
}

/// The first affliction with an identifier: its strength and prefab.
pub(super) fn affliction<'a>(
    world: &'a World,
    who: Entity,
    id: &str,
) -> Option<(f32, &'a abyssal_content::afflictions::AfflictionPrefab)> {
    let reg = &world.get_resource::<AfflictionRegistry>()?.0;
    let prefab = reg.index(id)?;
    let (a, _) = health(world, who)?
        .afflictions()
        .find(|(a, _)| a.prefab == prefab)?;
    Some((a.strength, reg.prefabs.get(prefab)?))
}

fn has_status_tag(world: &World, who: Entity, tag: &str) -> bool {
    let Some(lists) = world.get_resource::<EffectLists>() else {
        return false;
    };
    let on = |t: &[Target]| t.contains(&Target::Character(who));
    let tagged = |tags: &[String]| tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
    let mut lasting = lists.duration.iter();
    let mut waiting = lists.delayed.iter();
    lasting.any(|d| on(&d.targets) && tagged(&d.effect.def.tags))
        || waiting.any(|d| on(&d.targets) && tagged(&d.effect.def.tags))
}

pub(super) fn sub_of(world: &World, who: Entity) -> Option<usize> {
    world.get::<Ragdoll>(who).and_then(|r| r.sub)
}

pub(super) fn sub_team(world: &World, sub: usize) -> Option<Team> {
    world
        .get_resource::<SubAccess>()?
        .0
        .get(sub)
        .map(|s| s.team)
}

fn is_sub_type(world: &World, sub: usize, kind: &str) -> bool {
    world
        .get_resource::<SubTypes>()
        .and_then(|t| t.0.get(sub))
        .is_some_and(|t| t.eq_ignore_ascii_case(kind))
}

pub(super) fn in_own_team_sub(world: &World, who: Entity) -> bool {
    sub_of(world, who).and_then(|s| sub_team(world, s)) == Some(team_of(world, who))
}

/// Water and volume of the hulls of the submarine a character is in.
pub(super) fn flooding(world: &World, who: Entity) -> Option<(f32, f32)> {
    let sub = sub_of(world, who)?;
    let hulls = world.resource::<EntityOrder>().hulls.iter();
    Some(
        hulls
            .filter_map(|&h| world.get::<HullState>(h))
            .filter(|h| h.sub == sub)
            .fold((0.0, 0.0), |(w, v), h| (w + h.water, v + h.volume())),
    )
}

pub(super) fn position(world: &World, who: Entity) -> Option<[f32; 2]> {
    if world.get::<Character>(who).is_some() {
        target_position(world, Target::Character(who))
    } else {
        Some(item_world_position(world, who))
    }
}

pub(super) fn distance_squared(world: &World, a: Entity, b: Entity) -> Option<f32> {
    let (a, b) = (position(world, a)?, position(world, b)?);
    Some((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
}
