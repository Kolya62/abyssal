// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What abilities do: when their talent becomes active, when a trigger or
//! the time runs them.
//! Rules: docs/specs/talents/03-abilities.md §3,
//! docs/specs/talents/04-catalogue.md part A.

use std::sync::Arc;

use abyssal_content::status_effects::{ActionType, StatusEffectDef, TargetFlags as F};
use abyssal_content::talents::SubTreeKind;
use abyssal_content::talents::program::{
    AbilityKind as K, Effects, GivenItemStat, PermanentStat, Reach,
};
use abyssal_content::talents::stats::{ItemStat, StatChange, StatType};
use abyssal_core::random::{range_i32, value};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::conditions::{
    affliction, distance_squared, fill_placeholder, flooding, has_job, in_own_team_sub, is_called,
    item_matches, item_tags, job_of, prefab_of, sub_of, sub_team,
};
use super::hooks::AbilityObject;
use super::run::Cx;
use super::{
    AbilityKey, AbilityState, LastOrdered, Looted, RoundTalents, TalentBody, TalentRequest,
    change_saved_stat, change_stat, complain, content, friendly_crew, gid, give, item_stats,
    saved_stat, sync_saved_stats, with_health,
};
use crate::EntityId;
use crate::sim::ai::hulls::friendly;
use crate::sim::campaign::{CampaignEvent, push_event};
use crate::sim::characters::health::{AfflictionRegistry, AttackAffliction, Healths, with_healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{EffectRef, StateKey, Target, apply_effect_list, apply_effect_single};
use crate::sim::fabricators::run::ItemQuality;
use crate::sim::info::skills::increase_by_ability;
use crate::sim::info::{Info, give_experience, skill_level, team_of};
use crate::sim::interaction::Interactor;
use crate::sim::inventory::{PutOptions, with_world_inventories};
use crate::sim::weapons::WeaponLibrary;
use crate::sim::weapons::spawn::create_item;
use crate::sim::{EntityOrder, Physics, SubIndex, Unsynced};

fn with_state<R>(
    world: &mut World,
    key: AbilityKey,
    f: impl FnOnce(&mut AbilityState) -> R,
) -> Option<R> {
    let mut body = world.get_mut::<TalentBody>(key.owner)?;
    let x = body.instances.iter_mut().find(|x| x.serial == key.serial)?;
    let g = x.groups.get_mut(usize::from(key.group))?;
    let list = if key.fallback {
        &mut g.fallback
    } else {
        &mut g.main
    };
    Some(f(list.get_mut(usize::from(key.index))?))
}

fn unsynced(world: &mut World) -> bevy_ecs::world::Mut<'_, Unsynced> {
    world.resource_mut::<Unsynced>()
}

fn pick(world: &mut World, n: usize) -> usize {
    let n = n as i32;
    range_i32(&mut unsynced(world).0, 0, n).clamp(0, n - 1) as usize
}

fn request(world: &mut World, r: TalentRequest) {
    push_event(world, CampaignEvent::Talent(r));
}

fn misused(world: &mut World, cx: &Cx<'_>, why: &str) {
    let text = format!(
        "talent \"{}\": <{}> {why}",
        cx.talent.identifier, cx.ability.name
    );
    complain(world, why.starts_with("cannot"), &text);
}

/// Without an effect of its own for a trigger that has an object.
const NO_OBJECT_EFFECT: &str = "has no use for what its trigger brings";
/// Without an effect of its own where there is no object.
const NO_PLAIN_EFFECT: &str = "does nothing without a trigger's object";
/// The object lacks what the ability changes.
const WRONG_OBJECT: &str = "cannot use its trigger";
const NO_INTERVAL: &str = "cannot run in a group that runs by time";

/// The talent becomes active on a body (§2.3): `first` = it was unlocked
/// just now.
pub(super) fn activate(world: &mut World, cx: &Cx<'_>, first: bool) {
    let owner = cx.owner;
    match &cx.ability.kind {
        K::GiveFlag(flag) => with_health(world, owner, |h| h.flags.push(flag.key().to_owned())),
        K::GiveItemStatToTags(given, tags) if first => give_to_tags(world, cx, given, tags),
        K::GivePermanentStat(p) if first && p.on_unlock => permanent_stat(world, cx, p, None),
        K::GiveResistance { id, multiplier } => change_resistance(world, cx, id, *multiplier),
        K::GiveStat { stat, value } => change_stat(world, owner, *stat, *value),
        K::GiveTalentPoints { amount, allies } if first => {
            let to = if *allies {
                friendly_crew(world, owner)
            } else {
                vec![owner]
            };
            for c in to {
                if let Some(mut i) = world.get_mut::<Info>(c) {
                    i.0.add_talent_points(*amount);
                }
            }
        }
        K::ModifyStat { .. } => update(world, cx, true),
        K::SetMetadataInt { .. } => apply(world, cx, None),
        K::UpgradeSubmarine { on_unlock, .. } if first && *on_unlock => apply(world, cx, None),
        K::UnlockApprenticeshipTalentTree if first => graduate(world, owner),
        _ => {}
    }
}

