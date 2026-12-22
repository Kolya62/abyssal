// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventory geometry: scales, the HUD areas the inventory uses, the
//! character inventory layouts, the item inventory grid and the pop-up
//! sub-inventories.
//! Rules: `docs/specs/inventory-hud.md` §1.3, §2, §3.

use abyssal_content::prefabs::inventory::slot;
use abyssal_font::GuiScale;

use crate::rect::Rect;

// Matches original behaviour: the slot background sprite is 119 × 120
// texels drawn at 0.575 (inventory-hud.md §2.1).
const SLOT_SPRITE: [f32; 2] = [119.0 * 0.575, 120.0 * 0.575];

/// Truncates a float toward zero (`inventory-hud.md` §1.3 `int`).
pub fn int(v: f32) -> i32 {
    v as i32
}

/// Inflates a rectangle by `dx`, `dy` on every side (§1.3).
pub fn inflate(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect::new(r.x - dx, r.y - dy, r.w + 2 * dx, r.h + 2 * dy)
}

/// The bounding box of two rectangles.
pub fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Do two rectangles overlap (half-open)?
pub fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// A rectangle moved by a truncated float offset.
pub fn offset(r: Rect, o: [f32; 2]) -> Rect {
    Rect::new(r.x + int(o[0]), r.y + int(o[1]), r.w, r.h)
}

/// The scales and sizes every inventory layout uses (§1.3, §2.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Back-buffer width.
    pub w: i32,
    /// Back-buffer height.
    pub h: i32,
    /// Inventory scale `u`.
    pub u: f32,
    /// GUI (HUD) scale `g`.
    pub g: f32,
    /// Aspect adjustment `a`.
    pub a: f32,
    /// Sliced-sprite scale.
    pub slice: f32,
    /// W/H > 2.3.
    pub ultrawide: bool,
    /// `hudscale` > 1 or `inventoryscale` > 1.
    pub hud_scaled: bool,
    /// Character slot rect size.
    pub slot: [i32; 2],
    /// Slot size used by the layout computations.
    pub layout_slot: [i32; 2],
    /// Character slot spacing.
    pub spacing: i32,
    /// Indicator height.
    pub ih: i32,
    /// Equip indicator height (float).
    pub eh: f32,
    /// Bottom offset of the slot row.
    pub bottom_offset: i32,
    /// Y of the upper row of the non-default layouts.
    pub upper_y: i32,
    /// HUD padding `p`.
    pub padding: i32,
}

impl Metrics {
    /// Metrics for a `w`×`h` back buffer and the two scale settings.
    pub fn new(w: u32, h: u32, hud_scale: f32, inventory_scale: f32) -> Self {
        let gs = GuiScale::new(w, h, hud_scale, inventory_scale);
        let (wi, hi) = (w as i32, h.max(1) as i32);
        let aspect = w as f32 / h.max(1) as f32;
        let a = if aspect >= 1.4 {
            1.0
        } else {
            1.0 - (1.4 - aspect)
        };
        let u = gs.inventory_scale;
        let g = gs.scale;
        let ua = u * a;
        let slot = [int(SLOT_SPRITE[0] * ua), int(SLOT_SPRITE[1] * ua)];
        let layout_slot = [int(SLOT_SPRITE[0] * u * a), int(SLOT_SPRITE[1] * u * a)];
        let spacing = int(5.0 * g);
        let ih = int(15.0 * u);
        let eh = 16.0 * u;
        let bottom_offset = layout_slot[1] + 2 * spacing + ih;
        Self {
            w: wi,
            h: hi,
            u,
            g,
            a,
            slice: gs.slice_scale,
            ultrawide: aspect > 2.3,
            hud_scaled: hud_scale > 1.0 || inventory_scale > 1.0,
            slot,
            layout_slot,
            spacing,
            ih,
            eh,
            bottom_offset,
            upper_y: hi - 2 * (bottom_offset + spacing) - int(eh),
            padding: int(11.0 * g),
        }
    }

    /// Slot pitch: slot width plus spacing.
    pub fn pitch(&self) -> i32 {
        self.layout_slot[0] + self.spacing
    }

