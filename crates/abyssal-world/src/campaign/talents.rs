// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Talents and the campaign: what the crew's talents change in rewards and
//! prices, and what they ask for (money, standing, metadata, upgrades,
//! recipes).
//!
//! Rules: `docs/specs/talents/` 03 §5 (triggers), 04 (A.16, A.18, A.39,
//! A.41, A.47), 05 §3 and §6; `docs/specs/missions.md` §3.3, §6.6. Design:
//! ADR 0028.

use abyssal_content::talents::program::Trigger;
use abyssal_content::talents::stats::StatType;
use abyssal_formats::save::session::{Campaign, MetaValue, UnlockedRecipe};
use abyssal_sim::Simulation;
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::events::Payee;
use abyssal_sim::sim::supplies::{SupplyLevel, SupplyMode};
use abyssal_sim::sim::talents::{
    AbilityObject, LocationFacts, MissionFacts, RoundTalents, TalentRequest,
};

use super::reputation;
use super::round_state::RoundNotice;
use crate::map::missions::Mission;
use crate::map::{CampaignMap, MapContent};
use crate::round::{RoundContent, RoundView};
use crate::session::GameSession;
use crate::store::CrewStats;

const TEAM: &str = "Team1";

/// What the talents know of a round (`RoundTalents`) at its start.
pub(crate) fn round_facts(
    map: &CampaignMap,
    campaign: Option<&Campaign>,
    main_sub: usize,
    supplies: Option<(SupplyMode, SupplyLevel)>,
) -> RoundTalents {
    let location = map
        .current_location
        .and_then(|i| Some((map.locations.get(i)?.name_identifier.clone(), i)));
    let recipes = campaign
        .map(|c| {
            c.unlocked_recipes
                .iter()
                .filter(|r| r.team.eq_ignore_ascii_case(TEAM))
                .map(|r| r.identifier.clone())
                .collect()
        })
        .unwrap_or_default();
    RoundTalents {
        location,
        recipes,
        main_sub: Some(main_sub),
        supplies,
        ..RoundTalents::default()
    }
}

/// The crew knows a recipe from now on.
pub(crate) fn learn_recipe(c: &mut Campaign, item: String) {
    let known = c
        .unlocked_recipes
        .iter()
        .any(|r| r.identifier.eq_ignore_ascii_case(&item) && r.team.eq_ignore_ascii_case(TEAM));
    if !known {
        c.unlocked_recipes.push(UnlockedRecipe {
            identifier: item,
            team: TEAM.to_owned(),
            ..UnlockedRecipe::default()
        });
    }
}

/// The crew does not know a recipe any more.
pub(crate) fn forget_recipe(c: &mut Campaign, item: &str) {
    c.unlocked_recipes.retain(|r| {
        !(r.identifier.eq_ignore_ascii_case(item) && r.team.eq_ignore_ascii_case(TEAM))
    });
}

/// Carries out what a talent asked for.
pub(super) fn answer(round: &mut RoundView<'_>, content: &RoundContent, request: TalentRequest) {
    let crew = CrewStats::of(round.sim);
    let missions = |id| {
        let info = round.sim.character_info(id);
        info.map_or(0, |i| i.talents.missions_since_death)
    };
    // What the wallet gains shows by itself (`round-flow.md` §18.1).
    let earned = match request {
        TalentRequest::Money { character, amount } => Some((amount, Payee::Player(character))),
        TalentRequest::Insurance {
            character,
            per_mission,
        } => {
            let amount = per_mission.saturating_mul(missions(character));
            Some((amount, Payee::Bank))
        }
        _ => None,
    };
    if let Some((amount, payee)) = earned {
        if amount > 0 {
            super::money::give(round, payee, amount);
        }
        return;
    }
    let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) else {
        return;
    };
    match request {
        TalentRequest::Reputation { faction, amount } => {
            if let Some(f) = content.map.faction(&faction)
                && let Some(ch) = reputation::add(c, &crew, f, amount, f32::MAX, 0.0)
                && ch.increase() != 0
            {
                round.campaign.notices.push(RoundNotice::Reputation(ch));
            }
        }
        TalentRequest::Metadata { key, value } => {
            let value = MetaValue::Int(value);
            super::feats::remembered(round.sim, &key, &value);
            c.metadata.set(&key, value);
        }
        TalentRequest::Recipe { item } => learn_recipe(c, item),
        TalentRequest::Upgrade {
            prefab,
            category,
            level,
        } => crate::services::refit::add_free(round, content, &prefab, &category, level),
        TalentRequest::Money { .. } | TalentRequest::Insurance { .. } => {}
    }
}