/// An ability of a group that runs by time (§3.2).
pub(super) fn update(world: &mut World, cx: &Cx<'_>, matched: bool) {
    let owner = cx.owner;
    match &cx.ability.kind {
        // They act while the conditions hold.
        K::ApplyStatusEffects(..)
        | K::ApplyForce { .. }
        | K::GiveExperience { .. }
        | K::GiveMoney { .. }
        | K::GivePermanentStat(_)
        | K::IncreaseSkill { .. }
        | K::PutItem { .. }
        | K::ResetPermanentStat(_)
        | K::InsurancePolicy(_)
        | K::GiveAffliction { .. }
        | K::GiveItemStat(_)
        | K::GiveItemStatToTags(..)
        | K::ReduceAffliction { .. }
        | K::ReplaceAffliction { .. } => {
            if matched {
                apply(world, cx, None);
            }
        }
        // They follow the conditions.
        K::ModifyFlag(flag) => {
            if switched(world, cx, matched) {
                with_health(world, owner, |h| {
                    if matched {
                        h.flags.push(flag.key().to_owned());
                    } else {
                        h.flags.retain(|f| f != flag.key());
                    }
                });
            }
        }
        K::ModifyResistance { id, multiplier } => {
            if switched(world, cx, matched) {
                if matched {
                    change_resistance(world, cx, id, *multiplier);
                } else {
                    let talent = cx.talent.identifier.clone();
                    with_health(world, owner, |h| {
                        h.ability_resistances
                            .retain(|r| !(r.0.eq_ignore_ascii_case(id) && r.1 == talent));
                    });
                }
            }
        }
        K::ModifyStat { stat, value } => {
            if switched(world, cx, matched) {
                change_stat(world, owner, *stat, if matched { *value } else { -value });
            }
        }
        K::ModifyStatToFlooding { stat, max } => {
            let share = if in_own_team_sub(world, owner) {
                flooding(world, owner).map(|(w, v)| if v == 0.0 { 1.0 } else { w / v })
            } else {
                None
            };
            follow(world, cx, *stat, share.filter(|_| matched).map(|s| s * max));
        }
        K::ModifyStatToLevel {
            stat,
            per_level,
            max_level,
        } => {
            let level = world.get::<Info>(owner).map_or(0, |i| i.0.level());
            let v = per_level * level.min(*max_level) as f32;
            follow(world, cx, *stat, matched.then_some(v));
        }
        K::ModifyStatToSkill { stat, max, skill } => {
            let level = if skill.eq_ignore_ascii_case("all") {
                mean_skill(world, owner)
            } else {
                skill_level(world, owner, skill)
            };
            follow(world, cx, *stat, matched.then_some(level / 100.0 * max));
        }
        K::PsychoClown {
            stat,
            max,
            min,
            affliction: id,
        } => {
            let share = affliction(world, owner, id).map_or(0.0, |(s, p)| s / p.max_strength);
            let v = min + share * (max - min);
            follow(world, cx, *stat, matched.then_some(v));
        }
        _ => misused(world, cx, NO_INTERVAL),
    }
}

/// Notes whether the conditions hold; true when that changed.
fn switched(world: &mut World, cx: &Cx<'_>, matched: bool) -> bool {
    with_state(world, cx.key, |s| {
        std::mem::replace(&mut s.on, matched) != matched
    })
    .unwrap_or(false)
}

/// Replaces the value the ability gave to a stat last.
fn follow(world: &mut World, cx: &Cx<'_>, stat: StatType, value: Option<f32>) {
    let new = value.unwrap_or(0.0);
    let old = with_state(world, cx.key, |s| std::mem::replace(&mut s.value, new)).unwrap_or(0.0);
    change_stat(world, cx.owner, stat, -old);
    if value.is_some() {
        change_stat(world, cx.owner, stat, new);
    }
}

fn mean_skill(world: &World, who: Entity) -> f32 {
    let Some(job) = world.get::<Info>(who).and_then(|i| i.0.job.as_ref()) else {
        return 0.0;
    };
    let n = job.skills.len().max(1) as f32;
    let sum: f32 = job
        .skills
        .iter()
        .map(|s| skill_level(world, who, &s.identifier))
        .sum();
    sum / n
}

/// Multiplies into a resistance of this talent (`05` §4.2).
fn change_resistance(world: &mut World, cx: &Cx<'_>, id: &str, multiplier: f32) {
    let talent = cx.talent.identifier.clone();
    with_health(world, cx.owner, |h| {
        let same = h
            .ability_resistances
            .iter_mut()
            .find(|r| r.0.eq_ignore_ascii_case(id) && r.1 == talent);
        match same {
            Some(r) => {
                let v = r.2 * multiplier;
                if v.is_finite() {
                    r.2 = v;
                }
            }
            None if multiplier.is_finite() => {
                h.ability_resistances
                    .push((id.to_lowercase(), talent, multiplier));
            }
            None => {}
        }
    });
}

