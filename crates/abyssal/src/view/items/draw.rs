// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One item's world draw from its per-frame state: the active (main,
//! broken or contained) sprite, the fade-in broken overlay, decorative
//! sprites with their animation, contained items of containers that show
//! them, and the battery charge indicator.
//!
//! Rules: `docs/specs/item-sprites.md` §1, §6.1–§6.3, §6.6–§6.7;
//! `docs/specs/map-entity-prefabs.md` §4.5–§4.8, §5.2;
//! `docs/specs/machine-interfaces.md` §9.5.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::{ItemPrefab, SpriteDef};
use abyssal_core::perlin::NoiseMap;
use abyssal_render::world::WorldSprite;
use abyssal_sim::EntityId;

use super::anim::{self, DecoState};

/// A sprite's texture.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tex {
    /// A texture file.
    File(Arc<Path>),
    /// Solid white (filled rectangles).
    White,
}

/// One drawn quad of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Texture.
    pub tex: Tex,
    /// The quad.
    pub sprite: WorldSprite,
    /// Sprite batch depth (larger = further back).
    pub depth: f32,
    /// A decorative sprite (its highlight blur is capped, §17.3).
    pub decorative: bool,
}

/// Where and how an item is drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Draw position (world, Y up).
    pub pos: [f32; 2],
    /// The rotation passed to decorative sprites, counter-clockwise
    /// radians (Y up): minus the item rotation for static items, the body
    /// rotation for bodies (§6.3 table). The main sprite turns by `−r`.
    pub r: f32,
    /// Flip flags before the sprite's `canflip` rule.
    pub flip: [bool; 2],
    /// Item scale.
    pub scale: f32,
}

/// The original's tie-broken item depth (`map-entity-prefabs.md` §5.2),
/// with a deterministic texture number (ADR 0010).
pub fn tie_broken(base: f32, texture_number: u32, id: EntityId) -> f32 {
    (base + (texture_number % 100) as f32 * 1e-6 + f32::from(id.0 % 100) * 1e-7).min(1.0)
}

/// The depth of a free item with its own sprite depth `own`: an attachable
/// one that is not attached has another (`holdable.md` §10).
pub fn lying_depth(prefab: &ItemPrefab, attached: bool, own: f32) -> f32 {
    if prefab.attachable && !attached {
        prefab.dropped_depth
    } else {
        own
    }
}

/// Rotates a Y-up vector counter-clockwise by `a` radians.
pub fn rotate_ccw(v: [f32; 2], a: f32) -> [f32; 2] {
    if a.abs() < 1e-7 {
        return v;
    }
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// `a ⊗ b` per channel: `a·b/255` truncated to a byte (`item-sprites.md`
/// §6.3).
pub fn mul_color(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| ((u16::from(a[i]) * u16::from(b[i])) / 255) as u8)
}

/// A byte colour as 0–1 floats.
pub fn unit(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// The sprite in use and how it was chosen (§6.1, `map-entity-prefabs.md`
/// §4.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Active<'p> {
    /// The sprite.
    pub sprite: &'p SpriteDef,
    /// Broken sprite draw offset (× scale).
    pub offset: [f32; 2],
    /// Index of the contained sprite in use.
    pub contained: Option<usize>,
}

/// The display condition in percent (`map-entity-prefabs.md` §4.5).
pub fn condition_percent(condition: (f32, f32)) -> f32 {
    if condition.1 > 0.0 {
        condition.0 / condition.1 * 100.0
    } else {
        0.0
    }
}

