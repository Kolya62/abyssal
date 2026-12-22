// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which music fits the round now: the music type of the game screen and
//! the biome's noise loop.
//!
//! Rules: `docs/specs/world-audio.md` §14.1, §14.2. The player that fades
//! and switches the tracks is `play/sound.rs`.

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::levels::LevelParamsSet;
use abyssal_sim::Simulation;
use abyssal_sim::sim::music::MusicFacts;
use abyssal_world::map::LevelType;
use abyssal_world::round::{RoundInfo, RoundLevel, RoundView};

use crate::play::sound::{GameMusic, MusicTypes};

/// Seconds of a trip that count as its start (§14.1 rule 8).
const START_TIME: f64 = 120.0;
/// Ticks between two looks at the round; the player itself re-evaluates
/// every 5 s.
const LOOK_INTERVAL: u64 = 30;

/// A creature in earshot with music of its own.
#[derive(Debug, Clone, PartialEq)]
struct Monster {
    kind: String,
    weight: f32,
}

/// The inputs of §14.1 in rule order.
#[derive(Debug, Clone, PartialEq, Default)]
struct Situation {
    /// Rule 2.
    mission: Option<String>,
    /// A character is controlled (rule 3).
    controlled: bool,
    in_ruins: bool,
    in_wreck: bool,
    /// In an outpost level: the types to try, best first.
    outpost: Vec<String>,
    end_biome: bool,
    monsters: Vec<Monster>,
    deep: bool,
    flooded: bool,
    level_end: bool,
    start: bool,
}

impl Situation {
    /// The first rule that applies. `roll` draws from 0…1.
    fn music(&self, types: &MusicTypes, roll: &mut dyn FnMut() -> f32) -> String {
        if let Some(m) = self.mission.as_ref().filter(|m| !m.is_empty()) {
            return m.clone();
        }
        if self.controlled {
            if self.in_ruins {
                return "ruins".to_owned();
            }
            if self.in_wreck {
                return "wreck".to_owned();
            }
            if let Some(t) = self.outpost.iter().find(|t| types.has(t)) {
                return t.clone();
            }
        }
        if self.end_biome {
            return "endlevel".to_owned();
        }
        if !self.monsters.is_empty() {
            let total: f32 = self.monsters.iter().map(|m| m.weight.max(0.0)).sum();
            let mut r = roll() * total;
            let chosen = self.monsters.iter().find(|m| {
                r -= m.weight.max(0.0);
                r <= 0.0
            });
            if let Some(m) = chosen.or(self.monsters.last()) {
                return m.kind.clone();
            }
        }
        let rest = [
            (self.deep, "deep"),
            (self.flooded, "flooded"),
            (self.level_end, "levelend"),
            (self.start, "start"),
        ];
        rest.iter()
            .find(|(on, _)| *on)
            .map_or("default", |(_, t)| t)
            .to_owned()
    }
}

/// The creatures whose own music may play (§14.1 rule 5).
fn monsters(facts: &MusicFacts, species: &CharacterPrefabs, types: &MusicTypes) -> Vec<Monster> {
    facts
        .monsters
        .iter()
        .filter_map(|m| {
            let p = &species.get(&m.species)?.params;
            (types.suits(&p.music_type, facts.intensity)
                && m.distance < facts.monster_range * p.music_range)
                .then(|| Monster {
                    kind: p.music_type.clone(),
                    weight: p.music_commonness,
                })
        })
        .collect()
}

/// Watches the round and tells the player what fits.
#[derive(Debug, Default)]
pub struct MusicWatch {
    current: Option<GameMusic>,
}

impl MusicWatch {
    /// The next update chooses the music anew.
    pub fn refresh(&mut self) {
        self.current = None;
    }

    /// The music now; looked up afresh twice a second. `camera_y` is the
    /// camera's world height in simulation space; while a camera moment
    /// runs (`cinematic`) nobody is controlled.
    pub fn update(
        &mut self,
        round: &RoundView<'_>,
        species: &CharacterPrefabs,
        levels: &LevelParamsSet,
        types: &MusicTypes,
        camera_y: f32,
        cinematic: bool,
    ) -> GameMusic {
        if round.sim.ticks().is_multiple_of(LOOK_INTERVAL) || self.current.is_none() {
            let mut facts = round.sim.music_facts();
            if cinematic {
                facts = MusicFacts {
                    intensity: facts.intensity,
                    ..MusicFacts::default()
                };
            }
            let s = situation(round, &facts, species, types, camera_y);
            self.current = Some(GameMusic {
                kind: s.music(types, &mut fastrand::f32),
                intensity: facts.intensity,
                noise: noise_loop(round, levels),
            });
        }
        self.current.clone().unwrap_or_default()
    }
}

fn outpost_level(round: &RoundView<'_>) -> bool {
    match &round.campaign.level.data {
        Some(d) => d.level_type == LevelType::Outpost,
        None => round
            .level
            .level
            .as_ref()
            .is_some_and(|l| l.level_type == LevelType::Outpost),
    }
}

