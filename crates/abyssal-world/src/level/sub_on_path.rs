// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Placing a pre-built submarine on the main path (stage 20): which
//! waypoints it is tried at, how it settles on the ground or under the
//! ceiling, and what blocks it.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §3.

use abyssal_content::level_subs::{LevelSubFile, Placement};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::dotnet_sort::introsort_by;
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LEVEL_WALL_TAG, TAG_MASK};
use abyssal_sim::physics::category;
use abyssal_xml::{Element, values};

use super::math::{IPoint, Rect, Vec2, lerp};
use super::rays::is_level_cell_body;
use super::round::Late;
use super::{Level, SpawnType, TunnelType, WaypointId};

// Matches original behaviour: the constants of `level-ruins-wrecks.md` §3.
/// Smallest distance from the start, the end and other wrecks (px): the
/// default sonar range.
pub(super) const MIN_DISTANCE: f32 = 10_000.0;
/// Extra horizontal room between the start and the end.
const HORIZONTAL_MARGIN: f32 = 1000.0;
/// Room kept free around the submarine when a waypoint is chosen (px).
const PADDING: i32 = 1500;
/// Attempts, and how many are left when the waypoints are shuffled again.
const ATTEMPTS: i32 = 100;
const RESHUFFLE_BELOW: i32 = 10;
/// Sideways step and its limit (px).
const STEP: f32 = 5.0;
const MAX_MOVE: f32 = 5000.0;
/// How deep the submarine may sit in the walls (px).
const SHRINK: i32 = 105;
/// Size of the box around a cave entrance (px).
const CAVE_ENTRANCE: i32 = 1500;

/// A box in the frame of a submarine: `top` is its upper edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct SubBox {
    pub x: i32,
    pub top: i32,
    pub w: i32,
    pub h: i32,
}

impl SubBox {
    /// Grown by `a` on every side (negative: shrunk).
    fn grown(self, a: i32) -> Self {
        Self {
            x: self.x - a,
            top: self.top + a,
            w: self.w + 2 * a,
            h: self.h + 2 * a,
        }
    }

    /// The box at a world point (truncated), `y` = lower edge.
    fn at(self, p: Vec2) -> Rect {
        let p = p.trunc();
        Rect::new(p.x + self.x, p.y + self.top - self.h, self.w, self.h)
    }
}

/// The borders of a submarine file without loading it (§3.2).
pub(super) fn file_borders(root: &Element, prefabs: &MapPrefabs) -> SubBox {
    let mut bounds: Option<[f32; 4]> = None;
    let mut add = |l: f32, t: f32, r: f32, b: f32| {
        bounds = Some(match bounds {
            Some([a, c, d, e]) => [a.min(l), c.max(t), d.max(r), e.min(b)],
            None => [l, t, r, b],
        });
    };
    for el in &root.children {
        match el.name.as_str() {
            "Structure" => {
                let id = el.attr("identifier").unwrap_or("");
                let name = el.attr("name").unwrap_or("");
                let body = prefabs
                    .find_structure_for_sub(id, name)
                    .and_then(|i| prefabs.structures.get(i))
                    .is_some_and(|p| p.body);
                if !body {
                    continue;
                }
                if let Some(r) = el.attr("rect").and_then(abyssal_sim::Rect::parse) {
                    add(
                        r.x as f32,
                        r.y as f32,
                        (r.x + r.w) as f32,
                        (r.y - r.h) as f32,
                    );
                }
            }
            "LinkedSubmarine" => {
                let pair = |n: &str| {
                    let v = el.attr(n).unwrap_or("");
                    let mut it = v
                        .split(',')
                        .map(|p| values::parse_f32(p.trim()).unwrap_or(0.0) as i32);
                    (it.next().unwrap_or(0), it.next().unwrap_or(0))
                };
                let (p, d) = (pair("pos"), pair("dimensions"));
                add(
                    (p.0 - d.0 / 2) as f32,
                    (p.1 + d.1 / 2) as f32,
                    (p.0 + d.0 / 2) as f32,
                    (p.1 - d.1 / 2) as f32,
                );
            }
            _ => {}
        }
    }
    bounds.map_or_else(SubBox::default, |[l, t, r, b]| SubBox {
        x: l as i32,
        top: t as i32,
        w: (r - l) as i32,
        h: (t - b) as i32,
    })
}

/// A box of integer size around an integer centre (halves truncated).
fn around(c: IPoint, w: i32, h: i32) -> Rect {
    Rect::new(c.x - w / 2, c.y + h / 2 - h, w, h)
}

