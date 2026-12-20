// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The highlight map's inputs: which items are highlighted, the pulse of
//! the blurred black copy and the blur distance; plus a CPU model of one
//! highlight map pixel and its composition into the light map (tests and
//! documentation of the GPU passes).
//!
//! Rules: `docs/specs/item-sprites.md` §17.2–§17.5.

use abyssal_sim::EntityId;
use abyssal_sim::sim::interaction::InteractionView;

/// Matches original behaviour: the silhouette colour, XNA LightBlue
/// (173, 216, 230).
pub const LIGHT_BLUE: [f32; 4] = [173.0 / 255.0, 216.0 / 255.0, 230.0 / 255.0, 1.0];
/// Matches original behaviour: the blur distance in whole-texture UV.
pub const BLUR: f32 = 0.02;
/// Matches original behaviour: decorative sprites cap the blur at this
/// share of their smaller source side over the larger texture side.
const BLUR_CAP: f32 = 0.1;
/// Matches original behaviour: the scanline colour, white × 0.5 as bytes.
#[cfg(test)]
const RASTER_ALPHA: f32 = 127.0 / 255.0;

/// Highlight entries in order (§17.2): the focused item, then items with a
/// highlight flag (the ladder found by the auto-grab scan). Empty when
/// highlights are not allowed.
pub fn entries(allowed: bool, view: Option<&InteractionView>) -> Vec<EntityId> {
    let Some(v) = view.filter(|_| allowed) else {
        return Vec::new();
    };
    let mut out: Vec<EntityId> = v.focused_item.into_iter().collect();
    if let Some(l) = v.ladder_candidate
        && !out.contains(&l)
    {
        out.push(l);
    }
    out
}

/// §17.2: a controlled character that is not aiming, or aims holding an
/// item without a `Sprayer`.
pub fn allowed(controlled: bool, aiming: bool, holds_non_sprayer: bool) -> bool {
    controlled && (!aiming || holds_non_sprayer)
}

/// The blurred copy's alpha `k = lerp(0.5, 0.9, (sin 3T + 1)/2)` at game
/// time `T` seconds (§17.3 pass 3).
pub fn pulse(t: f64) -> f32 {
    let p = (((3.0 * t).sin() + 1.0) / 2.0) as f32;
    0.5 + (0.9 - 0.5) * p
}

/// The blur distance of a sprite: 0.02, capped for decorative sprites at
/// 0.1 × min(source size) / max(texture size) (§17.3 pass 3).
pub fn blur_distance(decorative: bool, src: [f32; 4], texture: Option<[f32; 2]>) -> f32 {
    match texture {
        Some([w, h]) if decorative && w.max(h) > 0.0 => {
            BLUR.min(BLUR_CAP * src[2].abs().min(src[3].abs()) / w.max(h))
        }
        _ => BLUR,
    }
}

/// One highlight map pixel after passes 1, 3 and 4 (§17.3): `t` = texel
/// alpha of the silhouette, `s` = mean alpha of the blur taps, `k` = the
/// pulse, `scan` = the scanline texel alpha (`None`: no scanline pass).
/// The map starts opaque black.
#[cfg(test)]
fn map_pixel(t: f32, s: f32, k: f32, scan: Option<f32>) -> [f32; 4] {
    // Pass 1, Additive: src (C·t, t) weighted by its alpha.
    let mut rgb = LIGHT_BLUE.map(|c| (c * t * t).min(1.0));
    let mut a = (1.0 + t * t).min(1.0);
    // Pass 3, NonPremultiplied: src (0, 0, 0, k·s).
    let b = k * s;
    for c in &mut rgb[..3] {
        *c *= 1.0 - b;
    }
    a = b * b + a * (1.0 - b);
    // Pass 4, NonPremultiplied: src (0, 0, 0, scan × 0.5).
    if let Some(texel) = scan {
        let r = texel * RASTER_ALPHA;
        for c in &mut rgb[..3] {
            *c *= 1.0 - r;
        }
        a = r * r + a * (1.0 - r);
    }
    [rgb[0], rgb[1], rgb[2], a]
}

