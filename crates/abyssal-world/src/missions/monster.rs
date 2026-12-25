// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Monster missions: creatures in one or more waves somewhere in the level,
//! and the markers that lead the crew to them.
//!
//! Rules: `docs/specs/missions.md` §7.2.

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::{MtRandom, range_i32, vector};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::sim::missions::MissionCreatureState;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;

use super::elements::{amount, flag, float, int, text};
use super::positions::{self, Query};
use crate::level::Level;

// Matches original behaviour: distances of §7.2.
const BETWEEN_MISSIONS: f32 = 10_000.0;
const SUB_DISTANCE: f32 = 0.3;
const MARKER_GAP: f32 = 1000.0;
/// The state of a mission whose monsters are dead.
pub const DONE: i32 = 1;

/// One wave.
#[derive(Debug, Clone, PartialEq)]
struct Wave {
    /// Species and amount range.
    entries: Vec<(String, [i32; 2])>,
    force_after: f32,
    delay: f32,
    forced_timer: f32,
    after_previous: f32,
    monsters: Vec<EntityId>,
}

/// A monster mission during a round.
#[derive(Debug, Clone, PartialEq)]
pub struct Monster {
    waves: Vec<Wave>,
    current: usize,
    /// Spawn positions used.
    pub positions: Vec<[f32; 2]>,
    /// Every monster in spawn order.
    pub monsters: Vec<EntityId>,
    /// Drifting marker per monster.
    markers: Vec<[f32; 2]>,
    /// The markers shown now: which monster, where.
    pub shown: Vec<(usize, [f32; 2])>,
    start_delay: f32,
    start_timer: f32,
    marker_distance: f32,
    /// Monsters to release: seconds left.
    releases: Vec<(f32, EntityId)>,
    /// Not killing them fails the mission.
    pub fail_if_alive: bool,
}

/// What a monster mission needs to know about the round.
pub struct Setting<'a> {
    /// The level.
    pub level: Option<&'a Level>,
    /// It is an outpost level.
    pub outpost_level: bool,
    /// World positions of the player submarines.
    pub player_subs: &'a [[f32; 2]],
    /// World position of the main submarine.
    pub main_sub: [f32; 2],
    /// Spawn positions of the round's other monster missions, by mission.
    pub others: &'a [Vec<[f32; 2]>],
    /// Species.
    pub characters: &'a CharacterPrefabs,
}

fn entries(
    el: &Element,
    mission: &str,
    characters: &CharacterPrefabs,
    multiplayer: bool,
) -> Vec<(String, [i32; 2])> {
    el.children_named("monster")
        .filter(|m| multiplayer || !flag(m, "multiplayeronly", false))
        .filter_map(|m| {
            let species = text(m, "character");
            if characters.get(species).is_none() {
                tracing::error!("monster mission \"{mission}\": no species \"{species}\"");
                return None;
            }
            Some((species.to_owned(), amount(m)))
        })
        .collect()
}

fn wave(entries: Vec<(String, [i32; 2])>, force_after: f32, delay: f32) -> Wave {
    Wave {
        entries,
        force_after,
        delay,
        forced_timer: 0.0,
        after_previous: 0.0,
        monsters: Vec::new(),
    }
}

/// The waves of a prefab (§7.2 "Configuration").
fn waves(prefab: &MissionPrefab, characters: &CharacterPrefabs, multiplayer: bool) -> Vec<Wave> {
    let el = &prefab.element;
    let id = &prefab.identifier;
    let mut out = Vec::new();
    let species = text(el, "monsterfile");
    if !species.is_empty() {
        if characters.get(species).is_some() {
            let n = int(el, "monstercount", 1).min(255);
            out.push(wave(vec![(species.to_owned(), [n, n])], 0.0, 0.0));
        } else {
            tracing::error!("monster mission \"{id}\": no species \"{species}\"");
        }
    }
    if el.child("monster").is_some() {
        out.push(wave(
            entries(el, id, characters, multiplayer),
            float(el, "forcespawnafter", 0.0),
            float(el, "delayafterpreviouswave", 0.0),
        ));
    }
    for w in el.children_named("monsterwave") {
        out.push(wave(
            entries(w, id, characters, multiplayer),
            float(w, "forcespawnafter", 10.0),
            float(w, "delayafterpreviouswave", 1.0),
        ));
    }
    out
}

