// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What blocks light and sight in the submarine view: wall bodies, doors
//! and docking tunnels. The list is built with the scene and again whenever
//! a wall section breaks or is repaired and when ports lock or unlock, so
//! light and sight pass through holes.
//!
//! Rules: `docs/specs/world-rendering.md` §4.7 (convex hulls, LOS
//! segments), `wall-damage.md` §7.2 (the bodies of a damaged wall),
//! `doors.md` §11, `docking-port.md` §14.

use std::sync::Arc;

use abyssal_render::world::{CasterTags, Casters, DoorShadow, HullView, HullWater, Occluder};
use abyssal_sim::sim::Simulation;
use abyssal_sim::sim::docking::DockingOccluderView;
use abyssal_sim::{EntityId, sim::walls::WallBody};

// Matches original behaviour: longest caster, LOS stretch limits (§4.7).
const MAX_LENGTH: f32 = 1024.0;
const STRETCH_FACTOR: f32 = 0.65;
const STRETCH: [f32; 2] = [16.0, 512.0];
const SIDEWAYS: f32 = 0.35;
const NEAR_CLOSEST: f32 = 16.0;
/// Merge distance of door segments (§4.7).
const DOOR_STRETCH: f32 = 35.0;

/// A shadow caster's LOS segment before merging (§4.7).
#[derive(Debug, Clone, Copy)]
struct LosHull {
    a: [f32; 2],
    b: [f32; 2],
    thickness: f32,
    min: [f32; 2],
    max: [f32; 2],
    /// The hull's own stretch limit (doors), which replaces the
    /// half-length rule.
    max_stretch: Option<f32>,
    /// Submarine tag (load index + 1): segments merge only within a sub.
    sub: u32,
}

/// A wall that casts shadows.
#[derive(Debug, Clone, Copy)]
struct Wall {
    id: EntityId,
    sub: u32,
    /// World position of its submarine where the scene was built.
    at: [f32; 2],
    horizontal: bool,
    /// Its body without holes: centre (sub-local), size, angle.
    whole: ([f32; 2], [f32; 2], f32),
}

/// A door: its shadow (without the LOS index) and submarine.
#[derive(Debug, Clone, Copy)]
struct Door {
    shadow: DoorShadow,
    sub: u32,
}

/// A broken stretch of a wall: the bodies left of it.
type Holed = Vec<(EntityId, Vec<WallBody>)>;

/// Everything of the loaded submarines that can cast shadows.
#[derive(Debug, Clone, Default)]
pub struct CasterSource {
    walls: Vec<Wall>,
    doors: Vec<Door>,
    /// World position of each submarine where the scene was built.
    subs: Vec<[f32; 2]>,
}