/// The light map after the highlight is added (§17.4): `L + H.rgb · H.a`,
/// saturating at 1.
#[cfg(test)]
fn compose(light: [f32; 3], h: [f32; 4]) -> [f32; 3] {
    [
        (light[0] + h[0] * h[3]).min(1.0),
        (light[1] + h[1] * h[3]).min(1.0),
        (light[2] + h[2] * h[3]).min(1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3], e: f32) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= e)
    }

    #[test]
    fn worked_example_diving_suit_locker() {
        // §17.5: L = 0.5; deep inside, not on a scanline, k = 0.5.
        let h = map_pixel(1.0, 1.0, 0.5, None);
        assert!((h[3] - 0.75).abs() < 1e-6);
        let added = [h[0] * h[3], h[1] * h[3], h[2] * h[3]];
        assert!(close(added, [0.25, 0.32, 0.34], 0.01), "{added:?}");
        let l = compose([0.5; 3], h);
        assert!(close(l.map(|v| 2.0 * v), [1.5, 1.64, 1.68], 0.02), "{l:?}");
        // k = 0.9: alpha 0.91, scene × ≈ 1.13.
        let h = map_pixel(1.0, 1.0, 0.9, None);
        assert!((h[3] - 0.91).abs() < 1e-5);
        let l = compose([0.5; 3], h);
        assert!((2.0 * l[0] - 1.13).abs() < 0.02, "{l:?}");
        // On a scanline band (texel alpha 1): alpha ≈ 0.62, scene × ≈ 1.24.
        let h = map_pixel(1.0, 1.0, 0.5, Some(1.0));
        assert!((h[3] - 0.62).abs() < 0.01, "{h:?}");
        let l = compose([0.5; 3], h);
        assert!((2.0 * l[1] - 1.27).abs() < 0.03, "{l:?}");
        // 5 px inside the edge (s = 0.5): the near-white rim, × (1.83, 2, 2).
        let h = map_pixel(1.0, 0.5, 0.5, None);
        assert!((h[3] - 0.8125).abs() < 1e-5);
        let l = compose([0.5; 3], h);
        assert!(close(l.map(|v| 2.0 * v), [1.83, 2.0, 2.0], 0.02), "{l:?}");
        // Outside the silhouette nothing is added.
        let h = map_pixel(0.0, 0.0, 0.7, Some(1.0));
        assert_eq!(compose([0.5; 3], h), [0.5; 3]);
    }

    #[test]
    fn pulse_and_blur() {
        assert!((pulse(0.0) - 0.7).abs() < 1e-6);
        assert!((pulse(std::f64::consts::PI / 6.0) - 0.9).abs() < 1e-6);
        assert!((pulse(std::f64::consts::PI / 2.0) - 0.5).abs() < 1e-6);
        // doorwbuttons buttons: 34×51 in a 128² texture → 0.1·34/128 > 0.02.
        assert_eq!(
            blur_distance(true, [28.0, 70.0, 34.0, 51.0], Some([128.0; 2])),
            0.02
        );
        // A small decorative sprite in a large atlas is capped.
        let b = blur_distance(true, [0.0, 0.0, 64.0, 64.0], Some([1024.0; 2]));
        assert!((b - 0.00625).abs() < 1e-7);
        assert_eq!(
            blur_distance(false, [0.0, 0.0, 64.0, 64.0], Some([1024.0; 2])),
            0.02
        );
    }

    #[test]
    fn entries_and_conditions() {
        let view = InteractionView {
            focused_item: Some(EntityId(5)),
            ladder_candidate: Some(EntityId(7)),
            ..InteractionView::default()
        };
        assert_eq!(entries(true, Some(&view)), [EntityId(5), EntityId(7)]);
        assert!(entries(false, Some(&view)).is_empty());
        assert!(entries(true, None).is_empty());
        assert!(!allowed(false, false, false), "no controlled character");
        assert!(!allowed(true, true, false), "aiming with sprayers only");
        assert!(allowed(true, true, true));
        assert!(allowed(true, false, false));
    }
}
