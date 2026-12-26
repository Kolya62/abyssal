// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The picture of a submarine that its file carries for the menus. Drawn
//! here and not on the graphics card, whose thread does not wait for an answer.
//! Rules: `docs/specs/sub-editor/06-saving.md` §4.2.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_render::world::{SceneSprite, WHITE_TEXTURE, WorldScene};
use abyssal_sim::World;
use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;

use crate::view::scene::SceneBuilder;

/// The size of the picture.
pub const SIZE: (u32, u32) = (640, 368);
/// What is behind the submarine.
const BACK: [u8; 4] = [8, 13, 19, 255];
/// It is drawn this much larger and then made smaller, or thin things would flicker away.
const FINER: u32 = 2;

/// A sprite in the picture: from a point of it back to the texture.
struct Placed<'a> {
    texture: Option<&'a RgbaImage>,
    /// The box that has it: left, top, right, bottom.
    area: [f32; 4],
    pivot: [f32; 2],
    turn: [f32; 2],
    offset: [f32; 2],
    size: [f32; 2],
    source: [f32; 4],
    color: [f32; 4],
}

impl<'a> Placed<'a> {
    fn new(
        s: &SceneSprite,
        texture: Option<&'a RgbaImage>,
        center: [f32; 2],
        scale: f32,
        size: [f32; 2],
    ) -> Self {
        let q = &s.sprite;
        let pivot = [
            (q.pivot[0] - center[0]) * scale + size[0] / 2.0,
            (center[1] - q.pivot[1]) * scale + size[1] / 2.0,
        ];
        let (sin, cos) = q.rotation.sin_cos();
        let (offset, wide) = (q.offset.map(|v| v * scale), q.size.map(|v| v * scale));
        let mut area = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let p = [offset[0] + x * wide[0], offset[1] + y * wide[1]];
            let p = [
                pivot[0] + p[0] * cos - p[1] * sin,
                pivot[1] + p[0] * sin + p[1] * cos,
            ];
            area = [
                area[0].min(p[0]),
                area[1].min(p[1]),
                area[2].max(p[0]),
                area[3].max(p[1]),
            ];
        }
        Self {
            texture,
            area,
            pivot,
            turn: [sin, cos],
            offset,
            size: wide,
            source: q.src,
            color: q.color,
        }
    }

    /// Its colour at a point of the picture.
    fn at(&self, p: [f32; 2]) -> Option<[f32; 4]> {
        let [sin, cos] = self.turn;
        let d = [p[0] - self.pivot[0], p[1] - self.pivot[1]];
        let local = [d[0] * cos + d[1] * sin, d[1] * cos - d[0] * sin];
        let part = [0, 1].map(|i| (local[i] - self.offset[i]) / self.size[i]);
        if part.iter().any(|v| !(0.0..1.0).contains(v)) {
            return None;
        }
        let Some(texture) = self.texture else {
            return Some(self.color);
        };
        let [x, y, w, h] = self.source;
        let at = [x + part[0] * w, y + part[1] * h];
        let pixel = texture.get_pixel_checked(at[0].max(0.0) as u32, at[1].max(0.0) as u32)?;
        let mut color = [0.0; 4];
        for (i, c) in color.iter_mut().enumerate() {
            *c = f32::from(pixel.0[i]) / 255.0 * self.color[i];
        }
        Some(color)
    }
}

/// The least and the largest corner of all sprites.
fn bounds(scene: &WorldScene) -> Option<[[f32; 2]; 2]> {
    let mut out: Option<[[f32; 2]; 2]> = None;
    for s in sprites(scene) {
        let placed = Placed::new(s, None, [0.0; 2], 1.0, [0.0; 2]);
        let [x0, y0, x1, y1] = placed.area;
        // Down in a picture is down in the world, where Y goes up.
        let (least, most) = ([x0, -y1], [x1, -y0]);
        out = Some(out.map_or([least, most], |[a, b]| {
            [
                [a[0].min(least[0]), a[1].min(least[1])],
                [b[0].max(most[0]), b[1].max(most[1])],
            ]
        }));
    }
    out
}

