// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The biome: the level-less view's pick (uniform over the non-end-zone
//! level generation entries, or `--biome`), and the background every view
//! draws: screen-space background sprites and the four world-space water
//! particle layers.
//!
//! Rules: `docs/specs/world-rendering.md` §3.5, ADR 0017;
//! `docs/specs/level-rendering.md` §5 (background sprites), §6 (particle
//! layers).

use abyssal_content::levels::{LevelParams, LevelParamsSet};
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_render::world::{Camera, SceneSprite, WorldSprite};

/// Why no biome could be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownBiome {
    /// The identifier asked for.
    pub requested: String,
    /// Every loaded identifier, sorted.
    pub valid: Vec<String>,
}

/// Picks the entry of the view (§3.5): the requested identifier (any entry,
/// end zone included; letter case ignored), else one candidate uniformly at
/// random through `random(n)` (an index below `n`). `Ok(None)` when no
/// entry is loaded: the view keeps the default colours.
pub fn pick<'a>(
    set: &'a LevelParamsSet,
    requested: Option<&str>,
    random: &mut dyn FnMut(usize) -> usize,
) -> Result<Option<&'a LevelParams>, UnknownBiome> {
    if let Some(name) = requested {
        return match set.get(name) {
            Some(entry) => Ok(Some(entry)),
            None => {
                let mut valid: Vec<String> =
                    set.entries.iter().map(|e| e.identifier.clone()).collect();
                valid.sort();
                Err(UnknownBiome {
                    requested: name.to_owned(),
                    valid,
                })
            }
        };
    }
    let candidates = set.test_mode_candidates();
    if candidates.is_empty() {
        return Ok(None);
    }
    let i = random(candidates.len()).min(candidates.len() - 1);
    Ok(Some(candidates[i]))
}

/// A texture of the scene with the source rectangle to tile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiledTexture {
    /// Index into the scene's textures.
    pub texture: u32,
    /// Source rectangle in texels (x, y, w, h).
    pub source: [f32; 4],
}

/// Registers a sprite's texture with the scene: its texture index and
/// source rectangle (whole texture for a zero size).
pub type RegisterTexture<'a> = dyn FnMut(&SpriteDef) -> Option<(u32, [f32; 4])> + 'a;

/// What the background pass draws for the biome (§3.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    /// `<Background>`.
    pub background: Option<TiledTexture>,
    /// `<BackgroundTop>`.
    pub background_top: Option<TiledTexture>,
    /// `<WaterParticles>`.
    pub particles: Option<TiledTexture>,
    /// `BackgroundTextureColor`, 0–1 straight alpha.
    pub texture_color: [f32; 4],
    /// `WaterParticleColor`, 0–1.
    pub particle_color: [f32; 4],
    /// `WaterParticleScale`.
    pub particle_scale: f32,
    /// `WaterParticleVelocity` (Y up).
    pub particle_velocity: [f32; 2],
    /// Water particle offset (Y down), wrapped at the drawn tile size.
    pub scroll: [f32; 2],
}

fn rgba(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// A colour multiplied by `alpha` (the original's premultiplied tint) as
/// a straight-alpha tint for the NonPremultiplied sprite pipeline.
fn straight(c: [f32; 4], alpha: f32) -> [f32; 4] {
    let a = c[3] * alpha;
    if c[3] <= 0.0 {
        return [0.0; 4];
    }
    [
        (c[0] / c[3]).min(1.0),
        (c[1] / c[3]).min(1.0),
        (c[2] / c[3]).min(1.0),
        a,
    ]
}

/// One run of a tiled axis: screen start, length and source start.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    at: f32,
    len: f32,
    src: f32,
}

/// Splits `[from, to)` into runs of a texture of size `period` whose
/// texel `src0` is at `from` (wrapping).
fn runs(from: f32, to: f32, src0: f32, period: f32) -> Vec<Run> {
    let mut out = Vec::new();
    if period <= 0.0 || to <= from {
        return out;
    }
    let mut at = from;
    let mut src = src0.rem_euclid(period);
    // A wrap every texture size: at most screen / size + 2 runs.
    while at < to && out.len() < 4096 {
        let len = (period - src).min(to - at);
        out.push(Run { at, len, src });
        at += len;
        src = 0.0;
    }
    out
}

