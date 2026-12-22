// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level on the GPU (`docs/specs/level-rendering.md` §4, §7, §8) with
//! hand-made one-colour textures: which layer ends up on top, edge
//! brightness, the damage overlay, fading, the barrier strips and the
//! camera rotation. Needs a Vulkan GPU, so ignored by default:
//! `cargo test -p abyssal-render --test level_gpu -- --ignored`.
//! Debug builds run with the validation layers.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_render::level::{
    ExtraWallMesh, LevelBarriers, LevelFrame, LevelScene, LevelVertex, LevelWall, StaticBatch,
    WallTextures,
};
use abyssal_render::world::characters::{CharacterSprite, FRAME_TEXTURE_BASE};
use abyssal_render::world::{
    Camera, CharacterFrame, LevelLayer, LevelObjectRun, ParticleLists, SceneSprite, TextureOptions,
    WorldFrame, WorldScene, WorldSprite, render_offscreen,
};
use abyssal_render::{GpuContext, TextureLoader};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (200, 200);

/// Files of the test, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("abyssal-level-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    /// An 8×8 texture of one colour.
    fn texture(&self, name: &str, rgb: [u8; 3]) -> Arc<Path> {
        self.sized(name, rgb, 8)
    }

    /// A texture of one colour, 8 texels high.
    fn sized(&self, name: &str, rgb: [u8; 3], width: u32) -> Arc<Path> {
        let path = self.0.join(format!("{name}.png"));
        let texel = [rgb[0], rgb[1], rgb[2], 255];
        let texels: Vec<u8> = std::iter::repeat_n(texel, width as usize * 8)
            .flatten()
            .collect();
        let kind = image::ExtendedColorType::Rgba8;
        image::save_buffer(&path, &texels, width, 8, kind).expect("png");
        Arc::from(path.as_path())
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Two triangles over x0…x1, y0…y1.
fn quad([x0, y0, x1, y1]: [f32; 4]) -> Vec<LevelVertex> {
    [[x0, y1], [x1, y1], [x0, y0], [x0, y0], [x1, y1], [x1, y0]]
        .map(|position| LevelVertex {
            position,
            uv: [position[0] / 8.0, position[1] / 8.0],
            color: [1.0; 4],
        })
        .to_vec()
}

fn sprite([x0, y0, x1, y1]: [f32; 4]) -> WorldSprite {
    WorldSprite {
        pivot: [x0, y1],
        offset: [0.0; 2],
        size: [x1 - x0, y1 - y0],
        rotation: 0.0,
        light: 0.0,
        src: [0.0, 0.0, 8.0, 8.0],
        color: [1.0; 4],
        body: 0.0,
        pad: [0.0; 3],
    }
}

fn frame(level: Option<LevelFrame>) -> WorldFrame {
    WorldFrame {
        scene: Arc::new(WorldScene {
            generation: 1,
            ambient: [1.0; 4],
            background: [0.0, 0.0, 0.0, 1.0],
            ..WorldScene::default()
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
        level,
        water: Default::default(),
        light: Default::default(),
    }
}

fn level(scene: LevelScene, walls: Vec<LevelWall>) -> LevelFrame {
    LevelFrame {
        scene: Arc::new(scene),
        offset: [0.0; 2],
        walls,
        pieces: None,
        ambient: [0.5, 0.25, 0.0, 1.0],
        light_ambient: [1.0; 4],
        aberration: 0.0,
    }
}

struct Image(Vec<u8>);

impl Image {
    fn draw(gpu: &GpuContext, frame: &WorldFrame) -> Self {
        let options = TextureOptions {
            loader: TextureLoader::uncompressed(),
            ..TextureOptions::default()
        };
        Self(render_offscreen(gpu, FORMAT, options, frame, SIZE).expect("render"))
    }

    /// The pixel at a point relative to the centre, Y up.
    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let (px, py) = ((100 + x) as usize, (100 - y) as usize);
        let i = (py * SIZE.0 as usize + px) * 4;
        [self.0[i], self.0[i + 1], self.0[i + 2]]
    }
}

/// What the outdoor water quad leaves of an unlit colour: half way to its
/// product with the water colour (`world-rendering.md` §6.3).
fn through_water(c: [f32; 3]) -> [f32; 3] {
    let water = [95.0 / 255.0, 102.0 / 255.0, 114.0 / 255.0];
    let k = 127.0 / 255.0;
    std::array::from_fn(|i| c[i] * (1.0 - k + k * water[i]))
}

#[track_caller]
fn assert_near(got: [u8; 3], want: [f32; 3], what: &str) {
    for i in 0..3 {
        assert!(
            (f32::from(got[i]) - want[i]).abs() <= 3.0,
            "{what}: {got:?}, expected {want:?}"
        );
    }
}

const RED: [u8; 3] = [200, 0, 0];
const GREEN: [u8; 3] = [0, 200, 0];
const BLUE: [u8; 3] = [0, 0, 200];
const GREY: [u8; 3] = [200, 200, 200];

const WHOLE: LevelWall = LevelWall {
    position: [0.0; 2],
    angle: 0.0,
    visible: true,
    alpha: 1.0,
    damage: 0.0,
};

/// Backdrop, back object, water layer, background particle, wall, mid
/// object and front object, each covering 20 units less than the previous
/// one: every step shows the later layer on top.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn layers_are_stacked_in_the_original_order() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("layers");
    let colours: [[u8; 3]; 7] = [
        RED,
        GREEN,
        BLUE,
        GREY,
        [200, 200, 0],
        [0, 200, 200],
        [200, 0, 200],
    ];
    let t: Vec<Arc<Path>> = colours
        .iter()
        .enumerate()
        .map(|(i, c)| dir.texture(&i.to_string(), *c))
        .collect();
    // Layer i covers x from −90 + 20 i to the right edge.
    let area = |i: usize| [-90.0 + 20.0 * i as f32, -50.0, 90.0, 50.0];
    let scene = LevelScene::build(
        1,
        vec![Arc::clone(&t[4])],
        &[StaticBatch {
            wall_texture: Some(0),
            edge_texture: Some(0),
            wall: quad(area(4)),
            ..StaticBatch::default()
        }],
        &[],
        &WallTextures::default(),
        None,
    );
    let mut f = frame(Some(level(scene, Vec::new())));
    f.scene = Arc::new(WorldScene {
        textures: t.clone(),
        ..(*f.scene).clone()
    });
    let list = |i: usize| {
        vec![SceneSprite {
            texture: i as u32,
            sprite: sprite(area(i)),
        }]
    };
    f.particles.backdrop = list(0);
    f.particles.water_layers = list(2);
    f.particles.level_background = list(3);
    f.characters.textures = vec![Arc::clone(&t[1]), Arc::clone(&t[5]), Arc::clone(&t[6])];
    for (layer, texture, i) in [
        (LevelLayer::Back, 0, 1),
        (LevelLayer::Mid, 1, 5),
        (LevelLayer::Front, 2, 6),
    ] {
        f.characters.level_objects[layer as usize] = vec![LevelObjectRun {
            meshes: Vec::new(),
            sprites: vec![CharacterSprite {
                texture: FRAME_TEXTURE_BASE + texture,
                mask: None,
                depth: 0.0,
                sprite: sprite(area(i)),
            }],
        }];
    }
    let image = Image::draw(&gpu, &f);
    for (i, c) in colours.iter().enumerate() {
        assert_near(
            image.at(-80 + 20 * i as i32, 0),
            through_water(c.map(f32::from)),
            &format!("layer {i}"),
        );
    }
}

/// Destructible walls lie behind the static ones, edges are darker, the
/// overlay follows the damage and a fading wall darkens by its alpha
/// squared.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn walls_use_their_materials() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("walls");
    let textures = vec![
        dir.texture("wall", GREY),
        dir.texture("destructible", GREEN),
        dir.texture("destroyed", BLUE),
    ];
    let scene = LevelScene::build(
        1,
        textures,
        &[StaticBatch {
            wall_texture: Some(0),
            edge_texture: Some(0),
            fill: Vec::new(),
            wall: quad([-90.0, -90.0, -50.0, 90.0]),
            edge: quad([-50.0, -90.0, -10.0, 90.0]),
        }],
        &[ExtraWallMesh {
            wall: 0,
            destructible: true,
            // Body-local; reaches under the static wall.
            triangles: quad([-90.0, -10.0, 40.0, 10.0]),
            edge: quad([40.0, -10.0, 80.0, 10.0]),
        }],
        &WallTextures {
            wall: Some(0),
            edge: Some(0),
            destructible_wall: Some(1),
            destructible_edge: Some(1),
            destroyed: Some(2),
        },
        None,
    );
    let scene = Arc::new(scene);
    let draw = |wall: LevelWall| {
        let mut l = level(LevelScene::default(), vec![wall]);
        l.scene = Arc::clone(&scene);
        Image::draw(&gpu, &frame(Some(l)))
    };
    let whole = draw(WHOLE);
    assert_near(whole.at(-70, 0), through_water([200.0; 3]), "static wall");
    assert_near(whole.at(-30, 0), through_water([160.0; 3]), "static edge");
    assert_near(
        whole.at(10, 0),
        through_water([0.0, 200.0, 0.0]),
        "destructible wall",
    );
    assert_near(
        whole.at(60, 0),
        through_water([0.0, 160.0, 0.0]),
        "destructible edge",
    );
    // Half damaged: the overlay at alpha 0.6, its colour × 0.6 as well.
    let hurt = draw(LevelWall {
        damage: 0.5,
        ..WHOLE
    });
    assert_near(
        hurt.at(10, 0),
        through_water([0.0, 200.0 * 0.4, 200.0 * 0.6 * 0.6]),
        "half damaged",
    );
    let fading = draw(LevelWall {
        alpha: 0.5,
        ..WHOLE
    });
    assert_near(
        fading.at(10, 0),
        through_water([0.0, 200.0 * 0.25, 0.0]),
        "fading",
    );
    let gone = draw(LevelWall {
        visible: false,
        ..WHOLE
    });
    assert_eq!(gone.at(10, 0), [0, 0, 0], "destroyed");
    // Turned a quarter and moved: the wall's long side points down.
    let turned = draw(LevelWall {
        position: [0.0, -40.0],
        angle: -std::f32::consts::FRAC_PI_2,
        ..WHOLE
    });
    assert_near(
        turned.at(0, -60),
        through_water([0.0, 200.0, 0.0]),
        "turned wall",
    );
    assert_eq!(turned.at(40, 0), [0, 0, 0], "nothing where it was");
}

