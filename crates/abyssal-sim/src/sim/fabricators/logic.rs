// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pure fabrication formulas: degree of success and time, ingredient
//! ordering, the greedy ingredient check, the quality roll and the
//! deconstructor's random picks.
//! Rules: `docs/specs/fabricators.md` §3.6–§3.8, §3.12, §4.6.

use abyssal_content::prefabs::recipes::{RequiredItem, RequiredSkill};

// Matches original behaviour: fabricators.md §11 constants.
/// Clamp of the time factor `t`.
pub const TIME_FACTOR_RANGE: (f32, f32) = (0.01, 2.0);
/// Tinkering speed factor (× strength).
pub const TINKERING_SPEED: f32 = 2.5;
/// Overvoltage cap.
pub const MAX_VOLTAGE_FACTOR: f32 = 2.0;
/// Ingredient refresh interval (s).
pub const REFRESH_INTERVAL: f32 = 1.0;
/// Largest amount to fabricate.
pub const MAX_AMOUNT: i32 = 99;
/// Last-active extension (s).
pub const IN_USE_SECONDS: f64 = 10.0;

/// Degree of success `d` (§3.8): 0.5 without skills, 0 without a
/// character, else the minimum over the skills of (L − level × m + 100) ÷
/// 200. Unclamped.
pub fn degree_of_success(
    skills: &[RequiredSkill],
    multiplier: f32,
    level: Option<&dyn Fn(&str) -> f32>,
) -> f32 {
    if skills.is_empty() {
        return 0.5;
    }
    let Some(level) = level else {
        return 0.0;
    };
    skills
        .iter()
        .map(|s| (level(&s.identifier) - s.level as f32 * multiplier + 100.0) / 2.0 / 100.0)
        .fold(f32::INFINITY, f32::min)
}

/// The time factor `t` of §3.8 (note the jump at 0.5).
pub fn time_factor(d: f32) -> f32 {
    if d < 0.5 { d * d } else { 2.0 * d }
}

/// Required time (§3.8): base ÷ (speed × item talent factor) ÷ clamp(t)
/// ÷ (1 + tag bonus).
pub fn required_time(base: f32, speed: f32, d: f32, tag_bonus: f32) -> f32 {
    let t = time_factor(d).clamp(TIME_FACTOR_RANGE.0, TIME_FACTOR_RANGE.1);
    base / speed / t / (1.0 + tag_bonus)
}

/// One candidate ingredient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ingredient<T> {
    /// The item.
    pub item: T,
    /// Container priority: 3 input, 2 character inventory, 1 elsewhere.
    pub priority: u8,
    /// Prefab default price (0 without).
    pub price: i32,
    /// Condition (non-finite → 0).
    pub condition: f32,
    /// Condition percentage.
    pub percent: f32,
    /// Slot index in the parent inventory (0 without).
    pub slot: usize,
}

/// The §3.6 order: priority descending, price ascending, condition
/// ascending, slot descending; stable.
pub fn sort_ingredients<T>(items: &mut [Ingredient<T>]) {
    items.sort_by(|a, b| {
        let ca = if a.condition.is_finite() {
            a.condition
        } else {
            0.0
        };
        let cb = if b.condition.is_finite() {
            b.condition
        } else {
            0.0
        };
        b.priority
            .cmp(&a.priority)
            .then(a.price.cmp(&b.price))
            .then(ca.total_cmp(&cb))
            .then(b.slot.cmp(&a.slot))
    });
}

/// The greedy ingredient check of §3.7. `candidates[r]` lists the
/// candidate prefabs of requirement `r` (collection order); `available`
/// gives a prefab's available items in §3.6 order.
pub fn ingredients_ok<T: Copy + PartialEq>(
    reqs: &[RequiredItem],
    candidates: &[Vec<usize>],
    available: &dyn Fn(usize) -> Vec<Ingredient<T>>,
) -> bool {
    let flexibility = |prefab: usize| candidates.iter().filter(|c| c.contains(&prefab)).count();
    let mut order: Vec<usize> = (0..reqs.len()).collect();
    order.sort_by(|&a, &b| {
        let ca = candidates.get(a).map_or(0, Vec::len);
        let cb = candidates.get(b).map_or(0, Vec::len);
        ca.cmp(&cb).then(reqs[b].amount.cmp(&reqs[a].amount))
    });
    let mut used: Vec<T> = Vec::new();
    for r in order {
        let req = &reqs[r];
        let mut prefabs: Vec<(usize, usize, usize)> = candidates
            .get(r)
            .map(|c| {
                c.iter()
                    .map(|&p| (p, flexibility(p), available(p).len()))
                    .collect()
            })
            .unwrap_or_default();
        prefabs.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)));
        let mut count = 0u32;
        'outer: for (p, _, _) in prefabs {
            for ing in available(p) {
                if count >= req.amount {
                    break 'outer;
                }
                if used.contains(&ing.item) {
                    continue;
                }
                if req.condition_ok(ing.percent) {
                    used.push(ing.item);
                    count += 1;
                }
            }
        }
        if count < req.amount {
            return false;
        }
    }
    true
}