/// The active sprite: a contained sprite when attached or inside a
/// matching container, else the first non-fade-in broken sprite whose
/// `maxcondition` ≥ the display condition (with the entry-0 comparison
/// quirk), else the main sprite.
pub fn active_sprite<'p>(
    prefab: &'p ItemPrefab,
    attached: bool,
    container: Option<&ItemPrefab>,
    condition_pct: f32,
) -> Option<Active<'p>> {
    if attached
        && let Some(i) = prefab
            .contained_sprites
            .iter()
            .position(|c| c.use_when_attached)
    {
        return Some(Active {
            sprite: &prefab.contained_sprites[i].sprite,
            offset: [0.0; 2],
            contained: Some(i),
        });
    }
    if let Some(cp) = container {
        let id = cp.identifier.to_ascii_lowercase();
        if let Some(i) = prefab.contained_sprites.iter().position(|c| {
            c.allowed_containers.contains(&id)
                || c.allowed_tags
                    .iter()
                    .any(|t| cp.tags.iter().any(|ct| ct.eq_ignore_ascii_case(t)))
        }) {
            return Some(Active {
                sprite: &prefab.contained_sprites[i].sprite,
                offset: [0.0; 2],
                contained: Some(i),
            });
        }
    }
    let m0 = prefab.broken.first().map_or(0.0, |b| b.max_condition);
    if let Some(b) = prefab
        .broken
        .iter()
        .find(|b| !b.fade_in && (b.max_condition >= condition_pct || m0 >= condition_pct))
    {
        return Some(Active {
            sprite: &b.sprite,
            offset: b.offset,
            contained: None,
        });
    }
    prefab.sprite.as_ref().map(|s| Active {
        sprite: s,
        offset: [0.0; 2],
        contained: None,
    })
}

/// The fade-in broken overlay: sprite and alpha (`map-entity-prefabs.md`
/// §4.5): `1 − (cond − m0)/(max − m0)` when in (0, 1], the last one wins;
/// only while the display condition is below the absolute max condition.
pub fn fade_in(prefab: &ItemPrefab, condition: (f32, f32)) -> Option<(&SpriteDef, f32)> {
    let pct = condition_percent(condition);
    if pct >= condition.1 {
        return None;
    }
    let m0 = prefab.broken.first().map_or(0.0, |b| b.max_condition);
    let mut out = None;
    for (i, b) in prefab.broken.iter().enumerate() {
        // A replacing broken sprite ends the walk (§12.5).
        if !b.fade_in {
            if b.max_condition >= pct {
                break;
            }
            continue;
        }
        let min = if i == 0 { 0.0 } else { m0 };
        let span = b.max_condition - min;
        if span <= 0.0 {
            continue;
        }
        let alpha = 1.0 - (pct - min) / span;
        if alpha > 0.0 && alpha <= 1.0 {
            out = Some((&b.sprite, alpha));
        }
    }
    out
}

/// The battery charge indicator of a `PowerContainer` element
/// (`machine-interfaces.md` §9.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Indicator {
    /// `indicatorposition`: px from the sprite's top-left (Y down).
    pub position: [f32; 2],
    /// `indicatorsize` in px.
    pub size: [f32; 2],
    /// `ishorizontal`.
    pub horizontal: bool,
    /// `flipindicator`.
    pub flip: bool,
}

impl Indicator {
    /// The indicator of an item prefab's first `PowerContainer`, if it
    /// has a size.
    pub fn of(prefab: &ItemPrefab) -> Option<Self> {
        let el = &prefab
            .components
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case("powercontainer"))?
            .element;
        let vec2 = |name: &str| {
            el.attr(name)
                .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
                .unwrap_or([0.0; 2])
        };
        let flag = |name: &str| {
            el.attr(name)
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        };
        let size = vec2("indicatorsize");
        (size[0] > 0.0 && size[1] > 0.0).then(|| Self {
            position: vec2("indicatorposition"),
            size,
            horizontal: flag("ishorizontal"),
            flip: flag("flipindicator"),
        })
    }
}

/// XNA's Red → Orange → Green gradient at `t` in 0–1.
pub fn charge_color(t: f32) -> [f32; 4] {
    const RED: [f32; 3] = [1.0, 0.0, 0.0];
    const ORANGE: [f32; 3] = [1.0, 165.0 / 255.0, 0.0];
    const GREEN: [f32; 3] = [0.0, 128.0 / 255.0, 0.0];
    let t = t.clamp(0.0, 1.0);
    let (a, b, k) = if t < 0.5 {
        (RED, ORANGE, t * 2.0)
    } else {
        (ORANGE, GREEN, (t - 0.5) * 2.0)
    };
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
        1.0,
    ]
}

