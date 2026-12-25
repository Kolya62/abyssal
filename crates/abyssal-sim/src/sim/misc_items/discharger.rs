// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `ElectricalDischarger` (the discharge coil): a use arms it, its update
//! discharges when the directly wired batteries can cover one discharge,
//! builds the arc tree across walls and characters and applies its attack
//! to every character the tree reaches.
//!
//! Rules: `docs/specs/misc-item-components.md` §2 (data §2.1, use §2.4,
//! update §2.5, power §2.6, discharge §2.7, node search §2.8, damage
//! §2.9, broken §2.10, signals §2.12, client hooks §2.13, edge cases
//! §2.16).
//!
//! The node search is a plain function over a [`Scene`] built from the
//! world, so it can run on hand-made fixtures. Turret ammunition (§2.15,
//! and attack overrides of contained items (§2.1) are not modelled: no
//! vanilla content uses them.

use std::sync::Arc;

use abyssal_content::prefabs::weapons::{ArcTuning, AttackDef};
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::{GameRng, range_f32, vector};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::{ArcNode, BuildCx, MiscEvent, MiscKind, MiscParts, STEP, bool_attr, f32_attr};
use crate::Rect;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::net::{NetAction, actions, is_client};
use crate::sim::power::{PowerNet, Role};
use crate::sim::walls::{WallGeometry, WallState};
use crate::sim::water::HullState;
use crate::sim::weapons::{CompiledAttack, turret};
use crate::sim::{EntityOrder, ItemRef, SubIndex, Unsynced};

// Matches original behaviour: the node cap, node spacing, random arc
// count/attempts/length, the node length jitter, the outdoors side offset
// and the battery units (§8).
const MAX_NODES: usize = 100;
const NODE_SPACING: f32 = 150.0;
const RANDOM_ARC_ATTEMPTS: usize = 20;
const RANDOM_ARC_LENGTH: f32 = 150.0;
const OUTDOOR_SIDE_OFFSET: f32 = 32.0;
const CHARGE_TO_ENERGY: f32 = 3600.0;
const DRAW_EPSILON: f32 = 0.0001;

/// The submarines' border rects (sub-local), for "submarines in range".
#[derive(Resource, Debug, Default, Clone)]
pub struct SubBorders(pub Vec<Option<Rect>>);

/// The discharger component.
#[derive(Debug, Clone)]
pub struct Discharger {
    /// `Range` (px).
    pub range: f32,
    /// `RangeMultiplierInWalls`.
    pub range_multiplier_in_walls: f32,
    /// `RaycastRange` (px).
    pub raycast_range: f32,
    /// `DischargeDuration` (or the prefab's legacy `Duration`).
    pub duration: f32,
    /// `Reload`.
    pub reload: f32,
    /// `MainArcVariance`.
    pub main_arc_variance: f32,
    /// `ChildArcVariance`.
    pub child_arc_variance: f32,
    /// `ChildArcVarianceAcrossStructures`.
    pub child_arc_variance_across: f32,
    /// `OutdoorsOnly`.
    pub outdoors_only: bool,
    /// `IgnoreUser`.
    pub ignore_user: bool,
    /// `characterusable`.
    pub character_usable: bool,
    /// The `<Attack>`.
    pub attack_def: Option<AttackDef>,
    /// The attack with its effects compiled (on first use).
    pub attack: Option<Arc<CompiledAttack>>,
    /// Active flag.
    pub active: bool,
    /// Waiting for power to discharge.
    pub charging: bool,
    /// Time the arc stays visible / the power check is retried.
    pub discharge_timer: f32,
    /// Reload after the visible arc.
    pub reload_timer: f32,
    /// The user (a character), if any.
    pub user: Option<Entity>,
    /// The arc tree of the last discharge.
    pub nodes: Vec<ArcNode>,
    /// Hit characters and their recorded node, in insertion order.
    pub hits: Vec<(Entity, usize)>,
    /// What the ammunition of its turret changes (at the last use).
    pub tuning: Option<ArcTuning>,
    /// The prefab of that ammunition.
    pub ammo: Option<usize>,
}

impl Discharger {
    /// Instance attributes over the prefab's, then the prefab's legacy
    /// `Duration` (§2.1).
    pub(crate) fn load(
        _world: &mut World,
        prefab: &Element,
        saved: Option<&Element>,
        _cx: &BuildCx<'_>,
    ) -> Self {
        let f = |n: &str, d: f32| f32_attr(prefab, saved, n, d);
        let mut duration = f("dischargeduration", 0.25);
        if let Some(v) = prefab
            .attr("duration")
            .and_then(crate::sim::power::math::parse_serialized_f32)
        {
            duration = v;
        }
        let mut errors = Vec::new();
        let attack_def = prefab
            .child("attack")
            .map(|a| AttackDef::parse(a, &mut errors));
        for e in errors {
            tracing::debug!("electrical discharger: {e}");
        }
        Self {
            range: f("range", 500.0),
            range_multiplier_in_walls: f("rangemultiplierinwalls", 25.0),
            raycast_range: f("raycastrange", 0.0),
            duration,
            reload: f("reload", 0.25),
            main_arc_variance: f("mainarcvariance", 0.5),
            child_arc_variance: f("childarcvariance", 0.25),
            child_arc_variance_across: f("childarcvarianceacrossstructures", 0.05),
            outdoors_only: bool_attr(prefab, saved, "outdoorsonly", false),
            ignore_user: bool_attr(prefab, saved, "ignoreuser", false),
            character_usable: bool_attr(prefab, saved, "characterusable", false),
            attack_def,
            attack: None,
            active: false,
            charging: false,
            discharge_timer: 0.0,
            reload_timer: 0.0,
            user: None,
            nodes: Vec::new(),
            hits: Vec::new(),
            tuning: None,
            ammo: None,
        }
    }

