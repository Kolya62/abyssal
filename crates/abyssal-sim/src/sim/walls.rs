// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wall sections, damage, breach gaps and holes.
//! Rules: `docs/specs/wall-damage.md` (§3 sections, §4–§5 damage, §6
//! breach gaps, §7 holes, §9 per-tick update, §10 loading).
//!
//! Every structure whose prefab has a body carries a [`WallState`]. Section,
//! gap and body rects are kept in the submarine's local frame (the hidden
//! frame minus the hidden position, so the integer arithmetic of the spec is
//! unchanged); world points are converted through [`SubFrames`].
//!
//! Callers outside the simulation (explosions, attacks, repair tools,
//! campaign repairs) are reached through the `Simulation` methods at the
//! end of this file. The blast of a breach runs here ([`breach`]); its
//! sound and particles, those of struck sections, missions, logs and
//! network events are recorded as [`WallEvent`]s in the [`WallEvents`]
//! outbox, drained by the caller.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, FRAC_PI_6, PI, TAU};

use abyssal_content::jobs::info::DEFAULT_MAX_GAIN;
use abyssal_content::jobs::settings::GainKind;
use abyssal_content::prefabs::StructurePrefab;
use abyssal_content::prefabs::weapons::ExplosionDef;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Query, Res, Resource};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::world::World as EcsWorld;

use super::characters::health::AfflictionRegistry;
use super::water::{self, GapState, HullState, SubFrames};
use super::{
    EntityIndex, EntityOrder, LocalRect, Physics, Simulation, StructureRef, SubIndex, TickSet,
};
use crate::entities::{Gap, MapEntity, Structure};
use crate::physics::SIM_TO_DISPLAY;
use crate::{EntityId, EntityIds, Rect};

// Matches original behaviour: constants of wall-damage.md §1.1.
/// Length of one wall section along the wall.
pub const SECTION_SIZE: i32 = 96;
/// Damage ratio from which a section has a breach gap.
pub const LEAK_THRESHOLD: f32 = 0.1;
const BIG_GAP_THRESHOLD: f32 = 0.7;
const SMALL_GAP_OPEN: f32 = 0.35;
const LARGE_GAP_OPEN: f32 = 0.75;
const GAP_PADDING: i32 = 10;
const BREACH_TRIGGER: f32 = 0.25;
/// Range of the breach explosion at open 1 (and the nearby-gap radius).
pub const BREACH_RANGE: f32 = 500.0;
/// Force of the breach explosion.
pub const BREACH_FORCE: f32 = 5.0;
/// Lacerations (fallback: internal damage) strength of the breach explosion.
pub const BREACH_AFFLICTION: f32 = 5.0;
/// Camera shake of the breach explosion.
pub const BREACH_CAMERA_SHAKE: f32 = 25.0;
const ROTATED_THRESHOLD: f32 = 0.01;
/// `MaxHealth` when the attribute is absent.
pub const DEFAULT_MAX_HEALTH: f32 = 100.0;
/// Repair tools also fix a neighbour shorter than this (0.3 × section).
pub const REPAIR_NEIGHBOUR_LENGTH: f32 = 0.3 * SECTION_SIZE as f32;
const AI_SIGHT_MIN: f32 = 1000.0;
const AI_SIGHT_MAX: f32 = 4000.0;
/// Relative/absolute tolerance of "nearly equal" (§1).
const NEARLY: f32 = 1e-4;

// ---------------------------------------------------------------------------
// Arithmetic helpers (§1)
// ---------------------------------------------------------------------------

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `invlerp` clamped to [0, 1]; equal ends give 1 for `v ≥ b`, else 0.
fn inv_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a == b {
        return if v >= b { 1.0 } else { 0.0 };
    }
    clamp((v - a) / (b - a), 0.0, 1.0)
}

/// Upper bound first, then the lower one, so `hi < lo` yields `lo`
/// (`f32::clamp` would panic).
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi).max(lo)
}

fn nearly_zero(v: f32) -> bool {
    v.abs() < NEARLY
}

/// Degrees → radians: the f32 value as a double times π/180, rounded.
pub fn deg_to_rad(degrees: f32) -> f32 {
    (f64::from(degrees) * (std::f64::consts::PI / 180.0)) as f32
}

/// The stored rotation of a structure in radians from its `Rotation`
/// attribute in degrees (§6.3 step 3): converted with [`deg_to_rad`], then
/// wrapped to (−π, π] in f32. Wrapping in radians (not in degrees first)
/// matters: 225° keeps its own f32 value instead of becoming −135°.
pub fn rotation_from_degrees(degrees: f32) -> f32 {
    wrap(deg_to_rad(degrees))
}

/// Wraps an angle to (−π, π].
fn wrap(a: f32) -> f32 {
    if a > -PI && a <= PI {
        return a;
    }
    let a = a % TAU;
    if a <= -PI {
        a + TAU
    } else if a > PI {
        a - TAU
    } else {
        a
    }
}

/// Positive modulo 2π in f32 (NaN/∞ → 0).
fn wrap_two_pi(a: f32) -> f32 {
    if !a.is_finite() {
        return 0.0;
    }
    ((a % TAU) + TAU) % TAU
}

/// Rotation by `a` radians computed in double, stored in f32.
fn rotate(p: [f32; 2], a: f32) -> [f32; 2] {
    let (s, c) = f64::from(a).sin_cos();
    let (x, y) = (f64::from(p[0]), f64::from(p[1]));
    [(c * x - s * y) as f32, (s * x + c * y) as f32]
}

/// Unit vector of an angle, cos/sin in double.
fn unit(angle: f32) -> [f32; 2] {
    let (s, c) = f64::from(angle).sin_cos();
    [c as f32, s as f32]
}

/// Integer centre X (`X + W/2`, integer division).
fn centre_x(r: &Rect) -> i32 {
    r.x + r.w / 2
}

/// Integer centre Y in the Y-up convention (`Y − H/2`).
fn centre_y(r: &Rect) -> i32 {
    r.y - r.h / 2
}

/// The circle-rectangle test of §4.2: integer half sizes, edges inclusive.
pub fn circle_hits_rect(c: [f32; 2], radius: f32, r: &Rect) -> bool {
    let (hw, hh) = ((r.w / 2) as f32, (r.h / 2) as f32);
    let dx = (c[0] - centre_x(r) as f32).abs();
    let dy = (c[1] - centre_y(r) as f32).abs();
    if dx > hw + radius || dy > hh + radius {
        return false;
    }
    if dx <= hw || dy <= hh {
        return true;
    }
    let (ex, ey) = (dx - hw, dy - hh);
    ex * ex + ey * ey <= radius * radius
}

/// Open amount of a breach gap for a damage ratio (§6.6).
pub fn open_from_ratio(ratio: f32) -> f32 {
    if ratio > BIG_GAP_THRESHOLD {
        lerp(
            SMALL_GAP_OPEN,
            LARGE_GAP_OPEN,
            inv_lerp(BIG_GAP_THRESHOLD, 1.0, ratio),
        )
    } else if ratio > LEAK_THRESHOLD {
        lerp(
            0.0,
            SMALL_GAP_OPEN,
            inv_lerp(LEAK_THRESHOLD, BIG_GAP_THRESHOLD, ratio),
        )
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Geometry (§3, §6.2–§6.3, §7.2)
// ---------------------------------------------------------------------------

/// The fixed geometry of a wall, decided at construction (§3.1, §3.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallGeometry {
    /// Structure rect (sub-local, top-left, Y up).
    pub rect: Rect,
    /// Split along X (§3.1).
    pub horizontal: bool,
    /// Instance flips (X, Y).
    pub flipped: [bool; 2],
    /// The structure's own rotation in radians.
    pub rotation: f32,
    /// Instance scale.
    pub scale: f32,
    /// Body width and height (§3.5), always > 0 for a valid rect.
    pub body_size: [f32; 2],
    /// Body offset after rotation and flips, not yet scaled (§3.5).
    pub body_offset: [f32; 2],
    /// Body rotation in radians, wrapped to (−π, π] (§3.5).
    pub body_rotation: f32,
}

/// A breach gap's shape (§6.2–§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreachShape {
    /// Final rect (padded, possibly turned).
    pub rect: Rect,
    /// Horizontal gap (water flows left/right).
    pub horizontal: bool,
    /// Diagonal gap (character passage and drawing only).
    pub diagonal: bool,
}

/// One physics body of a wall (§7.2 step 3–4), sub-local display units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallBody {
    /// Body position.
    pub center: [f32; 2],
    /// Width and height (integers in the original).
    pub size: [i32; 2],
    /// Body angle in radians (counter-clockwise).
    pub angle: f32,
    /// The full-rect body of a damaged wall (category RepairableWall).
    pub repairable: bool,
}

impl WallGeometry {
    /// Geometry of a structure instance (§3.1, §3.5). `rotation` is the
    /// instance `Rotation` attribute in degrees as written in the file
    /// (converted and wrapped by [`rotation_from_degrees`]), `scale` the
    /// instance scale.
    pub fn new(
        rect: Rect,
        prefab: &StructurePrefab,
        flipped: [bool; 2],
        rotation: f32,
        scale: f32,
    ) -> Self {
        let size = |i: usize, rect_size: i32, k: f32| {
            if prefab.body_size[i] > 0.0 {
                prefab.body_size[i] * k
            } else {
                rect_size as f32
            }
        };
        // §3.1: decided with the prefab's scale (§17 UNVERIFIED).
        let horizontal = match prefab.is_horizontal {
            Some(h) => h,
            None => match prefab.resize {
                [true, false] => true,
                [false, true] => false,
                _ => size(0, rect.w, prefab.scale) > size(1, rect.h, prefab.scale),
            },
        };
        let body_size = [size(0, rect.w, scale), size(1, rect.h, scale)];
        let rot = rotation_from_degrees(rotation);
        let mut r = deg_to_rad(prefab.body_rotation) + rot;
        let (split_flip, other_flip) = if horizontal {
            (flipped[0], flipped[1])
        } else {
            (flipped[1], flipped[0])
        };
        if horizontal {
            if split_flip {
                r = -PI - r;
            }
            if other_flip {
                r = -r;
            }
        } else {
            if other_flip {
                r = -r;
            }
            if split_flip {
                r = -PI - r;
            }
        }
        let mut offset = prefab.body_offset;
        if rot != 0.0 {
            offset = rotate(offset, -rot);
        }
        if flipped[0] {
            offset[0] = -offset[0];
        }
        if flipped[1] {
            offset[1] = -offset[1];
        }
        Self {
            rect,
            horizontal,
            flipped,
            rotation: rot,
            scale,
            body_size,
            body_offset: offset,
            body_rotation: wrap(r),
        }
    }

