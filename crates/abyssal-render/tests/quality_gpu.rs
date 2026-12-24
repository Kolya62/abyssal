// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The optional image quality on the GPU
//! (`docs/adr/0026-anti-aliasing-and-mipmaps.md`): anti-aliasing, a larger
//! world image, mipmaps. Needs a Vulkan GPU, so ignored by default:
//! `cargo test -p abyssal-render --test quality_gpu -- --ignored`.

use std::sync::Arc;

use abyssal_render::world::{
    AntiAliasing, Camera, Casters, CharacterFrame, HullView, ImageQuality, LightFrame, LosView,
    ParticleLists, Pull, SceneSprite, TextureOptions, WHITE_TEXTURE, WorldFrame, WorldScene,
    WorldSprite, render_offscreen, render_offscreen_as,
};
use abyssal_render::{GpuContext, TextureLoader};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (400, 400);

/// An unlit scene, one world unit per pixel.
fn frame(scene: WorldScene) -> WorldFrame {
    WorldFrame {
        scene: Arc::new(WorldScene {
            generation: 1,
            ambient: [0.0, 0.0, 0.0, 1.0],
            background: [0.0, 0.0, 0.0, 1.0],
            ..scene
        }),
        camera: Camera {
            position: [0.0, 0.0],
            zoom: 1.0,
            rotation: 0.0,
        },
        lighting: false,
        chromatic_aberration: false,
        brightness: Vec::new(),
        light_power: Vec::new(),
        bodies: Vec::new(),
        los: None,
        hull_water: Vec::new(),
        door_open: Vec::new(),
        wall_damage: Vec::new(),
        particles: ParticleLists::default(),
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
        light: LightFrame::default(),
    }
}

fn options(mipmaps: bool) -> TextureOptions {
    TextureOptions {
        loader: TextureLoader::uncompressed().with_mipmaps(mipmaps),
        ..TextureOptions::default()
    }
}

/// Brightness of every pixel.
fn draw(gpu: &GpuContext, frame: &WorldFrame, quality: ImageQuality, mipmaps: bool) -> Vec<u8> {
    let images = render_offscreen_as(gpu, FORMAT, options(mipmaps), quality, &[frame], SIZE);
    let image = images.expect("render").pop().expect("image");
    image.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
}

fn sprite(size: f32, rotation: f32, texels: f32) -> WorldSprite {
    WorldSprite {
        pivot: [0.0, 0.0],
        offset: [-size / 2.0; 2],
        size: [size; 2],
        rotation,
        light: 0.0,
        src: [0.0, 0.0, texels, texels],
        color: [1.0; 4],
        body: 0.0,
        pad: [0.0; 3],
    }
}

/// A turned white square: hard stairs without help, grey steps with it; the
/// inside, the outside and the square's area stay.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn edges_are_smoothed() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let mut scene = WorldScene::default();
    scene.lists.front.push(SceneSprite {
        texture: WHITE_TEXTURE,
        sprite: sprite(200.0, 0.3, 1.0),
    });
    let frame = frame(scene);
    let plain = render_offscreen(&gpu, FORMAT, options(false), &frame, SIZE).expect("render");
    let off = draw(&gpu, &frame, ImageQuality::default(), false);
    let same = plain.as_chunks::<4>().0.iter().map(|p| p[0]);
    assert!(off.iter().copied().eq(same), "off is the image as before");
    let greys = |i: &[u8]| i.iter().filter(|v| (16..240).contains(*v)).count();
    let area = |i: &[u8]| i.iter().map(|&v| f64::from(v) / 255.0).sum::<f64>();
    assert!(greys(&off) < 20, "{}", greys(&off));
    assert!((area(&off) - 40_000.0).abs() < 400.0, "{}", area(&off));
    for (what, anti_aliasing, supersampling) in [
        ("fxaa", AntiAliasing::Fxaa, 1.0),
        ("smaa", AntiAliasing::Smaa, 1.0),
        ("x1.5", AntiAliasing::Off, 1.5),
        ("x2", AntiAliasing::Off, 2.0),
        ("smaa x2", AntiAliasing::Smaa, 2.0),
    ] {
        let quality = ImageQuality {
            anti_aliasing,
            supersampling,
        };
        let image = draw(&gpu, &frame, quality, false);
        assert!(greys(&image) > 300, "{what}: {} grey", greys(&image));
        let change = (area(&image) - area(&off)).abs();
        assert!(change < 250.0, "{what}: the area changed by {change}");
        let at = |x: usize, y: usize| image[y * 400 + x];
        assert_eq!((at(200, 200), at(5, 5)), (255, 0), "{what}");
        eprintln!("{what}: {} grey pixels", greys(&image));
    }
}

