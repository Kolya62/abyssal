// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The status monitor's blueprint: the sub's walls and fixed items baked
//! into an image the size of the hull status container plus a margin, then
//! turned into the faint silhouette with bright outlines.
//! Rules: `docs/specs/status-monitor.md` §7.
//!
//! The bake runs on the CPU once per monitor and container size (when the
//! interface opens or the resolution changes), not per frame: the static
//! scene's sprites are rasterised with bilinear sampling, then the
//! blueprint filter (§7.2: Sobel edges of the red channel added to the
//! tint) is applied to the result. The per-mode tint alpha is applied when
//! the image is drawn.

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_render::world::{SceneSprite, WHITE_TEXTURE, WorldScene};
use rayon::prelude::*;

/// Margin around the container on every side (§7.1).
pub const MARGIN: u32 = 128;

// Matches original behaviour: status-monitor.md §1 "blueprint" colour.
const TINT: [f32; 3] = [23.0 / 255.0, 38.0 / 255.0, 33.0 / 255.0];

/// A decoded texture.
struct Image {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Image {
    /// Bilinear sample at texel coordinates (clamped), straight alpha.
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let fx = (x - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (y - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let px = |x: u32, y: u32| {
            let i = ((y * self.w + x) * 4) as usize;
            let p = &self.rgba[i..i + 4];
            [
                f32::from(p[0]) / 255.0,
                f32::from(p[1]) / 255.0,
                f32::from(p[2]) / 255.0,
                f32::from(p[3]) / 255.0,
            ]
        };
        let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
        let mut out = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            out[k] = top + (bottom - top) * ty;
        }
        out
    }
}

/// The decoded textures of one bake (`None`: unreadable). Together they take
/// hundreds of megabytes, so they live only as long as it.
type Images = HashMap<Arc<Path>, Option<Arc<Image>>>;

/// Reads and decodes a texture for the bake.
fn decode(path: &Path) -> Option<Arc<Image>> {
    let bytes = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    (w > 0 && h > 0).then(|| {
        Arc::new(Image {
            w,
            h,
            rgba: image.into_raw(),
        })
    })
}

/// The sprites a bake of submarine `sub` (load index) draws, back to front:
/// its walls and fixed items, not those of an outpost or another submarine
/// beside it (§4.2). Moving bodies (pickable items) and light sprites are
/// not baked.
fn baked(scene: &WorldScene, sub: usize) -> impl Iterator<Item = &SceneSprite> {
    let lists = &scene.lists;
    let tag = (sub + 1) as f32;
    lists
        .back_structures
        .iter()
        .chain(&lists.back)
        .chain(&lists.walls)
        .chain(&lists.front)
        .filter(move |s| s.sprite.body == 0.0 && s.sprite.light == 0.0 && s.sprite.pad[1] == tag)
}

/// The scene textures a bake reads, ascending by scene index.
fn bake_textures(scene: &WorldScene, sub: usize) -> Vec<Arc<Path>> {
    let mut indices: Vec<u32> = baked(scene, sub)
        .map(|s| s.texture)
        .filter(|&t| t != WHITE_TEXTURE)
        .collect();
    indices.sort_unstable();
    indices.dedup();
    indices
        .into_iter()
        .filter_map(|i| scene.textures.get(i as usize).cloned())
        .collect()
}

/// One sprite mapped into the bake: inverse transform from bake pixels to
/// texels.
struct Placed {
    image: Option<Arc<Image>>,
    color: [f32; 4],
    /// Bounding box in bake pixels: x0, y0, x1, y1.
    bbox: [i32; 4],
    /// Quad top-left in bake pixels before rotation, its size, the pivot
    /// and the rotation (clockwise).
    origin: [f32; 2],
    size: [f32; 2],
    pivot: [f32; 2],
    cos: f32,
    sin: f32,
    src: [f32; 4],
}

impl Placed {
    /// The sprite's colour at bake pixel centre (x, y), if covered.
    fn at(&self, x: f32, y: f32) -> Option<[f32; 4]> {
        // Undo the rotation about the pivot.
        let (dx, dy) = (x - self.pivot[0], y - self.pivot[1]);
        let ux = dx * self.cos + dy * self.sin + self.pivot[0];
        let uy = -dx * self.sin + dy * self.cos + self.pivot[1];
        let u = (ux - self.origin[0]) / self.size[0];
        let v = (uy - self.origin[1]) / self.size[1];
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let texel = match &self.image {
            Some(img) => {
                let [sx, sy, sw, sh] = self.src;
                // A negative size mirrors from the far edge.
                let tx = if sw < 0.0 {
                    sx - sw * (1.0 - u)
                } else {
                    sx + sw * u
                };
                let ty = if sh < 0.0 {
                    sy - sh * (1.0 - v)
                } else {
                    sy + sh * v
                };
                img.sample(tx, ty)
            }
            None => [1.0; 4],
        };
        Some([
            texel[0] * self.color[0],
            texel[1] * self.color[1],
            texel[2] * self.color[2],
            texel[3] * self.color[3],
        ])
    }
}

/// What to bake: the scene, the sub's world origin when the scene was
/// built, its borders (sub-local x, top y, w, h) and the hull status
/// container size in pixels.
pub struct BakeInput<'a> {
    /// The static world scene.
    pub scene: &'a WorldScene,
    /// The submarine to show (load index).
    pub sub: usize,
    /// The sub's world position the scene was built at.
    pub origin: [f32; 2],
    /// Borders (sub-local, y up).
    pub borders: [f32; 4],
    /// Container size in pixels.
    pub container: [f32; 2],
}