/// Runs an ability once, with or without a trigger's object (§3.3).
pub(super) fn apply(world: &mut World, cx: &Cx<'_>, object: Option<&mut AbilityObject>) {
    let owner = cx.owner;
    let with_object = object.is_some();
    // The object's character, else the owner.
    let target = object.as_ref().and_then(|o| o.character).unwrap_or(owner);
    match &cx.ability.kind {
        K::ApplyStatusEffects(effects, reach) => {
            status_effects(world, cx, effects, reach, object.as_deref());
        }
        K::ApplyForce {
            force,
            max_velocity,
            affliction: id,
            limbs,
        } => {
            if with_object {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            let strength = if id.is_empty() {
                1.0
            } else {
                match affliction(world, owner, id) {
                    Some((s, p)) => s / p.max_strength,
                    None => return,
                }
            };
            push_limbs(world, owner, limbs, force * strength, *max_velocity);
        }
        K::GainSimultaneousSkill {
            skill,
            ignore_ability_gain,
            allies,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let (Some(gain), Some(v)) = (o.skill.clone(), o.value) else {
                return misused(world, cx, WRONG_OBJECT);
            };
            if *ignore_ability_gain && gain.from_ability {
                return;
            }
            let skill = if skill.eq_ignore_ascii_case("inherit") {
                gain.skill
            } else {
                skill.clone()
            };
            if *allies {
                for c in friendly_crew(world, owner) {
                    if c != owner {
                        increase_by_ability(world, c, &skill, v);
                    }
                }
            } else {
                increase_by_ability(world, owner, &skill, v);
            }
        }
        K::GiveAffliction {
            id,
            strength,
            by_skill,
            set,
        } => {
            if object.as_ref().is_some_and(|o| o.character.is_none()) {
                return;
            }
            let mut strength = *strength;
            if !by_skill.is_empty() {
                strength *= skill_level(world, owner, by_skill);
            }
            if !give_affliction(world, target, id, strength, None, !set) {
                let text = format!(
                    "talent \"{}\": no affliction is called \"{id}\"",
                    cx.talent.identifier
                );
                complain(world, true, &text);
            }
        }
        K::GiveExperience { amount, level } => {
            // A killer gets it, not the victim.
            let to = object.and_then(|o| o.killer).unwrap_or(target);
            let needed = match level {
                1.. => world
                    .get::<Info>(to)
                    .map_or(0, |i| i.0.experience_needed_for(*level)),
                _ if *amount == 0 => return,
                _ => 0,
            };
            give_experience(world, to, needed.saturating_add(*amount));
        }
        K::GiveItemStat(given) => match object {
            Some(o) => {
                if let Some(item) = o.item {
                    give_item_stat(world, cx, item, given);
                }
            }
            None => misused(world, cx, NO_PLAIN_EFFECT),
        },
        K::GiveItemStatToTags(given, tags) => {
            if with_object {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            give_to_tags(world, cx, given, tags);
        }
        K::GiveMoney {
            amount,
            scaling_stat,
        } => {
            let factor = if scaling_stat.is_empty() {
                1.0
            } else {
                saved_stat(world, owner, StatType::None, scaling_stat)
            };
            money(world, target, (factor * *amount as f32) as i32);
        }
        K::GivePermanentStat(p) => permanent_stat(world, cx, p, object.and_then(|o| o.character)),
        K::GiveReputation { faction, amount } => request(
            world,
            TalentRequest::Reputation {
                faction: faction.clone(),
                amount: *amount,
            },
        ),
        K::IncreaseSkill { skill, increase } => {
            let skill = if skill.eq_ignore_ascii_case("random") {
                let own: Vec<String> = world
                    .get::<Info>(target)
                    .and_then(|i| i.0.job.as_ref())
                    .map(|j| j.skills.iter().map(|s| s.identifier.clone()).collect())
                    .unwrap_or_default();
                if own.is_empty() {
                    return;
                }
                let i = pick(world, own.len());
                own[i].clone()
            } else {
                skill.clone()
            };
            increase_by_ability(world, target, &skill, *increase);
        }
        K::MarkAsLooted(id) => match object {
            Some(o) => {
                if let Some(c) = o.character {
                    let mut looted = world
                        .get_mut::<Looted>(c)
                        .map(|mut l| std::mem::take(&mut l.0))
                        .unwrap_or_default();
                    if !looted.iter().any(|x| x.eq_ignore_ascii_case(id)) {
                        looted.push(id.clone());
                    }
                    world.entity_mut(c).insert(Looted(looted));
                }
            }
            None => misused(world, cx, NO_PLAIN_EFFECT),
        },
        K::ModifyAffliction {
            ids,
            replace_with,
            added,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(a) = &mut o.affliction else {
                return misused(world, cx, WRONG_OBJECT);
            };
            let Some(reg) = world
                .get_resource::<AfflictionRegistry>()
                .map(|r| Arc::clone(&r.0))
            else {
                return;
            };
            for id in ids {
                if reg.index(id) == Some(a.prefab) {
                    a.prefab = reg.index(replace_with).unwrap_or(a.prefab);
                    a.strength *= 1.0 + added;
                }
            }
        }
        K::ModifyAttackData {
            afflictions,
            multiplier,
            penetration,
            implode,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(a) = &mut o.attack else {
                return misused(world, cx, WRONG_OBJECT);
            };
            let mut own: Vec<AttackAffliction> = {
                let reg = world.get_resource::<AfflictionRegistry>();
                afflictions
                    .iter()
                    .filter_map(|x| {
                        Some(AttackAffliction {
                            probability: x.probability,
                            ..AttackAffliction::new(reg?.0.index(&x.identifier)?, x.strength)
                        })
                    })
                    .collect()
            };
            // Matches original behaviour: the first ability lends its own
            // list, which keeps what the others add to it.
            own.extend(with_state(world, cx.key, |s| s.grown.clone()).unwrap_or_default());
            match a.list_of {
                Some(first) => {
                    with_state(world, first, |s| s.grown.extend(own.iter().cloned()));
                }
                None => a.list_of = Some(cx.key),
            }
            a.afflictions.extend(own);
            a.multiplier += multiplier;
            a.penetration += penetration;
            a.implode = *implode;
        }
        K::ModifyValue { added, multiply } => match object {
            Some(o) => match &mut o.value {
                Some(v) => *v = (*v + added) * multiply,
                None => misused(world, cx, WRONG_OBJECT),
            },
            None => misused(world, cx, NO_PLAIN_EFFECT),
        },
        K::PutItem { item, amount } => {
            if with_object {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            for _ in 0..*amount {
                put_item(world, cx, item, 0);
            }
        }
        K::ReduceAffliction { id, amount } => {
            if object.as_ref().is_some_and(|o| o.character.is_none()) {
                return;
            }
            crate::sim::effects::reduce_all_limbs(world, target, id, *amount, Some(owner));
        }
        K::RemoveRandomIngredient(filter) => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(list) = &mut o.ingredients else {
                return;
            };
            let fits: Vec<usize> = (0..list.len())
                .filter(|&i| {
                    filter.as_ref().is_none_or(|f| {
                        prefab_of(world, list[i]).is_some_and(|p| item_matches(world, f, p))
                    })
                })
                .collect();
            if !fits.is_empty() {
                list.remove(fits[pick(world, fits.len())]);
            }
        }
        K::ReplaceAffliction {
            id,
            new,
            multiplier,
        } => {
            if with_object {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            replace_affliction(world, owner, id, new, *multiplier);
        }
        K::ResetPermanentStat(id) => {
            let changed = world
                .get_mut::<Info>(owner)
                .is_some_and(|mut i| i.0.talents.saved.reset(id));
            if changed {
                sync_saved_stats(world, owner);
            }
        }
        K::SetMetadataInt { key, value } => request(
            world,
            TalentRequest::Metadata {
                key: key.clone(),
                value: *value,
            },
        ),
        K::SpawnItemsToContainer {
            effects,
            chance,
            once,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(item) = o.item else {
                return misused(world, cx, WRONG_OBJECT);
            };
            if *once && !unseen(world, cx, item) {
                return;
            }
            if *chance < value(&mut unsynced(world).0) {
                return;
            }
            for (i, def) in effects.iter().enumerate() {
                let eff = effect(cx, def, i);
                apply_effect_single(
                    world,
                    &eff,
                    ActionType::OnAbility,
                    cx.dt,
                    Some(item),
                    Target::Item(item),
                    None,
                );
            }
        }
        K::UpgradeSubmarine {
            prefab,
            category,
            level,
            ..
        } => request(
            world,
            TalentRequest::Upgrade {
                prefab: prefab.clone(),
                category: category.clone(),
                level: *level,
            },
        ),
        K::AlienHoarder {
            per_item,
            max,
            tags,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(a) = &mut o.attack else {
                return misused(world, cx, WRONG_OBJECT);
            };
            let n = crate::sim::effects::character_items(world, owner)
                .into_iter()
                .filter(|&i| {
                    let has = item_tags(world, i);
                    tags.iter()
                        .any(|t| has.iter().any(|h| h.eq_ignore_ascii_case(t)))
                })
                .count();
            a.multiplier += (per_item * n as f32).min(*max);
        }
        K::Apprenticeship {
            ignore_ability_gain,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            if let Some(gain) = o.skill.clone()
                && o.character != Some(owner)
                && !(*ignore_ability_gain && gain.from_ability)
            {
                increase_by_ability(world, owner, &gain.skill, 1.0);
            }
        }
        K::AtmosMachine {
            added,
            tags,
            max_count,
        } => {
            let Some(o) = object else {
                return misused(world, cx, NO_PLAIN_EFFECT);
            };
            let Some(v) = &mut o.value else {
                return misused(world, cx, WRONG_OBJECT);
            };
            let n = tagged_prefabs(world, tags, (*max_count).max(0) as usize);
            *v += added * n as f32;
        }
        K::BountyHunter(share) => {
            let Some(c) = object.and_then(|o| o.character) else {
                return;
            };
            let max = super::conditions::health(world, c).map_or(0.0, |h| h.max_vitality);
            money(world, owner, (share * max) as i32);
        }
        K::ByTheBook {
            money: pay,
            experience,
            max,
        } => {
            if with_object {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            by_the_book(world, owner, *pay, *experience, *max);
        }
        K::InsurancePolicy(per_mission) => {
            if let Some(character) = gid(world, owner) {
                request(
                    world,
                    TalentRequest::Insurance {
                        character,
                        per_mission: *per_mission,
                    },
                );
            }
        }
        K::Multitasker => {
            let Some(gain) = object.and_then(|o| o.skill.clone()) else {
                return misused(world, cx, WRONG_OBJECT);
            };
            let new = with_state(world, cx.key, |s| {
                let new = !s.skill.eq_ignore_ascii_case(&gain.skill);
                s.skill.clone_from(&gain.skill);
                new
            });
            if new == Some(true) {
                increase_by_ability(world, owner, &gain.skill, 1.0);
            }
        }
        K::RegenerateLoot { chance, per_item } => {
            let Some(item) = object.and_then(|o| o.item) else {
                return;
            };
            if !unseen(world, cx, item) || *chance < value(&mut unsynced(world).0) {
                return;
            }
            let supply = world
                .get_resource::<RoundTalents>()
                .and_then(|r| r.supplies.clone());
            if let (Some(id), Some((mode, level))) = (gid(world, item), supply) {
                let skip = 1.0 - per_item;
                crate::sim::supplies::regenerate(world, id, 0, skip, mode, Some(&level));
            }
        }
        K::WarStories {
            stat,
            item,
            thresholds,
        } => {
            let v = saved_stat(world, owner, StatType::None, stat);
            // Normal, good, excellent, masterwork.
            if let Some(quality) = thresholds.iter().rposition(|t| v >= *t)
                && v >= thresholds[0]
            {
                put_item(world, cx, item, quality as i32);
            }
        }
        K::GiveFlag(_)
        | K::GiveResistance { .. }
        | K::GiveStat { .. }
        | K::GiveTalentPoints { .. }
        | K::ModifyFlag(_)
        | K::ModifyResistance { .. }
        | K::ModifyStat { .. }
        | K::ModifyStatToFlooding { .. }
        | K::ModifyStatToLevel { .. }
        | K::ModifyStatToSkill { .. }
        | K::PsychoClown { .. }
        | K::UnlockApprenticeshipTalentTree => {
            let why = if with_object {
                NO_OBJECT_EFFECT
            } else {
                NO_PLAIN_EFFECT
            };
            misused(world, cx, why);
        }
    }
}

/// True the first time the ability sees an item.
fn unseen(world: &mut World, cx: &Cx<'_>, item: Entity) -> bool {
    with_state(world, cx.key, |s| {
        let new = !s.items.contains(&item);
        if new {
            s.items.push(item);
        }
        new
    })
    .unwrap_or(false)
}

fn money(world: &mut World, who: Entity, amount: i32) {
    if amount > 0
        && let Some(character) = gid(world, who)
    {
        request(world, TalentRequest::Money { character, amount });
    }
}

fn permanent_stat(world: &mut World, cx: &Cx<'_>, p: &PermanentStat, object: Option<Entity>) {
    let id = fill_placeholder(world, p.placeholder, &p.identifier);
    let change = StatChange {
        value: p.value,
        remove_on_death: p.remove_on_death,
        max: p.max,
        set: p.set,
    };
    let to = if p.allies {
        friendly_crew(world, cx.owner)
    } else {
        vec![object.filter(|_| p.ability_target).unwrap_or(cx.owner)]
    };
    for c in to {
        change_saved_stat(world, c, p.stat, &id, change);
    }
}

fn give_item_stat(world: &mut World, cx: &Cx<'_>, item: Entity, given: &GivenItemStat) {
    if given.stat != ItemStat::None {
        let giver = gid(world, cx.owner);
        item_stats::give(world, item, given, &cx.talent.identifier, giver);
    }
}

/// Gives a stat to every item of the team's submarines with one of the tags
/// or identifiers (A.15).
fn give_to_tags(world: &mut World, cx: &Cx<'_>, given: &GivenItemStat, tags: &[String]) {
    let team = team_of(world, cx.owner);
    let items: Vec<Entity> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&i| {
            let sub = world.get::<SubIndex>(i).map(|s| s.0);
            sub.and_then(|s| sub_team(world, s)) == Some(team)
                && tags.iter().any(|t| is_called(world, i, t))
        })
        .collect();
    for i in items {
        give_item_stat(world, cx, i, given);
    }
}

fn tagged_prefabs(world: &World, tags: &[String], max: usize) -> usize {
    let Some(library) = world.get_resource::<WeaponLibrary>() else {
        return 0;
    };
    let tagged = |i: &&Entity| {
        prefab_of(world, **i)
            .and_then(|p| library.facts.get(p))
            .is_some_and(|f| {
                f.tags
                    .iter()
                    .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
            })
    };
    let items = &world.resource::<EntityOrder>().items;
    items.iter().filter(tagged).take(max).count()
}

fn push_limbs(
    world: &mut World,
    who: Entity,
    only: &[abyssal_content::characters::LimbType],
    force: f32,
    cap: f32,
) {
    let Some(rd) = world.get::<Ragdoll>(who) else {
        return;
    };
    let movement = rd.target_movement;
    if movement.length_squared() < 0.001 {
        return;
    }
    let mut direction = movement;
    direction.normalize();
    let push = Vec2::new(direction.x * force, direction.y * force);
    let bodies: Vec<_> = rd
        .limbs
        .iter()
        .filter(|l| !l.severed && (only.is_empty() || only.contains(&l.limb_type)))
        .map(|l| l.body)
        .collect();
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        for b in bodies {
            crate::sim::characters::ragdoll::apply_capped_force(
                physics.0.solver_mut(),
                b,
                push,
                cap,
            );
        }
    }
}

fn give_affliction(
    world: &mut World,
    who: Entity,
    id: &str,
    strength: f32,
    // The limb health it goes to.
    place: Option<usize>,
    stacking: bool,
) -> bool {
    let index = world
        .get_resource::<AfflictionRegistry>()
        .and_then(|r| r.0.index(id));
    let Some(index) = index else {
        return false;
    };
    let t = AttackAffliction::new(index, strength);
    with_healths(world, &[who], |hc, _, _, _, _| {
        let limb = hc
            .body
            .limbs
            .iter()
            .position(|l| place.is_some() && l.health_index == place);
        hc.health
            .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, limb, &t, stacking);
    });
    true
}

/// Turns an affliction into another one, where it is (A.37).
fn replace_affliction(world: &mut World, who: Entity, id: &str, new: &str, multiplier: f32) {
    let found = {
        let index = world
            .get_resource::<AfflictionRegistry>()
            .and_then(|r| r.0.index(id));
        let h = gid(world, who).and_then(|g| world.get_resource::<Healths>()?.0.get(&g));
        h.zip(index).and_then(|(h, i)| {
            h.afflictions()
                .find(|(a, _)| a.prefab == i)
                .map(|(a, limb)| (a.strength, limb))
        })
    };
    let Some((strength, health_index)) = found else {
        return;
    };
    crate::sim::effects::reduce_all_limbs(world, who, id, strength, None);
    if !new.is_empty() {
        give_affliction(world, who, new, strength * multiplier, health_index, true);
    }
}

/// Puts a new item into the owner's inventory, or into something in it
/// (A.34, A.53).
fn put_item(world: &mut World, cx: &Cx<'_>, item: &str, quality: i32) {
    let prefab = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.by_identifier.get(&item.to_lowercase()).copied());
    let Some(prefab) = prefab else {
        let text = format!(
            "talent \"{}\": no item is called \"{item}\"",
            cx.talent.identifier
        );
        complain(world, true, &text);
        return;
    };
    let at = super::conditions::position(world, cx.owner).unwrap_or([0.0; 2]);
    let sub = sub_of(world, cx.owner);
    let Some(owner) = gid(world, cx.owner) else {
        return;
    };
    let Some(e) = create_item(world, prefab, sub, at) else {
        return;
    };
    if quality > 0 {
        world.entity_mut(e).insert(ItemQuality(quality));
    }
    if let Some(id) = gid(world, e) {
        into_inventory(world, owner, id);
    }
}