    /// Structure position: the rect centre as floats.
    pub fn position(&self) -> [f32; 2] {
        self.rect.center()
    }

    /// Flipped on the split axis.
    fn split_flipped(&self) -> bool {
        if self.horizontal {
            self.flipped[0]
        } else {
            self.flipped[1]
        }
    }

    /// Length of a rect along the wall.
    fn along(&self, r: &Rect) -> i32 {
        if self.horizontal { r.w } else { r.h }
    }

    /// Body offset × scale.
    fn scaled_offset(&self) -> [f32; 2] {
        [
            self.body_offset[0] * self.scale,
            self.body_offset[1] * self.scale,
        ]
    }

    /// Splits the rect into sections (§3.2).
    pub fn split(&self) -> Vec<Rect> {
        let r = self.rect;
        let len = self.along(&r);
        let count = ((len + SECTION_SIZE - 1) / SECTION_SIZE).max(0) as usize;
        let mut out = vec![Rect::default(); count];
        let flipped = self.split_flipped();
        for (k, slot) in out.iter_mut().enumerate() {
            let k32 = k as i32;
            *slot = match (self.horizontal, flipped) {
                (true, false) => {
                    let x = r.x + SECTION_SIZE * k32;
                    Rect {
                        x,
                        y: r.y,
                        w: SECTION_SIZE.min(r.x + r.w - x),
                        h: r.h,
                    }
                }
                (true, true) => {
                    // Laid out from the right; index k counts from the left.
                    let j = count as i32 - 1 - k32;
                    let right = r.x + r.w - SECTION_SIZE * j;
                    let left = r.x.max(right - SECTION_SIZE);
                    Rect {
                        x: left,
                        y: r.y,
                        w: right - left,
                        h: r.h,
                    }
                }
                (false, false) => {
                    let top = r.y - SECTION_SIZE * k32;
                    Rect {
                        x: r.x,
                        y: top,
                        w: r.w,
                        h: SECTION_SIZE.min(top - r.bottom()),
                    }
                }
                (false, true) => {
                    let j = count as i32 - 1 - k32;
                    let bottom = r.bottom() + SECTION_SIZE * j;
                    let top = r.y.min(bottom + SECTION_SIZE);
                    Rect {
                        x: r.x,
                        y: top,
                        w: r.w,
                        h: top - bottom,
                    }
                }
            };
        }
        out
    }

    /// Unit vector from section 0 toward the last section (§3.5).
    pub fn direction(&self) -> [f32; 2] {
        let mut angle = if self.horizontal {
            -self.body_rotation
        } else {
            -FRAC_PI_2 - self.body_rotation
        };
        if self.split_flipped() {
            angle += PI;
        }
        unit(angle)
    }

    /// Centre of a section (§3.5), sub-local.
    pub fn section_position(&self, s: &Rect) -> [f32; 2] {
        if nearly_zero(self.body_rotation) {
            return s.center();
        }
        let r = self.rect;
        let d = if self.horizontal {
            (centre_x(s) - centre_x(&r)) as f32 / r.w as f32 * self.body_size[0]
        } else {
            -((centre_y(s) - centre_y(&r)) as f32) / r.h as f32 * self.body_size[1]
        };
        let dir = self.direction();
        let p = self.position();
        [p[0] + dir[0] * d, p[1] + dir[1] * d]
    }

    /// Index of the section containing a sub-local point (§3.5); `None`
    /// out of range unless `clamp` is set.
    pub fn find_section(&self, sections: &[Rect], p: [f32; 2], clamp: bool) -> Option<usize> {
        if sections.is_empty() {
            return None;
        }
        let dir = self.direction();
        let mut p = p;
        let first = self.along(&sections[0]);
        if first < SECTION_SIZE {
            let shift = (SECTION_SIZE - first) as f32;
            p = [p[0] + dir[0] * shift, p[1] + dir[1] * shift];
        }
        let pos = self.position();
        let half = self.along(&self.rect) as f32 / 2.0;
        let start = [pos[0] - dir[0] * half, pos[1] - dir[1] * half];
        let along = dir[0] * (p[0] - start[0]) + dir[1] * (p[1] - start[1]);
        let index = (along / SECTION_SIZE as f32).floor();
        let last = sections.len() as f32 - 1.0;
        if clamp {
            Some(index.clamp(0.0, last) as usize)
        } else if index >= 0.0 && index <= last {
            Some(index as usize)
        } else {
            None
        }
    }

    /// Converts a sub-local hit point into the wall's unrotated frame
    /// (§4.2 step 2).
    pub fn unrotate_point(&self, p: [f32; 2]) -> [f32; 2] {
        if nearly_zero(self.body_rotation) {
            return p;
        }
        let mut a = self.body_rotation;
        if self.split_flipped() {
            a += PI;
        }
        let c = self.position();
        let q = rotate([p[0] - c[0], p[1] - c[1]], a);
        [q[0] + c[0], q[1] + c[1]]
    }

    /// The offset `d` along the wall and the size along it for a rect of
    /// sections (§6.2, §7.2): `(d, along-size product)`.
    fn along_offset(&self, s: &Rect) -> (f32, f32) {
        let r = self.rect;
        if self.horizontal {
            let mut d = (centre_x(s) - centre_x(&r)) as f32 / r.w as f32 * self.body_size[0];
            if self.flipped[0] {
                d = -d;
            }
            (d, self.body_size[0] * (s.w as f32 / r.w as f32))
        } else {
            let mut d = (centre_y(s) - centre_y(&r)) as f32 / r.h as f32 * self.body_size[1];
            if self.flipped[1] {
                d = -d;
            }
            (d, self.body_size[1] * (s.h as f32 / r.h as f32))
        }
    }

    /// Angle of the rotated placement direction (§6.3 step 1, §7.2).
    fn placement_angle(&self) -> f32 {
        if self.horizontal {
            -self.body_rotation
        } else {
            FRAC_PI_2 - self.body_rotation
        }
    }

    /// The breach gap of a section (§6.2–§6.3).
    pub fn breach_shape(&self, s: &Rect) -> BreachShape {
        let [bw, bh] = self.body_size;
        let o = self.body_offset;
        let k = self.scale;
        let (d, along) = self.along_offset(s);
        let (mut x, mut y, mut w, mut h);
        if self.horizontal {
            w = along as i32;
            x = s.x;
            y = centre_y(s) + (bh / 2.0 + o[1] * k) as i32;
            h = bh as i32;
        } else {
            x = centre_x(s) + (-bw / 2.0 + o[0] * k) as i32;
            w = bw as i32;
            h = along as i32;
            y = s.y;
        }
        let pos = self.position();
        if self.body_rotation.abs() > ROTATED_THRESHOLD {
            let dir = unit(self.placement_angle());
            let off = self.scaled_offset();
            let cx = pos[0] + dir[0] * d + off[0];
            let cy = pos[1] + dir[1] * d + off[1];
            x = (cx - (w / 2) as f32) as i32;
            y = (cy + (h / 2) as f32) as i32;
        }
        x -= GAP_PADDING;
        y += GAP_PADDING;
        w += 2 * GAP_PADDING;
        h += 2 * GAP_PADDING;
        let a = wrap_two_pi(self.rotation - FRAC_PI_4);
        let turned = a % PI < FRAC_PI_2;
        if turned {
            let (w2, h2) = (w / 2, h / 2);
            x = x + w2 - h2;
            y = y - h2 + w2;
            std::mem::swap(&mut w, &mut h);
        }
        let mut horizontal = if turned {
            self.horizontal
        } else {
            !self.horizontal
        };
        let mut diagonal = false;
        if !nearly_zero(self.body_rotation) {
            let sector = wrap_two_pi(self.body_rotation) % FRAC_PI_2;
            if FRAC_PI_6 < sector && sector < FRAC_PI_3 {
                diagonal = true;
                horizontal = ((y - h / 2) as f32) < pos[1];
                if self.flipped[1] {
                    horizontal = !horizontal;
                }
            }
        }
        BreachShape {
            rect: Rect { x, y, w, h },
            horizontal,
            diagonal,
        }
    }

    /// The body of a run of sections (§7.2 step 3).
    fn run_body(&self, run: &Rect, repairable: bool) -> WallBody {
        let (d, along) = self.along_offset(run);
        let along = (along.round_ties_even() as i32).max(1);
        let size = if self.horizontal {
            [along, self.body_size[1] as i32]
        } else {
            [self.body_size[0] as i32, along]
        };
        let pos = self.position();
        let off = self.scaled_offset();
        let (center, angle) = if nearly_zero(self.body_rotation) {
            let p = if self.horizontal {
                [pos[0] + d, pos[1]]
            } else {
                [pos[0], pos[1] + d]
            };
            ([p[0] + off[0], p[1] + off[1]], 0.0)
        } else {
            let dir = unit(self.placement_angle());
            (
                [pos[0] + off[0] + dir[0] * d, pos[1] + off[1] + dir[1] * d],
                -self.body_rotation,
            )
        };
        WallBody {
            center,
            size,
            angle,
            repairable,
        }
    }

    /// Merged rect of a run of sections (§7.2 step 2).
    fn merge(&self, run: &[Rect]) -> Option<Rect> {
        let first = run.first()?;
        let x = run.iter().map(|s| s.x).min()?;
        let y = run.iter().map(|s| s.y).max()?;
        let length: i32 = run.iter().map(|s| self.along(s)).sum();
        Some(if self.horizontal {
            Rect {
                x,
                y,
                w: length,
                h: first.h,
            }
        } else {
            Rect {
                x,
                y,
                w: first.w,
                h: length,
            }
        })
    }

