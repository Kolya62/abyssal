// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing helpers of the character HUD: texts with backgrounds, lines,
//! icons, style sprites and progress bars.
//! Rules: `docs/specs/character-hud.md` §1 ("text with background"),
//! `docs/specs/gui-layout.md` §10.11 (progress bars).

use std::path::Path;
use std::sync::Arc;

use abyssal_font::LineAlign;

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::inventory::Icon;
use crate::paint;
use crate::rect::Rect;
use crate::style::{State, UiSprite};
use crate::ui::Ui;

/// A font slot by name.
pub fn font_slot(name: &str) -> &'static str {
    match name {
        "SubHeadingFont" => "SubHeadingFont",
        "LargeFont" => "LargeFont",
        "Font" => "Font",
        _ => "SmallFont",
    }
}

/// The font of a slot; a `:plain` suffix turns its forced upper case off
/// ("no forced upper case", `character-hud.md` §10.1, §10.3).
pub fn font(ui: &mut Ui, name: &str) -> Option<Arc<abyssal_font::ResolvedFont>> {
    let (slot, plain) = match name.strip_suffix(":plain") {
        Some(n) => (n, true),
        None => (name, false),
    };
    let f = ui.font(font_slot(slot))?;
    if plain && f.force_uppercase {
        let mut copy = (*f).clone();
        copy.force_uppercase = false;
        return Some(Arc::new(copy));
    }
    Some(f)
}

/// Measures a text in a font slot (unscaled).
pub fn measure(ui: &mut Ui, font_name: &str, s: &str) -> [f32; 2] {
    let Some(f) = font(ui, font_name) else {
        return [0.0; 2];
    };
    ui.text_renderer()
        .measure(&f, s)
        .map_or([0.0; 2], |(w, h)| [w, h])
}

/// Draws a text (top-left at `origin`, truncated to whole pixels).
pub fn text(
    ui: &mut Ui,
    list: &mut UiDrawList,
    font_name: &str,
    s: &str,
    origin: [f32; 2],
    color: Color,
    scale: f32,
) {
    if s.is_empty() || color.a == 0 {
        return;
    }
    let Some(f) = font(ui, font_name) else {
        return;
    };
    list.cmds.push(DrawCmd::Text {
        font: f,
        text: s.to_owned(),
        origin: [origin[0].trunc(), origin[1].trunc()],
        color: color.to_f32(),
        scale,
        align: LineAlign::Left,
        colors: None,
    });
}

/// "Text with background" (§1): a filled rectangle of the measured size
/// inflated by `padding`, then the text. Nothing when the text is fully
/// transparent. Returns the measured size.
#[allow(clippy::too_many_arguments)]
pub fn text_with_background(
    ui: &mut Ui,
    list: &mut UiDrawList,
    font: &str,
    s: &str,
    origin: [f32; 2],
    color: Color,
    background: Color,
    padding: f32,
) -> [f32; 2] {
    let size = measure(ui, font, s);
    if color.a == 0 || s.is_empty() {
        return size;
    }
    let o = [origin[0].trunc(), origin[1].trunc()];
    list.rect(
        [
            o[0] - padding,
            o[1] - padding,
            size[0] + 2.0 * padding,
            size[1] + 2.0 * padding,
        ],
        background.to_f32(),
    );
    text(ui, list, font, s, o, color, 1.0);
    size
}

/// A line of `width` px from `a` to `b` (a rotated white quad).
pub fn line(list: &mut UiDrawList, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len <= 0.0 || color.a == 0 {
        return;
    }
    list.cmds.push(DrawCmd::Rotated {
        texture: TextureKey::White,
        dst: [a[0], a[1] - width / 2.0, len, width],
        src: None,
        color: color.to_f32(),
        rotation: dy.atan2(dx),
        pivot: a,
    });
}

/// An outline rectangle of thickness `t` (outside-in).
pub fn outline(list: &mut UiDrawList, r: [f32; 4], color: Color, t: f32) {
    let c = color.to_f32();
    let [x, y, w, h] = r;
    list.rect([x, y, w, t], c);
    list.rect([x, y + h - t, w, t], c);
    list.rect([x, y + t, t, h - 2.0 * t], c);
    list.rect([x + w - t, y + t, t, h - 2.0 * t], c);
}

/// Draws an icon's source into `dst`.
pub fn icon_quad(list: &mut UiDrawList, icon: &Icon, dst: [f32; 4], color: Color) {
    list.quad(
        TextureKey::File(Arc::clone(&icon.texture)),
        dst,
        Some(icon.source),
        color.to_f32(),
    );
}

/// Draws an icon's source rectangle `src` of its texture into `dst`.
pub fn texture_quad(
    list: &mut UiDrawList,
    texture: &Arc<Path>,
    src: [f32; 4],
    dst: [f32; 4],
    color: Color,
) {
    list.quad(
        TextureKey::File(Arc::clone(texture)),
        dst,
        Some(src),
        color.to_f32(),
    );
}

/// An icon scaled to fit `rect` (min of the ratios), centred, × `extra`.
pub fn icon_fit(list: &mut UiDrawList, icon: &Icon, rect: [f32; 4], color: Color, extra: f32) {
    let [_, _, w, h] = icon.source;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let s = (rect[2] / w).min(rect[3] / h) * extra;
    let (cw, ch) = (w * s, h * s);
    let dst = [
        rect[0] + (rect[2] - cw) / 2.0,
        rect[1] + (rect[3] - ch) / 2.0,
        cw,
        ch,
    ];
    icon_quad(list, icon, dst, color);
}

