// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The operated turret's HUD: screen tint, battery charge bar with the
//! required-charge marker, ammunition slots and the low-power, no-ammo and
//! broken-loader flashes. Drawn immediately (no GUI components, never
//! hit-tested), before the crosshair.
//!
//! Rules: `docs/specs/turret-hud.md` §3 (order), §5 (tint), §6 (bar), §7
//! (slots and flash outline), §10 (no interaction), §16 (quirks).

use abyssal_core::collections::HashMap;

use super::InventoryHud;
use super::draw::{SLOT_SOURCE, icon_at, named_color, nine_slice, quad, style_sprite};
use super::layout::{inflate, int};
use super::model::{HudItem, HudTexts, Icon, ItemId};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::{TooltipPlacement, Ui};

/// Matches original behaviour: the bar's relative size, minimum size and
/// bottom offset (§6.1), the fill sprite's 30-px left/right borders and the
/// slice-scale reference sizes, the slots per row (§7.1), the broken icon's
/// source height (§7.3).
const BAR_REL: [f32; 2] = [0.18, 0.03];
const BAR_MIN: [i32; 2] = [100, 20];
const BAR_OFFSET: f32 = 0.01;
const FILL_BORDER: f32 = 30.0;
const SLICE_REF: [f32; 2] = [64.0, 60.0];
const PER_ROW: usize = 6;
const BROKEN_ICON_SIZE: f32 = 123.0;

/// Which flash runs (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TurretFlags {
    /// Low power.
    pub low_power: bool,
    /// No ammunition.
    pub no_ammo: bool,
    /// A linked loader is broken.
    pub loader_broken: bool,
}

/// The battery state of the turret (§4.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TurretBattery {
    /// Σ charge.
    pub charge: f32,
    /// Σ effective capacity.
    pub capacity: f32,
    /// E: total power consumption of the turret item.
    pub consumption: f32,
    /// The turret's own `PowerConsumption` (marker).
    pub own_consumption: f32,
    /// Instantaneous power covers a shot.
    pub has_power: bool,
}

