// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Light, shadows and line of sight on the GPU (`docs/specs/
//! world-rendering.md` §4, §5, §6) with hand-made textures: the soft rim,
//! light through a broken wall, glow sprites, the sight overlay and the
//! light map scale. Needs a Vulkan GPU, so ignored by default:
//! `cargo test -p abyssal-render --test lighting_gpu -- --ignored`.
//! Debug builds run with the validation layers.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_render::world::characters::{
    CharacterSprite, ClipShape, FRAME_TEXTURE_BASE, SpriteMode,
};
use abyssal_render::world::{
    BodyTransform, Camera, CasterTags, Casters, CharacterFrame, DoorShadow, HighlightFrame,
    HullView, HullWater, LightFrame, LosView, Occluder, ParticleLists, SceneSprite, SubTags,
    TextureOptions, WHITE_TEXTURE, WorldFrame, WorldLight, WorldScene, WorldSprite,
    render_offscreen, render_offscreen_sequence,
};
use abyssal_render::{GpuContext, TextureLoader};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (400, 400);

/// Files of the test, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("abyssal-lighting-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    /// An 8×8 texture; `texel` gives the colour of a column.
    fn texture(&self, name: &str, texel: impl Fn(u32) -> [u8; 4]) -> Arc<Path> {
        let path = self.0.join(format!("{name}.png"));
        let texels: Vec<u8> = (0..64).flat_map(|i| texel(i % 8)).collect();
        let kind = image::ExtendedColorType::Rgba8;
        image::save_buffer(&path, &texels, 8, 8, kind).expect("png");
        Arc::from(path.as_path())
    }

    fn white(&self) -> Arc<Path> {
        self.texture("white", |_| [255; 4])
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sprite([x0, y0, x1, y1]: [f32; 4], color: [f32; 4]) -> WorldSprite {
    WorldSprite {
        pivot: [x0, y1],
        offset: [0.0; 2],
        size: [x1 - x0, y1 - y0],
        rotation: 0.0,
        light: 0.0,
        src: [0.0, 0.0, 8.0, 8.0],
        color,
        body: 0.0,
        pad: [0.0; 3],
    }
}

/// White over the whole view.
fn everything() -> SceneSprite {
    SceneSprite {
        texture: WHITE_TEXTURE,
        sprite: sprite([-300.0, -300.0, 300.0, 300.0], [1.0; 4]),
    }
}

fn lamp(position: [f32; 2], range: f32, level: f32) -> WorldLight {
    WorldLight {
        position,
        range,
        color: [level, level, level, 1.0],
        texture: 0,
        cast_shadows: true,
        behind_subs: false,
        anim: Default::default(),
        origin: WorldLight::CENTRED,
        rotation: 0.0,
    }
}

fn wall(x0: f32, y0: f32, x1: f32, y1: f32) -> Occluder {
    Occluder {
        corners: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
    }
}

fn casters(occluders: Vec<Occluder>) -> Arc<Casters> {
    Arc::new(Casters {
        occluders,
        ..Casters::default()
    })
}

/// A white scene in the dark, one world unit per pixel.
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
        lighting: true,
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

/// Pixels of a rendered frame by world position.
struct Image(Vec<u8>);

impl Image {
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let px = (x + SIZE.0 as f32 / 2.0) as usize;
        let py = (SIZE.1 as f32 / 2.0 - y) as usize;
        let i = (py * SIZE.0 as usize + px) * 4;
        [self.0[i], self.0[i + 1], self.0[i + 2], self.0[i + 3]]
    }

    fn close(&self, x: f32, y: f32, want: f32, what: &str) {
        let got = f32::from(self.at(x, y)[0]) / 255.0;
        assert!(
            (got - want).abs() < 0.03,
            "{what} at ({x}, {y}): {got:.3}, not {want:.3}"
        );
    }
}

fn draw(gpu: &GpuContext, frame: &WorldFrame) -> Image {
    let options = TextureOptions {
        loader: TextureLoader::uncompressed(),
        ..TextureOptions::default()
    };
    Image(render_offscreen(gpu, FORMAT, options, frame, SIZE).expect("render"))
}