    /// The bodies of a wall for the given hole flags (§7.2 steps 2–4), in
    /// creation order.
    pub fn bodies(&self, sections: &[Rect], holes: &[bool]) -> Vec<WallBody> {
        let mut out = Vec::new();
        let mut run: Vec<Rect> = Vec::new();
        let mut any_hole = false;
        for (i, s) in sections.iter().enumerate() {
            if holes.get(i).copied().unwrap_or(false) {
                any_hole = true;
                if let Some(m) = self.merge(&run) {
                    out.push(self.run_body(&m, false));
                }
                run.clear();
            } else {
                run.push(*s);
            }
        }
        if let Some(m) = self.merge(&run) {
            out.push(self.run_body(&m, false));
        }
        if any_hole || out.is_empty() {
            out.push(self.run_body(&self.rect, true));
        }
        out
    }

    /// The body of the wall without holes: one run covering the whole rect
    /// (§7.2, last paragraph), with the rounded length and truncated
    /// thickness. The interior body of an undamaged wall and the rectangle
    /// its shadows are cast from.
    pub fn whole_body(&self) -> WallBody {
        self.run_body(&self.rect, false)
    }

    /// The wall's fixture on the submarine body (§7.4, `physics.md` §3.3):
    /// centre (the rect's centre in whole pixels + the body offset, which is
    /// not scaled here), the exact float body size, and the angle
    /// `−bodyRotation`.
    pub fn submarine_fixture(&self) -> ([f32; 2], [f32; 2], f32) {
        let r = &self.rect;
        // Matches original behaviour: halves are cut off, and the scale is
        // forgotten.
        let pos = [(r.x + r.w / 2) as f32, (r.y - r.h / 2) as f32];
        let off = self.body_offset;
        (
            [pos[0] + off[0], pos[1] + off[1]],
            self.body_size,
            -self.body_rotation,
        )
    }
}

/// "No physics body" per section (§7.2 step 5): the section overlaps none
/// of the bodies' unrotated boxes (strict overlap).
pub fn sections_without_body(sections: &[Rect], bodies: &[WallBody]) -> Vec<bool> {
    let boxes: Vec<[i32; 4]> = bodies
        .iter()
        .map(|b| {
            let x = (b.center[0] - b.size[0] as f32 / 2.0) as i32;
            let y = (b.center[1] - b.size[1] as f32 / 2.0) as i32;
            [x, y, b.size[0], b.size[1]]
        })
        .collect();
    sections
        .iter()
        .map(|s| {
            let (sx, sy) = (s.x, s.bottom());
            !boxes.iter().any(|[bx, by, bw, bh]| {
                sx < bx + bw && *bx < sx + s.w && sy < by + bh && *by < sy + s.h
            })
        })
        .collect()
}

/// Hole flags from damage values (§7.1: damage ≥ max health).
fn holes(damage: impl Iterator<Item = f32>, max_health: f32) -> Vec<bool> {
    damage.map(|d| d >= max_health).collect()
}

/// The bodies a loaded wall has after construction, in creation order
/// (§7.2). The construction-time rebuild sees no damage, so an undamaged
/// wall gets its single run body whatever its max health; only loaded
/// damage > 0 rebuilds with holes (§10.1 step 4).
pub fn loaded_bodies(e: &MapEntity, s: &Structure, p: &StructurePrefab) -> Vec<WallBody> {
    let geometry = WallGeometry::new(e.rect, p, s.flipped, s.rotation, e.scale);
    let sections = geometry.split();
    let mut damage = vec![0.0f32; sections.len()];
    for &(i, d) in &s.sections {
        if let Some(slot) = usize::try_from(i).ok().and_then(|i| damage.get_mut(i)) {
            *slot = d;
        }
    }
    if !damage.iter().any(|d| *d > 0.0) {
        return geometry.bodies(&sections, &[]);
    }
    let holes = holes(damage.into_iter(), s.max_health);
    geometry.bodies(&sections, &holes)
}

// ---------------------------------------------------------------------------
// ECS state
// ---------------------------------------------------------------------------

/// One wall section (§3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct WallSection {
    /// Section rect (sub-local).
    pub rect: Rect,
    /// Damage, `0 ≤ damage ≤ max health` after any `SetDamage`; loaded raw.
    pub damage: f32,
    /// The section's breach gap.
    pub gap: Option<Entity>,
    /// Overlaps none of the wall's bodies: ignores `SetDamage` (§7.2 step 5).
    pub no_body: bool,
}

/// Damage state of a structure whose prefab has a body (§2–§3).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct WallState {
    /// Game id of the structure.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Fixed geometry.
    pub geometry: WallGeometry,
    /// Has a body: prefab body, no `DisableCollision`, not disabled (§2).
    pub has_body: bool,
    /// A platform (never damaged).
    pub platform: bool,
    /// `CastShadow`; what casts none (glass) can be seen through.
    pub casts_shadow: bool,
    /// `MaxHealth`.
    pub max_health: f32,
    /// Prefab `minhealth`.
    pub min_health: f32,
    /// `Indestructible`.
    pub indestructible: bool,
    /// Meant to be broken even in an outpost, like the ice in a mine.
    pub expendable: bool,
    /// Sections in index order.
    pub sections: Vec<WallSection>,
    /// Any section damage > 0; refreshed only by `SetDamage` (§3.3).
    pub has_damage: bool,
    /// Has an AI target (§9).
    pub ai_target: bool,
    /// The AI target's sight range (§9).
    pub ai_sight: f32,
    /// The prefab says `noaitarget` (`ai-enemy.md` §7.1 step 8).
    pub no_ai_target: bool,
    /// Real-world crush depth (m, `CrushDepth`, with upgrades; depth
    /// damage §4.5).
    pub crush_depth: f32,
}

impl WallState {
    /// State of a loaded structure (§10.1); `None` without a prefab body.
    pub fn from_record(
        e: &MapEntity,
        s: &Structure,
        p: &StructurePrefab,
        sub: usize,
        wreck: bool,
    ) -> Option<Self> {
        if !p.body {
            return None;
        }
        let geometry = WallGeometry::new(e.rect, p, s.flipped, s.rotation, e.scale);
        let has_body = !s.disable_collision && !e.disabled;
        let rects = if has_body {
            geometry.split()
        } else {
            vec![e.rect]
        };
        let mut sections: Vec<WallSection> = rects
            .iter()
            .map(|r| WallSection {
                rect: *r,
                damage: 0.0,
                gap: None,
                no_body: false,
            })
            .collect();
        for &(i, d) in &s.sections {
            match usize::try_from(i).ok().and_then(|i| sections.get_mut(i)) {
                Some(section) => section.damage = d,
                None => tracing::error!(
                    "structure {}: section damage index out of bounds ({i})",
                    e.id.0
                ),
            }
        }
        let mut state = Self {
            id: e.id,
            sub,
            geometry,
            has_body,
            platform: p.platform,
            casts_shadow: s.cast_shadow,
            max_health: s.max_health,
            min_health: p.min_health,
            indestructible: s.indestructible,
            expendable: !p.indestructible_in_outposts,
            sections,
            has_damage: false,
            ai_target: has_body
                && !wreck
                && !p.no_ai_target
                && p.tags.iter().any(|t| t.eq_ignore_ascii_case("wall")),
            ai_sight: AI_SIGHT_MIN,
            no_ai_target: p.no_ai_target,
            crush_depth: s.crush_depth,
        };
        if has_body {
            let bodies = state.current_bodies();
            state.set_no_body(&bodies);
        }
        Some(state)
    }

    /// Leak threshold `maxHealth × 0.1`.
    fn leak_threshold(&self) -> f32 {
        self.max_health * LEAK_THRESHOLD
    }

    /// Section `i` is leaking (§3.3).
    pub fn is_leaking(&self, i: usize) -> bool {
        self.sections
            .get(i)
            .is_some_and(|s| s.damage >= self.leak_threshold())
    }

    /// Section `i` is a hole (§3.3).
    pub fn is_hole(&self, i: usize) -> bool {
        self.sections
            .get(i)
            .is_some_and(|s| s.damage >= self.max_health)
    }

    /// Every section is a hole (§3.3).
    pub fn all_holes(&self) -> bool {
        (0..self.sections.len()).all(|i| self.is_hole(i))
    }

    /// Damage ÷ max health of section `i` (0 when max health ≤ 0).
    pub fn damage_ratio(&self, i: usize) -> f32 {
        let d = self.sections.get(i).map_or(0.0, |s| s.damage);
        if self.max_health > 0.0 {
            d / self.max_health
        } else {
            0.0
        }
    }

    /// The section at a sub-local point (§3.5), if the point is on one.
    pub fn section_at(&self, p: [f32; 2]) -> Option<usize> {
        let rects: Vec<Rect> = self.sections.iter().map(|s| s.rect).collect();
        self.geometry.find_section(&rects, p, false)
    }

    /// Bodies for the current damage (§7.2).
    pub fn current_bodies(&self) -> Vec<WallBody> {
        let rects: Vec<Rect> = self.sections.iter().map(|s| s.rect).collect();
        let holes = holes(self.sections.iter().map(|s| s.damage), self.max_health);
        self.geometry.bodies(&rects, &holes)
    }

    fn set_no_body(&mut self, bodies: &[WallBody]) {
        let rects: Vec<Rect> = self.sections.iter().map(|s| s.rect).collect();
        for (s, flag) in self
            .sections
            .iter_mut()
            .zip(sections_without_body(&rects, bodies))
        {
            s.no_body = flag;
        }
    }
}

/// Marks a breach gap and remembers its wall ("connected wall", §6.4).
/// Breach gaps keep the id they took and freed at once as their
/// [`super::GameId`]; it is not in the id index (never looked up).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreachGap {
    /// The wall entity.
    pub wall: Entity,
    /// Section index.
    pub section: usize,
}

/// Switches that the game session decides (§2, §5).
#[derive(Resource, Debug, Clone, Default)]
pub struct WallConfig {
    /// God mode per submarine index (blocks attacks and every `SetDamage`).
    pub god_mode: Vec<bool>,
    /// An editor screen: no breach gaps (§5 step 7).
    pub editor: bool,
}

impl WallConfig {
    fn god_mode(&self, sub: usize) -> bool {
        self.god_mode.get(sub).copied().unwrap_or(false)
    }
}

