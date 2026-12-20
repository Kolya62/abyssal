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

//! Dynamic AABB tree (Box2D `b2DynamicTree`) with the original's insertion
//! rule and owner tags.
//!
//! Rules: docs/specs/physics.md §4.2 D1 (fat margin 0.2), D6 (insertion stop
//! rule), D7 (owner tags that are never cleared, subtree skip in pair
//! queries), §5 (node pool: 16 nodes, doubling, free list last-freed-first).

use super::{Aabb, RayCastInput, test_overlap_aabb};
use crate::math::{Vec2, abs, abs_v, cross_sv, dot, max_v, min_v};
use crate::settings::{AABB_EXTENSION, AABB_MULTIPLIER};

/// Null node index.
pub const NULL_NODE: i32 = -1;

#[derive(Clone, Copy, Debug)]
struct TreeNode<T> {
    aabb: Aabb,
    user_data: T,
    /// Parent index, or the next free node while on the free list.
    parent_or_next: i32,
    child1: i32,
    child2: i32,
    /// Leaf = 0, free node = −1.
    height: i32,
    /// Matches original behaviour (D7): the owner tag of the last proxy placed
    /// on this node. Set when a proxy is created and never cleared; with this
    /// pool's allocation order such a node is only ever reused as a leaf, which
    /// overwrites the tag, so it never changes results.
    tag: Option<u64>,
}

impl<T> TreeNode<T> {
    #[inline]
    fn is_leaf(&self) -> bool {
        self.child1 == NULL_NODE
    }
}

/// A dynamic AABB tree. Proxies are leaves addressed by node index.
#[derive(Clone, Debug)]
pub struct DynamicTree<T: Copy + Default> {
    root: i32,
    nodes: Vec<TreeNode<T>>,
    node_count: usize,
    free_list: i32,
    insertion_count: usize,
}

impl<T: Copy + Default> Default for DynamicTree<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default> DynamicTree<T> {
    /// An empty tree with a pool of 16 nodes.
    pub fn new() -> Self {
        let capacity = 16;
        let mut nodes = Vec::with_capacity(capacity);
        for i in 0..capacity {
            nodes.push(TreeNode {
                aabb: Aabb::default(),
                user_data: T::default(),
                parent_or_next: if i + 1 < capacity {
                    (i + 1) as i32
                } else {
                    NULL_NODE
                },
                child1: NULL_NODE,
                child2: NULL_NODE,
                height: -1,
                tag: None,
            });
        }
        DynamicTree {
            root: NULL_NODE,
            nodes,
            node_count: 0,
            free_list: 0,
            insertion_count: 0,
        }
    }

    fn allocate_node(&mut self) -> i32 {
        if self.free_list == NULL_NODE {
            // Grow the pool; the free list continues at the old count.
            let old_capacity = self.nodes.len();
            let capacity = old_capacity * 2;
            for i in old_capacity..capacity {
                self.nodes.push(TreeNode {
                    aabb: Aabb::default(),
                    user_data: T::default(),
                    parent_or_next: if i + 1 < capacity {
                        (i + 1) as i32
                    } else {
                        NULL_NODE
                    },
                    child1: NULL_NODE,
                    child2: NULL_NODE,
                    height: -1,
                    tag: None,
                });
            }
            self.free_list = self.node_count as i32;
        }
        let node_id = self.free_list;
        let node = &mut self.nodes[node_id as usize];
        self.free_list = node.parent_or_next;
        node.parent_or_next = NULL_NODE;
        node.child1 = NULL_NODE;
        node.child2 = NULL_NODE;
        node.height = 0;
        node.user_data = T::default();
        // The tag is deliberately left as it was (D7).
        self.node_count += 1;
        node_id
    }

    fn free_node(&mut self, node_id: i32) {
        let node = &mut self.nodes[node_id as usize];
        node.parent_or_next = self.free_list;
        node.height = -1;
        self.free_list = node_id;
        self.node_count -= 1;
    }