/// Puts an item into a character's inventory, else into something there
/// that takes it; else it stays where it was made.
fn into_inventory(world: &mut World, owner: EntityId, item: EntityId) {
    with_world_inventories(world, |s, f| {
        let Some(inv) = s.character_inventory(owner) else {
            return;
        };
        if s.put_auto(f, item, inv, Some(owner), None, PutOptions::default()) {
            return;
        }
        let inside = s.get(inv).map(|i| i.all_items()).unwrap_or_default();
        for bag in inside {
            if let Some(&own) = s.owned_by(bag).first()
                && s.put_auto(f, item, own, Some(owner), None, PutOptions::default())
            {
                return;
            }
        }
    });
}

fn by_the_book(world: &mut World, owner: Entity, pay: i32, experience: i32, max: i32) {
    let main = world
        .get_resource::<RoundTalents>()
        .and_then(|r| r.main_sub);
    let captured: Vec<Entity> = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&c| {
            !friendly(world, owner, c)
                && world
                    .get::<Character>(c)
                    .is_some_and(|x| x.alive && x.species.eq_ignore_ascii_case("human"))
                && sub_of(world, c).is_some_and(|s| main.is_none_or(|m| m == s))
                && crate::sim::ai::objectives::combat::handcuffed(world, c)
        })
        .take(if max > 0 { max as usize } else { usize::MAX })
        .collect();
    for _ in captured {
        money(world, owner, pay);
        for c in friendly_crew(world, owner) {
            give_experience(world, c, experience);
        }
    }
}