impl Level {
    /// The main path waypoints a submarine may be placed at (§3.1).
    fn path_waypoints(&self) -> Vec<WaypointId> {
        let (start, end) = (self.start.x as f32, self.end.x as f32);
        let away = (end - start).abs() > MIN_DISTANCE * 2.0 + HORIZONTAL_MARGIN;
        (0..self.waypoints.len())
            .filter(|&i| {
                let w = &self.waypoints[i];
                let p = w.position();
                !w.removed
                    && w.submarine.is_none()
                    && w.spawn_type == SpawnType::Path
                    && w.tunnel
                        .is_some_and(|t| self.tunnels[t].tunnel_type == TunnelType::MainPath)
                    && p.x <= self.end_exit.x as f32
                    && (!away
                        || ((p.x - start).abs() >= MIN_DISTANCE
                            && (p.x - end).abs() >= MIN_DISTANCE))
                    && !self.close_to(p, true, MIN_DISTANCE)
                    && !self.close_to(p, false, MIN_DISTANCE)
            })
            .collect()
    }

    /// A box in the level is taken by a ruin, a cave or a wall (§3.4).
    fn box_blocked(&self, r: &Rect) -> bool {
        let meets = |o: Rect| r.overlaps(&o);
        self.ruins
            .iter()
            .any(|x| meets(around(x.area.centre(), x.area.w, x.area.h)))
            || self.caves.iter().any(|c| {
                meets(around(c.area.centre(), c.area.w, c.area.h))
                    || meets(around(c.start, CAVE_ENTRANCE, CAVE_ENTRANCE))
            })
            || self.solid_cells.iter().any(|&c| {
                let cell = &self.geometry.cells[c];
                cell.body.is_some()
                    && cell.body_vertices.iter().any(|v| {
                        v.x >= r.x0() as f32
                            && v.x < r.x1() as f32
                            && v.y > r.y0() as f32
                            && v.y <= r.y1() as f32
                    })
            })
    }
}

impl Late<'_, '_, '_, '_> {
    /// The search of §3.1–§3.5: where the file settles; `None` when no
    /// waypoint works.
    pub(super) fn find_place_on_path(
        &mut self,
        file: &LevelSubFile,
        in_middle: bool,
    ) -> Option<Vec2> {
        let mut waypoints = self.g.level.path_waypoints();
        let position = |s: &Self, w: WaypointId| -> Vec2 { s.g.level.waypoints[w].position() };
        if in_middle {
            let middle = self.g.level.width as f32 / 2.0;
            let level = &self.g.level;
            let off = |w: WaypointId| (level.waypoints[w].position().x - middle).abs();
            introsort_by(&mut waypoints, |a, b| {
                off(*b).partial_cmp(&off(*a)).map_or(0, |o| o as i32)
            });
        } else {
            abyssal_core::random::shuffle(&mut *self.g.rng, &mut waypoints);
        }
        let name = &file.file.stem;
        if waypoints.is_empty() {
            self.warn(format!("no valid waypoints to place {name}"));
            return None;
        }
        let borders = file_borders(&file.file.root(), self.content.prefabs);
        let padded = borders.grown(PADDING);
        let mut left = ATTEMPTS;
        let mut reshuffled = false;
        let mut last: Option<Vec2> = None;
        while left > 0 {
            if !reshuffled && left < RESHUFFLE_BELOW {
                abyssal_core::random::shuffle(&mut *self.g.rng, &mut waypoints);
                reshuffled = true;
            }
            left -= 1;
            let next = loop {
                let i = match last {
                    None => waypoints.len().checked_sub(1)?,
                    Some(p) => {
                        let mut best: Option<(usize, f32)> = None;
                        for (i, &w) in waypoints.iter().enumerate() {
                            let d = position(self, w).distance_squared(p);
                            if best.is_none_or(|(_, b)| d < b) {
                                best = Some((i, d));
                            }
                        }
                        best?.0
                    }
                };
                let p = position(self, waypoints.remove(i));
                if !self.g.level.box_blocked(&padded.at(p)) {
                    break p;
                }
            };
            last = Some(next);
            if let Some(p) = self.settle(borders, file.placement, next) {
                return Some(p);
            }
        }
        None
    }

    /// §3.5 "Try position" from a waypoint.
    fn settle(&self, borders: SubBox, placement: Placement, from: Vec2) -> Option<Vec2> {
        let mut p = from;
        let mut grounded = self.ground(borders, placement, &mut p);
        let left = self.side_blocked(borders, false, p);
        let right = self.side_blocked(borders, true, p);
        if right && !left {
            grounded = self.step_aside(borders, placement, &mut p, -STEP);
        } else if left && !right {
            grounded = self.step_aside(borders, placement, &mut p, STEP);
        } else if !grounded {
            if left {
                // Both sides are blocked.
                return None;
            }
            grounded = self.step_aside(borders, placement, &mut p, -STEP);
        }
        let lvl = &self.g.level;
        if !grounded || lvl.box_blocked(&borders.grown(-SHRINK).at(p)) {
            return None;
        }
        let far = MIN_DISTANCE * MIN_DISTANCE;
        let near_end = [lvl.start, lvl.end]
            .iter()
            .any(|e| p.distance_squared(e.to_vec2()) < far * 2.0);
        let near_wreck = lvl.contents.wrecks.iter().any(|w| {
            let q = self.world.submarines[w.submarine].position;
            p.distance_squared(Vec2::new(q[0], q[1])) < far
        });
        (!near_end && !near_wreck).then_some(p)
    }

