// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World indicators: the shared indicator primitive (distance fade, the
//! screen-edge offset mode with angle de-overlap and the pointing arrow)
//! and its first user, the broken-item icons.
//! Rules: `docs/specs/character-hud.md` §11.1, §11.4.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use super::model::HudCamera;
use super::paint;
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::ui::Ui;

// Matches original behaviour: indicator constants (character-hud.md §11.1,
// §11.4).
const MAX_SYMBOL_WIDTH: f32 = 64.0;
const FADE: f32 = 100.0;
const ANGLE_GAP: f32 = 0.05;
const ZERO_GAP: f32 = 0.01;
const DEOVERLAP_PASSES: usize = 10;
const EDGE: [f32; 2] = [0.4, 0.4];
const EDGE_MARGIN: f32 = 10.0;
const ARROW_SCALE: f32 = 0.5;
const ARROW_DISTANCE: f32 = 0.7;
/// Broken-item icons: the indicator's visible range from the camera view
/// centre (hidden closer than 100, no upper end).
pub const BROKEN_RANGE: [f32; 2] = [100.0, f32::INFINITY];
/// Broken-item icons: max distance of the distance alpha from the
/// character (§11.2: full up to 500, 0 at 1000).
pub const BROKEN_MAX_DISTANCE: f32 = 1000.0;

/// The distance alpha of HUD indicators (§11.2): min((max − d) ÷ max × 2, 1)
/// with d = distance from the character to the target.
pub fn distance_alpha(character: [f32; 2], target: [f32; 2], max: f32) -> f32 {
    let d = (target[0] - character[0]).hypot(target[1] - character[1]);
    ((max - d) / max * 2.0).min(1.0)
}

/// Where an indicator goes this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Screen centre of the symbol.
    pub centre: [f32; 2],
    /// Symbol scale.
    pub scale: f32,
    /// Alpha.
    pub alpha: f32,
    /// The pointing arrow when the symbol is clamped: (centre, screen
    /// rotation clockwise in radians).
    pub arrow: Option<([f32; 2], f32)>,
}

/// The angles used this frame (de-overlap, §11.1).
#[derive(Debug, Clone, Default)]
pub struct Indicators {
    used: Vec<f32>,
}

fn shortest(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

impl Indicators {
    /// Clears the used angles (start of each GUI draw).
    pub fn begin(&mut self) {
        self.used.clear();
    }

    /// Places an indicator for `world` (offset mode) seen by `camera`,
    /// visible in `range` (start, end) unless `alpha_override` is given.
    /// `sprite_width` and `multiplier` size the symbol; `g` is the GUI
    /// scale.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        world: [f32; 2],
        camera: &HudCamera,
        range: [f32; 2],
        sprite_width: f32,
        multiplier: f32,
        g: f32,
        alpha_override: Option<f32>,
    ) -> Option<Placed> {
        let diff = [world[0] - camera.position[0], world[1] - camera.position[1]];
        let d = diff[0].hypot(diff[1]);
        let scale = if sprite_width > 0.0 {
            (MAX_SYMBOL_WIDTH / sprite_width).min(1.0)
        } else {
            1.0
        } * multiplier
            * g;
        let alpha = match alpha_override {
            Some(a) => a,
            None => {
                if d < range[0] || d > range[1] {
                    return None;
                }
                ((d - range[0]) / FADE)
                    .min(1.0 - (d - range[1] + FADE) / FADE)
                    .min(1.0)
            }
        };
        let centre = camera.to_screen(camera.position);
        let at = camera.to_screen(world);
        let sd = (at[0] - centre[0]).hypot(at[1] - centre[1]);
        let original = diff[1].atan2(diff[0]);
        let mut a = original;
        for _ in 0..DEOVERLAP_PASSES {
            let Some(closest) = self
                .used
                .iter()
                .map(|&u| shortest(u, a))
                .min_by(|x, y| x.abs().total_cmp(&y.abs()))
            else {
                break;
            };
            if closest.abs() >= ANGLE_GAP {
                break;
            }
            let dir = if closest == 0.0 { ZERO_GAP } else { closest };
            a += dir.signum() * ANGLE_GAP - closest;
        }
        self.used.push(a);
        let offset_at = |a: f32, r: f32| {
            [
                a.cos() * (EDGE[0] * camera.screen[0]).min(r),
                -a.sin() * (EDGE[1] * camera.screen[1]).min(r),
            ]
        };
        let o = offset_at(a, sd + EDGE_MARGIN);
        let blend = (((sd + EDGE_MARGIN) - o[0].hypot(o[1])) / EDGE_MARGIN).clamp(0.0, 1.0);
        let a = original + shortest(original, a) * blend;
        let o = offset_at(a, sd);
        let icon = [centre[0] + o[0], centre[1] + o[1]];
        let arrow = (sd - EDGE_MARGIN > o[0].hypot(o[1])).then(|| {
            let to = [at[0] - icon[0], at[1] - icon[1]];
            let l = to[0].hypot(to[1]).max(f32::EPSILON);
            let size = sprite_width * scale * ARROW_DISTANCE;
            (
                [icon[0] + to[0] / l * size, icon[1] + to[1] / l * size],
                to[1].atan2(to[0]),
            )
        });
        Some(Placed {
            centre: icon,
            scale,
            alpha,
            arrow,
        })
    }
}

/// A broken item for its HUD icon (§11.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrokenItem {
    /// World position (drawn frame).
    pub position: [f32; 2],
    /// Condition.
    pub condition: f32,
    /// Max condition.
    pub max_condition: f32,
}

