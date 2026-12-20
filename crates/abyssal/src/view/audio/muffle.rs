// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The muffle decision: hull lookup, the approximate path distance over
//! hulls and gaps, and the controlled character's hearing.
//! Rules: `docs/specs/world-audio.md` §4.5.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Below this the hearing is muffled (§4.5 step 2).
// Matches original behaviour: HF < 0.5 muffles everything.
const MUFFLE_HF: f32 = 0.5;
/// HF with the head in water.
// Matches original behaviour: 0.2 with the head in water.
const HEAD_IN_WATER_HF: f32 = 0.2;
/// A door that is not open blocks while its open state is below this.
// Matches original behaviour: open state < 0.1 blocks a closed door.
const DOOR_OPEN_MIN: f32 = 0.1;
/// A gap without (working) door blocks while its `open` is below this.
// Matches original behaviour: gap open < 0.5 blocks.
const GAP_OPEN_MIN: f32 = 0.5;

/// A world rectangle, Y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldRect {
    /// Left edge.
    pub left: f32,
    /// Top edge.
    pub top: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl WorldRect {
    /// Whether `p` lies inside (edges inclusive).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.left
            && p[0] <= self.left + self.width
            && p[1] <= self.top
            && p[1] >= self.top - self.height
    }

    /// Centre.
    pub fn center(&self) -> [f32; 2] {
        [self.left + self.width / 2.0, self.top - self.height / 2.0]
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.top - self.height
    }
}

/// The door of a gap as the path rule reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GapDoor {
    /// Open flag (target state).
    pub open: bool,
    /// Open amount 0…1.
    pub amount: f32,
    /// Broken.
    pub broken: bool,
}

/// A gap between hulls.
#[derive(Debug, Clone, PartialEq)]
pub struct GapNode {
    /// World rect.
    pub rect: WorldRect,
    /// Opening in a vertical wall (connects hulls horizontally).
    pub horizontal: bool,
    /// Linked hulls (indices into [`HullGraph::hulls`]).
    pub links: Vec<usize>,
    /// `open` of the gap.
    pub open: f32,
    /// The door, if the gap has one.
    pub door: Option<GapDoor>,
}

impl GapNode {
    /// Whether the path may cross (§4.5).
    pub fn passable(&self) -> bool {
        match self.door {
            Some(d) if !d.broken => d.open || d.amount >= DOOR_OPEN_MIN,
            _ => self.open >= GAP_OPEN_MIN,
        }
    }

    /// The closest point on the gap's crossing segment to `p`: a vertical
    /// segment through the centre for horizontally connecting gaps, a
    /// horizontal one otherwise.
    pub fn entry_point(&self, p: [f32; 2]) -> [f32; 2] {
        let c = self.rect.center();
        if self.horizontal {
            [c[0], p[1].clamp(self.rect.bottom(), self.rect.top)]
        } else {
            [
                p[0].clamp(self.rect.left, self.rect.left + self.rect.width),
                c[1],
            ]
        }
    }
}

/// A hull.
#[derive(Debug, Clone, PartialEq)]
pub struct HullNode {
    /// World rect.
    pub rect: WorldRect,
    /// Connected gaps (indices into [`HullGraph::gaps`]).
    pub gaps: Vec<usize>,
}

/// Hulls and gaps in world space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HullGraph {
    /// Hulls in hull-list order.
    pub hulls: Vec<HullNode>,
    /// Gaps in gap-list order.
    pub gaps: Vec<GapNode>,
}

#[derive(Debug, PartialEq)]
struct Node {
    cost: f32,
    hull: usize,
    point: [f32; 2],
}

impl Eq for Node {}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap on cost.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.hull.cmp(&self.hull))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

impl HullGraph {
    /// The hull containing `p` (edges inclusive), trying `guess` first.
    pub fn hull_at(&self, p: [f32; 2], guess: Option<usize>) -> Option<usize> {
        if let Some(g) = guess
            && self.hulls.get(g).is_some_and(|h| h.rect.contains(p))
        {
            return Some(g);
        }
        self.hulls.iter().position(|h| h.rect.contains(p))
    }