fn sprites(scene: &WorldScene) -> impl Iterator<Item = &SceneSprite> {
    let l = &scene.lists;
    let all = [&l.back_structures, &l.back, &l.walls, &l.front];
    let drawn = |s: &&SceneSprite| s.sprite.light == 0.0 && s.sprite.color[3] > 0.0;
    all.into_iter().flatten().filter(drawn)
}

/// Draws a submarine, all of it. `resolve` finds files of the content. `None`: there is nothing to draw.
pub fn draw(
    world: &World,
    prefabs: &MapPrefabs,
    resolve: &dyn Fn(&str) -> Option<std::path::PathBuf>,
) -> Option<RgbaImage> {
    let mut builder = SceneBuilder::new(prefabs, resolve);
    builder.add_world(world);
    let scene = builder.finish(1);
    let [least, most] = bounds(&scene)?;
    let size = [SIZE.0 * FINER, SIZE.1 * FINER];
    let within = size.map(|v| v as f32);
    let scale = (within[0] / (most[0] - least[0])).min(within[1] / (most[1] - least[1]));
    let center = [(least[0] + most[0]) / 2.0, (least[1] + most[1]) / 2.0];
    let needed: std::collections::HashSet<u32> = sprites(&scene).map(|s| s.texture).collect();
    let files: Vec<(u32, Arc<Path>)> = { needed.into_iter() }
        .filter_map(|i| Some((i, Arc::clone(scene.textures.get(i as usize)?))))
        .collect();
    let textures: HashMap<u32, RgbaImage> = { files.par_iter() }
        .filter_map(|(i, path)| Some((*i, image::open(path).ok()?.to_rgba8())))
        .collect();
    let placed: Vec<Placed<'_>> = sprites(&scene)
        .filter(|s| s.texture == WHITE_TEXTURE || textures.contains_key(&s.texture))
        .map(|s| Placed::new(s, textures.get(&s.texture), center, scale, within))
        .collect();
    let mut rows: Vec<Vec<[f32; 3]>> = vec![Vec::new(); size[1] as usize];
    rows.par_iter_mut().enumerate().for_each(|(y, row)| {
        *row = vec![[BACK[0], BACK[1], BACK[2]].map(|c| f32::from(c) / 255.0); size[0] as usize];
        let at = y as f32 + 0.5;
        for s in placed.iter().filter(|s| s.area[1] <= at && s.area[3] >= at) {
            let from = s.area[0].max(0.0) as usize;
            let to = (s.area[2].ceil().max(0.0) as usize).min(row.len());
            for (x, pixel) in row.iter_mut().enumerate().take(to).skip(from) {
                let Some(c) = s.at([x as f32 + 0.5, at]) else {
                    continue;
                };
                for (p, c3) in pixel.iter_mut().zip(c) {
                    *p += (c3 - *p) * c[3].clamp(0.0, 1.0);
                }
            }
        }
    });
    let mut large = RgbaImage::from_pixel(size[0], size[1], Rgba(BACK));
    for (y, row) in rows.iter().enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            let [r, g, b] = pixel.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            large.put_pixel(x as u32, y as u32, Rgba([r, g, b, 255]));
        }
    }
    Some(imageops::resize(
        &large,
        SIZE.0,
        SIZE.1,
        imageops::FilterType::Triangle,
    ))
}

/// A picture as a PNG file has it.
pub fn png(picture: &RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Bytes as the header of a submarine keeps them.
pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = [
            three[0],
            three.get(1).copied().unwrap_or(0),
            three.get(2).copied().unwrap_or(0),
        ];
        let bits = u32::from_be_bytes([0, all[0], all[1], all[2]]);
        for i in 0..4 {
            if i <= three.len() {
                out.push(char::from(LETTERS[(bits >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_bytes() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
            let back = abyssal_formats::sub_info::decode_base64(text);
            assert_eq!(back.as_deref(), Some(bytes.as_bytes()));
        }
    }
}
