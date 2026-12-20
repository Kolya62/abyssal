// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The HUD layout areas and the health window rectangles.
//! Rules: `docs/specs/character-hud.md` §2, §7.2.

use abyssal_font::GuiScale;

use crate::rect::Rect;

/// Truncates toward zero (`int` of §1).
pub fn int(v: f32) -> i32 {
    v as i32
}

/// Every HUD area of §2.2 for one screen and scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudLayout {
    /// Back-buffer width.
    pub w: i32,
    /// Back-buffer height.
    pub h: i32,
    /// GUI scale `g`.
    pub g: f32,
    /// UI width (limited on ultrawide screens).
    pub ui_width: i32,
    /// Padding `p`.
    pub p: i32,
    /// Top button area.
    pub top_buttons: Rect,
    /// Bottom-right info area (portrait box).
    pub info: Rect,
    /// Portrait area.
    pub portrait: Rect,
    /// Health bar area.
    pub health_bar: Rect,
    /// Health bar affliction area.
    pub afflictions: Rect,
    /// Message area (top).
    pub messages: Rect,
    /// Chat box area.
    pub chat: Rect,
    /// Objective anchor.
    pub objective: Rect,
    /// Crew area.
    pub crew: Rect,
    /// Lower inventory area.
    pub lower_inventory: Rect,
    /// The centred "health window area" (feeds only the tutorial list).
    pub health_window_area: Rect,
    /// Tutorial objective list area.
    pub tutorial: Rect,
    /// Voting area.
    pub voting: Rect,
    /// Item HUD area.
    pub item_hud: Rect,
}

impl HudLayout {
    /// The areas for a `w`×`h` back buffer. `inventory_top` is the
    /// inventory's top (H − 30 before the first Default layout);
    /// `bar_slice` is the non-slice width of the `CharacterHealthBar`
    /// frame sprite (vanilla 46, 0 without the style).
    pub fn new(
        w: u32,
        h: u32,
        hud_scale: f32,
        inventory_scale: f32,
        inventory_top: i32,
        bar_slice: i32,
    ) -> Self {
        let gs = GuiScale::new(w, h, hud_scale, inventory_scale);
        let g = gs.scale;
        let (wi, hi) = (w as i32, h.max(1) as i32);
        let aspect = w as f32 / h.max(1) as f32;
        let a = if aspect < 1.4 {
            1.0 - (1.4 - aspect)
        } else {
            1.0
        };
        let p = int(11.0 * g);
        let top_buttons = Rect::new(p, p, wi - 2 * p, int(50.0 * g));
        let (iw, ih) = (int(142.0 * g), int(98.0 * g));
        let info = Rect::new(wi - 2 * p - iw, hi - 2 * p - ih, iw, ih);
        let s = int(ih as f32 * 0.95);
        let portrait = Rect::new(wi - s, info.bottom() - s + int(p as f32 / 2.0), s, s);
        // Matches original behaviour: ⌊1/g⌋ moves the bar one pixel right at
        // g ≤ 1.
        let floor_inv = if g > 0.0 { (1.0 / g).floor() as i32 } else { 0 };
        let hw = iw + int(bar_slice as f32 * g.min(1.0));
        let hh = int(50.0 * g);
        let health_bar = Rect::new(
            info.right() - hw + floor_inv,
            info.y - hh + int(10.0 * g),
            hw,
            hh,
        );
        let afflictions = Rect::new(
            health_bar.x,
            health_bar.y - p - int(50.0 * g),
            health_bar.w,
            int(50.0 * g),
        );
        let mw = wi / 3;
        let messages = Rect::new(
            (wi - mw) / 2,
            top_buttons.bottom() + top_buttons.h,
            mw,
            top_buttons.h,
        );
        let cw = int(475.0 * g * a);
        let ch = int((0.25 * hi as f32).max(150.0));
        let chat = Rect::new(p, hi - p - ch, cw, ch);
        let objective = Rect::new(p, chat.y - int(150.0 * g), int(250.0 * g), 0);
        let y0 = top_buttons.bottom() + p;
        let crew = Rect::new(
            p,
            y0,
            int((400.0 * g).clamp(220.0, (0.4 * hi as f32).max(220.0))),
            objective.y - p - y0,
        );
        let lower_inventory = Rect::new(
            chat.right() + 7 * p,
            inventory_top,
            wi - 9 * p - chat.w,
            hi - inventory_top,
        );
        let hw_w = int(0.5 * wi as f32);
        let hw_h = int(0.5 * wi as f32 * 0.65);
        let health_window_area = Rect::new(wi / 2 - hw_w / 2, hi / 2 - hw_h / 2, hw_w, hw_h);
        let x0 = health_window_area.right() + p;
        let tutorial = Rect::new(x0, y0, wi - p - x0, afflictions.y - p - y0);
        let vw = int(400.0 * g);
        let voting = Rect::new(wi - p - vw, p + top_buttons.h, vw, 0);
        let item_hud = Rect::new(
            0,
            top_buttons.bottom(),
            wi,
            hi - top_buttons.bottom() - lower_inventory.h,
        );
        Self {
            w: wi,
            h: hi,
            g,
            ui_width: gs.ui_width as i32,
            p,
            top_buttons,
            info,
            portrait,
            health_bar,
            afflictions,
            messages,
            chat,
            objective,
            crew,
            lower_inventory,
            health_window_area,
            tutorial,
            voting,
            item_hud,
        }
    }

