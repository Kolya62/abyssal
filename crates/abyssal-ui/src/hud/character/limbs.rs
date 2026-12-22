// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The health window's limb figure maths: tint colours, highlight areas,
//! the gradient, limb auto-selection and the suitable treatments.
//! Rules: `docs/specs/character-hud.md` §7.4, §7.5, §7.8;
//! `docs/specs/character-health.md` §15.3.

use abyssal_core::collections::HashMap;

use abyssal_content::afflictions::AfflictionPrefabs;

use super::model::{HudAffliction, HudHealth, HudLimb};
use crate::color::Color;

/// XNA `Orange`, `Lime`, `Red`.
const ORANGE: Color = Color::rgba(255, 165, 0, 255);
const LIME: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);

/// The icon threshold for a viewer: the afflicted player's own, else the
/// "to others" one.
pub fn threshold(reg: &AfflictionPrefabs, prefab: usize, own: bool) -> f32 {
    reg.prefabs.get(prefab).map_or(f32::MAX, |p| {
        if own {
            p.show_icon_threshold
        } else {
            p.show_icon_to_others_threshold
        }
    })
}

/// The limb health an affliction is shown on: its own, else its prefab's
/// `indicatorlimb`'s limb health.
pub fn shown_limb(
    reg: &AfflictionPrefabs,
    a: &HudAffliction,
    indicator: &dyn Fn(abyssal_content::characters::LimbType) -> Option<usize>,
) -> Option<usize> {
    a.limb_health.or_else(|| {
        reg.prefabs
            .get(a.prefab)
            .and_then(|p| p.indicator_limb)
            .and_then(indicator)
    })
}

/// Tint colours (c1 bottom, c2 top) of one limb health (§7.4 step 1).
pub fn limb_colors(
    reg: &AfflictionPrefabs,
    health: &HudHealth,
    limb: usize,
    own: bool,
) -> (Color, Color) {
    let mut negative = 0.0f32;
    let mut positive = 0.0f32;
    for a in health
        .afflictions
        .iter()
        .filter(|a| a.limb_health == Some(limb))
    {
        let Some(p) = reg.prefabs.get(a.prefab) else {
            continue;
        };
        if a.strength < threshold(reg, a.prefab, own) {
            continue;
        }
        if p.is_buff {
            positive += 0.2 * a.strength;
        } else {
            negative += a.strength * a.multiplier;
        }
    }
    let bump = |v: f32| if v > 0.0 && v < 5.0 { 10.0 } else { v };
    let (negative, positive) = (bump(negative), bump(positive));
    let pos_c = ORANGE.lerp(LIME, (positive / 25.0).min(1.0));
    let neg_c = ORANGE.lerp(RED, (negative / 25.0).min(1.0));
    let (mut c1, mut c2) = if negative == 0.0 && positive == 0.0 {
        (ORANGE, ORANGE)
    } else if negative >= positive {
        (pos_c.lerp(neg_c, (negative - positive) / negative), neg_c)
    } else {
        (pos_c, neg_c.lerp(pos_c, (positive - negative) / positive))
    };
    let lost = health.limbs.get(limb).is_some_and(|l| l.lost);
    let dark = if lost {
        Some(0.9)
    } else if !health.alive {
        Some(0.75)
    } else {
        None
    };
    if let Some(t) = dark {
        c1 = c1.lerp(Color::rgba(0, 0, 0, c1.a), t);
        c2 = c2.lerp(Color::rgba(0, 0, 0, c2.a), t);
    }
    (c1, c2)
}

/// The gradient weight `a` at texture row `v` (0 top, 1 bottom of the
/// whole texture) for a highlight area centre `m` and fade `f` (§7.4):
/// colour = c1 × a + c2 × (1 − a).
pub fn gradient_weight(v: f32, m: f32, f: f32) -> f32 {
    if f <= 0.0 {
        return if v >= m { 1.0 } else { 0.0 };
    }
    ((v - m) / f + 0.5).clamp(0.0, 1.0)
}

/// The fit scale of the figure in a rectangle.
pub fn figure_scale(limb: &HudLimb, rect: [f32; 4]) -> f32 {
    limb.sprite.as_ref().map_or(1.0, |s| {
        let [_, _, w, h] = s.source;
        if w > 0.0 && h > 0.0 {
            (rect[2] / w).min(rect[3] / h)
        } else {
            1.0
        }
    })
}

