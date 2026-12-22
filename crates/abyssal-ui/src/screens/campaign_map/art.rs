// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The map's sprites with their pixel rectangles, and drawing sprites with
//! an origin, a scale and a rotation.

use abyssal_content::campaign_map::MapLook;
use abyssal_content::prefabs::sprite::SpriteDef;

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList, repeat};
use crate::hud::inventory::Icon;
use crate::paint::TextureSizes;

/// Resolves a content sprite; `None` when its texture cannot be read.
pub fn icon(def: &SpriteDef, sizes: &mut TextureSizes) -> Option<Icon> {
    let texture = def.texture.clone()?;
    let source = if def.uses_whole_texture() {
        let [w, h] = sizes.get(&texture)?;
        [0.0, 0.0, w as f32, h as f32]
    } else {
        def.source
    };
    Some(Icon {
        texture,
        source,
        origin: def.origin,
    })
}

/// The sprites of the map parameters.
#[derive(Debug, Default)]
pub(super) struct Art {
    /// Tile sprites per biome, in file order.
    pub tiles: Vec<(String, Vec<Icon>)>,
    pub connection: Option<Icon>,
    pub passed: Option<Icon>,
    pub fog: Option<Icon>,
    pub current: Option<Icon>,
    pub selected: Option<Icon>,
    pub mission: Option<Icon>,
    pub type_change: Option<Icon>,
    /// The graph's sheet, columns, rows and frames.
    pub graph: Option<(Icon, i32, i32, i32)>,
}

impl Art {
    pub fn new(look: &MapLook, sizes: &mut TextureSizes) -> Self {
        let mut one = |d: &Option<SpriteDef>| d.as_ref().and_then(|d| icon(d, sizes));
        let mut out = Self {
            connection: one(&look.connection),
            passed: one(&look.passed_connection),
            fog: one(&look.fog),
            current: one(&look.current_indicator),
            selected: one(&look.selected_indicator),
            mission: one(&look.mission_icon),
            type_change: one(&look.type_change_icon),
            ..Self::default()
        };
        out.tiles = look
            .tiles
            .iter()
            .map(|(b, list)| {
                let icons = list.iter().filter_map(|d| icon(d, sizes)).collect();
                (b.clone(), icons)
            })
            .collect();
        out.graph = look.graph.as_ref().and_then(|g| {
            let i = icon(&g.sprite, sizes)?;
            Some((i, g.columns, g.rows, g.frames()))
        });
        out
    }

    /// The first tile's size, which sets the grid (§4.1).
    pub fn tile_size(&self) -> [f32; 2] {
        self.tiles
            .iter()
            .flat_map(|(_, l)| l)
            .next()
            .map_or([512.0; 2], |i| [i.source[2], i.source[3]])
    }

    /// The tile of a column in a biome; the first biome's when it has none.
    pub fn tile(&self, biome: &str, column: usize) -> Option<&Icon> {
        let list = self
            .tiles
            .iter()
            .find(|(b, l)| b.eq_ignore_ascii_case(biome) && !l.is_empty())
            .or_else(|| self.tiles.first())
            .map(|(_, l)| l)?;
        list.get(column % list.len().max(1))
    }
}

/// Draws a sprite with its origin at `at`.
pub(super) fn sprite(
    list: &mut UiDrawList,
    icon: &Icon,
    at: [f32; 2],
    origin: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    color: Color,
) {
    if color.a == 0 {
        return;
    }
    let [_, _, sw, sh] = icon.source;
    let (w, h) = (sw * scale[0], sh * scale[1]);
    let dst = [at[0] - origin[0] * w, at[1] - origin[1] * h, w, h];
    let texture = TextureKey::File(icon.texture.clone());
    let src = Some(icon.source);
    let color = color.to_f32();
    if rotation == 0.0 {
        list.quad(texture, dst, src, color);
    } else {
        list.cmds.push(DrawCmd::Rotated {
            texture,
            dst,
            src,
            color,
            rotation,
            pivot: at,
        });
    }
}

/// Draws a sprite around its own origin, `width` pixels wide.
pub(super) fn sized(list: &mut UiDrawList, icon: &Icon, at: [f32; 2], width: f32, color: Color) {
    let s = width / icon.source[2].max(1.0);
    sprite(list, icon, at, icon.origin, [s, s], 0.0, color);
}

/// Repeats a sprite over a rectangle, starting `start` texels into it.
pub(super) fn tiled(
    list: &mut UiDrawList,
    icon: &Icon,
    area: [f32; 4],
    start: [f32; 2],
    scale: f32,
    color: Color,
) {
    if color.a == 0 {
        return;
    }
    repeat(icon.source, area, start, scale, |dst, src| {
        let texture = TextureKey::File(icon.texture.clone());
        list.quad(texture, dst, Some(src), color.to_f32());
    });
}

/// Static over a rectangle, different in every frame drawn.
pub(super) fn flicker(list: &mut UiDrawList, icon: &Icon, dst: [f32; 4], scale: f32, color: Color) {
    if color.a > 0 {
        list.cmds.push(DrawCmd::Noise {
            texture: TextureKey::File(icon.texture.clone()),
            source: icon.source,
            dst,
            scale,
            color: color.to_f32(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;

    fn icon(name: &str) -> Icon {
        Icon {
            texture: Arc::from(Path::new(name)),
            source: [0.0, 0.0, 100.0, 50.0],
            origin: [0.5, 0.5],
        }
    }

    #[test]
    fn tiles_cycle_per_column_and_fall_back_to_the_first_biome() {
        let art = Art {
            tiles: vec![
                ("a".into(), vec![icon("a0"), icon("a1"), icon("a2")]),
                ("b".into(), vec![icon("b0")]),
            ],
            ..Art::default()
        };
        let name = |b: &str, c| art.tile(b, c).unwrap().texture.display().to_string();
        assert_eq!([name("A", 0), name("a", 4)], ["a0", "a1"]);
        assert_eq!([name("b", 2), name("mod", 5)], ["b0", "a2"]);
        assert_eq!(art.tile_size(), [100.0, 50.0]);
        assert!(Art::default().tile("a", 0).is_none());
    }

    #[test]
    fn a_repeated_sprite_fills_its_rectangle() {
        let mut list = UiDrawList::default();
        let area = [10.0, 20.0, 250.0, 100.0];
        tiled(&mut list, &icon("n"), area, [30.0, 0.0], 1.0, Color::WHITE);
        let mut covered = 0.0;
        for c in &list.cmds {
            let DrawCmd::Quad { dst, src, .. } = c else {
                panic!("{c:?}");
            };
            let s = src.unwrap();
            assert!(s[0] + s[2] <= 100.0 && s[1] + s[3] <= 50.0, "{s:?}");
            assert!(dst[0] + dst[2] <= 260.0 && dst[1] + dst[3] <= 120.0);
            covered += dst[2] * dst[3];
        }
        assert_eq!(covered, 25_000.0);
        assert_eq!(list.cmds.len(), 6, "70 + 100 + 80 across, twice");
    }
}
