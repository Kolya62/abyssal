// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Interaction markers: the indicator icons of NPCs offering an
//! interaction and of the tutorial icon list (far and off-screen), and the
//! bubble beside the head of a near NPC.
//! Rules: docs/specs/npc-interactions.md §6.2–§6.3,
//! docs/specs/character-hud.md §11.1, §11.6, docs/specs/tutorial-runtime.md
//! §4.4.

use std::sync::Arc;

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::character::indicators::Indicators;
use crate::hud::character::model::HudCamera;
use crate::hud::character::paint;
use crate::ui::Ui;

/// Matches original behaviour: the indicator is hidden closer than 500
/// units from the view centre in the viewer's hull, else 100 (§6.3).
pub const RANGE_SAME_HULL: f32 = 500.0;
/// See [`RANGE_SAME_HULL`].
pub const RANGE_OTHER: f32 = 100.0;
/// The range of the icon of something to examine, item or character (§6.3,
/// §6.6): seen from close by.
pub const RANGE_EXAMINE: [f32; 2] = [-100.0, 500.0];
/// Matches original behaviour: the bubble sits 35 units left of and 25
/// above the head and is 30 × GUI scale px wide (§6.2).
const BUBBLE_OFFSET: [f32; 2] = [-35.0, 25.0];
const BUBBLE_WIDTH: f32 = 30.0;
/// Matches original behaviour: the clamped icon's arrow is drawn at half
/// size, 0.7 × the symbol size from it (`character-hud.md` §11.1).
const ARROW_SCALE: f32 = 0.5;

/// An entity with an interaction icon.
#[derive(Debug, Clone, PartialEq)]
pub struct IconTarget {
    /// Draw position (world, drawn frame): the main limb of a character.
    pub position: [f32; 2],
    /// The indicator style (`CampaignInteractionIcon.Talk`, a tutorial
    /// style).
    pub style: String,
    /// The label (the character's title), shown when the mouse is near.
    pub label: Option<String>,
    /// The entity is in the viewer's hull.
    pub same_hull: bool,
    /// Something to examine: shown near by instead of from afar.
    pub examine: bool,
    /// An item's icon (§6.6): shown near by, and never moved aside for other
    /// icons.
    pub item: bool,
}

/// The distance factor of an interaction icon: full up to 1000 units from
/// the viewer, 0.3 at 3000 and beyond (§6.3).
pub fn distance_factor(viewer: [f32; 2], target: [f32; 2]) -> f32 {
    let d = (target[0] - viewer[0]).hypot(target[1] - viewer[1]);
    let t = 1.0 - ((d - 1000.0) / 2000.0).clamp(0.0, 1.0);
    0.3 + 0.7 * t
}

/// How far from the view centre an icon is seen: something to examine near
/// by, everything else from afar, where its bubble is not seen (§6.3).
pub fn visible_range(t: &IconTarget) -> [f32; 2] {
    if t.item || t.examine {
        RANGE_EXAMINE
    } else if t.same_hull {
        [RANGE_SAME_HULL, f32::INFINITY]
    } else {
        [RANGE_OTHER, f32::INFINITY]
    }
}