/// A limb health's highlight area on screen (§7.4 last paragraph).
pub fn highlight_rect(limb: &HudLimb, rect: [f32; 4]) -> Option<[i32; 4]> {
    let sprite = limb.sprite.as_ref()?;
    let [_, _, sw, sh] = sprite.source;
    let s = figure_scale(limb, rect);
    let (cx, cy) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    let a = limb.area;
    Some([
        (cx - (sw / 2.0 - a[0]) * s) as i32,
        (cy - (sh / 2.0 - a[1]) * s) as i32,
        (a[2] * s) as i32,
        (a[3] * s) as i32,
    ])
}

/// The hovered limb: the last whose highlight area contains the mouse
/// (§7.5).
pub fn hovered_limb(limbs: &[HudLimb], rect: [f32; 4], mouse: [f32; 2]) -> Option<usize> {
    limbs
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, l)| l.sprite.is_some())
        .filter_map(|(i, l)| highlight_rect(l, rect).map(|r| (i, r)))
        .find(|(_, r)| {
            mouse[0] >= r[0] as f32
                && mouse[0] < (r[0] + r[2]) as f32
                && mouse[1] >= r[1] as f32
                && mouse[1] < (r[1] + r[3]) as f32
        })
        .map(|(i, _)| i)
}

/// Severity order (CH §6.3): vitality decrease, then strength.
fn severity(a: &HudAffliction) -> (f32, f32) {
    (a.vitality_decrease, a.strength)
}

fn most_severe<'a>(list: impl Iterator<Item = &'a HudAffliction>) -> Option<&'a HudAffliction> {
    list.fold(None, |best: Option<&HudAffliction>, a| match best {
        Some(b) if severity(b) >= severity(a) => Some(b),
        _ => Some(a),
    })
}

/// Auto-selection of §7.5 (no hovered or selected limb, panel hidden).
pub fn auto_select(
    reg: &AfflictionPrefabs,
    health: &HudHealth,
    indicator: &dyn Fn(abyssal_content::characters::LimbType) -> Option<usize>,
) -> Option<usize> {
    let severed = |l: usize| health.limbs.get(l).is_none_or(|x| x.all_severed);
    // 1. The most severe non-buff affliction with an indicator limb.
    let candidates = health.afflictions.iter().filter(|a| {
        reg.prefabs
            .get(a.prefab)
            .is_some_and(|p| !p.is_buff && (a.limb_health.is_some() || p.indicator_limb.is_some()))
    });
    if let Some(a) = most_severe(candidates)
        && (a.dps > 0.0 || a.strength > 0.0)
        && let Some(l) = shown_limb(reg, a, indicator)
        && !severed(l)
    {
        return Some(l);
    }
    // 2. The non-severed limb health with the highest damage.
    let mut damage = vec![0.0f32; health.limbs.len()];
    for a in &health.afflictions {
        if let Some(l) = a.limb_health
            && let Some(d) = damage.get_mut(l)
        {
            *d += a.vitality_decrease;
        }
    }
    let best = damage
        .iter()
        .enumerate()
        .filter(|(l, d)| **d > 0.0 && !severed(*l))
        .fold(None, |b: Option<(usize, f32)>, (l, d)| match b {
            Some((_, bd)) if bd >= *d => b,
            _ => Some((l, *d)),
        });
    if let Some((l, _)) = best {
        return Some(l);
    }
    // 3. The main limb.
    health.main_limb_health.filter(|&l| !severed(l))
}

/// Afflictions shown on a limb health for the viewer (§7.4 step 4).
pub fn shown_on<'a>(
    reg: &'a AfflictionPrefabs,
    health: &'a HudHealth,
    limb: usize,
    own: bool,
    indicator: &'a dyn Fn(abyssal_content::characters::LimbType) -> Option<usize>,
) -> impl Iterator<Item = &'a HudAffliction> + 'a {
    health.afflictions.iter().filter(move |a| {
        shown_limb(reg, a, indicator) == Some(limb)
            && a.strength >= threshold(reg, a.prefab, own)
            && a.strength > 0.0
    })
}

/// The most severe of a set (buffs included).
pub fn most_severe_of<'a>(
    list: impl Iterator<Item = &'a HudAffliction>,
) -> Option<&'a HudAffliction> {
    most_severe(list)
}