impl Backdrop {
    /// The entry's backdrop; `texture` registers a sprite's texture with
    /// the scene (index and source rectangle).
    pub fn new(entry: &LevelParams, texture: &mut RegisterTexture<'_>) -> Self {
        let mut tiled = |s: &Option<SpriteDef>| {
            s.as_ref()
                .and_then(&mut *texture)
                .filter(|(_, src)| src[2] > 0.0 && src[3] > 0.0)
                .map(|(texture, source)| TiledTexture { texture, source })
        };
        Self {
            background: tiled(&entry.background),
            background_top: tiled(&entry.background_top),
            particles: tiled(&entry.water_particles),
            texture_color: rgba(entry.background_texture_color),
            particle_color: rgba(entry.water_particle_color),
            particle_scale: entry.water_particle_scale,
            particle_velocity: entry.water_particle_velocity,
            scroll: [0.0; 2],
        }
    }

    /// Advances the water particle offset by one tick
    /// (`level-rendering.md` §6.2). `velocity` is the level's current water
    /// velocity; `None` = no level: the set's own.
    pub fn tick(&mut self, velocity: Option<[f32; 2]>, dt: f32) {
        let Some(p) = &self.particles else { return };
        let size = [p.source[2], p.source[3]];
        let v = velocity.unwrap_or(self.particle_velocity);
        for (axis, v) in [v[0], -v[1]].into_iter().enumerate() {
            let s = self.scroll[axis] + v * self.particle_scale * dt;
            // The remainder keeps the sign.
            let s = s % (size[axis] * self.particle_scale);
            self.scroll[axis] = if s.is_finite() { s } else { 0.0 };
        }
    }

    /// The background sprites (screen space, converted to world quads
    /// through `camera`) and the water particle layers, each in drawing
    /// order. The view draws in a frame shifted by `drift` from the world
    /// (`viewer.rs` `sub_drift`): parallax and tiles follow the world
    /// position, the quads are placed in the drawn frame.
    pub fn sprites(
        &self,
        camera: &Camera,
        size: (u32, u32),
        drift: [f32; 2],
    ) -> (Vec<SceneSprite>, Vec<SceneSprite>) {
        let world = Camera {
            position: [camera.position[0] + drift[0], camera.position[1] + drift[1]],
            ..*camera
        };
        let (mut background, mut layers) = (Vec::new(), Vec::new());
        self.background_sprites(&world, size, &mut background);
        self.particle_sprites(&world, size, &mut layers);
        for s in background.iter_mut().chain(&mut layers) {
            s.sprite.pivot[0] -= drift[0];
            s.sprite.pivot[1] -= drift[1];
        }
        (background, layers)
    }

    fn background_sprites(&self, camera: &Camera, size: (u32, u32), out: &mut Vec<SceneSprite>) {
        // Without the top sprite nothing is drawn; its height is the tile
        // size of both (`level-rendering.md` §5).
        let Some(top) = &self.background_top else {
            return;
        };
        let tile = top.source[3];
        let (w, h) = (size.0 as f32, size.1 as f32);
        let zoom = camera.zoom.max(f32::EPSILON);
        let b = [camera.position[0] * 0.05, -camera.position[1] * 0.05];
        if b[1] >= tile {
            return;
        }
        let color = straight(self.texture_color, 1.0);
        // Tiles a texture over the rows from..to; `row` is the texture row
        // at `from`. Whole texels: the backdrop moves in 1-texel steps.
        let mut tiled = |t: &TiledTexture, from: f32, to: f32, row: f32| {
            for y in tiled_runs(from, to, row, tile, t.source[3]) {
                for x in tiled_runs(0.0, w, b[0].trunc(), tile, t.source[2]) {
                    out.push(SceneSprite {
                        texture: t.texture,
                        sprite: WorldSprite {
                            // Unturned: the backdrop does not follow the
                            // camera's rotation.
                            pivot: camera.position,
                            offset: [(x.at - w / 2.0) / zoom, (y.at - h / 2.0) / zoom],
                            size: [x.len / zoom, y.len / zoom],
                            rotation: -camera.rotation,
                            light: 0.0,
                            src: [t.source[0] + x.src, t.source[1] + y.src, x.len, y.len],
                            color,
                            body: 0.0,
                            pad: [0.0; 3],
                        },
                    });
                }
            }
        };
        // The top sprite over the first −b.y rows.
        if b[1] < 0.0 {
            tiled(top, 0.0, (-b[1]).min(h), b[1].trunc());
        }
        // Below it, the background sprite for the rest of one tile.
        if -b[1] < h
            && let Some(t) = &self.background
        {
            let from = (-b[1]).max(0.0).trunc();
            let height = (tile - b[1]).ceil().min(tile).trunc();
            tiled(t, from, (from + height).min(h), b[1].max(0.0).trunc());
        }
    }

