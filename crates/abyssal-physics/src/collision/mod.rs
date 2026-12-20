// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// Ported from Box2D 2.3.1 (https://box2d.org), which carries this notice:
//
// Copyright (c) 2006-2013 Erin Catto http://www.gphysics.com
//
// This software is provided 'as-is', without any express or implied
// warranty.  In no event will the authors be held liable for any damages
// arising from the use of this software.
//
// Permission is granted to anyone to use this software for any purpose,
// including commercial applications, and to alter it and redistribute it
// freely, subject to the following restrictions:
//
// 1. The origin of this software must not be misrepresented; you must not
// claim that you wrote the original software. If you use this software
// in a product, an acknowledgment in the product documentation would be
// appreciated but is not required.
// 2. Altered source versions must be plainly marked as such, and must not be
// misrepresented as being the original software.
// 3. This notice may not be removed or altered from any source distribution.
//
// Altered: ported to Rust and changed as described in docs/specs/physics.md §4 (Abyssal).

//! Collision primitives (Box2D `b2Collision`): bounding boxes, contact
//! manifolds, ray casts, clipping and the narrow-phase routines.
//!
//! Rules: docs/specs/physics.md §4.3 (D14 in [`collide_polygon`], D15 here and
//! in [`collide_edge`], D16 in [`distance`]) and §4.2 (D1, D3–D9 in
//! [`dynamic_tree`] and [`broad_phase`]).

pub mod broad_phase;
pub mod collide_circle;
pub mod collide_edge;
pub mod collide_polygon;
pub mod distance;
pub mod dynamic_tree;

use crate::math::{Transform, Vec2, abs_v, distance_squared, dot, max_v, min_v};
use crate::settings::MAX_MANIFOLD_POINTS;
use crate::shapes::Shape;

/// Feature type: a vertex.
pub const FEATURE_VERTEX: u8 = 0;
/// Feature type: a face.
pub const FEATURE_FACE: u8 = 1;

/// The features that intersect to form a contact point; used to match
/// points between steps for warm starting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContactFeature {
    /// Feature index on shape A.
    pub index_a: u8,
    /// Feature index on shape B.
    pub index_b: u8,
    /// Feature type on shape A ([`FEATURE_VERTEX`] or [`FEATURE_FACE`]).
    pub type_a: u8,
    /// Feature type on shape B.
    pub type_b: u8,
}

impl ContactFeature {
    /// The packed key used to compare features.
    #[inline]
    pub fn key(self) -> u32 {
        u32::from(self.index_a)
            | (u32::from(self.index_b) << 8)
            | (u32::from(self.type_a) << 16)
            | (u32::from(self.type_b) << 24)
    }

    /// The same features with A and B swapped.
    #[inline]
    pub(crate) fn swapped(self) -> ContactFeature {
        ContactFeature {
            index_a: self.index_b,
            index_b: self.index_a,
            type_a: self.type_b,
            type_b: self.type_a,
        }
    }
}

/// One contact point of a manifold, in the local frame its manifold type implies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ManifoldPoint {
    /// Usage depends on the manifold type.
    pub local_point: Vec2,
    /// Accumulated non-penetration impulse.
    pub normal_impulse: f32,
    /// Accumulated friction impulse.
    pub tangent_impulse: f32,
    /// Identifies the point across steps.
    pub id: ContactFeature,
}

/// How a manifold's points and normal are expressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManifoldType {
    /// Circle (or vertex) against circle: `local_point` is A's centre.
    #[default]
    Circles,
    /// The reference face is on shape A.
    FaceA,
    /// The reference face is on shape B.
    FaceB,
}

/// Contact points of two touching convex shapes, in local coordinates so that
/// it stays valid while the bodies move a little.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manifold {
    /// The points; only the first `point_count` are valid.
    pub points: [ManifoldPoint; MAX_MANIFOLD_POINTS],
    /// Normal of the reference face (unused for [`ManifoldType::Circles`]).
    pub local_normal: Vec2,
    /// Usage depends on the manifold type.
    pub local_point: Vec2,
    /// The manifold type.
    pub kind: ManifoldType,
    /// Number of valid points (0–2).
    pub point_count: usize,
}

