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

//! Broad phase (Box2D `b2BroadPhase`): a dynamic tree plus a move buffer.
//!
//! Rules: docs/specs/physics.md §4.2 D3 (pairs in discovery order, not
//! sorted), D4 (16-bit packed duplicate key), D7 (owner-tag skip, in the tree)
//! and D8 (the caller's body-level pre-filter).

use rustc_hash::FxHashSet;

use super::dynamic_tree::DynamicTree;
use super::{Aabb, RayCastInput, test_overlap_aabb};
use crate::math::Vec2;

/// Null proxy id.
pub const NULL_PROXY: i32 = -1;

/// The broad phase. `T` is the per-proxy user data.
#[derive(Clone, Debug)]
pub struct BroadPhase<T: Copy + Default> {
    tree: DynamicTree<T>,
    proxy_count: usize,
    move_buffer: Vec<i32>,
}

impl<T: Copy + Default> Default for BroadPhase<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default> BroadPhase<T> {
    /// An empty broad phase.
    pub fn new() -> Self {
        BroadPhase {
            tree: DynamicTree::new(),
            proxy_count: 0,
            move_buffer: Vec::with_capacity(16),
        }
    }

    /// Creates a proxy owned by `owner` (the body tag used by D7) and buffers it
    /// for the next pair search.
    pub fn create_proxy(&mut self, aabb: &Aabb, user_data: T, owner: u64) -> i32 {
        let proxy_id = self.tree.create_proxy(aabb, user_data, owner);
        self.proxy_count += 1;
        self.buffer_move(proxy_id);
        proxy_id
    }

    /// Destroys a proxy and drops it from the move buffer.
    pub fn destroy_proxy(&mut self, proxy_id: i32) {
        self.unbuffer_move(proxy_id);
        self.proxy_count -= 1;
        self.tree.destroy_proxy(proxy_id);
    }

    /// Moves a proxy; it is buffered when it left its fat AABB.
    pub fn move_proxy(&mut self, proxy_id: i32, aabb: &Aabb, displacement: Vec2) {
        if self.tree.move_proxy(proxy_id, aabb, displacement) {
            self.buffer_move(proxy_id);
        }
    }

    /// Buffers a proxy so that the next pair search queries it.
    pub fn touch_proxy(&mut self, proxy_id: i32) {
        self.buffer_move(proxy_id);
    }

    /// Fat AABB of a proxy.
    pub fn fat_aabb(&self, proxy_id: i32) -> &Aabb {
        self.tree.fat_aabb(proxy_id)
    }

    /// User data of a proxy.
    pub fn user_data(&self, proxy_id: i32) -> T {
        self.tree.user_data(proxy_id)
    }

    /// True when the fat AABBs of two proxies overlap.
    pub fn test_overlap(&self, proxy_id_a: i32, proxy_id_b: i32) -> bool {
        test_overlap_aabb(
            self.tree.fat_aabb(proxy_id_a),
            self.tree.fat_aabb(proxy_id_b),
        )
    }

    /// Number of live proxies.
    pub fn proxy_count(&self) -> usize {
        self.proxy_count
    }

    /// The tree (read-only).
    pub fn tree(&self) -> &DynamicTree<T> {
        &self.tree
    }

    /// The proxies waiting for the next pair search, in buffer order.
    pub fn move_buffer(&self) -> &[i32] {
        &self.move_buffer
    }

    fn buffer_move(&mut self, proxy_id: i32) {
        self.move_buffer.push(proxy_id);
    }

    fn unbuffer_move(&mut self, proxy_id: i32) {
        for p in &mut self.move_buffer {
            if *p == proxy_id {
                *p = NULL_PROXY;
            }
        }
    }