    /// The equip button rectangle of a slot (§2.9).
    pub fn equip_button(&self, rect: Rect, dir: i32, draw_offset: [f32; 2]) -> Rect {
        let cy = rect.center()[1] as f32;
        let y = int(cy + dir as f32 * ((rect.h / 2) as f32 + 15.0 * self.u) - self.eh / 2.0);
        offset(Rect::new(rect.x, y, rect.w, int(self.eh)), draw_offset)
    }

    /// The outside indicator strip of a slot (§5.3).
    pub fn outside_strip(&self, r: Rect, dir: i32) -> Rect {
        let y = if dir < 0 {
            r.bottom() + self.padding / 2
        } else {
            r.y - self.padding / 2 - self.ih
        };
        inflate(Rect::new(r.x, y, r.w, self.ih), -4, 0)
    }

    /// The inside strip of a slot (§5.3).
    pub fn inside_strip(&self, r: Rect) -> Rect {
        let h = int(10.0 * self.g);
        Rect::new(r.x, r.bottom() - h, r.w, h)
    }
}

/// The HUD areas the inventory uses (§2.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudAreas {
    /// The bottom-right portrait box.
    pub info: Rect,
    /// The chat box.
    pub chat: Rect,
    /// Inventory top.
    pub inventory_top: i32,
    /// The lower inventory area.
    pub lower: Rect,
    /// The top button area.
    pub top_buttons: Rect,
    /// The item HUD area (container windows are clamped into it).
    pub item_hud: Rect,
}

impl HudAreas {
    /// The areas for an inventory top (H − 30 before the first Default
    /// layout).
    pub fn new(m: &Metrics, inventory_top: i32) -> Self {
        let p = m.padding;
        let (w, h) = (m.w, m.h);
        let info = Rect::new(
            w - 2 * p - int(142.0 * m.g),
            h - 2 * p - int(98.0 * m.g),
            int(142.0 * m.g),
            int(98.0 * m.g),
        );
        let ch = int((0.25 * h as f32).max(150.0));
        let chat = Rect::new(p, h - p - ch, int(475.0 * m.g * m.a), ch);
        let lower = Rect::new(
            chat.right() + 7 * p,
            inventory_top,
            w - 9 * p - chat.w,
            h - inventory_top,
        );
        let top_buttons = Rect::new(p, p, w - 2 * p, int(50.0 * m.g));
        let item_hud = Rect::new(
            0,
            top_buttons.bottom(),
            w,
            h - top_buttons.bottom() - lower.h,
        );
        Self {
            info,
            chat,
            inventory_top,
            lower,
            top_buttons,
            item_hud,
        }
    }
}

/// A character inventory layout (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CharLayout {
    /// The bottom row.
    #[default]
    Default,
    /// Own inventory while a health window is open or a character is
    /// selected.
    Right,
    /// The selected character's inventory.
    Left,
}

/// Slot groups (§2.2).
pub fn is_personal(t: u32) -> bool {
    matches!(
        t,
        slot::CARD
            | slot::BAG
            | slot::HEADSET
            | slot::INNER_CLOTHES
            | slot::OUTER_CLOTHES
            | slot::HEAD
    )
}

/// `RightHand` or `LeftHand`.
pub fn is_hand(t: u32) -> bool {
    t == slot::RIGHT_HAND || t == slot::LEFT_HAND
}

/// `HealthInterface` or a prosthetic slot.
pub fn is_health(t: u32) -> bool {
    t & slot::HEALTH_INTERFACE_SLOTS != 0
}