/// The barrier strips: black beyond the level's end, the edge texture in
/// the ambient colour along it, over the lit image (not multiplied by the
/// light map); `WallColor` with lighting off.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn barriers_are_tinted_by_the_ambient_and_not_lit() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("barriers");
    let scene = LevelScene::build(
        1,
        // The strip is four texture widths long.
        vec![dir.sized("edge", GREY, 256)],
        &[],
        &[],
        &WallTextures::default(),
        Some(LevelBarriers {
            texture: 0,
            // The strip (8 high) spans y −4…4, the black starts at 60.
            height: 0.0,
            sea_floor_top: -100_000.0,
            bottom: -100_000.0,
            outward: 4.0,
            color: [1.0, 0.0, 0.0, 1.0],
        }),
    );
    let mut f = frame(Some(level(scene, Vec::new())));
    let mut world = (*f.scene).clone();
    world.background = [0.0, 0.0, 1.0, 1.0];
    f.scene = Arc::new(world);
    f.lighting = true;
    let lit = Image::draw(&gpu, &f);
    assert_near(lit.at(0, 0), [100.0, 50.0, 0.0], "strip");
    assert_near(lit.at(0, 80), [0.0; 3], "black");
    assert!(lit.at(0, -50)[2] > 150, "the water below shows");
    f.lighting = false;
    let unlit = Image::draw(&gpu, &f);
    assert_near(unlit.at(0, 0), [200.0, 0.0, 0.0], "strip, lighting off");
}