    /// The affliction row as a component built from its area (§2.4): on
    /// ultrawide screens the width shrinks by UI width / W.
    pub fn affliction_row(&self) -> Rect {
        let r = self.afflictions;
        if self.ui_width == self.w {
            return r;
        }
        let w = int(r.w as f32 * self.ui_width as f32 / self.w as f32);
        Rect::new(r.x, r.y, w, r.h)
    }

    /// The health window frame (§7.2): (0.35, 0.6) of min(UI width, H),
    /// bottom p above the chat box; `left` = the other character's window
    /// at the lower inventory x, else the own window at the right edge.
    pub fn health_window(&self, left: bool) -> Rect {
        let basis = self.ui_width.min(self.h) as f32;
        let (w, h) = (int(0.35 * basis), int(0.6 * basis));
        let bottom = self.chat.y - self.p;
        let x = if left {
            self.lower_inventory.x
        } else {
            self.w - self.p - w
        };
        Rect::new(x, bottom - h, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(x, y, w, h)
    }

    /// The §2.3 table, column by column.
    #[test]
    fn areas_match_the_spec_table() {
        struct Col {
            w: u32,
            h: u32,
            scale: f32,
            rows: [Rect; 15],
        }
        let cols = [
            Col {
                w: 1920,
                h: 1080,
                scale: 1.0,
                rows: [
                    r(11, 11, 1898, 50),
                    r(1756, 960, 142, 98),
                    r(1827, 970, 93, 93),
                    r(1711, 920, 188, 50),
                    r(1711, 859, 188, 50),
                    r(640, 111, 640, 50),
                    r(11, 799, 475, 270),
                    r(11, 649, 250, 0),
                    r(11, 72, 400, 566),
                    r(563, 1050, 1346, 30),
                    r(1451, 72, 458, 776),
                    r(1509, 61, 400, 0),
                    r(0, 61, 1920, 989),
                    r(1531, 140, 378, 648),
                    r(563, 140, 378, 648),
                ],
            },
            Col {
                w: 1920,
                h: 1080,
                scale: 0.75,
                rows: [
                    r(8, 8, 1904, 37),
                    r(1798, 991, 106, 73),
                    r(1851, 999, 69, 69),
                    r(1765, 961, 140, 37),
                    r(1765, 916, 140, 37),
                    r(640, 82, 640, 37),
                    r(8, 802, 356, 270),
                    r(8, 690, 187, 0),
                    r(8, 53, 300, 629),
                    r(420, 1050, 1492, 30),
                    r(1448, 53, 464, 855),
                    r(1612, 45, 300, 0),
                    r(0, 45, 1920, 1005),
                    r(1534, 146, 378, 648),
                    r(420, 146, 378, 648),
                ],
            },
            Col {
                w: 1920,
                h: 1080,
                scale: 1.25,
                rows: [
                    r(13, 13, 1894, 62),
                    r(1717, 932, 177, 122),
                    r(1805, 945, 115, 115),
                    r(1671, 882, 223, 62),
                    r(1671, 807, 223, 62),
                    r(640, 137, 640, 62),
                    r(13, 797, 593, 270),
                    r(13, 610, 312, 0),
                    r(13, 88, 432, 509),
                    r(697, 1050, 1210, 30),
                    r(1453, 88, 454, 706),
                    r(1407, 75, 500, 0),
                    r(0, 75, 1920, 975),
                    r(1529, 136, 378, 648),
                    r(697, 136, 378, 648),
                ],
            },
            Col {
                w: 1280,
                h: 720,
                scale: 1.0,
                rows: [
                    r(7, 7, 1266, 33),
                    r(1172, 641, 94, 65),
                    r(1219, 648, 61, 61),
                    r(1143, 614, 124, 33),
                    r(1143, 574, 124, 33),
                    r(427, 73, 426, 33),
                    r(7, 533, 316, 180),
                    r(7, 433, 166, 0),
                    r(7, 47, 266, 379),
                    r(372, 690, 901, 30),
                    r(967, 47, 306, 520),
                    r(1007, 40, 266, 0),
                    r(0, 40, 1280, 650),
                    // The spec's table says 251 wide (U7): 0.35 × 720 in
                    // single precision is exactly 252.
                    r(1021, 94, 252, 432),
                    r(372, 94, 252, 432),
                ],
            },
            Col {
                w: 2560,
                h: 1440,
                scale: 1.0,
                rows: [
                    r(14, 14, 2532, 66),
                    r(2343, 1282, 189, 130),
                    r(2437, 1296, 123, 123),
                    r(2297, 1229, 235, 66),
                    r(2297, 1149, 235, 66),
                    r(853, 146, 853, 66),
                    r(14, 1066, 633, 360),
                    r(14, 866, 333, 0),
                    r(14, 94, 533, 758),
                    r(745, 1410, 1801, 30),
                    r(1934, 94, 612, 1041),
                    r(2013, 80, 533, 0),
                    r(0, 80, 2560, 1330),
                    // The spec's table says 503 wide (U7): 0.35 × 1440 in
                    // single precision is exactly 504.
                    r(2042, 188, 504, 864),
                    r(745, 188, 504, 864),
                ],
            },
            Col {
                w: 2560,
                h: 1080,
                scale: 1.0,
                rows: [
                    r(11, 11, 2538, 50),
                    r(2396, 960, 142, 98),
                    r(2467, 970, 93, 93),
                    r(2351, 920, 188, 50),
                    r(2351, 859, 188, 50),
                    r(853, 111, 853, 50),
                    r(11, 799, 475, 270),
                    r(11, 649, 250, 0),
                    r(11, 72, 400, 566),
                    r(563, 1050, 1986, 30),
                    r(1931, 72, 618, 776),
                    r(2149, 61, 400, 0),
                    r(0, 61, 2560, 989),
                    r(2171, 140, 378, 648),
                    r(563, 140, 378, 648),
                ],
            },
            Col {
                w: 1280,
                h: 1024,
                scale: 1.0,
                rows: [
                    r(8, 8, 1264, 40),
                    r(1150, 929, 114, 79),
                    r(1205, 937, 75, 75),
                    r(1114, 897, 151, 40),
                    r(1114, 849, 151, 40),
                    r(427, 88, 426, 40),
                    r(8, 760, 325, 256),
                    r(8, 639, 201, 0),
                    r(8, 56, 322, 575),
                    r(389, 994, 883, 30),
                    r(968, 56, 304, 785),
                    r(950, 48, 322, 0),
                    r(0, 48, 1280, 946),
                    r(914, 138, 358, 614),
                    r(389, 138, 358, 614),
                ],
            },
        ];
        for c in &cols {
            let l = HudLayout::new(c.w, c.h, c.scale, 1.0, c.h as i32 - 30, 46);
            let got = [
                l.top_buttons,
                l.info,
                l.portrait,
                l.health_bar,
                l.afflictions,
                l.messages,
                l.chat,
                l.objective,
                l.crew,
                l.lower_inventory,
                l.tutorial,
                l.voting,
                l.item_hud,
                l.health_window(false),
                l.health_window(true),
            ];
            for (k, (g, want)) in got.iter().zip(&c.rows).enumerate() {
                assert_eq!(g, want, "{}×{} h{} row {k}", c.w, c.h, c.scale);
            }
        }
    }

    #[test]
    fn inventory_top_moves_only_lower_areas() {
        let a = HudLayout::new(1920, 1080, 1.0, 1.0, 1050, 46);
        let b = HudLayout::new(1920, 1080, 1.0, 1.0, 969, 46);
        assert_eq!(b.lower_inventory, r(563, 969, 1346, 111));
        assert_eq!(b.item_hud, r(0, 61, 1920, 908));
        assert_eq!(a.health_bar, b.health_bar);
        assert_eq!(a.info, b.info);
    }

    #[test]
    fn bar_moves_one_pixel_at_g_one() {
        let at = |s: f32| HudLayout::new(1920, 1080, s, 1.0, 1050, 46);
        assert_eq!(at(1.0).health_bar.x, at(1.0).info.right() - 188 + 1);
        let big = at(1.01);
        assert_eq!(
            big.health_bar.x,
            big.info.right() - big.health_bar.w,
            "no shift above g = 1"
        );
        // Without the style the bar is as wide as the info area.
        let none = HudLayout::new(1920, 1080, 1.0, 1.0, 1050, 0);
        assert_eq!(none.health_bar.w, 142);
    }

    #[test]
    fn ultrawide_affliction_row_shrinks() {
        let l = HudLayout::new(2560, 1080, 1.0, 1.0, 1050, 46);
        assert_eq!(l.affliction_row(), r(2351, 859, 141, 50));
        let n = HudLayout::new(1920, 1080, 1.0, 1.0, 1050, 46);
        assert_eq!(n.affliction_row(), n.afflictions);
    }
}