    /// Creates a leaf for `aabb` (fattened by [`AABB_EXTENSION`]) owned by `tag`.
    pub fn create_proxy(&mut self, aabb: &Aabb, user_data: T, tag: u64) -> i32 {
        let proxy_id = self.allocate_node();
        let r = Vec2::new(AABB_EXTENSION, AABB_EXTENSION);
        let node = &mut self.nodes[proxy_id as usize];
        node.aabb = Aabb::new(aabb.lower_bound - r, aabb.upper_bound + r);
        node.user_data = user_data;
        node.height = 0;
        node.tag = Some(tag);
        self.insert_leaf(proxy_id);
        proxy_id
    }

    /// Removes a leaf.
    pub fn destroy_proxy(&mut self, proxy_id: i32) {
        self.remove_leaf(proxy_id);
        self.free_node(proxy_id);
    }

    /// Moves a leaf. Returns true when it had to be re-inserted (its fat AABB
    /// no longer contained `aabb`).
    pub fn move_proxy(&mut self, proxy_id: i32, aabb: &Aabb, displacement: Vec2) -> bool {
        if self.nodes[proxy_id as usize].aabb.contains(aabb) {
            return false;
        }
        self.remove_leaf(proxy_id);

        // Extend the AABB.
        let r = Vec2::new(AABB_EXTENSION, AABB_EXTENSION);
        let mut b = Aabb::new(aabb.lower_bound - r, aabb.upper_bound + r);

        // Predict the displacement.
        let d = AABB_MULTIPLIER * displacement;
        if d.x < 0.0 {
            b.lower_bound.x += d.x;
        } else {
            b.upper_bound.x += d.x;
        }
        if d.y < 0.0 {
            b.lower_bound.y += d.y;
        } else {
            b.upper_bound.y += d.y;
        }

        self.nodes[proxy_id as usize].aabb = b;
        self.insert_leaf(proxy_id);
        true
    }

    /// User data of a proxy.
    #[inline]
    pub fn user_data(&self, proxy_id: i32) -> T {
        self.nodes[proxy_id as usize].user_data
    }

    /// Fat AABB of a proxy.
    #[inline]
    pub fn fat_aabb(&self, proxy_id: i32) -> &Aabb {
        &self.nodes[proxy_id as usize].aabb
    }

    /// The owner tag currently stored on a node (for tests of D7).
    pub fn node_tag(&self, node_id: i32) -> Option<u64> {
        self.nodes.get(node_id as usize).and_then(|n| n.tag)
    }

    /// Number of allocated nodes (leaves and internal nodes).
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Size of the node pool.
    pub fn capacity(&self) -> usize {
        self.nodes.len()
    }

    /// The root node index ([`NULL_NODE`] when empty).
    pub fn root(&self) -> i32 {
        self.root
    }

    /// The children of a node (both [`NULL_NODE`] for a leaf).
    pub fn children(&self, node_id: i32) -> (i32, i32) {
        let n = &self.nodes[node_id as usize];
        (n.child1, n.child2)
    }