    fn particle_sprites(&self, camera: &Camera, size: (u32, u32), out: &mut Vec<SceneSprite>) {
        let Some(t) = &self.particles else { return };
        let zoom = camera.zoom;
        if zoom <= 0.05 {
            return;
        }
        let view = [size.0 as f32 / zoom, size.1 as f32 / zoom];
        // View origin with Y down (world y negated).
        let origin = [
            camera.position[0] - view[0] / 2.0,
            -(camera.position[1] + view[1] / 2.0),
        ];
        for i in 0..4 {
            let s = 1.0 - 0.2 * i as f32;
            let alpha = ((zoom * s - 0.05) / (0.1 - 0.05)).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let scale = s * self.particle_scale;
            let tile = [t.source[2] * scale, t.source[3] * scale];
            if tile[0] <= 0.0 || tile[1] <= 0.0 {
                continue;
            }
            let color = straight(self.particle_color, alpha);
            let mut start = [0.0; 2];
            for axis in 0..2 {
                let offset = (self.scroll[axis] - origin[axis]) * s + view[axis] * (1.0 - s) / 2.0
                    - 256.0 * i as f32;
                // Matches original behaviour: wrapped at the tile size
                // without `WaterParticleScale`, so the pattern of a scaled
                // set jumps by a part of a tile when it wraps
                // (`level-rendering.md` §6.1).
                start[axis] = origin[axis] + wrap_negative(offset, t.source[2 + axis] * s);
            }
            let mut y = start[1];
            while y < origin[1] + view[1] {
                let mut x = start[0];
                while x < origin[0] + view[0] {
                    out.push(SceneSprite {
                        texture: t.texture,
                        sprite: WorldSprite {
                            pivot: [x, -y],
                            offset: [0.0; 2],
                            size: tile,
                            rotation: 0.0,
                            light: 0.0,
                            src: t.source,
                            color,
                            body: 0.0,
                            pad: [0.0; 3],
                        },
                    });
                    x += tile[0];
                }
                y += tile[1];
            }
        }
    }
}

/// `v` moved into (−`period`, 0] by whole periods.
fn wrap_negative(v: f32, period: f32) -> f32 {
    let r = v.rem_euclid(period);
    if r > 0.0 { r - period } else { 0.0 }
}