/// Slot positions of a character inventory (§2.4–§2.6). `hidden` is the
/// visibility of §2.10 at the time of the computation; `previous` keeps
/// slots a layout does not place.
pub fn character_positions(
    m: &Metrics,
    areas: &HudAreas,
    types: &[u32],
    hidden: &[bool],
    layout: CharLayout,
    previous: &[[i32; 2]],
) -> Vec<[i32; 2]> {
    let n = types.len();
    let mut pos: Vec<[i32; 2]> = (0..n)
        .map(|i| previous.get(i).copied().unwrap_or([0, 0]))
        .collect();
    let hidden_at = |i: usize| hidden.get(i).copied().unwrap_or(false);
    let pitch = m.pitch();
    let sw = m.layout_slot[0];
    let y = m.h - m.bottom_offset;
    match layout {
        CharLayout::Default => {
            let personal = types.iter().filter(|&&t| is_personal(t)).count() as i32;
            let normal = types
                .iter()
                .filter(|&&t| !is_personal(t) && !is_health(t))
                .count() as i32;
            let mut x = m.w / 2 - (normal * pitch) / 2;
            let mut personal_x = areas.info.x - sw - m.spacing;
            let limit = personal_x - personal * pitch;
            if x + normal * pitch > limit {
                x -= x + normal * pitch - limit;
            }
            for (i, &t) in types.iter().enumerate() {
                if is_personal(t) {
                    pos[i] = [personal_x, y];
                    personal_x -= pitch;
                } else {
                    pos[i] = [x, y];
                    x += pitch;
                }
            }
        }
        CharLayout::Right => {
            let mut x = areas.lower.right();
            for (i, &t) in types.iter().enumerate() {
                if !hidden_at(i) && !is_health(t) && !is_hand(t) && !is_personal(t) {
                    x -= pitch;
                }
            }
            let lower_x = x;
            let mut hand_x = lower_x;
            let mut personal_x = areas.lower.right() - sw - m.spacing;
            for (i, &t) in types.iter().enumerate() {
                if is_hand(t) {
                    pos[i] = [hand_x, m.upper_y];
                    hand_x += pitch;
                    continue;
                }
                if hidden_at(i) || is_health(t) {
                    continue;
                }
                if is_personal(t) {
                    pos[i] = [personal_x, m.upper_y];
                    personal_x -= pitch;
                } else {
                    pos[i] = [x, y];
                    x += pitch;
                }
            }
            let mut x = lower_x;
            for (i, &t) in types.iter().enumerate() {
                if hidden_at(i) && !is_hand(t) && !is_health(t) {
                    x -= pitch;
                    pos[i] = [x, y];
                }
            }
        }
        CharLayout::Left => {
            let mut x = areas.lower.x;
            if !m.ultrawide && m.hud_scaled {
                x -= areas.chat.w - 100;
            }
            let mut personal_x = x;
            for (i, &t) in types.iter().enumerate() {
                if hidden_at(i) || is_health(t) || is_hand(t) {
                    continue;
                }
                if is_personal(t) {
                    pos[i] = [personal_x, m.upper_y];
                    personal_x += pitch;
                } else {
                    pos[i] = [x, y];
                    x += pitch;
                }
            }
            let first_w = m.slot[0];
            let hand_x = x - first_w - m.spacing;
            for (i, &t) in types.iter().enumerate() {
                if t == slot::RIGHT_HAND {
                    pos[i] = [hand_x, m.upper_y];
                } else if t == slot::LEFT_HAND {
                    pos[i] = [hand_x - first_w - m.spacing, m.upper_y];
                } else if hidden_at(i) && !is_health(t) {
                    pos[i] = [x, y];
                    x += pitch;
                }
            }
        }
    }
    pos
}

/// Moves the health-interface slots into the health window's panel (§2.8):
/// under the limb they belong to, the others stacked from the top left.
pub fn health_positions(
    m: &Metrics,
    panel: &super::HealthPanel,
    types: &[u32],
    positions: &mut [[i32; 2]],
) {
    let [w, h] = m.slot;
    let mut y = panel.area.y;
    for (&t, at) in types.iter().zip(positions) {
        if !is_health(t) {
            continue;
        }
        *at = match panel.limbs.iter().find(|(s, _)| *s == t) {
            Some((_, limb)) => [
                limb.center()[0] - w / 2,
                int(limb.bottom() as f32 - h as f32 * 1.5),
            ],
            None => {
                let at = [panel.area.x, y];
                y += h + m.spacing;
                at
            }
        };
    }
}

/// The rectangles of one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlotGeom {
    /// The drawn square (without the draw offset).
    pub rect: Rect,
    /// The mouse hit area (without the draw offset).
    pub interact: Rect,
}

/// Derived character slot rectangles (§2.9): rect, interact rect
/// (inflated by 5 px) and the sub-inventory direction.
pub fn character_slot(m: &Metrics, pos: [i32; 2]) -> (SlotGeom, i32) {
    let rect = Rect::new(pos[0], pos[1], m.slot[0], m.slot[1]);
    let dir = (m.h / 2 - rect.center()[1]).signum();
    (
        SlotGeom {
            rect,
            interact: inflate(rect, 5, 5),
        },
        dir,
    )
}

