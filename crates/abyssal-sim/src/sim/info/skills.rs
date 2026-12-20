// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Effective skill levels, stat values and skill gain of characters.
//! Rules: docs/specs/character-info.md §4.5 (effective level), §4.6 (skill
//! gain), §4.7 (stat values).

use abyssal_content::jobs::info::DEFAULT_MAX_GAIN;
use abyssal_content::jobs::settings::GainKind;
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::status_effects::GiveSkill;
use abyssal_core::random::range_i32;
use bevy_ecs::prelude::{Entity, World};

use super::{Crew, Info, InfoEvent, InfoEvents, InfoLibrary, game_id};
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::inventory::{Inventories, Kind};
use crate::sim::{ItemRef, Unsynced};

/// The five skills with override, bonus and gain speed stats (§4.5, §4.7).
const STANDARD_SKILLS: [&str; 5] = ["helm", "medical", "weapons", "electrical", "mechanical"];

fn standard(skill: &str) -> Option<&'static str> {
    STANDARD_SKILLS
        .iter()
        .find(|s| s.eq_ignore_ascii_case(skill))
        .copied()
}

/// The wearables a character wears (§4.5): its inventory slots in index
/// order, skipping `Any` and hand slots, each item once.
fn worn_items(world: &World, e: Entity) -> Vec<Entity> {
    let Some(id) = game_id(world, e) else {
        return Vec::new();
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return Vec::new();
    };
    let Kind::Character(c) = &inv.kind else {
        return Vec::new();
    };
    let index = world.resource::<crate::sim::EntityIndex>();
    let mut seen = Vec::new();
    for (i, stack) in inv.slots.iter().enumerate() {
        let t = c.types.get(i).copied().unwrap_or(slot::ANY);
        if t == slot::ANY || t & slot::HANDS != 0 {
            continue;
        }
        for item in stack {
            if let Some(ie) = index.get(*item)
                && !seen.contains(&ie)
            {
                seen.push(ie);
            }
        }
    }
    seen
}

/// Sum over the worn wearables of `pick(wearable data)`.
fn wearable_sum(world: &World, e: Entity, pick: &dyn Fn(&super::WearableData) -> f32) -> f32 {
    let Some(lib) = world.get_resource::<InfoLibrary>() else {
        return 0.0;
    };
    worn_items(world, e)
        .into_iter()
        .filter_map(|ie| world.get::<ItemRef>(ie))
        .filter_map(|r| lib.wearables.get(r.prefab))
        .flatten()
        .map(pick)
        .sum()
}

/// The wearable skill modifiers of a character for a skill (§4.5).
pub fn wearable_skill_modifier(world: &World, e: Entity, skill: &str) -> f32 {
    let key = skill.to_lowercase();
    wearable_sum(world, e, &|w| {
        w.skill_modifiers
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .sum()
    })
}

/// A character's stat value (§4.7): wearable stats plus the health
/// container's own and affliction stats; 0 without an info. Talent stats
/// and held items' stats are hooks. `stat` is lower case.
pub fn stat_value(world: &World, e: Entity, stat: &str) -> f32 {
    if world.get::<Info>(e).is_none() {
        return 0.0;
    }
    let wearables = wearable_sum(world, e, &|w| {
        w.stat_values
            .iter()
            .filter(|(k, _)| k == stat)
            .map(|(_, v)| *v)
            .sum()
    });
    let health = match (
        game_id(world, e),
        world.get_resource::<Healths>(),
        world.get_resource::<AfflictionRegistry>(),
    ) {
        (Some(id), Some(h), Some(reg)) => h.0.get(&id).map_or(0.0, |h| h.stat(&reg.0, stat)),
        _ => 0.0,
    };
    wearables + health
}

/// The product of the affliction skill multipliers (§4.5 step 4), in
/// health container order.
fn affliction_multiplier(world: &World, e: Entity) -> f32 {
    let (Some(id), Some(h), Some(reg)) = (
        game_id(world, e),
        world.get_resource::<Healths>(),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return 1.0;
    };
    let Some(h) = h.0.get(&id) else { return 1.0 };
    h.afflictions()
        .filter_map(|(a, _)| reg.0.prefabs.get(a.prefab).map(|p| a.skill_multiplier(p)))
        .product()
}

/// The effective skill level of a character (§4.5): job level, override
/// stat, affliction multipliers, wearable modifiers, bonus stat, floored
/// at 0, no upper clamp; 0 without an info or a job.
pub fn skill_level(world: &World, e: Entity, skill: &str) -> f32 {
    let Some(job) = world.get::<Info>(e).and_then(|i| i.0.job.as_ref()) else {
        return 0.0;
    };
    let mut level = job.level(skill);
    let std = standard(skill);
    if let Some(s) = std {
        let o = stat_value(world, e, &format!("{s}skilloverride"));
        if o > level {
            level = o;
        }
    }
    level *= affliction_multiplier(world, e);
    level += wearable_skill_modifier(world, e, skill);
    if let Some(s) = std {
        level += stat_value(world, e, &format!("{s}skillbonus"));
    }
    level.max(0.0)
}

