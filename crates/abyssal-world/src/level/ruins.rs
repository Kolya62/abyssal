// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Alien ruins in a level: generation and placement (stage 14), their
//! waypoints (stage 18) and the entrance waypoints shared with outposts.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §2.1, §2.3–§2.5;
//! `docs/specs/outpost-generation.md` §3.4 (the ruin generator itself is
//! `abyssal_sim::outpost`); `docs/specs/submarine-format.md` §7.2 (the
//! horizontal flip, on the records).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::outposts::params::{LocationType, OutpostGenerationParams};
use abyssal_sim::outpost::dock::own_borders;
use abyssal_sim::outpost::{self, OutpostRequest};
use abyssal_sim::physics::{placed_at, point_in_level};
use abyssal_sim::sim::docking::placement::port_def;
use abyssal_sim::{EntityId, EntityKind, MapEntity, Submarine, flip_x};

use super::graph::CellType;
use super::math::{IPoint, Rect, Vec2, rect_intersection_world};
use super::round::Late;
use super::{PositionOfInterest, PositionType, Ruin, WaypointId};

/// Interval of the ruin waypoints (§2.3).
const RUIN_INTERVAL: f32 = 500.0;

/// `level-ruins-wrecks.md` §2.1 step 2.3: the weight of a ruin parameter
/// set for the level difficulty.
pub fn ruin_weight(preferred: i32, difficulty: f32) -> f32 {
    if preferred == -1 {
        return 100.0;
    }
    let base = 1.0 - (difficulty - preferred as f32).abs() / 100.0;
    (f64::from(base).powi(10) as f32).max(0.0)
}

/// §2.1 step 2.2: the kept candidates (highest numeric ids first, then by
/// weight; the first max(round-half-even(count ÷ 4), 1)).
pub fn kept_ruin_params(
    mut candidates: Vec<Arc<OutpostGenerationParams>>,
    difficulty: f32,
) -> Vec<Arc<OutpostGenerationParams>> {
    if candidates.len() > 1 {
        candidates.sort_by(|a, b| {
            b.numeric_id.cmp(&a.numeric_id).then_with(|| {
                ruin_weight(b.preferred_difficulty, difficulty)
                    .total_cmp(&ruin_weight(a.preferred_difficulty, difficulty))
            })
        });
        let n = ((candidates.len() as f32 / 4.0).round_ties_even() as usize).max(1);
        candidates.truncate(n);
    }
    candidates
}

/// Gap → linked hull ids of one submarine (`hull-water.md` §4.3 probe
/// points; first hull in list order containing the point, edges
/// included).
pub(super) fn gap_hulls(sub: &Submarine) -> HashMap<EntityId, Vec<EntityId>> {
    let hulls: Vec<&MapEntity> = sub
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .collect();
    let mut out = HashMap::default();
    for e in &sub.entities {
        let EntityKind::Gap(gap) = &e.kind else {
            continue;
        };
        let r = e.rect;
        let (a, b) = if gap.horizontal {
            let y = (r.y - r.h / 2) as f32;
            ([(r.x - 1) as f32, y], [(r.x + r.w + 1) as f32, y])
        } else {
            let x = (r.x + r.w / 2) as f32;
            ([x, (r.y + 1) as f32], [x, (r.y - r.h - 1) as f32])
        };
        let find = |p: [f32; 2]| hulls.iter().find(|h| h.rect.contains(p)).map(|h| h.id);
        out.insert(e.id, find(a).into_iter().chain(find(b)).collect());
    }
    out
}

impl Late<'_, '_, '_, '_> {
    /// Stage 14 (`level-ruins-wrecks.md` §2.1) for every ruin slot; the
    /// caller draws `Check(Ruins)`.
    pub(super) fn ruins(&mut self) {
        let slots = self.g.level.ruin_positions.clone();
        let seed_hash = self.g.rng.seed_hash();
        for (i, slot) in slots.into_iter().enumerate() {
            if let Err(e) = self.g.rng.reseed(seed_hash.wrapping_add(i as i32)) {
                self.warn(format!("ruin {i}: {e}"));
                continue;
            }
            self.ruin(i, slot);
        }
    }