/// Shapes of lights are kept while nothing moves, and not computed for lights
/// that nobody sees. Whatever happens in between, each frame looks as if it
/// were the first one.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn kept_shadows_look_like_new_ones() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("kept");
    let door = DoorShadow {
        rect: [20.0, 60.0, 12.0, 120.0],
        horizontal: false,
        open: 0.0,
        los: None,
        shadow_scale: [1.0; 2],
        mirrored: false,
        window: None,
    };
    let walls = |x: f32| Casters {
        occluders: vec![
            wall(x, -60.0, x + 14.0, -20.0),
            wall(-20.0, 70.0, 60.0, 84.0),
            wall(-120.0, -90.0, -106.0, 30.0),
        ],
        door_shadows: vec![door],
        subs: CasterTags {
            occluders: vec![1, 1, 2],
            door_shadows: vec![1],
            los_segments: vec![],
        },
        ..Casters::default()
    };
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![
            lamp([-40.0, 0.0], 220.0, 0.15),
            lamp([80.0, -30.0], 180.0, 0.1),
        ],
        casters: Arc::new(walls(-60.0)),
        subs: SubTags {
            lights: vec![1, 2],
            hulls: vec![],
        },
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let mut frame = frame(scene);
    frame.sub_offsets = vec![[0.0; 2]; 2];
    frame.door_open = vec![0.0];
    frame.light_power = vec![1.0; 2];
    let flash = lamp([-20.0, 40.0], 200.0, 0.12);
    let cone = WorldLight {
        origin: [0.0, 0.5],
        rotation: 0.7,
        ..lamp([70.0, 10.0], 160.0, 0.1)
    };
    frame.dynamic_lights = vec![flash];
    let mut frames = vec![("at first", frame.clone())];
    let mut next = |what: &'static str, change: &dyn Fn(&mut WorldFrame)| {
        let mut f = frames.last().expect("one").1.clone();
        change(&mut f);
        frames.push((what, f));
    };
    next("nothing moves", &|_| {});
    next("another colour", &|f| {
        f.dynamic_lights[0].color[1] = 0.02;
    });
    next("it moves", &|f| f.dynamic_lights[0].position[0] += 45.0);
    next("a cone joins", &|f| f.dynamic_lights.insert(0, cone));
    next("a lamp goes out, the door opens", &|f| {
        f.light_power[0] = 0.0;
        f.door_open[0] = 1.0;
    });
    next("the lamp goes on again", &|f| f.light_power[0] = 1.0);
    next("a submarine moves", &|f| f.sub_offsets[0] = [24.0, -9.0]);
    next("the cone is dark, the other submarine moves", &|f| {
        f.dynamic_lights[0].color = [0.0, 0.0, 0.0, 1.0];
        f.sub_offsets[1] = [-13.0, 21.0];
    });
    next("the cone is back", &|f| f.dynamic_lights[0] = cone);
    next("the camera is far away, the door closes", &|f| {
        f.camera.position = [9000.0, 0.0];
        f.door_open[0] = 0.0;
    });
    next("the camera is back", &|f| f.camera.position = [0.0; 2]);
    next("a wall has broken", &|f| {
        f.light.casters = Some(Arc::new(walls(10.0)));
    });
    next("no light in hands", &|f| f.dynamic_lights.clear());
    next("and one again", &|f| f.dynamic_lights.push(flash));
    next("the wall is whole", &|f| f.light.casters = None);

    let options = || TextureOptions {
        loader: TextureLoader::uncompressed(),
        ..TextureOptions::default()
    };
    let all: Vec<&WorldFrame> = frames.iter().map(|(_, f)| f).collect();
    let kept = render_offscreen_sequence(&gpu, FORMAT, options(), &all, SIZE).expect("render");
    for ((what, frame), kept) in frames.iter().zip(&kept) {
        let new = draw(&gpu, frame);
        let wrong = new.0.iter().zip(kept).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{what}");
    }
    // The steps do change the picture: the test looks at something.
    let changes = kept.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes >= 13, "{changes}");
}

/// §4.4: 25 units into a wall the light falls linearly to nothing.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn light_fades_linearly_into_a_wall() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("rim");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![lamp([-50.0, 0.0], 400.0, 0.4)],
        casters: casters(vec![wall(50.0, -500.0, 150.0, 500.0)]),
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let image = draw(&gpu, &frame(scene));
    // 2 × light × scene.
    image.close(0.0, 0.0, 0.8, "in the open");
    image.close(56.0, 0.0, 0.8 * (1.0 - 6.5 / 25.0), "a quarter in");
    image.close(62.0, 0.0, 0.4, "half-way");
    image.close(68.0, 0.0, 0.8 * (1.0 - 18.5 / 25.0), "three quarters in");
    image.close(80.0, 0.0, 0.0, "behind the rim");
}