/// Sight, rooms and water stay in their places when the world image is
/// larger (they once shifted: every shader has to know the scale).
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_larger_world_image_shows_the_same() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let mut scene = WorldScene {
        hulls: vec![
            HullView {
                rect: [-150.0, 120.0, 180.0, 200.0],
                surface: -80.0,
                ambient: [1.0; 4],
            },
            HullView {
                rect: [40.0, 120.0, 120.0, 200.0],
                surface: 30.0,
                ambient: [1.0; 4],
            },
        ],
        casters: Arc::new(Casters {
            los_segments: vec![[35.0, -80.0, 35.0, 0.0], [-150.0, 125.0, 160.0, 125.0]],
            ..Casters::default()
        }),
        ..WorldScene::default()
    };
    scene.lists.back.push(SceneSprite {
        texture: WHITE_TEXTURE,
        sprite: sprite(280.0, 0.2, 1.0),
    });
    let mut frame = frame(scene);
    frame.camera.position = [30.0, 10.0];
    frame.camera.zoom = 1.2;
    frame.los = Some(LosView {
        eye: [-60.0, -30.0],
        color: [0.0, 0.0, 0.0, 1.0],
        alpha: 1.0,
        vision: None,
    });
    let off = draw(&gpu, &frame, ImageQuality::default(), false);
    // The scene has all of it: hidden, wet and dry places.
    let kinds = |low, high| off.iter().filter(|v| (low..=high).contains(*v)).count();
    assert!(kinds(0, 8) > 5000 && kinds(60, 180) > 2000 && kinds(250, 255) > 5000);
    for supersampling in [1.5, 2.0] {
        let quality = ImageQuality {
            supersampling,
            ..ImageQuality::default()
        };
        let image = draw(&gpu, &frame, quality, false);
        // The mean of every 20 × 20 square.
        for y in (0..400).step_by(20) {
            for x in (0..400).step_by(20) {
                let mean = |i: &[u8]| {
                    let rows = (y..y + 20).flat_map(|r| &i[r * 400 + x..r * 400 + x + 20]);
                    rows.map(|&v| f32::from(v)).sum::<f32>() / 400.0
                };
                let (a, b) = (mean(&off), mean(&image));
                assert!((a - b).abs() < 14.0, "x{supersampling} at {x},{y}: {a} {b}");
            }
        }
    }
}

/// Thin lines drawn at an eighth of their size: without mipmaps they
/// flicker between black and white, with them each pixel is the mean of what it covers.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn distant_details_are_calm() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = std::env::temp_dir().join(format!("abyssal-quality-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("lines.png");
    // White lines of one texel, every third column.
    let texels: Vec<u8> = (0..1024 * 1024)
        .flat_map(|i| {
            let v = if i % 1024 % 3 == 0 { 255 } else { 0 };
            [v, v, v, 255]
        })
        .collect();
    let kind = image::ExtendedColorType::Rgba8;
    image::save_buffer(&path, &texels, 1024, 1024, kind).expect("png");
    let mut scene = WorldScene {
        textures: vec![Arc::from(path.as_path())],
        ..WorldScene::default()
    };
    scene.lists.front.push(SceneSprite {
        texture: 0,
        sprite: sprite(128.0, 0.0, 1024.0),
    });
    let frame = frame(scene);
    let spread = |mipmaps: bool| {
        let image = draw(&gpu, &frame, ImageQuality::default(), mipmaps);
        let row = &image[200 * 400 + 150..200 * 400 + 250];
        (*row.iter().min().unwrap(), *row.iter().max().unwrap())
    };
    let (without, with) = (spread(false), spread(true));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(without.1 - without.0 > 100, "{without:?}");
    // Eight columns hold two or three of the lines.
    assert_eq!(with, (64, 96), "the mean of what each pixel covers");
}

/// A point in the middle of a square makes it smaller or larger; nothing
/// changes out of its reach.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_point_bends_the_picture() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let scene = |size| {
        let mut scene = WorldScene::default();
        scene.lists.front.push(SceneSprite {
            texture: WHITE_TEXTURE,
            sprite: sprite(size, 0.0, 1.0),
        });
        scene
    };
    let width = |image: &[u8]| {
        let row = &image[200 * 400..201 * 400];
        row.iter().filter(|p| **p > 128).count()
    };
    let shot = |size: f32, strength: f32| {
        let mut f = frame(scene(size));
        f.screen.pulls = vec![Pull {
            position: [0.0, 0.0],
            strength,
            radius: 300.0,
        }];
        width(&draw(&gpu, &f, ImageQuality::default(), false))
    };
    let plain = shot(100.0, 0.0);
    assert_eq!(plain, 100);
    let (small, large) = (shot(100.0, 0.5), shot(100.0, -0.5));
    assert!(small < 85 && large > 115, "{small} {large}");
    // The edge of a square of 360 px is 180 px away, the reach is 120.
    assert_eq!(shot(360.0, -0.5), 360);
}