/// An item inventory grid (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// Slot rectangles.
    pub slots: Vec<SlotGeom>,
    /// Padding: left, top, right, bottom (scaled).
    pub padding: [f32; 4],
}

impl Grid {
    /// The background frame: the union of the slot rects (plus `draw`
    /// offset) grown by the padding (§3.1).
    pub fn background(&self, draw: [f32; 2]) -> Option<Rect> {
        let mut it = self.slots.iter().map(|s| offset(s.rect, draw));
        let first = it.next()?;
        let u = it.fold(first, union);
        let [l, t, r, b] = self.padding.map(int);
        Some(Rect::new(u.x - l, u.y - t, u.w + l + r, u.h + t + b))
    }
}

/// Lays out an item inventory grid (§3.1): centred on the screen without
/// a target, else scaled non-uniformly into `target`.
pub fn item_grid(m: &Metrics, capacity: usize, slots_per_row: usize, target: Option<Rect>) -> Grid {
    let per_row = slots_per_row.max(1);
    if capacity == 0 {
        return Grid {
            slots: Vec::new(),
            padding: [0.0; 4],
        };
    }
    let u = m.u;
    let ih = m.ih as f32;
    let rows = capacity.div_ceil(per_row);
    let cols = per_row.min(capacity);
    let mut spacing = [5.0 * u, 5.0 * u + ih];
    let mut size = [60.0 * u, 60.0 * u];
    let mut padding = [5.0 * u, 5.0 * u + ih, 5.0 * u, 5.0 * u];
    let area = [
        cols as f32 * 60.0 * u + (cols as f32 - 1.0) * 5.0 * u + 10.0 * u,
        rows as f32 * 60.0 * u + (rows as f32 - 1.0) * (5.0 * u + ih) + 5.0 * u + ih + 5.0 * u,
    ];
    let (centre, top_left) = match target {
        None => {
            let c = [m.w as f32 / 2.0, m.h as f32 / 2.0];
            (c, [c[0] - area[0] / 2.0, c[1] - area[1] / 2.0])
        }
        Some(t) => {
            let scale = [t.w as f32 / area[0], t.h as f32 / area[1]];
            for k in 0..2 {
                spacing[k] *= scale[k];
                size[k] *= scale[k];
            }
            padding = [
                padding[0] * scale[0],
                padding[1] * scale[1],
                padding[2] * scale[0],
                padding[3] * scale[1],
            ];
            let c = t.center();
            (
                [c[0] as f32, c[1] as f32],
                [t.x as f32 + padding[0], t.y as f32 + padding[1]],
            )
        }
    };
    let slots = (0..capacity)
        .map(|i| {
            let row = i / per_row;
            let n = per_row.min(capacity - row * per_row) as f32;
            let column = (i - row * per_row) as f32;
            let row_width = int(size[0] * n + spacing[0] * (n - 1.0));
            let x = int(centre[0]) - row_width / 2 + int((size[0] + spacing[0]) * column);
            let y = int(top_left[1] + (size[1] + spacing[1]) * row as f32);
            let mut rect = Rect::new(x, y, int(size[0]), int(size[1]));
            let interact = Rect::new(
                int(x as f32 - spacing[0] / 2.0 - 1.0),
                int(y as f32 - spacing[1] / 2.0 - 1.0),
                int(rect.w as f32 + spacing[0] + 2.0),
                int(rect.h as f32 + spacing[1] + 2.0),
            );
            if rect.w > rect.h {
                rect = inflate(rect, (rect.h - rect.w) / 2, 0);
            } else {
                rect = inflate(rect, 0, (rect.w - rect.h) / 2);
            }
            SlotGeom { rect, interact }
        })
        .collect();
    Grid { slots, padding }
}

/// A sub-inventory laid out next to its parent slot (§3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SubLayout {
    /// Stored slot rectangles (the draw offset is added when drawing and
    /// hit-testing).
    pub slots: Vec<SlotGeom>,
    /// The common draw offset.
    pub draw_offset: [f32; 2],
    /// Total height `T`.
    pub total_height: f32,
    /// Column count.
    pub columns: usize,
    /// The last computed slot position (movable frame placement).
    pub last: [i32; 2],
    /// `spacing` used (x, y).
    pub spacing: [f32; 2],
}

