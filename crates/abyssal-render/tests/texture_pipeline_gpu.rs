// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Screenshot comparison of the texture pipeline (`docs/adr/0023-texture-pipeline.md`
//! §6) on a hand-made scene: the lazy, streamed pipeline draws exactly what
//! the reference pipeline (everything at once, RGBA8) draws, and BC7 stays
//! close to it. Needs a Vulkan GPU, so ignored by default:
//! `cargo test -p abyssal-render --test texture_pipeline_gpu -- --ignored`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_render::world::{
    Camera, CharacterFrame, HullView, ImageDiff, ParticleLists, SceneSprite, TextureOptions,
    WorldFrame, WorldLight, WorldScene, WorldSprite, render_offscreen, render_offscreen_sequence,
};
use abyssal_render::{Bc7Cache, GpuContext, TextureLoader};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const SIZE: (u32, u32) = (320, 240);

/// A fresh folder per test (tests run in parallel in one process).
fn temp_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "abyssal-pipeline-gpu-{}-{test}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A texture with detail, soft and hard alpha edges and coloured
/// transparent texels (they show through linear filtering).
fn write_texture(dir: &Path, name: &str, (w, h): (u32, u32), seed: u32) -> Arc<Path> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = x.wrapping_mul(31 + seed) ^ y.wrapping_mul(17 + 3 * seed);
            let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            let a = match edge {
                0 => 0,
                1..=3 => 80 * edge as u8 + 15,
                _ => 255,
            };
            rgba.extend_from_slice(&[
                (x * 255 / w) as u8,
                (v % 256) as u8,
                ((y * 255 / h) as u8).wrapping_add((seed as u8).wrapping_mul(40)),
                a,
            ]);
        }
    }
    let path = dir.join(name);
    image::save_buffer(&path, &rgba, w, h, image::ExtendedColorType::Rgba8).expect("png");
    Arc::from(path.as_path())
}

fn sprite(
    texture: u32,
    pivot: [f32; 2],
    size: [f32; 2],
    src: [f32; 4],
    rotation: f32,
) -> SceneSprite {
    SceneSprite {
        texture,
        sprite: WorldSprite {
            pivot,
            offset: [-size[0] / 2.0, -size[1] / 2.0],
            size,
            rotation,
            light: 0.0,
            src,
            color: [1.0, 0.9, 0.8, 1.0],
            body: 0.0,
            pad: [0.0; 3],
        },
    }
}

/// Textures 0–2 are drawn by the static lists, 3 by the light, 4–5 only by
/// particles (loaded on first use), 6 by nothing (prefetch only).
fn scene_and_frame(dir: &Path) -> WorldFrame {
    let textures = vec![
        write_texture(dir, "a.png", (64, 64), 1),
        write_texture(dir, "b.png", (128, 32), 2),
        write_texture(dir, "odd.png", (30, 22), 3),
        write_texture(dir, "light.png", (64, 64), 4),
        write_texture(dir, "p1.png", (32, 32), 5),
        write_texture(dir, "p2.png", (16, 48), 6),
        write_texture(dir, "unused.png", (16, 16), 7),
    ];
    let mut scene = WorldScene {
        generation: 1,
        textures,
        ambient: [0.6, 0.6, 0.6, 1.0],
        background: [0.05, 0.1, 0.2, 1.0],
        ..WorldScene::default()
    };
    scene.lists.back = vec![
        sprite(0, [-60.0, 20.0], [90.0, 90.0], [0.0, 0.0, 64.0, 64.0], 0.0),
        sprite(1, [30.0, 30.0], [150.0, 40.0], [8.0, 4.0, 100.0, 24.0], 0.3),
        sprite(
            0,
            [40.0, -40.0],
            [50.0, 70.0],
            [16.0, 16.0, -32.0, 40.0],
            0.0,
        ),
    ];
    scene.lists.front = vec![
        sprite(2, [0.0, 0.0], [70.0, 50.0], [0.0, 0.0, 30.0, 22.0], -0.5),
        sprite(
            1,
            [-30.0, -60.0],
            [120.0, 30.0],
            [0.0, 0.0, 128.0, 32.0],
            0.0,
        ),
    ];
    scene.hulls = vec![HullView {
        rect: [-150.0, 110.0, 300.0, 220.0],
        surface: -60.0,
        ambient: [0.3, 0.3, 0.4, 0.5],
    }];
    scene.lights = vec![WorldLight {
        position: [10.0, 10.0],
        range: 120.0,
        color: [1.0, 0.8, 0.6, 1.0],
        texture: 3,
        cast_shadows: false,
        behind_subs: false,
        anim: Default::default(),
        origin: WorldLight::CENTRED,
        rotation: 0.0,
    }];
    let particles = ParticleLists {
        air_alpha: vec![
            sprite(4, [-20.0, 50.0], [30.0, 30.0], [0.0, 0.0, 32.0, 32.0], 0.8),
            sprite(5, [60.0, 0.0], [20.0, 60.0], [0.0, 0.0, 16.0, 48.0], 0.0),
        ],
        ..ParticleLists::default()
    };
    WorldFrame {
        scene: Arc::new(scene),
        camera: Camera {
            position: [0.0, 0.0],
            zoom: 1.0,
            rotation: 0.0,
        },
        lighting: true,
        chromatic_aberration: false,
        brightness: Vec::new(),
        light_power: Vec::new(),
        bodies: Vec::new(),
        los: None,
        hull_water: Vec::new(),
        door_open: Vec::new(),
        wall_damage: Vec::new(),
        particles,
        characters: CharacterFrame::default(),
        dynamic_lights: Vec::new(),
        screen: Default::default(),
        gap_glows: Vec::new(),
        halos: Vec::new(),
        electrical_arcs: Vec::new(),
        debug_lines: Vec::new(),
        sub_offsets: Vec::new(),
        sub_shades: Vec::new(),
        level: None,
        water: Default::default(),
        light: Default::default(),
    }
}