    fn insert_leaf(&mut self, leaf: i32) {
        self.insertion_count += 1;

        if self.root == NULL_NODE {
            self.root = leaf;
            self.nodes[leaf as usize].parent_or_next = NULL_NODE;
            return;
        }

        // Find the best sibling for this node.
        let leaf_aabb = self.nodes[leaf as usize].aabb;
        let mut index = self.root;
        while !self.nodes[index as usize].is_leaf() {
            let node = &self.nodes[index as usize];
            let child1 = node.child1;
            let child2 = node.child2;

            let area = node.aabb.perimeter();

            let combined_aabb = Aabb::combine(&node.aabb, &leaf_aabb);
            let combined_area = combined_aabb.perimeter();

            // Cost of creating a new parent for this node and the new leaf.
            let cost = 2.0 * combined_area;

            // Minimum cost of pushing the leaf further down the tree.
            let inheritance_cost = 2.0 * (combined_area - area);

            let cost1 = self.descend_cost(child1, &leaf_aabb, inheritance_cost);
            let cost2 = self.descend_cost(child2, &leaf_aabb, inheritance_cost);

            // Matches original behaviour (D6): stop here only if the new parent
            // is cheaper than child 1 and child 1 is cheaper than child 2.
            if cost < cost1 && cost1 < cost2 {
                break;
            }

            // Descend into the cheaper child (child 2 on ties).
            index = if cost1 < cost2 { child1 } else { child2 };
        }

        let sibling = index;

        // Create a new parent.
        let old_parent = self.nodes[sibling as usize].parent_or_next;
        let new_parent = self.allocate_node();
        let sibling_aabb = self.nodes[sibling as usize].aabb;
        let sibling_height = self.nodes[sibling as usize].height;
        {
            let np = &mut self.nodes[new_parent as usize];
            np.parent_or_next = old_parent;
            np.user_data = T::default();
            np.aabb = Aabb::combine(&leaf_aabb, &sibling_aabb);
            np.height = sibling_height + 1;
            np.child1 = sibling;
            np.child2 = leaf;
        }

        if old_parent != NULL_NODE {
            // The sibling was not the root.
            let op = &mut self.nodes[old_parent as usize];
            if op.child1 == sibling {
                op.child1 = new_parent;
            } else {
                op.child2 = new_parent;
            }
        } else {
            // The sibling was the root.
            self.root = new_parent;
        }
        self.nodes[sibling as usize].parent_or_next = new_parent;
        self.nodes[leaf as usize].parent_or_next = new_parent;

        // Walk back up fixing heights and AABBs.
        let mut index = self.nodes[leaf as usize].parent_or_next;
        while index != NULL_NODE {
            index = self.balance(index);
            self.refit(index);
            index = self.nodes[index as usize].parent_or_next;
        }
    }

    fn descend_cost(&self, child: i32, leaf_aabb: &Aabb, inheritance_cost: f32) -> f32 {
        let c = &self.nodes[child as usize];
        let aabb = Aabb::combine(leaf_aabb, &c.aabb);
        if c.is_leaf() {
            aabb.perimeter() + inheritance_cost
        } else {
            let old_area = c.aabb.perimeter();
            let new_area = aabb.perimeter();
            (new_area - old_area) + inheritance_cost
        }
    }

    fn refit(&mut self, index: i32) {
        let (child1, child2) = {
            let n = &self.nodes[index as usize];
            (n.child1, n.child2)
        };
        let (h1, a1) = (
            self.nodes[child1 as usize].height,
            self.nodes[child1 as usize].aabb,
        );
        let (h2, a2) = (
            self.nodes[child2 as usize].height,
            self.nodes[child2 as usize].aabb,
        );
        let n = &mut self.nodes[index as usize];
        n.height = 1 + h1.max(h2);
        n.aabb = Aabb::combine(&a1, &a2);
    }

    fn remove_leaf(&mut self, leaf: i32) {
        if leaf == self.root {
            self.root = NULL_NODE;
            return;
        }

        let parent = self.nodes[leaf as usize].parent_or_next;
        let grand_parent = self.nodes[parent as usize].parent_or_next;
        let sibling = if self.nodes[parent as usize].child1 == leaf {
            self.nodes[parent as usize].child2
        } else {
            self.nodes[parent as usize].child1
        };

        if grand_parent != NULL_NODE {
            // Destroy the parent and connect the sibling to the grandparent.
            {
                let gp = &mut self.nodes[grand_parent as usize];
                if gp.child1 == parent {
                    gp.child1 = sibling;
                } else {
                    gp.child2 = sibling;
                }
            }
            self.nodes[sibling as usize].parent_or_next = grand_parent;
            self.free_node(parent);

            // Adjust ancestor bounds.
            let mut index = grand_parent;
            while index != NULL_NODE {
                index = self.balance(index);
                let (child1, child2) = {
                    let n = &self.nodes[index as usize];
                    (n.child1, n.child2)
                };
                let (h1, a1) = (
                    self.nodes[child1 as usize].height,
                    self.nodes[child1 as usize].aabb,
                );
                let (h2, a2) = (
                    self.nodes[child2 as usize].height,
                    self.nodes[child2 as usize].aabb,
                );
                let n = &mut self.nodes[index as usize];
                n.aabb = Aabb::combine(&a1, &a2);
                n.height = 1 + h1.max(h2);
                index = n.parent_or_next;
            }
        } else {
            self.root = sibling;
            self.nodes[sibling as usize].parent_or_next = NULL_NODE;
            self.free_node(parent);
        }
    }