/// What the conditions of talents ask about a mission (C.14).
fn mission_facts(
    content: &MapContent,
    map: &CampaignMap,
    campaign: Option<&Campaign>,
    mission: &Mission,
) -> MissionFacts {
    let standings = crate::store::campaign::factions(campaign, content);
    let origin = mission
        .origin
        .and_then(|o| map.locations.get(o))
        .and_then(|l| l.faction.as_deref());
    let liked = |faction: &str| crate::store::liked_most(&standings, faction);
    let affiliated = mission
        .prefab
        .reputation_rewards
        .iter()
        .filter(|r| r.amount > 0.0)
        .filter_map(|r| {
            if r.identifier.eq_ignore_ascii_case("location") {
                origin
            } else {
                Some(r.identifier.as_str())
            }
        })
        .any(liked);
    MissionFacts {
        kind: mission.prefab.mission_type.clone(),
        affiliated,
    }
}

/// What a mission's completion pays with the crew's talents
/// (`missions.md` §3.3, §6.6).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MissionPay {
    facts: MissionFacts,
}

impl MissionPay {
    /// For a mission of a campaign.
    pub fn of(content: &RoundContent, session: &GameSession, mission: &Mission) -> Self {
        Self {
            facts: mission_facts(&content.map, &session.map, session.campaign(), mission),
        }
    }

    fn object(&self) -> AbilityObject {
        AbilityObject {
            mission: Some(self.facts.clone()),
            ..AbilityObject::value(1.0)
        }
    }

    /// Gives everybody in the crew the experience of the mission: the share
    /// of the crew's stats, then for each member the talents of the others
    /// and its own.
    /// Returns what each gets before the latter.
    pub fn give_experience(&self, sim: &mut Simulation, experience: f32) -> i32 {
        let crew = sim.session_crew();
        let stat = StatType::MissionExperienceGainMultiplier;
        let mut together = 1.0;
        for &c in &crew {
            together += sim.stat(c, stat);
        }
        let amount = (experience * together) as i32;
        let thieves = sim.experience_thieves();
        let honest = crew.iter().filter(|c| thieves.iter().all(|(t, _)| t != *c));
        let honest = honest.count() as f32;
        // The cap: the shares have been made parts of 1 if there were more than all.
        let stolen: f32 = thieves.iter().map(|(_, s)| s).sum();
        let stolen = if stolen > 0.0 && stolen <= 1.0 + f32::EPSILON {
            100.0
        } else {
            stolen
        };
        for &c in &crew {
            let Some(e) = sim.world().resource::<EntityIndex>().get(c) else {
                continue;
            };
            let mut o = AbilityObject {
                character: Some(e),
                ..self.object()
            };
            for &other in crew.iter().filter(|o| **o != c) {
                sim.raise_talents(other, Trigger::OnAllyGainMissionExperience, &mut o);
            }
            sim.raise_talents(c, Trigger::OnGainMissionExperience, &mut o);
            let factor = o.value.unwrap_or(1.0);
            let own = (amount as f32 * factor) as i32;
            let share = thieves.iter().find(|(t, _)| *t == c).map(|(_, s)| *s);
            let got = match share {
                Some(share) => own + (amount as f32 * honest * share / 100.0) as i32,
                None => own - (own as f32 * stolen / 100.0) as i32,
            };
            sim.give_experience(c, got);
        }
        amount
    }