/// The runs of a tiled axis over `[from, to)`: every `tile` the source
/// starts again at `src0`, wrapping at the texture's own size.
fn tiled_runs(from: f32, to: f32, src0: f32, tile: f32, texture: f32) -> Vec<Run> {
    let mut out = Vec::new();
    if tile < 1.0 {
        return out;
    }
    let mut at = from;
    while at < to {
        out.extend(runs(at, (at + tile).min(to), src0, texture));
        at += tile;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::levels::LevelParamsFile;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn set() -> LevelParamsSet {
        let doc = Document::parse(
            r#"<LevelGenerationParameters>
                <A identifier="alpha" biomes="one"/>
                <B identifier="beta" biomes="any"/>
                <C identifier="gamma" biomes="two"/>
                <E identifier="endbasic" biomes="endzone"/>
            </LevelGenerationParameters>"#,
        )
        .unwrap();
        let none = |_: &str| -> Option<PathBuf> { None };
        LevelParamsSet::build(&[LevelParamsFile {
            root: &doc.root,
            priority: 0,
            resolve: &none,
        }])
    }

    #[test]
    fn pick_is_uniform_over_non_end_zone_entries() {
        let set = set();
        let mut counts = abyssal_core::collections::HashMap::default();
        let mut rng = fastrand::Rng::with_seed(7);
        for _ in 0..3000 {
            let e = pick(&set, None, &mut |n| rng.usize(..n)).unwrap().unwrap();
            *counts.entry(e.identifier.clone()).or_insert(0) += 1;
        }
        assert_eq!(counts.len(), 3);
        assert!(!counts.contains_key("endbasic"));
        for (id, n) in counts {
            assert!((900..1100).contains(&n), "{id}: {n}");
        }
        // Each index maps to a different candidate.
        let picked: Vec<String> = (0..3)
            .map(|i| {
                pick(&set, None, &mut |_| i)
                    .unwrap()
                    .unwrap()
                    .identifier
                    .clone()
            })
            .collect();
        assert_eq!(picked.len(), 3);
        assert!(picked[0] != picked[1] && picked[1] != picked[2] && picked[0] != picked[2]);
    }

    #[test]
    fn requested_biome_ignores_case_and_allows_end_zone() {
        let set = set();
        let mut never = |_: usize| -> usize { panic!("no random pick") };
        assert_eq!(
            pick(&set, Some("BETA"), &mut never)
                .unwrap()
                .unwrap()
                .identifier,
            "beta"
        );
        assert_eq!(
            pick(&set, Some("EndBasic"), &mut never)
                .unwrap()
                .unwrap()
                .identifier,
            "endbasic"
        );
        let err = pick(&set, Some("nowhere"), &mut never).unwrap_err();
        assert_eq!(err.requested, "nowhere");
        assert_eq!(err.valid, vec!["alpha", "beta", "endbasic", "gamma"]);
        // Nothing loaded: fallback colours.
        let empty = LevelParamsSet::default();
        assert!(pick(&empty, None, &mut |_| 0).unwrap().is_none());
    }

    #[test]
    fn tiled_runs_wrap() {
        let r = runs(0.0, 1000.0, 300.0, 512.0);
        assert_eq!(
            r[0],
            Run {
                at: 0.0,
                len: 212.0,
                src: 300.0
            }
        );
        assert_eq!(
            r[1],
            Run {
                at: 212.0,
                len: 512.0,
                src: 0.0
            }
        );
        assert_eq!(
            r[2],
            Run {
                at: 724.0,
                len: 276.0,
                src: 0.0
            }
        );
        let r = runs(0.0, 100.0, -50.0, 512.0);
        assert_eq!(r[0].src, 462.0);
    }

    fn backdrop() -> Backdrop {
        let tex = |i: u32| {
            Some(TiledTexture {
                texture: i,
                source: [0.0, 0.0, 1024.0, 1024.0],
            })
        };
        Backdrop {
            background: tex(0),
            background_top: tex(1),
            particles: tex(2),
            texture_color: [0.0, 0.1, 0.15, 1.0],
            particle_color: [1.0; 4],
            particle_scale: 1.0,
            particle_velocity: [0.0, 10.0],
            scroll: [0.0; 2],
        }
    }

    #[test]
    fn background_top_band_and_one_background_height() {
        let b = backdrop();
        let size = (1920, 1080);
        // Camera above the origin: b.y = −0.05 × 4000 = −200: 200 top rows.
        let camera = Camera {
            position: [0.0, 4000.0],
            zoom: 1.0,
            rotation: 0.0,
        };
        let mut out = Vec::new();
        b.background_sprites(&camera, size, &mut out);
        let top: Vec<_> = out.iter().filter(|s| s.texture == 1).collect();
        let bottom: Vec<_> = out.iter().filter(|s| s.texture == 0).collect();
        let top_rows: f32 = top
            .iter()
            .filter(|s| s.sprite.offset[0] == -960.0)
            .map(|s| s.sprite.size[1])
            .sum();
        assert!((top_rows - 200.0).abs() < 1e-3, "{top_rows}");
        // The background covers the rest (one texture height ≥ 880 rows).
        let bottom_rows: f32 = bottom
            .iter()
            .filter(|s| s.sprite.offset[0] == -960.0)
            .map(|s| s.sprite.size[1])
            .sum();
        assert!((bottom_rows - 880.0).abs() < 1e-3, "{bottom_rows}");
        // Camera far below: b.y beyond the texture → nothing.
        let deep = Camera {
            position: [0.0, -30_000.0],
            zoom: 1.0,
            rotation: 0.0,
        };
        let mut out = Vec::new();
        b.background_sprites(&deep, size, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn particle_layers_fade_with_zoom() {
        let b = backdrop();
        let size = (1920, 1080);
        let at = |zoom: f32| {
            b.sprites(
                &Camera {
                    position: [0.0, 0.0],
                    zoom,
                    rotation: 0.0,
                },
                size,
                [0.0; 2],
            )
            .1
        };
        assert!(at(0.05).is_empty());
        // Zoom 0.08: only layers with z·s > 0.05 (s = 1, 0.8; 0.064 > 0.05).
        let layers = at(0.08);
        assert!(!layers.is_empty());
        assert!(layers.iter().all(|s| s.sprite.color[3] <= 0.6 + 1e-4));
        // Zoom 1: every layer at full alpha, tiles cover the view.
        let full = at(1.0);
        assert!(full.iter().all(|s| (s.sprite.color[3] - 1.0).abs() < 1e-6));
        let sizes: std::collections::BTreeSet<u32> =
            full.iter().map(|s| s.sprite.size[0] as u32).collect();
        assert_eq!(
            sizes.into_iter().collect::<Vec<_>>(),
            vec![409, 614, 819, 1024]
        );
    }

    /// The worked examples of `level-rendering.md` §5 (2048² sprites).
    #[test]
    fn background_positions() {
        let mut b = backdrop();
        for t in [&mut b.background, &mut b.background_top] {
            t.as_mut().unwrap().source = [0.0, 0.0, 2048.0, 2048.0];
        }
        // (texture, first screen row, rows, first texture row) of the
        // leftmost column.
        let rows = |b: &Backdrop, y: f32| {
            let camera = Camera {
                position: [0.0, y],
                zoom: 2.0,
                rotation: 0.0,
            };
            let mut out = Vec::new();
            b.background_sprites(&camera, (1920, 1080), &mut out);
            out.iter()
                .filter(|s| s.sprite.offset[0] == -480.0)
                .map(|s| {
                    let v = &s.sprite;
                    let at = (v.offset[1] * 2.0 + 540.0).round() as i32;
                    (s.texture, at, v.src[3] as i32, v.src[1] as i32)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&b, 30_000.0), vec![(1, 0, 1080, 548)]);
        assert_eq!(
            rows(&b, 10_000.0),
            vec![(1, 0, 500, 1548), (0, 500, 580, 0)]
        );
        assert_eq!(rows(&b, -20_000.0), vec![(0, 0, 1048, 1000)]);
        assert!(rows(&b, -45_000.0).is_empty());
        // Whole texels: 19 world units do not move it.
        assert_eq!(rows(&b, -20_019.0), rows(&b, -20_000.0));
        // No top sprite, no background at all.
        b.background_top = None;
        assert!(rows(&b, 10_000.0).is_empty());
    }

    #[test]
    fn offset_wraps_at_the_scaled_tile_and_follows_the_level() {
        let mut b = backdrop();
        b.particle_velocity = [0.0, 25.0];
        b.particle_scale = 2.0;
        // Y flipped: −25 × 2 per second, wrapped at −2048.
        for _ in 0..41 {
            b.tick(None, 1.0);
        }
        assert!((b.scroll[1] + 2.0).abs() < 1e-3, "{:?}", b.scroll);
        assert_eq!(b.scroll[0], 0.0);
        b.scroll = [0.0; 2];
        b.tick(Some([-3.0, 1.0]), 1.0);
        assert_eq!(b.scroll, [-6.0, -2.0]);
    }

    /// `level-rendering.md` §6.1: with scale 1 the wrap is invisible, with
    /// scale 2 the pattern jumps by half a tile.
    #[test]
    fn scaled_layers_jump_when_they_wrap() {
        let mut b = backdrop();
        let phase = |b: &Backdrop, x: f32| {
            let camera = Camera {
                position: [x, 0.0],
                zoom: 1.0,
                rotation: 0.0,
            };
            let (_, layers) = b.sprites(&camera, (1000, 800), [0.0; 2]);
            // Where the first layer's tiles lie in the world.
            layers[0].sprite.pivot[0].rem_euclid(layers[0].sprite.size[0])
        };
        // The offset −origin.x wraps when the view's left edge crosses a
        // multiple of 1024.
        assert_eq!(phase(&b, 1520.0), phase(&b, 1530.0));
        b.particle_scale = 2.0;
        assert_eq!((phase(&b, 1530.0) - phase(&b, 1520.0)).abs(), 1024.0);
    }

    #[test]
    fn wrapping_into_the_negative_period() {
        assert_eq!(wrap_negative(0.0, 10.0), 0.0);
        assert_eq!(wrap_negative(3.0, 10.0), -7.0);
        assert_eq!(wrap_negative(-13.0, 10.0), -3.0);
        assert_eq!(wrap_negative(20.0, 10.0), 0.0);
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

    /// Every entry the random pick can choose loads with its colours and
    /// textures; the vanilla table of `world-rendering.md` §3.5 holds.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn every_vanilla_biome_entry_loads() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
        let vanilla: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| p.is_core && p.origin == abyssal_content::PackageOrigin::Vanilla)
            .cloned()
            .collect();
        assert_eq!(vanilla.len(), 1);
        let resolver = CaseInsensitiveResolver::new();
        let reports = abyssal_content::load_package_files(
            &vanilla,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let set = abyssal_content::levels::build_from_reports(
            &vanilla,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        let candidates = set.test_mode_candidates();
        assert_eq!(candidates.len(), 34);
        for e in &candidates {
            assert!(!e.is_end_zone());
            // Vanilla never uses the defaults (§3.5).
            assert_ne!(
                e.ambient,
                abyssal_content::levels::DEFAULT_AMBIENT,
                "{}",
                e.identifier
            );
            let particles = e.water_particles.as_ref().expect("water particles");
            assert!(particles.texture.is_some(), "{}", e.identifier);
            for s in [&e.background, &e.background_top].into_iter().flatten() {
                assert!(s.texture.is_some(), "{}: {}", e.identifier, s.texture_raw);
            }
            // A backdrop builds with every texture resolved.
            let mut next = 0u32;
            let backdrop = Backdrop::new(e, &mut |s| {
                let path = s.texture.as_ref()?;
                let (w, h) = image::image_dimensions(path.as_ref()).ok()?;
                next += 1;
                Some((next, [0.0, 0.0, w as f32, h as f32]))
            });
            assert!(backdrop.particles.is_some(), "{}", e.identifier);
            assert_eq!(backdrop.background.is_some(), e.background.is_some());
        }
        let get = |id: &str| set.get(id).unwrap_or_else(|| panic!("{id}"));
        let cold = get("coldcavernsbasic");
        assert_eq!(cold.ambient, [4, 6, 8, 255]);
        assert_eq!(cold.background_color, [0, 0, 5, 255]);
        assert_eq!(cold.background_texture_color, [0, 25, 40, 255]);
        assert!(cold.background.is_some() && cold.background_top.is_some());
        let wastes = get("wastesbasic");
        assert_eq!(wastes.ambient, [32, 8, 0, 255]);
        assert_eq!(wastes.water_particle_scale, 2.0);
        assert_eq!(wastes.water_particle_velocity, [0.0, 25.0]);
        assert_eq!(get("ridgebasic").ambient, [4, 16, 4, 255]);
        assert_eq!(
            get("plateaubasic").background_texture_color,
            [60, 60, 0, 255]
        );
        assert!(get("endlocationbasic").is_end_zone());
        // `level-rendering.md` §2.2: every set has the destructible wall
        // textures; only the final outpost level flashes.
        for e in &set.entries {
            for s in [
                &e.destructible_wall,
                &e.destructible_wall_edge,
                &e.wall_destroyed,
            ] {
                let s = s.as_ref().unwrap_or_else(|| panic!("{}", e.identifier));
                assert!(s.texture.is_some(), "{}: {}", e.identifier, s.texture_raw);
            }
            assert_eq!(
                e.flash_interval[1] > 0.0,
                e.identifier == "endlocationoutpost",
                "{}",
                e.identifier
            );
        }
        let end = get("endlocationoutpost");
        assert_eq!(end.flash_interval, [10.0, 60.0]);
        assert_eq!(end.flash_color, [102, 102, 255, 255]);
        assert!(end.flash_sound.is_some());
    }
}