// ---------------------------------------------------------------------
// Status effects (A.1–A.8, A.51)
// ---------------------------------------------------------------------

fn effect(cx: &Cx<'_>, def: &Arc<StatusEffectDef>, i: usize) -> EffectRef {
    EffectRef {
        def: Arc::clone(def),
        key: StateKey::Ability(cx.key, i as u16),
    }
}

fn status_effects(
    world: &mut World,
    cx: &Cx<'_>,
    effects: &Effects,
    reach: &Reach,
    object: Option<&AbilityObject>,
) {
    let owner = cx.owner;
    let within = |world: &World, c: Entity, max: f32| {
        max == f32::MAX || distance_squared(world, owner, c).is_some_and(|d| d <= max * max)
    };
    let to: Vec<Entity> = match reach {
        Reach::Attacker if object.is_some() => object
            .and_then(|o| o.attack.as_ref())
            .and_then(|a| a.attacker)
            .into_iter()
            .collect(),
        Reach::Allies {
            allow_self,
            max_distance,
            same_room,
            jobs,
        } => friendly_crew(world, owner)
            .into_iter()
            .filter(|&c| {
                (*allow_self || c != owner)
                    && (jobs.is_empty() || jobs.iter().any(|j| has_job(world, c, j)))
                    && (!same_room || in_same_room(world, c, owner))
                    && within(world, c, *max_distance)
            })
            .collect(),
        Reach::Apprenticeship { invert } => {
            let mut to = vec![owner];
            match apprentice_job(world, owner) {
                Some(job) => to.extend(friendly_crew(world, owner).into_iter().filter(|&c| {
                    job_of(world, c).is_some_and(|j| j.eq_ignore_ascii_case(&job) != *invert)
                })),
                None => misused(world, cx, "cannot find the apprentice's job"),
            }
            to
        }
        Reach::LastOrdered if object.is_none() => {
            let last = world.get::<LastOrdered>(owner).copied().unwrap_or_default();
            let second = crate::sim::characters::drag::ability_flag(
                world,
                owner,
                "allowsecondorderedtarget",
            );
            [last.last, last.before.filter(|_| second)]
                .into_iter()
                .flatten()
                .filter(|&c| c != owner && world.get::<Character>(c).is_some_and(|x| !x.removed))
                .collect()
        }
        Reach::NearestAlly { max_distance } if object.is_none() => {
            nearest_ally(world, owner, *max_distance, |_| true)
                .into_iter()
                .collect()
        }
        Reach::RandomAlly {
            max_distance,
            any_sub,
            allow_self,
        } => {
            let from = object.and_then(|o| o.character).unwrap_or(owner);
            let fits: Vec<Entity> = friendly_crew(world, from)
                .into_iter()
                .filter(|&c| {
                    (*allow_self || c != from)
                        && (*any_sub || sub_of(world, c) == sub_of(world, owner))
                        && distance_squared(world, from, c)
                            .is_some_and(|d| d < max_distance * max_distance)
                })
                .collect();
            if fits.is_empty() {
                return;
            }
            vec![fits[pick(world, fits.len())]]
        }
        Reach::NonHumans { max_distance } => {
            let all = &world.resource::<EntityOrder>().characters;
            all.iter()
                .copied()
                .filter(|&c| {
                    world
                        .get::<Character>(c)
                        .is_some_and(|x| !x.species.eq_ignore_ascii_case("human"))
                        && within(world, c, *max_distance)
                })
                .collect()
        }
        Reach::TandemFire { max_distance, tag } => {
            if object.is_some() {
                return misused(world, cx, NO_OBJECT_EFFECT);
            }
            if !uses(world, owner, tag) {
                return;
            }
            match nearest_ally(world, owner, *max_distance, |c| uses(world, c, tag)) {
                Some(other) => vec![owner, other],
                None => return,
            }
        }
        // The object's character, the selected one or the owner.
        _ => {
            let from_object = object
                .and_then(|o| o.character)
                .filter(|_| !effects.to_self);
            if let Some(c) = from_object {
                let limb = object.and_then(|o| o.limb);
                return on_character(world, cx, effects, c, limb);
            }
            let selected = world
                .get::<Interactor>(owner)
                .and_then(|i| i.selected_character)
                .filter(|_| effects.to_selected);
            vec![selected.unwrap_or(owner)]
        }
    };
    for c in to {
        on_character(world, cx, effects, c, None);
    }
}

