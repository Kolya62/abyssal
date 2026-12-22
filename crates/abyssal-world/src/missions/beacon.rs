// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Beacon stations to repair: when the station works, creatures come.
//!
//! Rules: `docs/specs/missions.md` §7.4.

use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::weighted_index;
use abyssal_sim::Simulation;
use abyssal_sim::sim::components::Unsynced;
use abyssal_xml::Element;

use super::elements::{amount, float, text};
use super::place::{Place, random_seed, unsynced_amount, unsynced_range};
use super::positions;
use crate::level::math::Vec2;

/// The station works.
pub const DONE: i32 = 1;
/// How far above the station creatures come when there is no path nearby,
/// in heights of the station.
const ABOVE: f32 = 1.5;

/// A group of creatures: how common it is, species and amounts.
type Group = (f32, Vec<(String, [i32; 2])>);

/// A beacon mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Beacon {
    groups: Vec<Group>,
    /// The attack was planned.
    woken: bool,
    /// Creatures on their way: seconds left, species, position.
    coming: Vec<(f32, String, [f32; 2])>,
}

fn group<'a>(commonness: f32, monsters: impl Iterator<Item = &'a Element>) -> Group {
    let mut list: Vec<(String, [i32; 2])> = Vec::new();
    for m in monsters {
        let entry = (text(m, "character").to_owned(), amount(m));
        if !list.contains(&entry) {
            list.push(entry);
        }
    }
    (commonness, list)
}

impl Beacon {
    /// Reads the creatures (§7.4 "Configuration").
    pub fn start(prefab: &MissionPrefab) -> Self {
        let el = &prefab.element;
        let mut groups = Vec::new();
        if let Some(first) = el.child("monster") {
            groups.push(group(
                float(first, "commonness", 100.0),
                el.children_named("monster"),
            ));
        }
        groups.extend(
            el.children_named("monsters")
                .map(|g| group(float(g, "commonness", 100.0), g.children_named("monster"))),
        );
        Self {
            groups,
            ..Self::default()
        }
    }

    /// One update; the new state.
    pub fn update(&mut self, sim: &mut Simulation, state: i32, s: &Place<'_>, dt: f32) -> i32 {
        let mut now = Vec::new();
        self.coming.retain_mut(|c| {
            c.0 -= dt;
            if c.0 <= 0.0 {
                now.push((c.1.clone(), c.2));
            }
            c.0 > 0.0
        });
        for (species, at) in now {
            let seed = random_seed(sim);
            if let Err(e) = sim.spawn_creature(&s.content.characters, &species, at, &seed) {
                tracing::error!("beacon mission: \"{species}\": {e}");
            }
        }
        if self.woken || !sim.beacon_active() {
            return state;
        }
        self.woken = true;
        if let Some(sub) = sim.beacon_station().map(|b| b.sub) {
            for x in sim.connected_submarines(sub) {
                if !s.player_subs.contains(&x) {
                    let devices = sim.vital_devices(x);
                    sim.make_invulnerable(&devices);
                }
            }
            self.plan_attack(sim, sub, s);
        }
        DONE
    }

    fn plan_attack(&mut self, sim: &mut Simulation, station: usize, s: &Place<'_>) {
        let Some(at) = attack_from(sim, station, s) else {
            return;
        };
        let weights: Vec<f32> = self.groups.iter().map(|g| g.0).collect();
        let picked = {
            let mut u = sim.world_mut().resource_mut::<Unsynced>();
            weighted_index(&mut u.0, &weights)
        };
        let Some((_, list)) = picked.and_then(|i| self.groups.get(i)) else {
            return;
        };
        for (species, range) in list {
            let n = unsynced_amount(sim, *range);
            for _ in 0..n {
                let delay = unsynced_range(sim, 0.0, n as f32);
                self.coming.push((delay, species.clone(), at));
            }
        }
    }

    /// Creatures that still come (tests).
    pub fn coming(&self) -> usize {
        self.coming.len()
    }
}

/// Where the creatures come from (§7.4 step 3).
fn attack_from(sim: &Simulation, station: usize, s: &Place<'_>) -> Option<[f32; 2]> {
    let here = sim.physics().submarine_world_position(station)?;
    let height = sim
        .physics()
        .submarine_borders(station)
        .map_or(0, |b| b.h.abs()) as f32;
    let d = |p: [f32; 2]| (p[0] - here[0]).powi(2) + (p[1] - here[1]).powi(2);
    let on_path = s.level.and_then(|level| {
        level
            .positions_of_interest
            .iter()
            .filter(|p| positions::flag(p.position_type) & positions::PATHS != 0)
            .map(positions::at)
            .filter(|p| !level.in_extra_wall(Vec2::new(p[0], p[1])))
            .filter(|&p| !sim.inside_a_submarine(p))
            .reduce(|a, b| if d(b) < d(a) { b } else { a })
    });
    Some(on_path.unwrap_or([here[0], here[1] + height * ABOVE]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_of_creatures() {
        let xml = r#"<Missions><BeaconMission identifier="b"><Monster character="crab" min="2" max="3" commonness="5"/>
            <Monster character="crab" min="2" max="3"/><Monsters commonness="7"><Monster character="eel"/></Monsters>
            </BeaconMission></Missions>"#;
        let doc = abyssal_xml::Document::parse(xml).unwrap();
        let c = abyssal_content::missions::MissionContent::build(&[
            abyssal_content::missions::MissionSource {
                root: &doc.root,
                priority: 0,
                package: Default::default(),
                folder: String::new(),
                resolve: &|_| None,
            },
        ]);
        let b = Beacon::start(&c.prefabs[0]);
        assert_eq!(
            b.groups,
            [
                (5.0, vec![("crab".to_owned(), [2, 3])]),
                (7.0, vec![("eel".to_owned(), [1, 1])]),
            ]
        );
    }
}