/// A manifold in world coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldManifold {
    /// World normal pointing from A to B.
    pub normal: Vec2,
    /// World contact points (midway between the two surfaces).
    pub points: [Vec2; MAX_MANIFOLD_POINTS],
    /// Separation per point; negative means overlap.
    pub separations: [f32; MAX_MANIFOLD_POINTS],
}

impl WorldManifold {
    /// Evaluates `manifold` with the given transforms and shape radii. A manifold
    /// without points gives an all-zero result.
    pub fn new(
        manifold: &Manifold,
        xf_a: &Transform,
        radius_a: f32,
        xf_b: &Transform,
        radius_b: f32,
    ) -> WorldManifold {
        let mut out = WorldManifold::default();
        if manifold.point_count == 0 {
            return out;
        }
        match manifold.kind {
            ManifoldType::Circles => {
                out.normal = Vec2::new(1.0, 0.0);
                let point_a = xf_a.mul_vec(manifold.local_point);
                let point_b = xf_b.mul_vec(manifold.points[0].local_point);
                if distance_squared(point_a, point_b) > f32::EPSILON * f32::EPSILON {
                    out.normal = point_b - point_a;
                    // Matches original behaviour: unguarded normalisation (D15).
                    out.normal.normalize_unguarded();
                }
                let c_a = point_a + radius_a * out.normal;
                let c_b = point_b - radius_b * out.normal;
                out.points[0] = 0.5 * (c_a + c_b);
                out.separations[0] = dot(c_b - c_a, out.normal);
            }
            ManifoldType::FaceA => {
                out.normal = xf_a.q.mul_vec(manifold.local_normal);
                let plane_point = xf_a.mul_vec(manifold.local_point);
                for i in 0..manifold.point_count {
                    let clip_point = xf_b.mul_vec(manifold.points[i].local_point);
                    let c_a = clip_point
                        + (radius_a - dot(clip_point - plane_point, out.normal)) * out.normal;
                    let c_b = clip_point - radius_b * out.normal;
                    out.points[i] = 0.5 * (c_a + c_b);
                    out.separations[i] = dot(c_b - c_a, out.normal);
                }
            }
            ManifoldType::FaceB => {
                out.normal = xf_b.q.mul_vec(manifold.local_normal);
                let plane_point = xf_b.mul_vec(manifold.local_point);
                for i in 0..manifold.point_count {
                    let clip_point = xf_a.mul_vec(manifold.points[i].local_point);
                    let c_b = clip_point
                        + (radius_b - dot(clip_point - plane_point, out.normal)) * out.normal;
                    let c_a = clip_point - radius_a * out.normal;
                    out.points[i] = 0.5 * (c_a + c_b);
                    out.separations[i] = dot(c_a - c_b, out.normal);
                }
                // Ensure the normal points from A to B.
                out.normal = -out.normal;
            }
        }
        out
    }
}

/// State of a manifold point between two updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointState {
    /// The point does not exist.
    #[default]
    Null,
    /// The point was added in the update.
    Add,
    /// The point persisted across the update.
    Persist,
    /// The point was removed in the update.
    Remove,
}

/// Point states of `manifold1` (old) and `manifold2` (new).
pub fn point_states(
    manifold1: &Manifold,
    manifold2: &Manifold,
) -> (
    [PointState; MAX_MANIFOLD_POINTS],
    [PointState; MAX_MANIFOLD_POINTS],
) {
    let mut state1 = [PointState::Null; MAX_MANIFOLD_POINTS];
    let mut state2 = [PointState::Null; MAX_MANIFOLD_POINTS];
    for i in 0..manifold1.point_count {
        let id = manifold1.points[i].id.key();
        state1[i] = PointState::Remove;
        if manifold2.points[..manifold2.point_count]
            .iter()
            .any(|p| p.id.key() == id)
        {
            state1[i] = PointState::Persist;
        }
    }
    for i in 0..manifold2.point_count {
        let id = manifold2.points[i].id.key();
        state2[i] = PointState::Add;
        if manifold1.points[..manifold1.point_count]
            .iter()
            .any(|p| p.id.key() == id)
        {
            state2[i] = PointState::Persist;
        }
    }
    (state1, state2)
}

/// A vertex used while clipping, with the features that produced it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ClipVertex {
    pub v: Vec2,
    pub id: ContactFeature,
}