    /// The money the mission brings.
    pub fn money(&self, sim: &mut Simulation, reward: i32) -> i32 {
        let mut o = self.object();
        sim.raise_crew_talents_once(Trigger::OnGainMissionMoney, &mut o);
        let mut factor = o.value.unwrap_or(1.0);
        for c in sim.session_crew() {
            factor += sim.stat(c, StatType::MissionMoneyGainMultiplier);
        }
        (reward as f32 * factor) as i32
    }

    /// A reputation reward; only what is gained grows.
    pub fn reputation(&self, sim: &mut Simulation, amount: f32) -> f32 {
        if amount <= 0.0 {
            return amount;
        }
        let mut o = self.object();
        sim.raise_crew_talents(Trigger::OnCrewGainMissionReputation, Some(&mut o));
        amount * o.value.unwrap_or(1.0)
    }

    /// [`Self::reputation`] for showing it: no talent acts.
    pub fn preview_reputation(&self, sim: &Simulation, amount: f32) -> f32 {
        if amount <= 0.0 {
            return amount;
        }
        let mut o = self.object();
        for c in sim.session_crew() {
            sim.preview_talents(c, Trigger::OnCrewGainMissionReputation, &mut o);
        }
        amount * o.value.unwrap_or(1.0)
    }
}

/// Everybody in the crew completed one more mission since their last death.
pub(crate) fn count_mission(sim: &mut Simulation) {
    for c in sim.session_crew() {
        sim.edit_character_info(c, |i| {
            i.talents.missions_since_death = i.talents.missions_since_death.saturating_add(1);
        });
    }
}

/// Where the crew had been before the map moved on (`campaign-map.md` §8).
#[derive(Debug, Clone)]
pub(crate) struct Been {
    discovered: Vec<usize>,
    in_person: Vec<usize>,
}

impl Been {
    /// The state of a map now.
    pub fn at(map: &CampaignMap) -> Self {
        Self {
            discovered: map.discovered.clone(),
            in_person: in_person(map),
        }
    }

    /// Tells the crew's talents of what is new since.
    pub fn tell(self, round: &mut RoundView<'_>, content: &RoundContent) {
        let Some(map) = round.session.as_deref().map(|s| &s.map) else {
            return;
        };
        let new = |now: Vec<usize>, before: &[usize]| -> Vec<usize> {
            now.into_iter().filter(|l| !before.contains(l)).collect()
        };
        let discovered = new(map.discovered.clone(), &self.discovered);
        let visited = new(in_person(map), &self.in_person);
        for l in discovered {
            at_location(round, content, Trigger::OnLocationDiscovered, l);
        }
        for l in visited {
            at_location(round, content, Trigger::OnLocationVisited, l);
        }
    }
}

fn in_person(map: &CampaignMap) -> Vec<usize> {
    let remote = &map.visited_remotely;
    let own = map.visited.iter().filter(|l| !remote.contains(l));
    own.copied().collect()
}

/// The crew's talents learn that they came to a location for the first
/// time: `trigger` = discovered or visited.
fn at_location(round: &mut RoundView<'_>, content: &RoundContent, trigger: Trigger, l: usize) {
    let Some(session) = round.session.as_deref() else {
        return;
    };
    let Some(loc) = session.map.locations.get(l) else {
        return;
    };
    let standings = crate::store::campaign::factions(session.campaign(), &content.map);
    let reputation = loc.faction.as_deref().and_then(|f| {
        let s = standings
            .iter()
            .find(|s| s.identifier.eq_ignore_ascii_case(f))?;
        Some(s.value)
    });
    let facts = LocationFacts {
        kind: loc.location_type.clone(),
        has_outpost: loc.has_outpost(&content.map, session.map.radiation.as_ref()),
        reputation,
    };
    let mut o = AbilityObject {
        location: Some(facts),
        ..AbilityObject::default()
    };
    round.sim.raise_crew_talents(trigger, Some(&mut o));
}