/// The level turns with the camera like every other world layer.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn the_camera_rotation_turns_level_and_sprites_alike() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("rotation");
    let wall = dir.texture("wall", GREY);
    let scene = LevelScene::build(
        1,
        vec![Arc::clone(&wall)],
        &[StaticBatch {
            wall_texture: Some(0),
            edge_texture: Some(0),
            wall: quad([20.0, -10.0, 80.0, 10.0]),
            ..StaticBatch::default()
        }],
        &[],
        &WallTextures::default(),
        None,
    );
    let mut f = frame(Some(level(scene, Vec::new())));
    let mut world = (*f.scene).clone();
    world.textures = vec![dir.texture("sprite", RED)];
    world.lists.back = vec![SceneSprite {
        texture: 0,
        sprite: sprite([-80.0, -10.0, -20.0, 10.0]),
    }];
    f.scene = Arc::new(world);
    f.camera.rotation = std::f32::consts::FRAC_PI_2;
    let image = Image::draw(&gpu, &f);
    // Clockwise: right goes down, left goes up.
    assert_near(image.at(0, -50), through_water([200.0; 3]), "wall");
    assert_near(image.at(0, 50), through_water([200.0, 0.0, 0.0]), "sprite");
    assert_eq!(image.at(50, 0), [0, 0, 0]);
}

