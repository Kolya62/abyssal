// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World indicators: the shared indicator primitive (distance fade, the
//! screen-edge offset mode with angle de-overlap and the pointing arrow)
//! and its users here, the icons of broken items and of orders.
//! Rules: `docs/specs/character-hud.md` §11.1, §11.3, §11.4.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use super::model::HudCamera;
use super::paint;
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::inventory::Icon;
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

/// Icons of standing reports: max distance of the distance alpha and size
/// (§11.3).
pub const ORDER_MAX_DISTANCE: f32 = 450.0;
const SMALL_ORDER: f32 = 0.5;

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
                // Matches original behaviour: the sprite points up.
                to[1].atan2(to[0]) + FRAC_PI_2,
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

/// The icon of an order at its target (§11.3).
#[derive(Debug, Clone, PartialEq)]
pub struct OrderIcon {
    /// World position of the target (drawn frame).
    pub position: [f32; 2],
    /// The order's symbol.
    pub icon: Icon,
    /// The order's colour.
    pub color: Color,
    /// Alpha.
    pub alpha: f32,
    /// A standing report: half size, right on its target. Else the full
    /// indicator, which stays on the screen and points to the target.
    pub small: bool,
    /// How many icons the same target already has.
    pub nth: usize,
}

/// Alpha of an active order's icon: fading ones by the seconds left,
/// standing ones by the distance to the character (§11.3).
pub fn order_alpha(fade_out: Option<f32>, character: [f32; 2], target: [f32; 2]) -> f32 {
    match fade_out {
        Some(left) => (left / 10.0).clamp(0.2, 1.0),
        None => distance_alpha(character, target, ORDER_MAX_DISTANCE),
    }
}

/// Draws the icons of orders and reports at their targets (§11.3).
pub fn draw_orders(
    ui: &mut Ui,
    list: &mut UiDrawList,
    indicators: &mut Indicators,
    camera: &HudCamera,
    orders: &[OrderIcon],
) {
    let arrow = paint::slot_icon(ui, "Arrow");
    let g = ui.scale().scale;
    for o in orders {
        let [_, _, w, h] = o.icon.source;
        // Several on one target stand side by side.
        let at = [o.position[0] + w * 1.5 * o.nth as f32, o.position[1]];
        let color = o.color.mul_alpha(o.alpha);
        if o.small {
            let scale = (MAX_SYMBOL_WIDTH / w.max(1.0)).min(1.0) * SMALL_ORDER * g;
            let c = camera.to_screen(at);
            let (w, h) = (w * scale, h * scale);
            let color = color.mul_alpha(o.alpha);
            paint::icon_quad(list, &o.icon, [c[0] - w / 2.0, c[1] - h / 2.0, w, h], color);
            continue;
        }
        let Some(p) = indicators.place(at, camera, BROKEN_RANGE, w, 1.0, g, None) else {
            continue;
        };
        let color = color.mul_alpha(p.alpha);
        let (w, h) = (w * p.scale, h * p.scale);
        let dst = [p.centre[0] - w / 2.0, p.centre[1] - h / 2.0, w, h];
        paint::icon_quad(list, &o.icon, dst, color);
        if let (Some(a), Some(at)) = (&arrow, p.arrow) {
            pointer(list, a, at, color);
        }
    }
}

/// The arrow from an icon at the screen's edge towards its target.
fn pointer(list: &mut UiDrawList, a: &Icon, (at, rotation): ([f32; 2], f32), color: Color) {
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
        if let (Some(a), Some(at)) = (&arrow, p.arrow) {
            pointer(list, a, at, color);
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
            ..HudCamera::default()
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
    fn reports_fade_and_standing_ones_need_the_viewer_near() {
        let me = [0.0, 0.0];
        assert_eq!(order_alpha(Some(60.0), me, [9000.0, 0.0]), 1.0);
        assert_eq!(order_alpha(Some(5.0), me, me), 0.5);
        assert_eq!(order_alpha(Some(0.5), me, me), 0.2);
        assert_eq!(order_alpha(None, me, [225.0, 0.0]), 1.0);
        assert!(order_alpha(None, me, [450.0, 0.0]) <= 0.0);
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

    /// The arrow's picture points up: it is not turned for a target above
    /// and lies on its side for one to the right (reported from play
    /// 2026-12-22: it pointed left with the target above).
    #[test]
    fn the_arrow_points_at_its_target() {
        let c = camera();
        // World y goes up, screen angles go clockwise.
        for (target, wanted, offset) in [
            ([0.0, 2000.0], 0.0, [0.0, -1.0]),
            ([3000.0, 0.0], FRAC_PI_2, [1.0, 0.0]),
            ([0.0, -2000.0], PI, [0.0, 1.0]),
        ] {
            let p = Indicators::default()
                .place(target, &c, BROKEN_RANGE, 64.0, 1.0, 1.0, Some(1.0))
                .expect("placed");
            let (at, turn) = p.arrow.expect("an arrow");
            assert!((turn - wanted).abs() < 1e-3, "{target:?}: {turn}");
            for k in 0..2 {
                let d = at[k] - p.centre[k];
                let sign = if d.abs() < 1.0 { 0.0 } else { d.signum() };
                assert_eq!(sign, offset[k], "{target:?}");
            }
        }
    }
}
