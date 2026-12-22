// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Effective skill levels, stat values and skill gain of characters.
//! Rules: docs/specs/character-info.md §4.5 (effective level), §4.6 (skill
//! gain), §4.7 (stat values).

use abyssal_content::jobs::info::DEFAULT_MAX_GAIN;
use abyssal_content::jobs::settings::GainKind;
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::status_effects::GiveSkill;
use abyssal_content::talents::program::Trigger;
use abyssal_core::random::range_i32;
use bevy_ecs::prelude::{Entity, World};

use super::{Crew, Info, InfoEvent, InfoEvents, InfoLibrary, game_id};
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::inventory::{Inventories, Kind};
use crate::sim::talents::{AbilityObject, SkillGain, raise, raise_for_crew};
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

/// The worn items their wearer can use without holding them
/// (`interaction.md` §7), in slot order.
pub(crate) fn usable_when_worn(world: &World, e: Entity) -> Vec<Entity> {
    let Some(lib) = world.get_resource::<InfoLibrary>() else {
        return Vec::new();
    };
    let mut worn = worn_items(world, e);
    worn.retain(|&i| {
        world
            .get::<ItemRef>(i)
            .and_then(|r| lib.wearables.get(r.prefab))
            .is_some_and(|w| w.iter().any(|w| w.used_when_worn))
    });
    worn
}

/// Sum over the worn wearables of `pick(wearable data)`.
fn wearable_sum(world: &World, e: Entity, pick: &dyn Fn(&super::WearableData) -> f32) -> f32 {
    let Some(lib) = world.get_resource::<InfoLibrary>() else {
        return 0.0;
    };
    worn_items(world, e)
        .into_iter()
        .filter_map(|ie| first_wearable(world, lib, ie))
        .map(pick)
        .sum()
}

/// The first wearable of a worn item, the only one whose modifiers count
/// (`character-info.md` §4.5: a prosthesis has one for each side), while
/// the item contains what it requires.
fn first_wearable<'a>(
    world: &World,
    lib: &'a InfoLibrary,
    item: Entity,
) -> Option<&'a super::WearableData> {
    let w = lib
        .wearables
        .get(world.get::<ItemRef>(item)?.prefab)?
        .first()?;
    crate::sim::weapons::item_use::has_contained(world, item, w.component).then_some(w)
}

/// The stats a character has from holding an item (`<StatValue>` of the
/// holdable part), for each held item.
fn held_stats(world: &World, e: Entity) -> impl Iterator<Item = &(String, f32)> {
    let store = world.get_resource::<Inventories>();
    let index = world.get_resource::<crate::sim::EntityIndex>();
    let lib = world.get_resource::<InfoLibrary>();
    let held = game_id(world, e)
        .zip(store)
        .map(|(id, s)| s.held_items(id))
        .unwrap_or_default();
    held.into_iter()
        .filter_map(move |i| world.get::<ItemRef>(index?.get(i)?))
        .filter_map(move |r| lib?.held_stats.get(r.prefab))
        .flatten()
}

/// The summed stat values of the worn wearables and the held items.
pub(crate) fn worn_stats(world: &World, e: Entity) -> Vec<(String, f32)> {
    let Some(lib) = world.get_resource::<InfoLibrary>() else {
        return Vec::new();
    };
    let mut out: Vec<(String, f32)> = Vec::new();
    for (k, v) in held_stats(world, e) {
        match out.iter_mut().find(|(s, _)| s == k) {
            Some((_, sum)) => *sum += v,
            None => out.push((k.clone(), *v)),
        }
    }
    for ie in worn_items(world, e) {
        for (k, v) in first_wearable(world, lib, ie)
            .into_iter()
            .flat_map(|w| &w.stat_values)
        {
            match out.iter_mut().find(|(s, _)| s == k) {
                Some((_, sum)) => *sum += v,
                None => out.push((k.clone(), *v)),
            }
        }
    }
    out
}