    /// Performs a left or right rotation if node `i_a` is imbalanced; returns
    /// the new root of the subtree.
    fn balance(&mut self, i_a: i32) -> i32 {
        let a = self.nodes[i_a as usize];
        if a.is_leaf() || a.height < 2 {
            return i_a;
        }

        let i_b = a.child1;
        let i_c = a.child2;
        let b = self.nodes[i_b as usize];
        let c = self.nodes[i_c as usize];

        let balance = c.height - b.height;

        // Rotate C up.
        if balance > 1 {
            let i_f = c.child1;
            let i_g = c.child2;
            let f = self.nodes[i_f as usize];
            let g = self.nodes[i_g as usize];

            // Swap A and C.
            let c_parent = a.parent_or_next;
            self.nodes[i_c as usize].child1 = i_a;
            self.nodes[i_c as usize].parent_or_next = c_parent;
            self.nodes[i_a as usize].parent_or_next = i_c;

            // A's old parent points to C.
            if c_parent != NULL_NODE {
                let p = &mut self.nodes[c_parent as usize];
                if p.child1 == i_a {
                    p.child1 = i_c;
                } else {
                    p.child2 = i_c;
                }
            } else {
                self.root = i_c;
            }

            // Rotate.
            if f.height > g.height {
                self.nodes[i_c as usize].child2 = i_f;
                self.nodes[i_a as usize].child2 = i_g;
                self.nodes[i_g as usize].parent_or_next = i_a;
                let a_aabb = Aabb::combine(&b.aabb, &g.aabb);
                let a_height = 1 + b.height.max(g.height);
                self.nodes[i_a as usize].aabb = a_aabb;
                self.nodes[i_a as usize].height = a_height;
                self.nodes[i_c as usize].aabb = Aabb::combine(&a_aabb, &f.aabb);
                self.nodes[i_c as usize].height = 1 + a_height.max(f.height);
            } else {
                self.nodes[i_c as usize].child2 = i_g;
                self.nodes[i_a as usize].child2 = i_f;
                self.nodes[i_f as usize].parent_or_next = i_a;
                let a_aabb = Aabb::combine(&b.aabb, &f.aabb);
                let a_height = 1 + b.height.max(f.height);
                self.nodes[i_a as usize].aabb = a_aabb;
                self.nodes[i_a as usize].height = a_height;
                self.nodes[i_c as usize].aabb = Aabb::combine(&a_aabb, &g.aabb);
                self.nodes[i_c as usize].height = 1 + a_height.max(g.height);
            }
            return i_c;
        }

        // Rotate B up.
        if balance < -1 {
            let i_d = b.child1;
            let i_e = b.child2;
            let d = self.nodes[i_d as usize];
            let e = self.nodes[i_e as usize];

            // Swap A and B.
            let b_parent = a.parent_or_next;
            self.nodes[i_b as usize].child1 = i_a;
            self.nodes[i_b as usize].parent_or_next = b_parent;
            self.nodes[i_a as usize].parent_or_next = i_b;

            // A's old parent points to B.
            if b_parent != NULL_NODE {
                let p = &mut self.nodes[b_parent as usize];
                if p.child1 == i_a {
                    p.child1 = i_b;
                } else {
                    p.child2 = i_b;
                }
            } else {
                self.root = i_b;
            }

            // Rotate.
            if d.height > e.height {
                self.nodes[i_b as usize].child2 = i_d;
                self.nodes[i_a as usize].child1 = i_e;
                self.nodes[i_e as usize].parent_or_next = i_a;
                let a_aabb = Aabb::combine(&c.aabb, &e.aabb);
                let a_height = 1 + c.height.max(e.height);
                self.nodes[i_a as usize].aabb = a_aabb;
                self.nodes[i_a as usize].height = a_height;
                self.nodes[i_b as usize].aabb = Aabb::combine(&a_aabb, &d.aabb);
                self.nodes[i_b as usize].height = 1 + a_height.max(d.height);
            } else {
                self.nodes[i_b as usize].child2 = i_e;
                self.nodes[i_a as usize].child1 = i_d;
                self.nodes[i_d as usize].parent_or_next = i_a;
                let a_aabb = Aabb::combine(&c.aabb, &d.aabb);
                let a_height = 1 + c.height.max(d.height);
                self.nodes[i_a as usize].aabb = a_aabb;
                self.nodes[i_a as usize].height = a_height;
                self.nodes[i_b as usize].aabb = Aabb::combine(&a_aabb, &e.aabb);
                self.nodes[i_b as usize].height = 1 + a_height.max(e.height);
            }
            return i_b;
        }

        i_a
    }

