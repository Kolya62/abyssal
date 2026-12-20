// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wire node helpers: grid rounding, cleaning straight runs, where a new
//! node goes, section lengths.
//! Rules: `docs/specs/wiring.md` §7.3, §7.6, §7.9.

/// Matches original behaviour: the node grid is half the submarine grid
/// (16 px) (`wiring.md` §7.6).
pub const NODE_GRID: f32 = 8.0;

/// Rounds a coordinate to the node grid (§7.6): the quotient (v + 8) / 8
/// is rounded half to even, then 8 is taken off again (so exact halves end
/// on odd multiples of 8).
pub fn round_coord(v: f32) -> f32 {
    ((v + NODE_GRID) / NODE_GRID).round_ties_even() * NODE_GRID - NODE_GRID
}

/// Rounds a point to the node grid.
pub fn round_point(p: [f32; 2]) -> [f32; 2] {
    [round_coord(p[0]), round_coord(p[1])]
}

fn sign(v: f32) -> i8 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// Removes redundant inner nodes of straight runs until nothing changes
/// (§7.6 "clean nodes"). Returns whether anything was removed.
pub fn clean(nodes: &mut Vec<[f32; 2]>) -> bool {
    let mut any = false;
    loop {
        let mut removed = false;
        let mut i = nodes.len().saturating_sub(2);
        while i >= 1 && i + 1 < nodes.len() {
            let (p, c, n) = (nodes[i - 1], nodes[i], nodes[i + 1]);
            let vertical = (c[0] - p[0]).abs() <= 1.0
                && (c[0] - n[0]).abs() <= 1.0
                && sign(p[1] - c[1]) != sign(n[1] - c[1]);
            let horizontal = (c[1] - p[1]).abs() <= 1.0
                && (c[1] - n[1]).abs() <= 1.0
                && sign(p[0] - c[0]) != sign(n[0] - c[0]);
            if vertical || horizontal {
                nodes.remove(i);
                removed = true;
            }
            i -= 1;
        }
        if !removed {
            return any;
        }
        any = true;
    }
}

/// Where a node placed at a connected item goes (§7.3 steps 3–4): `None`
/// when it equals the first node or (with ≥ 2 nodes) the last; otherwise
/// `Some(true)` = append, `Some(false)` = insert at the front.
/// `other_end` is the position of the other end's item, when connected.
pub fn node_side(nodes: &[[f32; 2]], node: [f32; 2], other_end: Option<[f32; 2]>) -> Option<bool> {
    if nodes.first() == Some(&node) || (nodes.len() >= 2 && nodes.last() == Some(&node)) {
        return None;
    }
    if nodes.len() < 2 {
        return Some(true);
    }
    let (first, last) = (nodes[0], nodes[nodes.len() - 1]);
    Some(match other_end {
        Some(o) => dist2(first, o) < dist2(last, o),
        None => dist2(last, node) < dist2(first, node),
    })
}

/// Squared distance.
pub fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    dx * dx + dy * dy
}

/// Distance.
pub fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    dist2(a, b).sqrt()
}

/// Total length of the sections (§7.9).
pub fn length(nodes: &[[f32; 2]]) -> f32 {
    nodes.windows(2).map(|w| dist(w[0], w[1])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_rounding_follows_the_offset_formula() {
        assert_eq!(round_coord(125.5), 128.0);
        assert_eq!(round_coord(-696.0), -696.0);
        // Halves: the quotient (p + 8)/8 rounds to even, so p lands on an
        // odd multiple of 8.
        assert_eq!(round_coord(4.0), 8.0);
        assert_eq!(round_coord(12.0), 8.0);
        assert_eq!(round_coord(-4.0), -8.0);
        assert_eq!(round_coord(-12.0), -8.0);
        assert_eq!(round_coord(3.9), 0.0);
    }

    #[test]
    fn cleaning_removes_straight_runs_only() {
        let mut n = vec![[0.0, 0.0], [0.0, 10.0], [0.0, 20.0], [10.0, 20.0]];
        assert!(clean(&mut n));
        assert_eq!(n, vec![[0.0, 0.0], [0.0, 20.0], [10.0, 20.0]]);
        // A turn back (same side) stays.
        let mut n = vec![[0.0, 0.0], [0.0, 10.0], [0.0, 5.0]];
        assert!(!clean(&mut n));
        // The §13.1 path keeps all three.
        let mut n = vec![[-696.0, 128.0], [-480.0, 128.0], [-264.0, 32.0]];
        assert!(!clean(&mut n));
    }

    #[test]
    fn node_side_branches() {
        assert_eq!(node_side(&[], [1.0, 1.0], None), Some(true));
        assert_eq!(node_side(&[[0.0, 0.0]], [0.0, 0.0], None), None);
        let n = [[-696.0, 128.0], [-480.0, 128.0]];
        // Other end at the detector: the first node is closer → append.
        assert_eq!(
            node_side(&n, [-264.0, 32.0], Some([-696.0, 125.5])),
            Some(true)
        );
        // Other end near the last node → front.
        assert_eq!(
            node_side(&n, [-900.0, 0.0], Some([-470.0, 128.0])),
            Some(false)
        );
        // No other end: the last node is closer to the new one → append.
        assert_eq!(node_side(&n, [-400.0, 128.0], None), Some(true));
        assert_eq!(node_side(&n, [-800.0, 128.0], None), Some(false));
        assert_eq!(node_side(&n, [-480.0, 128.0], None), None);
    }

    #[test]
    fn worked_example_length() {
        let n = [[-696.0, 128.0], [-480.0, 128.0], [-264.0, 32.0]];
        assert!((length(&n) - 452.37).abs() < 0.01);
    }
}