/// "Increase skill level" (§4.6): assistant multiplier, gain speed stats,
/// the job's increase rule (a missing skill is added), extra level gain on
/// a new integer level, notification event.
pub fn increase_skill_level(world: &mut World, e: Entity, skill: &str, v: f32, force: bool) {
    let Some(info) = world.get::<Info>(e) else {
        return;
    };
    let Some(job) = &info.0.job else { return };
    let settings = world.resource::<Crew>().content.skill_settings.clone();
    let mut v = v;
    if job.identifier().eq_ignore_ascii_case("assistant") {
        v *= settings.assistant_multiplier;
    }
    v *= 1.0 + stat_value(world, e, "skillgainspeed");
    if let Some(s) = standard(skill) {
        v *= 1.0 + stat_value(world, e, &format!("{s}skillgainspeed"));
    }
    let extra = stat_value(world, e, "extralevelgain");
    // `GainSkillPastMaximum` is a talent ability flag (phase 5).
    let may_exceed = false;
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return;
    };
    let Some(job) = info.0.job.as_mut() else {
        return;
    };
    let (old, mut new) = job.increase_skill(skill, v, may_exceed, &settings);
    if new.floor() > old.floor() && extra != 0.0 {
        new = job.increase_skill(skill, extra, may_exceed, &settings).1;
    }
    // Ability hooks "on gain skill point" (talents) are phase 5.
    let Some(id) = game_id(world, e) else { return };
    if let Some(mut events) = world.get_resource_mut::<InfoEvents>() {
        events.0.push(InfoEvent::SkillChanged {
            character: id,
            skill: skill.to_owned(),
            old,
            new,
            force_notification: force,
        });
    }
}

/// "Apply skill gain" (§4.6): base gain ÷ max(job level, 15)^exponent,
/// at most `max_gain`, then [`increase_skill_level`].
pub fn apply_skill_gain(world: &mut World, e: Entity, skill: &str, g: f32, max_gain: f32) {
    let Some(job) = world.get::<Info>(e).and_then(|i| i.0.job.as_ref()) else {
        return;
    };
    let settings = &world.resource::<Crew>().content.skill_settings;
    let inc = job.gain_increase(skill, g, max_gain, settings);
    increase_skill_level(world, e, skill, inc, false);
}

/// The base gain of a site with the game mode's multiplier (§4.4).
pub fn site_gain(world: &World, kind: GainKind) -> f32 {
    let crew = world.resource::<Crew>();
    crew.content.skill_settings.gain(kind, crew.campaign)
}

/// "Set skill level" (§4.6): false without an info with a job.
pub fn set_skill_level(world: &mut World, e: Entity, skill: &str, level: f32) -> bool {
    let settings = match world.get_resource::<Crew>() {
        Some(c) => c.content.skill_settings.clone(),
        None => return false,
    };
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return false;
    };
    let Some(job) = info.0.job.as_mut() else {
        return false;
    };
    let old = job.set_skill(skill, level, &settings);
    let new = job.level(skill);
    if let Some(id) = game_id(world, e)
        && let Some(mut events) = world.get_resource_mut::<InfoEvents>()
    {
        events.0.push(InfoEvent::SkillChanged {
            character: id,
            skill: skill.to_owned(),
            old,
            new,
            force_notification: false,
        });
    }
    true
}

/// Repair completion (`repair.md` §7.5): every required skill gains
/// `SkillIncreasePerRepair` through "apply skill gain".
pub fn on_repaired(world: &mut World, character: Entity, skills: &[String]) {
    let g = site_gain(world, GainKind::Repair);
    for s in skills {
        apply_skill_gain(world, character, s, g, DEFAULT_MAX_GAIN);
    }
}

/// Sabotage (`repair.md` §7.10): every required skill increases by
/// `SkillIncreasePerSabotage`.
pub fn on_sabotaged(world: &mut World, character: Entity, skills: &[String]) {
    let g = site_gain(world, GainKind::Sabotage);
    for s in skills {
        increase_skill_level(world, character, s, g, false);
    }
}

/// `<GiveSkill>` of a status effect on a character (`status-effects.md`
/// §11.6): `randomskill` picks a job skill on the unsynced stream; × dt
/// with `usedeltatime`; proportional → apply skill gain, else increase.
pub fn give_skills(world: &mut World, character: Entity, gives: &[GiveSkill], dt: f32) {
    for g in gives {
        let skill = if g.skill.eq_ignore_ascii_case("randomskill") {
            let ids: Vec<String> = world
                .get::<Info>(character)
                .and_then(|i| i.0.job.as_ref())
                .map(|j| j.skills.iter().map(|s| s.identifier.clone()).collect())
                .unwrap_or_default();
            if ids.is_empty() {
                continue;
            }
            let n = ids.len() as i32;
            let i = range_i32(&mut world.resource_mut::<Unsynced>().0, 0, n).clamp(0, n - 1);
            ids[i as usize].clone()
        } else {
            g.skill.clone()
        };
        let amount = if g.use_delta_time {
            g.amount * dt
        } else {
            g.amount
        };
        if g.proportional {
            apply_skill_gain(world, character, &skill, amount, DEFAULT_MAX_GAIN);
        } else {
            increase_skill_level(world, character, &skill, amount, g.always_show_notification);
        }
    }
}