/// A named style's first sprite for a state.
pub fn style_sprite(ui: &Ui, style: &str, state: State) -> Option<UiSprite> {
    let s = ui.resources().styles.style(style)?;
    s.sprites_for(state)
        .next()
        .or_else(|| s.sprites_for(State::None).next())
        .cloned()
}

/// Draws a UI sprite (nine-slice, tiled, …) over a rectangle.
pub fn ui_sprite(ui: &mut Ui, list: &mut UiDrawList, sprite: &UiSprite, rect: Rect, color: Color) {
    let language = ui.resources().language.clone();
    let slice = ui.scale().slice_scale;
    paint::draw_ui_sprite(list, sprite, rect, color, &language, slice, ui.textures());
}

/// Resolves a style sprite slot as an icon.
pub fn slot_icon(ui: &mut Ui, name: &str) -> Option<Icon> {
    let sprite = ui.resources().styles.sprite(name)?.clone();
    let language = ui.resources().language.clone();
    let r = paint::resolve(&sprite.sprite, &language, ui.textures())?;
    Some(Icon {
        texture: r.texture,
        source: r.source.to_f32(),
        origin: [0.5, 0.5],
    })
}

/// Resolves a style's sprite as an icon.
pub fn slot_icon_of(ui: &mut Ui, sprite: &UiSprite) -> Option<Icon> {
    let language = ui.resources().language.clone();
    let r = paint::resolve(&sprite.sprite, &language, ui.textures())?;
    Some(Icon {
        texture: r.texture,
        source: r.source.to_f32(),
        origin: [0.5, 0.5],
    })
}

/// Resolves a sprite-sheet slot: the whole sheet as an icon, columns, rows.
pub fn sheet_icon(ui: &mut Ui, name: &str) -> Option<(Icon, u32, u32)> {
    let sheet = ui.resources().styles.sprite_sheet(name)?.clone();
    let language = ui.resources().language.clone();
    let r = paint::resolve(&sheet.sprite.sprite, &language, ui.textures())?;
    Some((
        Icon {
            texture: r.texture,
            source: r.source.to_f32(),
            origin: [0.5, 0.5],
        },
        sheet.columns,
        sheet.rows,
    ))
}

/// A named colour of the styles.
pub fn named(ui: &Ui, name: &str, fallback: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(fallback)
}

/// Three-stop gradient (0, 0.5, 1).
pub fn gradient3(t: f32, low: Color, mid: Color, high: Color) -> Color {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        low.lerp(mid, t * 2.0)
    } else {
        mid.lerp(high, (t - 0.5) * 2.0)
    }
}

/// An evenly spaced gradient through `stops`.
pub fn gradient(t: f32, stops: &[Color]) -> Color {
    match stops.len() {
        0 => Color::WHITE,
        1 => stops[0],
        n => {
            let t = t.clamp(0.0, 1.0) * (n - 1) as f32;
            let i = (t.floor() as usize).min(n - 2);
            stops[i].lerp(stops[i + 1], t - i as f32)
        }
    }
}

/// A horizontal progress bar of a component style (`GUIFrame` and
/// `Slider` children, gui-layout.md §10.11): the frame over `rect`, the
/// fill sprite over the whole rect clipped to the fill area (padded inner
/// area minus the fill sprite's slice borders × the slice scale), filled
/// round(length × value) px (at least 1). `frame` = false draws only the
/// fill.
#[allow(clippy::too_many_arguments)]
pub fn progress_bar(
    ui: &mut Ui,
    list: &mut UiDrawList,
    style: &str,
    rect: Rect,
    value: f32,
    fill: Color,
    frame_color: Color,
    frame: bool,
) {
    let Some(st) = ui.resources().styles.style(style).cloned() else {
        list.rect(rect.to_f32(), frame_color.mul_alpha(0.3).to_f32());
        let w = (rect.w as f32 * value.clamp(0.0, 1.0)).round().max(1.0);
        list.rect(
            [rect.x as f32, rect.y as f32, w, rect.h as f32],
            fill.to_f32(),
        );
        return;
    };
    if frame
        && let Some(f) = st.child("GUIFrame")
        && let Some(sprite) = f.sprites_for(State::None).next().cloned()
    {
        ui_sprite(ui, list, &sprite, rect, frame_color);
    }
    let Some(sl) = st.child("Slider") else {
        return;
    };
    let Some(sprite) = sl.sprites_for(State::None).next().cloned() else {
        return;
    };
    let pad = st.padding;
    let slice = ui.scale().slice_scale;
    // The fill sprite's borders as its nine-slice draw scales them.
    let language = ui.resources().language.clone();
    let (bl, bt, br, bb) = match (
        sprite.slice,
        paint::resolve(&sprite.sprite, &language, ui.textures()),
    ) {
        (Some(sl), Some(r)) => {
            let (cols, rows) = paint::slice_cells(&sprite, r.source, sl, rect, slice);
            (
                cols[0] as f32,
                rows[0] as f32,
                cols[2] as f32,
                rows[2] as f32,
            )
        }
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let ix = rect.x as f32 + pad[0] + bl;
    let iy = rect.y as f32 + pad[1] + bt;
    let iw = (rect.w as f32 - pad[0] - pad[2] - bl - br).max(0.0);
    let ih = (rect.h as f32 - pad[1] - pad[3] - bt - bb).max(0.0);
    let fw = (iw * value.clamp(0.0, 1.0))
        .round()
        .max(1.0)
        .min(iw.max(1.0));
    list.clip(Some([ix, iy, fw, ih]));
    ui_sprite(ui, list, &sprite, rect, fill);
    list.clip(None);
}