fn sub2(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn add2(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn length2(a: [f32; 2]) -> f32 {
    dot2(a, a).sqrt()
}

/// The closest point to `p` on segment `a`–`b`.
fn closest_on_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let ab = sub2(b, a);
    let len = dot2(ab, ab);
    if len <= f32::EPSILON {
        return a;
    }
    let t = (dot2(sub2(p, a), ab) / len).clamp(0.0, 1.0);
    [a[0] + ab[0] * t, a[1] + ab[1] * t]
}

/// Where an end `e` of segment `h` (its other end is `other`) moves to
/// meet segment `n`, if `n` is close enough (§4.7).
fn merged_end(h: &LosHull, e: [f32; 2], other: [f32; 2], n: &LosHull) -> Option<[f32; 2]> {
    let out = sub2(e, other);
    let len = length2(out);
    if len < 0.001 {
        return None;
    }
    let dir = [out[0] / len, out[1] / len];
    let mut along = (STRETCH_FACTOR * n.thickness).clamp(STRETCH[0], STRETCH[1]);
    if let Some(own) = h.max_stretch {
        along = along.max(own);
    } else {
        let touches = |p: [f32; 2]| {
            p[0] >= n.min[0] - 2.0
                && p[0] <= n.max[0] + 2.0
                && p[1] >= n.min[1] - 2.0
                && p[1] <= n.max[1] + 2.0
        };
        if !touches(e) && !touches(other) {
            along = along.min(len / 2.0);
        }
    }
    let side = along.min(SIDEWAYS * h.thickness);
    let closest = closest_on_segment(e, n.a, n.b);
    let d = sub2(closest, e);
    let dist = length2(d);
    if dist > 0.001 {
        // Matches original behaviour: the sideways part is measured as the
        // distance times one minus the cosine to the segment.
        let cos = (dot2(d, dir) / dist).abs();
        if dist > along || dist * (1.0 - cos) > side {
            return None;
        }
    }
    let mut to = closest;
    // The infinite lines' intersection keeps the segment's direction.
    let nd = sub2(n.b, n.a);
    let denom = cross2(dir, nd);
    if denom.abs() > 1e-4 {
        let t = cross2(sub2(n.a, e), nd) / denom;
        let x = [e[0] + dir[0] * t, e[1] + dir[1] * t];
        if t > 0.0 && (t < along || length2(sub2(x, closest)) < NEAR_CLOSEST) {
            to = x;
        }
    }
    // Not too close to the other end.
    (length2(sub2(to, other)) >= side).then_some(to)
}

/// Stretches each LOS segment end to meet the nearest neighbouring segment
/// of the same submarine, so walls meeting at corners leave no gaps
/// (§4.7).
fn merge_los_segments(hulls: &[LosHull]) -> Vec<[f32; 4]> {
    hulls
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let end = |e: [f32; 2], other: [f32; 2]| {
                hulls
                    .iter()
                    .enumerate()
                    .filter(|(j, n)| *j != i && n.sub == h.sub)
                    .filter_map(|(_, n)| merged_end(h, e, other, n))
                    .min_by(|p, q| length2(sub2(*p, e)).total_cmp(&length2(sub2(*q, e))))
                    .unwrap_or(e)
            };
            let (a, b) = (end(h.a, h.b), end(h.b, h.a));
            [a[0], a[1], b[0], b[1]]
        })
        .collect()
}

/// Collects the casters of one frame.
#[derive(Debug, Default)]
struct Builder {
    occluders: Vec<Occluder>,
    occluder_subs: Vec<u32>,
    los: Vec<LosHull>,
}

impl Builder {
    /// A rectangle centred at `c`, turned by `angle` (counter-clockwise, Y
    /// up). As a light caster it is split into pieces of at most 1024
    /// units; its LOS segment is the centre line of the long axis.
    #[allow(clippy::too_many_arguments)]
    fn rect(
        &mut self,
        c: [f32; 2],
        size: [f32; 2],
        angle: f32,
        horizontal: bool,
        max_stretch: Option<f32>,
        sub: u32,
        casts_light: bool,
    ) {
        let (sn, cs) = angle.sin_cos();
        let at = |x: f32, y: f32| [c[0] + x * cs - y * sn, c[1] + x * sn + y * cs];
        let axis = usize::from(!horizontal);
        if casts_light {
            let pieces = (size[axis] / MAX_LENGTH).ceil().max(1.0) as usize;
            for i in 0..pieces {
                let mut half = [size[0] / 2.0, size[1] / 2.0];
                half[axis] /= pieces as f32;
                let mut mid = [0.0; 2];
                mid[axis] = half[axis] * (2 * i + 1) as f32 - size[axis] / 2.0;
                let corner = |x: f32, y: f32| at(mid[0] + x * half[0], mid[1] + y * half[1]);
                self.occluders.push(Occluder {
                    corners: [
                        corner(-1.0, 1.0),
                        corner(1.0, 1.0),
                        corner(1.0, -1.0),
                        corner(-1.0, -1.0),
                    ],
                });
                self.occluder_subs.push(sub);
            }
        }
        let mut half = [0.0; 2];
        half[axis] = size[axis] / 2.0;
        let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
            .map(|(x, y)| at(x * size[0] / 2.0, y * size[1] / 2.0));
        self.los.push(LosHull {
            a: at(-half[0], -half[1]),
            b: at(half[0], half[1]),
            thickness: size[1 - axis],
            min: corners
                .iter()
                .fold([f32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]),
            max: corners
                .iter()
                .fold([f32::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]),
            max_stretch,
            sub,
        });
    }
}