    /// Turning inactive clears the nodes and hits (§2.3).
    pub fn set_active(&mut self, on: bool) {
        self.active = on;
        if !on {
            self.nodes.clear();
            self.hits.clear();
        }
    }

    /// The search parameters (§2.8).
    pub fn params(&self) -> Params {
        let t = self.tuning;
        let factor = |f: fn(&ArcTuning) -> f32| t.as_ref().map_or(1.0, f);
        let variance = |i: usize| t.and_then(|t| t.variance[i]);
        Params {
            range: self.range * factor(|t| t.range),
            raycast_range: self.raycast_range * factor(|t| t.raycast),
            mult: self.range_multiplier_in_walls * factor(|t| t.walls),
            main_variance: variance(0).unwrap_or(self.main_arc_variance),
            child_variance: variance(1).unwrap_or(self.child_arc_variance),
            across_variance: self.child_arc_variance_across,
            outdoors_only: self.outdoors_only,
        }
    }
}

impl Discharger {
    /// How long a discharge lasts (s).
    fn lasts(&self) -> f32 {
        self.duration * self.tuning.map_or(1.0, |t| t.duration)
    }
}

// ---------------------------------------------------------------------------
// Node search (§2.8) on a plain scene.

/// Search parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// R.
    pub range: f32,
    /// RC.
    pub raycast_range: f32,
    /// `RangeMultiplierInWalls`.
    pub mult: f32,
    /// Main arc variance.
    pub main_variance: f32,
    /// Child arc variance.
    pub child_variance: f32,
    /// Variance along walls.
    pub across_variance: f32,
    /// `OutdoorsOnly`.
    pub outdoors_only: bool,
}

/// How a wall maps a world point to a section.
#[derive(Debug, Clone)]
pub enum SectionLookup {
    /// A loaded wall: its geometry, section rects and submarine origin.
    Wall {
        /// Geometry.
        geometry: WallGeometry,
        /// Section rects (sub-local).
        rects: Vec<Rect>,
        /// Submarine origin (world px).
        origin: [f32; 2],
    },
    /// Equal sections along the wall from its left (horizontal) or top
    /// (vertical) end (fixtures).
    Uniform {
        /// Section length (px).
        size: f32,
        /// Section count.
        count: usize,
    },
}

/// A candidate wall (already in range, §2.8.2).
#[derive(Debug, Clone)]
pub struct SceneWall {
    /// Split along X.
    pub horizontal: bool,
    /// World rect: left, top, width, height.
    pub rect: [f32; 4],
    /// Body width and height.
    pub body_size: [f32; 2],
    /// The submarine's world position (outer side, §2.8.5), if in one.
    pub sub_position: Option<[f32; 2]>,
    /// Sections.
    pub sections: SectionLookup,
}

impl SceneWall {
    fn centre(&self) -> [f32; 2] {
        [
            self.rect[0] + self.rect[2] / 2.0,
            self.rect[1] - self.rect[3] / 2.0,
        ]
    }

    /// Distance from `p` (§2.8.4 step 1).
    fn distance(&self, p: [f32; 2]) -> f32 {
        let c = self.centre();
        let [left, top, w, h] = self.rect;
        if self.horizontal {
            let outside = (left - p[0]).max(p[0] - (left + w)).max(0.0);
            (c[1] - p[1]).abs() + outside
        } else {
            let outside = ((top - h) - p[1]).max(p[1] - top).max(0.0);
            (c[0] - p[0]).abs() + outside
        }
    }

    /// The section of a world point, clamped.
    fn section_of(&self, p: [f32; 2]) -> Option<usize> {
        match &self.sections {
            SectionLookup::Wall {
                geometry,
                rects,
                origin,
            } => geometry.find_section(rects, [p[0] - origin[0], p[1] - origin[1]], true),
            SectionLookup::Uniform { size, count } => {
                if *count == 0 || *size <= 0.0 {
                    return None;
                }
                let along = if self.horizontal {
                    p[0] - self.rect[0]
                } else {
                    self.rect[1] - p[1]
                };
                let i = (along / size).floor().clamp(0.0, (*count - 1) as f32);
                Some(i as usize)
            }
        }
    }

    fn section_count(&self) -> usize {
        match &self.sections {
            SectionLookup::Wall { rects, .. } => rects.len(),
            SectionLookup::Uniform { count, .. } => *count,
        }
    }