    /// Finds new pairs for every buffered proxy and empties the buffer. Pairs
    /// are returned as `(user data of the lower id, user data of the higher id)`.
    ///
    /// `prefilter(query, candidate)` may drop a candidate before it is recorded
    /// (the world uses it for the body-level masks, D8).
    ///
    /// Matches original behaviour (D3): no sorting — pairs come in discovery
    /// order (move-buffer order, then tree query order) and the first discovery
    /// of a pair wins. Duplicates are detected with the key
    /// `lower + higher · 65536` (D4), which collides once a proxy id reaches
    /// 65 536 and then silently drops a real pair, as in the original.
    pub fn update_pairs(&mut self, mut prefilter: impl FnMut(T, T) -> bool) -> Vec<(T, T)> {
        let mut pairs = Vec::new();
        let mut seen: FxHashSet<u64> = FxHashSet::default();
        for i in 0..self.move_buffer.len() {
            let query_proxy_id = self.move_buffer[i];
            if query_proxy_id == NULL_PROXY {
                continue;
            }
            let Some(owner) = self.tree.node_tag(query_proxy_id) else {
                continue;
            };
            let query_data = self.tree.user_data(query_proxy_id);
            // Query with the fat AABB so pairs that may touch later are not missed.
            let fat_aabb = *self.tree.fat_aabb(query_proxy_id);
            let tree = &self.tree;
            tree.query_pairs(&fat_aabb, owner, |proxy_id| {
                // A proxy cannot form a pair with itself.
                if proxy_id == query_proxy_id {
                    return true;
                }
                let leaf_data = tree.user_data(proxy_id);
                if !prefilter(query_data, leaf_data) {
                    return true;
                }
                let lower = proxy_id.min(query_proxy_id);
                let higher = proxy_id.max(query_proxy_id);
                let key = lower as u64 + higher as u64 * 65_536;
                if seen.insert(key) {
                    pairs.push((tree.user_data(lower), tree.user_data(higher)));
                }
                true
            });
        }
        self.move_buffer.clear();
        pairs
    }

    /// Visits every proxy whose fat AABB overlaps `aabb` (tags are ignored).
    pub fn query(&self, aabb: &Aabb, callback: impl FnMut(i32) -> bool) {
        self.tree.query(aabb, callback);
    }

    /// Ray cast against the proxies (see [`DynamicTree::ray_cast`]).
    pub fn ray_cast(&self, input: &RayCastInput, callback: impl FnMut(&RayCastInput, i32) -> f32) {
        self.tree.ray_cast(input, callback);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb(x: f32, y: f32) -> Aabb {
        Aabb::new(Vec2::new(x, y), Vec2::new(x + 1.0, y + 1.0))
    }

    #[test]
    fn pairs_come_in_discovery_order_without_duplicates() {
        let mut bp: BroadPhase<u32> = BroadPhase::new();
        // Three overlapping proxies of three owners.
        let a = bp.create_proxy(&aabb(0.0, 0.0), 10, 1);
        let b = bp.create_proxy(&aabb(0.5, 0.0), 11, 2);
        let c = bp.create_proxy(&aabb(0.25, 0.5), 12, 3);
        assert_eq!((a, b, c), (0, 1, 3));
        let pairs = bp.update_pairs(|_, _| true);
        // Every pair once, reported (lower id, higher id), first discovery wins.
        assert_eq!(pairs.len(), 3);
        let mut sorted = pairs.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![(10, 11), (10, 12), (11, 12)]);
        assert!(bp.move_buffer().is_empty());
        // Discovery order is reproducible.
        let mut bp2: BroadPhase<u32> = BroadPhase::new();
        bp2.create_proxy(&aabb(0.0, 0.0), 10, 1);
        bp2.create_proxy(&aabb(0.5, 0.0), 11, 2);
        bp2.create_proxy(&aabb(0.25, 0.5), 12, 3);
        assert_eq!(bp2.update_pairs(|_, _| true), pairs);
    }

    #[test]
    fn same_owner_proxies_do_not_pair() {
        let mut bp: BroadPhase<u32> = BroadPhase::new();
        bp.create_proxy(&aabb(0.0, 0.0), 1, 7);
        bp.create_proxy(&aabb(0.5, 0.0), 2, 7);
        assert!(bp.update_pairs(|_, _| true).is_empty());
    }

    #[test]
    fn prefilter_drops_candidates() {
        let mut bp: BroadPhase<u32> = BroadPhase::new();
        bp.create_proxy(&aabb(0.0, 0.0), 1, 1);
        bp.create_proxy(&aabb(0.5, 0.0), 2, 2);
        assert!(bp.update_pairs(|_, _| false).is_empty());
    }

    #[test]
    fn destroyed_proxies_leave_the_move_buffer() {
        let mut bp: BroadPhase<u32> = BroadPhase::new();
        let a = bp.create_proxy(&aabb(0.0, 0.0), 1, 1);
        bp.create_proxy(&aabb(5.0, 0.0), 2, 2);
        bp.destroy_proxy(a);
        assert_eq!(bp.move_buffer()[0], NULL_PROXY);
        assert!(bp.update_pairs(|_, _| true).is_empty());
        assert_eq!(bp.proxy_count(), 1);
    }

    #[test]
    fn packed_key_collides_past_65536() {
        // The key itself: pairs (65 536 + a, b) and (a, b + 1) collide (D4).
        let key = |lower: u64, higher: u64| lower + higher * 65_536;
        assert_eq!(key(65_536 + 3, 70_000), key(3, 70_001));
    }
}