/// The size of a baked blueprint and its RGBA8 pixels.
pub type Baked = ([u32; 2], Vec<u8>);

/// Bakes the blueprint (§7.1) and applies the filter (§7.2). Returns the
/// image size and its RGBA8 pixels (straight alpha; the tint alpha is
/// applied by the draw).
pub fn bake(input: &BakeInput<'_>) -> Option<Baked> {
    let ([w, h], buf) = compose(input, MARGIN)?;
    Some(([w, h], filter(&buf, w, h)))
}

/// The same picture without a margin, as it is seen and filtered.
pub fn bake_both(input: &BakeInput<'_>) -> Option<([u32; 2], [Vec<u8>; 2])> {
    let ([w, h], buf) = compose(input, 0)?;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let plain = buf.iter().flat_map(|p| p.map(byte)).collect();
    Some(([w, h], [plain, filter(&buf, w, h)]))
}

/// A picture's size and its pixels.
type Composed = ([u32; 2], Vec<[f32; 4]>);

fn compose(input: &BakeInput<'_>, margin: u32) -> Option<Composed> {
    let [bx, by, bw, bh] = input.borders;
    let [cw, ch] = input.container;
    if bw <= 0.0 || bh <= 0.0 || cw < 1.0 || ch < 1.0 {
        return None;
    }
    let w = cw as u32 + 2 * margin;
    let h = ch as u32 + 2 * margin;
    let (sx, sy) = (cw / bw, ch / bh);
    let m = margin as f32;
    // World (y up) → bake pixels (y down).
    let to_px = |wx: f32, wy: f32| {
        [
            (wx - input.origin[0] - bx) * sx + m,
            (by - (wy - input.origin[1])) * sy + m,
        ]
    };
    let images: Images = bake_textures(input.scene, input.sub)
        .into_par_iter()
        .map(|path| {
            let image = decode(&path);
            (path, image)
        })
        .collect();
    let mut placed = Vec::new();
    for s in baked(input.scene, input.sub) {
        let sp = &s.sprite;
        let image = if s.texture == WHITE_TEXTURE {
            None
        } else {
            let path = input.scene.textures.get(s.texture as usize)?;
            match images.get(path).cloned().flatten() {
                Some(i) => Some(i),
                None => continue,
            }
        };
        let pivot = to_px(sp.pivot[0], sp.pivot[1]);
        let origin = [pivot[0] + sp.offset[0] * sx, pivot[1] + sp.offset[1] * sy];
        let size = [sp.size[0] * sx, sp.size[1] * sy];
        if size[0].abs() < 1e-3 || size[1].abs() < 1e-3 {
            continue;
        }
        let (sin, cos) = sp.rotation.sin_cos();
        // Bounding box of the rotated quad.
        let corners = [
            origin,
            [origin[0] + size[0], origin[1]],
            [origin[0], origin[1] + size[1]],
            [origin[0] + size[0], origin[1] + size[1]],
        ];
        let mut bbox = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for c in corners {
            let (dx, dy) = (c[0] - pivot[0], c[1] - pivot[1]);
            let x = dx * cos - dy * sin + pivot[0];
            let y = dx * sin + dy * cos + pivot[1];
            bbox[0] = bbox[0].min(x.floor() as i32);
            bbox[1] = bbox[1].min(y.floor() as i32);
            bbox[2] = bbox[2].max(x.ceil() as i32);
            bbox[3] = bbox[3].max(y.ceil() as i32);
        }
        bbox[0] = bbox[0].max(0);
        bbox[1] = bbox[1].max(0);
        bbox[2] = bbox[2].min(w as i32);
        bbox[3] = bbox[3].min(h as i32);
        if bbox[0] >= bbox[2] || bbox[1] >= bbox[3] {
            continue;
        }
        placed.push(Placed {
            image,
            color: sp.color,
            bbox,
            origin,
            size,
            pivot,
            cos,
            sin,
            src: sp.src,
        });
    }
    // Composite back to front ("over", straight alpha), rows in parallel.
    let mut buf = vec![[0.0f32; 4]; (w * h) as usize];
    buf.par_chunks_mut(w as usize)
        .enumerate()
        .for_each(|(y, row)| {
            let y = y as i32;
            let py = y as f32 + 0.5;
            for p in placed.iter().filter(|p| p.bbox[1] <= y && y < p.bbox[3]) {
                for x in p.bbox[0]..p.bbox[2] {
                    let Some(c) = p.at(x as f32 + 0.5, py) else {
                        continue;
                    };
                    let d = &mut row[x as usize];
                    let a = c[3] + d[3] * (1.0 - c[3]);
                    if a > 0.0 {
                        for k in 0..3 {
                            d[k] = (c[k] * c[3] + d[k] * d[3] * (1.0 - c[3])) / a;
                        }
                    }
                    d[3] = a;
                }
            }
        });
    Some(([w, h], buf))
}