/// The indicator's rectangles in the sprite's pixel space (x right, y
/// down, before scale): the filled bar (if any) and the four outline
/// edges, 1 px inside the rectangle.
pub fn indicator_rects(
    ind: &Indicator,
    charge: f32,
    capacity: f32,
) -> (Option<[f32; 4]>, [[f32; 4]; 4]) {
    let [x, y] = ind.position;
    let [w, h] = ind.size;
    let ratio = if capacity > 0.0 {
        (charge / capacity).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let bar = (charge > 0.0 && capacity > 0.0).then(|| {
        if ind.horizontal {
            let len = (w - 2.0) * ratio;
            let left = if ind.flip { x + w - 1.0 - len } else { x + 1.0 };
            [left, y + 1.0, len, h - 2.0]
        } else {
            let len = (h - 2.0) * ratio;
            let top = if ind.flip { y + 1.0 } else { y + h - 1.0 - len };
            [x + 1.0, top, w - 2.0, len]
        }
    });
    let outline = [
        [x, y, w, 1.0],
        [x, y + h - 1.0, w, 1.0],
        [x, y, 1.0, h],
        [x + w - 1.0, y, 1.0, h],
    ];
    (bar, outline)
}

/// A simple sprite draw (`map-entity-prefabs.md` §2.7): origin in texels,
/// mirrored on flipped axes. `rotation` is clockwise on screen.
#[allow(clippy::too_many_arguments)]
pub fn simple(
    tex: Tex,
    src: [f32; 4],
    origin: [f32; 2],
    pos: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    flip: [bool; 2],
    color: [f32; 4],
    depth: f32,
) -> Part {
    let mut origin = [origin[0] * src[2], origin[1] * src[3]];
    let mut s = src;
    if flip[0] {
        origin[0] = src[2] - origin[0];
        s[0] += src[2];
        s[2] = -src[2];
    }
    if flip[1] {
        origin[1] = src[3] - origin[1];
        s[1] += src[3];
        s[3] = -src[3];
    }
    Part {
        tex,
        sprite: WorldSprite {
            pivot: pos,
            offset: [-origin[0] * scale[0], -origin[1] * scale[1]],
            size: [src[2] * scale[0], src[3] * scale[1]],
            rotation,
            light: 0.0,
            body: 0.0,
            pad: [0.0; 3],
            src: s,
            color,
        },
        depth,
        decorative: false,
    }
}

/// What drawing needs besides the item.
pub struct DrawCtx<'a> {
    /// The noise table.
    pub noise: &'a NoiseMap,
    /// Source rect of a sprite (whole-texture sprites resolved); `None`
    /// when its texture is missing.
    pub source: &'a dyn Fn(&SpriteDef) -> Option<[f32; 4]>,
}

/// The decorative sprites of an item (§6.3, non-resizable call sites).
#[allow(clippy::too_many_arguments)]
pub fn decoratives(
    ctx: &DrawCtx<'_>,
    prefab: &ItemPrefab,
    states: &mut [DecoState],
    pose: &Pose,
    main: &SpriteDef,
    depth: f32,
    active_depth: f32,
    color: [u8; 4],
    out: &mut Vec<Part>,
) {
    let flip = [
        pose.flip[0] && main.can_flip[0],
        pose.flip[1] && main.can_flip[1],
    ];
    let one_flip = flip[0] != flip[1];
    for (dec, st) in prefab.decoratives.iter().zip(states.iter_mut()) {
        if !st.active {
            continue;
        }
        let Some(sprite) = &dec.sprite else { continue };
        let Some(src) = (ctx.source)(sprite) else {
            continue;
        };
        let Some(path) = sprite.texture.clone() else {
            continue;
        };
        let mut off = anim::offset(dec, st, ctx.noise);
        if pose.r.abs() > 0.01 {
            off = rotate_ccw(off, if one_flip { -pose.r } else { pose.r });
        }
        let mut off = [off[0] * pose.scale, off[1] * pose.scale];
        if flip[0] {
            off[0] = -off[0];
        }
        if flip[1] {
            off[1] = -off[1];
        }
        let rot = anim::rotation(dec, st, ctx.noise);
        let k = anim::scale(dec, st, ctx.noise);
        // The origin is mirrored on the item's flipped axes only; the
        // decorative flips add a mirrored picture about the same origin.
        let mut part = simple(
            Tex::File(path),
            src,
            sprite.origin,
            [pose.pos[0] + off[0], pose.pos[1] + off[1]],
            [k[0] * pose.scale, k[1] * pose.scale],
            -pose.r + rot,
            flip,
            unit(mul_color(dec.color, color)),
            depth + (sprite.depth - active_depth),
        );
        for (axis, extra) in dec.flip.iter().enumerate() {
            if *extra {
                part.sprite.src[axis] += part.sprite.src[axis + 2];
                part.sprite.src[axis + 2] = -part.sprite.src[axis + 2];
            }
        }
        part.decorative = true;
        out.push(part);
    }
}