    /// Visits every leaf whose fat AABB overlaps `aabb` (depth first; a node's
    /// second child is visited before its first). The callback returns false
    /// to stop.
    pub fn query(&self, aabb: &Aabb, mut callback: impl FnMut(i32) -> bool) {
        let mut stack: Vec<i32> = Vec::with_capacity(256);
        stack.push(self.root);
        while let Some(node_id) = stack.pop() {
            if node_id == NULL_NODE {
                continue;
            }
            let node = &self.nodes[node_id as usize];
            if test_overlap_aabb(&node.aabb, aabb) {
                if node.is_leaf() {
                    if !callback(node_id) {
                        return;
                    }
                } else {
                    stack.push(node.child1);
                    stack.push(node.child2);
                }
            }
        }
    }

    /// The pair-search query: like [`DynamicTree::query`], but every node (leaf
    /// or internal) whose owner tag equals `owner` is skipped together with its
    /// subtree.
    ///
    /// Matches original behaviour (D7). With this pool's allocation order a node
    /// that was a leaf is only reused as a leaf, so internal nodes never carry a
    /// tag and the skip only hides the owner's own leaves (harmless, physics.md
    /// D7). Internal nodes are still checked so a stale tag would behave like
    /// the original's.
    pub fn query_pairs(&self, aabb: &Aabb, owner: u64, mut callback: impl FnMut(i32) -> bool) {
        let mut stack: Vec<i32> = Vec::with_capacity(256);
        stack.push(self.root);
        while let Some(node_id) = stack.pop() {
            if node_id == NULL_NODE {
                continue;
            }
            let node = &self.nodes[node_id as usize];
            if node.tag == Some(owner) {
                continue;
            }
            if test_overlap_aabb(&node.aabb, aabb) {
                if node.is_leaf() {
                    if !callback(node_id) {
                        return;
                    }
                } else {
                    stack.push(node.child1);
                    stack.push(node.child2);
                }
            }
        }
    }

    /// Ray cast against the leaves. The callback gets the clipped input and a
    /// proxy and returns the new max fraction: 0 stops, a negative value
    /// ignores the proxy, a positive value clips the ray.
    pub fn ray_cast(
        &self,
        input: &RayCastInput,
        mut callback: impl FnMut(&RayCastInput, i32) -> f32,
    ) {
        let p1 = input.p1;
        let p2 = input.p2;
        let mut r = p2 - p1;
        if r.length_squared() <= 0.0 {
            return;
        }
        r.normalize();

        // v is perpendicular to the segment.
        let v = cross_sv(1.0, r);
        let abs_v = abs_v(v);

        let mut max_fraction = input.max_fraction;

        // Bounding box of the segment.
        let mut segment_aabb = {
            let t = p1 + max_fraction * (p2 - p1);
            Aabb::new(min_v(p1, t), max_v(p1, t))
        };

        let mut stack: Vec<i32> = Vec::with_capacity(256);
        stack.push(self.root);
        while let Some(node_id) = stack.pop() {
            if node_id == NULL_NODE {
                continue;
            }
            let node = &self.nodes[node_id as usize];
            if !test_overlap_aabb(&node.aabb, &segment_aabb) {
                continue;
            }

            // Separating axis for the segment.
            let c = node.aabb.center();
            let h = node.aabb.extents();
            let separation = abs(dot(v, p1 - c)) - dot(abs_v, h);
            if separation > 0.0 {
                continue;
            }

            if node.is_leaf() {
                let sub_input = RayCastInput {
                    p1: input.p1,
                    p2: input.p2,
                    max_fraction,
                };
                let value = callback(&sub_input, node_id);
                if value == 0.0 {
                    // The client terminated the ray cast.
                    return;
                }
                if value > 0.0 {
                    // Update the segment bounding box.
                    max_fraction = value;
                    let t = p1 + max_fraction * (p2 - p1);
                    segment_aabb = Aabb::new(min_v(p1, t), max_v(p1, t));
                }
            } else {
                stack.push(node.child1);
                stack.push(node.child2);
            }
        }
    }

