// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a mission's result brings: experience, money, reputation, campaign
//! data, a new location type, the prefab's actions, or the next leg of a
//! long mission.
//!
//! Rules: `docs/specs/missions.md` §3.3, §3.9, §6.6, Appendix B.

use abyssal_content::events::actions::Group;
use abyssal_core::random::range_i32;
use abyssal_sim::sim::events::combine_data;

use super::RoundMission;
use super::texts::{self, ReputationChange, reputation_changes};
use crate::campaign::facts;
use crate::campaign::round_state::{RoundNotice, drain_events};
use crate::campaign::summary::SummaryMission;
use crate::campaign::talents::{MissionPay, count_mission};
use crate::campaign::{money, reputation};
use crate::map::StoreTexts;
use crate::map::missions::{self, Mission};
use crate::map::model::PendingTypeChange;
use crate::map::rules::{ChangeTypeOptions, change_type};
use crate::map::type_change::ChangeRule;
use crate::round::{RoundContent, RoundView};
use crate::store::CrewStats;
use abyssal_content::missions::MissionClass;

/// The experience factor of a mission's difficulty (§3.3).
pub fn difficulty_factor(difficulty: Option<i32>) -> f32 {
    let t = ((difficulty.unwrap_or(0) as f32 - 1.0) / 3.0).clamp(0.0, 1.0);
    1.0 + 0.3 * t
}

/// The experience every crew member gets without talents (§6.6 step 3).
/// `biome` = the biome's experience per mark (1 without a level).
pub fn experience(m: &Mission, base_reward: i32, multiplier: f32, biome: f32) -> f32 {
    let p = &m.prefab;
    let xp = base_reward as f32 * p.experience_multiplier * multiplier;
    xp * biome * difficulty_factor(p.difficulty) + p.additional_experience
}

/// The location type change of a completed mission (§6.6).
pub(super) fn change_location(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
) {
    let (Some(el), Some(session)) = (
        &mission.prefab.location_type_change,
        round.session.as_deref_mut(),
    ) else {
        return;
    };
    let from = el.attr("from").unwrap_or("").trim();
    let map = &mut session.map;
    let Some(at) = mission
        .locations
        .into_iter()
        .find(|&l| map.locations.get(l).is_some_and(|l| l.is_type(from)))
    else {
        return;
    };
    if map.locations[at].type_changes_blocked(&content.map) {
        return;
    }
    let mut problems = Vec::new();
    let rule = ChangeRule::parse_of_mission(el, &mut problems);
    for p in problems {
        tracing::error!("mission {}: {p}", mission.prefab.identifier);
    }
    let [min, max] = rule.duration_range;
    if min > 0 {
        // The maximum is exclusive (§12 item 4).
        let timer = range_i32(&mut session.unsynced, min, max);
        map.locations[at].pending_type_change = Some(PendingTypeChange::Mission {
            identifier: mission.prefab.identifier.clone(),
            timer,
        });
        return;
    }
    let Some(ty) = content.map.location_type_index(&rule.to) else {
        tracing::error!(
            "mission {}: no location type \"{}\"",
            mission.prefab.identifier,
            rule.to
        );
        return;
    };
    let critically_radiated = map.locations[at].is_critically_radiated(map.radiation.as_ref());
    change_type(
        &content.map,
        &StoreTexts {
            english: &content.texts.english,
            current: &content.texts.current,
        },
        &mut map.locations[at],
        ty,
        ChangeTypeOptions {
            create_stores: true,
            unlock_missions: true,
            critically_radiated,
        },
        &mut session.unsynced,
    );
    map.locations[at].type_change_cooldown = rule.cooldown;
    missions::settle(map, &content.map, &mut session.unsynced);
}

/// The completion step (§6.6). Returns the final reward, `None` when the
/// mission went on instead or there is no campaign.
pub(super) fn complete(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    m: &RoundMission,
) -> Option<i32> {
    completion_step(round, content, &m.mission, m.base_reward().unwrap_or(0))
}