/// The entity id registry of the session (breach gaps take an id and free
/// it at once, `submarine-format.md` §4.4).
#[derive(Resource, Debug, Clone, Default)]
pub struct Ids(pub EntityIds);

/// Next global creation index (gap overlap ties, `hull-water.md` §4.7).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct NextCreation(pub u32);

/// The breach effect of §6.7 as a request for the explosion system.
#[derive(Debug, Clone, PartialEq)]
pub struct BreachEffect {
    /// Game id of the wall (also the explosion's ignored cover).
    pub structure: EntityId,
    /// Section index.
    pub section: usize,
    /// World position of the gap (rect centre).
    pub position: [f32; 2],
    /// The gap's open amount.
    pub open: f32,
    /// Strength after the nearby-gap reduction (damage multiplier).
    pub strength: f32,
    /// Explosion and camera-shake range: 500 × open.
    pub range: f32,
    /// Stun: `clamp(strength, 0.5, 1)`.
    pub stun: f32,
    /// The attacker, credited by the explosion.
    pub attacker: Option<EntityId>,
    /// Angle of a `walldamageprojectile` to spawn and fire, when the attack
    /// asked for wall damage projectiles and the gap links a hull.
    pub projectile_angle: Option<f32>,
    /// The gap's rectangle in the world: left, top, width, height.
    pub rect: [f32; 4],
    /// The first linked hull and the unit vector along the gap's normal
    /// towards it (particles fly there); `None`: no hull, no particles.
    pub inward: Option<(EntityId, [f32; 2])>,
}

/// A section that took damage, for the client's particles (§12).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StruckSection {
    /// Structure prefab (its `damageparticle`).
    pub prefab: usize,
    /// World position of the section.
    pub position: [f32; 2],
    /// Width and height of the section.
    pub size: [f32; 2],
    /// Body rotation (rad).
    pub rotation: f32,
    /// Damage the section took of this hit.
    pub damage: f32,
}

/// Effects the simulation records for other systems (§5, §6.7, §8).
#[derive(Debug, Clone, PartialEq)]
pub enum WallEvent {
    /// §5 step 6: the server queues a structure state event (§11).
    NetworkState {
        /// Game id of the wall.
        structure: EntityId,
    },
    /// §5 step 9: missions, health listeners, AI reaction, karma and the
    /// repair skill gain (`−diff × 0.1` for the attacker when `diff < 0`).
    DamageChanged {
        /// Game id of the wall.
        structure: EntityId,
        /// Section index.
        section: usize,
        /// New − old damage.
        diff: f32,
        /// The attacker.
        attacker: Option<EntityId>,
    },
    /// §5 step 7 server log: a breach gap appeared with no other section
    /// leaking (only with an attacker).
    Breached {
        /// Game id of the wall.
        structure: EntityId,
        /// Room-to-room ("Inner wall"), else "Outer wall".
        inner: bool,
        /// The attacker.
        attacker: EntityId,
    },
    /// §5 step 7 server log: a breach gap was repaired away with no other
    /// section leaking (only with an attacker).
    Repaired {
        /// Game id of the wall.
        structure: EntityId,
        /// Room-to-room ("Inner wall"), else "Outer wall".
        inner: bool,
        /// The attacker.
        attacker: EntityId,
    },
    /// §6.7: a breach whose blast has run; its sound and particles.
    Breach(BreachEffect),
    /// §4.1 step 4: a section was struck; its particles.
    Struck(StruckSection),
    /// §4.2 step 4: the sound of an attack that damaged a wall.
    AttackSound {
        /// Game id of the wall.
        structure: EntityId,
        /// Structure prefab (its `damagesound` wins).
        prefab: usize,
        /// The attack's structure sound type.
        kind: String,
        /// Damage of the last section hit.
        damage: f32,
        /// The hit point (world px).
        position: [f32; 2],
    },
    /// §12: a heavy body ran into a wall; its sound.
    Thud {
        /// Game id of the wall.
        structure: EntityId,
        /// Speed × mass × 0.1.
        impact: f32,
        /// The section hit (world px).
        position: [f32; 2],
    },
}

/// Struck sections and sounds nobody fetched are dropped beyond this many
/// (headless runs).
const MAX_CLIENT_EVENTS: usize = 4096;

/// Records something only the client shows.
fn client_event(world: &mut EcsWorld, e: WallEvent) {
    let mut events = world.resource_mut::<WallEvents>();
    if events.0.len() < MAX_CLIENT_EVENTS {
        events.0.push(e);
    }
}

/// Outbox of [`WallEvent`]s, drained by the caller.
#[derive(Resource, Debug, Clone, Default)]
pub struct WallEvents(pub Vec<WallEvent>);

/// Flags of the direct form (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageFlags {
    /// Queue a network event when the damage changes (server).
    pub create_network_event: bool,
    /// The call applies a network update (lets indestructible walls change).
    pub is_network_event: bool,
    /// Allow the breach effect.
    pub create_explosion_effect: bool,
    /// The attack creates wall damage projectiles.
    pub create_wall_damage_projectiles: bool,
}

impl Default for DamageFlags {
    fn default() -> Self {
        Self {
            create_network_event: true,
            is_network_event: true,
            create_explosion_effect: true,
            create_wall_damage_projectiles: false,
        }
    }
}

/// An attack against a structure (§4.2), already multiplied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallAttack {
    /// Structure damage (`structuredamage` × multiplier, × dt if it lasts).
    pub structure_damage: f32,
    /// Damage range (`damagerange` × range multiplier).
    pub damage_range: f32,
    /// The attack creates wall damage projectiles.
    pub create_wall_damage_projectiles: bool,
}

/// Options of ranged structure damage (§4.4).
#[derive(Debug, Clone, PartialEq)]
pub struct RangedDamage {
    /// World position of the centre.
    pub position: [f32; 2],
    /// Range.
    pub range: f32,
    /// Damage at the centre.
    pub damage: f32,
    /// The attacker.
    pub attacker: Option<EntityId>,
    /// Submarine indices whose walls are skipped.
    pub ignored_subs: Vec<usize>,
    /// Linear falloff with distance (else full damage within range).
    pub distance_falloff: bool,
    /// Create wall damage projectiles.
    pub create_projectiles: bool,
    /// Struck sections throw particles.
    pub emit_particles: bool,
}