/// The parts of a dead Thalamus get darker one by one
/// (`level-ruins-wrecks.md` §5.5): a shade belongs to an entry of the table
/// of offsets.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_shade_darkens_only_its_own_things() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let mut scene = WorldScene::default();
    let part = |x: f32, tag: f32| {
        let mut s = sprite([x, -20.0, x + 40.0, 20.0], [1.0; 4]);
        s.pad[1] = tag;
        SceneSprite {
            texture: WHITE_TEXTURE,
            sprite: s,
        }
    };
    scene.lists.front = vec![part(-100.0, 0.0), part(-20.0, 1.0), part(60.0, 2.0)];
    let mut f = frame(scene);
    f.lighting = false;
    f.sub_offsets = vec![[0.0; 2]; 2];
    f.sub_shades = vec![0.0, 0.6];
    let image = draw(&gpu, &f);
    image.close(-80.0, 0.0, 1.0, "of no submarine");
    image.close(0.0, 0.0, 1.0, "alive");
    image.close(80.0, 0.0, 0.4, "dead");
    assert_eq!(image.at(80.0, 0.0)[3], 255, "the alpha stays");
}

/// §4.4: the shadow of a corner follows the straight line from the light.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_corner_shadow_is_not_wider_than_the_corner() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("corner");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![lamp([-150.0, 0.0], 400.0, 0.4)],
        casters: casters(vec![wall(-100.0, -300.0, -90.0, 0.0)]),
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let image = draw(&gpu, &frame(scene));
    // The line through the corner is y = 0.
    image.close(150.0, 10.0, 0.8, "just above the shadow line");
    image.close(150.0, -40.0, 0.0, "in the shadow");
}

/// §4.7: replacing the casters (a section broke) lets light and sight pass.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_hole_lets_light_and_sight_through() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("hole");
    let whole = Casters {
        occluders: vec![wall(0.0, -500.0, 40.0, 500.0)],
        los_segments: vec![[20.0, -500.0, 20.0, 500.0]],
        ..Casters::default()
    };
    let holed = Casters {
        occluders: vec![wall(0.0, -500.0, 40.0, -50.0), wall(0.0, 50.0, 40.0, 500.0)],
        los_segments: vec![[20.0, -500.0, 20.0, -50.0], [20.0, 50.0, 20.0, 500.0]],
        ..Casters::default()
    };
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![lamp([-100.0, 0.0], 400.0, 0.4)],
        casters: Arc::new(whole),
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    f.los = Some(LosView {
        eye: [-100.0, 0.0],
        color: [0.0, 0.0, 0.0, 1.0],
        alpha: 1.0,
        vision: None,
    });
    let image = draw(&gpu, &f);
    image.close(-50.0, 0.0, 0.8, "before the wall");
    image.close(120.0, 0.0, 0.0, "behind the wall");
    f.light.casters = Some(Arc::new(holed));
    let image = draw(&gpu, &f);
    image.close(120.0, 0.0, 0.8, "behind the hole");
    image.close(120.0, 170.0, 0.0, "behind the rest");
}

/// `light-component.md` §9.1, §9.3–§9.4: a light without alpha still shows
/// its glow sprite, and a new colour takes effect at once.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn glow_sprites_and_colours_follow_the_light() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("glow");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![WorldLight {
            color: [0.4, 0.4, 0.4, 0.0],
            range: 10.0,
            cast_shadows: false,
            ..lamp([0.0, 0.0], 10.0, 0.4)
        }],
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    // An own alpha of 1: the light's is ignored.
    let mut glow = sprite([-60.0, -60.0, 60.0, 60.0], [1.0, 1.0, 1.0, 1.0]);
    glow.light = -1.0;
    scene.lists.light_sprites = vec![SceneSprite {
        texture: 0,
        sprite: glow,
    }];
    let mut f = frame(scene);
    draw(&gpu, &f).close(30.0, 30.0, 0.8, "a glow of a light without alpha");
    f.light.colors = vec![[0.1, 0.4, 0.4, 0.0]];
    draw(&gpu, &f).close(30.0, 30.0, 0.2, "recoloured");
    // Without power it is off.
    f.light_power = vec![0.0];
    draw(&gpu, &f).close(30.0, 30.0, 0.0, "without power");
    // A per-frame glow sprite adds to the light map the same way.
    f.light.sprites = vec![SceneSprite {
        texture: 0,
        sprite: sprite([-60.0, -60.0, 60.0, 60.0], [0.3, 0.3, 0.3, 1.0]),
    }];
    draw(&gpu, &f).close(30.0, 30.0, 0.6, "a per-frame glow");
}