/// The smooth-step of the open state.
pub fn smooth_step(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Inputs of a sub-inventory layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubParams {
    /// The parent slot rect (with its draw offset).
    pub parent: Rect,
    /// The parent's equip button rect (with its draw offset).
    pub parent_equip: Rect,
    /// The parent slot's direction.
    pub dir: i32,
    /// Slot count of the sub-inventory.
    pub capacity: usize,
    /// `slotsperrow`.
    pub slots_per_row: usize,
    /// Open state 0…1.
    pub open: f32,
    /// Saved minus original position of a moved window.
    pub moved: Option<[i32; 2]>,
}

/// Lays out a sub-inventory (§3.2).
pub fn sub_inventory(m: &Metrics, p: &SubParams) -> SubLayout {
    let spacing = [10.0 * m.u, (10.0 + 16.0) * m.u * m.a];
    let cap = p.capacity.max(1);
    let (pw, ph) = (p.parent.w, p.parent.h);
    let mut columns = ((cap as f32).sqrt().floor() as usize).clamp(1, p.slots_per_row.max(1));
    while columns < cap && (cap / columns) as f32 * (ph as f32 + spacing[1]) > m.h as f32 / 2.0 {
        columns += 1;
    }
    let width = int(pw as f32 * columns as f32 + spacing[0] * (columns as f32 - 1.0));
    let mut start_x = p.parent.center()[0] - int(width as f32 / 2.0);
    let mut start_y = if p.dir < 0 {
        p.parent_equip.y - ph - int(35.0 * m.u)
    } else {
        p.parent_equip.bottom() + int(10.0 * m.u)
    };
    if let Some([dx, dy]) = p.moved {
        start_x += dx;
        start_y += dy;
    }
    let total = (cap / columns) as f32 * (ph as f32 + spacing[1]);
    let e = int(20.0 * m.u);
    start_x = start_x.max(e);
    start_x -= (start_x + width - m.w + e).max(0);
    start_y = start_y.max(int(total) - e / 2);
    let extra = if p.moved.is_some() {
        int(40.0 * m.u)
    } else {
        0
    };
    start_y -= (start_y - m.h + 2 * e + extra).max(0);
    let shift = int(total) * -p.dir;
    let (mut x, mut y) = (start_x, start_y);
    let mut slots = Vec::with_capacity(cap);
    let mut last = [x, y];
    for i in 0..p.capacity {
        let rect = Rect::new(x, y + shift, pw, ph);
        let interact = Rect::new(
            int(rect.x as f32 - spacing[0] / 2.0 - 1.0),
            int(rect.y as f32 - spacing[1] / 2.0 - 1.0),
            int(rect.w as f32 + spacing[0] + 2.0),
            int(rect.h as f32 + spacing[1] + 2.0),
        );
        slots.push(SlotGeom { rect, interact });
        last = [x, y];
        if (i + 1) % columns == 0 {
            x = start_x;
            y += (ph + int(spacing[1])) * p.dir;
        } else {
            x = rect.right() + int(spacing[0]);
        }
    }
    let s = smooth_step(p.open);
    let from = -50.0 * p.dir as f32;
    let to = total * p.dir as f32;
    SubLayout {
        slots,
        draw_offset: [0.0, from + (to - from) * s],
        total_height: total,
        columns,
        last,
        spacing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUMAN: [u32; 23] = [
        slot::CARD,
        slot::HEADSET,
        slot::HEAD,
        slot::INNER_CLOTHES,
        slot::OUTER_CLOTHES,
        slot::LEFT_HAND,
        slot::RIGHT_HAND,
        slot::BAG,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::ANY,
        slot::HEALTH_INTERFACE,
        slot::RIGHT_HAND_PROSTHETIC,
        slot::LEFT_HAND_PROSTHETIC,
        slot::RIGHT_LEG_PROSTHETIC,
        slot::LEFT_LEG_PROSTHETIC,
    ];

    fn default_layout(w: u32, h: u32, hud: f32, inv: f32) -> (Metrics, Vec<[i32; 2]>) {
        let m = Metrics::new(w, h, hud, inv);
        let areas = HudAreas::new(&m, m.h - 30);
        let hidden = vec![false; HUMAN.len()];
        let pos = character_positions(&m, &areas, &HUMAN, &hidden, CharLayout::Default, &[]);
        (m, pos)
    }

    /// inventory-hud.md §15.2 scenario A.
    #[test]
    fn scenario_a_rectangles_at_1920x1080() {
        let (m, pos) = default_layout(1920, 1080, 1.0, 1.0);
        assert!((m.u - 0.8).abs() < 1e-6 && (m.g - 1.0).abs() < 1e-6);
        assert_eq!(m.slot, [54, 55]);
        assert_eq!((m.spacing, m.pitch(), m.ih), (5, 59, 12));
        let expected_x = [
            1697, 1638, 1579, 1520, 1461, 606, 665, 1402, 724, 783, 842, 901, 960, 1019, 1078,
            1137, 1196, 1255,
        ];
        for (i, &x) in expected_x.iter().enumerate() {
            let (g, dir) = character_slot(&m, pos[i]);
            assert_eq!(g.rect, Rect::new(x, 1003, 54, 55), "slot {i}");
            assert_eq!(g.interact, Rect::new(x - 5, 998, 64, 65), "slot {i}");
            assert_eq!(dir, -1);
            assert_eq!(
                m.equip_button(g.rect, dir, [0.0; 2]),
                Rect::new(x, 984, 54, 12),
                "slot {i}"
            );
            assert_eq!(m.outside_strip(g.rect, dir), Rect::new(x + 4, 1063, 46, 12));
        }
        // Inventory top and the areas derived from it.
        let top = m
            .equip_button(character_slot(&m, pos[0]).0.rect, -1, [0.0; 2])
            .y
            - int(15.0 * m.g);
        assert_eq!(top, 969);
        let areas = HudAreas::new(&m, top);
        assert_eq!(areas.info.x, 1756);
        assert_eq!(areas.lower, Rect::new(563, 969, 1346, 111));
        assert_eq!(areas.item_hud, Rect::new(0, 61, 1920, 908));
    }

    /// inventory-hud.md §15.2 scenario C (Right and Left layouts).
    #[test]
    fn scenario_c_right_and_left_layouts() {
        let m = Metrics::new(1920, 1080, 1.0, 1.0);
        let areas = HudAreas::new(&m, 969);
        let mut hidden = vec![false; HUMAN.len()];
        // Hands empty, health slots hidden.
        for (i, &t) in HUMAN.iter().enumerate() {
            hidden[i] = is_hand(t) || is_health(t);
        }
        assert_eq!(m.upper_y, 904);
        let right = character_positions(&m, &areas, &HUMAN, &hidden, CharLayout::Right, &[]);
        for k in 0..10 {
            assert_eq!(right[8 + k], [1319 + 59 * k as i32, 1003]);
        }
        let personal = [
            (0, 1850),
            (1, 1791),
            (2, 1732),
            (3, 1673),
            (4, 1614),
            (7, 1555),
        ];
        for (i, x) in personal {
            assert_eq!(right[i], [x, 904], "right slot {i}");
        }
        assert_eq!(right[5], [1319, 904]);
        assert_eq!(right[6], [1378, 904]);
        let left = character_positions(&m, &areas, &HUMAN, &hidden, CharLayout::Left, &[]);
        let personal = [(0, 563), (1, 622), (2, 681), (3, 740), (4, 799), (7, 858)];
        for (i, x) in personal {
            assert_eq!(left[i], [x, 904], "left slot {i}");
        }
        for k in 0..10 {
            assert_eq!(left[8 + k], [563 + 59 * k as i32, 1003]);
        }
        assert_eq!(left[6], [1094, 904]);
        assert_eq!(left[5], [1035, 904]);
    }

    /// inventory-hud.md §15.2 "other resolutions" table.
    #[test]
    fn other_resolutions() {
        // (w, h, slot, spacing, row y, equip y, LeftHand x, first Any x, Card x)
        let table = [
            (1280, 720, [36, 36], 3, 670, 657, 406, 484, 1133),
            (1366, 768, [38, 39], 3, 715, 701, 437, 519, 1210),
            (2560, 1440, [72, 73], 6, 1339, 1314, 812, 968, 2265),
            (3840, 2160, [109, 110], 10, 2006, 1969, 1206, 1444, 3393),
            (1280, 1024, [37, 37], 4, 970, 955, 371, 453, 1109),
        ];
        for (w, h, size, spacing, row, equip, left_hand, any, card) in table {
            let (m, pos) = default_layout(w, h, 1.0, 1.0);
            assert_eq!(m.slot, size, "{w}x{h}");
            assert_eq!(m.spacing, spacing, "{w}x{h}");
            let (g, dir) = character_slot(&m, pos[0]);
            assert_eq!(g.rect.y, row, "{w}x{h}");
            assert_eq!(m.equip_button(g.rect, dir, [0.0; 2]).y, equip, "{w}x{h}");
            assert_eq!(pos[5][0], left_hand, "{w}x{h}");
            assert_eq!(pos[8][0], any, "{w}x{h}");
            assert_eq!(pos[0][0], card, "{w}x{h}");
        }
    }

    /// HUD and inventory scale settings change the sizes consistently.
    #[test]
    fn scale_settings() {
        for (hud, inv) in [(0.75, 0.75), (1.25, 1.25), (1.0, 1.25), (1.25, 0.75)] {
            let (m, pos) = default_layout(1920, 1080, hud, inv);
            let u = 0.8 * inv;
            assert_eq!(m.slot, [int(68.425 * u), int(69.0 * u)]);
            assert_eq!(m.spacing, int(5.0 * hud));
            assert_eq!(m.hud_scaled, hud > 1.0 || inv > 1.0);
            // The general row is centred; the personal row ends next to the
            // portrait box.
            let pitch = m.pitch();
            let info_x = 1920 - 2 * int(11.0 * hud) - int(142.0 * hud);
            let card_x = info_x - m.layout_slot[0] - m.spacing;
            assert_eq!(pos[0][0], card_x);
            // Centred, unless it would run into the personal row (§2.4).
            let limit = card_x - 6 * pitch;
            assert_eq!(pos[5][0], (960 - 12 * pitch / 2).min(limit - 12 * pitch));
        }
    }

    /// §2.4 step 3: a long general row moves left so it never runs into the
    /// personal row.
    #[test]
    fn long_general_row_shifts_left() {
        let m = Metrics::new(1920, 1080, 1.0, 1.0);
        let areas = HudAreas::new(&m, 969);
        let mut types = vec![slot::CARD, slot::BAG];
        types.extend(std::iter::repeat_n(slot::ANY, 24));
        let hidden = vec![false; types.len()];
        let pos = character_positions(&m, &areas, &types, &hidden, CharLayout::Default, &[]);
        assert_eq!((pos[0][0], pos[1][0]), (1697, 1638));
        // 960 − 24 × 59 / 2 = 252, moved left by 1668 − 1579.
        assert_eq!(pos[2][0], 163);
        assert_eq!(pos[types.len() - 1][0] + 59, 1697 - 2 * 59);
    }

    /// §3.1: centred grid, short last row, squaring with a target.
    #[test]
    fn item_grid_rows_and_squaring() {
        let m = Metrics::new(1920, 1080, 1.0, 1.0);
        let g = item_grid(&m, 7, 5, None);
        assert_eq!(g.slots.len(), 7);
        // 60u = 48, 5u = 4: first row 5 × 48 + 4 × 4 = 256 wide, centred.
        assert_eq!(
            g.slots[0].rect,
            Rect::new(960 - 128, g.slots[0].rect.y, 48, 48)
        );
        assert_eq!(g.slots[1].rect.x - g.slots[0].rect.x, 52);
        // The short row (2 slots: 100 wide) is centred too.
        assert_eq!(g.slots[5].rect.x, 960 - 50);
        assert_eq!(g.slots[5].rect.y - g.slots[0].rect.y, 48 + 4 + 12);
        assert_eq!(g.slots[0].interact.w, 48 + 4 + 2);
        // Scenario D: a 430 × 400 inventory area for 20 slots, 5 per row.
        let g = item_grid(&m, 20, 5, Some(Rect::new(745, 358, 430, 400)));
        let r = g.slots[0].rect;
        // Squared by shrinking the longer side by a truncated half on each
        // side (78 × 73 → 74 × 73).
        assert_eq!((r.w, r.h), (74, 73));
        assert!(r.w <= 78 && r.w >= 72);
        let bg = g.background([0.0; 2]).unwrap();
        assert!(bg.x >= 745 - 1 && bg.right() <= 745 + 430 + 1);
    }

    /// inventory-hud.md §15.2 scenario B: the toolbelt pop-up.
    #[test]
    fn scenario_b_toolbelt_popup() {
        let m = Metrics::new(1920, 1080, 1.0, 1.0);
        let parent = Rect::new(1402, 1003, 54, 55);
        let layout = sub_inventory(
            &m,
            &SubParams {
                parent,
                parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                dir: -1,
                capacity: 6,
                slots_per_row: 5,
                open: 1.0,
                moved: None,
            },
        );
        assert_eq!(layout.columns, 2);
        let drawn: Vec<(Rect, Rect)> = layout
            .slots
            .iter()
            .map(|s| {
                (
                    offset(s.rect, layout.draw_offset),
                    offset(s.interact, layout.draw_offset),
                )
            })
            .collect();
        let expected = [
            (1371, 901),
            (1433, 901),
            (1371, 826),
            (1433, 826),
            (1371, 751),
            (1433, 751),
        ];
        for (k, (x, y)) in expected.iter().enumerate() {
            assert_eq!(drawn[k].0, Rect::new(*x, *y, 54, 55), "sub slot {k}");
            assert_eq!(drawn[k].1, Rect::new(x - 5, y - 12, 64, 77), "sub slot {k}");
        }
        let grid = Grid {
            slots: layout.slots.clone(),
            padding: [4.0, 16.0, 4.0, 4.0],
        };
        assert_eq!(
            grid.background(layout.draw_offset),
            Some(Rect::new(1367, 735, 124, 225))
        );
        // Closed: the slots sit 50 px below the final row position plus T.
        let closed = sub_inventory(
            &m,
            &SubParams {
                open: 0.0,
                parent,
                parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                dir: -1,
                capacity: 6,
                slots_per_row: 5,
                moved: None,
            },
        );
        assert_eq!(closed.draw_offset, [0.0, 50.0]);
        // Integer division of the height (quirk 7): 5 slots in 2 columns
        // clamp with two rows.
        let five = sub_inventory(
            &m,
            &SubParams {
                capacity: 5,
                ..SubParams {
                    parent,
                    parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                    dir: -1,
                    capacity: 6,
                    slots_per_row: 5,
                    open: 1.0,
                    moved: None,
                }
            },
        );
        assert!((five.total_height - 2.0 * (55.0 + 26.0 * 0.8)).abs() < 1e-3);
    }

    /// §3.2: the column growth loop and edge clamping.
    #[test]
    fn sub_inventory_columns_and_clamping() {
        let m = Metrics::new(1920, 1080, 1.0, 1.0);
        // A crate of 20 at the left screen edge.
        let parent = Rect::new(0, 1003, 54, 55);
        let l = sub_inventory(
            &m,
            &SubParams {
                parent,
                parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                dir: -1,
                capacity: 20,
                slots_per_row: 5,
                open: 1.0,
                moved: None,
            },
        );
        // ⌊√20⌋ = 4; 5 rows × 75.8 = 379 ≤ 540, so 4 columns.
        assert_eq!(l.columns, 4);
        assert_eq!(l.slots[0].rect.x, int(20.0 * m.u));
        // A tall pop-up needs more columns.
        let l = sub_inventory(
            &m,
            &SubParams {
                capacity: 64,
                slots_per_row: 64,
                ..SubParams {
                    parent,
                    parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                    dir: -1,
                    capacity: 0,
                    slots_per_row: 0,
                    open: 1.0,
                    moved: None,
                }
            },
        );
        assert!((64 / l.columns) as f32 * 75.8 <= 540.0);
        // At the right edge the pop-up is pushed left.
        let parent = Rect::new(1900, 1003, 54, 55);
        let l = sub_inventory(
            &m,
            &SubParams {
                parent,
                parent_equip: m.equip_button(parent, -1, [0.0; 2]),
                dir: -1,
                capacity: 6,
                slots_per_row: 5,
                open: 1.0,
                moved: None,
            },
        );
        assert_eq!(l.slots[1].rect.right(), 1920 - int(20.0 * m.u));
    }
}