impl TurretBattery {
    /// Bar value: 1 without consumption, else charge / capacity (0 without
    /// capacity).
    pub fn fill(&self) -> f32 {
        if self.consumption <= 0.0 {
            1.0
        } else if self.capacity > 0.0 {
            (self.charge / self.capacity).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Charge × 3600 > E.
    pub fn charged(&self) -> bool {
        self.charge * 3600.0 > self.consumption
    }
}

/// What the turret HUD shows this frame (`turret-hud.md` §4, §18 model).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TurretHud {
    /// `HudTint` (RGBA bytes).
    pub tint: [u8; 4],
    /// `ShowChargeIndicator`.
    pub show_charge: bool,
    /// `ShowProjectileIndicator`.
    pub show_projectile: bool,
    /// Battery status.
    pub battery: TurretBattery,
    /// The ammunition list (items or empty entries).
    pub entries: Vec<Option<ItemId>>,
    /// The items of the entries.
    pub items: HashMap<ItemId, HudItem>,
    /// Running flashes.
    pub flags: TurretFlags,
    /// Flash timer (s).
    pub flash_time: f32,
    /// The bar's local scale (kept after a low-power flash, §6.4).
    pub bar_scale: f32,
    /// Draw "no signal" after the turret's parts (§1): the turret's user is
    /// not C or the turret is not actively used.
    pub no_signal: bool,
}

/// Matches original behaviour: the "no signal" text's centre at
/// (W / 2, 0.3 H), its padding 10 × GUI scale and background alpha (§1).
const NO_SIGNAL_CENTRE: [f32; 2] = [0.5, 0.3];
const NO_SIGNAL_PADDING: f32 = 10.0;
const NO_SIGNAL_BACKGROUND: f32 = 0.66;

/// The "no signal" text's top-left for a text of `size` on a `w` × `h`
/// screen, and its background padding at GUI scale `g` (§1).
pub fn no_signal_layout(w: i32, h: i32, size: [f32; 2], g: f32) -> ([f32; 2], f32) {
    (
        [
            w as f32 * NO_SIGNAL_CENTRE[0] - size[0] / 2.0,
            h as f32 * NO_SIGNAL_CENTRE[1] - size[1] / 2.0,
        ],
        int(NO_SIGNAL_PADDING * g) as f32,
    )
}

/// The bar rectangle (§6.1) for a screen `w` × `h`, UI width `ui_w` and the
/// bar's local scale `k`.
pub fn bar_rect(w: i32, h: i32, ui_w: f32, k: f32) -> Rect {
    let bw = (int(ui_w * BAR_REL[0]).max(BAR_MIN[0]) as f32 * k) as i32;
    let bh = (int(h as f32 * BAR_REL[1]).max(BAR_MIN[1]) as f32 * k) as i32;
    Rect::new(w / 2 - bw / 2, h - bh - int(h as f32 * BAR_OFFSET), bw, bh)
}

/// The fill rectangle of the bar at `value` (§6.1): border scale
/// s = clamp(min(1, w/64, h/60, slice), 0.1, 10), left border 30 s, width
/// round((w − 2b) × value) (at least 1), full height.
pub fn fill_rect(bar: Rect, value: f32, slice: f32) -> Rect {
    let s = 1.0f32
        .min(bar.w as f32 / SLICE_REF[0])
        .min(bar.h as f32 / SLICE_REF[1])
        .min(slice)
        .clamp(0.1, 10.0);
    let b = FILL_BORDER * s;
    let w = ((bar.w as f32 - 2.0 * b) * value.clamp(0.0, 1.0))
        .round()
        .max(1.0) as i32;
    Rect::new(bar.x + int(b), bar.y, w, bar.h)
}

/// The required-charge marker x (§6.3), `None` without capacity or when
/// it would be off-screen far away (§16.6).
pub fn marker_x(full: Rect, own: f32, capacity: f32) -> Option<i32> {
    if capacity <= 0.0 {
        return None;
    }
    let x = own / (capacity * 3600.0) * full.w as f32;
    x.is_finite().then(|| full.x + int(x))
}

/// The slot rectangles (§7.1) of `n` entries above the bar; also the top
/// row's rectangle (origin, row width, slot height). Nothing for n = 0.
pub fn slot_rects(n: usize, bar: Rect, screen_w: i32, u: f32, g: f32) -> (Vec<Rect>, Rect) {
    if n == 0 {
        return (Vec::new(), Rect::new(0, 0, 0, 0));
    }
    let (sw, sh) = (int(68.425 * u), int(69.0 * u));
    let (dx, dy) = (int(5.0 * g), int(20.0 * g));
    let q = n.min(PER_ROW);
    let rows = n.div_ceil(q) as i32;
    let tw = q as i32 * sw + (q as i32 - 1) * dx;
    let ox = screen_w / 2 - tw / 2;
    let oy = bar.y - (sh + dy) * rows;
    let rects = (0..n)
        .map(|i| {
            Rect::new(
                ox + (i % q) as i32 * (sw + dx),
                oy + (i / q) as i32 * (sh + dy),
                sw,
                sh,
            )
        })
        .collect();
    (rects, Rect::new(ox, oy, tw, sh))
}

/// The flash outline rectangle (§7.3): the top row inflated by
/// lerp(3, 8, |sin 5t|), truncated.
pub fn flash_rect(top_row: Rect, t: f32) -> Rect {
    let e = 3.0 + (8.0 - 3.0) * (5.0 * t).sin().abs();
    inflate(top_row, int(e), int(e))
}

/// The bar's local scale during a low-power flash (§6.4).
pub fn flash_scale(t: f32) -> f32 {
    1.0 + 0.02 * (15.0 * t).sin()
}

impl InventoryHud {
    /// Draws the turret HUD (§3 steps 2, 4, 5), then the controller's "no
    /// signal" text when the turret is not operated by C (§1).
    pub fn draw_turret(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        hud: &TurretHud,
        atlas: Option<&std::sync::Arc<std::path::Path>>,
        texts: &dyn HudTexts,
    ) {
        self.draw_turret_parts(ui, list, hud, atlas, texts);
        if !hud.no_signal {
            return;
        }
        let Some(text) = texts.text("sonarnosignal") else {
            return;
        };
        let size = crate::hud::character::paint::measure(ui, "LargeFont", &text);
        let (origin, padding) = no_signal_layout(self.m.w, self.m.h, size, self.m.g);
        let red = named_color(ui, "Red", Color::rgba(245, 105, 105, 255));
        crate::hud::character::paint::text_with_background(
            ui,
            list,
            "LargeFont",
            &text,
            origin,
            red,
            Color::rgba(0, 0, 0, 255).mul_alpha(NO_SIGNAL_BACKGROUND),
            padding,
        );
    }