fn completion_step(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
    base: i32,
) -> Option<i32> {
    let session = round.session.as_deref_mut()?;
    if missions::continue_path(&mut session.map, mission, true) {
        return None;
    }
    let settings = session.settings();
    let biome = round
        .campaign
        .level
        .data
        .as_ref()
        .and_then(|d| content.map.level.biome(&d.biome))
        .map_or(1.0, |b| b.mission_experience);
    let xp = experience(mission, base, settings.experience_reward_multiplier, biome);
    let reward = texts::scaled(base, settings.mission_reward_multiplier);
    let pay = MissionPay::of(content, session, mission);
    let xp = pay.give_experience(round.sim, xp);
    let reward = pay.money(round.sim, reward);
    let changes: Vec<_> = reputation_changes(content, &session.map, mission);
    // Players with a salary get their share, the bank the rest.
    let for_bank = money::share_reward(round, reward);
    if let Some(c) = round.session.as_deref_mut()?.campaign_mut() {
        if for_bank > 0 {
            c.wallet
                .set_balance(c.wallet.balance.saturating_add(for_bank));
        }
        count_mission(round.sim);
        for ReputationChange {
            faction,
            amount,
            opposing,
        } in changes
        {
            let amount = if opposing {
                amount
            } else {
                pay.reputation(round.sim, amount)
            };
            let crew = CrewStats::of(round.sim);
            if let Some(ch) = reputation::add(c, &crew, faction, amount, f32::MAX, 0.0)
                && ch.increase() != 0
            {
                round.campaign.notices.push(RoundNotice::Reputation(ch));
            }
        }
    }
    tracing::info!(
        "mission {} completed: {reward} mk, {xp} experience",
        mission.prefab.identifier
    );
    run_actions(round, content, mission, &mission.prefab.on_complete.actions);
    if let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        for d in &mission.prefab.data_rewards {
            let current = c.metadata.get(&d.identifier).map(facts::to_sim);
            match combine_data(d.operation, current.as_ref(), &d.value) {
                Some(v) => {
                    let value = facts::to_save(&v);
                    crate::campaign::feats::remembered(round.sim, &d.identifier, &value);
                    c.metadata.set(&d.identifier, value);
                }
                None => tracing::error!(
                    "mission {}: the data reward \"{}\" is not a number",
                    mission.prefab.identifier,
                    d.identifier
                ),
            }
        }
    }
    facts::sync(round, content);
    Some(reward)
}

/// The failure step (§6.6).
pub(super) fn fail(round: &mut RoundView<'_>, content: &RoundContent, mission: &Mission) {
    if let Some(s) = round.session.as_deref_mut()
        && missions::continue_path(&mut s.map, mission, false)
    {
        return;
    }
    let actions = &mission.prefab.on_failure;
    if actions.campaign_only && round.session.is_none() {
        return;
    }
    run_actions(round, content, mission, &actions.actions);
}

fn run_actions(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    mission: &Mission,
    actions: &Group,
) {
    if actions.is_empty() {
        return;
    }
    facts::sync(round, content);
    let run = round
        .sim
        .mission_actions(&mission.prefab.identifier, actions);
    let Some(mut run) = run else { return };
    // What the actions ask of the campaign is answered after the whole list,
    // or when one of them needs an answer to go on.
    loop {
        let waits = round.sim.run_mission_actions(&mut run);
        if !drain_events(round, content, Some(mission)) || !waits {
            break;
        }
    }
}

/// The steps of missions that got their result on the map (§3.6, §3.8).
pub fn run_outcomes(round: &mut RoundView<'_>, content: &RoundContent) {
    // An action can change the map again; what that brings waits for the
    // next call.
    let outcomes = round
        .session
        .as_deref_mut()
        .map(|s| missions::take_outcomes(&mut s.map))
        .unwrap_or_default();
    for o in outcomes {
        if o.completed {
            completion_step(round, content, &o.mission, o.mission.prefab.reward);
        } else {
            fail(round, content, &o.mission);
        }
    }
}