/// Draws the interaction icons in list order.
pub fn draw_icons(
    ui: &mut Ui,
    list: &mut UiDrawList,
    camera: &HudCamera,
    viewer: [f32; 2],
    targets: &[IconTarget],
    mouse: [f32; 2],
) {
    let mut used = Indicators::default();
    let g = ui.scale().scale;
    let arrow = paint::slot_icon(ui, "Arrow");
    for t in targets {
        let Some(st) = ui.resources().styles.style(&t.style).cloned() else {
            continue;
        };
        let Some(sprite) = st.sprites_for(crate::style::State::None).next().cloned() else {
            continue;
        };
        let Some(icon) = paint::slot_icon_of(ui, &sprite) else {
            continue;
        };
        let range = visible_range(t);
        let mut alone = Indicators::default();
        let place = if t.item { &mut alone } else { &mut used };
        let Some(p) = place.place(t.position, camera, range, icon.source[2], 1.0, g, None) else {
            continue;
        };
        let factor = if t.item {
            1.0
        } else {
            distance_factor(viewer, t.position)
        };
        let color = st.color.mul_alpha(factor * p.alpha);
        let (w, h) = (icon.source[2] * p.scale, icon.source[3] * p.scale);
        paint::icon_quad(
            list,
            &icon,
            [p.centre[0] - w / 2.0, p.centre[1] - h / 2.0, w, h],
            color,
        );
        if let (Some(a), Some((at, rotation))) = (&arrow, p.arrow) {
            let (aw, ah) = (a.source[2] * ARROW_SCALE, a.source[3] * ARROW_SCALE);
            list.cmds.push(DrawCmd::Rotated {
                texture: TextureKey::File(Arc::clone(&a.texture)),
                dst: [at[0] - aw / 2.0, at[1] - ah / 2.0, aw, ah],
                src: Some(a.source),
                color: color.to_f32(),
                rotation,
                pivot: at,
            });
        }
        // The label beside the icon, away from the screen edge.
        if let Some(label) = &t.label
            && (mouse[0] - p.centre[0]).hypot(mouse[1] - p.centre[1]) < w
        {
            let size = paint::measure(ui, "Font", label);
            let [x, y, _, _] = label_rect(p.centre, w, size, camera.screen);
            paint::text(
                ui,
                list,
                "Font",
                label,
                [x + 1.0, y + 1.0],
                Color::BLACK.mul_alpha(f32::from(color.a) / 255.0),
                1.0,
            );
            paint::text(ui, list, "Font", label, [x, y], color, 1.0);
        }
    }
}

/// The rectangle (x, y, width, height) of an indicator's label of `text`
/// size beside an icon of width `icon_w` centred at `centre`: right of the
/// icon on the left half of the screen, else left of it, vertically
/// centred. Abyssal keeps it on screen (AGENTS.md §5: text never leaves
/// its element; the original's placement already keeps it there except
/// for icons at the very top or bottom).
pub fn label_rect(centre: [f32; 2], icon_w: f32, text: [f32; 2], screen: [f32; 2]) -> [f32; 4] {
    let right = centre[0] < screen[0] / 2.0;
    let x = if right {
        centre[0] + 0.7 * icon_w
    } else {
        centre[0] - 0.7 * icon_w - text[0]
    };
    let y = centre[1] - text[1] / 2.0;
    let x = x.clamp(0.0, (screen[0] - text[0]).max(0.0));
    let y = y.clamp(0.0, (screen[1] - text[1]).max(0.0));
    [x, y, text[0], text[1]]
}

/// A near NPC's interaction bubble (§6.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Bubble {
    /// The head's draw position (world).
    pub head: [f32; 2],
    /// The bubble style (`CampaignInteractionBubble.Talk`).
    pub style: String,
}

/// Draws bubbles beside the heads.
pub fn draw_bubbles(ui: &mut Ui, list: &mut UiDrawList, camera: &HudCamera, bubbles: &[Bubble]) {
    let g = ui.scale().scale;
    for b in bubbles {
        let Some(st) = ui.resources().styles.style(&b.style).cloned() else {
            continue;
        };
        let Some(sprite) = st.sprites_for(crate::style::State::None).next().cloned() else {
            continue;
        };
        let Some(icon) = paint::slot_icon_of(ui, &sprite) else {
            continue;
        };
        let at = camera.to_screen([b.head[0] + BUBBLE_OFFSET[0], b.head[1] + BUBBLE_OFFSET[1]]);
        let w = BUBBLE_WIDTH * g;
        let h = w * icon.source[3] / icon.source[2].max(1.0);
        paint::icon_quad(
            list,
            &icon,
            [at[0] - w / 2.0, at[1] - h / 2.0, w, h],
            st.color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_sit_beside_the_icon_toward_the_centre_and_on_screen() {
        let screen = [1280.0, 720.0];
        // Left half: right of the icon, vertically centred.
        assert_eq!(
            label_rect([100.0, 360.0], 35.0, [200.0, 20.0], screen),
            [124.5, 350.0, 200.0, 20.0]
        );
        // Right half: left of the icon.
        assert_eq!(
            label_rect([1200.0, 360.0], 35.0, [200.0, 20.0], screen),
            [975.5, 350.0, 200.0, 20.0]
        );
        // Kept on screen at the top edge and for very long labels.
        let r = label_rect([640.0, 2.0], 35.0, [900.0, 20.0], screen);
        assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= 1280.0);
    }
}