    /// The turret's own HUD parts: tint, charge bar, ammunition slots and
    /// flashes.
    fn draw_turret_parts(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        hud: &TurretHud,
        atlas: Option<&std::sync::Arc<std::path::Path>>,
        texts: &dyn HudTexts,
    ) {
        let (w, h) = (self.m.w, self.m.h);
        // §5: the screen tint.
        let [r, g, b, a] = hud.tint;
        if a > 0 {
            list.rect(
                [0.0, 0.0, w as f32, h as f32],
                Color::rgba(r, g, b, 255)
                    .mul_alpha(f32::from(a) / 255.0)
                    .to_f32(),
            );
        }
        let t = hud.flash_time;
        let bar = bar_rect(w, h, ui.scale().ui_width as f32, hud.bar_scale);
        let battery = &hud.battery;
        // §6: the charge bar.
        if hud.show_charge && battery.consumption > 0.0 {
            let mut color = if !battery.charged() {
                named_color(ui, "Red", Color::rgba(245, 105, 105, 255))
            } else if battery.has_power {
                named_color(ui, "Green", Color::rgba(154, 213, 163, 255))
            } else {
                named_color(ui, "Orange", Color::rgba(243, 162, 50, 255))
            };
            let mut value = battery.fill();
            if hud.flags.low_power {
                value = 1.0;
                color = color.mul_alpha((12.0 * t).sin().max(0.0));
            }
            let style = ui.resources().styles.style("DeviceProgressBar").cloned();
            let frame = style
                .as_ref()
                .and_then(|s| s.child("GUIFrame"))
                .and_then(|f| f.sprites_for(State::None).next().cloned());
            let fill = style
                .as_ref()
                .and_then(|s| s.child("Slider"))
                .and_then(|f| f.sprites_for(State::None).next().cloned());
            if let Some(f) = &frame {
                nine_slice(ui, list, f, bar, Color::WHITE);
            }
            let area = fill_rect(bar, value, self.m.slice);
            if let Some(f) = &fill {
                list.clip(Some(area.to_f32()));
                nine_slice(ui, list, f, bar, color);
                list.clip(None);
            } else {
                list.rect(area.to_f32(), color.to_f32());
            }
            let full = fill_rect(bar, 1.0, self.m.slice);
            if let Some(x) = marker_x(full, battery.own_consumption, battery.capacity) {
                list.rect(
                    [x as f32, bar.y as f32, 2.0, bar.h as f32],
                    Color::WHITE.mul_alpha(0.5).to_f32(),
                );
            }
        }
        // §7: the ammunition slots.
        if !hud.show_projectile {
            return;
        }
        let (rects, top) = slot_rects(hud.entries.len(), bar, w, self.m.u, self.m.g);
        for (entry, r) in hud.entries.iter().zip(&rects) {
            self.draw_free_slot(ui, list, *r, entry.and_then(|i| hud.items.get(&i)), atlas);
        }
        if rects.is_empty() || !(hud.flags.no_ammo || hud.flags.loader_broken) {
            return;
        }
        let outline = flash_rect(top, t);
        let red = named_color(ui, "Red", Color::rgba(245, 105, 105, 255))
            .mul_alpha((12.0 * t).sin().max(0.5));
        crate::hud::character::paint::outline(list, outline.to_f32(), red, 3.0);
        if hud.flags.no_ammo {
            return;
        }
        if let Some(icon) = crate::hud::character::paint::slot_icon(ui, "BrokenIcon") {
            let c = outline.center();
            icon_at(
                list,
                &icon,
                [c[0] as f32, c[1] as f32],
                outline.h as f32 / BROKEN_ICON_SIZE,
                red,
            );
        }
        if let Some(text) = texts.text("turretloaderbroken") {
            let g = self.m.g;
            let at = Rect::new(
                top.x + top.w + int(10.0 * g),
                top.y + top.h / 2 - int(9.0 * g),
                0,
                0,
            );
            ui.draw_tooltip_at(list, at, &text, TooltipPlacement::BelowCenter);
        }
    }

