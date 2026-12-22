// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The last level of the install falls into its boss (`level-rendering.md`
//! §11.2): the static scene through the real renderer, on a GPU without a
//! window. Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin
//! abyssal end_scene -- --ignored`; `ABYSSAL_SHOTS=<folder>` with
//! `ABYSSAL_SHOTS_GPU=1` writes pictures.

use abyssal_render::world::{TextureOptions, render_offscreen};
use abyssal_world::flow::JobContext;
use abyssal_world::round::start_campaign_round;
use abyssal_world::session::{GameSession, NewCampaignSetup};

use super::super::end_scene::Pull;
use super::install_tests::setup;
use super::*;
use abyssal_platform::GameInstall;

const SIZE: (u32, u32) = (1280, 720);

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn the_last_level_falls_into_its_boss() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let setup = setup(false, false).setup;
    let rc = crate::play::flow::round_content(&content, &setup.settings);
    let new = NewCampaignSetup {
        sub: find_sub(&content.install_root, Path::new("Humpback")).expect("sub"),
        save_path: std::env::temp_dir().join("never written.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut session = GameSession::new_campaign(new, &rc, 1).expect("session");
    session.map.current_location = session.map.end_locations.last().copied();
    let mut round = start_campaign_round(&rc, session, &JobContext::detached()).expect("round");
    for _ in 0..30 {
        round.sim.tick();
    }
    let boss = round.campaign.missions.end_scene().and_then(|s| s.boss);
    let boss = boss.expect("the boss");
    let level = round.level.level.clone();
    let biome = level
        .as_ref()
        .and_then(|l| content.levels.get(&l.params.identifier));
    let Loaded {
        scene,
        sim,
        sub_positions,
        loose,
        ..
    } = load_scene(
        &content,
        &round.records,
        round.sim,
        round.info.main_sub,
        round.info.crew.clone(),
        biome,
        level.as_deref(),
        &setup,
    )
    .expect("scene");
    eprintln!("{} loose things", loose.things.len());
    assert!(loose.things.len() > 100, "the ruins around the boss");
    // The player's submarine keeps its one entry.
    let main = round.records.submarines.len();
    let own = |s: &&abyssal_render::world::SceneSprite| s.sprite.pad[1] as usize <= main;
    assert!(scene.lists.walls.iter().any(|s| own(&s)));

    let drift = sub_drift(&sim, &sub_positions);
    let offsets = super::super::sub_frames::sub_offsets(&sim, &sub_positions, drift);
    let at = draw_point(sim.character_brief(boss).expect("boss").position, drift);
    let mut level_view = level
        .as_ref()
        .map(|l| super::super::level::LevelView::new(l, &content.levels, 1));
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let mut views = CharacterViews::new(Box::new(move |raw| {
        resolver.resolve(&root.join(raw)).map(|r| r.path)
    }));
    let camera = abyssal_render::world::Camera {
        position: at,
        zoom: 0.1 * SIZE.1 as f32 / 1080.0,
        rotation: 0.0,
    };
    let characters = views.frame(
        &content.characters,
        &FrameInputs {
            characters: &shifted_characters(&sim.snapshot().characters, drift),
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
    let noise = abyssal_core::perlin::noise_map();
    let noise = |x: f32, y: f32| noise.sample(x, y);
    let folder = std::env::var_os("ABYSSAL_SHOTS")
        .filter(|_| std::env::var_os("ABYSSAL_SHOTS_GPU").is_some())
        .map(PathBuf::from);
    let mut before = f32::INFINITY;
    for strength in [0.0, 0.5, 0.9] {
        let pull = (strength > 0.0).then_some(Pull {
            strength,
            origin: at,
            time: 3.0,
            noise: &noise,
        });
        let table = loose.table(&offsets, pull.as_ref(), &|_| false);
        assert_eq!(table[..main], offsets[..], "submarines stay");
        // Everything comes nearer.
        let far: f32 = loose
            .things
            .iter()
            .zip(&table[main..])
            .map(|((_, _, p), o)| (p[0] + o[0] - at[0]).hypot(p[1] + o[1] - at[1]))
            .sum::<f32>()
            / loose.things.len() as f32;
        eprintln!("strength {strength}: {far:.0} px from the boss on average");
        assert!(far < before);
        before = far;
        let Some(folder) = &folder else { continue };
        let frame = WorldFrame {
            scene: Arc::clone(&scene),
            camera,
            lighting: false,
            chromatic_aberration: false,
            brightness: vec![1.0; scene.lights.len()],
            light_power: Vec::new(),
            los: None,
            bodies: Vec::new(),
            hull_water: Vec::new(),
            door_open: Vec::new(),
            wall_damage: Vec::new(),
            particles: Default::default(),
            characters: characters.clone(),
            dynamic_lights: Vec::new(),
            screen: Default::default(),
            gap_glows: Vec::new(),
            halos: Vec::new(),
            debug_lines: Vec::new(),
            sub_offsets: table,
            sub_shades: Vec::new(),
            electrical_arcs: Vec::new(),
            level: level_view.as_mut().map(|v| v.frame(&sim, drift, [1.0; 4])),
            water: Default::default(),
            light: Default::default(),
        };
        let gpu = abyssal_render::GpuContext::headless().expect("Vulkan GPU");
        let format = abyssal_render::wgpu::TextureFormat::Rgba8Unorm;
        let options = TextureOptions::default();
        let rgba = render_offscreen(&gpu, format, options, &frame, SIZE).expect("picture");
        let path = folder.join(format!("collapse-{:.0}.png", strength * 10.0));
        let color = image::ExtendedColorType::Rgba8;
        image::save_buffer(path, &rgba, SIZE.0, SIZE.1, color).expect("png");
    }
}
