// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scanning a ruin: scanners in the cargo room, places in the ruin where
//! each has to run for a while.
//!
//! Rules: `docs/specs/missions.md` §7.10; the scanner itself in
//! `docs/specs/missions.md` §7.10 ("The scanner").

use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::random_index;
use abyssal_sim::{EntityId, Simulation};

use super::elements::{float, int};
use super::place::{Place, put_back, spawn_in_cargo, synced};

// Matches original behaviour: attempts to spread the places (§7.10).
const TRIES: i32 = 15;

/// A place to scan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Its waypoint.
    pub waypoint: EntityId,
    /// World position.
    pub position: [f32; 2],
    /// It was scanned.
    pub scanned: bool,
}

/// A scan mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    /// The places.
    pub spots: Vec<Spot>,
    /// The ruin's submarine.
    pub ruin: Option<usize>,
    /// Everything the mission brought.
    pub items: Vec<EntityId>,
    wanted: i32,
}

/// A room by the corner of its floor (px).
type Room = [i32; 2];

/// The numbers of `count` waypoints as far from each other as the ruin allows: the
/// distance falls from `far` to `sure` with every try. `points` = room and
/// position.
fn spread<R: PartialEq + Copy>(
    points: &[(R, [f32; 2])],
    count: usize,
    far: f32,
    sure: f32,
    mut pick: impl FnMut(usize) -> Option<usize>,
) -> Vec<usize> {
    let mut out = Vec::new();
    for t in 0..TRIES {
        let f = (t as f32 / (TRIES - 1) as f32).powi(2);
        let min = far + (sure - far) * f;
        out.clear();
        let mut left: Vec<usize> = (0..points.len()).collect();
        for i in 0..count {
            let Some(k) = pick(left.len()) else { break };
            let chosen = left.remove(k);
            let (room, at) = points[chosen];
            out.push(chosen);
            if i + 1 < count {
                left.retain(|&n| {
                    let (r, p) = points[n];
                    r != room && (p[0] - at[0]).hypot(p[1] - at[1]) >= min
                });
            }
        }
        if out.len() >= count {
            break;
        }
    }
    out
}

impl Scan {
    /// §7.10 "Start".
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Self {
        let el = &prefab.element;
        let mission = &prefab.identifier;
        let mut out = Self {
            wanted: int(el, "targets", 1),
            ..Self::default()
        };
        let Some(items) = el.child("items") else {
            tracing::error!("scan mission \"{mission}\": no Items");
            return out;
        };
        for i in &items.children {
            spawn_in_cargo(sim, i, s.main_sub, None, mission, &mut out.items);
        }
        let ruins: Vec<_> = s.level.map_or(Vec::new(), |l| {
            l.ruins
                .iter()
                .filter_map(|r| Some((r.submarine?, r.area)))
                .collect()
        });
        let mut rng = synced(sim);
        let Some((sub, area)) = random_index(&mut rng, ruins.len()).map(|i| ruins[i]) else {
            tracing::error!("scan mission \"{mission}\": the level has no ruin");
            return out;
        };
        out.ruin = Some(sub);
        let count = out.wanted.max(0) as usize;
        // Rooms by their left side and floor.
        let (waypoints, points): (Vec<EntityId>, Vec<(Room, [f32; 2])>) = sim
            .all_waypoints(sub)
            .into_iter()
            .filter_map(|(id, p)| {
                let [left, _, floor] = sim.room_at(p)?;
                Some((id, ([left as i32, floor as i32], p)))
            })
            .unzip();
        if points.len() < count {
            tracing::error!("scan mission \"{mission}\": too few places in the ruin");
            put_back(sim, rng);
            return out;
        }
        let sure = area.w.min(area.h) as f32 / (out.wanted + 1) as f32;
        let far = float(el, "mintargetdistance", 0.0);
        let spots = spread(&points, count, far, sure, |n| random_index(&mut rng, n));
        put_back(sim, rng);
        if spots.len() < count {
            tracing::error!("scan mission \"{mission}\": only {} places", spots.len());
        }
        out.spots = spots
            .into_iter()
            .map(|n| Spot {
                waypoint: waypoints[n],
                position: points[n].1,
                scanned: false,
            })
            .collect();
        out
    }

    /// The places as clients are told of them.
    pub(super) fn told_spots(&self) -> Vec<(EntityId, bool)> {
        self.spots.iter().map(|s| (s.waypoint, s.scanned)).collect()
    }

    /// The server has named the places and what of them is done.
    pub(super) fn told(&mut self, sim: &Simulation, spots: &[(EntityId, bool)]) {
        self.wanted = spots.len() as i32;
        self.spots = spots
            .iter()
            .filter_map(|&(waypoint, scanned)| {
                let Some((sub, position)) = sim.waypoint_place(waypoint) else {
                    tracing::warn!("no waypoint {} to scan", waypoint.0);
                    return None;
                };
                self.ruin = Some(sub);
                Some(Spot {
                    waypoint,
                    position,
                    scanned,
                })
            })
            .collect();
    }

    /// One update; the new state (events may be ahead of it).
    pub fn update(&mut self, sim: &mut Simulation, state: i32) -> i32 {
        for item in self.items.clone() {
            let Some(run) = sim.scanner(item) else {
                continue;
            };
            let Some(at) = sim.mission_item(item).filter(|i| i.sub == self.ruin) else {
                continue;
            };
            let near =
                |p: [f32; 2]| (p[0] - at.position[0]).hypot(p[1] - at.position[1]) <= run.radius;
            let mut open = self
                .spots
                .iter_mut()
                .filter(|s| !s.scanned && near(s.position));
            if run.completed {
                open.for_each(|s| s.scanned = true);
            } else if run.started && open.next().is_some() {
                sim.show_scan(item);
            }
        }
        let scanned = self.spots.iter().filter(|s| s.scanned).count() as i32;
        state.max(scanned)
    }

    /// Enough places are scanned.
    pub fn completed(&self, state: i32) -> bool {
        state >= self.wanted
    }

    /// The scanners go back.
    pub fn end(&mut self, sim: &mut Simulation) {
        for i in self.items.drain(..) {
            if sim.scanner(i).is_some() {
                sim.remove_mission_item(i);
            }
        }
        self.spots.clear();
    }

    /// The places still to scan.
    pub fn open(&self) -> Vec<[f32; 2]> {
        self.spots
            .iter()
            .filter(|s| !s.scanned)
            .map(|s| s.position)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_spread_over_the_rooms() {
        let points: Vec<(i32, [f32; 2])> =
            (0..10).map(|i| (i / 2, [i as f32 * 100.0, 0.0])).collect();
        // 600 apart is impossible for three; 250 is what the ruin can do.
        let s = spread(&points, 3, 600.0, 250.0, |n| (n > 0).then_some(0));
        assert_eq!(s.len(), 3);
        let s: Vec<[f32; 2]> = s.into_iter().map(|n| points[n].1).collect();
        for (i, a) in s.iter().enumerate() {
            for b in &s[i + 1..] {
                assert!((a[0] - b[0]).abs() >= 250.0, "{s:?}");
            }
        }
        // One room: only one place, whatever the distance.
        let one: Vec<(i32, [f32; 2])> = points.iter().map(|(_, p)| (0, *p)).collect();
        assert_eq!(spread(&one, 2, 0.0, 0.0, |n| (n > 0).then_some(0)).len(), 1);
    }
}
