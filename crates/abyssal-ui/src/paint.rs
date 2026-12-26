// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing UI sprites into draw lists: tiled, aspect-kept, stretched and
//! nine-slice. Rules: `docs/specs/gui-layout.md` §1, §9.

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::rect::Rect;
use crate::style::{SpriteDef, UiSprite};

/// Image sizes, read from file headers on first use (the GUI thread never
/// decodes images; the render thread does).
#[derive(Debug, Default)]
pub struct TextureSizes {
    sizes: HashMap<Arc<Path>, Option<[i32; 2]>>,
}

impl TextureSizes {
    /// Width and height of an image file, `None` if unreadable.
    pub fn get(&mut self, path: &Arc<Path>) -> Option<[i32; 2]> {
        *self.sizes.entry(Arc::clone(path)).or_insert_with(|| {
            match image::image_dimensions(path.as_ref()) {
                Ok((w, h)) => Some([w as i32, h as i32]),
                Err(e) => {
                    tracing::warn!("{}: {e}", path.display());
                    None
                }
            }
        })
    }
}

/// A sprite resolved for drawing: texture and source rectangle in pixels.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// The texture.
    pub texture: Arc<Path>,
    /// Source rectangle.
    pub source: Rect,
    /// Nominal size multiplier.
    pub size: [f32; 2],
}

/// Resolves a sprite for a language; `None` when its texture is missing.
pub fn resolve(sprite: &SpriteDef, language: &str, sizes: &mut TextureSizes) -> Option<Resolved> {
    let (texture, source) = sprite.for_language(language);
    let texture = texture?;
    let [tw, th] = sizes.get(texture)?;
    let source = match source {
        Some([x, y, w, h]) => Rect::new(
            x,
            y,
            if w == 0 { tw } else { w },
            if h == 0 { th } else { h },
        ),
        None => Rect::new(0, 0, tw, th),
    };
    Some(Resolved {
        texture: Arc::clone(texture),
        source,
        size: sprite.size,
    })
}

fn quad(list: &mut UiDrawList, texture: &Arc<Path>, dst: [f32; 4], src: Rect, color: Color) {
    list.quad(
        TextureKey::File(Arc::clone(texture)),
        dst,
        Some(src.to_f32()),
        color.to_f32(),
    );
}

/// The 1-px magenta outline drawn for sprites without a texture.
pub fn missing(list: &mut UiDrawList, rect: Rect) {
    outline(list, rect, Color::MAGENTA, 1);
}

/// Four bars of thickness `t` inside `rect` (`gui-layout.md` §1).
pub fn outline(list: &mut UiDrawList, rect: Rect, color: Color, t: i32) {
    if t <= 0 || color.a == 0 {
        return;
    }
    let c = color.to_f32();
    let (x, y, w, h) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let t = t as f32;
    list.rect([x, y, t, h], c);
    list.rect([x + t, y, w - t, t], c);
    list.rect([x + t, y + h - t, w - t, t], c);
    list.rect([x + w - t, y + t, t, h - 2.0 * t], c);
}

/// Draws a style sprite over `rect` (`gui-layout.md` §9.3–9.4).
/// `slice_scale` is the sliced-sprite scale of `ui-style.md` §3.
pub fn draw_ui_sprite(
    list: &mut UiDrawList,
    sprite: &UiSprite,
    rect: Rect,
    color: Color,
    language: &str,
    slice_scale: f32,
    sizes: &mut TextureSizes,
) {
    let Some(resolved) = resolve(&sprite.sprite, language, sizes) else {
        missing(list, rect);
        return;
    };
    if let Some(slice) = sprite.slice {
        nine_slice(list, sprite, &resolved, slice, rect, color, slice_scale);
    } else if sprite.tile {
        tiled(list, &resolved, rect, color);
    } else if sprite.maintain_aspect {
        let src = resolved.source;
        let scale = (rect.w as f32 / src.w as f32).min(rect.h as f32 / src.h as f32);
        aspect(list, &resolved, rect, scale, color);
    } else {
        quad(
            list,
            &resolved.texture,
            rect.to_f32(),
            resolved.source,
            color,
        );
    }
}