/// The species whose name the description shows (`[monster]`).
pub fn first_species(prefab: &MissionPrefab) -> Option<&str> {
    let el = &prefab.element;
    let own = Some(text(el, "monsterfile")).filter(|s| !s.is_empty());
    own.or_else(|| el.child("monster").map(|m| text(m, "character")))
        .or_else(|| {
            let w = el.child("monsterwave")?;
            w.child("monster").map(|m| text(m, "character"))
        })
        .filter(|s| !s.is_empty())
}

fn spawn_position(prefab: &MissionPrefab, s: &Setting<'_>, rng: &mut MtRandom) -> Option<[f32; 2]> {
    let el = &prefab.element;
    let level = s.level?;
    let mains = [s.main_sub];
    let far_from_others = |p: &crate::level::PositionOfInterest| {
        let p = positions::at(p);
        !s.others.iter().flatten().any(|o| {
            (o[0] - p[0]).powi(2) + (o[1] - p[1]).powi(2) < BETWEEN_MISSIONS * BETWEEN_MISSIONS
        })
    };
    let mut q = Query {
        types: positions::parse_types(text(el, "spawntype")).unwrap_or(positions::PATHS),
        min_sub_distance: float(el, "mindistfromsubs", level.width as f32 * SUB_DISTANCE),
        player_subs: s.player_subs,
        main_subs: &mains,
        filter: Some(&far_from_others),
    };
    let (ok, mut found) = positions::interesting_position(level, &q, rng);
    if !ok {
        q.filter = None;
        found = positions::interesting_position(level, &q, rng).1;
    }
    found.map(|p| [p.position.x as f32, p.position.y as f32])
}

/// The place the markers are for: the submarine of the controlled character,
/// else the main one.
pub fn reference(sim: &Simulation, main_sub: usize) -> Option<[f32; 2]> {
    let sub = sim
        .controlled()
        .and_then(|c| sim.character_brief(c))
        .and_then(|b| b.sub)
        .unwrap_or(main_sub);
    sim.physics().submarine_world_position(sub)
}

impl Monster {
    /// What a client expects before the server tells of the monsters.
    pub fn expected(prefab: &MissionPrefab) -> Self {
        let el = &prefab.element;
        Self {
            waves: Vec::new(),
            current: 0,
            positions: Vec::new(),
            monsters: Vec::new(),
            markers: Vec::new(),
            shown: Vec::new(),
            start_delay: float(el, "startdelay", 0.0),
            start_timer: 0.0,
            marker_distance: float(el, "maxsonarmarkerdistance", 10_000.0),
            releases: Vec::new(),
            fail_if_alive: flag(el, "failifmonstersnotkilled", false),
        }
    }

    /// The server's monsters are here.
    pub(super) fn receive(
        &mut self,
        sim: &mut Simulation,
        outpost_level: bool,
        monsters: Vec<EntityId>,
    ) {
        self.monsters = monsters;
        // Whether one is held back until its wave comes, the server says.
        sim.init_mission_creatures(&self.monsters, outpost_level, false);
        self.scatter_markers(sim);
    }

    /// Puts a marker somewhere around every monster.
    fn scatter_markers(&mut self, sim: &mut Simulation) {
        for &m in &self.monsters {
            let p = sim.mission_creature(m).position;
            let mut u = sim.world_mut().resource_mut::<Unsynced>();
            let d = vector(&mut u.0, self.marker_distance);
            self.markers.push([p[0] + d[0], p[1] + d[1]]);
        }
    }

    /// What a client shows: the markers drift as on the server.
    pub(super) fn show(
        &mut self,
        sim: &Simulation,
        state: i32,
        reference: Option<[f32; 2]>,
        dt: f32,
    ) {
        if self.start_timer < self.start_delay {
            self.start_timer += dt;
            return;
        }
        if state != 0 {
            self.shown.clear();
            return;
        }
        let states: Vec<MissionCreatureState> = self
            .monsters
            .iter()
            .map(|&m| sim.mission_creature(m))
            .collect();
        self.move_markers(&states, reference);
    }