/// Applies the effects to one character (A.1). An effect that sets off its
/// own ability again does nothing the second time.
fn on_character(
    world: &mut World,
    cx: &Cx<'_>,
    effects: &Effects,
    target: Entity,
    limb: Option<Target>,
) {
    let busy = with_state(world, cx.key, |s| std::mem::replace(&mut s.busy, true));
    if busy != Some(false) {
        return;
    }
    let owner = cx.owner;
    for (i, def) in effects.list.iter().enumerate() {
        let eff = effect(cx, def, i);
        let on_target = def.targets.any(F::USE_TARGET);
        if effects.set_user {
            let user = gid(world, if on_target { target } else { owner });
            crate::sim::effects::set_state_user(world, eff.key, user);
        }
        let single = |world: &mut World, entity: Entity, to: Target| {
            let action = ActionType::OnAbility;
            apply_effect_single(world, &eff, action, cx.dt, Some(entity), to, None);
        };
        if on_target {
            single(world, target, Target::Character(target));
        } else if def.targets.any(F::NEARBY_CHARACTERS) {
            let mut near = Vec::new();
            if let Some(at) = super::conditions::position(world, target) {
                crate::sim::effects::target::nearby(world, def, at, &mut near);
            }
            near.retain(|t| {
                let Some(c) = t.character() else { return true };
                if c == owner && !effects.nearby_self {
                    return false;
                }
                if friendly(world, c, owner) {
                    effects.nearby_allies
                } else {
                    effects.nearby_enemies
                }
            });
            let action = ActionType::OnAbility;
            apply_effect_list(world, &eff, action, cx.dt, Some(target), near, None);
        } else if let Some(l) = limb.filter(|_| def.targets.any(F::LIMB)) {
            single(world, owner, l);
        } else if def.targets.any(F::CHARACTER) {
            single(world, owner, Target::Character(target));
        } else {
            single(world, owner, Target::Character(owner));
        }
    }
    with_state(world, cx.key, |s| s.busy = false);
}