impl CasterSource {
    /// Registers a submarine (tag `sub`) and where the scene has it.
    pub fn add_submarine(&mut self, sub: u32, at: [f32; 2]) {
        let i = (sub as usize).saturating_sub(1);
        if self.subs.len() <= i {
            self.subs.resize(i + 1, [0.0; 2]);
        }
        self.subs[i] = at;
    }

    /// A wall with a body: `whole` is its body without holes (sub-local
    /// centre, size, angle).
    pub fn add_wall(
        &mut self,
        id: EntityId,
        sub: u32,
        at: [f32; 2],
        horizontal: bool,
        whole: ([f32; 2], [f32; 2], f32),
    ) {
        self.walls.push(Wall {
            id,
            sub,
            at,
            horizontal,
            whole,
        });
    }

    /// A door in the scene's door order.
    pub fn add_door(&mut self, shadow: DoorShadow, sub: u32) {
        self.doors.push(Door { shadow, sub });
    }

    /// The casters with these walls broken and these docking tunnels.
    fn build(&self, holed: &Holed, tunnels: &[DockingOccluderView]) -> Casters {
        let mut b = Builder::default();
        for w in &self.walls {
            let mut body = |(c, size, angle): ([f32; 2], [f32; 2], f32)| {
                b.rect(add2(w.at, c), size, angle, w.horizontal, None, w.sub, true);
            };
            match holed.iter().find(|(id, _)| *id == w.id) {
                Some((_, bodies)) => {
                    // The body over the whole rect only serves repair tools.
                    for p in bodies.iter().filter(|p| !p.repairable) {
                        body((p.center, p.size.map(|v| v as f32), p.angle));
                    }
                }
                None => body(w.whole),
            }
        }
        for t in tunnels {
            let Some(&at) = self.subs.get(t.sub) else {
                continue;
            };
            let (p, q) = (add2(at, t.a), add2(at, t.b));
            let d = sub2(q, p);
            let len = length2(d);
            if len < 1.0 {
                continue;
            }
            // Zero width in the original; 1 unit keeps the caster a quad.
            b.rect(
                [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
                [len, 1.0],
                d[1].atan2(d[0]),
                true,
                None,
                t.sub as u32 + 1,
                true,
            );
        }
        let mut door_shadows = Vec::with_capacity(self.doors.len());
        for d in &self.doors {
            let [x, top, w, h] = d.shadow.rect;
            let [kx, ky] = d.shadow.shadow_scale;
            door_shadows.push(DoorShadow {
                los: u32::try_from(b.los.len()).ok(),
                ..d.shadow
            });
            // Merged as if closed; the renderer cuts it to the closed part.
            b.rect(
                [x + w / 2.0, top - h / 2.0],
                [w * kx, h * ky],
                0.0,
                d.shadow.horizontal,
                Some(DOOR_STRETCH),
                d.sub,
                false,
            );
        }
        Casters {
            los_segments: merge_los_segments(&b.los),
            subs: CasterTags {
                occluders: b.occluder_subs,
                door_shadows: self.doors.iter().map(|d| d.sub).collect(),
                los_segments: b.los.iter().map(|h| h.sub).collect(),
            },
            occluders: b.occluders,
            door_shadows,
        }
    }

    /// The casters of the loaded, undamaged submarines without docking
    /// tunnels.
    pub fn intact(&self) -> Casters {
        self.build(&Vec::new(), &[])
    }
}

/// What the current casters were built from.
#[derive(Debug, Clone, Default, PartialEq)]
struct Key {
    /// Broken sections of the casting walls.
    holes: Vec<(EntityId, usize)>,
    tunnels: Vec<DockingOccluderView>,
}

/// The casters following the simulation.
#[derive(Debug, Default)]
pub struct CasterView {
    source: CasterSource,
    key: Key,
    current: Option<Arc<Casters>>,
}

impl CasterView {
    /// Follows a simulation of the submarines in `source`.
    pub fn new(source: CasterSource) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }

    /// This frame's casters when they differ from the scene's
    /// (`LightFrame::casters`); rebuilt only when a section broke or was
    /// repaired or a lock changed.
    pub fn update(&mut self, sim: &Simulation) -> Option<Arc<Casters>> {
        let mut holes = Vec::new();
        for w in sim.wall_snapshots() {
            if w.sections.iter().any(|(_, ratio)| *ratio >= 1.0)
                && self.source.walls.iter().any(|s| s.id == w.id)
            {
                let broken = w.sections.iter().filter(|(_, ratio)| *ratio >= 1.0);
                holes.extend(broken.map(|(i, _)| (w.id, *i)));
            }
        }
        let key = Key {
            holes,
            tunnels: sim.docking_drawing().1,
        };
        if key != self.key {
            let mut holed: Holed = Vec::new();
            for &(id, _) in &key.holes {
                if holed.last().is_none_or(|(last, _)| *last != id)
                    && let Some(w) = sim.wall(id)
                {
                    holed.push((id, w.current_bodies()));
                }
            }
            self.current =
                (key != Key::default()).then(|| Arc::new(self.source.build(&holed, &key.tunnels)));
            self.key = key;
        }
        self.current.clone()
    }
}

/// The rooms of the docking tunnels with their water, in the drawn frame
/// (`docking-port.md` §8.1): `origin` is a submarine's drawn position.
pub fn tunnels(sim: &Simulation, origin: &dyn Fn(usize) -> [f32; 2]) -> Vec<(HullView, HullWater)> {
    let rooms = sim.docking_drawing().0;
    if rooms.is_empty() {
        return Vec::new();
    }
    let hulls = sim.hull_snapshots();
    rooms
        .iter()
        .map(|h| {
            let o = origin(h.sub);
            let r = h.rect;
            let rect = [o[0] + r.x as f32, o[1] + r.y as f32, r.w as f32, r.h as f32];
            let state = h.id.and_then(|id| hulls.iter().find(|s| s.id == id));
            let water = HullWater {
                surface: state.map_or(rect[1] - rect[3], |s| o[1] + s.draw_surface),
                waves: state.map(|s| s.waves.clone()).unwrap_or_default(),
            };
            let view = HullView {
                rect,
                surface: water.surface,
                ambient: [0.0; 4],
            };
            (view, water)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(a: [f32; 2], b: [f32; 2], t: f32) -> LosHull {
        LosHull {
            a,
            b,
            thickness: t,
            min: [a[0].min(b[0]) - t / 2.0, a[1].min(b[1]) - t / 2.0],
            max: [a[0].max(b[0]) + t / 2.0, a[1].max(b[1]) + t / 2.0],
            max_stretch: None,
            sub: 1,
        }
    }

    #[test]
    fn los_segments_meet_at_corners() {
        // A horizontal wall ending at a vertical wall's centre line.
        let horizontal = segment([0.0, 0.0], [90.0, 0.0], 20.0);
        let vertical = segment([100.0, -50.0], [100.0, 50.0], 20.0);
        let merged = merge_los_segments(&[horizontal, vertical]);
        assert_eq!(merged[0], [0.0, 0.0, 100.0, 0.0]);
        // Far walls stay as they are.
        let far = segment([500.0, -50.0], [500.0, 50.0], 20.0);
        let merged = merge_los_segments(&[horizontal, far]);
        assert_eq!(merged[0], [0.0, 0.0, 90.0, 0.0]);
        // A wall of another submarine is no neighbour (§4.7).
        let other = LosHull { sub: 2, ..vertical };
        let merged = merge_los_segments(&[horizontal, other]);
        assert_eq!(merged[0], [0.0, 0.0, 90.0, 0.0]);
    }

    /// The stretch limit is the hull's own: a door reaches 35 units to a
    /// thin wall, the wall only 16 to the door.
    #[test]
    fn a_door_reaches_farther_than_a_wall() {
        let door = LosHull {
            max_stretch: Some(DOOR_STRETCH),
            ..segment([0.0, 0.0], [0.0, 200.0], 14.0)
        };
        let ceiling = segment([-100.0, 230.0], [100.0, 230.0], 20.0);
        let merged = merge_los_segments(&[door, ceiling]);
        assert_eq!(merged[0], [0.0, 0.0, 0.0, 230.0]);
        let wall = LosHull {
            max_stretch: None,
            ..door
        };
        let merged = merge_los_segments(&[wall, ceiling]);
        assert_eq!(merged[0], [0.0, 0.0, 0.0, 200.0]);
    }

    fn source() -> CasterSource {
        let mut s = CasterSource::default();
        s.add_submarine(1, [1000.0, 0.0]);
        s.add_wall(
            EntityId(7),
            1,
            [1000.0, 0.0],
            true,
            ([0.0, 0.0], [2000.0, 40.0], 0.0),
        );
        s.add_door(
            DoorShadow {
                rect: [500.0, 300.0, 20.0, 200.0],
                horizontal: false,
                open: 0.0,
                los: None,
                shadow_scale: [0.7, 1.0],
                mirrored: false,
                window: None,
            },
            1,
        );
        s
    }

    #[test]
    fn long_walls_are_split_and_doors_only_block_sight_here() {
        let c = source().intact();
        // 2000 units: two pieces of 1000, the door's shadow is the
        // renderer's.
        assert_eq!(c.occluders.len(), 2);
        assert_eq!(c.occluders[0].corners[0], [0.0, 20.0]);
        assert_eq!(c.occluders[1].corners[2], [2000.0, -20.0]);
        assert_eq!(c.los_segments.len(), 2);
        assert_eq!(c.door_shadows[0].los, Some(1));
        assert_eq!(c.subs.occluders, vec![1, 1]);
        assert_eq!(c.los_segments[1][0], 510.0);
    }

    #[test]
    fn a_hole_leaves_the_bodies_beside_it() {
        let body = |x: f32, w: i32, repairable: bool| WallBody {
            center: [x, 0.0],
            size: [w, 40],
            angle: 0.0,
            repairable,
        };
        let holed = vec![(
            EntityId(7),
            vec![
                body(-600.0, 800, false),
                body(600.0, 800, false),
                body(0.0, 2000, true),
            ],
        )];
        let c = source().build(&holed, &[]);
        assert_eq!(c.occluders.len(), 2);
        let covers = |x: f32| {
            c.occluders
                .iter()
                .any(|o| o.corners[0][0] <= x && o.corners[1][0] >= x)
        };
        assert!(covers(100.0) && covers(1900.0));
        assert!(!covers(1000.0), "light passes the hole");
        assert!(
            c.los_segments[..2]
                .iter()
                .all(|s| s[0].max(s[2]) < 900.0 || s[0].min(s[2]) > 1100.0),
            "sight passes the hole: {:?}",
            c.los_segments
        );
    }

    #[test]
    fn a_tunnel_adds_its_two_edges() {
        let edge = |y: f32| DockingOccluderView {
            sub: 0,
            a: [10.0, y],
            b: [110.0, y],
        };
        let c = source().build(&Vec::new(), &[edge(50.0), edge(-50.0)]);
        assert_eq!(c.occluders.len(), 4);
        assert_eq!(c.occluders[2].corners[0], [1010.0, 50.5]);
        assert_eq!(c.subs.occluders[2], 1);
    }
}