    fn ruin_params(&mut self) -> Option<Arc<OutpostGenerationParams>> {
        let content = self.content.outposts;
        if let Some(id) = &self.req.forced_ruin_params {
            if let Some(p) = content
                .ruin_params
                .iter()
                .find(|p| p.identifier.eq_ignore_ascii_case(id))
            {
                return Some(Arc::clone(p));
            }
            self.warn(format!("forced ruin parameters \"{id}\" not found"));
        }
        let mut candidates: Vec<Arc<OutpostGenerationParams>> = content.ruin_params.clone();
        if self.req.mission_requires_ruin {
            candidates.retain(|p| p.is_mission_ready);
        }
        let difficulty = self.g.level.difficulty;
        let mut kept = kept_ruin_params(candidates, difficulty);
        kept.sort_by_key(|p| p.numeric_id);
        let weights: Vec<f32> = kept
            .iter()
            .map(|p| ruin_weight(p.preferred_difficulty, difficulty))
            .collect();
        self.g
            .rng
            .weighted(&weights, "ruin.params")
            .map(|k| Arc::clone(&kept[k]))
    }

    fn ruin_location_type(
        &mut self,
        params: &OutpostGenerationParams,
    ) -> Option<Arc<LocationType>> {
        let content = self.content.outposts;
        if let Some(loc) = &self.req.start_location {
            return content
                .location_types
                .iter()
                .find(|t| t.identifier.eq_ignore_ascii_case(&loc.location_type))
                .cloned();
        }
        let mut sorted: Vec<Arc<LocationType>> = content.location_types.clone();
        sorted.sort_by_key(|t| t.numeric_id);
        let mut chosen = self
            .g
            .rng
            .pick(sorted.len(), "ruin.location_type")
            .map(|k| Arc::clone(&sorted[k]));
        if !params.allowed_location_types.is_empty() {
            let any = params
                .allowed_location_types
                .iter()
                .any(|a| a.eq_ignore_ascii_case("any"));
            let matching: Vec<Arc<LocationType>> = sorted
                .iter()
                .filter(|t| {
                    any || params
                        .allowed_location_types
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&t.identifier))
                })
                .cloned()
                .collect();
            chosen = self
                .g
                .rng
                .pick(matching.len(), "ruin.location_type2")
                .map(|k| Arc::clone(&matching[k]));
        }
        chosen
    }

    fn ruin(&mut self, index: usize, slot: IPoint) {
        let Some(params) = self.ruin_params() else {
            self.warn("no ruin parameters".to_owned());
            return;
        };
        let location_type = self.ruin_location_type(&params);
        self.flush_ids();
        let request = OutpostRequest {
            content: self.content.outposts,
            prefabs: self.content.prefabs,
            params: Arc::clone(&params),
            location_type: location_type.clone(),
            location: None,
            only_entrance: false,
            allow_invalid: self.req.allow_invalid_outpost,
            level_height: Some(self.g.level.height as f32),
            unnamed_sub_name: self.content.unnamed_sub_name.to_owned(),
            factions: self.content.outposts.factions.clone(),
            choice: None,
        };
        let generated = match outpost::generate(self.world, &mut *self.g.rng, &request) {
            Ok(g) => g,
            Err(e) => {
                self.warn(format!("ruin {index}: {e}"));
                return;
            }
        };
        let s = generated.submarine;
        let h = self.g.level.height;
        {
            let sub = &mut self.world.submarines[s];
            sub.name = format!("Ruin ({})", self.g.level.seed);
            sub.sub_type = "Ruin".to_owned();
        }
        let borders = own_borders(&self.world.submarines[s], self.content.prefabs);
        let y = ((h - borders.h / 2 - 100) as f32).min(slot.y as f32);
        self.world.submarines[s].position = [slot.x as f32, y];
        self.placed.push(s);
        let body_slot = self.g.level.bodies.len();
        self.g.level.submarine_body_slots.push((s, body_slot));
        if self.g.level.mirrored {
            let ruin = &mut self.world.submarines[s];
            flip_x(ruin, self.content.prefabs);
            // Matches original behaviour: it is put there again.
            ruin.position = placed_at(ruin.position);
        }
        let borders = own_borders(&self.world.submarines[s], self.content.prefabs);
        let pos = placed_at(self.world.submarines[s].position);
        let bx = borders.x + pos[0] as i32;
        let by = borders.y + pos[1] as i32;
        let area = Rect::new(bx, by - borders.h, borders.w, borders.h);
        let ruin_index = self.g.level.ruins.len();
        // Step 9: positions of interest.
        let hidden = self.hidden_position(s);
        let sub = &self.world.submarines[s];
        let place_of = |e: &MapEntity| {
            let [x, y] = point_in_level(sub.position, hidden, e.rect.center());
            Vec2::new(x, y).trunc()
        };
        let waypoints: Vec<IPoint> = sub
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::WayPoint(w) => Some((e, w)),
                _ => None,
            })
            .map(|(e, _)| place_of(e))
            .collect();
        let enemies: Vec<IPoint> = sub
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::WayPoint(w) if w.spawn.split(',').any(|t| t.trim() == "Enemy") => {
                    Some(place_of(e))
                }
                _ => None,
            })
            .collect();
        let mut pois: Vec<IPoint> = enemies;
        if pois.is_empty() {
            match self.g.rng.pick(waypoints.len(), "ruin.poi") {
                Some(k) => pois.push(waypoints[k]),
                None => self.warn(format!("ruin {index} has no waypoints")),
            }
        }
        for p in pois {
            self.g.level.positions_of_interest.push(PositionOfInterest {
                position: p,
                position_type: PositionType::Ruin,
                cave: None,
                ruin: Some(ruin_index),
                submarine: None,
                is_valid: true,
            });
        }
        // Step 10: the crush depth of what is docked to the ruin.
        self.linked_crush_depth(s);
        self.g.level.ruins.push(Ruin {
            slot,
            submarine: Some(s),
            area,
            path_cells: Vec::new(),
            params: params.identifier.clone(),
            location_type: location_type.map(|t| t.identifier.clone()),
        });
        // Step 12: cells cut away around the slot.
        let lvl = &mut self.g.level;
        let d = 4.0 * area.w.max(area.h) as f32;
        let wall_cells: Vec<usize> = lvl
            .extra_walls
            .iter()
            .flat_map(|w| w.cells.iter().copied())
            .collect();
        for c in lvl.too_close_cells(slot.to_vec2(), d) {
            let geo = &lvl.geometry;
            if geo.cells[c].cell_type == CellType::Empty || wall_cells.contains(&c) {
                continue;
            }
            let inside = |p: Vec2| {
                let (x, y) = (p.x, p.y);
                area.x0() as f32 <= x
                    && x < area.x1() as f32
                    && area.y0() as f32 <= y
                    && y < area.y1() as f32
            };
            let hit = geo.cells[c].edges.iter().any(|&e| {
                let e = &geo.edges[e];
                inside(e.p1) || inside(e.p2) || rect_intersection_world(e.p1, e.p2, &area).is_some()
            });
            if hit {
                lvl.geometry.cells[c].cell_type = CellType::Removed;
                lvl.grid.remove_everywhere(c);
                lvl.solid_cells.retain(|x| *x != c);
            }
        }
        // Step 13.
        let centre = area.centre().to_vec2();
        let path = self.g.path_to_closest_tunnel(centre);
        self.g.level.ruins[ruin_index].path_cells = path;
    }

    /// §2.3: the ruin waypoints (stage 18, before the tunnel connections).
    pub(super) fn ruin_waypoints(&mut self) {
        for r in 0..self.g.level.ruins.len() {
            self.one_ruin_waypoints(r);
        }
    }

    fn ruin_point(&mut self, p: Vec2, ruin: usize) -> WaypointId {
        let wp = self.g.point_waypoint(p, None);
        self.g.level.waypoints[wp].ruin = Some(ruin);
        wp
    }

    fn one_ruin_waypoints(&mut self, r: usize) {
        let ruin = self.g.level.ruins[r].clone();
        let area = ruin.area;
        let d = 6.0 * area.w.max(area.h) as f32;
        let test_cells = self.g.level.too_close_cells(area.centre().to_vec2(), d);
        let ring_area = area.inflate(100, 100);
        let mut ring: Vec<WaypointId> = Vec::new();
        // corners[row] = (first, last)
        let mut corners: [(Option<WaypointId>, Option<WaypointId>); 2] = [(None, None); 2];
        for (row, corner) in corners.iter_mut().enumerate() {
            let y = if row == 0 {
                ring_area.y0()
            } else {
                ring_area.y0() + ring_area.h
            } as f32;
            let mut x = ring_area.x0() as f32 + RUIN_INTERVAL;
            let mut prev: Option<WaypointId> = None;
            while x < ring_area.x1() as f32 - RUIN_INTERVAL {
                let wp = self.ruin_point(Vec2::new(x, y), r);
                ring.push(wp);
                match prev {
                    None => corner.0 = Some(wp),
                    Some(p) => self.g.level.link(p, wp),
                }
                prev = Some(wp);
                x += RUIN_INTERVAL;
            }
            corner.1 = ring.last().copied();
        }
        for col in 0..2 {
            let x = if col == 0 {
                ring_area.x0()
            } else {
                ring_area.x1()
            } as f32;
            let mut y = ring_area.y0() as f32;
            let mut prev: Option<WaypointId> = None;
            while y < (ring_area.y0() + ring_area.h) as f32 {
                let wp = self.ruin_point(Vec2::new(x, y), r);
                ring.push(wp);
                match prev {
                    None => {
                        let c = if col == 0 { corners[0].0 } else { corners[0].1 };
                        if let Some(c) = c {
                            self.g.level.link(c, wp);
                        }
                    }
                    Some(p) => self.g.level.link(p, wp),
                }
                prev = Some(wp);
                y += RUIN_INTERVAL;
            }
            let c = if col == 0 { corners[1].0 } else { corners[1].1 };
            if let (Some(last), Some(c)) = (prev, c) {
                self.g.level.link(last, c);
            }
        }
        // Step 5: remove points inside walls (ids are freed).
        self.flush_ids();
        for k in (0..ring.len()).rev() {
            let wp = ring[k];
            let p = self.g.level.waypoints[wp].position();
            let geo = &self.g.level.geometry;
            let inside = test_cells
                .iter()
                .copied()
                .find(|&c| geo.cells[c].cell_type != CellType::Removed)
                .is_some_and(|_| {
                    test_cells
                        .iter()
                        .copied()
                        .any(|c| geo.cells[c].cell_type != CellType::Removed && geo.contains(c, p))
                });
            if inside {
                self.remove_waypoint(wp);
                ring.remove(k);
            }
        }
        // Step 6: entrances.
        if let Some(s) = ruin.submarine {
            let new = self.entrance_waypoints(s, &ring, RUIN_INTERVAL, &[Vec2::ZERO]);
            for wp in new {
                self.g.level.waypoints[wp].ruin = Some(r);
            }
        }
        // Step 7: path out.
        if let Some(&first) = ruin.path_cells.first() {
            let target = self.g.level.geometry.centre(first);
            let start = self.closest_waypoint(&ring, target, None, &|l: &Self, wp| {
                l.ray_clear(l.g.level.waypoints[wp].position(), target)
            });
            if let Some(start) = start {
                let mut previous = start;
                for (i, &cell) in ruin.path_cells.iter().enumerate() {
                    if i > 0 {
                        let geo = &self.g.level.geometry;
                        let shared =
                            geo.cells[cell].edges.iter().copied().find(|&e| {
                                geo.edges[e].adjacent(cell) == Some(ruin.path_cells[i - 1])
                            });
                        if let Some(e) = shared {
                            let c = geo.edges[e].centre();
                            let wp = self.g.point_waypoint(c, None);
                            self.g.connect_with_points(previous, wp, RUIN_INTERVAL);
                            previous = wp;
                        }
                    }
                    let c = self.g.level.geometry.centre(cell);
                    let wp = self.g.point_waypoint(c, None);
                    self.g.connect_with_points(previous, wp, RUIN_INTERVAL);
                    previous = wp;
                }
                let all: Vec<WaypointId> = self
                    .g
                    .level
                    .tunnels
                    .iter()
                    .flat_map(|t| t.waypoints.iter().copied())
                    .collect();
                let p = self.g.level.waypoints[previous].position();
                if let Some(t) = self.closest_waypoint(&all, p, None, &|_, _| true) {
                    self.g.connect_with_points(previous, t, RUIN_INTERVAL);
                }
            }
        }
    }

    /// §2.5: the closest waypoint of `list` to `p` (squared float distance
    /// times the multiplier), considering a candidate only when strictly
    /// closer than the best so far and then only if it passes `filter`.
    pub(super) fn closest_waypoint(
        &self,
        list: &[WaypointId],
        p: Vec2,
        multiplier: Option<&dyn Fn(Vec2) -> f32>,
        filter: &dyn Fn(&Self, WaypointId) -> bool,
    ) -> Option<WaypointId> {
        // Starting from infinity rules out the candidates a multiplier
        // excludes with an infinite distance.
        let (mut best, mut closest) = (None, f32::INFINITY);
        for &wp in list {
            let wpos = self.g.level.waypoints[wp].position();
            let mut d = wpos.distance_squared(p);
            if let Some(m) = multiplier {
                d *= m(wpos);
            }
            if d < closest && filter(self, wp) {
                (best, closest) = (Some(wp), d);
            }
        }
        best
    }

    /// §2.4: entrance waypoints of submarine `s` connected to `ring`.
    /// Returns every waypoint created, in creation order.
    pub(super) fn entrance_waypoints(
        &mut self,
        s: usize,
        ring: &[WaypointId],
        interval: f32,
        directions: &[Vec2],
    ) -> Vec<WaypointId> {
        let prefabs = self.content.prefabs;
        let sub = self.world.submarines[s].clone();
        let pos = sub.position;
        let links = gap_hulls(&sub);
        let is_outpost = sub.sub_type.eq_ignore_ascii_case("outpost");
        let ports: Vec<Vec2> = self
            .world
            .submarines
            .iter()
            .flat_map(|o| {
                o.entities
                    .iter()
                    .filter(|e| port_def(e, prefabs).is_some())
                    .map(move |e| {
                        let c = e.rect.center();
                        Vec2::new(o.position[0] + c[0], o.position[1] + c[1])
                    })
            })
            .collect();
        let mut created = Vec::new();
        for e in &sub.entities {
            let EntityKind::Gap(gap) = &e.kind else {
                continue;
            };
            let hulls = links.get(&e.id).cloned().unwrap_or_default();
            if hulls.is_empty() || hulls.len() == 2 {
                continue;
            }
            // Step 1: docking hatches.
            let door = sub.entities.iter().find(|d| {
                matches!(&d.kind, EntityKind::Item(item)
                    if prefabs.items.get(item.prefab).is_some_and(|p| p.door.is_some()))
                    && d.links.iter().find(|l| {
                        sub.entity(**l)
                            .is_some_and(|x| matches!(x.kind, EntityKind::Gap(_)))
                    }) == Some(&e.id)
            });
            if let Some(door) = door {
                let r = door.rect;
                let (x0, y1) = (pos[0] + r.x as f32, pos[1] + r.y as f32);
                let inside = |p: &Vec2| {
                    x0 <= p.x && p.x <= x0 + r.w as f32 && y1 - r.h as f32 <= p.y && p.y <= y1
                };
                if ports.iter().any(inside) {
                    continue;
                }
            }
            // Step 2: the gap's waypoint. The generator disables those of
            // the doors it does not use; they are no entrances.
            let Some(gap_wp) = sub.entities.iter().find(|w| {
                !w.disabled && matches!(&w.kind, EntityKind::WayPoint(wp) if wp.gap == Some(e.id))
            }) else {
                continue;
            };
            let Some(hull) = sub.entity(hulls[0]) else {
                continue;
            };
            let gp = self.point_in_level(s, e.rect.center());
            let hp = self.point_in_level(s, hull.rect.center());
            let sign = |v: f32| {
                if v > 0.0 {
                    1.0
                } else if v < 0.0 {
                    -1.0
                } else {
                    0.0
                }
            };
            let dir = if gap.horizontal {
                Vec2::new(2.0 * sign(gp.x - hp.x), 0.0)
            } else {
                Vec2::new(0.0, 2.0 * sign(gp.y - hp.y))
            };
            let entrance_p = gp + dir * 64.0;
            let entrance = self.g.point_waypoint(entrance_p, None);
            // Matches original behaviour: everything below measures from the
            // waypoint, whose position is in whole pixels. The choice of the
            // ring waypoint is that sensitive.
            let entrance_p = self.g.level.waypoints[entrance].position();
            self.g.level.waypoints[entrance].submarine = None;
            created.push(entrance);
            let gap_wp_pos = self.point_in_level(s, gap_wp.rect.center());
            let gap_wp_id = gap_wp.id;
            self.g
                .level
                .external_links
                .push((entrance, gap_wp_id, gap_wp_pos));
            let mut used: Vec<WaypointId> = Vec::new();
            for d in directions {
                let mult = |w: Vec2| -> f32 {
                    if d.length_squared() == 0.0 {
                        1.0
                    } else {
                        let t = d.normalize().dot(w - entrance_p);
                        if t <= 0.0 {
                            f32::INFINITY
                        } else {
                            1.0 / (t * t)
                        }
                    }
                };
                let target = self.closest_waypoint(ring, entrance_p, Some(&mult), &|l, wp| {
                    l.ray_clear(l.g.level.waypoints[wp].position(), entrance_p)
                });
                if let Some(t) = target
                    && !used.contains(&t)
                {
                    created.extend(self.g.connect_with_points(entrance, t, interval));
                    used.push(t);
                }
            }
            // Step 5: outposts only.
            let in_hull = |p: Vec2| {
                sub.entities.iter().any(|h| {
                    matches!(h.kind, EntityKind::Hull(_))
                        && h.rect.contains([p.x - pos[0], p.y - pos[1]])
                })
            };
            if is_outpost && !ring.is_empty() && !in_hull(entrance_p) {
                let drop_p = entrance_p - Vec2::new(0.0, 250.0);
                if !in_hull(drop_p) && self.ray_clear(entrance_p, drop_p) {
                    let mut drop: Option<WaypointId> = None;
                    for side in [-1.0f32, 1.0] {
                        let xs = ring.iter().map(|w| self.g.level.waypoints[*w].position().x);
                        let end_x = if side < 0.0 {
                            xs.fold(f32::MAX, f32::min)
                        } else {
                            xs.fold(f32::MIN, f32::max)
                        };
                        let end_p = Vec2::new(end_x, drop_p.y);
                        if !self.ray_clear(drop_p, end_p) {
                            continue;
                        }
                        let target = self.closest_waypoint(ring, end_p, None, &|l, wp| {
                            l.ray_clear(l.g.level.waypoints[wp].position(), end_p)
                        });
                        let Some(target) = target else {
                            continue;
                        };
                        let dw = match drop {
                            Some(d) => d,
                            None => {
                                let d = self.g.point_waypoint(drop_p, None);
                                created.push(d);
                                // Matches original behaviour: linked without points between.
                                self.g.level.link(entrance, d);
                                drop = Some(d);
                                d
                            }
                        };
                        let end = self.g.point_waypoint(end_p, None);
                        created.push(end);
                        created.extend(self.g.connect_with_points(dw, end, interval));
                        created.extend(self.g.connect_with_points(end, target, interval));
                        used.push(target);
                    }
                }
            }
            if used.is_empty() {
                self.warn(format!(
                    "entrance at gap {} of \"{}\" has no path to the outside",
                    e.id.0, sub.name
                ));
            }
        }
        created
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruin_weights_and_kept_quarter() {
        assert_eq!(ruin_weight(-1, 30.0), 100.0);
        assert_eq!(ruin_weight(30, 30.0), 1.0);
        assert!(ruin_weight(80, 30.0) < 0.001);
        let el = abyssal_xml::Document::parse(r#"<RuinGenerationParams identifier="r"/>"#)
            .unwrap()
            .root;
        let mk = |id: u32, pref: i32| {
            let mut p = OutpostGenerationParams::parse(&el, true, &mut Vec::new());
            p.numeric_id = id;
            p.preferred_difficulty = pref;
            Arc::new(p)
        };
        // 10 candidates → 2.5 → 2 (banker's rounding); the highest ids.
        let list: Vec<_> = (0..10).map(|i| mk(i * 10, -1)).collect();
        let kept = kept_ruin_params(list, 50.0);
        let ids: Vec<u32> = kept.iter().map(|p| p.numeric_id).collect();
        assert_eq!(ids, vec![90, 80]);
        // 6 → 1.5 → 2; 2 → 0.5 → 0 → at least 1.
        assert_eq!(
            kept_ruin_params((0..6).map(|i| mk(i, -1)).collect(), 0.0).len(),
            2
        );
        assert_eq!(
            kept_ruin_params((0..2).map(|i| mk(i, -1)).collect(), 0.0).len(),
            1
        );
    }
}