/// Both are in the same hull or in linked ones of a submarine.
fn in_same_room(world: &World, c: Entity, owner: Entity) -> bool {
    if c == owner {
        return true;
    }
    let hull = |e| world.get::<Character>(e).and_then(|x| x.hull);
    let (Some(a), Some(b)) = (hull(c), hull(owner)) else {
        return false;
    };
    if a == b {
        return true;
    }
    // Every hull that links lead to.
    let mut seen = vec![b];
    let mut i = 0;
    while i < seen.len() {
        if let Some(h) = world.get::<crate::sim::HullState>(seen[i]) {
            for &l in &h.linked {
                if !seen.contains(&l) {
                    seen.push(l);
                }
            }
        }
        i += 1;
    }
    sub_of(world, c) == sub_of(world, owner) && seen.contains(&a)
}

fn nearest_ally(
    world: &World,
    owner: Entity,
    max: f32,
    fits: impl Fn(Entity) -> bool,
) -> Option<Entity> {
    let mut best: Option<(Entity, f32)> = None;
    for c in friendly_crew(world, owner) {
        if c == owner || !fits(c) {
            continue;
        }
        if let Some(d) = distance_squared(world, owner, c)
            && best.is_none_or(|(_, b)| d < b)
        {
            best = Some((c, d));
        }
    }
    best.filter(|(_, d)| *d < max * max).map(|(c, _)| c)
}