/// The icon colour (§11.4): lerp(gui.Red, gui.Orange × 0.5, c ÷ M).
pub fn broken_color(ui: &Ui, item: &BrokenItem) -> Color {
    let red = paint::named(ui, "Red", Color::rgba(245, 105, 105, 255));
    let orange = paint::named(ui, "Orange", Color::rgba(243, 162, 50, 255));
    // XNA colour × 0.5 halves every channel, alpha included.
    let f = |v: u8| (f32::from(v) * 0.5) as u8;
    let half = Color::rgba(f(orange.r), f(orange.g), f(orange.b), f(orange.a));
    let t = if item.max_condition > 0.0 {
        item.condition / item.max_condition
    } else {
        0.0
    };
    red.lerp(half, t.clamp(0.0, 1.0))
}

/// Draws the broken-item icons (§11.4) with the `BrokenIcon` sprite and,
/// when clamped to the screen, the `Arrow` sprite. `character` is the
/// viewing character's world position (distance alpha); the indicator's
/// own range is measured from the camera view centre. The caller passes
/// only items interactable by the character.
pub fn draw_broken_items(
    ui: &mut Ui,
    list: &mut UiDrawList,
    indicators: &mut Indicators,
    camera: &HudCamera,
    character: [f32; 2],
    items: &[BrokenItem],
) {
    if items.is_empty() {
        return;
    }
    let Some(icon) = paint::slot_icon(ui, "BrokenIcon") else {
        return;
    };
    let arrow = paint::slot_icon(ui, "Arrow");
    let g = ui.scale().scale;
    for item in items {
        let alpha = distance_alpha(character, item.position, BROKEN_MAX_DISTANCE);
        if alpha <= 0.0 {
            continue;
        }
        let Some(p) = indicators.place(
            item.position,
            camera,
            BROKEN_RANGE,
            icon.source[2],
            1.0,
            g,
            None,
        ) else {
            continue;
        };
        let color = broken_color(ui, item).mul_alpha(alpha * p.alpha);
        let (w, h) = (icon.source[2] * p.scale, icon.source[3] * p.scale);
        paint::icon_quad(
            list,
            &icon,
            [p.centre[0] - w / 2.0, p.centre[1] - h / 2.0, w, h],
            color,
        );
        if let (Some(a), Some((at, rotation))) = (&arrow, p.arrow) {
            let (w, h) = (a.source[2] * ARROW_SCALE, a.source[3] * ARROW_SCALE);
            list.cmds.push(DrawCmd::Rotated {
                texture: TextureKey::File(Arc::clone(&a.texture)),
                dst: [at[0] - w / 2.0, at[1] - h / 2.0, w, h],
                src: Some(a.source),
                color: color.to_f32(),
                rotation,
                pivot: at,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> HudCamera {
        HudCamera {
            position: [0.0, 0.0],
            zoom: 1.0,
            screen: [1920.0, 1080.0],
        }
    }

    #[test]
    fn range_and_fade() {
        let mut ind = Indicators::default();
        let c = camera();
        assert!(
            ind.place([50.0, 0.0], &c, BROKEN_RANGE, 64.0, 1.0, 1.0, None)
                .is_none()
        );
        assert!(
            ind.place([5000.0, 0.0], &c, BROKEN_RANGE, 64.0, 1.0, 1.0, None)
                .is_some(),
            "no upper end from the camera centre"
        );
        ind.begin();
        let p = ind
            .place([150.0, 0.0], &c, BROKEN_RANGE, 64.0, 1.0, 1.0, None)
            .expect("in range");
        assert!((p.alpha - 0.5).abs() < 1e-5, "{}", p.alpha);
        let p = ind
            .place([0.0, 300.0], &c, BROKEN_RANGE, 128.0, 1.0, 1.0, None)
            .expect("mid");
        assert_eq!(p.alpha, 1.0);
        assert_eq!(p.scale, 0.5, "symbols wider than 64 px shrink");
        // Not clamped: the icon sits on the target (300 px above the centre).
        assert!((p.centre[1] - 240.0).abs() < 1e-3, "{:?}", p.centre);
        assert!(p.arrow.is_none());
    }

    #[test]
    fn distance_alpha_from_the_character() {
        let c = [10.0, 0.0];
        assert_eq!(distance_alpha(c, [10.0, 400.0], BROKEN_MAX_DISTANCE), 1.0);
        assert_eq!(distance_alpha(c, [510.0, 0.0], BROKEN_MAX_DISTANCE), 1.0);
        assert!((distance_alpha(c, [760.0, 0.0], BROKEN_MAX_DISTANCE) - 0.5).abs() < 1e-6);
        assert!(distance_alpha(c, [1010.0, 0.0], BROKEN_MAX_DISTANCE) <= 0.0);
    }

    #[test]
    fn clamped_icons_get_an_arrow_and_spread() {
        let mut ind = Indicators::default();
        let c = camera();
        let a = ind
            .place([990.0, 0.0], &c, BROKEN_RANGE, 64.0, 1.0, 1.0, None)
            .expect("a");
        // 0.4 × 1920 = 768 px right of the centre.
        assert!(
            (a.centre[0] - (960.0 + 768.0)).abs() < 1e-2,
            "{:?}",
            a.centre
        );
        assert!(a.arrow.is_some());
        let b = ind
            .place([990.0, 0.0], &c, BROKEN_RANGE, 64.0, 1.0, 1.0, None)
            .expect("b");
        assert!(
            b.centre[1] < a.centre[1],
            "the second one is pushed to 0.05 rad"
        );
    }
}