/// Like [`draw_ui_sprite`], mirrored across and down as `flip` says.
/// Sliced sprites ignore the flip (`gui-layout.md` §9.3–9.4).
#[allow(clippy::too_many_arguments)]
pub fn draw_ui_sprite_flipped(
    flip: [bool; 2],
    list: &mut UiDrawList,
    sprite: &UiSprite,
    rect: Rect,
    color: Color,
    language: &str,
    slice_scale: f32,
    sizes: &mut TextureSizes,
) {
    let start = list.cmds.len();
    draw_ui_sprite(list, sprite, rect, color, language, slice_scale, sizes);
    if flip == [false; 2] || sprite.slice.is_some() {
        return;
    }
    for cmd in &mut list.cmds[start..] {
        if let DrawCmd::Quad {
            src: Some([x, y, w, h]),
            ..
        } = cmd
        {
            // A negative size samples the source from the other end.
            if flip[0] {
                (*x, *w) = (*x + *w, -*w);
            }
            if flip[1] {
                (*y, *h) = (*y + *h, -*h);
            }
        }
    }
}

/// Draws a sprite centred on the rectangle at a uniform scale, around half
/// its nominal size.
pub fn aspect(list: &mut UiDrawList, sprite: &Resolved, rect: Rect, scale: f32, color: Color) {
    let src = sprite.source;
    let origin = [
        src.w as f32 * sprite.size[0] / 2.0,
        src.h as f32 * sprite.size[1] / 2.0,
    ];
    let center = rect.center();
    let dst = [
        center[0] as f32 - origin[0] * scale,
        center[1] as f32 - origin[1] * scale,
        src.w as f32 * scale,
        src.h as f32 * scale,
    ];
    quad(list, &sprite.texture, dst, src, color);
}

/// [`aspect`], turned about the upright middle: `turn` 1 is the front, −1 the mirrored back.
pub fn turned(
    list: &mut UiDrawList,
    sprite: &Resolved,
    rect: Rect,
    scale: f32,
    turn: f32,
    color: Color,
) {
    if turn >= 1.0 {
        return aspect(list, sprite, rect, scale, color);
    }
    let mut src = sprite.source;
    let size = [src.w as f32 * scale * turn.abs(), src.h as f32 * scale];
    let center = rect.center();
    let dst = [
        center[0] as f32 - size[0] * sprite.size[0] / 2.0,
        center[1] as f32 - size[1] * sprite.size[1] / 2.0,
        size[0],
        size[1],
    ];
    if turn < 0.0 {
        src.x += src.w;
        src.w = -src.w;
    }
    quad(list, &sprite.texture, dst, src, color);
}

/// Repeats the source at native size from the top-left corner; the last
/// row and column are cut.
fn tiled(list: &mut UiDrawList, sprite: &Resolved, rect: Rect, color: Color) {
    let src = sprite.source;
    if src.w <= 0 || src.h <= 0 {
        return;
    }
    let mut y = 0;
    while y < rect.h {
        let h = src.h.min(rect.h - y);
        let mut x = 0;
        while x < rect.w {
            let w = src.w.min(rect.w - x);
            quad(
                list,
                &sprite.texture,
                [(rect.x + x) as f32, (rect.y + y) as f32, w as f32, h as f32],
                Rect::new(src.x, src.y, w, h),
                color,
            );
            x += src.w;
        }
        y += src.h;
    }
}