/// A character uses an item with a tag.
fn uses(world: &World, c: Entity, tag: &str) -> bool {
    let Some(i) = world.get::<Interactor>(c) else {
        return false;
    };
    [i.selected, i.secondary].into_iter().flatten().any(|item| {
        item_tags(world, item)
            .iter()
            .any(|t| t.eq_ignore_ascii_case(tag))
    })
}

// ---------------------------------------------------------------------
// Apprenticeship (`02` §10)
// ---------------------------------------------------------------------

/// The job a character is an apprentice of.
fn apprentice_job(world: &World, who: Entity) -> Option<String> {
    let crew = world.get_resource::<crate::sim::info::Crew>()?;
    let mut jobs = crew.content.jobs.jobs.iter().map(|j| &j.identifier);
    jobs.find(|j| saved_stat(world, who, StatType::Apprenticeship, j) > 0.0)
        .cloned()
}

/// Gives every talent of one specialisation of the apprentice's job, drawn
/// at random.
fn graduate(world: &mut World, who: Entity) {
    let Some(job) = apprentice_job(world, who) else {
        complain(world, true, "a graduate is nobody's apprentice");
        return;
    };
    let Some(tree) = content(world).and_then(|c| c.tree(&job).cloned()) else {
        return;
    };
    let locked =
        |world: &World, t: &str| world.get::<Info>(who).is_none_or(|i| i.0.talents.locked(t));
    let mut sets: Vec<Vec<String>> = Vec::new();
    for sub in &tree.subtrees {
        if sub.kind != SubTreeKind::Specialization {
            continue;
        }
        let mut set: Vec<String> = Vec::new();
        for stage in &sub.stages {
            for t in &stage.talents {
                let shown = stage
                    .showcases
                    .iter()
                    .any(|s| s.talents.iter().any(|x| x.eq_ignore_ascii_case(t)));
                if !shown && !locked(world, t) && !set.contains(t) {
                    set.push(t.clone());
                }
            }
            for s in &stage.showcases {
                if s.talents.iter().any(|t| !locked(world, t)) {
                    let t = &s.talents[pick(world, s.talents.len())];
                    if !set.contains(t) {
                        set.push(t.clone());
                    }
                }
            }
        }
        sets.push(set);
    }
    if sets.is_empty() {
        return;
    }
    let chosen = sets.swap_remove(pick(world, sets.len()));
    for t in chosen {
        if super::has_talent(world, who, &t) {
            continue;
        }
        give(world, who, &t, true);
        if let Some(mut i) = world.get_mut::<Info>(who) {
            i.0.talents.resettable.insert(&t);
        }
    }
}
