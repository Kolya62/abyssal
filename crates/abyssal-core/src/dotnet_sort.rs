// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The unstable introspective sort of the .NET 8 runtime's `List.Sort`,
//! reproduced step for step because the original's results depend on its
//! exact (unstable) order for equal keys.
//!
//! Rules: `docs/specs/outpost-generation.md` §2.4.1 (behaviour of the MIT
//! .NET runtime's array sort helper).

/// Sorts `v` like .NET 8 `List.Sort` with a comparison that returns a
/// negative, zero or positive number.
pub fn introsort_by<T>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> i32) {
    let n = v.len();
    if n <= 1 {
        return;
    }
    // Matches original behaviour: depth limit = 2 × (⌊log2 n⌋ + 1).
    let depth = 2 * (n.ilog2() as usize + 1);
    intro(v, depth, &mut cmp);
}

fn swap_if_greater<T>(v: &mut [T], i: usize, j: usize, cmp: &mut impl FnMut(&T, &T) -> i32) {
    if i != j && cmp(&v[i], &v[j]) > 0 {
        v.swap(i, j);
    }
}

fn intro<T>(v: &mut [T], mut depth: usize, cmp: &mut impl FnMut(&T, &T) -> i32) {
    let mut size = v.len();
    while size > 1 {
        if size <= 16 {
            match size {
                2 => swap_if_greater(v, 0, 1, cmp),
                3 => {
                    swap_if_greater(v, 0, 1, cmp);
                    swap_if_greater(v, 0, 2, cmp);
                    swap_if_greater(v, 1, 2, cmp);
                }
                _ => insertion(&mut v[..size], cmp),
            }
            return;
        }
        if depth == 0 {
            heap(&mut v[..size], cmp);
            return;
        }
        depth -= 1;
        let p = partition(&mut v[..size], cmp);
        intro(&mut v[p + 1..size], depth, cmp);
        size = p;
    }
}

fn insertion<T>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> i32) {
    for i in 0..v.len().saturating_sub(1) {
        // Shift the new element left while it compares strictly less.
        let mut j = i + 1;
        while j > 0 && cmp(&v[j], &v[j - 1]) < 0 {
            v.swap(j, j - 1);
            j -= 1;
        }
    }
}

fn partition<T>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> i32) -> usize {
    let hi = v.len() - 1;
    let middle = hi / 2;
    swap_if_greater(v, 0, middle, cmp);
    swap_if_greater(v, 0, hi, cmp);
    swap_if_greater(v, middle, hi, cmp);
    // The pivot is parked at hi − 1 and compared from there.
    v.swap(middle, hi - 1);
    let pivot = hi - 1;
    let (mut left, mut right) = (0usize, hi - 1);
    while left < right {
        // The bounds only matter for inconsistent comparisons; with a
        // consistent one the median-of-three stops both scans first.
        left += 1;
        while left < hi - 1 && cmp(&v[left], &v[pivot]) < 0 {
            left += 1;
        }
        right -= 1;
        while right > 0 && cmp(&v[pivot], &v[right]) < 0 {
            right -= 1;
        }
        if left >= right {
            break;
        }
        v.swap(left, right);
    }
    if left != hi - 1 {
        v.swap(left, hi - 1);
    }
    left
}

fn heap<T>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> i32) {
    let n = v.len();
    for i in (1..=n / 2).rev() {
        down_heap(v, i, n, cmp);
    }
    for i in (2..=n).rev() {
        v.swap(0, i - 1);
        down_heap(v, 1, i - 1, cmp);
    }
}

/// Sift-down in a 1-based heap of `n` elements. The moving value stays at
/// its slot until its final place is known, which a chain of swaps
/// reproduces exactly (every compare is against the same value).
fn down_heap<T>(v: &mut [T], mut i: usize, n: usize, cmp: &mut impl FnMut(&T, &T) -> i32) {
    while i <= n / 2 {
        let mut child = 2 * i;
        if child < n && cmp(&v[child - 1], &v[child]) < 0 {
            child += 1;
        }
        if cmp(&v[i - 1], &v[child - 1]) >= 0 {
            break;
        }
        v.swap(i - 1, child - 1);
        i = child;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_priority(v: &mut [(i32, usize)]) {
        introsort_by(v, |a, b| (b.0 - a.0).signum());
    }

    #[test]
    fn three_elements_are_unstable() {
        // §22: appending [0, 0, 10] one by one gives [10, 0(b), 0(a)].
        let mut list: Vec<(i32, usize)> = Vec::new();
        for (i, p) in [0, 0, 10].into_iter().enumerate() {
            list.push((p, i));
            by_priority(&mut list);
        }
        assert_eq!(list, vec![(10, 2), (0, 1), (0, 0)]);
    }

    #[test]
    fn sorts_large_inputs_like_a_sort() {
        for n in [17, 40, 100, 1000] {
            let mut v: Vec<(i32, usize)> = (0..n)
                .map(|i| ((((i * 7919) % 31) as i32) - 15, i))
                .collect();
            by_priority(&mut v);
            assert!(v.windows(2).all(|w| w[0].0 >= w[1].0), "{n}");
        }
        // Heap sort path: depth 0 forced through an adversarial size.
        let mut v: Vec<i32> = (0..64).rev().collect();
        heap(&mut v, &mut |a: &i32, b: &i32| (a - b).signum());
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn insertion_keeps_equal_order() {
        let mut v = vec![(1, 0), (2, 1), (1, 2), (2, 3), (0, 4)];
        by_priority(&mut v);
        assert_eq!(v, vec![(2, 1), (2, 3), (1, 0), (1, 2), (0, 4)]);
    }
}