/// The +1 and +2 quality chances of §3.12 step 2 (percent) for skills
/// (user level, unscaled required level).
pub fn quality_chances(skills: &[(f32, f32)]) -> (f32, f32) {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let chance = |l: f32, r: f32, target: f32, t: f32| {
        let base = lerp(r, target, t);
        ((l - base) / (target - base) * 100.0).clamp(0.0, 100.0)
    };
    let (mut p1, mut p2): (Option<f32>, Option<f32>) = (None, None);
    for &(l, r) in skills {
        if l < 50.0 {
            break;
        }
        let c1 = chance(l, r, 100.0, 0.2);
        p1 = Some(p1.map_or(c1, |p| p.min(c1)));
        if l >= 75.0 {
            let c2 = chance(l, r, 125.0, 0.4);
            p2 = Some(p2.map_or(c2, |p| p.min(c2)));
        } else {
            break;
        }
    }
    (p1.unwrap_or(0.0), p2.unwrap_or(0.0))
}

/// The quality of one output (§3.12 step 3). `roll` gives an integer draw
/// in 0..99 for non-stackable targets.
pub fn roll_quality(
    base: i32,
    p1: f32,
    p2: f32,
    stackable: bool,
    roll: &mut dyn FnMut() -> i32,
) -> i32 {
    let mut q = base;
    if stackable {
        if p1 > 0.0 {
            q += 1;
            if p2 > 0.0 {
                q += 1;
            }
        }
    } else if p1 >= roll() as f32 {
        // Matches original behaviour: a chance of 0 still wins a 0 draw.
        q += 1;
        if p2 >= roll() as f32 {
            q += 1;
        }
    }
    q
}

/// Weighted pick of `n` distinct indices (§4.6 step 2): `choose` is the
/// weighted selection of `random.md` §3.5 over the remaining weights; each
/// pick removes the chosen entry.
pub fn pick_distinct(
    weights: &[f32],
    n: usize,
    choose: &mut dyn FnMut(&[f32]) -> Option<usize>,
) -> Vec<usize> {
    let mut left: Vec<(usize, f32)> = weights.iter().copied().enumerate().collect();
    let mut out = Vec::new();
    for _ in 0..n {
        let w: Vec<f32> = left.iter().map(|(_, w)| *w).collect();
        let Some(k) = choose(&w) else { break };
        out.push(left.remove(k).0);
    }
    out
}