/// §9.4: on the item only the alpha follows the power.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_dim_glow_on_the_item_keeps_its_colour() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("item-glow");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![lamp([0.0, 0.0], 0.0, 0.8)],
        ..WorldScene::default()
    };
    let mut glow = sprite([-60.0, -60.0, 60.0, 60.0], [1.0, 1.0, 1.0, -1.0]);
    glow.light = 1.0;
    scene.lists.front = vec![SceneSprite {
        texture: 0,
        sprite: glow,
    }];
    let mut f = frame(scene);
    f.lighting = false;
    f.light_power = vec![0.5];
    draw(&gpu, &f).close(0.0, 0.0, 0.4, "0.8 × alpha 0.5");
}

/// §5.2, §5.4: the overlay's strength and obstructed vision.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn the_sight_overlay_fades_and_obstructed_vision_hides() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("los");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        casters: Arc::new(Casters {
            los_segments: vec![[0.0, -500.0, 0.0, 500.0]],
            ..Casters::default()
        }),
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    f.lighting = false;
    let look = LosView {
        eye: [-100.0, 0.0],
        color: [0.0, 0.0, 0.0, 1.0],
        alpha: 0.5,
        vision: None,
    };
    f.los = Some(look);
    let image = draw(&gpu, &f);
    image.close(-50.0, 0.0, 1.0, "visible");
    image.close(50.0, 0.0, 0.5, "half hidden");
    f.los = Some(LosView {
        alpha: 1.0,
        vision: Some(SceneSprite {
            texture: 0,
            sprite: sprite([-150.0, -50.0, 150.0, 50.0], [1.0; 4]),
        }),
        ..look
    });
    let image = draw(&gpu, &f);
    image.close(-50.0, 0.0, 1.0, "in the visible area");
    image.close(-50.0, 100.0, 0.0, "outside it");
    image.close(50.0, 0.0, 0.0, "in it, behind the wall");
}

/// `item-sprites.md` §17.3–§17.5: the highlight map stays opaque, so a
/// pixel deep inside adds light blue × (1 − k) in full.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn the_focus_glow_has_its_full_strength() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("highlight");
    let mut scene = WorldScene::default();
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    let part = |color: [f32; 4]| CharacterSprite {
        texture: FRAME_TEXTURE_BASE,
        mask: None,
        depth: 0.0,
        sprite: sprite([-60.0, -60.0, 60.0, 60.0], color),
    };
    f.characters.textures = vec![dir.white()];
    f.characters.highlight = Some(HighlightFrame {
        silhouettes: vec![part([0.6, 0.6, 0.6, 1.0])],
        blurred: vec![part([0.0, 0.0, 0.0, 0.5])],
        raster: None,
    });
    draw(&gpu, &f).close(0.0, 0.0, 0.6, "2 × 0.6 × (1 − 0.5)");
}

/// `character-rendering.md` §7: glow sprites of limbs cover each other in a
/// map of their own instead of adding up; the sum is added to the light.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn limb_glows_cover_each_other() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("limbs");
    let mut scene = WorldScene::default();
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    let glow = |rect: [f32; 4], level: f32| CharacterSprite {
        texture: FRAME_TEXTURE_BASE,
        mask: None,
        depth: 0.0,
        sprite: sprite(rect, [level, level, level, 1.0]),
    };
    f.characters.textures = vec![dir.white()];
    f.characters.limb_lights.sprites = vec![
        glow([-60.0, -60.0, 60.0, 60.0], 0.4),
        glow([-20.0, -20.0, 20.0, 20.0], 0.1),
    ];
    let image = draw(&gpu, &f);
    image.close(40.0, 40.0, 0.8, "the back glow");
    image.close(0.0, 0.0, 0.2, "covered by the front one");
    image.close(100.0, 0.0, 0.0, "beside them");
}