    /// Five rays to the ground (or the ceiling); the submarine moves onto
    /// the highest (lowest) hit. A miss counts as a hit at y = 0.
    fn ground(&self, borders: SubBox, placement: Placement, p: &mut Vec2) -> bool {
        let bottom = placement == Placement::Bottom;
        // Matches original behaviour: the level height in display units is
        // used as a sim coordinate for the ceiling.
        let end = if bottom {
            -100.0
        } else {
            (self.g.level.height + 1) as f32 * 100.0
        };
        let mut hit = false;
        let mut y: Option<f32> = None;
        for i in 0..5 {
            let along = lerp(0.2, 0.8, i as f32 / 4.0);
            let x = p.x + borders.x as f32 + borders.w as f32 * along;
            let found = self.physics.as_ref().and_then(|ph| {
                ph.pick(
                    Vec2::new(x, p.y),
                    Vec2::new(x, end),
                    category::LEVEL | category::WALL,
                    false,
                    &is_level_cell_body,
                )
            });
            hit |= found.is_some();
            let h = found.map_or(0.0, |f| f.point.y);
            y = Some(match y {
                None => h,
                Some(o) if bottom => o.max(h),
                Some(o) => o.min(h),
            });
        }
        let half = (borders.h / 2) as f32;
        let offset = borders.top as f32 - half;
        let up = if bottom { 1.0 } else { -1.0 };
        p.y = y.unwrap_or(0.0) + half * up - offset;
        hit
    }

    /// A level cell touches the front (right) or back side.
    fn side_blocked(&self, borders: SubBox, front: bool, p: Vec2) -> bool {
        let Some(physics) = &self.physics else {
            return false;
        };
        let offset = Vec2::new(
            (borders.x + borders.w / 2) as f32,
            (borders.top - borders.h / 2) as f32,
        );
        let dir = if front { 1.0 } else { -1.0 };
        let half = Vec2::new(borders.w as f32, borders.h as f32) * 0.5;
        let quarter = half * 0.5;
        let side = p.x + half.x * dir;
        [
            (p, Vec2::new(side, p.y)),
            (
                Vec2::new(p.x + quarter.x * dir, p.y + quarter.y),
                Vec2::new(side, p.y + quarter.y),
            ),
            (
                Vec2::new(p.x + quarter.x * dir, p.y - quarter.y),
                Vec2::new(side, p.y - quarter.y),
            ),
        ]
        .into_iter()
        .any(|(a, b)| {
            physics
                .pick(
                    a + offset,
                    b + offset,
                    category::LEVEL | category::WALL,
                    true,
                    &|ud| matches!(ud & TAG_MASK, LEVEL_CELL_TAG | LEVEL_WALL_TAG),
                )
                .is_some()
        })
    }

    /// §3.5 "Move": steps away from the blocked side.
    fn step_aside(&self, borders: SubBox, placement: Placement, p: &mut Vec2, a: f32) -> bool {
        let mut grounded = self.ground(borders, placement, p);
        let mut total = 0.0f32;
        while self.side_blocked(borders, a < 0.0, *p) {
            grounded = self.ground(borders, placement, p);
            total += a;
            p.x += a;
            if total.abs() > MAX_MOVE {
                break;
            }
        }
        grounded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_xml::Document;

    #[test]
    fn borders_from_the_file() {
        let doc = Document::parse(
            r#"<prefabs><wall identifier="wall" body="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
                 <deco identifier="deco"><Sprite texture="w.png" sourcerect="0,0,16,16"/></deco></prefabs>"#,
        )
        .expect("prefabs");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        }]);
        let sub = Document::parse(
            r#"<Submarine>
                 <Structure identifier="wall" name="" rect="-300,100,200,16"/>
                 <Structure identifier="wall" name="" rect="100,50,16,300"/>
                 <Structure identifier="deco" name="" rect="-9000,100,200,16"/>
                 <Item identifier="wall" rect="9000,100,200,16"/>
                 <LinkedSubmarine pos="10.7,-400" dimensions="101,60"/>
               </Submarine>"#,
        )
        .expect("sub");
        let b = file_borders(&sub.root, &prefabs);
        // x −300…116, y 100…−430 (the linked sub's lower edge).
        assert_eq!(
            b,
            SubBox {
                x: -300,
                top: 100,
                w: 416,
                h: 530
            }
        );
        let g = b.grown(10);
        assert_eq!((g.x, g.top, g.w, g.h), (-310, 110, 436, 550));
        // At a point: truncated, y = lower edge.
        assert_eq!(
            b.at(Vec2::new(1000.9, -50.9)),
            Rect::new(700, -480, 416, 530)
        );
        assert_eq!(
            file_borders(
                &Document::parse("<Submarine/>").expect("xml").root,
                &prefabs
            ),
            SubBox::default()
        );
    }
}