    /// Creates the monsters of every wave (§7.2 "Start").
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Setting<'_>) -> Self {
        let el = &prefab.element;
        let separate = flag(el, "separatespawnpositionforeachmonster", false);
        let mut out = Self {
            waves: waves(prefab, s.characters, sim.is_multiplayer()),
            ..Self::expected(prefab)
        };
        for w in 0..out.waves.len() {
            for (species, [min, max]) in out.waves[w].entries.clone() {
                let n = {
                    let mut u = sim.world_mut().resource_mut::<Unsynced>();
                    range_i32(&mut u.0, min, max.saturating_add(1))
                };
                for _ in 0..n.max(0) {
                    if separate || out.positions.is_empty() {
                        let mut rng = sim.world().resource::<SyncedRng>().0.clone();
                        let p = spawn_position(prefab, s, &mut rng);
                        sim.world_mut().resource_mut::<SyncedRng>().0 = rng;
                        let Some(p) = p else {
                            tracing::error!(
                                "monster mission \"{}\": the level has no positions",
                                prefab.identifier
                            );
                            return out;
                        };
                        out.positions.push(p);
                    }
                    let at = out.positions.last().copied().unwrap_or_default();
                    let seed = {
                        let mut u = sim.world_mut().resource_mut::<Unsynced>();
                        range_i32(&mut u.0, 0, i32::MAX).to_string()
                    };
                    match sim.spawn_creature(s.characters, &species, at, &seed) {
                        Ok(id) => {
                            out.waves[w].monsters.push(id);
                            out.monsters.push(id);
                        }
                        Err(e) => tracing::error!(
                            "monster mission \"{}\": {species}: {e}",
                            prefab.identifier
                        ),
                    }
                }
            }
        }
        sim.init_mission_creatures(&out.monsters, s.outpost_level, out.start_delay > 0.0);
        out.scatter_markers(sim);
        out
    }

    /// Releases a wave, one monster after the other.
    fn enable(&mut self, wave: usize) {
        let Some(w) = self.waves.get(wave) else {
            return;
        };
        let step = (2.0 / w.monsters.len().max(1) as f32).min(0.5);
        self.releases.extend(
            w.monsters
                .iter()
                .enumerate()
                .map(|(i, m)| (i as f32 * step, *m)),
        );
    }

    /// One update; true when every monster is eliminated. `reference` = the
    /// submarine the markers are for.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        state: i32,
        reference: Option<[f32; 2]>,
        dt: f32,
    ) -> bool {
        self.releases.retain_mut(|(t, m)| {
            *t -= dt;
            if *t > 0.0 {
                return true;
            }
            sim.release_mission_creature(*m);
            false
        });
        if self.start_timer < self.start_delay {
            self.start_timer += dt;
            if self.start_timer >= self.start_delay {
                self.enable(0);
            }
            return false;
        }
        if state != 0 {
            self.shown.clear();
            return false;
        }
        let states: Vec<MissionCreatureState> = self
            .monsters
            .iter()
            .map(|&m| sim.mission_creature(m))
            .collect();
        self.move_markers(&states, reference);
        self.waves_done(&states, dt)
    }

    /// The markers drift towards their monsters as the crew comes closer.
    fn move_markers(&mut self, states: &[MissionCreatureState], reference: Option<[f32; 2]>) {
        self.shown.clear();
        let dist = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        for (i, (marker, s)) in self.markers.iter_mut().zip(states).enumerate() {
            if s.gone || s.held {
                continue;
            }
            let mut max = self.marker_distance;
            if let Some(r) = reference {
                let k = dist(r, *marker) / max;
                max = (k * k * max).min(max).min(dist(r, s.position));
            }
            let d = dist(*marker, s.position);
            if d > max && d > 0.0 {
                for (m, p) in marker.iter_mut().zip(s.position) {
                    *m = p + (*m - p) / d * max;
                }
            }
            if !self
                .shown
                .iter()
                .any(|(_, p)| dist(*p, *marker) <= MARKER_GAP)
            {
                self.shown.push((i, *marker));
            }
        }
    }

    /// Advances the waves; true when the last one is eliminated.
    fn waves_done(&mut self, states: &[MissionCreatureState], dt: f32) -> bool {
        let all = states.iter().filter(|s| !s.held).all(|s| s.eliminated);
        let Some(next) = self.waves.get_mut(self.current + 1) else {
            return all;
        };
        if next.force_after > 0.0 {
            next.forced_timer += dt;
        }
        if all {
            next.after_previous += dt;
        }
        if (next.force_after > 0.0 && next.forced_timer > next.force_after)
            || (all && next.after_previous > next.delay)
        {
            self.current += 1;
            self.enable(self.current);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monster(waves: usize, force_after: f32, delay: f32) -> Monster {
        let waves = (0..waves as u16)
            .map(|i| Wave {
                monsters: vec![EntityId(i * 2 + 1), EntityId(i * 2 + 2)],
                ..wave(Vec::new(), force_after, delay)
            })
            .collect::<Vec<_>>();
        Monster {
            monsters: waves.iter().flat_map(|w| w.monsters.clone()).collect(),
            waves,
            current: 0,
            positions: Vec::new(),
            markers: Vec::new(),
            shown: Vec::new(),
            start_delay: 0.0,
            start_timer: 0.0,
            marker_distance: 10_000.0,
            releases: Vec::new(),
            fail_if_alive: false,
        }
    }

    fn state(held: bool, eliminated: bool) -> MissionCreatureState {
        MissionCreatureState {
            held,
            gone: eliminated,
            eliminated,
            position: [0.0; 2],
        }
    }

    #[test]
    fn the_last_wave_decides() {
        let mut m = monster(2, 0.0, 1.0);
        // The second wave is held back: only the first one counts.
        let first_dead = [
            state(false, true),
            state(false, true),
            state(true, false),
            state(true, false),
        ];
        assert!(!m.waves_done(&first_dead, 0.6));
        assert_eq!(m.current, 0, "the delay after the wave still runs");
        assert!(!m.waves_done(&first_dead, 0.6));
        assert_eq!(m.current, 1);
        // Two monsters, half a second apart.
        assert_eq!(m.releases, [(0.0, EntityId(3)), (0.5, EntityId(4))]);
        let all_dead = [state(false, true); 4];
        assert!(m.waves_done(&all_dead, 0.1));
    }

    #[test]
    fn a_wave_can_be_forced() {
        let mut m = monster(2, 3.0, 1.0);
        let alive = [state(false, false); 4];
        for _ in 0..3 {
            assert!(!m.waves_done(&alive, 1.0));
        }
        assert_eq!(m.current, 0);
        m.waves_done(&alive, 1.0);
        assert_eq!(m.current, 1);
    }

    #[test]
    fn markers_close_in_on_the_monster() {
        let mut m = monster(1, 0.0, 0.0);
        let at = |x: f32| MissionCreatureState {
            position: [x, 0.0],
            ..state(false, false)
        };
        m.markers = vec![[8000.0, 0.0], [8500.0, 0.0]];
        let monsters = [at(0.0), at(0.0)];
        // A distant submarine: the markers stay, one label for both.
        m.move_markers(&monsters, Some([60_000.0, 0.0]));
        assert_eq!(m.shown, [(0, [8000.0, 0.0])]);
        // 4000 from the marker: 0.4² × 10000 = 1600.
        m.move_markers(&monsters, Some([12_000.0, 0.0]));
        assert!((m.markers[0][0] - 1600.0).abs() < 0.01, "{:?}", m.markers);
        // At the monster it is on it.
        m.move_markers(&monsters, Some([0.0, 0.0]));
        assert_eq!(m.markers[0], [0.0, 0.0]);
        // A dead monster has no marker.
        m.move_markers(&[state(false, true), state(false, true)], None);
        assert!(m.shown.is_empty());
    }
}