/// Suitable treatments (CH §15.3, HUD form of §7.8 step 1): item
/// identifier → summed suitability, for the afflictions on `limb`
/// (all when `None`), with the suggestion threshold.
pub fn suitable_treatments(
    reg: &AfflictionPrefabs,
    health: &HudHealth,
    limb: Option<usize>,
) -> Vec<(String, f32)> {
    let mut sums: Vec<(String, f32)> = Vec::new();
    let present: Vec<&str> = health
        .afflictions
        .iter()
        .filter_map(|a| reg.prefabs.get(a.prefab).map(|p| p.identifier.as_str()))
        .collect();
    for a in &health.afflictions {
        if limb.is_some() && a.limb_health.is_some() && a.limb_health != limb {
            continue;
        }
        let Some(p) = reg.prefabs.get(a.prefab) else {
            continue;
        };
        if p.ignore_treatment_if_afflicted_by
            .iter()
            .any(|i| present.iter().any(|x| x.eq_ignore_ascii_case(i)))
        {
            continue;
        }
        let strength = a.strength;
        let total = if p.limb_specific {
            strength
                + 0.3
                    * health
                        .afflictions
                        .iter()
                        .filter(|o| o.prefab == a.prefab && o.limb_health != a.limb_health)
                        .map(|o| o.strength)
                        .sum::<f32>()
        } else {
            strength
        };
        for (item, suitability) in &p.treatments {
            let mut v = suitability * strength;
            if v > 0.0 && total < p.treatment_suggestion_threshold {
                continue;
            }
            if *suitability > strength && strength > 0.0 {
                v /= (suitability / strength).clamp(1.0, 10.0);
            }
            match sums.iter_mut().find(|(i, _)| i.eq_ignore_ascii_case(item)) {
                Some(e) => e.1 += v,
                None => sums.push((item.clone(), v)),
            }
        }
    }
    sums
}

/// The treatment row (§7.8 steps 2–4): × 10 for carried items, sorted
/// descending, the first five non-negative entries (skipped identifiers
/// count), only items that exist.
pub fn treatment_row(
    sums: Vec<(String, f32)>,
    carried: &dyn Fn(&str) -> bool,
    exists: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut list: Vec<(String, f32)> = sums
        .into_iter()
        .map(|(i, v)| {
            let v = if carried(&i) { v * 10.0 } else { v };
            (i, v)
        })
        .collect();
    if !list.iter().any(|(_, v)| *v > 0.0) {
        return Vec::new();
    }
    list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    list.into_iter()
        .filter(|(_, v)| *v >= 0.0)
        .take(5)
        .filter(|(i, _)| exists(i))
        .map(|(i, _)| i)
        .collect()
}

/// Item counts by identifier (lower case).
pub fn count_by_identifier<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    let mut out = HashMap::default();
    for i in ids {
        *out.entry(i.to_ascii_lowercase()).or_insert(0) += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_blends_over_sixty_percent_of_the_area() {
        // Head area 41,0,45,54 in a 1024-high texture: m = 27/1024.
        let m = 27.0 / 1024.0;
        let f = 0.6 * 54.0 / 1024.0;
        assert_eq!(gradient_weight(0.0, m, f), 0.0);
        assert!((gradient_weight(m, m, f) - 0.5).abs() < 1e-6);
        assert_eq!(gradient_weight(0.2, m, f), 1.0);
    }

    #[test]
    fn highlight_rect_of_the_human_head() {
        let limb = HudLimb {
            sprite: Some(crate::hud::inventory::Icon {
                texture: std::sync::Arc::from(std::path::Path::new("x.png")),
                source: [1.0, 0.0, 126.0, 374.0],
                origin: [0.5, 0.5],
            }),
            area: [41.0, 0.0, 45.0, 54.0],
            ..HudLimb::default()
        };
        // R = 187 × 374 at (0, 0): s = 1, centre (93.5, 187).
        let r = highlight_rect(&limb, [0.0, 0.0, 187.0, 374.0]).unwrap();
        assert_eq!(r, [71, 0, 45, 54]);
        assert_eq!(
            hovered_limb(
                std::slice::from_ref(&limb),
                [0.0, 0.0, 187.0, 374.0],
                [80.0, 10.0]
            ),
            Some(0)
        );
    }

    #[test]
    fn treatment_row_boosts_carried_and_caps() {
        let sums = vec![
            ("a".to_owned(), 1.0),
            ("b".to_owned(), 5.0),
            ("c".to_owned(), 2.0),
            ("ghost".to_owned(), 100.0),
            ("d".to_owned(), 0.5),
            ("e".to_owned(), 0.1),
            ("f".to_owned(), 0.05),
        ];
        let row = treatment_row(sums, &|i| i == "a", &|i| i != "ghost");
        // a × 10 = 10 → ghost 100, a, b, c, d (five counted), ghost skipped.
        assert_eq!(row, vec!["a", "b", "c", "d"]);
        assert!(treatment_row(vec![("x".into(), -1.0)], &|_| false, &|_| true).is_empty());
    }
}