fn situation(
    round: &RoundView<'_>,
    facts: &MusicFacts,
    species: &CharacterPrefabs,
    types: &MusicTypes,
    camera_y: f32,
) -> Situation {
    let (sim, info): (&Simulation, &RoundInfo) = (round.sim, round.info);
    let level: &RoundLevel = round.level;
    let loaded = level.level.is_some() || round.campaign.level.data.is_some();
    let outpost = loaded && outpost_level(round);
    let start = round.session.as_deref().and_then(|s| {
        let l = s.map.locations.get(round.campaign.level.start?)?;
        Some(l.location_type.clone())
    });
    let outpost_types = match (&start, &round.campaign.content) {
        (Some(id), Some(content)) if outpost => content
            .map
            .location_type(id)
            .and_then(|t| t.background_music.clone())
            .into_iter()
            .chain([id.clone()])
            .map(|t| t.to_lowercase())
            .collect(),
        _ => Vec::new(),
    };
    let in_ruins = facts.controlled.is_some_and(|p| {
        let p = abyssal_world::level::math::IPoint::new(p[0] as i32, p[1] as i32);
        level
            .level
            .iter()
            .flat_map(|l| &l.ruins)
            .any(|r| r.area.contains(p))
    });
    let camera_deep = sim
        .real_world_depth(camera_y)
        .is_some_and(|d| d > sim.submarine_crush_depth(info.main_sub));
    Situation {
        mission: round.campaign.missions.music().map(str::to_lowercase),
        controlled: facts.controlled.is_some(),
        in_ruins,
        in_wreck: facts.in_wreck,
        outpost: outpost_types,
        end_biome: round.campaign.end_biome,
        monsters: monsters(facts, species, types),
        deep: facts.damage_depth || camera_deep,
        flooded: facts.flooded,
        level_end: loaded
            && abyssal_world::campaign::round_state::exit_input(round).at_end_exit(info.main_sub),
        start: loaded && !outpost && sim.ticks() as f64 * abyssal_sim::sim::STEP < START_TIME,
    }
}

/// §14.2: the biome whose noise loop plays, if any.
fn noise_loop(round: &RoundView<'_>, levels: &LevelParamsSet) -> Option<String> {
    let biome = round.level.biome.as_ref()?;
    if outpost_level(round) {
        let params = levels.get(round.level.generation_params.as_deref()?)?;
        if !params.noise_loop_in_outpost {
            return None;
        }
    }
    // On the way to the end the start's biome is still heard.
    if round.campaign.end_biome
        && let Some(map) = round.session.as_deref().map(|s| &s.map)
        && let Some(start) = round.campaign.level.start
        && !map.end_locations.contains(&start)
        && let Some(b) = map.locations.get(start).and_then(|l| l.biome.as_ref())
    {
        return Some(b.to_lowercase());
    }
    Some(biome.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types() -> MusicTypes {
        MusicTypes::new(
            ["default", "city", "ruins"]
                .into_iter()
                .map(|t| (t.to_owned(), [0.0, 100.0]))
                .chain([("monster".to_owned(), [50.0, 100.0])]),
        )
    }

    fn music(s: &Situation) -> String {
        s.music(&types(), &mut || 0.5)
    }

    /// Every rule beats the ones after it (§14.1).
    #[test]
    fn the_first_rule_that_applies_wins() {
        let mut s = Situation {
            mission: Some("endzone".to_owned()),
            controlled: true,
            in_ruins: true,
            in_wreck: true,
            outpost: vec!["nothing".to_owned(), "city".to_owned()],
            end_biome: true,
            monsters: vec![Monster {
                kind: "monster".to_owned(),
                weight: 1.0,
            }],
            deep: true,
            flooded: true,
            level_end: true,
            start: true,
        };
        type Step = (&'static str, fn(&mut Situation));
        let steps: [Step; 11] = [
            ("endzone", |s| s.mission = None),
            ("ruins", |s| s.in_ruins = false),
            ("wreck", |s| s.in_wreck = false),
            ("city", |s| s.outpost.clear()),
            ("endlevel", |s| s.end_biome = false),
            ("monster", |s| s.monsters.clear()),
            ("deep", |s| s.deep = false),
            ("flooded", |s| s.flooded = false),
            ("levelend", |s| s.level_end = false),
            ("start", |s| s.start = false),
            ("default", |_| {}),
        ];
        for (expected, remove) in steps {
            assert_eq!(music(&s), expected);
            remove(&mut s);
        }
    }

    /// Places only count while a character is controlled.
    #[test]
    fn a_free_camera_hears_no_ruins() {
        let s = Situation {
            in_ruins: true,
            start: true,
            ..Situation::default()
        };
        assert_eq!(music(&s), "start");
    }

    /// Several kinds of monsters: a draw by weight.
    #[test]
    fn monster_music_is_drawn_by_weight() {
        let s = Situation {
            monsters: [("monster", 1.0), ("boss", 3.0)]
                .map(|(k, weight)| Monster {
                    kind: k.to_owned(),
                    weight,
                })
                .to_vec(),
            ..Situation::default()
        };
        let at = |r: f32| s.music(&types(), &mut || r);
        assert_eq!((at(0.2).as_str(), at(0.3).as_str()), ("monster", "boss"));
    }
}