/// The main sprite, fade-in overlay and decorative sprites of an item at
/// `pose` with depth `depth` (§1 #1, #2, #4).
#[allow(clippy::too_many_arguments)]
pub fn item_body(
    ctx: &DrawCtx<'_>,
    prefab: &ItemPrefab,
    active: &Active<'_>,
    states: &mut [DecoState],
    pose: &Pose,
    condition: (f32, f32),
    color: [u8; 4],
    depth: f32,
    out: &mut Vec<Part>,
) {
    let sprite = active.sprite;
    let flip = [
        pose.flip[0] && sprite.can_flip[0],
        pose.flip[1] && sprite.can_flip[1],
    ];
    if let (Some(src), Some(path)) = ((ctx.source)(sprite), sprite.texture.clone()) {
        let at = [
            pose.pos[0] + active.offset[0] * pose.scale,
            pose.pos[1] + active.offset[1] * pose.scale,
        ];
        out.push(simple(
            Tex::File(path),
            src,
            sprite.origin,
            at,
            [pose.scale; 2],
            -pose.r,
            flip,
            unit(color),
            depth,
        ));
    }
    if let Some((fade, alpha)) = fade_in(prefab, condition)
        && let (Some(src), Some(path)) = ((ctx.source)(fade), fade.texture.clone())
    {
        let c = unit(color).map(|v| v * alpha);
        out.push(simple(
            Tex::File(path),
            src,
            fade.origin,
            pose.pos,
            [pose.scale; 2],
            -pose.r,
            flip,
            c,
            (depth + (fade.depth - sprite.depth - 0.000_001)).clamp(0.0, 0.999),
        ));
    }
    decoratives(
        ctx,
        prefab,
        states,
        pose,
        sprite,
        depth,
        sprite.depth,
        color,
        out,
    );
}

