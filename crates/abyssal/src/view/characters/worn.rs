// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Worn and held items of a character, ready to draw.
//!
//! Rules: `docs/specs/character-rendering.md` §5.5 step 4 and §5.6 (worn
//! items' wearable sprites, hiding, depth), §5.7 (`hidelimb`), §4.4 (held
//! item depth). The worn sprites of every limb are gathered once per frame
//! and character, in the order the items were equipped; the held items
//! come with the pose the simulation placed them at.

use abyssal_content::prefabs::inventory::slot;
use abyssal_content::prefabs::item::ItemPrefab;
use abyssal_content::prefabs::wearable::ItemWearableSprite;
use abyssal_render::world::characters::{CharacterSprite, SpriteMode};
use abyssal_sim::sim::weapons::hold::HeldDrawPose;

use super::{Quad, STEP, Visual, pixel_origin, quad, unit};

/// One worn item sprite attached to a limb.
#[derive(Debug, Clone)]
pub(super) struct WornSprite<'a> {
    /// The sprite definition.
    pub def: &'a ItemWearableSprite,
    /// Texture id (`None`: missing file, drawn as nothing).
    pub texture: Option<u32>,
    /// Own source rect, the whole texture when the size is zero.
    pub src: [f32; 4],
    /// Type flags of the slot holding the item.
    pub slot: u32,
    /// The item's sprite colour.
    pub color: [u8; 4],
}

/// A held item ready to draw.
#[derive(Debug, Clone)]
pub(super) struct HeldDraw {
    /// Texture id.
    pub texture: u32,
    /// Source rect (texels).
    pub src: [f32; 4],
    /// Relative origin.
    pub origin: [f32; 2],
    /// May the sprite mirror horizontally (`canflipx`).
    pub can_flip_x: bool,
    /// Item sprite colour.
    pub color: [u8; 4],
    /// Item scale.
    pub scale: f32,
    /// In the right hand.
    pub right_hand: bool,
    /// Worn by its holdable in a head or clothes slot: drawn at the item's
    /// own sprite depth (`item-sprites.md` §6.10 step 2).
    pub worn_depth: Option<f32>,
    /// Where it is drawn this frame (interpolated).
    pub pose: HeldDrawPose,
    /// Its shining parts, in drawing order.
    pub glows: Vec<GlowDraw>,
}

/// The glow sprite of a light on a held item (`light-component.md` §9.4).
#[derive(Debug, Clone)]
pub(super) struct GlowDraw {
    /// Texture id.
    pub texture: u32,
    /// Source rect (texels).
    pub src: [f32; 4],
    /// Relative origin.
    pub origin: [f32; 2],
    /// Scale.
    pub scale: f32,
    /// Colour.
    pub color: [f32; 4],
}

/// In front of the item it is on.
const GLOW_STEP: f32 = 0.0001;

impl GlowDraw {
    /// The sprite on an item in `pose` at `depth`: facing left it is turned
    /// by half a turn and flipped upside down.
    fn sprite(&self, pose: &HeldDrawPose, depth: f32) -> CharacterSprite {
        let left = pose.dir < 0.0;
        let [_, _, w, h] = self.src;
        let y = self.origin[1] * h;
        let turn = if left { std::f32::consts::PI } else { 0.0 };
        quad(Quad {
            texture: self.texture,
            position: pose.position,
            rotation: turn - pose.angle,
            src: self.src,
            origin: [self.origin[0] * w, if left { h - y } else { y }],
            scale: [self.scale; 2],
            flip: [false, left],
            color: self.color,
            depth: depth - GLOW_STEP,
            mode: SpriteMode::Plain,
            mask: None,
        })
    }
}

/// The worn sprites of a character per limb index, and its held items.
#[derive(Debug, Clone, Default)]
pub(super) struct Worn<'a> {
    /// Worn sprites per limb index, in equip order.
    pub limbs: Vec<Vec<WornSprite<'a>>>,
    /// Held items with a pose.
    pub held: Vec<HeldDraw>,
}

impl<'a> Worn<'a> {
    /// The worn sprites on a limb.
    pub fn on(&self, limb: usize) -> &[WornSprite<'a>] {
        self.limbs.get(limb).map_or(&[], Vec::as_slice)
    }

    /// Some worn sprite on the limb has `hidelimb` (§5.7).
    pub fn hides_limb(&self, limb: usize) -> bool {
        self.on(limb).iter().any(|s| s.def.sprite.hide_limb)
    }

    /// Some worn sprite on the limb has `hideotherwearables` (§5.6).
    pub fn hides_others(&self, limb: usize) -> bool {
        self.on(limb).iter().any(|s| s.def.hide_other_wearables)
    }
}

/// Whether worn item `k` of the character is hidden by another worn item
/// (`canbehiddenbyitem`: identifiers or tags of the other items).
pub(super) fn hidden_by_item(
    sprite: &ItemWearableSprite,
    k: usize,
    worn: &[(u32, &ItemPrefab)],
) -> bool {
    !sprite.can_be_hidden_by_item.is_empty()
        && worn.iter().enumerate().any(|(j, (_, p))| {
            j != k
                && sprite.can_be_hidden_by_item.iter().any(|h| {
                    p.identifier.eq_ignore_ascii_case(h)
                        || p.tags.iter().any(|t| t.eq_ignore_ascii_case(h))
                })
        })
}

/// The extra depth of an item wearable by the slot it is in (§5.6: outer
/// clothes −s, bag −4·s).
pub(super) fn slot_depth(slot_flags: u32) -> f32 {
    if slot_flags & slot::OUTER_CLOTHES != 0 {
        -STEP
    } else if slot_flags & slot::BAG != 0 {
        -4.0 * STEP
    } else {
        0.0
    }
}