    /// Approximate path distance from `from` in hull `a` to `to` in hull
    /// `b` (Dijkstra over hulls, §4.5); `None` when unreachable within
    /// `limit` (a popped node costing more than the limit).
    pub fn path_distance(
        &self,
        a: usize,
        from: [f32; 2],
        b: usize,
        to: [f32; 2],
        limit: f32,
    ) -> Option<f32> {
        if a == b {
            return Some(dist(from, to));
        }
        let mut done = vec![false; self.hulls.len()];
        let mut heap = BinaryHeap::new();
        heap.push(Node {
            cost: 0.0,
            hull: a,
            point: from,
        });
        while let Some(Node { cost, hull, point }) = heap.pop() {
            if cost > limit {
                return None;
            }
            if hull == b {
                return Some(cost + dist(point, to));
            }
            if std::mem::replace(done.get_mut(hull)?, true) {
                continue;
            }
            for &g in &self.hulls[hull].gaps {
                let Some(gap) = self.gaps.get(g) else {
                    continue;
                };
                if !gap.passable() {
                    continue;
                }
                let entry = gap.entry_point(point);
                let step = cost + dist(point, entry);
                for &next in gap.links.iter().filter(|&&h| h != hull) {
                    if !done.get(next).copied().unwrap_or(true) {
                        heap.push(Node {
                            cost: step,
                            hull: next,
                            point: entry,
                        });
                    }
                }
            }
        }
        None
    }
}

/// What the muffle decision reads from the controlled character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hearing {
    /// Current hull (graph index).
    pub hull: Option<usize>,
    /// World position.
    pub position: [f32; 2],
    /// Head in water.
    pub head_in_water: bool,
    /// `LowPassMultiplier` (1 unless status effects set it).
    pub low_pass: f32,
}

/// Whether a sound at `position` with `range` is muffled (§4.5).
pub fn should_muffle(
    graph: &HullGraph,
    hearing: Option<&Hearing>,
    position: [f32; 2],
    range: f32,
    guess: Option<usize>,
) -> bool {
    let Some(l) = hearing else {
        return false;
    };
    let mut hf = if l.head_in_water {
        HEAD_IN_WATER_HF
    } else {
        1.0
    };
    hf *= l.low_pass.clamp(0.0, 1.0);
    if hf < MUFFLE_HF {
        return true;
    }
    let target = graph.hull_at(position, guess);
    match (l.hull, target) {
        (None, None) => false,
        (Some(_), None) | (None, Some(_)) => true,
        (Some(a), Some(b)) => graph
            .path_distance(a, l.position, b, position, range)
            .is_none_or(|d| d > range),
    }
}

