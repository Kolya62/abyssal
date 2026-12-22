// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Levels of the install through the real renderer, on a GPU without a
//! window: ice that falls to pieces (`level-generation.md` §24.2,
//! `level-rendering.md` §7.3) and the time a frame of a crowded level takes.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! level_scene -- --ignored --nocapture`; `ABYSSAL_SHOTS=<folder>` with
//! `ABYSSAL_SHOTS_GPU=1` writes pictures.

#![allow(clippy::print_stderr)]

use abyssal_render::world::{WorldRenderer, render_offscreen_sequence};
use abyssal_world::flow::JobContext;
use abyssal_world::level::Level;
use abyssal_world::round::{BuiltRound, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

use super::super::background_creatures::BackCreatures;
use super::super::level::LevelView;
use super::super::level_objects::LevelObjectViews;
use super::install_tests::setup;
use super::*;
use abyssal_platform::GameInstall;

const SIZE: (u32, u32) = (1920, 1080);

/// A campaign round on the way through a biome.
pub(super) fn round_in(content: &Content, settings: &Settings, biome: &str) -> BuiltRound {
    let rc = crate::play::flow::round_content(content, settings);
    let new = NewCampaignSetup {
        sub: find_sub(&content.install_root, Path::new("Humpback")).expect("sub"),
        save_path: std::env::temp_dir().join("never written.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut session = GameSession::new_campaign(new, &rc, 1).expect("session");
    let map = &mut session.map;
    let there = |c: &abyssal_world::map::Connection| {
        c.level
            .as_ref()
            .is_some_and(|l| l.biome.eq_ignore_ascii_case(biome))
    };
    let index = map.connections.iter().position(there).expect("the biome");
    let [a, b] = map.connections[index].locations;
    map.current_location = Some(a);
    map.selected_location = Some(b);
    map.selected_connection = Some(index);
    session.first_round = false;
    start_campaign_round(&rc, session, &JobContext::detached()).expect("round")
}

/// Everything of a level the view draws, without the characters.
pub(super) struct Stage {
    pub(super) loaded: Loaded,
    pub(super) level: LevelView,
    objects: LevelObjectViews,
    pub(super) creatures: BackCreatures,
    pub(super) generated: Arc<Level>,
    views: CharacterViews,
    offsets: Vec<[f32; 2]>,
    pub(super) drift: [f32; 2],
}

impl Stage {
    pub(super) fn new(content: &Content, setup: &ViewSetup, round: BuiltRound) -> Self {
        let level = round.level.level.clone().expect("a level");
        let biome = content.levels.get(&level.params.identifier);
        let mut loaded = load_scene(
            content,
            &round.records,
            round.sim,
            round.info.main_sub,
            round.info.crew.clone(),
            biome,
            Some(&level),
            setup,
        )
        .expect("scene");
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let mut views = CharacterViews::new(Box::new(move |raw| {
            resolver.resolve(&root.join(raw)).map(|r| r.path)
        }));
        let tint = biome.map_or([255; 4], |b| b.background_texture_color);
        let light_texture = loaded.light_texture;
        let light_files = std::mem::take(&mut loaded.light_files);
        let objects = LevelObjectViews::new(
            &level,
            Arc::clone(&content.level_objects),
            tint,
            &content.particles,
            &mut |s| Some(views.register_texture(s.texture.as_deref()?)),
            &mut |s| light_files.get(s.texture.as_ref()?).copied(),
            light_texture,
            &mut abyssal_core::random::MtRandom::from_u32(1),
        );
        let creatures = BackCreatures::new(
            &level,
            abyssal_core::random::string_to_int(&level.seed),
            Arc::clone(&content.background_creatures),
            tint,
            &mut |s| Some(views.register_texture(s.texture.as_deref()?)),
            abyssal_core::random::MtRandom::from_u32(2),
        );
        let drift = sub_drift(&loaded.sim, &loaded.sub_positions);
        let offsets =
            super::super::sub_frames::sub_offsets(&loaded.sim, &loaded.sub_positions, drift);
        Self {
            level: LevelView::new(&level, &content.levels, 1),
            objects,
            creatures,
            generated: Arc::clone(&level),
            views,
            offsets,
            drift,
            loaded,
        }
    }

    /// The frame seen from `at` (simulation world).
    pub(super) fn frame(&mut self, content: &Content, at: [f32; 2], zoom: f32) -> WorldFrame {
        let camera = abyssal_render::world::Camera {
            position: draw_point(at, self.drift),
            zoom,
            rotation: 0.0,
        };
        let mut characters = self.views.frame(
            &content.characters,
            &FrameInputs {
                characters: &[],
                alpha: 1.0,
                skin: &|_| None,
                invisible: &|_| false,
                ticks: 1,
                dt: 1.0 / 60.0,
                view: ViewRect::of(&camera, SIZE),
                zoom: camera.zoom,
                hull_ambient: &|_| None,
                items: &content.prefabs.items,
                focused: None,
                lights: None,
                holds: &|_, _, _, _| false,
            },
        );
        let view = sim_rect(view_rect(&camera, SIZE), self.drift);
        self.objects.update_visible(view, zoom, 10.0);
        let dynamic_lights = self.objects.lights(view, 1.0, self.drift);
        let swimmers = Some(&self.creatures);
        self.objects
            .draw(at, self.drift, zoom, swimmers, &mut characters);
        let ambient = self.level.ambient_at(at[1]);
        let scene = &self.loaded.scene;
        WorldFrame {
            scene: Arc::clone(scene),
            camera,
            lighting: true,
            chromatic_aberration: false,
            brightness: vec![0.0; scene.lights.len()],
            light_power: Vec::new(),
            los: None,
            bodies: Vec::new(),
            hull_water: Vec::new(),
            door_open: Vec::new(),
            wall_damage: Vec::new(),
            particles: Default::default(),
            characters,
            dynamic_lights,
            screen: Default::default(),
            gap_glows: Vec::new(),
            halos: Vec::new(),
            debug_lines: Vec::new(),
            sub_offsets: self.offsets.clone(),
            sub_shades: Vec::new(),
            electrical_arcs: Vec::new(),
            level: Some(self.level.frame(&self.loaded.sim, self.drift, ambient)),
            water: Default::default(),
            light: Default::default(),
        }
    }
}

/// Pictures wanted: their folder.
pub(super) fn folder() -> Option<PathBuf> {
    std::env::var_os("ABYSSAL_SHOTS")
        .filter(|_| std::env::var_os("ABYSSAL_SHOTS_GPU").is_some())
        .map(PathBuf::from)
}

fn save(folder: &Path, name: &str, frames: &[&WorldFrame]) {
    let gpu = abyssal_render::GpuContext::headless().expect("Vulkan GPU");
    let format = abyssal_render::wgpu::TextureFormat::Rgba8Unorm;
    let options = Default::default();
    let images = render_offscreen_sequence(&gpu, format, options, frames, SIZE).expect("picture");
    for (i, rgba) in images.iter().enumerate() {
        let path = folder.join(format!("{name}-{i}.png"));
        let color = image::ExtendedColorType::Rgba8;
        image::save_buffer(path, rgba, SIZE.0, SIZE.1, color).expect("png");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn ice_falls_to_pieces() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let setup = setup(false, false).setup;
    let round = round_in(&content, &setup.settings, "thegreatsea");
    let level = round.level.level.clone().expect("level");
    let (index, wall) = level
        .extra_walls
        .iter()
        .enumerate()
        .filter(|(_, w)| w.destructible.is_some() && w.body_id.is_some())
        .max_by(|(_, a), (_, b)| {
            let size = |w: &abyssal_world::level::ExtraWall| {
                w.vertices.iter().map(|v| v.length()).fold(0.0, f32::max)
            };
            size(a).total_cmp(&size(b))
        })
        .expect("ice");
    let edges = wall.mesh.as_ref().map_or(0, |m| m.edge.len());
    assert!(edges > 0, "the ice has a rim");
    let at = [wall.body.position.x * 100.0, wall.body.position.y * 100.0];
    let mut stage = Stage::new(&content, &setup, round);
    stage.loaded.sim.tick();
    let before = stage.frame(&content, at, 0.35);
    assert!(before.level.as_ref().expect("level").pieces.is_none());
    let blast = r#"<Explosion range="300" structuredamage="0" levelwalldamage="5000"/>"#;
    assert!(stage.loaded.sim.explode_at(blast, at, None));
    assert!(stage.loaded.sim.level_wall_states()[index].destroyed);
    let mut particles = ParticleSystem::new(content.particles.clone(), 1500, 0);
    let env = particle_env(&stage.loaded.sim, [at[0] - 3e3, at[1] + 3e3, 6e3, 6e3]);
    let events = stage.loaded.sim.take_level_wall_events();
    stage.level.fragments.take(events, &mut particles, &env);
    let pieces = stage.level.fragments.count();
    eprintln!("{pieces} pieces, {} particles", particles.count());
    assert!((3..=40).contains(&pieces));
    assert!(particles.count() > pieces, "ice dust");
    let mut frames = vec![before];
    for ticks in [30, 180, 1000] {
        for _ in 0..ticks {
            stage.level.fragments.tick(1.0 / 60.0);
        }
        frames.push(stage.frame(&content, at, 0.35));
    }
    let drawn = |f: &WorldFrame| {
        let level = f.level.as_ref().expect("level");
        level.pieces.as_ref().map_or(0, |(_, walls)| walls.len())
    };
    assert_eq!(
        frames.iter().map(drawn).collect::<Vec<_>>(),
        [0, pieces, pieces, 0]
    );
    if let Some(folder) = folder() {
        // Without the light map: the deep is dark.
        for f in &mut frames {
            f.lighting = false;
        }
        save(&folder, "ice", &frames.iter().collect::<Vec<_>>());
    }
}

/// The creatures behind the level swim, some of them in the picture
/// (`level-creatures.md` §12).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn creatures_swim_behind_the_level() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let setup = setup(false, false).setup;
    assert_eq!(content.background_creatures.prefabs.len(), 22);
    let noise = abyssal_core::perlin::noise_map();
    for biome in ["coldcaverns", "europanridge", "thegreatsea"] {
        let round = round_in(&content, &setup.settings, biome);
        let mut stage = Stage::new(&content, &setup, round);
        let main = stage.loaded.sim.physics().submarine_world_position(0);
        let at = main.expect("the submarine");
        let zoom = 0.3;
        let camera = abyssal_render::world::Camera {
            position: at,
            zoom,
            rotation: 0.0,
        };
        let level = Arc::clone(&stage.generated);
        let started = Instant::now();
        for _ in 0..600 {
            let view = view_rect(&camera, SIZE);
            stage.creatures.tick(1.0 / 60.0, view, at, &level, noise);
        }
        let tick = started.elapsed() / 600;
        let (all, seen) = stage.creatures.count();
        eprintln!("{biome}: {all} creatures, {seen} in view, {tick:.1?} per tick");
        assert!(all > 80 && seen > 0, "{all} {seen}");
        // In front of one of them.
        let at = stage.creatures.somebody().unwrap_or(at);
        let mut frame = stage.frame(&content, at, 1.5);
        if let Some(folder) = folder() {
            frame.lighting = false;
            save(&folder, &format!("creatures-{biome}"), &[&frame]);
        }
    }
}

/// How long the client and the render thread work on a frame of a level full
/// of objects. Prints the times; run it in release.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR) and a GPU"]
fn time_a_crowded_level() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let setup = setup(false, false).setup;
    let gpu = abyssal_render::GpuContext::headless().expect("Vulkan GPU");
    let format = abyssal_render::wgpu::TextureFormat::Rgba8Unorm;
    for biome in ["coldcaverns", "europanridge", "thegreatsea"] {
        let round = round_in(&content, &setup.settings, biome);
        let mut stage = Stage::new(&content, &setup, round);
        stage.loaded.sim.tick();
        let main = stage.loaded.sim.physics().submarine_world_position(0);
        let start = main.expect("the submarine");
        // The places with the most objects and with the most lights.
        let points: Vec<[f32; 2]> = stage
            .generated
            .waypoints
            .iter()
            .map(|w| w.position())
            .map(|p| [p.x, p.y])
            .collect();
        let (mut full, mut bright) = ((0, start), (0, start));
        for &p in points.iter().step_by(5) {
            let f = stage.frame(&content, p, 0.3);
            let runs = f.characters.level_objects.iter().flatten();
            let n: usize = runs.map(|r| r.sprites.len() + 4 * r.meshes.len()).sum();
            full = if n > full.0 { (n, p) } else { full };
            let n = f.dynamic_lights.len();
            bright = if n > bright.0 { (n, p) } else { bright };
        }
        for (place, at, zoom) in [
            ("start", start, 0.8),
            ("objects", full.1, 0.8),
            ("objects", full.1, 0.3),
            ("lights", bright.1, 0.8),
            ("lights", bright.1, 0.3),
        ] {
            let started = Instant::now();
            let mut frame = stage.frame(&content, at, zoom);
            for _ in 0..19 {
                frame = stage.frame(&content, at, zoom);
            }
            let client = started.elapsed() / 20;
            let target = gpu
                .device
                .create_texture(&abyssal_render::wgpu::TextureDescriptor {
                    label: Some("timing"),
                    size: abyssal_render::wgpu::Extent3d {
                        width: SIZE.0,
                        height: SIZE.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: abyssal_render::wgpu::TextureDimension::D2,
                    format,
                    usage: abyssal_render::wgpu::TextureUsages::RENDER_ATTACHMENT
                        | abyssal_render::wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
            let view = target.create_view(&Default::default());
            let mut renderer = WorldRenderer::with_textures(&gpu, format, Default::default());
            let (mut record, mut submit) = (Vec::new(), Vec::new());
            let mut all = Vec::new();
            for i in 0..90 {
                let started = Instant::now();
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                renderer.render(&gpu, &mut encoder, &frame, &view, SIZE);
                let recorded = started.elapsed();
                all.push(recorded);
                gpu.queue.submit([encoder.finish()]);
                let submitted = started.elapsed();
                // Waits for the GPU, so that nothing piles up.
                abyssal_render::read_rgba(&gpu, &target).expect("read");
                if i >= 60 {
                    record.push(recorded);
                    submit.push(submitted - recorded);
                }
            }
            let median = |v: &mut Vec<Duration>| {
                v.sort();
                v[v.len() / 2]
            };
            let objects: Vec<usize> = frame
                .characters
                .level_objects
                .iter()
                .map(|l| l.iter().map(|r| r.sprites.len() + r.meshes.len()).sum())
                .collect();
            // The client's statistic is the mean of all frames, those that
            // load textures too.
            let mean = all.iter().sum::<Duration>() / all.len() as u32;
            eprintln!(
                "  first frame {:.1?}, mean of {} {mean:.2?}",
                all[0],
                all.len()
            );
            // A trip through the level: does anything load on the way?
            if place == "start" {
                let mut trip = Vec::new();
                for &p in points.iter().step_by(points.len() / 200 + 1) {
                    let frame = stage.frame(&content, p, 0.5);
                    let started = Instant::now();
                    let mut encoder = gpu.device.create_command_encoder(&Default::default());
                    renderer.render(&gpu, &mut encoder, &frame, &view, SIZE);
                    trip.push(started.elapsed());
                    gpu.queue.submit([encoder.finish()]);
                    abyssal_render::read_rgba(&gpu, &target).expect("read");
                }
                let slow = trip.iter().filter(|t| t.as_millis() >= 5).count();
                let worst = trip.iter().max().copied().unwrap_or_default();
                let n = trip.len();
                let half = median(&mut trip);
                eprintln!("  trip of {n}: median {half:.2?}, worst {worst:.2?}, {slow} over 5 ms");
            }
            eprintln!(
                "{biome} {place} zoom {zoom}: client {client:.2?}, record {:.2?}, submit {:.2?}; \
                 objects {objects:?}, {} lights, {} runs",
                median(&mut record),
                median(&mut submit),
                frame.dynamic_lights.len(),
                frame
                    .characters
                    .level_objects
                    .iter()
                    .map(Vec::len)
                    .sum::<usize>(),
            );
        }
    }
}