/// Ticks until a countdown of `seconds` reaches ≤ 0 with float32 steps
/// of `step` × `rate` (tests and the spec's worked examples).
pub fn ticks_until_done(seconds: f32, step: f32, rate: f32) -> u32 {
    let mut left = seconds;
    let mut n = 0;
    while left > 0.0 && n < 10_000_000 {
        left -= step * rate;
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: &str, level: i32) -> RequiredSkill {
        RequiredSkill {
            identifier: id.to_owned(),
            level,
        }
    }

    fn req(id: &str, amount: u32) -> RequiredItem {
        RequiredItem {
            identifier: Some(id.to_owned()),
            tag: None,
            amount,
            min_condition: 1.0,
            max_condition: 1.0,
            use_condition: true,
            default_item: None,
            description: None,
            header: None,
        }
    }

    #[test]
    fn welding_fuel_tank_time_at_mechanical_50() {
        let skills = [skill("mechanical", 20)];
        let level = |_: &str| 50.0;
        let d = degree_of_success(&skills, 1.0, Some(&level));
        assert!((d - 0.65).abs() < 1e-6);
        let t = required_time(10.0, 1.0, d, 0.0);
        assert!((t - 7.6923).abs() < 1e-3, "{t}");
        assert_eq!(ticks_until_done(t, 1.0 / 60.0, 1.0), 462);
        // mechanical 20 → 10 s, 600 ticks; 10 → 49.383 s, 2963 ticks;
        // 100 → 5.556 s, 334 ticks.
        let at = |l: f32| {
            let level = move |_: &str| l;
            required_time(
                10.0,
                1.0,
                degree_of_success(&skills, 1.0, Some(&level)),
                0.0,
            )
        };
        assert_eq!(ticks_until_done(at(20.0), 1.0 / 60.0, 1.0), 600);
        assert!((at(10.0) - 49.383).abs() < 1e-2);
        assert_eq!(ticks_until_done(at(10.0), 1.0 / 60.0, 1.0), 2963);
        assert_eq!(ticks_until_done(at(100.0), 1.0 / 60.0, 1.0), 334);
        // Without skills 0.5, without a character 0 (→ 100×).
        assert!((degree_of_success(&[], 1.0, None) - 0.5).abs() < 1e-6);
        assert!(degree_of_success(&skills, 1.0, None).abs() < 1e-6);
        assert!((required_time(10.0, 1.0, 0.0, 0.0) - 1000.0).abs() < 1e-2);
        // The jump at 0.5.
        assert!((time_factor(0.49) - 0.2401).abs() < 1e-6);
        assert!((time_factor(0.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ingredient_order() {
        let ing = |item: u32, priority: u8, price: i32, condition: f32, slot: usize| Ingredient {
            item,
            priority,
            price,
            condition,
            percent: condition,
            slot,
        };
        let mut v = vec![
            ing(1, 1, 10, 50.0, 0),
            ing(2, 3, 10, 50.0, 0),
            ing(3, 2, 5, 50.0, 0),
            ing(4, 2, 5, 20.0, 0),
            ing(5, 2, 5, 20.0, 3),
        ];
        sort_ingredients(&mut v);
        let order: Vec<u32> = v.iter().map(|i| i.item).collect();
        assert_eq!(order, vec![2, 5, 4, 3, 1]);
    }

    #[test]
    fn greedy_check_order() {
        // r0 accepts prefabs A (0) or B (1) ×1, r1 accepts only A ×1: r1
        // goes first (fewer candidates), r0 then takes B.
        let reqs = [req("x", 1), req("y", 1)];
        let candidates = vec![vec![0, 1], vec![0]];
        let ing = |item: u32| Ingredient {
            item,
            priority: 3,
            price: 0,
            condition: 100.0,
            percent: 100.0,
            slot: 0,
        };
        let one_each = |p: usize| match p {
            0 => vec![ing(10)],
            1 => vec![ing(11)],
            _ => Vec::new(),
        };
        assert!(ingredients_ok(&reqs, &candidates, &one_each));
        // Equal candidate counts: list order; one shared item is not
        // enough for both.
        let candidates = vec![vec![0, 1], vec![0, 2]];
        let only_a = |p: usize| if p == 0 { vec![ing(10)] } else { Vec::new() };
        let with_b = |p: usize| match p {
            0 => vec![ing(10)],
            1 => vec![ing(11)],
            _ => Vec::new(),
        };
        assert!(!ingredients_ok(&reqs, &candidates, &only_a));
        // B is less flexible than A for r0 → B is taken first: passes.
        assert!(ingredients_ok(&reqs, &candidates, &with_b));
        // Condition: a damaged item does not count for a full requirement.
        let damaged = |p: usize| {
            if p == 0 {
                vec![Ingredient {
                    percent: 50.0,
                    ..ing(10)
                }]
            } else {
                Vec::new()
            }
        };
        assert!(!ingredients_ok(&reqs[1..], &[vec![0]], &damaged));
    }

    #[test]
    fn quality_of_the_welding_tank() {
        let (p1, p2) = quality_chances(&[(50.0, 20.0)]);
        assert!((p1 - 21.875).abs() < 1e-3);
        assert!(p2.abs() < 1e-6);
        assert_eq!(roll_quality(0, p1, p2, true, &mut || 99), 1);
        let (p1, p2) = quality_chances(&[(10.0, 20.0)]);
        assert_eq!(roll_quality(0, p1, p2, true, &mut || 0), 0);
        // Non-stackable: a 0 chance still wins a 0 draw.
        assert_eq!(roll_quality(0, 0.0, 0.0, false, &mut || 0), 2);
        assert_eq!(roll_quality(0, 0.0, 0.0, false, &mut || 1), 0);
    }

    #[test]
    fn distinct_weighted_picks() {
        let w = [0.8, 0.2, 0.6];
        let mut rng = abyssal_core::random::MtRandom::from_u32(7);
        let picks = pick_distinct(&w, 2, &mut |w| {
            abyssal_core::random::weighted_index(&mut rng, w)
        });
        assert_eq!(picks.len(), 2);
        assert_ne!(picks[0], picks[1]);
        let picks = pick_distinct(&w, 5, &mut |w| {
            abyssal_core::random::weighted_index(&mut rng, w)
        });
        assert_eq!(picks.len(), 3);
    }

    #[test]
    fn deconstruction_of_scrap_takes_600_ticks() {
        // Timer += 1/60 per tick, done when it passes 10 s (strictly).
        let mut timer = 0.0f32;
        let mut n = 0;
        while timer <= 10.0 {
            timer += 1.0 / 60.0;
            n += 1;
        }
        assert_eq!(n, 600);
    }
}
