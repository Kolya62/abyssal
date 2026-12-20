// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The order of a job's skills (`character-info.md` §4.1): sorted by the
//! non-PvP minimum level, descending, with the .NET 8 `List<T>.Sort`
//! algorithm (introspective sort, insertion sort up to 16 entries), which
//! is not stable for some sizes. The result decides the roll order of the
//! skills and their save order, so it is reproduced exactly.
//!
//! The algorithm follows the MIT-licensed .NET runtime
//! (`ArraySortHelper<T>`, see `THIRD_PARTY_NOTICES.md`).

use std::cmp::Ordering;

use super::SkillPrefab;

/// Size up to which the introsort switches to insertion sort.
// Matches original behaviour: .NET 8 IntrosortSizeThreshold.
const INSERTION_THRESHOLD: usize = 16;

/// .NET's `float.CompareTo`: a total order where NaN sorts below every
/// number and equals itself.
pub fn net_compare_f32(a: f32, b: f32) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
    }
}

/// Sorts skills by their non-PvP minimum level, descending, in the
/// original's (unstable) order.
pub fn sort_skills(skills: &mut [SkillPrefab]) {
    net_sort_by(skills, &|a: &SkillPrefab, b: &SkillPrefab| {
        net_compare_f32(b.level[0], a.level[0])
    });
}

/// `List<T>.Sort(Comparison<T>)` of .NET 8.
pub fn net_sort_by<T: Clone>(keys: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering) {
    if keys.len() > 1 {
        let depth = 2 * (keys.len().ilog2() as usize + 1);
        intro_sort(keys, depth, cmp);
    }
}

fn swap_if_greater<T>(keys: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering, i: usize, j: usize) {
    if cmp(&keys[i], &keys[j]) == Ordering::Greater {
        keys.swap(i, j);
    }
}

fn intro_sort<T: Clone>(keys: &mut [T], mut depth: usize, cmp: &dyn Fn(&T, &T) -> Ordering) {
    let mut size = keys.len();
    while size > 1 {
        if size <= INSERTION_THRESHOLD {
            match size {
                2 => swap_if_greater(keys, cmp, 0, 1),
                3 => {
                    swap_if_greater(keys, cmp, 0, 1);
                    swap_if_greater(keys, cmp, 0, 2);
                    swap_if_greater(keys, cmp, 1, 2);
                }
                _ => insertion_sort(&mut keys[..size], cmp),
            }
            return;
        }
        if depth == 0 {
            heap_sort(&mut keys[..size], cmp);
            return;
        }
        depth -= 1;
        let p = partition(&mut keys[..size], cmp);
        intro_sort(&mut keys[p + 1..size], depth, cmp);
        size = p;
    }
}

/// Median-of-three pivot, then the partition loop; returns the pivot's
/// final index.
fn partition<T: Clone>(keys: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering) -> usize {
    let hi = keys.len() - 1;
    let middle = hi >> 1;
    swap_if_greater(keys, cmp, 0, middle);
    swap_if_greater(keys, cmp, 0, hi);
    swap_if_greater(keys, cmp, middle, hi);
    let pivot = keys[middle].clone();
    keys.swap(middle, hi - 1);
    let (mut left, mut right) = (0usize, hi - 1);
    while left < right {
        left += 1;
        while cmp(&keys[left], &pivot) == Ordering::Less {
            left += 1;
        }
        right -= 1;
        while cmp(&pivot, &keys[right]) == Ordering::Less {
            right -= 1;
        }
        if left >= right {
            break;
        }
        keys.swap(left, right);
    }
    if left != hi - 1 {
        keys.swap(left, hi - 1);
    }
    left
}

fn insertion_sort<T: Clone>(keys: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering) {
    for i in 0..keys.len().saturating_sub(1) {
        let t = keys[i + 1].clone();
        let mut j = i as isize;
        while j >= 0 && cmp(&t, &keys[j as usize]) == Ordering::Less {
            keys[j as usize + 1] = keys[j as usize].clone();
            j -= 1;
        }
        keys[(j + 1) as usize] = t;
    }
}

fn heap_sort<T: Clone>(keys: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering) {
    let n = keys.len();
    for i in (1..=n >> 1).rev() {
        down_heap(keys, i, n, cmp);
    }
    for i in (2..=n).rev() {
        keys.swap(0, i - 1);
        down_heap(keys, 1, i - 1, cmp);
    }
}