/// One character update of the low-pass multiplier: 10 % of the way back
/// to 1 (§4.5). Used once status effects can lower the multiplier.
#[cfg(test)]
pub fn recover_low_pass(m: f32) -> f32 {
    // Matches original behaviour: m += (1 − m) × 0.1 per character update.
    (m + (1.0 - m) * 0.1).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f32, top: f32, width: f32, height: f32) -> WorldRect {
        WorldRect {
            left,
            top,
            width,
            height,
        }
    }

    /// Hull A (0…500), hull B (510…1500), a door gap between them at
    /// x 500…510, y 0…200.
    fn two_rooms(door: Option<GapDoor>, open: f32) -> HullGraph {
        HullGraph {
            hulls: vec![
                HullNode {
                    rect: rect(0.0, 200.0, 500.0, 200.0),
                    gaps: vec![0],
                },
                HullNode {
                    rect: rect(510.0, 200.0, 990.0, 200.0),
                    gaps: vec![0],
                },
            ],
            gaps: vec![GapNode {
                rect: rect(500.0, 200.0, 10.0, 200.0),
                horizontal: true,
                links: vec![0, 1],
                open,
                door,
            }],
        }
    }

    fn hearing(hull: usize, position: [f32; 2]) -> Hearing {
        Hearing {
            hull: Some(hull),
            position,
            head_in_water: false,
            low_pass: 1.0,
        }
    }

    #[test]
    fn worked_example_8_path_through_a_door() {
        let open = Some(GapDoor {
            open: true,
            amount: 1.0,
            broken: false,
        });
        let g = two_rooms(open, 1.0);
        // 300 px to the door's segment, 400 px from it to the sound.
        let l = hearing(0, [205.0, 100.0]);
        let sound = [905.0, 100.0];
        let d = g.path_distance(0, l.position, 1, sound, 1e9).unwrap();
        assert!((d - 700.0).abs() < 1e-3, "{d}");
        assert!(should_muffle(&g, Some(&l), sound, 500.0, None));
        assert!(!should_muffle(&g, Some(&l), sound, 1000.0, None));
        let closed = two_rooms(
            Some(GapDoor {
                open: false,
                amount: 0.05,
                broken: false,
            }),
            0.05,
        );
        assert!(should_muffle(&closed, Some(&l), sound, 1000.0, None));
        // Still closing but open state ≥ 0.1: passes.
        let closing = two_rooms(
            Some(GapDoor {
                open: false,
                amount: 0.2,
                broken: false,
            }),
            0.2,
        );
        assert!(!should_muffle(&closing, Some(&l), sound, 1000.0, None));
        // Diving suit: low-pass 0.2 → muffled regardless.
        let suit = Hearing {
            low_pass: 0.2,
            ..hearing(1, sound)
        };
        assert!(should_muffle(&g, Some(&suit), sound, 1000.0, None));
    }

    #[test]
    fn gaps_without_doors_and_broken_doors_need_half_open() {
        let l = hearing(0, [205.0, 100.0]);
        let sound = [905.0, 100.0];
        assert!(should_muffle(
            &two_rooms(None, 0.4),
            Some(&l),
            sound,
            1000.0,
            None
        ));
        assert!(!should_muffle(
            &two_rooms(None, 0.5),
            Some(&l),
            sound,
            1000.0,
            None
        ));
        let broken = Some(GapDoor {
            open: false,
            amount: 0.0,
            broken: true,
        });
        assert!(!should_muffle(
            &two_rooms(broken, 1.0),
            Some(&l),
            sound,
            1000.0,
            None
        ));
    }

    #[test]
    fn inside_outside_and_no_character() {
        let g = two_rooms(None, 1.0);
        let outside = [5000.0, 5000.0];
        assert!(!should_muffle(&g, None, outside, 10.0, None));
        let inside = hearing(0, [100.0, 100.0]);
        assert!(should_muffle(&g, Some(&inside), outside, 1e6, None));
        let out = Hearing {
            hull: None,
            ..hearing(0, outside)
        };
        assert!(!should_muffle(&g, Some(&out), [6000.0, 5000.0], 1e6, None));
        assert!(should_muffle(&g, Some(&out), [100.0, 100.0], 1e6, None));
        // Same hull: straight distance against the range.
        assert!(!should_muffle(
            &g,
            Some(&inside),
            [400.0, 100.0],
            400.0,
            None
        ));
        assert!(should_muffle(
            &g,
            Some(&inside),
            [400.0, 100.0],
            200.0,
            None
        ));
    }

    #[test]
    fn head_in_water_muffles_everything() {
        let g = two_rooms(None, 1.0);
        let l = Hearing {
            head_in_water: true,
            ..hearing(0, [100.0, 100.0])
        };
        assert!(should_muffle(&g, Some(&l), [101.0, 100.0], 1000.0, None));
    }

    #[test]
    fn low_pass_recovers_in_five_updates() {
        let mut m = 0.2;
        let mut values = Vec::new();
        for _ in 0..5 {
            m = recover_low_pass(m);
            values.push(m);
        }
        assert!(values[3] < 0.5 && values[4] > 0.5, "{values:?}");
    }

    #[test]
    fn hull_lookup_is_inclusive_and_tries_the_guess() {
        let g = two_rooms(None, 1.0);
        assert_eq!(g.hull_at([500.0, 0.0], None), Some(0));
        assert_eq!(g.hull_at([510.0, 200.0], Some(1)), Some(1));
        assert_eq!(g.hull_at([505.0, 100.0], None), None);
    }
}