/// `character-rendering.md` §5.6: a worn sprite shows only where the suit
/// over it is opaque, two texels around, also when the suit is turned.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_suit_cuts_what_is_worn_under_it() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("clip");
    let mut f = frame(WorldScene::default());
    f.lighting = false;
    // The suit is opaque in its left part: columns 0 to 5 of 8.
    let suit = dir.texture("suit", |x| [255, 255, 255, if x < 6 { 255 } else { 0 }]);
    f.characters.textures = vec![dir.white(), suit];
    let mut shown = |rotation: f32| {
        // Suit and shirt share the limb's position; the suit is 160 wide,
        // the shirt 240.
        let shape = ClipShape {
            offset: [-80.0, -80.0],
            size: [160.0, 160.0],
            src: [0.0, 0.0, 8.0, 8.0],
            rotation,
        };
        f.characters.grids.clear();
        let at = shape.store(&mut f.characters.grids);
        let mut shirt = sprite([0.0, 0.0, 240.0, 240.0], [1.0; 4]);
        shirt.pivot = [0.0, 0.0];
        shirt.offset = [-120.0, -120.0];
        shirt.pad = [0.0, SpriteMode::Clip.value(), at as f32];
        f.characters.front = vec![CharacterSprite {
            texture: FRAME_TEXTURE_BASE,
            mask: Some(FRAME_TEXTURE_BASE + 1),
            depth: 0.0,
            sprite: shirt,
        }];
        draw(&gpu, &f)
    };
    let image = shown(0.0);
    image.close(-20.0, 0.0, 1.0, "under the suit");
    image.close(-100.0, 0.0, 0.0, "outside the suit");
    image.close(15.0, 0.0, 0.0, "in the margin");
    image.close(60.0, 0.0, 0.0, "under its transparent part");
    // A quarter turn clockwise: the opaque part is on top.
    let image = shown(std::f32::consts::FRAC_PI_2);
    image.close(0.0, 20.0, 1.0, "top");
    image.close(0.0, -60.0, 0.0, "bottom");
}

/// `character-rendering.md` §5.4: the mask of a husk's head tints it and
/// takes away what its alpha does not cover.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_husk_mask_cuts_the_head() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("husk");
    let mut f = frame(WorldScene::default());
    f.lighting = false;
    let mask = dir.texture("mask", |x| [0, 0, 0, if x < 4 { 255 } else { 0 }]);
    f.characters.textures = vec![dir.white(), mask];
    let mut shown = |mode: SpriteMode| {
        let mut head = sprite([0.0, 0.0, 160.0, 160.0], [1.0; 4]);
        head.pivot = [0.0, 0.0];
        head.offset = [-80.0, -80.0];
        head.pad = [0.0, mode.value(), 0.0];
        f.characters.front = vec![CharacterSprite {
            texture: FRAME_TEXTURE_BASE,
            mask: Some(FRAME_TEXTURE_BASE + 1),
            depth: 0.0,
            sprite: head,
        }];
        draw(&gpu, &f)
    };
    let image = shown(SpriteMode::TintCut);
    image.close(-40.0, 0.0, 1.0, "covered by the mask");
    image.close(40.0, 0.0, 0.0, "cut off");
    shown(SpriteMode::TintMask).close(40.0, 0.0, 1.0, "a tint mask cuts nothing");
}