    /// One slot without an inventory (§7.2): white slot sprite, the item's
    /// condition or contained-state bar below it, quality glow and icon
    /// with shadow; no stack count, hotkey or highlight.
    fn draw_free_slot(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        r: Rect,
        item: Option<&HudItem>,
        atlas: Option<&std::sync::Arc<std::path::Path>>,
    ) {
        if let Some(atlas) = atlas {
            quad(list, atlas, SLOT_SOURCE, r.to_f32(), Color::WHITE);
        }
        let Some(x) = item else { return };
        let indicator = x.container.as_ref().and_then(|c| c.indicator.clone());
        if x.damaged()
            && !x.hide_condition_bar
            && !x
                .container
                .as_ref()
                .is_some_and(|c| c.condition_in_indicator && c.indicator.is_some())
        {
            let area = if indicator.is_some() {
                self.m.inside_strip(r)
            } else {
                self.m.outside_strip(r, -1)
            };
            self.draw_bar(
                ui,
                list,
                area,
                x.condition_fraction(),
                "Default",
                false,
                false,
            );
        }
        if let Some(ind) = &indicator {
            self.draw_bar(
                ui,
                list,
                self.m.outside_strip(r, -1),
                ind.value,
                &ind.style,
                false,
                false,
            );
        }
        if x.quality != 0
            && let Some(glow) = style_sprite(ui, "InnerGlowSmall", State::None)
        {
            let name = match x.quality {
                -1 => "ItemQualityColorPoor",
                1 => "ItemQualityColorGood",
                2 => "ItemQualityColorExcellent",
                3 => "ItemQualityColorMasterwork",
                _ => "ItemQualityColorNormal",
            };
            let c = named_color(ui, name, Color::WHITE).mul_alpha(0.5);
            nine_slice(ui, list, &glow, r, c);
        }
        if let Some(icon) = &x.icon {
            draw_icon(list, icon, r, x.color);
        }
    }
}

/// An item icon with its shadow, scaled to the slot (§5.2).
fn draw_icon(list: &mut UiDrawList, icon: &Icon, r: Rect, color: Color) {
    let [_, _, w, h] = icon.source;
    let scale = ((r.w as f32 - 10.0) / w)
        .min((r.h as f32 - 10.0) / h)
        .min(2.0);
    let c = r.center();
    let pos = [c[0] as f32, c[1] as f32];
    icon_at(
        list,
        icon,
        [pos[0] + 2.0, pos[1] + 2.0],
        scale,
        Color::BLACK.mul_alpha(0.6),
    );
    icon_at(list, icon, pos, scale, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_signal_is_centred_at_three_tenths() {
        // 1080p, GUI scale 1: a 200 × 40 text centred at (960, 324).
        let (o, pad) = no_signal_layout(1920, 1080, [200.0, 40.0], 1.0);
        assert_eq!(o, [860.0, 304.0]);
        assert_eq!(pad, 10.0);
        // 4K at GUI scale 2.05: padding int(20.5) = 20.
        let (o, pad) = no_signal_layout(3840, 2160, [400.0, 80.0], 2.05);
        assert_eq!(o, [1720.0, 608.0]);
        assert_eq!(pad, 20.0);
    }

    #[test]
    fn bar_geometry_matches_the_table() {
        // §13.1 / §13.2 rows (local scale 1).
        let cases = [
            (1920, 1080, 1920.0, [788, 1038, 345, 32], [804, 313]),
            (1280, 720, 1280.0, [525, 692, 230, 21], [535, 209]),
            (2560, 1440, 2560.0, [1050, 1383, 460, 43], [1071, 417]),
            (3840, 2160, 3840.0, [1575, 2075, 691, 64], [1605, 631]),
            (2560, 1080, 1920.0, [1108, 1038, 345, 32], [1124, 313]),
            (1280, 1024, 1280.0, [525, 984, 230, 30], [540, 200]),
            (800, 600, 800.0, [328, 574, 144, 20], [338, 124]),
        ];
        for (w, h, ui_w, bar, fill) in cases {
            let r = bar_rect(w, h, ui_w, 1.0);
            assert_eq!([r.x, r.y, r.w, r.h], bar, "{w}×{h}");
            let f = fill_rect(r, 1.0, 1.0);
            assert_eq!([f.x, f.w], fill, "{w}×{h} fill");
            assert_eq!((f.y, f.h), (r.y, r.h));
        }
        // §6.4 quirk: the scale kept after a flash (k ≈ 1.016 → 350 × 32).
        let r = bar_rect(1920, 1080, 1920.0, 1.016);
        assert_eq!((r.w, r.h), (350, 32));
    }

    #[test]
    fn charge_model_and_marker() {
        let mut b = TurretBattery {
            charge: 40.0,
            capacity: 40.0,
            consumption: 1000.0,
            own_consumption: 1000.0,
            has_power: true,
        };
        assert_eq!(b.fill(), 1.0);
        assert!(b.charged());
        // §6.3 example: two supercapacitors (capacity 40), Praw 1000 → x 806.
        let full = Rect::new(804, 1038, 313, 32);
        assert_eq!(marker_x(full, 1000.0, 40.0), Some(806));
        b.charge = 0.0;
        assert!(!b.charged());
        assert_eq!(b.fill(), 0.0);
        // Capacity 0: empty bar and no marker (§16.6).
        b.capacity = 0.0;
        assert_eq!((b.fill(), marker_x(full, 1000.0, 0.0)), (0.0, None));
        // No consumption: full bar.
        b.consumption = 0.0;
        assert_eq!(b.fill(), 1.0);
    }

    #[test]
    fn slots_above_the_bar() {
        let bar = Rect::new(788, 1038, 345, 32);
        // §7.1, 1080p (u 0.8, g 1): one slot (933, 963, 54, 55).
        let (r, top) = slot_rects(1, bar, 1920, 0.8, 1.0);
        assert_eq!(r, [Rect::new(933, 963, 54, 55)]);
        assert_eq!(top, Rect::new(933, 963, 54, 55));
        // §13.3.
        let (r, _) = slot_rects(2, bar, 1920, 0.8, 1.0);
        assert_eq!((r[0].x, r[0].y), (904, 963));
        let (r, top) = slot_rects(6, bar, 1920, 0.8, 1.0);
        assert_eq!((r[0].x, r[0].y, top.w), (786, 963, 349));
        let (r, _) = slot_rects(7, bar, 1920, 0.8, 1.0);
        assert_eq!((r[0].x, r[0].y), (786, 888));
        assert_eq!((r[6].x, r[6].y), (786, 963));
        let (r, _) = slot_rects(12, bar, 1920, 0.8, 1.0);
        assert_eq!((r[0].x, r[0].y), (786, 888));
        assert!(slot_rects(0, bar, 1920, 0.8, 1.0).0.is_empty());
        // inventoryscale 1.25 (u 1.0): (926, 949, 68, 69).
        let (r, _) = slot_rects(1, bar, 1920, 1.0, 1.0);
        assert_eq!(r[0], Rect::new(926, 949, 68, 69));
    }

    #[test]
    fn flash_outline_and_scale() {
        let top = Rect::new(933, 963, 54, 55);
        // t = 0: e = 3.
        assert_eq!(flash_rect(top, 0.0), Rect::new(930, 960, 60, 61));
        // |sin 5t| = 1 at t = π/10: e = 8.
        let r = flash_rect(top, std::f32::consts::PI / 10.0);
        assert_eq!(r, Rect::new(925, 955, 70, 71));
        assert!((flash_scale(0.0) - 1.0).abs() < 1e-6);
        assert!((flash_scale(std::f32::consts::PI / 30.0) - 1.02).abs() < 1e-5);
    }
}