    /// Checks parent links, heights and AABBs (tests and debugging).
    pub fn validate(&self) -> bool {
        if self.root == NULL_NODE {
            return true;
        }
        self.nodes[self.root as usize].parent_or_next == NULL_NODE && self.validate_node(self.root)
    }

    fn validate_node(&self, index: i32) -> bool {
        let node = &self.nodes[index as usize];
        if node.is_leaf() {
            return node.child2 == NULL_NODE && node.height == 0;
        }
        let (c1, c2) = (node.child1, node.child2);
        let n1 = &self.nodes[c1 as usize];
        let n2 = &self.nodes[c2 as usize];
        if n1.parent_or_next != index || n2.parent_or_next != index {
            return false;
        }
        if node.height != 1 + n1.height.max(n2.height) {
            return false;
        }
        if node.aabb != Aabb::combine(&n1.aabb, &n2.aabb) {
            return false;
        }
        self.validate_node(c1) && self.validate_node(c2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb(x: f32, y: f32) -> Aabb {
        Aabb::new(Vec2::new(x, y), Vec2::new(x + 1.0, y + 1.0))
    }

    #[test]
    fn fat_margin_is_point_two() {
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let id = t.create_proxy(&aabb(0.0, 0.0), 7, 1);
        let fat = t.fat_aabb(id);
        assert!((fat.lower_bound.x + 0.2).abs() < 1e-6);
        assert!((fat.upper_bound.x - 1.2).abs() < 1e-6);
        assert_eq!(t.user_data(id), 7);
        // Small moves stay inside the fat box.
        assert!(!t.move_proxy(
            id,
            &Aabb::new(Vec2::new(0.1, 0.0), Vec2::new(1.1, 1.0)),
            Vec2::new(0.1, 0.0)
        ));
        assert!(t.move_proxy(id, &aabb(3.0, 0.0), Vec2::new(3.0, 0.0)));
        // Displacement prediction extends the moving side by 2·d.
        assert!((t.fat_aabb(id).upper_bound.x - (4.2 + 6.0)).abs() < 1e-5);
    }

    #[test]
    fn many_proxies_keep_the_tree_valid_and_grow_the_pool() {
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let mut ids = Vec::new();
        for i in 0..40 {
            ids.push(t.create_proxy(&aabb(i as f32 * 1.5, (i % 3) as f32), i, i as u64));
            assert!(t.validate());
        }
        assert!(t.capacity() >= 79);
        for (k, id) in ids.iter().enumerate() {
            if k % 2 == 0 {
                t.destroy_proxy(*id);
                assert!(t.validate());
            }
        }
        let mut hits = Vec::new();
        t.query(&aabb(1.5, 1.0), |id| {
            hits.push(t.user_data(id));
            true
        });
        hits.sort_unstable();
        assert_eq!(hits, vec![1]);
    }

    #[test]
    fn free_list_reuses_the_last_freed_node_first() {
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let a = t.create_proxy(&aabb(0.0, 0.0), 0, 1);
        assert_eq!(a, 0);
        let b = t.create_proxy(&aabb(5.0, 0.0), 0, 2);
        // b = 1, its new parent = 2.
        assert_eq!(b, 1);
        t.destroy_proxy(b);
        // Freed: node 2 (parent) first, then node 1 (b). Last freed is reused first.
        let c = t.create_proxy(&aabb(9.0, 0.0), 0, 3);
        assert_eq!(c, 1);
    }

    #[test]
    fn insertion_stop_rule_d6() {
        // Root with two leaf children; insert a leaf for which creating a parent
        // at the root is cheaper than descending into child 2, but child 1 is
        // more expensive than child 2. Box2D would stop at the root; the fork
        // descends into child 2.
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let a = t.create_proxy(&Aabb::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)), 0, 1);
        let b = t.create_proxy(&Aabb::new(Vec2::new(20.0, 0.0), Vec2::new(21.0, 1.0)), 0, 2);
        let root = t.root();
        assert_eq!(t.children(root), (a, b));
        let c = t.create_proxy(&Aabb::new(Vec2::new(21.5, 0.0), Vec2::new(22.0, 0.5)), 0, 3);
        // c became the sibling of b, not of the root.
        let (r1, r2) = t.children(t.root());
        assert_eq!(r1, a);
        assert_eq!(t.children(r2), (b, c));
        assert!(t.validate());
    }