/// Leaving out what the camera cannot see (`scene_list.rs`) changes no
/// pixel: the same scene once with sprites that may be left out, once
/// with sprites that a body at rest holds and that are always drawn.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn leaving_out_unseen_sprites_changes_no_pixel() {
    use abyssal_render::world::{BodyTransform, WHITE_TEXTURE, render_offscreen_sequence};
    let gpu = GpuContext::headless().expect("a graphics card");
    let mut seed = 7_u32;
    let mut random = move |a: f32, b: f32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        a + (b - a) * (seed >> 8) as f32 / (1_u32 << 24) as f32
    };
    let mut list = |n: usize| -> Vec<SceneSprite> {
        (0..n)
            .map(|_| SceneSprite {
                texture: WHITE_TEXTURE,
                sprite: WorldSprite {
                    pivot: [random(-3000.0, 3000.0), random(-2000.0, 2000.0)],
                    offset: [random(-90.0, 20.0), random(-90.0, 20.0)],
                    size: [random(5.0, 200.0), random(5.0, 200.0)],
                    rotation: random(-3.2, 3.2),
                    light: 0.0,
                    src: [0.0, 0.0, 1.0, 1.0],
                    color: [
                        random(0.0, 1.0),
                        random(0.0, 1.0),
                        random(0.0, 1.0),
                        random(0.2, 1.0),
                    ],
                    body: 0.0,
                    pad: [0.0, random(0.0, 3.0).floor(), 0.0],
                },
            })
            .collect()
    };
    let mut scene = WorldScene::clone(&frame(None).scene);
    scene.lists.back_structures = list(500);
    scene.lists.back = list(1500);
    scene.lists.back_depths = (0..1500).map(|k| 0.9 - k as f32 * 1e-4).collect();
    scene.lists.front = list(400);
    scene.lists.front_depths = (0..400).map(|k| 0.4 - k as f32 * 1e-4).collect();
    let mut held = scene.clone();
    for l in [
        &mut held.lists.back_structures,
        &mut held.lists.back,
        &mut held.lists.front,
    ] {
        for s in l {
            s.sprite.body = 1.0;
        }
    }
    let shots = |scene: WorldScene| -> Vec<WorldFrame> {
        let scene = Arc::new(scene);
        (0..24)
            .map(|k| {
                let k = k as f32;
                WorldFrame {
                    scene: Arc::clone(&scene),
                    camera: Camera {
                        position: [k * 60.0 - 700.0, k * 25.0 - 300.0],
                        zoom: 0.4 + k * 0.07,
                        rotation: if k > 18.0 { 0.03 * k } else { 0.0 },
                    },
                    bodies: vec![BodyTransform::default()],
                    sub_offsets: vec![[k * 3.0, 0.0], [0.0, -k * 40.0]],
                    ..frame(None)
                }
            })
            .collect()
    };
    let draw = |frames: &[WorldFrame]| {
        let frames: Vec<&WorldFrame> = frames.iter().collect();
        render_offscreen_sequence(&gpu, FORMAT, TextureOptions::default(), &frames, (640, 360))
            .expect("images")
    };
    let (seen, all) = (draw(&shots(scene)), draw(&shots(held)));
    for (k, (a, b)) in seen.iter().zip(&all).enumerate() {
        assert!(a == b, "picture {k} differs");
        let colours: std::collections::BTreeSet<_> = a.as_chunks::<4>().0.iter().collect();
        assert!(colours.len() > 20, "picture {k} shows next to nothing");
    }
}