/// The stat values of what is worn on one limb: once for every sprite
/// there.
pub fn limb_stat(
    world: &World,
    e: Entity,
    limb: abyssal_content::characters::LimbType,
    stat: &str,
) -> f32 {
    let limb = format!("{limb:?}").to_lowercase();
    wearable_sum(world, e, &|w| {
        let sprites = w.limbs.iter().filter(|l| **l == limb).count() as f32;
        w.stat_values
            .iter()
            .filter(|(k, _)| k == stat)
            .map(|(_, v)| *v * sprites)
            .sum()
    })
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

/// A character's stat value (§4.7): what it wears and holds plus the
/// stats of talents, permanent ones and those of afflictions, which the
/// health container sums; 0 without an info. `stat` is lower case.
pub fn stat_value(world: &World, e: Entity, stat: &str) -> f32 {
    stat_parts(world, e, stat).0
}

/// [`stat_value`] without the permanent stats of the info
/// (`talents/05-stats-and-effects.md` §3).
pub fn stat_without_saved(world: &World, e: Entity, stat: &str) -> f32 {
    let (all, saved) = stat_parts(world, e, stat);
    all - saved
}

/// The stat value and the part that is permanent.
fn stat_parts(world: &World, e: Entity, stat: &str) -> (f32, f32) {
    if world.get::<Info>(e).is_none() {
        return (0.0, 0.0);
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
        (Some(id), Some(h), Some(reg)) => h.0.get(&id).map_or((0.0, 0.0), |h| {
            (h.own_stat(&reg.0, stat), h.saved_stat(stat))
        }),
        _ => (0.0, 0.0),
    };
    let held: f32 = held_stats(world, e)
        .filter(|(k, _)| k == stat)
        .map(|(_, v)| *v)
        .sum();
    (wearables + held + health.0, health.1)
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
    increase(world, e, skill, v, force, false);
}

/// [`increase_skill_level`] by a talent: talents that answer a gained
/// skill can tell.
pub(crate) fn increase_by_ability(world: &mut World, e: Entity, skill: &str, v: f32) {
    increase(world, e, skill, v, false, true);
}

fn increase(world: &mut World, e: Entity, skill: &str, v: f32, force: bool, from_ability: bool) {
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
    let may_exceed = crate::sim::characters::drag::ability_flag(world, e, "gainskillpastmaximum");
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return;
    };
    let Some(job) = info.0.job.as_mut() else {
        return;
    };
    let (old, new) = job.increase_skill(skill, v, may_exceed, &settings);
    let rose = new.floor() > old.floor();
    if rose && extra != 0.0 {
        job.increase_skill(skill, extra, may_exceed, &settings);
    }
    if rose {
        let gain = SkillGain {
            skill: skill.to_owned(),
            from_ability,
        };
        let mut object = AbilityObject {
            character: Some(e),
            skill: Some(gain),
            ..AbilityObject::value(v.max(1.0))
        };
        raise(world, e, Trigger::OnGainSkillPoint, &mut object);
        raise_for_crew(world, e, Trigger::OnAllyGainSkillPoint, &mut object);
    }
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

/// Gives experience points with the gain rule of `talents/01-experience.md`
/// §3.1.
pub fn give_experience(world: &mut World, e: Entity, amount: i32) {
    let stat = stat_value(world, e, "experiencegainmultiplier");
    let Some(gain) = world
        .get_mut::<Info>(e)
        .and_then(|mut i| i.0.give_experience(amount, stat))
    else {
        return;
    };
    if gain.1 > gain.0
        && let Some(id) = game_id(world, e)
        && let Some(mut events) = world.get_resource_mut::<InfoEvents>()
    {
        events.0.push(InfoEvent::ExperienceGained {
            character: id,
            amount: gain.1 - gain.0,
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
        let amount = match world.get::<Info>(character).and_then(|i| i.0.job.as_ref()) {
            Some(job) if g.proportional => {
                let settings = &world.resource::<Crew>().content.skill_settings;
                job.gain_increase(&skill, amount, DEFAULT_MAX_GAIN, settings)
            }
            Some(_) => amount,
            None => continue,
        };
        let force = g.always_show_notification;
        increase(world, character, &skill, amount, force, !g.trigger_talents);
    }
}

/// The skills an attacker of the player's team learns from hurting an enemy
/// (`character-health.md` §15.4): `result` = the admitted afflictions
/// (registry index, strength).
pub(crate) fn hostile_damage_gain(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    result: &[(usize, f32)],
) {
    use abyssal_content::jobs::Team;
    if !matches!(super::team_of(world, attacker), Team::Team1 | Team::Team2) {
        return;
    }
    let combat_strength = world
        .get_resource::<crate::sim::ai::enemy::EnemyAis>()
        .and_then(|a| a.0.get(&target))
        .map(|e| e.params.combat_strength);
    if combat_strength.is_none() && super::team_of(world, attacker) == super::team_of(world, target)
    {
        return;
    }
    let (weapons, medical) = {
        let (Some(id), Some(h), Some(reg)) = (
            game_id(world, target),
            world.get_resource::<Healths>(),
            world.get_resource::<AfflictionRegistry>(),
        ) else {
            return;
        };
        let Some(h) = h.0.get(&id) else { return };
        hostile_gains(
            &reg.0,
            result,
            h.max_vitality,
            h.params.poison_vulnerability,
            combat_strength,
        )
    };
    let factor = site_gain(world, GainKind::HostileDamage);
    // Matches original behaviour: one hit gives at most 1.
    if medical > 0.0 {
        apply_skill_gain(world, attacker, "medical", medical * factor, 1.0);
    }
    if weapons > 0.0 {
        apply_skill_gain(world, attacker, "weapons", weapons * factor, 1.0);
    }
}

/// The weapons and the medical part of §15.4, before the settings' factor.
fn hostile_gains(
    reg: &abyssal_content::afflictions::AfflictionPrefabs,
    result: &[(usize, f32)],
    max_vitality: f32,
    poison_vulnerability: f32,
    combat_strength: Option<f32>,
) -> (f32, f32) {
    let (mut weapons, mut medical) = (0.0, 0.0);
    for &(index, strength) in result {
        let Some(p) = reg.prefabs.get(index).filter(|p| !p.is_buff) else {
            continue;
        };
        let decrease = p.nominal_decrease(strength);
        medical += p.medical_skill_gain
            * if p.is_type("poison") || p.is_type("paralysis") {
                // The base dose again: it was scaled when it was applied.
                let mut dose = strength;
                if max_vitality > 0.0 {
                    dose /= max_vitality / 100.0;
                }
                if poison_vulnerability > 0.0 {
                    dose /= poison_vulnerability;
                }
                let target = combat_strength.unwrap_or(max_vitality);
                dose * (0.5 + 1.5 * (target / 1000.0).clamp(0.0, 1.0))
            } else {
                decrease
            };
        weapons += decrease * p.weapons_skill_gain;
    }
    (weapons, medical)
}

/// The medical skill a healer learns from a friend's gained vitality
/// (§15.4).
pub(crate) fn healing_gain(world: &mut World, healer: Entity, target: Entity, vitality: f32) {
    let enemy = world
        .get_resource::<crate::sim::ai::enemy::EnemyAis>()
        .is_some_and(|a| a.0.contains_key(&target));
    if vitality <= 0.0 || enemy || super::team_of(world, healer) != super::team_of(world, target) {
        return;
    }
    let g = vitality * site_gain(world, GainKind::FriendlyHealed);
    apply_skill_gain(world, healer, "medical", g, DEFAULT_MAX_GAIN);
}

#[cfg(test)]
mod tests {
    use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};

    use super::hostile_gains;

    /// `character-health.md` §15.4: wounds by their vitality decrease,
    /// poison by its base dose and the target's strength, buffs not at all.
    #[test]
    fn hurting_an_enemy_teaches_weapons_and_medicine() {
        let doc = abyssal_xml::Document::parse(
            r#"<Afflictions>
  <Affliction identifier="wound" type="damage" maxstrength="200" weaponsskillgain="1" medicalskillgain="0">
    <Effect minstrength="0" maxstrength="200" minvitalitydecrease="0" maxvitalitydecrease="200"/></Affliction>
  <Affliction identifier="venom" type="poison" maxstrength="200" medicalskillgain="2"/>
  <Affliction identifier="calm" type="buff" isbuff="true" maxstrength="200" weaponsskillgain="5" medicalskillgain="5"/>
</Afflictions>"#,
        )
        .expect("fixture");
        let reg = AfflictionPrefabs::build(&[AfflictionFile {
            root: &doc.root,
            priority: 0,
            file: "test.xml".to_owned(),
        }]);
        let index = |id: &str| {
            reg.prefabs
                .iter()
                .position(|p| p.identifier == id)
                .expect("prefab")
        };
        let gains = |id: &str, s: f32, strength: Option<f32>| {
            hostile_gains(&reg, &[(index(id), s)], 200.0, 0.5, strength)
        };
        let (weapons, medical) = gains("wound", 20.0, None);
        assert!((weapons - 20.0).abs() < 0.01 && medical == 0.0, "{weapons}");
        // Applied: base dose 10 × (200 / 100) × 0.5 = 10. A target of
        // strength 1000 doubles it, a harmless one halves it; gain 2.
        assert!((gains("venom", 10.0, Some(1000.0)).1 - 40.0).abs() < 0.01);
        assert!((gains("venom", 10.0, Some(0.0)).1 - 10.0).abs() < 0.01);
        assert_eq!(gains("calm", 50.0, None), (0.0, 0.0));
    }
}