    #[test]
    fn owner_tags_skip_subtrees_in_pair_queries_d7() {
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let a = t.create_proxy(&aabb(0.0, 0.0), 0, 1);
        let b = t.create_proxy(&aabb(0.5, 0.0), 0, 2);
        let c = t.create_proxy(&aabb(0.7, 0.2), 0, 3);
        // Owner 1 never sees its own leaf.
        let mut seen = Vec::new();
        t.query_pairs(t.fat_aabb(a), 1, |id| {
            seen.push(id);
            true
        });
        assert!(!seen.contains(&a) && seen.contains(&b) && seen.contains(&c));
        // A tag on an internal node hides its whole subtree from that owner,
        // while plain queries ignore tags.
        let root = t.root();
        let (r1, r2) = t.children(root);
        let internal = if t.children(r1).0 != NULL_NODE {
            r1
        } else {
            r2
        };
        t.nodes[internal as usize].tag = Some(9);
        let mut hidden = Vec::new();
        t.query_pairs(&aabb(0.0, 0.0), 9, |id| {
            hidden.push(id);
            true
        });
        let (i1, i2) = t.children(internal);
        assert!(!hidden.contains(&i1) && !hidden.contains(&i2));
        let mut all = 0;
        t.query(&aabb(0.0, 0.0), |_| {
            all += 1;
            true
        });
        assert_eq!(all, 3);
    }

    #[test]
    fn freed_leaves_come_back_as_leaves() {
        // Destroying a proxy frees its parent and then the leaf, and creating
        // one takes the leaf and then the parent, so a node that was a leaf is
        // only ever reused as a leaf: stale tags never reach internal nodes
        // through this tree's own operations (physics.md D7: never changes results).
        let mut t: DynamicTree<u32> = DynamicTree::new();
        let mut live: Vec<i32> = Vec::new();
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 8
        };
        for step in 0..2000u32 {
            let r = next() % 10;
            if r < 4 || live.is_empty() {
                let x = (next() % 100) as f32 * 0.3;
                let y = (next() % 100) as f32 * 0.3;
                live.push(t.create_proxy(&aabb(x, y), 0, u64::from(step % 7)));
            } else if r < 7 {
                let k = (next() as usize) % live.len();
                t.destroy_proxy(live.swap_remove(k));
            } else {
                let k = (next() as usize) % live.len();
                let x = (next() % 100) as f32 * 0.3;
                t.move_proxy(live[k], &aabb(x, x), Vec2::new(0.5, -0.5));
            }
            for (i, n) in t.nodes.iter().enumerate() {
                if n.height > 0 {
                    assert_eq!(n.tag, None, "internal node {i} carries a tag");
                }
            }
        }
        assert!(t.validate());
    }
}