    /// World centre of section `i`.
    fn section_centre(&self, i: usize) -> [f32; 2] {
        match &self.sections {
            SectionLookup::Wall {
                geometry,
                rects,
                origin,
            } => {
                let c = rects
                    .get(i)
                    .map_or_else(|| geometry.position(), |r| geometry.section_position(r));
                [c[0] + origin[0], c[1] + origin[1]]
            }
            SectionLookup::Uniform { size, .. } => {
                let mid = (i as f32 + 0.5) * size;
                if self.horizontal {
                    [self.rect[0] + mid, self.rect[1] - self.rect[3] / 2.0]
                } else {
                    [self.rect[0] + self.rect[2] / 2.0, self.rect[1] - mid]
                }
            }
        }
    }
}

/// A candidate character.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneCharacter {
    /// World position.
    pub position: [f32; 2],
    /// World positions of its limbs.
    pub limbs: Vec<[f32; 2]>,
}

/// What the search sees.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    /// Candidate walls in wall-list order.
    pub walls: Vec<SceneWall>,
    /// Characters that passed the static rules (enabled, not the ignored
    /// user, outdoors rule, submarine in range), in list order.
    pub characters: Vec<SceneCharacter>,
    /// World rects of every hull (left, top, width, height).
    pub hulls: Vec<[f32; 4]>,
}

impl Scene {
    fn in_hull(&self, p: [f32; 2]) -> bool {
        self.hulls.iter().any(|h| contains(h, p))
    }
}

fn contains(r: &[f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] <= r[1] && p[1] >= r[1] - r[3]
}

/// The search result: nodes and hits (character index, node index).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tree {
    /// Nodes.
    pub nodes: Vec<ArcNode>,
    /// Hits in insertion order.
    pub hits: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cand {
    Wall(usize),
    Character(usize),
}

struct Search<'a, R: GameRng> {
    scene: &'a Scene,
    p: Params,
    rng: &'a mut R,
    tree: Tree,
    cands: Vec<Cand>,
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn seg_dist_sq(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)
}

fn sign(v: f32) -> f32 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// The search centre (§2.8.1): `item` + `aim` × RC, or the item itself.
pub fn centre(item: [f32; 2], aim: [f32; 2], raycast_range: f32) -> [f32; 2] {
    if raycast_range > 0.0 {
        [
            item[0] + aim[0] * raycast_range,
            item[1] + aim[1] * raycast_range,
        ]
    } else {
        item
    }
}

/// Runs the node search (§2.8.3–§2.8.8) from `item` (world px) with the
/// aim direction for a raycast main arc.
pub fn search<R: GameRng>(
    scene: &Scene,
    p: Params,
    item: [f32; 2],
    aim: [f32; 2],
    rng: &mut R,
) -> Tree {
    search_from(scene, p, item, item, aim, rng)
}

/// [`search`] whose main arc begins at the muzzle of a turret.
pub fn search_from<R: GameRng>(
    scene: &Scene,
    p: Params,
    muzzle: [f32; 2],
    item: [f32; 2],
    aim: [f32; 2],
    rng: &mut R,
) -> Tree {
    let c = centre(item, aim, p.raycast_range);
    let mut s = Search {
        scene,
        p,
        rng,
        tree: Tree::default(),
        cands: (0..scene.walls.len()).map(Cand::Wall).collect(),
    };
    // §2.8.3 root and main arc.
    let start = if p.raycast_range > 0.0 {
        let root = s.push(muzzle, None);
        s.intermediate(item, c, p.main_variance, Some(root))
    } else {
        Some(s.push(c, None))
    };
    // Character candidates.
    let reach = p.raycast_range + p.range;
    for (i, ch) in scene.characters.iter().enumerate() {
        let d2 = (ch.position[0] - c[0]).powi(2) + (ch.position[1] - c[1]).powi(2);
        if d2 < reach * reach * p.mult {
            s.cands.push(Cand::Character(i));
        }
        if p.raycast_range > 0.0 && seg_dist_sq(ch.position, c, item) < p.range * p.range * p.mult {
            if !s.cands.contains(&Cand::Character(i)) {
                s.cands.push(Cand::Character(i));
            }
            if let Some(n) = s.closest_node(ch.position) {
                s.tree.hits.push((i, n));
            }
        }
    }
    // The first step starts at C itself, with the last node so far (the
    // main arc's last node, or the root) only as its parent (§2.8.3).
    if let Some(start) = start {
        s.step(c, Some(start), p.range);
    }
    // §2.8.8.
    for i in 0..s.tree.nodes.len() {
        if let Some(parent) = s.tree.nodes[i].parent {
            let a = s.tree.nodes[parent].position;
            let b = s.tree.nodes[i].position;
            let jitter = range_f32(s.rng, 1.0, 1.25);
            let n = &mut s.tree.nodes[i];
            n.length = dist(a, b) * jitter;
            n.angle = (a[1] - b[1]).atan2(a[0] - b[0]);
        }
    }
    s.tree
}