/// The depth of a held item (§4.4): behind the right arm or in front of
/// the left arm, kept between the arm's worn sprites and the head.
/// `arm`: the upper arm's depth; `worn`: the depths of the worn sprites
/// drawn on that arm; `head`: the head's depth.
pub(super) fn held_depth(right_hand: bool, arm: f32, worn: &[f32], head: Option<f32>) -> f32 {
    if right_hand {
        let mut d = arm + 2.0 * STEP;
        for w in worn {
            d = d.max(w + STEP);
        }
        if let Some(h) = head {
            d = d.min(h - STEP);
        }
        d
    } else {
        let mut d = arm - 2.0 * STEP;
        for w in worn {
            d = d.min(w - STEP);
        }
        if let Some(h) = head {
            d = d.max(h + STEP);
        }
        d
    }
}

/// The sprites of a character's held items (§4.4). `worn_depths` holds the
/// depths of the worn sprites drawn per limb index this frame; `glows`: with
/// their shining parts.
pub(super) fn held_sprites(
    v: &Visual,
    worn: &Worn<'_>,
    worn_depths: &[Vec<f32>],
    glows: bool,
) -> Vec<CharacterSprite> {
    use abyssal_content::characters::LimbType;
    let depth_of = |t: LimbType| {
        v.art
            .limb_of_type(t)
            .and_then(|i| v.layers.depth(i).map(|d| (i, d)))
    };
    let head = depth_of(LimbType::Head).map(|(_, d)| d);
    let mut out = Vec::new();
    for h in &worn.held {
        let arm = if h.right_hand {
            LimbType::RightArm
        } else {
            LimbType::LeftArm
        };
        // Without that arm the item sits on the character's own layer.
        let (arm_index, arm_depth) = depth_of(arm).unwrap_or((usize::MAX, head.unwrap_or(0.1)));
        let depth = h.worn_depth.unwrap_or_else(|| {
            held_depth(
                h.right_hand,
                arm_depth,
                worn_depths.get(arm_index).map_or(&[], Vec::as_slice),
                head,
            )
        });
        let mirror = h.pose.dir < 0.0 && h.can_flip_x;
        let size = [h.src[2], h.src[3]];
        let origin = pixel_origin(h.origin, size, if mirror { -1.0 } else { 1.0 });
        out.push(quad(Quad {
            texture: h.texture,
            position: h.pose.position,
            rotation: -h.pose.angle,
            src: h.src,
            origin,
            scale: [h.scale, h.scale],
            flip: [mirror, false],
            color: unit(h.color),
            depth,
            mode: SpriteMode::Plain,
            mask: None,
        }));
        if glows {
            out.extend(h.glows.iter().map(|g| g.sprite(&h.pose, depth)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_depth_rules() {
        // Default human (§15.1): right arm 0.10010, head 0.10015.
        let d = held_depth(true, 0.100_10, &[], Some(0.100_15));
        assert!((d - (0.100_10 + 2.0 * STEP)).abs() < 1e-9);
        // A worn sleeve on the arm pushes the item behind it.
        let d = held_depth(true, 0.100_10, &[0.100_105], Some(0.100_15));
        assert!((d - (0.100_105 + STEP)).abs() < 1e-9);
        // Never behind the head.
        let d = held_depth(true, 0.100_10, &[0.100_2], Some(0.100_15));
        assert!((d - (0.100_15 - STEP)).abs() < 1e-9);
        // Left: in front of the left arm, its worn sprites, behind the head.
        let d = held_depth(false, 0.100_60, &[0.100_59], Some(0.100_15));
        assert!((d - (0.100_59 - STEP)).abs() < 1e-9);
        let d = held_depth(false, 0.100_10, &[], Some(0.100_15));
        assert!((d - (0.100_15 + STEP)).abs() < 1e-9);
    }

    #[test]
    fn a_glow_facing_left_is_the_mirror_image() {
        let glow = GlowDraw {
            texture: 0,
            src: [0.0, 0.0, 40.0, 20.0],
            origin: [0.25, 0.25],
            scale: 2.0,
            color: [1.0; 4],
        };
        let mut pose = HeldDrawPose {
            position: [100.0, 50.0],
            angle: 0.0,
            dir: 1.0,
            prev_position: [100.0, 50.0],
            prev_angle: 0.0,
        };
        let s = glow.sprite(&pose, 0.5);
        assert_eq!((s.sprite.offset, s.sprite.rotation), ([-20.0, -10.0], 0.0));
        assert_eq!(s.depth, 0.5 - GLOW_STEP);
        // The corner of the texture's first texel lies on the other side.
        pose.dir = -1.0;
        let s = glow.sprite(&pose, 0.5).sprite;
        assert_eq!(
            (s.offset, s.rotation),
            ([-20.0, -30.0], std::f32::consts::PI)
        );
        assert_eq!(s.src, [0.0, 20.0, 40.0, -20.0]);
        // Half a turn takes the lower left corner of the quad, where the
        // first texel is, to the upper right.
        let corner = [s.offset[0], s.offset[1] + s.size[1]];
        assert_eq!([-corner[0], -corner[1]], [20.0, -10.0]);
    }

    #[test]
    fn slot_offsets() {
        assert_eq!(slot_depth(slot::OUTER_CLOTHES), -STEP);
        assert_eq!(slot_depth(slot::BAG), -4.0 * STEP);
        assert_eq!(slot_depth(slot::HEAD), 0.0);
    }
}