/// The missions of the round summary (§9.4).
pub fn summary(content: &RoundContent, round: &RoundView<'_>) -> Vec<SummaryMission> {
    let Some(map) = super::places(round) else {
        return Vec::new();
    };
    let session = round.session.as_deref();
    let multiplier = texts::reward_multiplier(round);
    let t = |tag: &str| content.texts.lookup(tag);
    let entry = |m: &Mission, reputation: bool| SummaryMission {
        identifier: m.prefab.identifier.clone(),
        header: texts::header(&t, &m.prefab),
        difficulty: m.prefab.difficulty.map_or(0, |d| d.max(0) as u32),
        reputation: reputation
            .then(|| texts::reputation_line(content, session?, round.sim, m))
            .flatten(),
        texts: Vec::new(),
        state: None,
    };
    let mut out = Vec::new();
    for r in &round.campaign.missions.list {
        let m = &r.mission;
        if !(m.shown_in_menus() || r.end_message_shows()) {
            continue;
        }
        let mut e = entry(m, !m.failed);
        let reward = r.reward(multiplier);
        if let Some(paid) = r.final_reward.filter(|p| *p > 0 && !m.failed) {
            let total = reward.map_or(paid, |r| r.total);
            let shown = reward.unwrap_or(texts::Reward { total, cargo: None });
            e.texts
                .push(texts::reward_line(&content.texts, &shown, paid - total));
        }
        let neutral = m.prefab.neutral_text(&t);
        let fight = match &r.runtime {
            super::Runtime::Combat(x) => Some(x),
            _ => None,
        };
        let message = if let Some(x) = fight.filter(|_| m.completed) {
            super::combat::success(&t, &m.prefab, x.winner).unwrap_or_default()
        } else if m.completed {
            m.prefab.success_text(&t)
        } else {
            match neutral {
                Some(n) if !m.failed => n,
                _ => m.prefab.failure_text(&t),
            }
        };
        if !message.is_empty() {
            e.texts
                .push(texts::fill(&content.texts, map, m, reward, &message));
        }
        if let Some(x) = fight {
            // For everybody it is their own team that counts.
            let me = round.sim.controlled();
            let team = me.and_then(|c| round.sim.character_info(c)).map(|i| i.team);
            let shown = m.prefab.presentation.completion_state;
            e.state = shown.then(|| x.winner.is_some() && x.winner == team);
        } else if m.prefab.presentation.completion_state && (m.completed || m.failed) {
            e.state = Some(m.completed);
        }
        out.push(e);
    }
    if session.is_none() {
        return out;
    }
    // Selected missions that were not played: those of the start location
    // that take place there or lead to the selected destination, and its
    // side objectives; then the destination's side objectives here.
    let start = round.campaign.level.start;
    let destination = map.selected_location;
    let fits =
        |m: &Mission| m.in_location() || destination.is_some_and(|d| m.locations.contains(&d));
    let listed = |l: Option<usize>| {
        l.and_then(|l| map.locations.get(l))
            .into_iter()
            .flat_map(|l| l.missions.available())
            .filter(|m| m.round_slot.is_none() && m.shown_in_menus())
    };
    let here = listed(start).filter(|m| (m.selected || m.prefab.side_objective) && fits(m));
    let there = listed(destination.filter(|_| destination != start))
        .filter(|m| m.prefab.side_objective && start.is_some_and(|s| m.locations.contains(&s)));
    for m in here.chain(there) {
        let mut e = entry(m, true);
        let reward = match m.prefab.class {
            Some(MissionClass::Cargo | MissionClass::SubmarineEncounter) => None,
            _ => Some(texts::Reward {
                total: texts::scaled(m.prefab.reward, multiplier),
                cargo: None,
            }),
        };
        if let Some(r) = &reward {
            e.texts.push(texts::reward_line(&content.texts, r, 0));
        }
        e.texts.push(texts::description(content, map, m, reward));
        out.push(e);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn mission(attrs: &str) -> Mission {
        let xml = format!(r#"<Missions><CustomMission identifier="m" {attrs}/></Missions>"#);
        let doc = abyssal_xml::Document::parse(&xml).unwrap();
        let c = abyssal_content::missions::MissionContent::build(&[
            abyssal_content::missions::MissionSource {
                root: &doc.root,
                priority: 0,
                package: Default::default(),
                folder: String::new(),
                resolve: &|_| None,
            },
        ]);
        Mission::new(&Arc::clone(&c.prefabs[0]), [0, 1])
    }

    #[test]
    fn difficulty_and_experience() {
        let f = |d| (difficulty_factor(d) * 100.0).round();
        assert_eq!(
            [None, Some(1), Some(2), Some(3), Some(4)].map(f),
            [100.0, 100.0, 110.0, 120.0, 130.0]
        );
        let m = mission(r#"reward="2000" difficulty="3""#);
        assert_eq!(experience(&m, 2000, 1.0, 0.09) as i32, 216);
        let m = mission(r#"experiencemultiplier="0.5" additionalexperiencegain="25""#);
        assert_eq!(experience(&m, 1000, 2.0, 0.1) as i32, 125);
    }
}