impl<R: GameRng> Search<'_, R> {
    fn push(&mut self, position: [f32; 2], parent: Option<usize>) -> usize {
        self.tree.nodes.push(ArcNode {
            position,
            parent,
            length: 0.0,
            angle: 0.0,
        });
        self.tree.nodes.len() - 1
    }

    fn closest_node(&self, p: [f32; 2]) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.tree.nodes.iter().enumerate() {
            let d = (n.position[0] - p[0]).powi(2) + (n.position[1] - p[1]).powi(2);
            if best.is_none_or(|b| d < b.1) {
                best = Some((i, d));
            }
        }
        best.map(|b| b.0)
    }

    /// §2.8.7: nodes between `a` and `b`; returns the last node (or
    /// `parent` when none was added).
    fn intermediate(
        &mut self,
        a: [f32; 2],
        b: [f32; 2],
        variance: f32,
        parent: Option<usize>,
    ) -> Option<usize> {
        let d = dist(a, b);
        if d <= 0.0 {
            return parent;
        }
        let dir = [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
        let normal = [-dir[1], dir[0]];
        let mut last = parent;
        let mut x = NODE_SPACING;
        while x < d - NODE_SPACING {
            let offset =
                (0.5 - (x / d - 0.5).abs()) * 2.0 * variance * d * range_f32(self.rng, -1.0, 1.0);
            let pos = [
                a[0] + dir[0] * x + normal[0] * offset,
                a[1] + dir[1] * x + normal[1] * offset,
            ];
            last = Some(self.push(pos, last));
            x += NODE_SPACING * range_f32(self.rng, 0.5, 1.0);
        }
        last
    }

    fn cand_position(&self, c: Cand) -> [f32; 2] {
        match c {
            Cand::Wall(w) => self.scene.walls[w].centre(),
            Cand::Character(i) => self.scene.characters[i].position,
        }
    }

    /// §2.8.4.
    fn step(&mut self, pos: [f32; 2], parent: Option<usize>, range: f32) {
        if range <= 0.0 || self.tree.nodes.len() >= MAX_NODES {
            return;
        }
        let parent_pos = parent.map_or(pos, |n| self.tree.nodes[n].position);
        let mut best: Option<(usize, f32)> = None;
        for (ci, &c) in self.cands.iter().enumerate() {
            let d = match c {
                Cand::Wall(w) => self.scene.walls[w].distance(pos),
                Cand::Character(i) => {
                    seg_dist_sq(self.scene.characters[i].position, pos, parent_pos).sqrt()
                }
            };
            if self.p.outdoors_only {
                let q = self.cand_position(c);
                let mid = [(pos[0] + q[0]) / 2.0, (pos[1] + q[1]) / 2.0];
                if self.scene.in_hull(mid) {
                    continue;
                }
            }
            if best.is_none_or(|b| d < b.1) {
                best = Some((ci, d));
            }
        }
        let Some((ci, d)) = best.filter(|b| b.1 <= range) else {
            self.random_arcs(pos, parent);
            return;
        };
        let range = range - d;
        match self.cands[ci] {
            Cand::Wall(w) => self.wall(pos, parent, range, w),
            Cand::Character(i) => {
                let target = self.scene.characters[i].position;
                let last = self.intermediate(pos, target, self.p.child_variance, parent);
                let node = self.push(target, last);
                self.cands.retain(|c| *c != Cand::Character(i));
                if let Some(last) = last
                    && !self.tree.hits.iter().any(|h| h.0 == i)
                {
                    self.tree.hits.push((i, last));
                }
                self.step(target, Some(node), range);
            }
        }
    }

    /// §2.8.5.
    fn wall(&mut self, pos: [f32; 2], parent: Option<usize>, range: f32, w: usize) {
        let wall = self.scene.walls[w].clone();
        let c = wall.centre();
        let h = wall.horizontal;
        // 1.
        let s = match wall.sub_position {
            Some(sp) if self.p.outdoors_only => {
                if h {
                    sign(c[1] - sp[1])
                } else {
                    sign(c[0] - sp[0])
                }
            }
            _ => {
                if h {
                    sign(pos[1] - c[1])
                } else {
                    sign(pos[0] - c[0])
                }
            }
        };
        // 2.
        let Some(section) = wall.section_of(pos) else {
            return;
        };
        let [left, top, width, height] = wall.rect;
        let shift = |sc: [f32; 2]| {
            if h {
                [sc[0], sc[1] + wall.body_size[1] / 2.0 * s]
            } else {
                [sc[0] + wall.body_size[0] / 2.0 * s, sc[1]]
            }
        };
        // 3.
        let sc = wall.section_centre(section);
        let target = if h {
            [
                sc[0].clamp(left, left + width),
                sc[1] + wall.body_size[1] / 2.0 * s,
            ]
        } else {
            [
                sc[0] + wall.body_size[0] / 2.0 * s,
                sc[1].clamp(top - height, top),
            ]
        };
        // 4.
        let before = self.intermediate(pos, target, self.p.child_variance, parent);
        let t = self.push(target, before);
        self.cands.retain(|c| *c != Cand::Wall(w));
        // 5–6.
        let cost = height / 2.0 / self.p.mult;
        let last_section = wall.section_count().saturating_sub(1);
        for end in [0, last_section] {
            let e = shift(wall.section_centre(end));
            let last = self.intermediate(target, e, self.p.across_variance, Some(t));
            let n = self.push(target, last);
            self.step(target, Some(n), range - cost);
        }
        // 7. An index loop over the live candidate list: the length is read
        // again every iteration, and an entry that moves into slot `j`
        // after a deeper recursion removed one at or before it is skipped.
        let mut j = 0;
        while j < self.cands.len() {
            let Cand::Character(i) = self.cands[j] else {
                j += 1;
                continue;
            };
            j += 1;
            let ch = &self.scene.characters[i];
            let Some(bounds) = bounds(&ch.limbs) else {
                continue;
            };
            let near = if h {
                bounds[2] >= left
                    && bounds[0] <= left + width
                    && ((bounds[1] - c[1]).abs() <= range || (bounds[3] - c[1]).abs() <= range)
            } else {
                bounds[3] >= top - height
                    && bounds[1] <= top
                    && ((bounds[0] - c[0]).abs() <= range || (bounds[2] - c[0]).abs() <= range)
            };
            if !near {
                continue;
            }
            let position = ch.position;
            if let Some(b) = before
                && !self.tree.hits.iter().any(|x| x.0 == i)
            {
                self.tree.hits.push((i, b));
            }
            // From the closest node that exists now (strict minimum of the
            // squared distance), with the wall-reduced range minus its
            // distance.
            if let Some(n) = self.closest_node(position) {
                let from = self.tree.nodes[n].position;
                let d2 = (from[0] - position[0]).powi(2) + (from[1] - position[1]).powi(2);
                self.step(from, Some(n), range - d2.sqrt());
            }
        }
    }

    /// §2.8.6.
    fn random_arcs(&mut self, pos: [f32; 2], parent: Option<usize>) {
        let count = self.rng.next_below(4).max(0) as usize;
        let mut added = 0;
        for _ in 0..RANDOM_ARC_ATTEMPTS {
            let length = RANDOM_ARC_LENGTH * range_f32(self.rng, 0.5, 1.5);
            let v = vector(self.rng, length);
            if self.p.outdoors_only && self.scene.in_hull(pos) {
                continue;
            }
            self.push([pos[0] + v[0], pos[1] + v[1]], parent);
            added += 1;
            if added >= count {
                break;
            }
        }
    }
}