fn down_heap<T: Clone>(keys: &mut [T], mut i: usize, n: usize, cmp: &dyn Fn(&T, &T) -> Ordering) {
    let d = keys[i - 1].clone();
    while i <= n >> 1 {
        let mut child = 2 * i;
        if child < n && cmp(&keys[child - 1], &keys[child]) == Ordering::Less {
            child += 1;
        }
        if cmp(&d, &keys[child - 1]) != Ordering::Less {
            break;
        }
        keys[i - 1] = keys[child - 1].clone();
        i = child;
    }
    keys[i - 1] = d;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: &str, min: f32) -> SkillPrefab {
        SkillPrefab {
            identifier: id.to_owned(),
            level: [min, min + 1.0],
            pvp_level: [min, min + 1.0],
            price_multiplier: 15.0,
            primary: false,
        }
    }

    fn ids(s: &[SkillPrefab]) -> Vec<&str> {
        s.iter().map(|s| s.identifier.as_str()).collect()
    }

    #[test]
    fn two_entries_swap_only_when_smaller_first() {
        let mut s = vec![skill("a", 5.0), skill("b", 10.0)];
        sort_skills(&mut s);
        assert_eq!(ids(&s), ["b", "a"]);
        let mut s = vec![skill("a", 5.0), skill("b", 5.0)];
        sort_skills(&mut s);
        assert_eq!(ids(&s), ["a", "b"]);
    }

    #[test]
    fn three_entries_are_unstable() {
        // §16.2: A (5), B (5), C (10) → C, B, A.
        let mut s = vec![skill("A", 5.0), skill("B", 5.0), skill("C", 10.0)];
        sort_skills(&mut s);
        assert_eq!(ids(&s), ["C", "B", "A"]);
    }

    #[test]
    fn four_to_sixteen_entries_are_stable() {
        // Vanilla-like order with ties keeps XML order.
        let mut s = vec![
            skill("helm", 5.0),
            skill("weapons", 15.0),
            skill("mechanical", 40.0),
            skill("medical", 15.0),
            skill("electrical", 25.0),
        ];
        sort_skills(&mut s);
        assert_eq!(
            ids(&s),
            ["mechanical", "electrical", "weapons", "medical", "helm"]
        );
        // H&H outpostdweller: 10, 10, then five at 5 in XML order.
        let mut s = vec![
            skill("farming", 10.0),
            skill("hospitality", 10.0),
            skill("weapons", 5.0),
            skill("mechanical", 5.0),
            skill("electrical", 5.0),
            skill("medical", 5.0),
            skill("helm", 5.0),
        ];
        sort_skills(&mut s);
        assert_eq!(
            ids(&s),
            [
                "farming",
                "hospitality",
                "weapons",
                "mechanical",
                "electrical",
                "medical",
                "helm"
            ]
        );
    }

    #[test]
    fn nan_sorts_last_in_descending_order() {
        let mut s = vec![
            skill("nan", f32::NAN),
            skill("a", 1.0),
            skill("b", 2.0),
            skill("c", -1.0),
        ];
        sort_skills(&mut s);
        assert_eq!(ids(&s), ["b", "a", "c", "nan"]);
    }

    #[test]
    fn introsort_sorts_large_lists() {
        // 17+ entries go through the partition step; the result must be
        // ordered (ties in an unspecified but deterministic order).
        for n in [17usize, 40, 200] {
            let mut v: Vec<i32> = (0..n as i32).map(|i| (i * 7919) % 23).collect();
            net_sort_by(&mut v, &|a, b| a.cmp(b));
            assert!(v.windows(2).all(|w| w[0] <= w[1]), "{v:?}");
        }
        // Depth limit 0 forces the heap sort.
        let mut v: Vec<i32> = (0..50).map(|i| (i * 31) % 17).collect();
        intro_sort(&mut v, 0, &|a: &i32, b: &i32| a.cmp(b));
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
        // 17 skills with ties: deterministic.
        let make = || -> Vec<SkillPrefab> {
            (0..17)
                .map(|i| skill(&format!("s{i}"), (i % 4) as f32))
                .collect()
        };
        let mut a = make();
        let mut b = make();
        sort_skills(&mut a);
        sort_skills(&mut b);
        assert_eq!(ids(&a), ids(&b));
        assert!(a.windows(2).all(|w| w[0].level[0] >= w[1].level[0]));
    }
}