impl RangedDamage {
    /// Ranged damage with falloff, no attacker and no ignored subs.
    pub fn new(position: [f32; 2], range: f32, damage: f32) -> Self {
        Self {
            position,
            range,
            damage,
            attacker: None,
            ignored_subs: Vec::new(),
            distance_falloff: true,
            create_projectiles: false,
            emit_particles: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Rules on the ECS world
// ---------------------------------------------------------------------------

fn sub_origin(world: &EcsWorld, sub: usize) -> [f32; 2] {
    world
        .resource::<SubFrames>()
        .world
        .get(sub)
        .copied()
        .unwrap_or([0.0; 2])
}

fn gap_world_position(world: &EcsWorld, gap: &GapState) -> [f32; 2] {
    let o = sub_origin(world, gap.sub);
    let c = gap.rect.center();
    [c[0] + o[0], c[1] + o[1]]
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Creates the breach gap of a section (§6.4) and links it.
fn create_breach_gap(world: &mut EcsWorld, wall: Entity, i: usize) -> Option<Entity> {
    let (sub, shape) = {
        let w = world.get::<WallState>(wall)?;
        let s = w.sections.get(i)?;
        (w.sub, w.geometry.breach_shape(&s.rect))
    };
    // The id is taken and freed at once: it is never looked up, but the
    // gap keeps it (snapshots and the client's particles list it); then the
    // glow phase is drawn.
    let (id, glow_phase) = water::runtime_gap_identity(world);
    let creation = {
        let mut next = world.resource_mut::<NextCreation>();
        let c = next.0;
        next.0 += 1;
        c
    };
    let mut gap = GapState::from_record(
        &Gap {
            horizontal: shape.horizontal,
            open: 1.0,
        },
        &shape.rect,
        sub,
        false,
        creation,
    );
    gap.glow_phase = glow_phase;
    let mut spawned = world.spawn((
        SubIndex(sub),
        LocalRect(shape.rect),
        gap,
        BreachGap { wall, section: i },
    ));
    if let Some(id) = id {
        spawned.insert(super::GameId(id));
    }
    let e = spawned.id();
    world.resource_mut::<EntityOrder>().gaps.push(e);
    water::link_gap(world, e);
    Some(e)
}

/// §6.7 step 1–3: the breach effect request, or `None` when nearby open
/// gaps cancel it.
fn breach_effect(
    world: &EcsWorld,
    gap_e: Entity,
    structure: EntityId,
    section: usize,
    attacker: Option<EntityId>,
    projectiles: bool,
) -> Option<BreachEffect> {
    let gap = world.get::<GapState>(gap_e)?;
    let open = gap.open_value();
    let position = gap_world_position(world, gap);
    let mut strength = open;
    let first = gap.links.first().copied();
    if let Some(hull) = first.and_then(|h| world.get::<HullState>(h)) {
        for &o in &hull.gaps {
            if o == gap_e {
                continue;
            }
            let Some(other) = world.get::<GapState>(o) else {
                continue;
            };
            if other.is_room_to_room() || other.open_value() < BREACH_TRIGGER {
                continue;
            }
            let d = distance(gap_world_position(world, other), position);
            strength -= (BREACH_RANGE - d).max(0.0) / BREACH_RANGE;
            if strength <= 0.0 {
                return None;
            }
        }
    }
    // The angle and the unit vector towards the hull along the gap's normal.
    let towards = first.and_then(|h| {
        let hull = world.get::<HullState>(h)?;
        let o = sub_origin(world, hull.sub);
        let c = hull.rect.center();
        let hull_pos = [c[0] + o[0], c[1] + o[1]];
        let id = world.get::<super::GameId>(h)?.0;
        Some(match gap.horizontal {
            true if hull_pos[0] < position[0] => (id, PI, [-1.0, 0.0]),
            true => (id, 0.0, [1.0, 0.0]),
            false if hull_pos[1] < position[1] => (id, -FRAC_PI_2, [0.0, -1.0]),
            false => (id, FRAC_PI_2, [0.0, 1.0]),
        })
    });
    let origin = sub_origin(world, gap.sub);
    Some(BreachEffect {
        structure,
        section,
        position,
        open,
        strength,
        range: BREACH_RANGE * open,
        stun: clamp(strength, 0.5, 1.0),
        attacker,
        projectile_angle: towards.filter(|_| projectiles).map(|(_, a, _)| a),
        rect: [
            gap.rect.x as f32 + origin[0],
            gap.rect.y as f32 + origin[1],
            gap.rect.w as f32,
            gap.rect.h as f32,
        ],
        inward: towards.map(|(id, _, v)| (id, v)),
    })
}

/// The blast of a breach (§6.7 steps 2–3) and the fragment it fires into
/// the room.
fn breach(world: &mut EcsWorld, effect: &BreachEffect) {
    let affliction = world
        .get_resource::<AfflictionRegistry>()
        .is_none_or(|r| r.0.index("lacerations").is_some());
    let affliction = if affliction {
        "lacerations"
    } else {
        "internaldamage"
    };
    let xml = format!(
        concat!(
            r#"<Explosion range="{range}" force="{force}" showeffects="false" "#,
            r#"stun="{stun}" severlimbsprobability="1" onlyinside="true" "#,
            r#"distancefalloff="false" playdamagesounds="true" "#,
            r#"camerashake="{shake}" camerashakerange="{range}">"#,
            r#"<Affliction identifier="{affliction}" strength="{strength}" "#,
            r#"probability="1" dividebylimbcount="false"/></Explosion>"#
        ),
        range = effect.range,
        force = BREACH_FORCE,
        stun = effect.stun,
        shake = BREACH_CAMERA_SHAKE,
        affliction = affliction,
        strength = BREACH_AFFLICTION,
    );
    let Ok(doc) = abyssal_xml::Document::parse(&xml) else {
        return;
    };
    let mut errors = Vec::new();
    let def = ExplosionDef::parse(&doc.root, &mut errors);
    let attacker = effect
        .attacker
        .and_then(|a| world.resource::<EntityIndex>().get(a));
    // A monster does not hurt itself with the hole it makes.
    let ignored_character = attacker.filter(|&a| {
        world
            .get::<super::characters::Character>(a)
            .is_some_and(|c| !c.species.eq_ignore_ascii_case("human"))
    });
    super::weapons::explosion::explode(
        world,
        &super::weapons::explosion::Explosion {
            def: &def,
            effects: &[],
            position: effect.position,
            source: None,
            attacker,
            ignored_cover: Some(effect.structure),
            ignored_subs: &[],
            ignored_character,
        },
    );
    if let Some(angle) = effect.projectile_angle {
        super::weapons::spawn::queue_wall_fragment(world, effect.position, angle);
    }
}

/// Rebuilds the wall's bodies for its current damage (§7.2).
fn rebuild_bodies(world: &mut EcsWorld, wall: Entity) {
    let Some((id, sub, platform, bodies)) = world
        .get::<WallState>(wall)
        .map(|w| (w.id, w.sub, w.platform, w.current_bodies()))
    else {
        return;
    };
    world
        .resource_mut::<Physics>()
        .0
        .rebuild_wall_bodies(id, sub, platform, &bodies);
    if let Some(mut w) = world.get_mut::<WallState>(wall) {
        w.set_no_body(&bodies);
    }
}

/// The `SetDamage` rule (§5).
pub fn set_damage(
    world: &mut EcsWorld,
    wall: Entity,
    i: usize,
    damage: f32,
    attacker: Option<EntityId>,
    flags: DamageFlags,
) {
    let editor = world.resource::<WallConfig>().editor;
    let (id, max_health, stored, gap, other_leaking, threshold) = {
        let Some(w) = world.get::<WallState>(wall) else {
            return;
        };
        // Step 1.
        if world.resource::<WallConfig>().god_mode(w.sub)
            || (w.indestructible && !flags.is_network_event)
        {
            return;
        }
        // Steps 2–3.
        if !w.has_body || !damage.is_finite() {
            return;
        }
        // Step 5 (an out-of-range index is never passed by vanilla callers).
        let Some(section) = w.sections.get(i) else {
            return;
        };
        if section.no_body {
            return;
        }
        let other_leaking = (0..w.sections.len()).any(|k| k != i && w.is_leaking(k));
        (
            w.id,
            w.max_health,
            section.damage,
            section.gap,
            other_leaking,
            w.leak_threshold(),
        )
    };
    // Step 4.
    let max_damage = max_health - world.get::<WallState>(wall).map_or(0.0, |w| w.min_health);
    let d = clamp(damage, 0.0, max_damage);
    // Step 6.
    if flags.create_network_event && d != stored {
        world
            .resource_mut::<WallEvents>()
            .0
            .push(WallEvent::NetworkState { structure: id });
    }
    if d > stored
        && let Some(sub) = world.get::<WallState>(wall).map(|w| w.sub)
    {
        crate::sim::ship_command::wall_damaged(world, sub, d - stored, attacker);
        let offender = attacker
            .and_then(|a| world.get_resource::<EntityIndex>()?.get(a))
            .filter(|_| world.get::<WallState>(wall).is_some_and(|w| !w.expendable));
        if let Some(offender) = offender {
            crate::sim::ai::vandalism::report(
                world,
                crate::sim::ai::vandalism::StructureHit {
                    sub,
                    wall: true,
                    damage: d - stored,
                    offender,
                },
            );
        }
    }
    // Step 7.
    let mut new_gap = gap;
    if d < threshold {
        if let Some(g) = gap {
            if let Some(attacker) = attacker
                && !other_leaking
            {
                let inner = world
                    .get::<GapState>(g)
                    .is_some_and(GapState::is_room_to_room);
                world
                    .resource_mut::<WallEvents>()
                    .0
                    .push(WallEvent::Repaired {
                        structure: id,
                        inner,
                        attacker,
                    });
            }
            if let Some(mut state) = world.get_mut::<GapState>(g) {
                state.set_open(0.0);
            }
            water::remove_gap(world, g);
            new_gap = None;
        }
    } else if !editor {
        let previous = gap
            .and_then(|g| world.get::<GapState>(g))
            .map_or(0.0, |s| s.open);
        let g = match gap {
            Some(g) => Some(g),
            None => {
                let created = create_breach_gap(world, wall, i);
                if let (Some(g), Some(attacker)) = (created, attacker)
                    && !other_leaking
                {
                    let inner = world
                        .get::<GapState>(g)
                        .is_some_and(GapState::is_room_to_room);
                    world
                        .resource_mut::<WallEvents>()
                        .0
                        .push(WallEvent::Breached {
                            structure: id,
                            inner,
                            attacker,
                        });
                }
                created
            }
        };
        new_gap = g;
        if let Some(g) = g {
            let ratio = if max_health > 0.0 {
                d / max_health
            } else {
                0.0
            };
            let open = open_from_ratio(ratio);
            let room_to_room = match world.get_mut::<GapState>(g) {
                Some(mut state) => {
                    state.set_open(open);
                    state.is_room_to_room()
                }
                None => true,
            };
            if open - previous > BREACH_TRIGGER
                && flags.create_explosion_effect
                && !room_to_room
                && let Some(effect) = breach_effect(
                    world,
                    g,
                    id,
                    i,
                    attacker,
                    flags.create_wall_damage_projectiles,
                )
            {
                breach(world, &effect);
                world
                    .resource_mut::<WallEvents>()
                    .0
                    .push(WallEvent::Breach(effect));
            }
        }
    }
    // Step 8.
    let diff = d - stored;
    let was_hole = stored >= max_health;
    let is_hole = {
        let Some(mut w) = world.get_mut::<WallState>(wall) else {
            return;
        };
        if let Some(section) = w.sections.get_mut(i) {
            section.damage = clamp(d, 0.0, max_health);
            section.gap = new_gap;
        }
        w.has_damage = w.sections.iter().any(|s| s.damage > 0.0);
        w.is_hole(i)
    };
    // Step 9.
    if diff != 0.0 {
        world
            .resource_mut::<WallEvents>()
            .0
            .push(WallEvent::DamageChanged {
                structure: id,
                section: i,
                diff,
                attacker,
            });
        // Mending teaches (`character-info.md` §4.6).
        if diff < 0.0
            && let Some(mender) = attacker.and_then(|a| world.resource::<EntityIndex>().get(a))
        {
            use super::info::skills;
            let gain = skills::site_gain(world, GainKind::RepairedStructureDamage);
            skills::apply_skill_gain(world, mender, "mechanical", -diff * gain, DEFAULT_MAX_GAIN);
        }
        if let Some(by) = attacker.and_then(|a| world.resource::<EntityIndex>().get(a)) {
            super::net::deeds::wall(world, wall, by, diff);
        }
        // Health listeners (`misc-item-components.md` §4.4).
        super::misc_items::inherit::wall_health_changed(world, wall);
    }
    // Step 10.
    if was_hole != is_hole {
        rebuild_bodies(world, wall);
    }
}

/// The per-section form of `AddDamage` (§4.1), as single player or the
/// server runs it, with the particles of the damage.
pub fn add_damage(
    world: &mut EcsWorld,
    wall: Entity,
    i: usize,
    amount: f32,
    attacker: Option<EntityId>,
    create_wall_damage_projectiles: bool,
) {
    strike(
        world,
        wall,
        i,
        amount,
        attacker,
        create_wall_damage_projectiles,
        true,
    );
}

/// Records the particles of a section that just took `damage`.
fn emit_struck(world: &mut EcsWorld, wall: Entity, i: usize, damage: f32) {
    let Some(prefab) = world.get::<StructureRef>(wall).map(|s| s.prefab) else {
        return;
    };
    let struck = {
        let Some(w) = world.get::<WallState>(wall) else {
            return;
        };
        let Some(s) = w.sections.get(i) else {
            return;
        };
        let o = sub_origin(world, w.sub);
        let p = w.geometry.section_position(&s.rect);
        StruckSection {
            prefab,
            position: [p[0] + o[0], p[1] + o[1]],
            size: [s.rect.w as f32, s.rect.h as f32],
            rotation: w.geometry.body_rotation,
            damage,
        }
    };
    client_event(world, WallEvent::Struck(struck));
}

/// Damages one section; `particles`: the hit shows.
fn strike(
    world: &mut EcsWorld,
    wall: Entity,
    i: usize,
    amount: f32,
    attacker: Option<EntityId>,
    create_wall_damage_projectiles: bool,
    particles: bool,
) {
    let current = {
        let Some(w) = world.get::<WallState>(wall) else {
            return;
        };
        if !w.has_body || w.platform || w.indestructible {
            return;
        }
        let Some(s) = w.sections.get(i) else {
            return;
        };
        s.damage
    };
    set_damage(
        world,
        wall,
        i,
        current + amount,
        attacker,
        DamageFlags {
            create_wall_damage_projectiles,
            ..DamageFlags::default()
        },
    );
    if particles && amount > 0.0 {
        let now = world
            .get::<WallState>(wall)
            .and_then(|w| w.sections.get(i))
            .map_or(current, |s| s.damage);
        emit_struck(world, wall, i, (now - current).min(amount));
    }
}

/// The attack form of `AddDamage` (§4.2); returns the amount applied to
/// the last intersecting section (0 if none).
pub fn attack(
    world: &mut EcsWorld,
    wall: Entity,
    world_point: [f32; 2],
    attack: &WallAttack,
    attacker: Option<EntityId>,
) -> f32 {
    let hits: Vec<usize> = {
        let Some(w) = world.get::<WallState>(wall) else {
            return 0.0;
        };
        if world.resource::<WallConfig>().god_mode(w.sub)
            || !w.has_body
            || w.platform
            || w.indestructible
        {
            return 0.0;
        }
        let o = sub_origin(world, w.sub);
        let p = w
            .geometry
            .unrotate_point([world_point[0] - o[0], world_point[1] - o[1]]);
        w.sections
            .iter()
            .enumerate()
            .filter(|(_, s)| circle_hits_rect(p, attack.damage_range, &s.rect))
            .map(|(i, _)| i)
            .collect()
    };
    let mut last = 0.0;
    for i in hits {
        add_damage(
            world,
            wall,
            i,
            attack.structure_damage,
            attacker,
            attack.create_wall_damage_projectiles,
        );
        last = attack.structure_damage;
    }
    last
}

/// World position of the section of `wall` a body at `at` (solver space)
/// ran into (§12, impact sound); `None` for platforms and where the wall
/// has no section.
pub(crate) fn blow_position(world: &EcsWorld, wall: Entity, at: Vec2) -> Option<[f32; 2]> {
    let w = world.get::<WallState>(wall)?;
    if w.platform {
        return None;
    }
    let hidden = world.resource::<Physics>().0.hidden_position(w.sub)?;
    let local = [
        at.x * SIM_TO_DISPLAY - hidden[0],
        at.y * SIM_TO_DISPLAY - hidden[1],
    ];
    let section = w.sections.get(w.section_at(local)?)?;
    let p = w.geometry.section_position(&section.rect);
    let o = sub_origin(world, w.sub);
    Some([p[0] + o[0], p[1] + o[1]])
}

/// A heavy body ran into a wall (§12, impact sound).
pub(crate) fn thud(world: &mut EcsWorld, structure: EntityId, impact: f32, position: [f32; 2]) {
    let event = WallEvent::Thud {
        structure,
        impact,
        position,
    };
    client_event(world, event);
}

/// The sound of an attack that damaged a wall (§4.2 step 4).
pub(crate) fn attack_sound(
    world: &mut EcsWorld,
    wall: Entity,
    kind: &str,
    damage: f32,
    position: [f32; 2],
) {
    let (Some(structure), Some(prefab)) = (
        world.get::<WallState>(wall).map(|w| w.id),
        world.get::<StructureRef>(wall).map(|s| s.prefab),
    ) else {
        return;
    };
    let sound = WallEvent::AttackSound {
        structure,
        prefab,
        kind: kind.to_owned(),
        damage,
        position,
    };
    client_event(world, sound);
}

/// Ranged structure damage (§4.4) over the wall list; returns the damage
/// dealt per structure (indestructible walls included).
pub fn ranged_damage(world: &mut EcsWorld, r: &RangedDamage) -> Vec<(EntityId, f32)> {
    let walls = world.resource::<EntityOrder>().structures.clone();
    let mut totals = Vec::new();
    for e in walls {
        let targets: Vec<(usize, f32)> = {
            let Some(w) = world.get::<WallState>(e) else {
                continue;
            };
            if r.ignored_subs.contains(&w.sub) || !w.has_body || w.platform {
                continue;
            }
            let o = sub_origin(world, w.sub);
            let p = w.geometry.position();
            if distance([p[0] + o[0], p[1] + o[1]], r.position) >= r.range * 3.0 {
                continue;
            }
            w.sections
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let sp = w.geometry.section_position(&s.rect);
                    let factor = if r.distance_falloff {
                        1.0 - distance([sp[0] + o[0], sp[1] + o[1]], r.position) / r.range
                    } else {
                        1.0
                    };
                    (factor > 0.0).then_some((i, r.damage * factor))
                })
                .collect()
        };
        if targets.is_empty() {
            continue;
        }
        let Some(id) = world.get::<WallState>(e).map(|w| w.id) else {
            continue;
        };
        let mut total = 0.0;
        for (i, amount) in targets {
            strike(
                world,
                e,
                i,
                amount,
                r.attacker,
                r.create_projectiles,
                r.emit_particles,
            );
            total += amount;
        }
        totals.push((id, total));
    }
    totals
}

/// The map-loaded pass (§10.3): `SetDamage(i, stored)` for every section
/// of every wall in entity order, without network events or breach
/// effects. Creates the breach gaps of loaded damage.
pub fn map_loaded(world: &mut EcsWorld) {
    let walls = world.resource::<EntityOrder>().structures.clone();
    for e in walls {
        let damage: Vec<f32> = match world.get::<WallState>(e) {
            Some(w) => w.sections.iter().map(|s| s.damage).collect(),
            None => continue,
        };
        for (i, d) in damage.into_iter().enumerate() {
            set_damage(
                world,
                e,
                i,
                d,
                None,
                DamageFlags {
                    create_network_event: false,
                    create_explosion_effect: false,
                    ..DamageFlags::default()
                },
            );
        }
    }
}

/// Adds the structure update (§9) to the tick schedule.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update_structures.in_set(TickSet::Structures));
}

/// §9: walls refresh their AI target's sight range from their submarine's
/// speed, in list order.
fn update_structures(
    order: Res<EntityOrder>,
    physics: Res<Physics>,
    mut walls: Query<&mut WallState>,
) {
    for &e in &order.structures {
        let Ok(mut w) = walls.get_mut(e) else {
            continue;
        };
        if !w.ai_target {
            continue;
        }
        let speed = physics
            .0
            .submarine_body(w.sub)
            .and_then(|b| physics.0.solver().body(b))
            .map_or(0.0, |b| b.linear_velocity().length());
        w.ai_sight = lerp(AI_SIGHT_MIN, AI_SIGHT_MAX, speed / 10.0);
    }
}

/// Damage ratios of one damaged wall, for drawing (§7.5).
#[derive(Debug, Clone, PartialEq)]
pub struct WallSnapshot {
    /// Game id of the structure.
    pub id: EntityId,
    /// `(section index, damage ÷ max health)` of every damaged section.
    pub sections: Vec<(usize, f32)>,
}

/// Walls with damage, in wall-list order.
pub(super) fn snapshot(world: &EcsWorld) -> Vec<WallSnapshot> {
    world
        .resource::<EntityOrder>()
        .structures
        .iter()
        .filter_map(|&e| {
            let w = world.get::<WallState>(e)?;
            if !w.has_damage {
                return None;
            }
            let sections = (0..w.sections.len())
                .filter(|&i| w.sections[i].damage > 0.0)
                .map(|i| (i, w.damage_ratio(i)))
                .collect();
            Some(WallSnapshot { id: w.id, sections })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Public API on the simulation (callers, §4.5)
// ---------------------------------------------------------------------------

impl Simulation {
    fn wall_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world.resource::<EntityIndex>().get(id)?;
        self.world.get::<WallState>(e).is_some().then_some(e)
    }

    /// The damage state of a wall.
    pub fn wall(&self, id: EntityId) -> Option<&WallState> {
        self.world.get::<WallState>(self.wall_entity(id)?)
    }

    /// Per-section `AddDamage` (§4.1); negative amounts repair. Returns
    /// false for unknown walls.
    pub fn damage_wall_section(
        &mut self,
        id: EntityId,
        section: usize,
        amount: f32,
        attacker: Option<EntityId>,
    ) -> bool {
        let Some(e) = self.wall_entity(id) else {
            return false;
        };
        add_damage(&mut self.world, e, section, amount, attacker, false);
        true
    }

    /// `SetDamage` with explicit flags (§4.3; campaign and shuttle repairs
    /// pass no network event and no explosion). Returns false for unknown
    /// walls.
    pub fn set_wall_damage(
        &mut self,
        id: EntityId,
        section: usize,
        damage: f32,
        attacker: Option<EntityId>,
        flags: DamageFlags,
    ) -> bool {
        let Some(e) = self.wall_entity(id) else {
            return false;
        };
        set_damage(&mut self.world, e, section, damage, attacker, flags);
        true
    }

    /// The attack form (§4.2) at a world point; returns the amount of the
    /// last intersecting section.
    pub fn attack_wall(
        &mut self,
        id: EntityId,
        world_point: [f32; 2],
        attack: &WallAttack,
        attacker: Option<EntityId>,
    ) -> f32 {
        match self.wall_entity(id) {
            Some(e) => self::attack(&mut self.world, e, world_point, attack, attacker),
            None => 0.0,
        }
    }

    /// Ranged structure damage in a circle (§4.4: explosions, impacts,
    /// depth damage); returns the damage dealt per structure.
    pub fn damage_walls_in_range(&mut self, damage: &RangedDamage) -> Vec<(EntityId, f32)> {
        ranged_damage(&mut self.world, damage)
    }

    /// A repair tool hitting a wall at a world point (§4.5): §4.1 with
    /// `−fix_amount` on the picked section (unclamped lookup) and the same
    /// amount without attacker on the neighbours the rule selects. Returns
    /// the section hit, if any.
    pub fn repair_wall_at(
        &mut self,
        id: EntityId,
        world_point: [f32; 2],
        fix_amount: f32,
        attacker: Option<EntityId>,
    ) -> Option<usize> {
        let e = self.wall_entity(id)?;
        let (target, neighbours) = {
            let w = self.world.get::<WallState>(e)?;
            if w.platform {
                return None;
            }
            let o = sub_origin(&self.world, w.sub);
            let rects: Vec<Rect> = w.sections.iter().map(|s| s.rect).collect();
            let p = [world_point[0] - o[0], world_point[1] - o[1]];
            let target = w.geometry.find_section(&rects, p, false)?;
            (target, repair_neighbours(w, target))
        };
        add_damage(&mut self.world, e, target, -fix_amount, attacker, false);
        for n in neighbours {
            add_damage(&mut self.world, e, n, -fix_amount, None, false);
        }
        Some(target)
    }

    /// Debug `fixwalls` (§4.5): §4.1 with −100 000 on every section of
    /// every wall.
    pub fn fix_all_walls(&mut self) {
        let walls = self.world.resource::<EntityOrder>().structures.clone();
        for e in walls {
            let n = self
                .world
                .get::<WallState>(e)
                .map_or(0, |w| w.sections.len());
            for i in 0..n {
                add_damage(&mut self.world, e, i, -100_000.0, None, false);
            }
        }
    }

    /// Turns god mode of a submarine on or off (§2).
    pub fn set_god_mode(&mut self, sub: usize, on: bool) {
        let mut config = self.world.resource_mut::<WallConfig>();
        if config.god_mode.len() <= sub {
            config.god_mode.resize(sub + 1, false);
        }
        config.god_mode[sub] = on;
    }

    /// Takes the recorded wall events (§5, §6.7).
    pub fn drain_wall_events(&mut self) -> Vec<WallEvent> {
        std::mem::take(&mut self.world.resource_mut::<WallEvents>().0)
    }
}

/// Neighbours a repair tool also fixes (§4.5): section 0 when targeting
/// section 1, the last when targeting the second-to-last, and any
/// neighbour shorter than 28.8 px (but longer than 0).
pub(crate) fn repair_neighbours(w: &WallState, target: usize) -> Vec<usize> {
    let n = w.sections.len();
    let mut out = Vec::new();
    let candidates = [target.checked_sub(1), Some(target + 1)];
    for k in candidates.into_iter().flatten() {
        if k >= n {
            continue;
        }
        let length = w.geometry.along(&w.sections[k].rect) as f32;
        let end_rule = (k == 0 && target == 1) || (k + 1 == n && target + 2 == n);
        if end_rule || (length > 0.0 && length < REPAIR_NEIGHBOUR_LENGTH) {
            out.push(k);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefab(xml: &str) -> StructurePrefab {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = abyssal_content::prefabs::TextureContext {
            folder: "",
            resolve: &none,
        };
        let mut errors = Vec::new();
        abyssal_content::prefabs::structure::parse_structure(
            &doc.root,
            "p".into(),
            ctx,
            &mut errors,
        )
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn shell() -> StructurePrefab {
        prefab(
            r#"<s body="true" resizehorizontal="true" bodyheight="72" bodyoffset="0,-12" health="200"/>"#,
        )
    }

    #[test]
    fn split_horizontal_and_vertical() {
        let p = prefab(r#"<w body="true" resizehorizontal="true"/>"#);
        let g = WallGeometry::new(rect(0, 0, 192, 32), &p, [false; 2], 0.0, 1.0);
        assert_eq!(g.split(), vec![rect(0, 0, 96, 32), rect(96, 0, 96, 32)]);
        let g = WallGeometry::new(rect(0, 0, 200, 32), &p, [false; 2], 0.0, 1.0);
        assert_eq!(g.split()[2], rect(192, 0, 8, 32));
        let g = WallGeometry::new(rect(5, 0, 1, 32), &p, [false; 2], 0.0, 1.0);
        assert_eq!(g.split(), vec![rect(5, 0, 1, 32)]);
        // Flipped on the split axis: section 0 is the short one.
        let g = WallGeometry::new(rect(0, 0, 200, 32), &p, [true, false], 0.0, 1.0);
        assert_eq!(
            g.split(),
            vec![rect(0, 0, 8, 32), rect(8, 0, 96, 32), rect(104, 0, 96, 32)]
        );
        // The other axis does not change the layout.
        let g = WallGeometry::new(rect(0, 0, 200, 32), &p, [false, true], 0.0, 1.0);
        assert_eq!(g.split()[2], rect(192, 0, 8, 32));
        let v = prefab(r#"<w body="true" resizevertical="true"/>"#);
        let g = WallGeometry::new(rect(-720, -104, 48, 240), &v, [false; 2], 0.0, 0.5);
        assert_eq!(
            g.split(),
            vec![
                rect(-720, -104, 48, 96),
                rect(-720, -200, 48, 96),
                rect(-720, -296, 48, 48)
            ]
        );
        let g = WallGeometry::new(rect(-720, -104, 48, 240), &v, [false, true], 0.0, 0.5);
        assert_eq!(g.split()[0], rect(-720, -104, 48, 48));
        assert_eq!(g.split()[2], rect(-720, -248, 48, 96));
    }

    #[test]
    fn orientation_rules() {
        let r = rect(0, 0, 50, 50);
        let h = |xml: &str| WallGeometry::new(r, &prefab(xml), [false; 2], 0.0, 1.0).horizontal;
        assert!(h(
            r#"<w body="true" ishorizontal="true" resizevertical="true"/>"#
        ));
        assert!(!h(r#"<w body="true" ishorizontal="false"/>"#));
        assert!(h(r#"<w body="true" resizehorizontal="true"/>"#));
        assert!(!h(r#"<w body="true" resizevertical="true"/>"#));
        assert!(h(r#"<w body="true" bodywidth="60" bodyheight="10"/>"#));
        assert!(!h(r#"<w body="true"/>"#), "equal → vertical");
        // Prefab scale, not instance scale (§3.1).
        let p = prefab(r#"<w body="true" bodywidth="60" scale="0.5"/>"#);
        assert!(!WallGeometry::new(r, &p, [false; 2], 0.0, 2.0).horizontal);
    }

    #[test]
    fn open_curve() {
        assert_eq!(open_from_ratio(0.1), 0.0);
        assert!((open_from_ratio(0.4) - 0.175).abs() < 1e-6);
        assert!((open_from_ratio(0.7) - 0.35).abs() < 1e-6);
        assert!((open_from_ratio(0.85) - 0.55).abs() < 1e-6);
        assert!((open_from_ratio(1.0) - 0.75).abs() < 1e-6);
        assert!((open_from_ratio(0.45) - 0.204_166_7).abs() < 1e-5);
        assert!((open_from_ratio(0.9) - 0.616_666_7).abs() < 1e-5);
    }

    #[test]
    fn worked_example_horizontal_shell() {
        // §14.1.
        let g = WallGeometry::new(
            rect(-352, -454, 1091, 96),
            &shell(),
            [false, true],
            0.0,
            1.0,
        );
        assert!(g.horizontal);
        let s = g.split();
        assert_eq!(s.len(), 12);
        assert_eq!(s[11], rect(704, -454, 35, 96));
        assert!(nearly_zero(g.body_rotation));
        assert_eq!(g.body_offset, [0.0, 12.0]);
        assert_eq!(g.body_size, [1091.0, 72.0]);
        let b = g.breach_shape(&s[3]);
        assert_eq!(b.rect, rect(-74, -444, 116, 92));
        assert!(!b.horizontal && !b.diagonal);
        // Hammerhead circle at section 3's centre.
        let hits: Vec<usize> = (0..12)
            .filter(|&i| circle_hits_rect([-16.0, -502.0], 150.0, &s[i]))
            .collect();
        assert_eq!(hits, vec![1, 2, 3, 4, 5]);
        // Bodies with holes 1–5.
        let holes: Vec<bool> = (0..12).map(|i| (1..=5).contains(&i)).collect();
        let bodies = g.bodies(&s, &holes);
        assert_eq!(bodies.len(), 3);
        let close =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        assert!(close(bodies[0].center, [-303.5, -490.0]), "{:?}", bodies[0]);
        assert_eq!(bodies[0].size, [96, 72]);
        assert!(close(bodies[1].center, [481.5, -490.0]), "{:?}", bodies[1]);
        assert_eq!(bodies[1].size, [515, 72]);
        assert!(bodies[2].repairable);
        assert!(close(bodies[2].center, [193.5, -490.0]));
        assert_eq!(bodies[2].size, [1091, 72]);
        // Undamaged: one body, no repairable one.
        let one = g.bodies(&s, &[false; 12]);
        assert_eq!(one.len(), 1);
        assert!(!one[0].repairable);
        // All holes: only the repairable body.
        let all = g.bodies(&s, &[true; 12]);
        assert_eq!(all.len(), 1);
        assert!(all[0].repairable);
        // Every section overlaps the body.
        assert!(sections_without_body(&s, &one).iter().all(|f| !f));
    }

    #[test]
    fn worked_example_vertical_wall() {
        // §14.2.
        let p = prefab(r#"<w body="true" resizevertical="true" health="75"/>"#);
        let g = WallGeometry::new(rect(-720, -104, 48, 240), &p, [false; 2], 0.0, 0.5);
        assert!(!g.horizontal);
        let s = g.split();
        let b = g.breach_shape(&s[2]);
        assert_eq!(b.rect, rect(-730, -286, 68, 68));
        assert!(b.horizontal);
    }

    #[test]
    fn worked_example_rotated_flipped_piece() {
        // §14.3.
        let p = prefab(
            r#"<w body="true" bodywidth="266" bodyheight="60" bodyoffset="0,-10" bodyrotation="-16"/>"#,
        );
        let g = WallGeometry::new(rect(964, 461, 256, 160), &p, [true, false], -4.0, 1.0);
        assert!(g.horizontal);
        let s = g.split();
        assert_eq!(
            s,
            vec![
                rect(964, 461, 64, 160),
                rect(1028, 461, 96, 160),
                rect(1124, 461, 96, 160)
            ]
        );
        assert!((g.body_rotation - deg_to_rad(-160.0)).abs() < 1e-5);
        assert!((g.body_offset[0] + 0.6976).abs() < 1e-3);
        assert!((g.body_offset[1] + 9.9756).abs() < 1e-3);
        let b = g.breach_shape(&s[1]);
        assert_eq!(b.rect, rect(1016, 416, 119, 80));
        assert!(!b.horizontal && !b.diagonal);
    }

    #[test]
    fn gap_width_truncates_in_f32() {
        // §14.4.
        let p = prefab(r#"<w body="true" resizehorizontal="true" bodyheight="20"/>"#);
        let g = WallGeometry::new(rect(0, 0, 148, 32), &p, [false; 2], 0.0, 1.0);
        let b = g.breach_shape(&g.split()[0]);
        assert_eq!(b.rect.w, 115);
    }

    #[test]
    fn rotation_wraps_in_radians() {
        // In range: unchanged.
        assert_eq!(rotation_from_degrees(-45.0), deg_to_rad(-45.0));
        assert_eq!(rotation_from_degrees(180.0), PI);
        // Wrapped after the conversion, in f32.
        assert_eq!(rotation_from_degrees(315.0), deg_to_rad(315.0) - TAU);
        assert_eq!(rotation_from_degrees(225.0), deg_to_rad(225.0) - TAU);
        assert_ne!(rotation_from_degrees(225.0), deg_to_rad(-135.0));
        assert_eq!(rotation_from_degrees(-270.0), deg_to_rad(-270.0) + TAU);
        let r = rotation_from_degrees(720.0 + 30.0);
        assert!(r > -PI && r <= PI && (r - deg_to_rad(30.0)).abs() < 1e-5);
        // The geometry keeps the wrapped value.
        let p = prefab(r#"<w body="true" resizehorizontal="true"/>"#);
        let g = WallGeometry::new(rect(0, 0, 96, 32), &p, [false; 2], 225.0, 1.0);
        assert_eq!(g.rotation, rotation_from_degrees(225.0));
    }

    #[test]
    fn undamaged_body_rounds_length_and_truncates_thickness() {
        // §16: body width 160.5 → 160 and 161.5 → 162 (half to even),
        // thickness 30.7 → 30.
        let body = |w: &str| {
            let p = prefab(&format!(
                r#"<w body="true" resizehorizontal="true" bodywidth="{w}" bodyheight="30.7"/>"#
            ));
            WallGeometry::new(rect(0, 0, 160, 32), &p, [false; 2], 0.0, 1.0).whole_body()
        };
        assert_eq!(body("160.5").size, [160, 30]);
        assert_eq!(body("161.5").size, [162, 30]);
        let b = body("160.5");
        assert!(!b.repairable);
        assert_eq!(b.angle, 0.0);
        assert_eq!(b.center, [80.0, -16.0]);
        // Vertical: the length is the height, the thickness the width.
        let p =
            prefab(r#"<w body="true" resizevertical="true" bodywidth="20.9" bodyheight="321"/>"#);
        let g = WallGeometry::new(rect(0, 0, 32, 161), &p, [false; 2], 0.0, 0.5);
        assert_eq!(g.whole_body().size, [10, 160]);
        // The undamaged run body of `bodies` is the same body.
        let s = g.split();
        assert_eq!(g.bodies(&s, &[]), vec![g.whole_body()]);
    }

    #[test]
    fn one_axis_flip_mirrors_the_whole_angle() {
        // §3.5: with prefab body rotation B and instance rotation R, the
        // body angle is ≡ −(B + R) unflipped or flipped twice, ≡ B + R when
        // flipped on exactly one axis (mod π).
        let p = prefab(
            r#"<w body="true" resizehorizontal="true" bodyheight="20" bodyrotation="-16"/>"#,
        );
        let angle = |flipped: [bool; 2], r: f32| {
            WallGeometry::new(rect(0, 0, 256, 32), &p, flipped, r, 1.0)
                .whole_body()
                .angle
        };
        let same_mod_pi = |a: f32, b: f32| {
            let d = wrap_two_pi(a - b) % PI;
            d < 1e-5 || PI - d < 1e-5
        };
        for r in [-4.0, 0.0, 30.0, 90.0] {
            let sum = deg_to_rad(-16.0 + r);
            assert!(same_mod_pi(angle([false; 2], r), -sum), "{r}");
            assert!(same_mod_pi(angle([true, true], r), -sum), "{r}");
            assert!(same_mod_pi(angle([true, false], r), sum), "{r}");
            assert!(same_mod_pi(angle([false, true], r), sum), "{r}");
        }
        // §14.3: flipped X, R = −4°, B = −16° → body rotation −160°, angle 160°.
        let p = prefab(
            r#"<w body="true" bodywidth="266" bodyheight="60" bodyoffset="0,-10" bodyrotation="-16"/>"#,
        );
        let g = WallGeometry::new(rect(964, 461, 256, 160), &p, [true, false], -4.0, 1.0);
        let b = g.whole_body();
        assert!((b.angle - deg_to_rad(160.0)).abs() < 1e-5);
        assert_eq!(b.size, [266, 60]);
        // Whole rect: d = 0, so the centre is the position + offset.
        assert!((b.center[0] - (1092.0 - 0.6976)).abs() < 1e-3, "{b:?}");
        assert!((b.center[1] - (381.0 - 9.9756)).abs() < 1e-3, "{b:?}");
        // The submarine fixture keeps the float size with the same frame.
        let (c, size, a) = g.submarine_fixture();
        assert_eq!(size, [266.0, 60.0]);
        assert_eq!(c, b.center);
        assert_eq!(a, b.angle);
    }

    #[test]
    fn turned_band_in_f32() {
        let p = prefab(r#"<w body="true" resizehorizontal="true"/>"#);
        let turned = |deg: f32| {
            let g = WallGeometry::new(rect(0, 0, 96, 32), &p, [false; 2], deg, 1.0);
            let a = wrap_two_pi(g.rotation - FRAC_PI_4);
            a % PI < FRAC_PI_2
        };
        // §6.3 step 3: attribute values through the rotation setter.
        assert!(turned(45.0));
        assert!(!turned(135.0));
        assert!(turned(-45.0));
        assert!(turned(-135.0));
        // 225° wraps in radians to an f32 value just past −135°: not turned.
        assert!(!turned(225.0));
        // 315° wraps to the −45° case.
        assert!(turned(315.0));
        assert!(turned(90.0));
        assert!(turned(-90.0));
        assert!(!turned(0.0));
        assert!(!turned(180.0));
        // A turned horizontal wall gets a horizontal gap, sizes swapped.
        let g = WallGeometry::new(rect(0, 0, 96, 32), &p, [false; 2], 90.0, 1.0);
        let b = g.breach_shape(&g.split()[0]);
        assert!(b.horizontal);
        assert_eq!((b.rect.w, b.rect.h), (52, 116));
    }

    #[test]
    fn diagonal_sector() {
        let p = prefab(r#"<w body="true" resizehorizontal="true"/>"#);
        let shape = |deg: f32, flip_y: bool| {
            let g = WallGeometry::new(rect(0, 0, 288, 32), &p, [false, flip_y], deg, 1.0);
            let s = g.split();
            (g.breach_shape(&s[0]), g.breach_shape(&s[2]))
        };
        let (lower, upper) = shape(35.0, false);
        assert!(lower.diagonal && upper.diagonal);
        // Rotated clockwise by 35°: section 0 (left) is higher, the last lower.
        assert!(!lower.horizontal, "upper half: vertical");
        assert!(upper.horizontal, "lower half: horizontal");
        // Flipped in Y the slope mirrors (section 0 lower) and the result
        // is inverted, so the flags come out the same.
        let (a, b) = shape(35.0, true);
        assert!(a.diagonal && b.diagonal);
        assert_eq!((a.horizontal, b.horizontal), (false, true));
        assert!(!shape(60.0, false).0.diagonal, "open interval");
        assert!(!shape(20.0, false).0.diagonal);
    }

    #[test]
    fn find_section_with_short_first_section() {
        let p = prefab(r#"<w body="true" resizehorizontal="true"/>"#);
        let g = WallGeometry::new(rect(0, 0, 200, 32), &p, [true, false], 0.0, 1.0);
        let s = g.split();
        assert_eq!(g.find_section(&s, [3.0, -16.0], false), Some(0));
        assert_eq!(g.find_section(&s, [9.0, -16.0], false), Some(1));
        assert_eq!(g.find_section(&s, [199.0, -16.0], false), Some(2));
        assert_eq!(g.find_section(&s, [201.0, -16.0], false), None);
        assert_eq!(g.find_section(&s, [-50.0, -16.0], true), Some(0));
        let g = WallGeometry::new(rect(0, 0, 200, 32), &p, [false; 2], 0.0, 1.0);
        let s = g.split();
        assert_eq!(g.find_section(&s, [95.0, -16.0], false), Some(0));
        assert_eq!(g.find_section(&s, [97.0, -16.0], false), Some(1));
    }

    #[test]
    fn short_body_leaves_sections_without_body() {
        // Body 80 wide centred on a 288-wide rect: the end sections miss it.
        let p = prefab(r#"<w body="true" bodywidth="80" bodyheight="32"/>"#);
        let g = WallGeometry::new(rect(0, 0, 288, 32), &p, [false; 2], 0.0, 1.0);
        let s = g.split();
        let bodies = g.bodies(&s, &[false; 3]);
        assert_eq!(sections_without_body(&s, &bodies), vec![true, false, true]);
    }

    #[test]
    fn wrap_rules() {
        assert_eq!(wrap(-PI), PI);
        assert_eq!(wrap(PI), PI);
        assert!((wrap(3.0 * PI) - PI).abs() < 1e-5);
        assert_eq!(wrap_two_pi(f32::NAN), 0.0);
        assert!((wrap_two_pi(-FRAC_PI_2) - 3.0 * FRAC_PI_2).abs() < 1e-5);
        assert_eq!(clamp(5.0, 2.0, 1.0), 2.0);
        assert_eq!(inv_lerp(1.0, 1.0, 1.0), 1.0);
        assert_eq!(inv_lerp(1.0, 1.0, 0.5), 0.0);
    }
}