/// Ray-cast input: the ray from `p1` to `p1 + max_fraction · (p2 − p1)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayCastInput {
    /// Start point.
    pub p1: Vec2,
    /// Point that defines the direction and unit length.
    pub p2: Vec2,
    /// Fraction of `p2 − p1` to test.
    pub max_fraction: f32,
}

/// Ray-cast hit: the hit normal and the fraction along `p2 − p1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayCastOutput {
    /// Surface normal at the hit.
    pub normal: Vec2,
    /// Hit fraction along the ray.
    pub fraction: f32,
}

/// An axis-aligned bounding box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aabb {
    /// The lower vertex.
    pub lower_bound: Vec2,
    /// The upper vertex.
    pub upper_bound: Vec2,
}

impl Aabb {
    /// Builds a box from its corners.
    #[inline]
    pub const fn new(lower_bound: Vec2, upper_bound: Vec2) -> Self {
        Aabb {
            lower_bound,
            upper_bound,
        }
    }

    /// True when the bounds are sorted and finite.
    pub fn is_valid(&self) -> bool {
        let d = self.upper_bound - self.lower_bound;
        d.x >= 0.0 && d.y >= 0.0 && self.lower_bound.is_valid() && self.upper_bound.is_valid()
    }

    /// The centre point.
    #[inline]
    pub fn center(&self) -> Vec2 {
        0.5 * (self.lower_bound + self.upper_bound)
    }

    /// Half the size.
    #[inline]
    pub fn extents(&self) -> Vec2 {
        0.5 * (self.upper_bound - self.lower_bound)
    }

    /// The perimeter (the tree's cost metric).
    #[inline]
    pub fn perimeter(&self) -> f32 {
        let wx = self.upper_bound.x - self.lower_bound.x;
        let wy = self.upper_bound.y - self.lower_bound.y;
        2.0 * (wx + wy)
    }

    /// The union of two boxes.
    #[inline]
    pub fn combine(a: &Aabb, b: &Aabb) -> Aabb {
        Aabb {
            lower_bound: min_v(a.lower_bound, b.lower_bound),
            upper_bound: max_v(a.upper_bound, b.upper_bound),
        }
    }

    /// True when `aabb` lies inside this box.
    #[inline]
    pub fn contains(&self, aabb: &Aabb) -> bool {
        self.lower_bound.x <= aabb.lower_bound.x
            && self.lower_bound.y <= aabb.lower_bound.y
            && aabb.upper_bound.x <= self.upper_bound.x
            && aabb.upper_bound.y <= self.upper_bound.y
    }

    /// Ray cast against the box (slab method).
    pub fn ray_cast(&self, input: &RayCastInput) -> Option<RayCastOutput> {
        let mut tmin = -f32::MAX;
        let mut tmax = f32::MAX;
        let p = input.p1;
        let d = input.p2 - input.p1;
        let abs_d = abs_v(d);
        let mut normal = Vec2::ZERO;
        for i in 0..2 {
            if abs_d.get(i) < f32::EPSILON {
                // Parallel.
                if p.get(i) < self.lower_bound.get(i) || self.upper_bound.get(i) < p.get(i) {
                    return None;
                }
            } else {
                let inv_d = 1.0 / d.get(i);
                let mut t1 = (self.lower_bound.get(i) - p.get(i)) * inv_d;
                let mut t2 = (self.upper_bound.get(i) - p.get(i)) * inv_d;
                let mut s = -1.0;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                    s = 1.0;
                }
                if t1 > tmin {
                    normal = Vec2::ZERO;
                    *normal.get_mut(i) = s;
                    tmin = t1;
                }
                tmax = crate::math::min(tmax, t2);
                if tmin > tmax {
                    return None;
                }
            }
        }
        if tmin < 0.0 || input.max_fraction < tmin {
            return None;
        }
        Some(RayCastOutput {
            normal,
            fraction: tmin,
        })
    }
}

/// True when two boxes overlap (touching counts).
#[inline]
pub fn test_overlap_aabb(a: &Aabb, b: &Aabb) -> bool {
    let d1 = b.lower_bound - a.upper_bound;
    let d2 = a.lower_bound - b.upper_bound;
    if d1.x > 0.0 || d1.y > 0.0 {
        return false;
    }
    if d2.x > 0.0 || d2.y > 0.0 {
        return false;
    }
    true
}