/// Bounding box of points: min x, min y, max x, max y.
fn bounds(points: &[[f32; 2]]) -> Option<[f32; 4]> {
    let first = points.first()?;
    let mut b = [first[0], first[1], first[0], first[1]];
    for p in points {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].min(p[1]);
        b[2] = b[2].max(p[0]);
        b[3] = b[3].max(p[1]);
    }
    Some(b)
}

// ---------------------------------------------------------------------------
// Power (§2.6).

/// What the power check needs of the discharger's powered component.
fn device(world: &World, e: Entity, k: usize) -> Option<usize> {
    let id = super::gid(world, e)?;
    let net = world.get_resource::<PowerNet>()?;
    let item = net.item_index(id)?;
    net.items()[item]
        .devices
        .iter()
        .copied()
        .find(|&d| net.devices()[d].component == k)
}

/// The power check (§2.6).
pub(crate) fn power_check(world: &mut World, e: Entity, k: usize) -> bool {
    let Some(d) = device(world, e, k) else {
        return true;
    };
    let mut net = world.resource_mut::<PowerNet>();
    let dev = &net.devices()[d];
    let need = dev.power_consumption;
    if need <= 0.0 {
        return true;
    }
    let item = dev.item;
    if net.items()[item].connections.is_empty() {
        let dev = &net.devices()[d];
        return net.has_power(dev);
    }
    net.direct_battery_power(d) >= need
}