#[test]
#[ignore = "needs a Vulkan GPU"]
fn lazy_streamed_pipeline_draws_the_reference_image_and_bc7_stays_close() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = temp_dir("reference");
    let frame = scene_and_frame(&dir);
    let draw = |options| render_offscreen(&gpu, FORMAT, options, &frame, SIZE).expect("render");
    let reference = draw(TextureOptions::reference());
    // The test must see something: many distinct colours.
    let mut colours: Vec<&[u8; 4]> = reference.as_chunks::<4>().0.iter().collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 500, "{} colours", colours.len());

    for (lazy, prefetch, chunk) in [(true, true, 2), (true, false, 1), (false, false, 3)] {
        let options = TextureOptions {
            loader: TextureLoader::uncompressed(),
            lazy,
            prefetch,
            chunk,
        };
        let diff = ImageDiff::of(&reference, &draw(options));
        assert!(diff.identical(), "lazy {lazy}, chunk {chunk}: {diff}");
    }

    if gpu.supports_bc() {
        let cache = dir.join("cache");
        for path in &frame.scene.textures {
            Bc7Cache::new(cache.clone())
                .encode_file(path)
                .expect("encode");
        }
        let options = TextureOptions {
            loader: TextureLoader::new(&gpu, true, Some(cache)),
            ..TextureOptions::default()
        };
        let diff = ImageDiff::of(&reference, &draw(options));
        assert!(!diff.identical(), "BC7 was not used");
        assert!(diff.psnr >= 38.0, "BC7: {diff}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A later round draws its own textures: the render thread keeps one world
/// renderer across rounds, and every round's scene has generation 1. Scene
/// B uses the same texture indices as scene A with different files; drawn
/// after A by the same renderer it must look exactly like B drawn by a fresh
/// renderer (it used to show A's textures).
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_second_scene_with_the_same_generation_draws_its_own_textures() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = temp_dir("two-scenes");
    let first = scene_and_frame(&dir);
    let second_dir = dir.join("second");
    std::fs::create_dir_all(&second_dir).expect("dir");
    let mut scene_b = (*first.scene).clone();
    for (i, path) in scene_b.textures.iter_mut().enumerate() {
        let (w, h) = image::image_dimensions(&**path).expect("size");
        let name = format!("b{i}.png");
        *path = write_texture(&second_dir, &name, (w, h), 20 + i as u32);
    }
    assert_eq!(scene_b.generation, first.scene.generation);
    let second = WorldFrame {
        scene: Arc::new(scene_b),
        ..first.clone()
    };
    for (lazy, prefetch) in [(true, true), (false, false)] {
        let options = || TextureOptions {
            loader: TextureLoader::uncompressed(),
            lazy,
            prefetch,
            chunk: 2,
        };
        let images = render_offscreen_sequence(&gpu, FORMAT, options(), &[&first, &second], SIZE)
            .expect("render");
        let fresh_a = render_offscreen(&gpu, FORMAT, options(), &first, SIZE).expect("render");
        let fresh_b = render_offscreen(&gpu, FORMAT, options(), &second, SIZE).expect("render");
        assert!(
            !ImageDiff::of(&fresh_a, &fresh_b).identical(),
            "the two scenes must look different"
        );
        let diff = ImageDiff::of(&fresh_a, &images[0]);
        assert!(diff.identical(), "first scene, lazy {lazy}: {diff}");
        let diff = ImageDiff::of(&fresh_b, &images[1]);
        assert!(diff.identical(), "second scene, lazy {lazy}: {diff}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