/// Sutherland–Hodgman clipping of a segment against the half-plane
/// `dot(normal, v) <= offset`. Returns the number of output points.
pub(crate) fn clip_segment_to_line(
    v_out: &mut [ClipVertex; 2],
    v_in: &[ClipVertex; 2],
    normal: Vec2,
    offset: f32,
    vertex_index_a: usize,
) -> usize {
    let mut num_out = 0;
    let distance0 = dot(normal, v_in[0].v) - offset;
    let distance1 = dot(normal, v_in[1].v) - offset;
    if distance0 <= 0.0 {
        v_out[num_out] = v_in[0];
        num_out += 1;
    }
    if distance1 <= 0.0 {
        v_out[num_out] = v_in[1];
        num_out += 1;
    }
    if distance0 * distance1 < 0.0 {
        let interp = distance0 / (distance0 - distance1);
        v_out[num_out].v = v_in[0].v + interp * (v_in[1].v - v_in[0].v);
        v_out[num_out].id = ContactFeature {
            index_a: vertex_index_a as u8,
            index_b: v_in[0].id.index_b,
            type_a: FEATURE_VERTEX,
            type_b: FEATURE_FACE,
        };
        num_out += 1;
    }
    num_out
}

/// True when two shape children overlap (used for sensors).
pub fn test_overlap(
    shape_a: &Shape,
    index_a: usize,
    shape_b: &Shape,
    index_b: usize,
    xf_a: &Transform,
    xf_b: &Transform,
) -> bool {
    let input = distance::DistanceInput {
        proxy_a: distance::DistanceProxy::new(shape_a, index_a),
        proxy_b: distance::DistanceProxy::new(shape_b, index_b),
        transform_a: *xf_a,
        transform_b: *xf_b,
        use_radii: true,
    };
    let output = distance::distance(&input);
    output.distance < 10.0 * f32::EPSILON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aabb_overlap_and_contains() {
        let a = Aabb::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0));
        let b = Aabb::new(Vec2::new(1.0, 0.5), Vec2::new(2.0, 2.0));
        let c = Aabb::new(Vec2::new(1.01, 0.5), Vec2::new(2.0, 2.0));
        assert!(test_overlap_aabb(&a, &b));
        assert!(!test_overlap_aabb(&a, &c));
        let u = Aabb::combine(&a, &c);
        assert!(u.contains(&a) && u.contains(&c));
        assert_eq!(u.perimeter(), 8.0);
    }

    #[test]
    fn aabb_ray_cast() {
        let a = Aabb::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0));
        let hit = a
            .ray_cast(&RayCastInput {
                p1: Vec2::new(-1.0, 0.5),
                p2: Vec2::new(2.0, 0.5),
                max_fraction: 1.0,
            })
            .expect("hit");
        assert!((hit.fraction - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(hit.normal, Vec2::new(-1.0, 0.0));
        assert!(
            a.ray_cast(&RayCastInput {
                p1: Vec2::new(-1.0, 2.0),
                p2: Vec2::new(2.0, 2.0),
                max_fraction: 1.0,
            })
            .is_none()
        );
    }

    #[test]
    fn feature_key_distinguishes_fields() {
        let f = ContactFeature {
            index_a: 1,
            index_b: 2,
            type_a: FEATURE_FACE,
            type_b: FEATURE_VERTEX,
        };
        assert_ne!(f.key(), f.swapped().key());
        assert_eq!(f.swapped().swapped(), f);
    }

    #[test]
    fn point_states_detect_persist_add_remove() {
        let mut m1 = Manifold {
            point_count: 2,
            ..Manifold::default()
        };
        m1.points[0].id.index_a = 1;
        m1.points[1].id.index_a = 2;
        let mut m2 = Manifold {
            point_count: 2,
            ..Manifold::default()
        };
        m2.points[0].id.index_a = 2;
        m2.points[1].id.index_a = 3;
        let (s1, s2) = point_states(&m1, &m2);
        assert_eq!(s1, [PointState::Remove, PointState::Persist]);
        assert_eq!(s2, [PointState::Persist, PointState::Add]);
    }
}