/// The cell sizes of a nine-slice draw: column widths and row heights.
pub fn slice_cells(
    sprite: &UiSprite,
    source: Rect,
    slice: [i32; 4],
    rect: Rect,
    slice_scale: f32,
) -> ([i32; 3], [i32; 3]) {
    let left = slice[0] - source.x;
    let right = source.right() - slice[2];
    let top = slice[1] - source.y;
    let bottom = source.bottom() - slice[3];
    let (s, a) = if sprite.maintain_border_aspect {
        let a = (rect.w as f32 / source.w as f32).min(rect.h as f32 / source.h as f32);
        (1.0, a)
    } else {
        // Matches original behaviour: width is compared with the border
        // heights and height with the border widths.
        let by_width = (rect.w as f32 / (top + bottom) as f32).clamp(0.0, 1.0);
        let by_height = (rect.h as f32 / (left + right) as f32).clamp(0.0, 1.0);
        let s = by_width
            .min(by_height)
            .min(slice_scale)
            .min(sprite.max_border_scale)
            .max(sprite.min_border_scale);
        (s, 1.0)
    };
    let centre_h = rect.h - ((top + bottom) as f32 * s) as i32;
    let centre_w = rect.w - ((left + right) as f32 * s * a) as i32;
    let cols = [
        (left as f32 * s * a) as i32,
        centre_w,
        (right as f32 * s * a) as i32,
    ];
    let rows = [
        (top as f32 * s) as i32,
        centre_h,
        (bottom as f32 * s) as i32,
    ];
    (cols, rows)
}

fn nine_slice(
    list: &mut UiDrawList,
    sprite: &UiSprite,
    resolved: &Resolved,
    slice: [i32; 4],
    rect: Rect,
    color: Color,
    slice_scale: f32,
) {
    let src = resolved.source;
    let (cols, rows) = slice_cells(sprite, src, slice, rect, slice_scale);
    let src_cols = [
        (src.x, slice[0] - src.x),
        (slice[0], slice[2] - slice[0]),
        (slice[2], src.right() - slice[2]),
    ];
    let src_rows = [
        (src.y, slice[1] - src.y),
        (slice[1], slice[3] - slice[1]),
        (slice[3], src.bottom() - slice[3]),
    ];
    let mut y = rect.y;
    for (row, (sy, sh)) in rows.iter().zip(src_rows) {
        if *row <= 0 {
            continue;
        }
        let mut x = rect.x;
        for (col, (sx, sw)) in cols.iter().zip(src_cols) {
            if *col <= 0 {
                continue;
            }
            quad(
                list,
                &resolved.texture,
                [x as f32, y as f32, *col as f32, *row as f32],
                Rect::new(sx, sy, sw, sh),
                color,
            );
            x += col;
        }
        y += row;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Transition;

    fn sprite(min: Option<f32>, keep: bool) -> UiSprite {
        UiSprite {
            sprite: SpriteDef {
                texture: None,
                source: None,
                size: [1.0, 1.0],
                overrides: Vec::new(),
            },
            slice: None,
            tile: false,
            maintain_aspect: false,
            maintain_border_aspect: keep,
            min_border_scale: min.unwrap_or(0.1),
            max_border_scale: min.unwrap_or(10.0),
            crossfade_in: true,
            crossfade_out: true,
            transition: Transition::Linear,
            banner_color: None,
        }
    }

    #[test]
    fn nine_slice_cells() {
        // 64×64 source with 16 px borders.
        let src = Rect::new(0, 0, 64, 64);
        let slice = [16, 16, 48, 48];
        let rect = Rect::new(0, 0, 300, 100);
        let (cols, rows) = slice_cells(&sprite(None, false), src, slice, rect, 1.0);
        assert_eq!((cols, rows), ([16, 268, 16], [16, 68, 16]));
        // GUI scale 0.667: borders shrink.
        let (cols, _) = slice_cells(&sprite(None, false), src, slice, rect, 0.667);
        assert_eq!(cols, [10, 279, 10]);
        // minborderscale="1" pins the borders.
        let (cols, _) = slice_cells(&sprite(Some(1.0), false), src, slice, rect, 0.667);
        assert_eq!(cols, [16, 268, 16]);
        // Crossed axes: a 20 px tall, 300 px wide target is limited by
        // 20 / (16 + 16) via the border widths.
        let (_, rows) = slice_cells(
            &sprite(None, false),
            src,
            slice,
            Rect::new(0, 0, 300, 20),
            1.0,
        );
        assert_eq!(rows, [10, 0, 10]);
        // Aspect-kept borders scale the widths only.
        let (cols, rows) = slice_cells(
            &sprite(None, true),
            src,
            slice,
            Rect::new(0, 0, 32, 64),
            1.0,
        );
        assert_eq!((cols, rows), ([8, 16, 8], [16, 32, 16]));
    }
}