/// §7.2: e = Sobel magnitude of the red channel; rgb = tint + e, alpha =
/// texel alpha.
fn filter(buf: &[[f32; 4]], w: u32, h: u32) -> Vec<u8> {
    let (w, h) = (w as i64, h as i64);
    let red = |x: i64, y: i64| {
        let x = x.clamp(0, w - 1);
        let y = y.clamp(0, h - 1);
        buf[(y * w + x) as usize][0]
    };
    let mut out = vec![0u8; (w * h * 4) as usize];
    out.par_chunks_mut((w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            let y = y as i64;
            for x in 0..w {
                let gx = -red(x - 1, y - 1) + red(x + 1, y - 1) - 2.0 * red(x - 1, y)
                    + 2.0 * red(x + 1, y)
                    - red(x - 1, y + 1)
                    + red(x + 1, y + 1);
                let gy = -red(x - 1, y - 1) - 2.0 * red(x, y - 1) - red(x + 1, y - 1)
                    + red(x - 1, y + 1)
                    + 2.0 * red(x, y + 1)
                    + red(x + 1, y + 1);
                let e = (gx * gx + gy * gy).sqrt();
                let a = buf[(y * w + x) as usize][3];
                let i = (x * 4) as usize;
                for k in 0..3 {
                    row[i + k] = ((TINT[k] + e).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                row[i + 3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_adds_edges_to_the_tint() {
        // A 3 × 3 image: left column red 1, rest 0, all opaque.
        let mut buf = vec![[0.0, 0.0, 0.0, 1.0]; 9];
        for y in 0..3 {
            buf[y * 3] = [1.0, 0.0, 0.0, 1.0];
        }
        let out = filter(&buf, 3, 3);
        // Centre pixel: gx = −(1 + 2 + 1) = −4 → e = 4 → saturated.
        assert_eq!(&out[16..20], &[255, 255, 255, 255]);
        // Right column: gx = 0 - (0) … the left neighbour is 0 → e = 0.
        assert_eq!(&out[20..23], &[23, 38, 33]);
    }

    #[test]
    fn a_bake_reads_its_textures_in_index_order() {
        let sprite = |texture: u32, body: f32, light: f32| SceneSprite {
            texture,
            sprite: abyssal_render::world::WorldSprite {
                pivot: [0.0; 2],
                offset: [0.0; 2],
                size: [1.0; 2],
                rotation: 0.0,
                light,
                src: [0.0; 4],
                color: [1.0; 4],
                body,
                pad: [0.0, 1.0, 0.0],
            },
        };
        let mut scene = WorldScene {
            textures: (0..6)
                .map(|i| Arc::from(Path::new(&format!("t{i}.png"))))
                .collect(),
            ..WorldScene::default()
        };
        scene.lists.front = vec![sprite(4, 0.0, 0.0), sprite(WHITE_TEXTURE, 0.0, 0.0)];
        scene.lists.back = vec![
            sprite(2, 0.0, 0.0),
            sprite(4, 0.0, 0.0),
            sprite(1, 1.0, 0.0),
        ];
        scene.lists.walls = vec![sprite(0, 0.0, 0.0), sprite(3, 0.0, 1.0)];
        // A piece of the outpost beside it.
        let mut outpost = sprite(5, 0.0, 0.0);
        outpost.sprite.pad[1] = 2.0;
        scene.lists.walls.push(outpost);
        let names: Vec<String> = bake_textures(&scene, 0)
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        // Moving bodies (1) and light sprites (3) are not baked.
        assert_eq!(names, ["t0.png", "t2.png", "t4.png"]);
        assert_eq!(bake_textures(&scene, 1).len(), 1);
    }

    /// Reported from play 2026-12-23: the margin round the submarine showed
    /// a piece of the outpost it was docked to.
    #[test]
    fn only_the_monitors_own_submarine_is_baked() {
        let wall = |x: f32, tag: f32| SceneSprite {
            texture: WHITE_TEXTURE,
            sprite: abyssal_render::world::WorldSprite {
                pivot: [x, 0.0],
                offset: [0.0; 2],
                size: [20.0; 2],
                rotation: 0.0,
                light: 0.0,
                src: [0.0; 4],
                color: [1.0; 4],
                body: 0.0,
                pad: [0.0, tag, 0.0],
            },
        };
        let mut scene = WorldScene::default();
        scene.lists.walls = vec![wall(0.0, 1.0), wall(150.0, 2.0)];
        let baked_at = |sub: usize| {
            let input = BakeInput {
                scene: &scene,
                sub,
                origin: [0.0; 2],
                borders: [0.0, 0.0, 100.0, 100.0],
                container: [100.0; 2],
            };
            let ([w, _], rgba) = bake(&input).expect("baked");
            let y = MARGIN + 10;
            [10, 160].map(|x| rgba[((y * w + MARGIN + x) * 4 + 3) as usize] > 0)
        };
        assert_eq!(baked_at(0), [true, false]);
        assert_eq!(baked_at(1), [false, true]);
    }
}
