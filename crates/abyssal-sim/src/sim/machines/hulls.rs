// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hull lookups and graph walks pumps, vents and oxygen generators use.
//! Rules: `docs/specs/pumps-vents-oxygen.md` §2.1–2.3.

use bevy_ecs::prelude::{Entity, Query};

use crate::Rect;
use crate::sim::water::{GapState, HullState};

/// One hull as the item lookup sees it.
#[derive(Debug, Clone, Copy)]
pub struct HullRect {
    /// The hull entity.
    pub entity: Entity,
    /// Submarine index.
    pub sub: usize,
    /// Sub-local rect.
    pub rect: Rect,
}

/// §2.1: the first hull of the item's submarine, in hull-list order, whose
/// rect contains the sub-local point (edges inclusive).
///
/// The original walks the entity grid, whose cell order only matters for
/// overlapping hulls (UNVERIFIED there); hull-list order is used instead.
pub fn find_item_hull(hulls: &[HullRect], sub: usize, p: [f32; 2]) -> Option<Entity> {
    hulls.iter().find_map(|h| {
        let r = h.rect;
        let inside = r.x as f32 <= p[0]
            && p[0] <= (r.x + r.w) as f32
            && (r.y - r.h) as f32 <= p[1]
            && p[1] <= r.y as f32;
        (h.sub == sub && inside).then_some(h.entity)
    })
}

/// §2.2: the linked-hull set of `start` through editor links, depth first,
/// each hull once. `start` itself is in the set only when a link leads
/// back to it.
pub fn linked_hulls(start: Entity, hulls: &Query<&mut HullState>) -> Vec<Entity> {
    let mut set = Vec::new();
    let mut stack = vec![(start, 0usize)];
    // An explicit stack keeps the depth-first order without recursion:
    // (hull, index of the next link to look at).
    while let Some((hull, next)) = stack.pop() {
        let Ok(h) = hulls.get(hull) else { continue };
        let Some(&link) = h.linked.get(next) else {
            continue;
        };
        stack.push((hull, next + 1));
        if !set.contains(&link) {
            set.push(link);
            stack.push((link, 0));
        }
    }
    set
}

/// §2.3: hulls reached from `start` through open gaps with a shared
/// expansion budget, in visiting order, without `start`.
pub fn connected_hulls(
    start: Entity,
    budget: u32,
    hulls: &Query<&mut HullState>,
    gaps: &Query<&GapState>,
) -> Vec<Entity> {
    let mut set = Vec::new();
    let mut counter = 0u32;
    visit(start, budget, &mut counter, &mut set, hulls, gaps);
    set.retain(|&h| h != start);
    set
}

fn visit(
    hull: Entity,
    budget: u32,
    counter: &mut u32,
    set: &mut Vec<Entity>,
    hulls: &Query<&mut HullState>,
    gaps: &Query<&GapState>,
) {
    set.push(hull);
    if *counter > budget {
        return;
    }
    let Ok(h) = hulls.get(hull) else { return };
    for &g in &h.gaps {
        let Ok(gap) = gaps.get(g) else { continue };
        if gap.open_value() <= 0.0 {
            continue;
        }
        for &other in gap.links.iter().take(2) {
            if !set.contains(&other) {
                *counter += 1;
                visit(other, budget, counter, set, hulls, gaps);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_lookup_is_inclusive_and_per_submarine() {
        let mut w = bevy_ecs::world::World::new();
        let a = w.spawn_empty().id();
        let b = w.spawn_empty().id();
        let r = |x| Rect {
            x,
            y: 100,
            w: 100,
            h: 100,
        };
        let hulls = [
            HullRect {
                entity: a,
                sub: 0,
                rect: r(0),
            },
            HullRect {
                entity: b,
                sub: 1,
                rect: r(100),
            },
        ];
        assert_eq!(find_item_hull(&hulls, 0, [100.0, 0.0]), Some(a));
        assert_eq!(find_item_hull(&hulls, 1, [100.0, 0.0]), Some(b));
        assert_eq!(find_item_hull(&hulls, 0, [150.0, 50.0]), None);
    }
}