/// §6.4: a full room has no surface band under its ceiling. A tunnel room
/// that exists only in this frame is filled and drawn like the others.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn full_rooms_have_no_band_and_tunnels_are_rooms() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let mut scene = WorldScene {
        hulls: vec![HullView {
            rect: [-100.0, 100.0, 200.0, 200.0],
            surface: 100.0,
            ambient: [0.0; 4],
        }],
        ..WorldScene::default()
    };
    scene.lists.back = vec![everything()];
    let mut f = frame(scene);
    f.lighting = false;
    let water = |surface: f32| HullWater {
        surface,
        waves: vec![0.0; 8],
    };
    f.hull_water = vec![water(100.0)];
    // The tint of open water: half the water colour.
    let tint = |k: f32| 1.0 - k * (1.0 - 95.0 / 255.0);
    let image = draw(&gpu, &f);
    image.close(0.0, 95.0, tint(0.5), "under the ceiling");
    image.close(0.0, 0.0, tint(0.5), "in the middle");
    // Half full: the band is tinted from 0 at the surface to 0.9 below.
    f.hull_water = vec![water(0.0)];
    let image = draw(&gpu, &f);
    image.close(0.0, 50.0, 1.0, "air");
    assert!(image.at(0.0, -1.0)[0] > image.at(0.0, -6.0)[0], "the band");
    // The tunnel beside it is dry: air instead of the sea's tint.
    let room = HullView {
        rect: [110.0, 50.0, 60.0, 60.0],
        surface: -10.0,
        ambient: [0.0; 4],
    };
    image.close(140.0, 20.0, tint(0.5), "open water before docking");
    f.light.tunnels = vec![(
        room,
        HullWater {
            surface: -10.0,
            waves: Vec::new(),
        },
    )];
    draw(&gpu, &f).close(140.0, 20.0, 1.0, "air in the tunnel");
}

/// §4.5: a smaller light map gives the same light, only coarser.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn the_light_map_scale_keeps_the_light() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("scale");
    let mut scene = WorldScene {
        textures: vec![dir.white()],
        lights: vec![lamp([-50.0, 0.0], 400.0, 0.4)],
        casters: casters(vec![wall(50.0, -500.0, 150.0, 500.0)]),
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    f.light.map_scale = 0.5;
    let image = draw(&gpu, &f);
    image.close(0.0, 0.0, 0.8, "in the open");
    image.close(62.0, 0.0, 0.4, "half-way into the wall");
    image.close(90.0, 0.0, 0.0, "in the wall");
}

/// `doors.md` §22: a half open leaf keeps its fixed end; a mirrored one
/// slides the other way.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_mirrored_leaf_slides_the_other_way() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("leaf");
    let half = |mirrored: bool| {
        let mut leaf = sprite([-80.0, -20.0, 80.0, 20.0], [1.0; 4]);
        leaf.body = 1.0;
        if mirrored {
            leaf.src = [8.0, 0.0, -8.0, 8.0];
        }
        let mut scene = WorldScene {
            textures: vec![dir.white()],
            ..WorldScene::default()
        };
        scene.lists.front = vec![SceneSprite {
            texture: 0,
            sprite: leaf,
        }];
        let mut f = frame(scene);
        f.lighting = false;
        f.bodies = vec![BodyTransform {
            crop: 0.5,
            crop_axis: 2.0,
            ..BodyTransform::default()
        }];
        draw(&gpu, &f)
    };
    let plain = half(false);
    plain.close(-40.0, 0.0, 1.0, "the left half stays");
    plain.close(40.0, 0.0, 0.0, "the right half is open");
    let mirrored = half(true);
    mirrored.close(-40.0, 0.0, 0.0, "the left half is open");
    mirrored.close(40.0, 0.0, 1.0, "the right half stays");
}

/// `world-rendering.md` §4.5 step 3: the glow of a creature behind the
/// submarine lights the open water, adds up, and never reaches a room.
#[test]
#[ignore = "needs a Vulkan GPU"]
fn creature_light_stays_behind_the_hull() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = Dir::new("creatures");
    let mut scene = WorldScene {
        hulls: vec![HullView {
            rect: [-100.0, 50.0, 100.0, 100.0],
            surface: -50.0,
            ambient: [0.0; 4],
        }],
        ..WorldScene::default()
    };
    scene.lists.front = vec![everything()];
    let mut f = frame(scene);
    let glow = CharacterSprite {
        texture: FRAME_TEXTURE_BASE,
        mask: None,
        depth: 0.0,
        sprite: sprite([-80.0, -40.0, 80.0, 40.0], [0.4, 0.4, 0.4, 0.5]),
    };
    f.characters.textures = vec![dir.white()];
    f.characters.background_lights.sprites = vec![glow, glow];
    let image = draw(&gpu, &f);
    image.close(40.0, 0.0, 0.8, "2 × (0.2 + 0.2) in open water");
    image.close(-40.0, 0.0, 0.0, "in the room");
}