/// The charge indicator quads (`machine-interfaces.md` §9.5) on the main
/// sprite at `pose`, just in front of the item.
#[allow(clippy::too_many_arguments)]
pub fn charge_indicator(
    ind: &Indicator,
    main: &SpriteDef,
    src: [f32; 4],
    pose: &Pose,
    charge: f32,
    capacity: f32,
    depth: f32,
    out: &mut Vec<Part>,
) {
    let k = pose.scale;
    if ind.size[0] * k <= 2.0 || ind.size[1] * k <= 2.0 {
        return;
    }
    let flip = [
        pose.flip[0] && main.can_flip[0],
        pose.flip[1] && main.can_flip[1],
    ];
    let origin = [main.origin[0] * src[2], main.origin[1] * src[3]];
    let (bar, outline) = indicator_rects(ind, charge, capacity);
    let ratio = if capacity > 0.0 {
        charge / capacity
    } else {
        0.0
    };
    let mut quad = |r: [f32; 4], color: [f32; 4]| {
        if r[2] <= 0.0 || r[3] <= 0.0 {
            return;
        }
        // Sprite pixels (y down) → offsets from the origin; flips mirror
        // the rectangle inside the source rect.
        let mut x = r[0];
        let mut y = r[1];
        if flip[0] {
            x = src[2] - r[0] - r[2];
        }
        if flip[1] {
            y = src[3] - r[1] - r[3];
        }
        let ox = if flip[0] {
            src[2] - origin[0]
        } else {
            origin[0]
        };
        let oy = if flip[1] {
            src[3] - origin[1]
        } else {
            origin[1]
        };
        out.push(Part {
            tex: Tex::White,
            sprite: WorldSprite {
                pivot: pose.pos,
                offset: [(x - ox) * k, (y - oy) * k],
                size: [r[2] * k, r[3] * k],
                rotation: -pose.r,
                light: 0.0,
                body: 0.0,
                pad: [0.0; 3],
                src: [0.0, 0.0, 1.0, 1.0],
                color,
            },
            depth: depth - 0.000_01,
            decorative: false,
        });
    };
    if let Some(b) = bar {
        quad(b, charge_color(ratio));
    }
    for r in outline {
        quad(r, [0.0, 0.0, 0.0, 1.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::BrokenSprite;

    fn sprite(depth: f32) -> SpriteDef {
        SpriteDef {
            texture_raw: "t.png".into(),
            texture: Some(Arc::from(Path::new("t.png"))),
            source: [0.0, 0.0, 100.0, 50.0],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth,
            can_flip: [true; 2],
            flip: [false; 2],
            color: [255; 4],
        }
    }

    fn pump() -> ItemPrefab {
        // §12.5: the broken list [maxcondition 0, maxcondition 80 fade-in].
        let mut p = super::super::tests::empty_prefab();
        p.sprite = Some(sprite(0.8));
        p.broken = vec![
            BrokenSprite {
                sprite: sprite(0.8),
                max_condition: 0.0,
                fade_in: false,
                offset: [0.0; 2],
            },
            BrokenSprite {
                sprite: sprite(0.8),
                max_condition: 80.0,
                fade_in: true,
                offset: [0.0; 2],
            },
        ];
        p
    }

    #[test]
    fn broken_selection_and_fade_alpha() {
        let p = pump();
        let main = active_sprite(&p, false, None, 100.0).unwrap();
        assert!(std::ptr::eq(main.sprite, p.sprite.as_ref().unwrap()));
        assert!(fade_in(&p, (100.0, 100.0)).is_none());
        let (_, a) = fade_in(&p, (50.0, 100.0)).unwrap();
        assert!((a - 0.375).abs() < 1e-6, "{a}");
        let broken = active_sprite(&p, false, None, 0.0).unwrap();
        assert!(std::ptr::eq(broken.sprite, &p.broken[0].sprite));
        assert!(
            fade_in(&p, (0.0, 100.0)).is_none(),
            "the replacing sprite ends the walk"
        );
    }

    #[test]
    fn colour_product_truncates() {
        // §12.1: 255 ⊗ 220 = 220; 128 ⊗ 128 = 64 (64.25 truncated).
        assert_eq!(
            mul_color([255; 4], [220, 220, 220, 255]),
            [220, 220, 220, 255]
        );
        assert_eq!(mul_color([128; 4], [128; 4]), [64; 4]);
    }

    #[test]
    fn charge_indicator_rectangles() {
        // Battery: (65, 33) size (34, 46), vertical, filled from the bottom.
        let ind = Indicator {
            position: [65.0, 33.0],
            size: [34.0, 46.0],
            horizontal: false,
            flip: false,
        };
        let (bar, outline) = indicator_rects(&ind, 50.0, 100.0);
        assert_eq!(bar, Some([66.0, 34.0 + 22.0, 32.0, 22.0]));
        assert_eq!(outline[1], [65.0, 78.0, 34.0, 1.0]);
        assert_eq!(indicator_rects(&ind, 0.0, 100.0).0, None);
        // Supercapacitor: horizontal, from the left; flipped: from the right.
        let mut h = Indicator {
            position: [53.0, 11.0],
            size: [47.0, 10.0],
            horizontal: true,
            flip: false,
        };
        assert_eq!(
            indicator_rects(&h, 100.0, 100.0).0,
            Some([54.0, 12.0, 45.0, 8.0])
        );
        h.flip = true;
        assert_eq!(
            indicator_rects(&h, 20.0, 100.0).0,
            Some([90.0, 12.0, 9.0, 8.0])
        );
        assert_eq!(charge_color(0.0), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(charge_color(1.0), [0.0, 128.0 / 255.0, 0.0, 1.0]);
    }
}