/// The energy draw (§2.6): shared over the batteries on `power_in`'s
/// recipients with output enabled and charge left, whatever their
/// condition. Returns the batteries that gave some.
pub(crate) fn draw(net: &mut PowerNet, d: usize, need: f32) -> Vec<usize> {
    let mut tapped = Vec::new();
    let Some(pin) = net.devices().get(d).and_then(|dev| dev.power_in) else {
        return tapped;
    };
    let mut need = need;
    // Every round empties a battery or the need; the bound only guards
    // against float stalls.
    for _ in 0..64 {
        if need <= DRAW_EPSILON {
            break;
        }
        let recipients = net.recipients(pin).to_vec();
        let mut batteries: Vec<usize> = Vec::new();
        for r in recipients {
            let Some(c) = net.connections().get(r.0 as usize) else {
                continue;
            };
            if !(c.is_power && c.is_output) {
                continue;
            }
            let Some(item) = net.items().get(c.item) else {
                continue;
            };
            for &b in &item.devices {
                if let Some(Role::Battery(bt)) = net.devices().get(b).map(|x| &x.role)
                    && !bt.output_disabled
                    && bt.charge() > DRAW_EPSILON
                    && bt.max_output > DRAW_EPSILON
                    && !batteries.contains(&b)
                {
                    batteries.push(b);
                }
            }
        }
        if batteries.is_empty() {
            break;
        }
        let cap = batteries
            .iter()
            .filter_map(|&b| match &net.devices()[b].role {
                Role::Battery(bt) => Some((bt.charge() * CHARGE_TO_ENERGY).min(bt.max_output)),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        let share = (need / batteries.len() as f32).min(cap);
        for b in batteries {
            if let Some(Role::Battery(bt)) = net.devices_mut().get_mut(b).map(|x| &mut x.role) {
                need -= share;
                let c = bt.charge() - share / CHARGE_TO_ENERGY;
                bt.set_charge(c);
                tapped.push(b);
            }
        }
    }
    tapped
}

// ---------------------------------------------------------------------------
// Component state in the world.

fn get(world: &World, e: Entity, index: usize) -> Option<&Discharger> {
    match &world.get::<MiscParts>(e)?.0.get(index)?.kind {
        MiscKind::Discharger(d) => Some(d),
        _ => None,
    }
}

fn with<R>(
    world: &mut World,
    e: Entity,
    index: usize,
    f: impl FnOnce(&mut Discharger) -> R,
) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    match &mut parts.0.get_mut(index)?.kind {
        MiscKind::Discharger(d) => Some(f(d)),
        _ => None,
    }
}

/// The discharger's use (§2.4): always reports failure.
pub(crate) fn use_discharger(
    world: &mut World,
    e: Entity,
    index: usize,
    user: Option<Entity>,
) -> bool {
    let Some(d) = get(world, e, index) else {
        return false;
    };
    // 1, 3.; the server lets it discharge.
    if d.active || (user.is_some() && !d.character_usable) || is_client(world) {
        return false;
    }
    begin(world, e, index, user);
    false
}

/// A server told that the component `k` begins to charge.
pub(crate) fn charge(world: &mut World, e: Entity, k: usize, user: Option<Entity>) {
    let parts = world.get::<MiscParts>(e);
    let index = parts.and_then(|p| p.0.iter().position(|s| s.component == k));
    if let Some(index) = index.filter(|&i| get(world, e, i).is_some()) {
        begin(world, e, index, user);
    }
}

/// It charges, and discharges as soon as there is the power for it.
fn begin(world: &mut World, e: Entity, index: usize, user: Option<Entity>) {
    let k = world
        .get::<MiscParts>(e)
        .and_then(|p| p.0.get(index))
        .map_or(0, |s| s.component);
    // 4. The user is the character, or the gunner of its turret; the
    // ammunition is the one of the turret's last shot
    // (`docs/specs/home-harbor/08-devices.md` §4).
    let mount = turret::mount(world, e);
    let tuning = turret::last_ammo(world, e).map(|a| a.arcs);
    let ammo = turret::last_ammo_prefab(world, e);
    with(world, e, index, |d| {
        d.tuning = tuning;
        d.ammo = ammo;
        d.charging = true;
        d.discharge_timer = d.lasts();
        d.user = user.or(mount.and_then(|m| m.user));
    });
    super::set_active(world, e, k, true);
    if let Some(item) = super::gid(world, e) {
        let user_id = user.and_then(|u| super::gid(world, u)).map_or(0, |g| g.0);
        super::event(
            world,
            MiscEvent::DischargerUsed {
                item,
                user: user_id,
            },
        );
        if actions::tells(world) {
            let news = NetAction::Discharging {
                item,
                component: k,
                user: user.and_then(|u| super::gid(world, u)),
            };
            actions::note(world, news);
        }
    }
}

/// The update (§2.5), while active.
pub(crate) fn update(world: &mut World, e: Entity, _power: Option<usize>, index: usize, k: usize) {
    let Some(d) = get(world, e, index) else {
        return;
    };
    if !d.active {
        return;
    }
    // 1.
    if d.discharge_timer <= 0.0 {
        if d.reload_timer > 0.0 {
            with(world, e, index, |d| d.reload_timer -= STEP);
        } else {
            super::set_active(world, e, k, false);
        }
        return;
    }
    // 2.
    let charging = d.charging;
    with(world, e, index, |d| d.discharge_timer -= STEP);
    // 3.
    if charging && power_check(world, e, k) {
        discharge(world, e, index, k);
    }
}

/// The broken update (§2.10): no timers, no arcs.
pub(crate) fn broken_update(world: &mut World, e: Entity, index: usize) {
    with(world, e, index, |d| {
        d.nodes.clear();
        d.hits.clear();
    });
}

/// The discharge (§2.7).
fn discharge(world: &mut World, e: Entity, index: usize, k: usize) {
    // 1. OnUse with dt 1 and no character (the use event also plays the
    // component's own OnUse sounds on the client, §2.13).
    crate::sim::interaction::emit(
        world,
        crate::sim::interaction::InteractionEvent::Used {
            character: None,
            item: e,
            component: k,
            secondary: false,
            dt: 1.0,
            delete: false,
        },
    );
    if world.get_entity(e).is_err() {
        return;
    }
    // 2.
    if !power_check(world, e, k) {
        return;
    }
    // 3.
    let Some(d) = with(world, e, index, |d| {
        d.reload_timer = d.reload;
        d.discharge_timer = d.lasts();
        d.clone()
    }) else {
        return;
    };
    // 4.
    if let Some(dev) = device(world, e, k) {
        let need = world.resource::<PowerNet>().devices()[dev].power_consumption;
        if need > 0.0 {
            let tapped = draw(&mut world.resource_mut::<PowerNet>(), dev, need);
            turret::note_tapped(world, &tapped);
        }
    }
    // 5.
    let item_pos = crate::sim::weapons::item_world_position(world, e);
    let mount = turret::mount(world, e);
    let aim = match mount {
        Some(m) => [m.aim.cos(), m.aim.sin()],
        None => aim_direction(world, e),
    };
    let muzzle = mount.map_or(item_pos, |m| m.muzzle);
    let c = centre(item_pos, aim, d.params().raycast_range);
    let (scene, chars) = build_scene(world, e, &d, c);
    let tree = {
        let mut rng = world.resource_mut::<Unsynced>();
        search_from(&scene, d.params(), muzzle, item_pos, aim, &mut rng.0)
    };
    let hits: Vec<(Entity, usize)> = tree.hits.iter().map(|&(i, n)| (chars[i], n)).collect();
    with(world, e, index, |d| {
        d.nodes.clone_from(&tree.nodes);
        d.hits.clone_from(&hits);
    });
    // 6.
    damage(world, e, index, k, &tree.nodes, &hits);
    // 7.
    if let (Some(id), Some(prefab)) = (
        super::gid(world, e),
        world.get::<ItemRef>(e).map(|r| r.prefab),
    ) {
        let hit_points = tree
            .hits
            .iter()
            .map(|&(i, n)| (scene.characters[i].position, n))
            .collect();
        super::event(
            world,
            MiscEvent::Discharged {
                item: id,
                prefab,
                component: k,
                ammo: d.ammo,
                nodes: tree.nodes,
                hits: hit_points,
            },
        );
    }
    // 8.
    with(world, e, index, |d| d.charging = false);
}

/// §2.8.1: the body's facing direction, else (1, 0).
fn aim_direction(world: &World, e: Entity) -> [f32; 2] {
    let body = world
        .get::<crate::sim::weapons::Weapon>(e)
        .and_then(|w| w.body)
        .and_then(|b| {
            let physics = world.get_resource::<crate::sim::Physics>()?;
            physics.0.solver().body(b.handle).map(|b| b.angle())
        });
    match body {
        Some(angle) => {
            let flipped = super::gid(world, e)
                .and_then(|id| {
                    world
                        .get_resource::<crate::sim::inventory::Placements>()?
                        .0
                        .get(&id)
                        .map(|p| p.flipped[0])
                })
                .unwrap_or(false);
            let facing = if flipped { -1.0 } else { 1.0 };
            [angle.cos() * facing, angle.sin() * facing]
        }
        None => [1.0, 0.0],
    }
}

/// Builds the search scene (§2.8.2–§2.8.3); also returns the character
/// entities in scene order.
fn build_scene(world: &World, e: Entity, d: &Discharger, c: [f32; 2]) -> (Scene, Vec<Entity>) {
    let r = d.params().range;
    let own_sub = world.get::<SubIndex>(e).map(|s| s.0);
    let borders = world.get_resource::<SubBorders>();
    let sub_count = borders.map_or(0, |b| b.0.len());
    let in_range: Vec<bool> = (0..sub_count)
        .map(|s| {
            if Some(s) == own_sub {
                return true;
            }
            let Some(b) = borders.and_then(|b| b.0.get(s).copied().flatten()) else {
                return false;
            };
            let o = crate::sim::weapons::sub_origin(world, s);
            let grown = [
                b.x as f32 - r + o[0],
                b.y as f32 + r + o[1],
                b.w as f32 + 2.0 * r,
                b.h as f32 + 2.0 * r,
            ];
            contains(&grown, c)
        })
        .collect();
    let sub_ok = |s: usize| in_range.get(s).copied().unwrap_or(false);
    let order = world.resource::<EntityOrder>();
    // Hull rects, local per sub and world.
    let mut hulls = Vec::new();
    let mut local_hulls: Vec<(usize, Rect)> = Vec::new();
    for &h in &order.hulls {
        if let Some(hs) = world.get::<HullState>(h) {
            let o = crate::sim::weapons::sub_origin(world, hs.sub);
            local_hulls.push((hs.sub, hs.rect));
            hulls.push([
                hs.rect.x as f32 + o[0],
                hs.rect.y as f32 + o[1],
                hs.rect.w as f32,
                hs.rect.h as f32,
            ]);
        }
    }
    // Walls.
    let mut walls = Vec::new();
    for &s in &order.structures {
        let Some(w) = world.get::<WallState>(s) else {
            continue;
        };
        if !w.has_body || w.platform || !sub_ok(w.sub) {
            continue;
        }
        let o = crate::sim::weapons::sub_origin(world, w.sub);
        let g = &w.geometry;
        let rect = [
            g.rect.x as f32 + o[0],
            g.rect.y as f32 + o[1],
            g.rect.w as f32,
            g.rect.h as f32,
        ];
        let grown = [
            rect[0] - r,
            rect[1] + r,
            rect[2] + 2.0 * r,
            rect[3] + 2.0 * r,
        ];
        if !contains(&grown, c) {
            continue;
        }
        if d.outdoors_only {
            let a = g.body_rotation;
            let (normal, offset) = if g.horizontal {
                ([a.sin(), a.cos()], OUTDOOR_SIDE_OFFSET.max(g.body_size[1]))
            } else {
                ([-a.cos(), a.sin()], OUTDOOR_SIDE_OFFSET.max(g.body_size[0]))
            };
            let p = g.position();
            let side = |k: f32| {
                let q = [p[0] + normal[0] * offset * k, p[1] + normal[1] * offset * k];
                local_hulls
                    .iter()
                    .any(|(sub, hr)| *sub == w.sub && hr.contains(q))
            };
            if side(1.0) && side(-1.0) {
                continue;
            }
        }
        walls.push(SceneWall {
            horizontal: g.horizontal,
            rect,
            body_size: g.body_size,
            sub_position: Some(o),
            sections: SectionLookup::Wall {
                geometry: *g,
                rects: w.sections.iter().map(|s| s.rect).collect(),
                origin: o,
            },
        });
    }
    // Characters.
    let mut characters = Vec::new();
    let mut entities = Vec::new();
    for &ch in &order.characters {
        let Some(c) = world.get::<Character>(ch) else {
            continue;
        };
        if !c.enabled || c.removed {
            continue;
        }
        if d.ignore_user && d.user == Some(ch) {
            continue;
        }
        let sub = world.get::<Ragdoll>(ch).and_then(|r| r.sub);
        if d.outdoors_only && sub.is_some() {
            continue;
        }
        if let Some(s) = sub
            && !sub_ok(s)
        {
            continue;
        }
        let Some(position) = crate::sim::effects::target::character_world_position(world, ch)
        else {
            continue;
        };
        let n = world.get::<Ragdoll>(ch).map_or(0, |r| r.limbs.len());
        let limbs = (0..n)
            .filter_map(|l| crate::sim::effects::target::limb_world_position(world, ch, l as u16))
            .collect();
        characters.push(SceneCharacter { position, limbs });
        entities.push(ch);
    }
    (
        Scene {
            walls,
            characters,
            hulls,
        },
        entities,
    )
}

/// §2.9: the attack on every hit character, the impulse scaled by the
/// overvoltage factor; then the attack's OnSuccess effects.
fn damage(
    world: &mut World,
    e: Entity,
    index: usize,
    k: usize,
    nodes: &[ArcNode],
    hits: &[(Entity, usize)],
) {
    use crate::sim::weapons::attack::{Hit, attack_effects, attack_limb};
    let Some(attack) = compiled_attack(world, e, index) else {
        return;
    };
    let user = get(world, e, index).and_then(|d| d.user);
    let voltage = device(world, e, k).map_or(1.0, |dev| {
        let net = world.resource::<PowerNet>();
        net.voltage(&net.devices()[dev])
    });
    let factor = voltage.clamp(1.0, 2.0);
    // The attack without its effects (they run once below, always as
    // OnSuccess).
    let plain = CompiledAttack {
        effects: Vec::new(),
        ..(*attack).clone()
    };
    for &(ch, n) in hits {
        if world.get::<Character>(ch).is_none_or(|c| c.removed) {
            continue;
        }
        let Some(at) = nodes.get(n).map(|n| n.position) else {
            continue;
        };
        let n_limbs = world.get::<Ragdoll>(ch).map_or(0, |r| r.limbs.len());
        let mut best: Option<(usize, f32)> = None;
        for l in 0..n_limbs {
            if let Some(p) = crate::sim::effects::target::limb_world_position(world, ch, l as u16) {
                let d2 = (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
                if best.is_none_or(|b| d2 < b.1) {
                    best = Some((l, d2));
                }
            }
        }
        let Some((limb, _)) = best else {
            continue;
        };
        let hit = Hit {
            attack: &plain,
            multiplier: 1.0,
            attacker: user,
            source: Some(e),
            penetration: 0.0,
            dt: factor,
        };
        attack_limb(world, &hit, ch, limb, at);
        let full = Hit {
            attack: &attack,
            ..hit
        };
        // A positive damage selects OnSuccess.
        attack_effects(
            world,
            &full,
            Some((ch, limb)),
            1.0,
            at,
            ActionType::OnSuccess,
        );
    }
}

fn compiled_attack(world: &mut World, e: Entity, index: usize) -> Option<Arc<CompiledAttack>> {
    if let Some(a) = get(world, e, index).and_then(|d| d.attack.clone()) {
        return Some(a);
    }
    let def = get(world, e, index)?.attack_def.clone()?;
    let effects = super::trigger::compile_effects(world, &def);
    let key_base = (0x4443_0000u64 << 32) ^ (e.to_bits() << 12) ^ ((index as u64) << 4);
    let a = Arc::new(CompiledAttack {
        def,
        effects,
        key_base,
    });
    with(world, e, index, |d| d.attack = Some(a.clone()));
    Some(a)
}

/// The discharger's inputs (§2.12): `activate`, `use`, `trigger_in` with a
/// value other than `"0"` use the item with no user.
pub(crate) fn signal(world: &mut World, e: Entity, name: &str, value: &str) {
    if matches!(name, "activate" | "use" | "trigger_in") && value != "0" {
        crate::sim::weapons::item_use::use_without_character(world, e, None, 1.0, None);
    }
}

/// Facts for tests: the discharger state of component `k` of an item.
pub fn state(world: &World, e: Entity, k: usize) -> Option<Discharger> {
    world
        .get::<MiscParts>(e)?
        .0
        .iter()
        .find_map(|s| match &s.kind {
            MiscKind::Discharger(d) if s.component == k => Some((**d).clone()),
            _ => None,
        })
}
