// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client thread of the submarine view: loads the sub, builds the
//! scene and moves the gameplay camera (`docs/adr/0010`, `docs/specs/camera.md`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::LosMode;
use abyssal_config::Settings;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::world::{BodyTransform, HullWater, LosView, WorldFrame};
use abyssal_sim::World;
use abyssal_sim::{EntityId, PhysicsScene, Simulation};
use abyssal_ui::screens::pause_menu::SessionMode;
use abyssal_ui::screens::round_summary::RoundSummaryUi;
use abyssal_ui::{InputEvent, MouseButton, UiDrawList};
use abyssal_world::round::BuiltRound;
use crossbeam_channel::TryRecvError;
use winit::event_loop::EventLoopProxy;

use super::camera::GameCamera;
use super::camera_link::{CameraLink, CameraUi};
use super::characters::{CharacterViews, FrameInputs, ViewRect};
use super::mod_windows::{ModWindows, Plugins, Scripts};
use super::particles::draw::{SpriteTable, sprite_table};
use super::particles::gaps::GapEmitter;
use super::particles::{Env, ParticleSystem};
use super::scene::{SceneBuilder, light_brightness};
use super::screen_effects::{ViewerFx, los_color};
use crate::play::online::link::{Link, Over};
use crate::play::render::Frame;
use crate::play::steam::Seat;
use crate::play::{Content, UserEvent};

/// What the view needs besides the content.
pub struct ViewSetup {
    /// Player settings (key bindings, chromatic aberration).
    pub settings: Settings,
    /// Window size.
    pub size: (u32, u32),
    /// GUI updates per second, shared and changed by the settings.
    pub rate_hz: crate::play::GuiRate,
    /// The main submarine's file (the tab menu's header): a path or a name
    /// from `Content/Submarines`.
    pub sub: PathBuf,
    /// Initial camera: x, y, zoom; the view starts free (no controlled
    /// character).
    pub camera: Option<[f32; 3]>,
    /// The level generation entry (biome) to show; `None` = random
    /// (ADR 0017).
    pub biome: Option<String>,
    /// Developer mode: Q detaches the camera and cycles control, middle
    /// mouse pans the free camera.
    pub dev: bool,
    /// The pause menu's entries follow the round's mode (`pause-menu.md`
    /// §6.1).
    pub session: SessionMode,
    /// Start this scripted event after the crew spawned (`play --event`).
    pub event: Option<String>,
    /// The settings file: remembered UI states (`chatopen`,
    /// `crewmenuopen`) are written there when the view closes.
    pub settings_path: Option<PathBuf>,
    /// The debug console's `tracing` feed (`debug-console.md` §13), and
    /// what it remembers.
    pub console_feed: crate::play::console::ConsoleFeed,
    /// Resolutions and displays for the pause menu's settings overlay.
    pub system: crate::play::client::System,
    /// Scripted or screenshot run: losing the window focus does not open
    /// the pause menu (`pause-menu.md` §3.2).
    pub scripted: bool,
    /// The last round's summary, open when the round starts
    /// (`round-flow.md` §11 step 3); the view takes it.
    pub summary: std::cell::RefCell<Option<Box<RoundSummaryUi>>>,
    /// Steam, which hears what the player achieves (`achievements.md` §7).
    pub steam: std::cell::RefCell<Seat>,
}

/// What the view hands back when the player quits to the main menu
/// (`pause-menu.md` §12): the client thread continues with the menu.
pub struct ToMainMenu {
    /// The content (its world sounds are gone; the menu does not need them).
    pub content: Content,
    /// The settings in effect (the pause menu's overlay may have changed
    /// them).
    pub settings: Settings,
    /// The window size now.
    pub size: (u32, u32),
    /// The sound system: the music goes on over the next screen.
    pub sound: Option<crate::play::sound::SoundSystem>,
    /// The picture of the round's destination, for the summary.
    pub backdrop: Option<abyssal_content::prefabs::SpriteDef>,
    /// The debug console's `tracing` feed, and what it remembers.
    pub console_feed: crate::play::console::ConsoleFeed,
    /// Steam.
    pub steam: Seat,
    /// The window events.
    pub input: crate::play::input_queue::InputQueue,
    /// The frames to the render thread.
    pub frames: crate::play::frames::FrameIn,
}

/// Finds the submarine file: a path, or a name in the install's
/// `Content/Submarines` (letter case ignored).
pub fn find_sub(install_root: &Path, sub: &Path) -> Option<PathBuf> {
    let resolver = CaseInsensitiveResolver::new();
    if let Some(found) = resolver.resolve(sub) {
        return Some(found.path);
    }
    let name = sub.file_name()?.to_string_lossy().into_owned();
    let with_ext = if name.to_ascii_lowercase().ends_with(".sub") {
        name
    } else {
        format!("{name}.sub")
    };
    resolver
        .resolve(&install_root.join("Content/Submarines").join(with_ext))
        .map(|r| r.path)
}

/// The loaded world: the static scene, the physics and the moving items.
struct Loaded {
    scene: Arc<abyssal_render::world::WorldScene>,
    origin: [f32; 2],
    sim: Simulation,
    /// Game ids of the scene's hulls, in `WorldScene::hulls` order.
    hull_ids: Vec<EntityId>,
    /// Game ids of the scene's doors, in `WorldScene::door_shadows` order.
    door_ids: Vec<EntityId>,
    /// Damageable walls by game id: first section and count in
    /// `WorldScene::wall_sections`.
    walls: abyssal_core::collections::HashMap<EntityId, (usize, usize)>,
    /// Items with moving bodies, in `WorldFrame::bodies` order.
    dynamic: Vec<EntityId>,
    /// World position of each submarine.
    sub_positions: Vec<[f32; 2]>,
    /// Particle prefabs with whole-texture sizes resolved, and how their
    /// sprites are drawn.
    particles: (
        abyssal_content::prefabs::particles::ParticlePrefabs,
        SpriteTable,
    ),
    /// Scene textures of the hull decal sprites (`decals.md` §9).
    decals: super::decals::DecalViews,
    /// Texture of per-frame point lights (fires).
    light_texture: Option<u32>,
    /// The test-mode crew in crew order (`character-info.md` §10).
    crew: Vec<EntityId>,
    /// The biome's background sprites and water particles (§3.5).
    backdrop: Option<super::biome::Backdrop>,
    /// Camera inputs that depend on the loaded world.
    camera_link: CameraLink,
    /// Items drawn per frame and the highlight map (`item-sprites.md`).
    items: super::items::ItemViews,
    /// Turret barrels, recoil, searchlights and aim (`turrets.md` §13).
    turrets: super::turrets::TurretViews,
    /// `ItemLabel` texts (`misc-item-components.md` §6).
    labels: super::labels::LabelViews,
    /// Light-map glows: halo and gap glow (`world-rendering.md` §4.5, §8.3).
    glows: super::glow::GlowViews,
    /// Scene texture of the discharge arc sheet
    /// (`misc-item-components.md` §2.13).
    electricity: Option<u32>,
    /// The lines of turrets.
    lines: super::turret_lines::TurretLines,
    /// Scene textures of the lights of level objects, limbs and worn items,
    /// by file (`level-objects.md` §6.1, `character-rendering.md` §7).
    light_files: abyssal_core::collections::HashMap<Arc<Path>, u32>,
    /// What blocks light and sight now (`world-rendering.md` §4.7).
    casters: super::casters::CasterView,
    /// Obstructed vision (`world-rendering.md` §5.2).
    vision: super::vision::VisionView,
    /// What the end of the last level pulls away (`end_scene.rs`).
    loose: super::end_scene::Loose,
}

/// Builds the client's scene for a built round (ADR 0021 §5 "Client
/// preparation"): `world` holds the round's map entities, `sim` its
/// simulation, `index` the main sub and `crew` the crew in crew order.
#[allow(clippy::too_many_arguments)] // the parts of a built round
fn load_scene(
    content: &Content,
    world: &World,
    mut sim: Simulation,
    index: usize,
    crew: Vec<EntityId>,
    biome: Option<&abyssal_content::levels::LevelParams>,
    level: Option<&abyssal_world::level::Level>,
    setup: &ViewSetup,
) -> anyhow::Result<Loaded> {
    let mouse_look = setup.settings.gameplay.enable_mouse_look;
    sim.set_aim_assist(setup.settings.gameplay.aim_assist);
    let started = Instant::now();
    let name = world.submarines[index].name.clone();
    let entities: usize = world.submarines.iter().map(|s| s.entities.len()).sum();
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let resolve = move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
    start_event(&mut sim, content, setup);
    let dynamic: Vec<EntityId> = sim.physics().dynamic_items().collect();
    let doors: Vec<EntityId> = sim.doors().iter().map(|d| d.id).collect();
    let mut items = super::items::ItemViews::new(
        world,
        &content.prefabs,
        resolve(super::items::HIGHLIGHT_RASTER),
    );
    // Wires are drawn per frame from the simulation (`wiring.md` §7.10).
    items.set_default_wire_texture(resolve("Content/Items/Electricity/signalcomp.png"));
    let mut builder = SceneBuilder::new(&content.prefabs, &resolve);
    builder.set_dynamic(&dynamic);
    builder.set_doors(&doors);
    builder.set_item_views(items.dynamic_ids());
    let end = level
        .and_then(|l| content.map.biome(&l.biome))
        .is_some_and(|b| b.is_end_biome);
    let factions = &content.outposts.factions;
    // The parts of a living wreck fade with it; items that show how broken
    // they are do not.
    let shows_damage = |id: &EntityId| {
        let mut all = world.submarines.iter().flat_map(|s| &s.entities);
        all.find(|e| e.id == *id).is_some_and(|e| match &e.kind {
            abyssal_sim::EntityKind::Item(i) => {
                let prefab = content.prefabs.items.get(i.prefab);
                prefab.is_some_and(|p| !p.broken.is_empty())
            }
            _ => false,
        })
    };
    let thalami = sim.thalami();
    let fading = thalami.into_iter().flat_map(|t| t.entities);
    let fading = fading.filter(|id| !shows_damage(id));
    builder.set_loose(
        super::end_scene::Loose::new(world, end)
            .with_layers(world, factions)
            .with_fading(fading),
    );
    builder.add_world(world);
    let loose = builder.take_loose();
    let casters = super::casters::CasterView::new(builder.caster_source().clone());
    let vision = builder.whole_texture(super::vision::TEXTURE);
    let item_parts = builder.take_item_parts();
    // Particle textures join the scene's texture list (`particles.md` §8).
    let mut particles = content.particles.clone();
    for prefab in &mut particles.prefabs {
        prefab.resolve_whole_texture(&|s| {
            s.texture
                .as_ref()
                .and_then(|p| image::image_dimensions(p.as_ref()).ok())
                .map(|(w, h)| [w as f32, h as f32])
        });
    }
    let table = sprite_table(&particles, &mut |s| builder.sprite_texture(s));
    // Hull decal textures join the scene too (`decals.md` §9).
    let decals =
        super::decals::DecalViews::new(&content.prefabs.decals, &mut |s| builder.sprite_texture(s));
    let hull_ids = builder.hull_ids().to_vec();
    let door_ids = builder.door_ids().to_vec();
    let wall_ids = builder.wall_ids().to_vec();
    let light_texture = builder.default_light_texture();
    // Item lights: textures join the scene, static lamps follow the
    // simulation (`light-component.md`).
    let scene_lights = builder.light_items().to_vec();
    items.set_lights(
        &content.prefabs,
        &scene_lights,
        &mut |s| builder.sprite_texture(s),
        light_texture,
    );
    let turrets = super::turrets::TurretViews::new(
        world,
        &content.prefabs,
        &mut |s| builder.sprite_texture(s).map(|(i, _)| i),
        light_texture,
    );
    // The biome (`world-rendering.md` §3.5, ADR 0017): its textures join
    // the scene; ambient and clear colour replace the defaults.
    let backdrop =
        biome.map(|b| super::biome::Backdrop::new(b, &mut |s| builder.sprite_texture(s)));
    let mut light_files: abyssal_core::collections::HashMap<Arc<Path>, u32> = level
        .iter()
        .flat_map(|l| &l.objects)
        .filter_map(|o| content.level_objects.prefabs.get(o.prefab))
        .flat_map(|p| &p.visual.lights)
        .filter_map(|l| l.item.texture.as_ref())
        .filter_map(|s| Some((s.texture.clone()?, builder.sprite_texture(s)?.0)))
        .collect();
    // Light textures of limbs (`character-rendering.md` §7).
    let limb_textures: Vec<u32> = content
        .characters
        .ragdolls
        .iter()
        .flat_map(|r| abyssal_content::characters::appearance::light_textures(&r.params))
        .collect::<std::collections::BTreeSet<String>>()
        .iter()
        .filter_map(|raw| Some(builder.whole_texture(raw)?.0))
        .collect();
    let glows = super::glow::GlowViews::new(
        builder.whole_texture(super::glow::HALO_TEXTURE),
        builder.whole_texture(super::glow::GAP_GLOW_TEXTURE),
    );
    let electricity = builder
        .whole_texture(super::misc_items::ELECTRICITY_TEXTURE)
        .map(|(i, _)| i);
    let lines = super::turret_lines::TurretLines::new(
        &mut builder,
        &content.prefabs,
        &content.particles,
        &resolve,
    );
    let mut scene = builder.finish(1);
    light_files.extend(
        limb_textures
            .into_iter()
            .filter_map(|i| Some((scene.textures.get(i as usize)?.clone(), i))),
    );
    items.set_static_parts(item_parts, scene.textures.clone());
    if let Some(b) = biome {
        scene.ambient = b.ambient.map(|c| f32::from(c) / 255.0);
        scene.background = b.background_color.map(|c| f32::from(c) / 255.0);
    }
    let walls = wall_ids
        .iter()
        .zip(&scene.walls)
        .map(|(id, w)| (*id, (w.base as usize, w.count as usize)))
        .collect();
    tracing::info!(
        "{name}: {entities} entities, {} sprites, {} lights, {} hulls in {:.0} ms",
        scene.lists.back_structures.len()
            + scene.lists.back.len()
            + scene.lists.walls.len()
            + scene.lists.front.len(),
        scene.lights.len(),
        scene.hulls.len(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    let _ = name;
    Ok(Loaded {
        scene: Arc::new(scene),
        origin: world.submarines[index].position,
        sim,
        hull_ids,
        door_ids,
        walls,
        dynamic,
        sub_positions: world.submarines.iter().map(|s| s.position).collect(),
        particles: (particles, table),
        decals,
        light_texture,
        crew,
        backdrop,
        camera_link: CameraLink::new(world, mouse_look),
        items,
        turrets,
        labels: label_views(content, world, setup),
        glows,
        electricity,
        lines,
        light_files,
        casters,
        vision: super::vision::VisionView::new(vision),
        loose,
    })
}

/// `play --event`: the event content, game texts and spawn content go to
/// the event manager and the event starts. What it shows is not drawn
/// yet; it is logged (`RUST_LOG=abyssal_sim=info`).
fn start_event(sim: &mut Simulation, content: &Content, setup: &ViewSetup) {
    let Some(event) = &setup.event else {
        return;
    };
    let own = abyssal_l10n::fluent::Localizer::new(setup.settings.language.as_deref());
    let language = own.language().original.to_owned();
    let store = content.texts.store(&language);
    let texts: abyssal_sim::sim::events::TextLookup =
        Arc::new(move |tag: &str| store.get(tag).map(str::to_owned));
    sim.set_event_content(
        Arc::clone(&content.events),
        Some(texts),
        abyssal_sim::sim::events::EventSpawnContent {
            characters: Some(Arc::clone(&content.characters)),
            outposts: Some(Arc::clone(&content.outposts)),
        },
    );
    match sim.start_event(event) {
        Ok(()) => tracing::warn!("event {event} started (--event)"),
        Err(e) => tracing::error!("--event: {e}"),
    }
}

/// The labels of the loaded world with the game texts of the language
/// and the `UnscaledSmallFont` slot (`misc-item-components.md` §6.4).
fn label_views(content: &Content, world: &World, setup: &ViewSetup) -> super::labels::LabelViews {
    let own = abyssal_l10n::fluent::Localizer::new(setup.settings.language.as_deref());
    let language = own.language().original.to_owned();
    let texts = content.texts.store(&language);
    let font = content.fonts.get("UnscaledSmallFont").map(|def| {
        abyssal_font::ResolvedFont::resolve(
            def,
            &language,
            setup.size.0,
            setup.size.1,
            setup.settings.graphics.text_scale,
            &content.install_root,
        )
    });
    super::labels::LabelViews::new(world, &content.prefabs, &texts, font).with_texts(texts)
}

/// The camera's world view rect: left, top, width, height (Y up).
fn view_rect(camera: &abyssal_render::world::Camera, size: (u32, u32)) -> [f32; 4] {
    let zoom = camera.zoom.max(f32::EPSILON);
    let (w, h) = (size.0 as f32 / zoom, size.1 as f32 / zoom);
    [
        camera.position[0] - w / 2.0,
        camera.position[1] + h / 2.0,
        w,
        h,
    ]
}

/// The particles' view of the world after the last tick.
pub(super) fn particle_env(sim: &Simulation, view: [f32; 4]) -> Env {
    let flow = abyssal_sim::sim::water::flow_view(sim.world());
    particle_env_of(&flow, sim, view)
}

fn particle_env_of(flow: &abyssal_sim::sim::FlowView, sim: &Simulation, view: [f32; 4]) -> Env {
    let velocities = (0..flow.sub_world.len())
        .map(|i| {
            let v = sim.physics().submarine_velocity(i);
            [v.x, v.y]
        })
        .collect();
    Env::from_flow(flow, velocities, view)
}

/// How the game screen ended.
pub enum ViewOutcome {
    /// A pause-menu exit: the round and the screens go back to the flow.
    Leave {
        /// The screens.
        screens: Box<crate::play::flow::Screens>,
        /// The round (its simulation as it is now).
        round: Box<BuiltRound>,
        /// What the player chose.
        action: crate::play::flow::ViewAction,
    },
    /// The window closed or the game quit; the main thread was told.
    Exit,
}

/// What of a frame is made beside its items.
struct Interface {
    hull_water: Vec<HullWater>,
    wall_damage: Vec<f32>,
    casters: Option<Arc<abyssal_render::world::Casters>>,
    ambient_now: [f32; 4],
    los: Option<LosView>,
    ui: UiDrawList,
    electrical_arcs: Vec<abyssal_render::world::SceneSprite>,
    gap_glows: Vec<abyssal_render::world::SceneSprite>,
    halos: Vec<abyssal_render::world::SceneSprite>,
    debug_lines: Vec<abyssal_render::world::DebugLine>,
}

/// Ticks after which a round has read what it shows at first.
const SETTLED: u64 = 300;

/// The game screen of a built round (ADR 0021 §1, §5): the flow's screens
/// go in, and come back with the round on a pause-menu exit.
pub fn run_round(screens: crate::play::flow::Screens, round: BuiltRound) -> ViewOutcome {
    show_round(screens, round, None)
}

/// The game screen of a round on a server: `link` keeps it in step, and the
/// view ends when the round does.
pub fn run_online_round(
    screens: crate::play::flow::Screens,
    round: BuiltRound,
    link: &mut Link,
) -> ViewOutcome {
    show_round(screens, round, Some(link))
}

fn show_round(
    screens: crate::play::flow::Screens,
    round: BuiltRound,
    link: Option<&mut Link>,
) -> ViewOutcome {
    let crate::play::flow::Screens {
        content,
        settings,
        settings_path,
        system,
        size,
        rate_hz,
        sound,
        steam,
        backdrop: _,
        summary,
        console_feed,
        input,
        frames,
        proxy,
        view,
    } = screens;
    let setup = ViewSetup {
        settings,
        size,
        rate_hz: rate_hz.clone(),
        sub: round
            .info
            .sub_path
            .clone()
            .unwrap_or_else(|| PathBuf::from(&round.info.sub_name)),
        camera: if round.mode == abyssal_world::flow::RoundMode::Test {
            view.camera
        } else {
            None
        },
        biome: round.info.level_params.clone().or(view.biome.clone()),
        dev: view.dev,
        session: match &link {
            Some(link) => link.pause_mode(&round),
            None => crate::play::flow::session_mode(&round, view.editor),
        },
        event: view.event.clone(),
        settings_path: Some(settings_path.clone()),
        console_feed,
        system: system.clone(),
        scripted: view.unattended,
        summary: std::cell::RefCell::new(summary),
        steam: std::cell::RefCell::new(steam),
    };
    let proxy_of_view = proxy.clone();
    match run(
        content,
        setup,
        round,
        sound,
        input,
        frames,
        proxy_of_view,
        link,
    ) {
        Some((back, round, action)) => ViewOutcome::Leave {
            screens: Box::new(crate::play::flow::Screens {
                content: back.content,
                settings: back.settings,
                settings_path,
                system,
                size: back.size,
                rate_hz,
                sound: back.sound,
                steam: back.steam,
                backdrop: back.backdrop,
                summary: None,
                console_feed: back.console_feed,
                input: back.input,
                frames: back.frames,
                proxy,
                view,
            }),
            round: Box::new(round),
            action,
        },
        None => ViewOutcome::Exit,
    }
}

/// Runs until the window closes, or until a pause-menu exit is confirmed:
/// then the view hands its inputs and the round back (`pause-menu.md` §12,
/// `round-flow.md` §14).
#[allow(clippy::too_many_arguments)] // the parts the callers hand over by value
pub fn run(
    content: Content,
    setup: ViewSetup,
    round: BuiltRound,
    sound_in: Option<crate::play::sound::SoundSystem>,
    input: crate::play::input_queue::InputQueue,
    mut frames: crate::play::frames::FrameIn,
    proxy: EventLoopProxy<UserEvent>,
    mut link: Option<&mut Link>,
) -> Option<(ToMainMenu, BuiltRound, crate::play::flow::ViewAction)> {
    let BuiltRound {
        mode,
        mut session,
        records,
        sim: round_sim,
        info,
        level: round_level,
        mut campaign,
    } = round;
    // Set when leaving: the settings in effect, the window size, the
    // action, and the simulation handed back.
    let mut leaving: Option<(Settings, (u32, u32), crate::play::flow::ViewAction)> = None;
    let mut sim_back: Option<Simulation> = None;
    let mut sound_slot = sound_in;
    let mut destination = None;
    let mut round_sim = Some(round_sim);
    let result = (|| -> anyhow::Result<()> {
        let Loaded {
            scene,
            origin,
            mut sim,
            hull_ids,
            door_ids,
            walls,
            dynamic,
            sub_positions,
            particles: (particle_prefabs, particle_table),
            decals: decal_views,
            light_texture,
            crew,
            mut backdrop,
            mut camera_link,
            items: mut item_views,
            turrets: mut turret_views,
            labels: mut label_views,
            glows,
            electricity,
            lines: turret_lines,
            light_files,
            casters: mut caster_view,
            mut vision,
            loose,
        } = {
            // The biome of the level-less view (ADR 0017).
            let mut rng = fastrand::Rng::new();
            let biome = super::biome::pick(&content.levels, setup.biome.as_deref(), &mut |n| {
                rng.usize(..n)
            })
            .map_err(|e| {
                let own = abyssal_l10n::fluent::Localizer::new(setup.settings.language.as_deref());
                anyhow::anyhow!(own.tr_args(
                    "view-biome-unknown",
                    &[("biome", &e.requested), ("valid", &e.valid.join(", "))]
                ))
            })?;
            match biome {
                Some(b) => tracing::info!(
                    "biome: {} (repeat with --biome {})",
                    b.identifier,
                    b.identifier
                ),
                None => tracing::warn!("no level generation entries: default background colours"),
            }
            let Some(sim) = round_sim.take() else {
                anyhow::bail!("the round has no simulation");
            };
            load_scene(
                &content,
                &records,
                sim,
                info.main_sub,
                info.crew.clone(),
                biome,
                round_level.level.as_deref(),
                &setup,
            )?
        };
        // World sounds (`world-audio.md`): the view is the game screen; the
        // music follows the in-game type rules (§14.1). The content keeps
        // its sounds for the next screen.
        let mut sound_content = content.sounds.clone();
        let world_sounds = std::mem::take(&mut sound_content.world);
        let mut audio_settings = setup.settings.audio.clone();
        // The music of the screen before plays on until the round's type is
        // known.
        let mut sound = sound_slot.take().unwrap_or_else(|| {
            crate::play::sound::SoundSystem::start(&mut audio_settings, sound_content)
        });
        let mut music = super::music::MusicWatch::default();
        let music_types = sound.music_types();
        let mut world_audio = {
            let root = content.install_root.clone();
            let packages = content.mods.packages.clone();
            let resolver = CaseInsensitiveResolver::new();
            // Character sound paths resolve through the character file's
            // package (`%ModDir%`).
            let resolve = move |package: &str, raw: &str| {
                let owner = packages.iter().find(|p| p.name == package)?;
                let wanted = abyssal_content::ContentPath::new(raw)
                    .resolve(owner, &root, &packages)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            };
            let mut audio = super::audio::WorldAudio::new(
                world_sounds,
                &sim,
                &content.prefabs,
                Box::new(resolve),
                content.sounds.decoded.clone(),
            );
            // Status-effect sounds (weapons, explosions) use install paths.
            let root = content.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            audio.set_effect_resolve(Box::new(move |raw: &str| {
                resolver.resolve(&root.join(raw)).map(|r| r.path)
            }));
            audio
        };
        let mut last_sound = Instant::now();
        let mut size = setup.size;
        // The gameplay camera (`camera.md`); `--camera` places it and
        // starts the view free.
        // The generated level's walls (`view/level.rs`).
        let mut level_view = round_level
            .level
            .as_ref()
            .map(|l| super::level::LevelView::new(l, &content.levels, 1));
        let mut camera = GameCamera::new(origin, size);
        if let Some([x, y, z]) = setup.camera {
            camera.place([x, y], z);
        }
        let controls = &setup.settings.controls;
        let bind = |name: &str| controls.binding(name);
        let (left, right, up, down) = (bind("Left"), bind("Right"), bind("Up"), bind("Down"));
        let (run_key, crouch_key, ragdoll_key) = (bind("Run"), bind("Crouch"), bind("Ragdoll"));
        // Running without holding a key (unbound by default).
        let toggle_run = bind("ToggleRun");
        let placing_keys = [bind("ScrollUp"), bind("ScrollDown"), bind("Use")];
        let mut placing = super::placing::Placing::default();
        let (mut back_due, mut to_take_back) = (0.0_f32, Vec::new());
        let mut runs = false;
        // Debug character control: H spawns a human and takes control of
        // it; with `--dev`, Q cycles control through the spawned characters
        // and the free camera (the original's `freecam`, `camera.md` §9.3). The movement bindings then drive the character
        // (`animation.md` §4) and the camera follows it.
        // The player controls the first crew member (the captain), like the
        // original's test mode; with `--camera` the view starts free.
        let mut spawned: Vec<EntityId> = crew.clone();
        // A campaign round controls the character the crew spawn chose
        // (`round-flow.md` §5.3 step 4).
        let mut controlled: Option<EntityId> = if setup.camera.is_none() {
            info.controlled.or_else(|| crew.first().copied())
        } else {
            None
        };
        sim.set_controlled(controlled);
        if let Some(id) = controlled {
            sim.set_character_input(id, Some(Default::default()));
            tracing::info!("controlling character {}", id.0);
            // Entering the game screen: the camera starts at the
            // controlled character (§12.2).
            if let Some(c) = sim.camera_inputs(id) {
                camera.place(c.position, camera.zoom);
            }
        }
        let mut cycle_control = false;
        let mut held: Vec<String> = Vec::new();
        // Interaction (`interaction.md` §2): bindings hit since the last
        // tick, and the controlled character's last interaction state.
        let interaction_keys = super::interaction::InteractionKeys::new(controls);
        // The inventory interface (`inventory-hud.md`); K gives the
        // controlled human the equipment of its screenshot scenario.
        let mut inventory = super::inventory::InventoryView::new(&content, &setup.settings, size)?;
        // Machine interfaces (`machine-interfaces.md`, `fabricators.md`
        // §8–§9); M gives the controlled human fuel and materials.
        let mut machines = super::machines::MachineView::new(&content, &setup.settings, size)?;
        let always_shown = round_level
            .generated_outposts
            .iter()
            .filter(|o| {
                content
                    .outposts
                    .params_by_id(&o.params)
                    .is_some_and(|p| p.always_show_structures_on_sonar)
            })
            .map(|o| o.submarine)
            .collect();
        machines.set_round(&round_level, session.as_ref(), &records, always_shown);
        sim.set_sonar_species(&content.characters);
        // The status monitor bakes its blueprint from the static scene.
        machines.set_scene(Arc::clone(&scene), sub_positions.clone());
        // The character HUD (`character-hud.md`): portrait, health bar and
        // icons, health window, prompts, labels, bars, messages, cursor.
        let mut char_hud = super::hud::HudView::new(&content, &setup.settings, size)?;
        // The crew list, command interface, chat box and objectives
        // (`crew-and-orders.md`, `chat.md`, `objectives-hud.md`).
        let mut crew_view = super::crew::CrewView::new(
            &content,
            &setup.settings,
            size,
            &mut sim,
            setup.settings_path.clone(),
        )?;
        // What scripted events show (`tutorial-runtime.md` §4).
        let mut events = super::events::EventView::new(&content, &setup.settings, size)?;
        // The in-game hints (`hints.md`): campaigns only.
        let mut hints = super::hints::HintView::new(
            &content,
            &setup.settings,
            size,
            session.is_some() && !setup.scripted,
        )?;
        // The votes of the crew on a server.
        let mut votes = super::votes::VotesHud::new(&content, &setup.settings, size)?;
        let mut mod_hud = super::mod_hud::ModHud::new(&content, &setup.settings, size)?;
        // Mods keep the player's keys from the character for the next picture.
        let mut mod_controls_off = false;
        let mut ready = super::ready::ReadyChecks::new(&content, &setup.settings, size)?;
        // The vote for ending the round and the server's log.
        let mut corner = super::corner::CornerHud::new(&content, &setup.settings, size)?;
        // The player's own death on a server.
        let mut death = super::death::DeathScreen::new(&content, &setup.settings, size)?;
        // The info tab menu (`tab-menu.md`): test mode, `sub` is the main sub.
        let mut tab_menu =
            super::tab_menu::TabMenuView::new(&content, &setup.settings, size, &setup.sub)?;
        // The pause menu (`pause-menu.md`): Escape after the view's own
        // chain; its settings overlay; "Main Menu" leaves the view.
        let mut pause = super::pause::PauseView::new(
            &content,
            &setup.settings,
            setup.settings_path.clone(),
            setup.system.clone(),
            size,
            setup.session,
        )?;
        // The campaign store (`store.md` §9; opened by `abyssal.store`
        // until outpost merchants exist).
        let mut store =
            super::store::StoreView::new(&content, &setup.settings, size, &records, &sim)?;
        // The windows of the other outpost services (`campaign-ui/README.md`).
        let mut services = super::services::Services::new(&content, &setup.settings, size)?;
        // The campaign's end-round button, map and session
        // update (`round-flow.md` §7.3, §7.6).
        let mut campaign_hud = super::campaign::CampaignHud::new(&content, &setup.settings, size)?;
        let mut end_action: Option<crate::play::flow::ViewAction> = None;
        let mut top_buttons = [abyssal_ui::Rect::default(); 3];
        let health_binding = controls.binding("Health");
        let aim_binding = controls.binding("Aim");
        let nozzle_keys = ["NextFireMode", "PreviousFireMode"].map(|k| controls.binding(k));
        let mut give_materials = false;
        let mut give_kit = false;
        let mut last_frame = Instant::now();
        let mut hits: Vec<String> = Vec::new();
        // Mouse buttons whose press came down to the world and its windows.
        // `held` forgets them while a conversation locks the controls, but
        // their release is still a click.
        let mut mouse_down: Vec<&'static str> = Vec::new();
        // The opening and closing camera moments of a campaign round
        // (`round-flow.md` §6.2, §8).
        let mut director = super::cinematics::Director::begin(
            &abyssal_world::round::RoundView {
                session: session.as_mut(),
                records: &records,
                sim: &mut sim,
                info: &info,
                level: &round_level,
                campaign: &mut campaign,
            },
            &content,
            &setup.settings,
            size,
            &mut camera,
            setup.scripted,
            [0.0; 2],
        );
        // The summary of the round before, closed by its button, Escape or
        // the secondary mouse button.
        let mut summary = setup.summary.take();
        let mut close_summary = false;
        let mut summary_shown = 0.0f32;
        // What the player chose in the summary after the crew died.
        let mut game_over_choice: Option<crate::play::flow::ViewAction> = None;
        // The server has ended the round; the world stays behind the summary.
        let mut round_over = false;
        // The boss of the last level (`missions.md` §7.14).
        let mut end_scenes = super::end_scene::EndScenes::default();
        let mut last_view = abyssal_sim::sim::interaction::InteractionView::default();
        let mut cursor = [size.0 as f32 / 2.0, size.1 as f32 / 2.0];
        let mut middle = false;
        let mut aberration = setup.settings.graphics.chromatic_aberration;
        // Debug view point for line of sight (the view has no character).
        let mut eye: Option<[f32; 2]> = None;
        let mut place_eye = false;
        let mut toggle_door = false;
        let mut door_shakes = super::door_shake::DoorShakes::default();
        let wrecked_look = super::items::doors::with_wreckage(&sim, &content.prefabs);
        // Pending B presses (scripted presses may arrive in one frame).
        let mut break_walls = 0u32;
        let mut fix_walls = false;
        // Debug: O opens (or closes again) every door and hatch.
        let mut all_doors: Option<bool> = None;
        let mut doors_open = false;
        let los_mode = setup.settings.graphics.los_mode;
        let rate = setup.rate_hz.clone();
        let step = abyssal_sim::sim::STEP as f32;
        let mut wheel = 0.0;
        let mut pan = [0.0_f32; 2];
        let mut script_windows = ModWindows::<Scripts>::default();
        let mut plugin_windows = ModWindows::<Plugins>::default();
        super::scripts::start(&mut sim, &content, &setup.settings, link.is_some());
        let mut last = Instant::now();
        let mut next = Instant::now();
        let started = Instant::now();
        // Client particles (ADR 0014): updated once per tick before the
        // simulation (tick step 6), gap emission after it (step 13).
        let particle_limit = setup.settings.graphics.particle_limit;
        let mut particles = ParticleSystem::new(particle_prefabs, particle_limit, 0);
        let mut gap_particles = GapEmitter::default();
        // Fires (`fire.md` §14): R starts one at the cursor.
        let mut fire_visuals = super::particles::fire::FireEmitter::default();
        let mut start_fire = 0u32;
        // The scene is drawn where the sub was loaded; everything the
        // simulation reports in world space is drawn shifted by the sub's
        // drift since then (the view is the sub's frame), and points picked
        // on screen are shifted back for the simulation.
        let mut drift = sub_drift(&sim, &sub_positions);
        let mut env = particle_env(&sim, sim_rect(view_rect(&camera.camera, size), drift));
        let mut clock = abyssal_sim::sim::FixedClock::new();
        // Characters (`character-rendering.md`): debug spawns with H
        // (human) and J (crawler) at the cursor.
        let mut spawns: Vec<(&'static str, [f32; 2])> = Vec::new();
        let mut character_views = {
            let root = content.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            CharacterViews::new(Box::new(move |raw: &str| {
                resolver.resolve(&root.join(raw)).map(|r| r.path)
            }))
            .with_faces(content.new_game.art.clone())
        };
        // The level's objects (`level-objects.md` §6).
        let level_noise = abyssal_core::perlin::noise_map();
        let mut level_rng = fastrand::Rng::new();
        let mut level_objects = round_level.level.as_ref().map(|l| {
            let tint = content
                .levels
                .get(&l.params.identifier)
                .map_or(abyssal_content::levels::DEFAULT_BACKGROUND_TEXTURE, |e| {
                    e.background_texture_color
                });
            super::level_objects::LevelObjectViews::new(
                l,
                Arc::clone(&content.level_objects),
                tint,
                particles.prefabs(),
                &mut |s| {
                    let path = s.texture.as_deref()?;
                    Some(character_views.register_texture(path))
                },
                &mut |s| light_files.get(s.texture.as_ref()?).copied(),
                light_texture,
                &mut abyssal_core::random::MtRandom::from_u32(level_rng.u32(..)),
            )
        });
        let mut back_creatures = round_level.level.as_ref().map(|l| {
            let tint = content
                .levels
                .get(&l.params.identifier)
                .map_or(abyssal_content::levels::DEFAULT_BACKGROUND_TEXTURE, |e| {
                    e.background_texture_color
                });
            super::background_creatures::BackCreatures::new(
                l,
                abyssal_core::random::string_to_int(&l.seed),
                Arc::clone(&content.background_creatures),
                tint,
                &mut |s| Some(character_views.register_texture(s.texture.as_deref()?)),
                abyssal_core::random::MtRandom::from_u32(level_rng.u32(..)),
            )
        });
        // Health screen effects of the controlled character
        // (`character-hud.md` §8); F5–F8 are debug keys while controlling.
        let mut health_fx = {
            let root = content.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            ViewerFx::new(
                content.characters.afflictions.clone(),
                Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path)),
            )
        };
        let mut level_drawn = 0.0f32;
        let mut fx_keys: Vec<String> = Vec::new();
        // Ropes (`ropes.md` §11): drawn each frame from the simulation.
        let mut rope_views = {
            let root = content.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            super::items::ropes::RopeViews::new(Box::new(move |raw: &str| {
                resolver.resolve(&root.join(raw)).map(|r| r.path)
            }))
        };
        // Weapons (`handheld-weapons.md`, `projectiles.md`): Y gives the
        // controlled human a revolver with 6 rounds, U a harpoon gun with
        // spears (aim with the Aim binding, fire with Shoot); X detonates
        // a debug explosion at the cursor.
        let mut body_particles = super::body_particles::BodyParticles::default();
        let mut weapon_fx = super::weapons::WeaponVisuals::default();
        let mut misc_fx = super::misc_items::MiscVisuals::default();
        let mut nests = super::nests::Nests::default();
        let mut singularities = super::singularities::Singularities::default();
        let find_file = {
            let root = content.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path)
        };
        // Ballast flora (`ballast-flora.md` §16–§17).
        let mut flora_fx = super::ballast_flora::FloraVisuals::default();
        // Repair tools (`repair-tool.md` §10): barrel and hit emitters,
        // the light of an active tool.
        let mut repair_fx = super::repair_tools::RepairToolVisuals::default();
        // Item repairs (`repair.md` §9): damage particles, the repair loop
        // and the broken-item icons.
        let mut repair_visuals = super::repair_visuals::RepairVisuals::default();
        let mut machine_particles = super::machine_particles::MachineParticles::default();
        let mut machine_rng = fastrand::Rng::new();
        let mut screen_flash = super::screen_flash::ScreenFlash::default();
        let mut kits: Vec<String> = Vec::new();
        // Pending explosions (`explosion`, XML) at the cursor of the moment
        // the command ran (simulation world space).
        let mut explosions: Vec<(String, [f32; 2])> = Vec::new();
        // Ticks for the bot trace (`RUST_LOG=info,ai_trace=debug`).
        let mut ai_trace_tick: u64 = 0;
        let mut items_read = Instant::now();
        // Read with the items, once per tick.
        let mut doors_read = Vec::new();
        let mut projectiles_read = Vec::new();
        let mut pace = super::pacing::Pace::default();
        let mut level_states = Vec::new();
        let mut visitors = super::npcs::Visitors::default();
        // Ticks per second for the FPS counter's physics line.
        let mut physics_ticks: u32 = 0;
        let mut physics_window = Instant::now();
        // The debug console (`debug-console.md`): in the sub editor's test
        // mode cheats need no `enablecheats` (§13). The `--dev` debug keys
        // run console lines (§18 decision 1), so there neither.
        let mut console = {
            let language = abyssal_l10n::fluent::Localizer::new(setup.settings.language.as_deref())
                .language()
                .original
                .to_owned();
            let window = crate::play::console::build(
                &content,
                &setup.settings,
                &language,
                size,
                matches!(setup.session, SessionMode::Test { .. }) || setup.dev,
                &setup.console_feed,
            )?;
            let overlay = crate::play::console::Overlay::new(
                &content.fonts,
                &language,
                size,
                &setup.settings,
                &content.install_root,
            );
            let texts = content.texts.store(&language);
            let mut console = super::console::ViewConsole::new(window, overlay, &content, &texts);
            setup.console_feed.recall_overlay(&mut console.overlay);
            console.recall(&setup.console_feed.kept.borrow().view, &mut sim);
            if setup.dev {
                setup.steam.borrow_mut().cheated();
            }
            console.window.core.set_remote(link.is_some());
            console
        };
        let mut lighting = console.lighting();
        // Texts of the console's debug drawing (`debugdraw`).
        let debug_texts = {
            let language = abyssal_l10n::fluent::Localizer::new(setup.settings.language.as_deref())
                .language()
                .original
                .to_owned();
            super::debug_draw::DebugTexts::new(
                &content.fonts,
                &language,
                size,
                &setup.settings,
                &content.install_root,
            )
        };
        let mut console_lines: Vec<&'static str> = Vec::new();
        // `ABYSSAL_HITCH_TOUR`: opens every interface in turn for the hitch
        // detector (`hitch_tour.rs`); its key presses join the input.
        let mut hitch_tour =
            super::hitch_tour::HitchTour::from_env(&mut sim, &content.prefabs, &health_binding);
        let mut tour_input: std::collections::VecDeque<InputEvent> = Default::default();
        // The mouse may rest since the last screen: the HUD starts with the
        // pointer where it is.
        tour_input.extend(input.pointer());
        // Which menus over the HUD were open in the last frame.
        let mut menus_were = [false; 6];
        // The mouse was on a GUI component in the last frame.
        let mut gui_mouse = false;
        // It was on a conversation or message box.
        let mut dialog_mouse = false;
        // It was on the chat or a report button above the campaign map.
        let mut chat_mouse = false;
        // Textures and fonts of every interface the round's items can open,
        // loaded in the background (`play/warm.rs`).
        let gui_warm = {
            let world = sim.world_mut();
            let mut q = world.query::<&abyssal_sim::sim::components::ItemRef>();
            let mut present: Vec<usize> = q.iter(world).map(|r| r.prefab).collect();
            present.sort_unstable();
            present.dedup();
            crate::play::warm::start_for(&content, &setup.settings, size, Some(&present))
        };
        let mut console_settings = setup.settings.clone();
        // The character `freecam` left, to return to (§10.5).
        let mut freecam_from: Option<EntityId> = None;
        let view_workers = item_views.workers();
        let hull_index: abyssal_core::collections::HashMap<EntityId, usize> = hull_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        loop {
            // The hitch detector's frame (`abyssal_core::hitch`), without the
            // wait for the next tick.
            let hitch_frame = tracing::trace_span!(
                target: "abyssal::hitch",
                "frame",
                thread = "client",
                budget_us = rate.tick().as_micros() as u64
            )
            .entered();
            if let Some(tour) = hitch_tour.as_mut() {
                tour.frame(&mut sim, controlled, &mut tour_input);
            }
            // Whoever gets the mouse now, the HUD or another menu, learns
            // where it is without waiting for the next move: else its cursor
            // stands where it last saw it, and a click goes there.
            let menus = [
                pause.blocks_input(),
                store.blocks_input(),
                services.is_open(),
                campaign_hud.blocks_input(),
                summary.is_some(),
                tab_menu.is_open(),
            ];
            if menus != menus_were {
                tour_input.extend(input.pointer());
            }
            menus_were = menus;
            loop {
                let received = match tour_input.pop_front() {
                    Some(ev) => Ok(ev),
                    None => input.try_recv(),
                };
                // Talking does not depend on who else wants the keys.
                if let (Ok(ev), Some(link)) = (&received, link.as_deref_mut()) {
                    link.voice.event(ev);
                }
                // Every part that draws a cursor follows the pointer, also
                // while another part takes the mouse.
                if let Ok(ev @ InputEvent::PointerMoved(p)) = &received {
                    char_hud.track_cursor(*p);
                    store.event(ev);
                    services.event(ev);
                    pause.event(ev);
                    campaign_hud.track_pointer(ev);
                }
                // The open console takes the keyboard (key releases still
                // reach the world) and the mouse over its window; F3 always.
                if let Ok(ev) = &received
                    && console.window.event(ev)
                    && !matches!(ev, InputEvent::Key { pressed: false, .. })
                {
                    continue;
                }
                // The open summary has the mouse and Escape; the character
                // walks on below it.
                if let (Ok(ev), Some(s)) = (&received, summary.as_mut())
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                {
                    s.event(ev);
                    let taken = match ev {
                        InputEvent::PointerMoved(p) => {
                            cursor = *p;
                            true
                        }
                        InputEvent::Button { button, pressed } => {
                            close_summary |= *button == MouseButton::Right && !*pressed;
                            *pressed
                        }
                        InputEvent::Key {
                            key: abyssal_ui::Key::Escape,
                            pressed: true,
                            ..
                        } => {
                            close_summary = true;
                            // After the crew died nothing closes it: the
                            // pause menu opens (`pause-menu.md` §2).
                            !campaign.game_over()
                        }
                        InputEvent::Wheel(_) => true,
                        _ => false,
                    };
                    if taken {
                        continue;
                    }
                }
                // Nobody is controlled while the camera has its moment.
                if let Ok(ev) = &received
                    && !pause.blocks_input()
                    && director.event(ev)
                {
                    held.clear();
                    continue;
                }
                // The hint box lies above the HUD.
                if let Ok(ev) = &received
                    && !pause.blocks_input()
                    && hints.event(ev)
                {
                    continue;
                }
                if let Ok(ev) = &received
                    && !pause.blocks_input()
                    && votes.event(ev)
                {
                    continue;
                }
                // The windows of mods lie above those of the machines.
                if let Ok(ev) = &received
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                    && mod_hud.event(ev)
                {
                    continue;
                }
                if let Ok(ev) = &received
                    && link.is_some()
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                    && ready.event(ev)
                {
                    continue;
                }
                if let Ok(ev) = &received
                    && link.is_some()
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                    && corner.event(ev)
                {
                    continue;
                }
                if let Ok(ev) = &received
                    && link.is_some()
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                    && !(services.is_open() || console.window.is_open())
                    && death.event(ev)
                {
                    continue;
                }
                // The chat stays above the map: the pointer, its clicks and
                // what is typed into it.
                if let Ok(ev) = &received
                    && campaign_hud.map_open()
                    && !pause.blocks_input()
                {
                    match ev {
                        InputEvent::PointerMoved(_) => crew_view.event(ev),
                        InputEvent::Button { .. } if chat_mouse && !dialog_mouse => {
                            crew_view.event(ev);
                            continue;
                        }
                        InputEvent::Wheel(_) if chat_mouse => {
                            crew_view.event(ev);
                            continue;
                        }
                        InputEvent::Text(_) | InputEvent::Key { .. }
                            if crew_view.has_text_focus() =>
                        {
                            crew_view.event(ev);
                            continue;
                        }
                        _ => {}
                    }
                }
                // The end-round button and the campaign map.
                if let Ok(ev) = &received
                    && !pause.blocks_input()
                    // A conversation above the map gets its clicks.
                    && !(dialog_mouse && matches!(ev, InputEvent::Button { pressed: true, .. }))
                    && campaign_hud.event(ev)
                {
                    continue;
                }
                // The store screen takes presses and the mouse while shown.
                if let Ok(ev) = &received {
                    if matches!(ev, InputEvent::Resized(..)) {
                        store.event(ev);
                    } else if store.blocks_input() && !pause.blocks_input() {
                        store.event(ev);
                        if store.captures(ev) {
                            continue;
                        }
                    }
                }
                if let Ok(ev) = &received
                    && (matches!(ev, InputEvent::Resized(..)) || !pause.blocks_input())
                    && services.event(ev)
                {
                    continue;
                }
                // The pause menu or its settings overlay takes presses and
                // the mouse while shown (`pause-menu.md` §4).
                let pause_input = pause.blocks_input();
                if let Ok(ev) = &received {
                    pause.event(ev);
                }
                if let Ok(ev) = &received
                    && !pause.captures(ev)
                {
                    // The open tab menu takes the mouse (`tab-menu.md` §2.5):
                    // only the top-left buttons above its blocker still get
                    // clicks.
                    let mouse = matches!(
                        ev,
                        InputEvent::PointerMoved(_)
                            | InputEvent::Button { .. }
                            | InputEvent::Wheel(_)
                    );
                    let blocked = tab_menu.is_open() && mouse;
                    let on_buttons = top_buttons.iter().any(|b| b.contains(cursor));
                    if !blocked {
                        inventory.event(ev);
                        machines.event(ev);
                        char_hud.event(ev);
                    }
                    if !blocked
                        || matches!(ev, InputEvent::PointerMoved(_))
                        || (on_buttons && !matches!(ev, InputEvent::Wheel(_)))
                    {
                        crew_view.event(ev);
                    }
                    tab_menu.event(ev);
                }
                match received {
                    Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => size = (w, h),
                    Ok(InputEvent::PointerMoved(p)) => {
                        if middle && setup.dev {
                            pan[0] += p[0] - cursor[0];
                            pan[1] += p[1] - cursor[1];
                        }
                        cursor = p;
                    }
                    Ok(InputEvent::Button { button, pressed }) => {
                        if button == MouseButton::Middle {
                            middle = pressed;
                        }
                        // Mouse buttons as binding names; a click is hit on
                        // release (`key-bindings.md` §3.2).
                        if let Some(code) = super::interaction::mouse_code(button) {
                            let was_down = mouse_down.contains(&code);
                            mouse_down.retain(|k| *k != code);
                            held.retain(|k| k != code);
                            if pressed {
                                mouse_down.push(code);
                            }
                            if pause_input {
                                // The pause menu's click, not the world's.
                            } else if pressed {
                                held.push(code.to_owned());
                            } else if was_down {
                                // Else a window took the press.
                                hits.push(code.to_owned());
                            }
                        }
                    }
                    Ok(InputEvent::Wheel(lines)) if !pause_input => wheel += lines,
                    Ok(InputEvent::Focused(false)) => {
                        // `pause-menu.md` §3.2 (release builds only).
                        if !setup.scripted {
                            let paused = console.window.is_open() || console.window.core.paused();
                            pause.focus_lost(paused);
                            if pause.blocks_input() {
                                inventory.cancel_drag();
                            }
                        }
                    }
                    Ok(InputEvent::Key {
                        key,
                        pressed,
                        code,
                        repeat,
                    }) => {
                        let escape = key == abyssal_ui::Key::Escape && pressed && !repeat;
                        if pause_input && pressed {
                            // `pause-menu.md` §2 with the menu or overlay
                            // shown: its prompt, the menu itself, or the
                            // overlay (unless a window keeps Escape).
                            if escape {
                                let focused =
                                    controlled.is_some_and(|c| sim.hud_conditions(c).focus);
                                let blocked = char_hud.window_open()
                                    || (controlled.is_some()
                                        && (inventory.window_open()
                                            || machines.is_open()
                                            || mod_hud.is_open()
                                            || focused));
                                pause.escape(blocked);
                            }
                            continue;
                        }
                        // A focused text box of an interface takes the
                        // keyboard (Escape only releases it).
                        if typing(&machines, &crew_view, &corner, &tab_menu, &death) {
                            continue;
                        }
                        // Escape released the chat input or closed the
                        // command interface.
                        if key == abyssal_ui::Key::Escape && pressed && crew_view.take_escape() {
                            continue;
                        }
                        // Or closes what the question after death has opened.
                        if key == abyssal_ui::Key::Escape && pressed && death.escape() {
                            continue;
                        }
                        // Escape closes the open tab menu (its own update,
                        // `tab-menu.md` §2.3), never the view.
                        if key == abyssal_ui::Key::Escape && pressed && tab_menu.is_open() {
                            continue;
                        }
                        if key == abyssal_ui::Key::Escape && pressed {
                            // Escape closes a health window first
                            // (`character-hud.md` §7.1).
                            if char_hud.close_window(&mut sim, controlled) {
                                continue;
                            }
                            // Escape closes a container window first, and
                            // releases an item that focuses the camera
                            // (periscope / turret): `pause-menu.md` §1 "item
                            // interface active", INT §14.3.
                            let focused = controlled.is_some_and(|c| sim.hud_conditions(c).focus);
                            if (inventory.window_open()
                                || machines.is_open()
                                || mod_hud.is_open()
                                || focused)
                                && let Some(id) = controlled
                            {
                                sim.select_item(id, None);
                                continue;
                            }
                            // Nothing else keeps it: the pause menu opens
                            // (`pause-menu.md` §2 case 11), never quits.
                            if escape {
                                pause.toggle();
                                if pause.blocks_input() {
                                    inventory.cancel_drag();
                                }
                            }
                            continue;
                        }
                        let Some(code) = code else { continue };
                        // Debug keys only with `--dev`, as console lines
                        // (`debug-console.md` §13, §18 decision 1). C, B,
                        // R, X, E and H are game keys while controlling.
                        let dev_line = (pressed && !repeat && setup.dev)
                            .then(|| super::console::dev_key_command(&code, controlled.is_some()))
                            .flatten();
                        if let Some(line) = dev_line {
                            console_lines.push(line);
                        }
                        // In the free camera a `--dev` key belongs to its
                        // debug command only: the crew keys (Z/X select
                        // row 0 without a controlled character,
                        // `crew-and-orders.md` §5.2) must not take it.
                        if pressed
                            && !repeat
                            && !super::console::dev_key_consumed(
                                setup.dev,
                                &code,
                                controlled.is_some(),
                            )
                        {
                            hits.push(code.clone());
                        }
                        held.retain(|k| *k != code);
                        if pressed {
                            held.push(code);
                        }
                    }
                    // A scripted step ends this frame's input (`--step
                    // wait:N` then spans N frames).
                    Ok(InputEvent::Barrier) => break,
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            // The pause menu's buttons and settings overlay (`pause-menu.md`
            // §7); "Main Menu" leaves the view (§12).
            let pause_dt = last_frame.elapsed().as_secs_f32();
            if let Some(s) = summary.as_mut().filter(|_| !pause.blocks_input()) {
                summary_shown += pause_dt;
                // Nobody closes it in a scripted run.
                let dismiss =
                    std::mem::take(&mut close_summary) || (setup.scripted && summary_shown > 2.0);
                let choice = s.update(pause_dt, dismiss);
                for sound_of in s.take_sounds() {
                    sound.play_ui(sound_of);
                }
                if let Some(choice) = choice {
                    use abyssal_ui::screens::round_summary::SummaryAction;
                    game_over_choice = match choice {
                        SummaryAction::Quit => Some(crate::play::flow::ViewAction::MainMenu),
                        SummaryAction::Load => Some(crate::play::flow::ViewAction::Retry),
                        SummaryAction::Close => None,
                    };
                    summary = None;
                }
            }
            {
                let mut rv = abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                };
                for s in store.update(pause_dt, &mut rv, &content.prefabs) {
                    sound.play_ui(s);
                }
                let hud = !console.hud_hidden && !director.active();
                let taught = crew_view.objectives_mut().all_done();
                if let Some(terminal) = machines.take_dock() {
                    campaign_hud.dock(&mut rv, terminal, taught);
                }
                if let Some(at) = campaign_hud.looked_at() {
                    campaign_hud.tell_outpost(at, services.on_map(&rv, at));
                }
                let (sounds, action) =
                    campaign_hud.frame(&mut rv, pause_dt, hud, events.talking(), taught);
                for s in sounds {
                    sound.play_ui(s);
                }
                for s in services.frame(&mut rv, pause_dt) {
                    sound.play_ui(s);
                }
                if end_action.is_none() {
                    end_action = action;
                }
                if services.take_reload() && end_action.is_none() {
                    let same = abyssal_world::campaign::TransitionKind::Same;
                    end_action = Some(crate::play::flow::ViewAction::EndRound(same));
                }
                if campaign_hud.take_giving_in()
                    && let Some(id) = controlled.take()
                {
                    rv.sim.set_character_input(id, None);
                    rv.sim.set_character_cursor(id, None);
                    rv.sim.set_controlled(None);
                }
                let notices = campaign_hud.notices(&mut rv);
                for line in &notices.lines {
                    char_hud.top_line(line);
                }
                for b in notices.boxes {
                    events.notify(&b, &content.map.missions);
                }
                if let Some(id) = &notices.ending {
                    let mut all = content.slideshows.iter();
                    match all.position(|s| s.identifier.eq_ignore_ascii_case(id)) {
                        Some(i) => {
                            let zoom = size.1 as f32 / 1080.0;
                            director.end_story(i, &rv, &camera, &mut sound, drift, zoom);
                        }
                        None => tracing::error!("the slideshow \"{id}\" does not exist"),
                    }
                }
                if notices.manage {
                    let tab = abyssal_ui::screens::harbor::Tab::Building;
                    services.manage(tab, &mut rv);
                }
                for (who, notice) in notices.messages {
                    if let Some(s) = char_hud.message_above(who, controlled, notice) {
                        sound.play_ui(s);
                    }
                }
            }
            // The crew is dead: the summary opens over the world, which goes
            // on (`round-flow.md` §13.1).
            if end_action == Some(crate::play::flow::ViewAction::CrewDead) {
                end_action = None;
                if let Some(round_content) = campaign.content.clone() {
                    let over = abyssal_world::campaign::round_end::game_over(
                        &round_content,
                        &mut abyssal_world::round::RoundView {
                            session: session.as_mut(),
                            records: &records,
                            sim: &mut sim,
                            info: &info,
                            level: &round_level,
                            campaign: &mut campaign,
                        },
                    );
                    tab_menu.close();
                    let shown =
                        crate::play::summary::show(Some(&over), &content, pause.settings(), size);
                    match shown {
                        Ok((mut ui, _)) => {
                            ui.event(&InputEvent::PointerMoved(cursor));
                            summary = Some(Box::new(ui));
                        }
                        Err(e) => {
                            tracing::error!("round summary: {e}");
                            game_over_choice = Some(crate::play::flow::ViewAction::MainMenu);
                        }
                    }
                }
            }
            if let SessionMode::SinglePlayerCampaign {
                friendly_outpost, ..
            } = setup.session
            {
                pause.set_session(SessionMode::SinglePlayerCampaign {
                    friendly_outpost,
                    crew_dead: campaign.crew_dead,
                    saving_disallowed: campaign.missions.disallow_saving(),
                });
            }
            let pause_frame = pause.update(pause_dt, &mut sound, &proxy);
            script_windows.frame(&mut sim, &mut pause, &pause_frame.events);
            plugin_windows.frame(&mut sim, &mut pause, &pause_frame.events);
            if pause_frame.quit_game {
                let _ = proxy.send_event(UserEvent::Exit(None));
                return Ok(());
            }
            let action = if pause_frame.quit_to_menu {
                Some(crate::play::flow::ViewAction::MainMenu)
            } else if pause_frame.to_editor {
                Some(crate::play::flow::ViewAction::Editor)
            } else if pause_frame.retry {
                Some(crate::play::flow::ViewAction::Retry)
            } else if pause_frame.save_quit && link.is_none() {
                Some(crate::play::flow::ViewAction::SaveAndQuit)
            } else if let Some(link) = link.as_deref_mut() {
                if pause_frame.end_round {
                    link.end_round();
                }
                if pause_frame.save_quit {
                    link.save_and_quit();
                }
                // Where the crew goes is the server's business.
                if let Some(crate::play::flow::ViewAction::EndRound(_)) = end_action.take() {
                    link.travel();
                }
                // The session goes on in the lobby.
                if pause_frame.server_lobby {
                    link.leave_round();
                    Some(crate::play::flow::ViewAction::ServerLobby)
                } else {
                    let over = link.frame(Some(&mut sim));
                    link.tell_steam(&mut setup.steam.borrow_mut());
                    let mut rv = abyssal_world::round::RoundView {
                        session: session.as_mut(),
                        records: &records,
                        sim: &mut sim,
                        info: &info,
                        level: &round_level,
                        campaign: &mut campaign,
                    };
                    for s in votes.frame(link, &mut rv, pause_dt) {
                        sound.play_ui(s);
                    }
                    let shift = campaign_hud.give_in_height();
                    let free = !campaign_hud.map_open();
                    for s in ready.frame(link, &rv, pause_dt, free, shift) {
                        sound.play_ui(s);
                    }
                    let now = super::corner::CornerFrame {
                        controls: controlled.is_some(),
                        hidden: controlled.is_some_and(|c| rv.sim.hud_conditions(c).hide_hud),
                        campaign_open: campaign_hud.map_open()
                            || store.blocks_input()
                            || services.is_open(),
                    };
                    let follow_sub = &mut camera_link.follow_sub;
                    for s in corner.frame(link, now, follow_sub, pause_dt) {
                        sound.play_ui(s);
                    }
                    let last = top_buttons.last().copied().unwrap_or_default();
                    let place = (crew_view.beside_notice(last), !console.hud_hidden && free);
                    let all = (&content, &mut services);
                    let dying = death.frame(link, &mut rv, all, place, pause_dt);
                    if dying.asks {
                        let (kind, seconds) = super::death::MUSIC;
                        sound.force_music(kind, Some(seconds));
                    }
                    if dying.hire {
                        services.find_character(&mut rv);
                    }
                    for s in dying.sounds {
                        sound.play_ui(s);
                    }
                    tab_menu.set_renaming(link);
                    if over == Some(Over::Ended) {
                        link.arrived(&rv, &setup.steam.borrow());
                    }
                    // The server's end of the round: its summary, then the lobby.
                    if over == Some(Over::Ended)
                        && let Some(s) = link.summary(&mut rv)
                        && let Ok((mut ui, _)) =
                            crate::play::summary::show(Some(&s), &content, pause.settings(), size)
                    {
                        tab_menu.close();
                        ui.event(&InputEvent::PointerMoved(cursor));
                        summary = Some(Box::new(ui));
                        round_over = true;
                        None
                    } else {
                        let next = link.loading() || link.round.is_some();
                        let left = round_over && (summary.is_none() || next);
                        (over.is_some() || left)
                            .then_some(crate::play::flow::ViewAction::ServerLobby)
                    }
                }
            } else if let Some(action) = game_over_choice.take().or_else(|| director.take_leave()) {
                Some(action)
            } else {
                // A round ends with a last look at the submarine.
                end_action.take().and_then(|action| {
                    let rv = abyssal_world::round::RoundView {
                        session: session.as_mut(),
                        records: &records,
                        sim: &mut sim,
                        info: &info,
                        level: &round_level,
                        campaign: &mut campaign,
                    };
                    director.end_round(action, &rv, &content, &camera, &mut sound, drift)
                })
            };
            if let Some(action) = action {
                let feed = &setup.console_feed;
                feed.keep(&console.window.core, &console.overlay);
                feed.kept.borrow_mut().view = console.switches();
                leaving = Some((pause.settings().clone(), size, action));
                super::scripts::end(&mut sim);
                sim_back = Some(sim);
                sound.leave_world();
                sound_slot = Some(sound);
                destination = director.take_picture();
                return Ok(());
            }
            if std::mem::take(&mut give_kit)
                && let Some(id) = controlled
            {
                super::inventory::give_test_kit(&mut sim, id);
            }
            if std::mem::take(&mut give_materials)
                && let Some(id) = controlled
            {
                super::machines::give_materials(&mut sim, id);
            }
            // The inventory interface takes the mouse first (§8.2, §8.5):
            // over it, or when a drag is released, the world sees no mouse
            // buttons.
            let frame_dt = last_frame.elapsed().as_secs_f32();
            last_frame = Instant::now();
            // The console (§3.1): new messages, bindings, F3/Escape, Tab,
            // Enter; then the commands it produced.
            {
                crate::play::console::drain(&mut console.window, setup.console_feed.log.as_ref());
                console.overlay.frame(frame_dt);
                let text_focus = typing(&machines, &crew_view, &corner, &tab_menu, &death);
                let sim_ref = &sim;
                let (window, lists) = console.parts();
                let out = window.update(frame_dt, text_focus, &|c| lists.get(sim_ref, c));
                for s in out.sounds {
                    sound.play_ui(s);
                }
                let mut invocations = out.invocations;
                for line in console_lines.drain(..) {
                    invocations.extend(console.window.core.execute(line));
                }
                // Before anything that a cheat brings can count.
                if link.is_none() {
                    let save = session.as_mut().and_then(|s| s.campaign_mut());
                    let mut seat = setup.steam.borrow_mut();
                    if super::cheating::follow(&mut seat, &mut console.window.core, save) {
                        let language = setup.settings.language.as_deref();
                        let language = abyssal_l10n::fluent::effective_language(language);
                        let texts = content.texts.store(language.original);
                        let text = |key: &str| {
                            { texts.get(key) }.map_or_else(String::new, abyssal_l10n::unescape)
                        };
                        let told = abyssal_world::campaign::round_state::Message {
                            header: text("CheatsEnabledTitle"),
                            text: text("CheatsEnabledDescription"),
                        };
                        let notice = abyssal_world::campaign::RoundNotice::Message(told);
                        campaign.notices.push(notice);
                    }
                }
                if let Some(link) = link.as_deref_mut() {
                    let cursor = camera.camera.screen_to_world(cursor, size);
                    let at = sim_point(cursor, drift);
                    link.console(&mut console.window.core, &invocations, at);
                }
                for inv in invocations {
                    let mut cx = super::console::Ctx {
                        sim: &mut sim,
                        content: &content,
                        controlled,
                        cursor: sim_point(camera.camera.screen_to_world(cursor, size), drift),
                        main_sub: sim_point(origin, drift),
                        view: [[0.0; 2], [size.0 as f32, size.1 as f32]]
                            .map(|p| sim_point(camera.camera.screen_to_world(p, size), drift)),
                        slot_item: inventory.hovered_item(),
                        settings: &mut console_settings,
                        settings_path: setup.settings_path.as_deref(),
                    };
                    let command_cursor = cx.cursor;
                    for action in console.run(&inv, &mut cx) {
                        use super::console::ViewAction as A;
                        match action {
                            A::Lighting(on) => {
                                lighting = on.unwrap_or(!lighting);
                                console.set_lighting(lighting);
                                console.window.core.toggled(
                                    "console-feature-lighting",
                                    lighting,
                                    abyssal_ui::console::colors::YELLOW,
                                );
                            }
                            A::Aberration => aberration = !aberration,
                            A::LosEye => place_eye = true,
                            A::Door => toggle_door = true,
                            A::AllDoors => {
                                doors_open = !doors_open;
                                all_doors = Some(doors_open);
                            }
                            A::BreakWalls => break_walls += 1,
                            A::FixWalls => fix_walls = true,
                            A::Fire => start_fire += 1,
                            A::Explosion(xml) => explosions.push((xml, command_cursor)),
                            A::Kit(k) if k == "K" => give_kit = controlled.is_some(),
                            A::Kit(k) if k == "M" => give_materials = controlled.is_some(),
                            A::Kit(k) => kits.push(k),
                            A::HealthKey(k) => fx_keys.push(k),
                            A::Spawned(id) => spawned.push(id),
                            A::Cycle => cycle_control = true,
                            A::Control(target) => {
                                if let Some(old) = controlled {
                                    sim.set_character_input(old, None);
                                    sim.set_character_cursor(old, None);
                                }
                                controlled = target;
                                sim.set_controlled(controlled);
                                if let Some(id) = controlled {
                                    sim.set_character_input(id, Some(Default::default()));
                                }
                            }
                            A::Objective(ops) => crew_view.debug_objectives(&ops),
                            A::CampaignTeleport => {
                                let core = &mut console.window.core;
                                let campaign = session.as_mut().filter(|s| s.campaign().is_some());
                                match campaign {
                                    Some(s) => {
                                        let on = !s.map_memory.teleport;
                                        s.map_memory.teleport = on;
                                        campaign_hud.refresh();
                                        let key = if on {
                                            "console-campaign-teleport-on"
                                        } else {
                                            "console-campaign-teleport-off"
                                        };
                                        core.say(key, &[], abyssal_ui::console::colors::WHITE);
                                    }
                                    None => core.fail("console-no-campaign", &[]),
                                }
                            }
                            A::OpenStore(key) => {
                                let rv = abyssal_world::round::RoundView {
                                    session: session.as_mut(),
                                    records: &records,
                                    sim: &mut sim,
                                    info: &info,
                                    level: &round_level,
                                    campaign: &mut campaign,
                                };
                                match store.open(key.as_deref(), &rv, &content.prefabs) {
                                    Ok(k) => tracing::info!("store \"{k}\" opened"),
                                    Err(e) => tracing::warn!("abyssal.store: {e}"),
                                }
                            }
                            A::FreeCam => {
                                use abyssal_ui::console::colors;
                                let core = &mut console.window.core;
                                let next = match controlled {
                                    Some(id) => {
                                        freecam_from = Some(id);
                                        core.say("console-freecam-on", &[], colors::YELLOW);
                                        None
                                    }
                                    None => {
                                        let back = freecam_from.take().filter(|id| {
                                            sim.character_health(*id).is_some_and(|h| !h.dead)
                                        });
                                        if back.is_some() {
                                            core.say("console-freecam-off", &[], colors::YELLOW);
                                        } else {
                                            core.say(
                                                "console-freecam-lost-character",
                                                &[],
                                                colors::RED,
                                            );
                                        }
                                        back
                                    }
                                };
                                if let Some(old) = controlled {
                                    sim.set_character_input(old, None);
                                    sim.set_character_cursor(old, None);
                                }
                                controlled = next;
                                sim.set_controlled(controlled);
                                if let Some(id) = controlled {
                                    sim.set_character_input(id, Some(Default::default()));
                                }
                            }
                        }
                    }
                }
                // Fire editing: a click starts a fire at the cursor (§10.4).
                if console.edit_fire()
                    && hits.iter().any(|h| h.eq_ignore_ascii_case("PrimaryMouse"))
                {
                    start_fire += 1;
                }
            }
            let to_world_drag = inventory.dragging()
                && controlled
                    .and_then(|id| sim.interaction(id))
                    .is_some_and(|v| v.selected.is_none());
            machines.set_on_inventory(inventory.mouse_on_slot());
            machines.follow_catalog(
                &mut abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                },
                frame_dt,
            );
            let machine_out = machines.update(
                &mut sim,
                controlled,
                &content.prefabs,
                inventory.item_hud_area(),
                frame_dt,
            );
            for s in &machine_out.sounds {
                sound.play_ui(*s);
            }
            for (s, at) in machines.take_sounds() {
                world_audio.play_at(&s, at, sound.engine());
            }
            // Connection panel sounds (`wiring.md` §5.10).
            for (tag, at) in machines.take_tag_sounds() {
                world_audio.play_tag_at(&tag, at, sound.engine());
            }
            // Low-voltage light zaps (`light-component.md` §13).
            for (tag, at) in item_views.light_zap_sounds(&sim, &content.prefabs) {
                world_audio.play_tag_at(&tag, at, sound.engine());
            }
            world_audio.rewire_loop(machines.rewire_loop(&sim), sound.engine());
            inventory.set_machine_context(machines.embedded(), machines.frames());
            inventory.set_seed_slot(machines.seed_slot());
            machines.set_dragged(inventory.hud_mut().dragged().first().copied());
            // HUD hiding by the selected item (`turret-hud.md` §2.2): a
            // controller that hides the HUD hides the own inventory (H) and
            // locks its input (L).
            let hud_conditions = controlled
                .map(|c| sim.hud_conditions(c))
                .unwrap_or_default();
            // C stunned (a ragdolled character reads stun 1) or dead: no own
            // inventory at all past 0.1 s of stun, and no inventory input
            // while stunned (`character-hud.md` §4 table, IH §2.12).
            let (stun, alive) = controlled
                .and_then(|id| sim.character(id))
                .map(|(c, _)| (c.stun_value(), c.alive))
                .unwrap_or((0.0, true));
            inventory.set_hud_hiding(
                hud_conditions.hide_hud || stun > 0.1 || !alive,
                hud_conditions.locked || stun > 0.0 || !alive,
            );
            inventory.set_treat_target(char_hud.treat_target());
            inventory.set_health_panel(char_hud.health_panel());
            let hud = inventory.update(&mut sim, controlled, &content.prefabs, frame_dt);
            if inventory.take_treated() {
                char_hud.start_treatment_cooldown();
            }
            for key in inventory.take_complaints() {
                char_hud.complain(key);
            }
            if let Some(why) = inventory.take_refused()
                && let Some(s) = char_hud.treatment_refused(why)
            {
                sound.play_ui(s);
            }
            if machine_out.close
                && !hud.mouse_on_inventory
                && let Some(id) = controlled
            {
                sim.select_item(id, None);
            }
            for s in &hud.sounds {
                sound.play_ui(*s);
            }
            if hud.close_window
                && let Some(id) = controlled
            {
                sim.select_item(id, None);
            }
            if hud.open_prosthetics && char_hud.open_prosthetics(&mut sim, controlled) {
                hints.prosthetics_opened();
            }
            // The character HUD (`character-hud.md` §4): its model, the
            // health bar, portrait and window input.
            inventory.set_health_window_open(char_hud.window_open());
            char_hud.set_inventory_top(inventory.inventory_top());
            char_hud.update_plant_info(&mut sim, controlled, &content.prefabs);
            let hud_out = char_hud.update(
                &sim,
                controlled,
                &content.prefabs,
                &content.characters,
                &camera.camera,
                size,
                drift,
                (
                    // Any GUI under the mouse (event dialogs, crew list,
                    // orders, windows as of the last frame; the tab menu and
                    // the end-round controls): the cursor shows instead of a
                    // held weapon's or turret's crosshair (§13.3).
                    hud.mouse_on_inventory
                        || gui_mouse
                        || tab_menu.is_open()
                        || campaign_hud.mouse_on_ui(),
                    inventory.dragging(),
                    inventory.slot_selected(),
                ),
                &|id| character_views.portrait(id),
                frame_dt,
            );
            char_hud.apply(&mut sim, controlled);
            for s in &hud_out.sounds {
                sound.play_ui(*s);
            }
            let on_ui = hud.mouse_on_inventory || gui_mouse || tab_menu.is_open();
            let linked =
                char_hud.update_link_tool(&mut sim, controlled, &content.prefabs, on_ui, frame_dt);
            if let Some(s) = linked {
                sound.play_ui(s);
            }
            char_hud.update_placing(&sim, controlled);
            // The crew HUD (`crew-and-orders.md` §15 tick placement: switch
            // keys, command interface, chat box, crew list, reports).
            if link.is_some() && sim.controlled() != controlled {
                // On a server it is the server that gives and takes characters.
                char_hud.close_window(&mut sim, controlled);
                controlled = sim.controlled();
            }
            if sim.controlled() != controlled {
                sim.set_controlled(controlled);
            }
            for s in crew_view.sim_events(&mut sim) {
                sound.play_ui(s);
            }
            let fires_now = sim.fires();
            crew_view.set_under_map(campaign_hud.map_open());
            crew_view.set_on_inventory(hud.mouse_on_inventory);
            if let Some(link) = link.as_deref() {
                crew_view.set_notice(link.respawn_notice());
            }
            crew_view.set_fight(&sim, &campaign.missions);
            let crew_out = crew_view.update(
                &mut sim,
                &content.prefabs,
                char_hud.window_open(),
                true,
                &fires_now,
                &|id| character_views.portrait(id),
                frame_dt,
            );
            for s in &crew_out.sounds {
                sound.play_ui(*s);
            }
            chat_mouse = campaign_hud.map_open() && crew_out.mouse_on_ui;
            if crew_out.command_open {
                // Number keys belong to the command interface (§7.11).
                hits.retain(|h| !(h.len() == 2 && h.starts_with('D')));
            }
            // Switching (§5.3–§5.4): the old character keeps its state and
            // stops (AI hook: the original resets its AI and lets it take
            // over); the camera glides to the new one.
            if let Some(id) = crew_out.switch_to
                && Some(id) != controlled
                && link.is_none()
            {
                if let Some(old) = controlled {
                    sim.set_character_input(old, None);
                    sim.set_character_cursor(old, None);
                }
                char_hud.close_window(&mut sim, controlled);
                controlled = Some(id);
                sim.set_controlled(controlled);
                sim.set_character_input(id, Some(Default::default()));
                tracing::info!("controlling character {}", id.0);
            }
            // The controlled character lives on in another body (a husk, an
            // effect's replacement).
            for (from, to) in sim.take_control_transfers() {
                if controlled == Some(from) && sim.character(to).is_some() {
                    char_hud.close_window(&mut sim, controlled);
                    sim.set_character_input(from, None);
                    controlled = Some(to);
                    sim.set_controlled(controlled);
                    sim.set_character_input(to, Some(Default::default()));
                }
            }
            // Nobody is controlled while the camera is with the boss.
            if end_scenes.holds_camera() {
                if let Some(id) = controlled.take() {
                    end_scenes.remember(id);
                    sim.set_character_input(id, None);
                    sim.set_character_cursor(id, None);
                    sim.set_controlled(None);
                }
            } else if let Some(id) = end_scenes.give_back()
                && controlled.is_none()
                && sim.character(id).is_some()
            {
                controlled = Some(id);
                sim.set_controlled(controlled);
                sim.set_character_input(id, Some(Default::default()));
            }
            // The info tab menu (`tab-menu.md` §2.2, §2.5): after the crew
            // HUD; while open, C gets no gameplay input and the camera
            // stays.
            tab_menu.update_campaign(
                &abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                },
                crew_out.toggle_tab_menu,
            );
            tab_menu.set_fight(&sim, &campaign.missions);
            let tab = tab_menu.update(
                &mut sim,
                &|id| character_views.portrait(id),
                typing(&machines, &crew_view, &corner, &tab_menu, &death),
                console.window.is_open()
                    || console.window.core.paused()
                    || pause.pauses_game()
                    || campaign_hud.map_open(),
                console.hud_hidden,
                crew_out.toggle_tab_menu,
                frame_dt,
            );
            for s in &tab.sounds {
                sound.play_ui(*s);
            }
            if let Some((who, name)) = &tab.rename {
                super::tab_campaign::rename(&sim, &mut campaign, *who, name);
            }
            if !tab.money.is_empty() {
                let mut rv = abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                };
                super::tab_campaign::move_money(&mut rv, &tab.money);
            }
            if tab.open {
                hits.clear();
                held.clear();
            }
            // Scripted events: message boxes, dialog, objectives,
            // highlights; a dialog locks the controls (`event-actions.md`).
            let event_out = events.frame(
                &mut sim,
                controlled,
                &mut crew_view,
                &mut inventory,
                &mut machines,
                frame_dt,
                cursor,
                size,
                &mut hits,
                &mut held,
                &|id| character_views.portrait(id),
            );
            for s in &event_out.sounds {
                sound.play_ui(*s);
            }
            // What can be taken back with the catalog in hand.
            back_due -= frame_dt;
            if back_due <= 0.0 {
                back_due = 0.1;
                to_take_back = controlled.map_or_else(Vec::new, |c| sim.things_to_take_back(c));
            }
            let mut shining = events.highlighted_items().to_vec();
            shining.extend(&to_take_back);
            item_views.set_external_highlights(&shining);
            // Campaign NPC services (`npc-interactions.md` §4.2, §5.3).
            super::npcs::apply_service(
                event_out.service.clone(),
                &mut store,
                &mut services,
                &mut abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                },
                &content.prefabs,
                setup.settings.language.as_deref(),
            );
            let question_mouse = mod_hud.mouse_on()
                || votes.mouse_on()
                || ready.mouse_on()
                || corner.mouse_on()
                || death.mouse_on()
                || hints.mouse_on();
            let ui_mouse = event_out.mouse_on_ui
                || hud.mouse_on_inventory
                || hud.mouse_on_window
                || hud.clear_inputs
                || machine_out.mouse_on_ui
                || hud_out.mouse_on_hud
                || crew_out.mouse_on_ui
                || crew_out.command_open
                || tab.open
                || question_mouse;
            dialog_mouse = event_out.mouse_on_ui;
            gui_mouse = event_out.mouse_on_ui
                || hud.mouse_on_window
                || machine_out.mouse_on_ui
                || hud_out.mouse_on_hud
                || crew_out.mouse_on_ui
                || crew_out.command_open
                || question_mouse;
            if ui_mouse {
                hits.retain(|h| {
                    !h.eq_ignore_ascii_case("PrimaryMouse")
                        && !h.eq_ignore_ascii_case("SecondaryMouse")
                });
            }
            let now = Instant::now();
            // An open console or the `pause` flag pauses the world (§3.5),
            // so do the pause menu and its settings overlay
            // (`pause-menu.md` §4) and the campaign map (`round-flow.md`
            // §7.1).
            // A server does not wait for one player.
            let paused = link.is_none()
                && (console.window.is_open()
                    || console.window.core.paused()
                    || pause.pauses_game()
                    || campaign_hud.pauses_game(events.talking())
                    || director.pauses());
            let elapsed = if paused {
                0.0
            } else {
                now.duration_since(last).as_secs_f64()
            };
            let ticks = clock.advance(elapsed);
            // Items change with the ticks, and by the player's hand between
            // them: what is moved shows one tick later at most.
            let reread_items = ticks > 0 || items_read.elapsed().as_secs_f32() >= step;
            if reread_items {
                items_read = Instant::now();
            }
            // The next hint, or the end of the open one.
            let mut hint_sounds = Vec::new();
            let helped = campaign.helped.take().map(|f| {
                let text = |k: &str| crew_view.game_text(k);
                let prefab = content.factions.get(&f);
                prefab.map_or(f, |p| super::tab_campaign::faction_name(p, &text))
            });
            let checkpoint = super::hints::checkpoint(&abyssal_world::round::RoundView {
                session: session.as_mut(),
                records: &records,
                sim: &mut sim,
                info: &info,
                level: &round_level,
                campaign: &mut campaign,
            });
            let exits = [
                (campaign.available.at_start, round_level.start_outpost),
                (campaign.available.at_end, round_level.end_outpost),
            ];
            let ticked = hints.frame(
                &sim,
                &content,
                pause.gameplay(),
                &super::hints::HintFrame {
                    dt: frame_dt,
                    paused,
                    controlled: controlled.filter(|_| !director.active()),
                    objectives: !crew_view.objectives_mut().segments.is_empty(),
                    hits: &hits,
                    held: &held,
                    mouse_on_ui: ui_mouse,
                    command_open: crew_out.command_open,
                    tab_open: tab.open,
                    map_open: campaign_hud.map_open(),
                    health_open: char_hud.window_open(),
                    outpost: round_level
                        .level
                        .as_ref()
                        .is_some_and(|l| l.level_type == abyssal_world::level::LevelType::Outpost),
                    transition: campaign.available.kind,
                    at_outpost: exits.map(|(at, outpost)| at && outpost.is_some()),
                    checkpoint,
                    helped: helped.as_deref(),
                },
                char_hud.hint_affliction(),
                &mut hint_sounds,
            );
            for s in hint_sounds {
                sound.play_ui(s);
            }
            for (id, action) in ticked {
                pause.change_gameplay(|g| super::hints::apply(g, &id, action));
            }
            if let Some(c) = controlled
                && let Some(order) = hints.take_order(&sim, &content, c)
            {
                sim.set_character_order(c, order, true);
            }
            if paused {
                // Nothing reaches the world while paused.
                hits.clear();
                super::scripts::update(&mut sim, frame_dt, true);
            }
            super::scripts::exchange(&mut sim, link.as_deref_mut());
            super::scripts::show(&mut sim, &mut console);
            camera.resize(size);
            last = now;
            // Over a reactor or steering area the movement keys drive the
            // interface (`machine-interfaces.md` §2.6).
            let controls_off = machine_out.disable_controls || mod_controls_off;
            let is = |b: &str| held.iter().any(|k| k.eq_ignore_ascii_case(b));
            // The Health key goes to the own health HUD before the
            // interaction update (`character-hud.md` §7.1).
            if ticks > 0 {
                let hit = hits.iter().any(|h| h.eq_ignore_ascii_case(&health_binding));
                if char_hud.health_key(&mut sim, controlled, hit) {
                    hits.retain(|h| !h.eq_ignore_ascii_case(&health_binding));
                }
            }
            if ticks > 0 && hits.iter().any(|h| h.eq_ignore_ascii_case(&toggle_run)) {
                runs = !runs;
            }
            // What the last of the ticks left, read beside its sounds.
            let mut read_ahead = None;
            for tick in 1..=ticks {
                // The movement bindings, and the arrow keys as well.
                let axis = |a: bool, b: bool| f32::from(u8::from(a)) - f32::from(u8::from(b));
                let direction = [
                    axis(is(&right) || is("Right"), is(&left) || is("Left")),
                    axis(is(&up) || is("Up"), is(&down) || is("Down")),
                ];
                if let Some(id) = controlled {
                    let movement = abyssal_sim::sim::characters::MovementInput {
                        left: !controls_off && (is(&left) || is("Left")),
                        right: !controls_off && (is(&right) || is("Right")),
                        up: !controls_off && (is(&up) || is("Up")),
                        down: !controls_off && (is(&down) || is("Down")),
                        run: is(&run_key) || runs,
                        crouch: is(&crouch_key),
                        ragdoll: is(&ragdoll_key),
                    };
                    sim.set_character_input(id, Some(movement));
                    let aim = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    sim.set_character_cursor(id, (!director.active()).then_some(aim));
                    let world_held = |b: &str| {
                        !(ui_mouse
                            && (b.eq_ignore_ascii_case("PrimaryMouse")
                                || b.eq_ignore_ascii_case("SecondaryMouse")))
                            && is(b)
                    };
                    // The fire mode keys change what an aimed sprayer covers
                    // (`decals.md` §8.3).
                    if world_held(&aim_binding)
                        && let Some(sprayer) = sim.held_sprayer(id)
                    {
                        for (key, up) in nozzle_keys.iter().zip([true, false]) {
                            if hits.iter().any(|h| h.eq_ignore_ascii_case(key)) {
                                sim.turn_nozzle(sprayer, up);
                            }
                        }
                    }
                    // Something that is to be put up is moved back and
                    // mirrored with the wheel or other keys.
                    let pressed = placing_keys.each_ref().map(|key| {
                        let hit = match key.to_ascii_lowercase().as_str() {
                            "mousewheelup" => wheel > 0.0,
                            "mousewheeldown" => wheel < 0.0,
                            _ => hits.iter().any(|h| h.eq_ignore_ascii_case(key)),
                        };
                        (hit && !ui_mouse, world_held(key))
                    });
                    placing.update(&mut sim, id, pressed, 1.0 / 60.0);
                    let mut input = interaction_keys.input(&world_held, &hits);
                    // Over the inventory (unless an item is dragged to the
                    // world) the cursor counts as over UI (`interaction.md`
                    // §4.1).
                    input.cursor_over_ui = ui_mouse && !to_world_drag;
                    // Label mode (`interaction.md` §4.6).
                    input.label_mode = char_hud.label_mode();
                    input.label_focus = char_hud.label_focus();
                    sim.set_interaction_input(id, input);
                }
                // Hits count for one tick.
                hits.clear();
                // Camera input of this tick (`camera.md` §3); the camera
                // updates after the simulation tick (step 11).
                let camera_ui = CameraUi {
                    cursor,
                    cursor_over_ui: ui_mouse,
                    slot_selected: inventory.slot_selected() && !to_world_drag,
                    in_sub_inventory: hud.mouse_on_window,
                    health_window: char_hud.window_open(),
                    command_open: crew_out.command_open,
                    talking: events.talking(),
                    interface_open: inventory.window_open() || machines.is_open(),
                    text_focus: typing(&machines, &crew_view, &corner, &tab_menu, &death),
                    direction: if controlled.is_some() {
                        [0.0; 2]
                    } else {
                        direction
                    },
                    fast: is("LeftShift"),
                    slow: is("LeftControl"),
                    keep_position: is("F"),
                    wheel: std::mem::take(&mut wheel),
                    pan: std::mem::take(&mut pan),
                };
                // Debug water edit at the cursor (the original's cheat rate).
                if break_walls > 0 {
                    break_walls -= 1;
                    // Debug: a small explosion's structure damage at the
                    // cursor (wall-damage.md §4.4).
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    let hit = sim.damage_walls_in_range(&abyssal_sim::sim::RangedDamage::new(
                        at, 80.0, 60.0,
                    ));
                    tracing::info!("wall damage at {at:?}: {} walls hit", hit.len());
                    let tags_of = |id: EntityId| structure_tags(&sim, &content.prefabs, id);
                    world_audio.wall_hits(&hit, at, &tags_of, sound.engine());
                }
                if let Some(open) = all_doors.take() {
                    let n = sim.set_all_doors(open);
                    tracing::info!("{n} doors set to open = {open}");
                }
                if std::mem::take(&mut fix_walls) {
                    sim.fix_all_walls();
                    tracing::info!("all walls repaired");
                }
                if std::mem::take(&mut toggle_door) {
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    match sim.toggle_door_at(at, 100.0) {
                        Some(open) => tracing::info!("door at {at:?}: open = {open}"),
                        None => tracing::info!("no door to toggle at {at:?}"),
                    }
                }
                if start_fire > 0 {
                    start_fire -= 1;
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    match sim.start_fire(at, None) {
                        Some(id) => tracing::info!("fire {id} started at {at:?}"),
                        None => tracing::info!("no fire at {at:?} (not in a dry hull)"),
                    }
                }
                // `editwater`: the mouse buttons (§10.4); with `--dev` also
                // F/G held with the free camera (G is `Grab` while
                // controlling).
                let mut edit = 0.0;
                if setup.dev && controlled.is_none() {
                    edit += f32::from(u8::from(is("F"))) - f32::from(u8::from(is("G")));
                }
                if console.edit_water() {
                    edit += f32::from(u8::from(is("PrimaryMouse")))
                        - f32::from(u8::from(is("SecondaryMouse")));
                }
                if edit != 0.0 {
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    sim.edit_water(at, edit * 100_000.0 * step);
                }
                for (species, at) in std::mem::take(&mut spawns) {
                    let at = sim_point(camera.camera.screen_to_world(at, size), drift);
                    // `spawn human` (§10.5): a random job with its items; it
                    // joins the crew, control stays (`crew-and-orders.md`
                    // §2.2, the user's decision).
                    let result = if species == "human" {
                        sim.spawn_crew_human(&content.characters, at)
                    } else {
                        sim.spawn_character(&content.characters, species, at)
                    };
                    match result {
                        Ok(id) => {
                            tracing::info!("spawned {species} {} at {at:?}", id.0);
                            spawned.push(id);
                        }
                        Err(e) => tracing::warn!("cannot spawn {species}: {e}"),
                    }
                }
                if std::mem::take(&mut cycle_control) {
                    if let Some(old) = controlled {
                        sim.set_character_input(old, None);
                        sim.set_character_cursor(old, None);
                    }
                    let next = match controlled {
                        None => 0,
                        Some(c) => spawned.iter().position(|&s| s == c).map_or(0, |i| i + 1),
                    };
                    controlled = spawned.get(next).copied();
                    match controlled {
                        Some(id) => tracing::info!("controlling character {}", id.0),
                        None => tracing::info!("free camera"),
                    }
                }
                for key in std::mem::take(&mut kits) {
                    if let Some(id) = controlled {
                        super::weapons::give_kit(&mut sim, id, &key);
                    }
                }
                // Every pending explosion, where the cursor was when its
                // command ran (the console pauses the view, so the cursor
                // may have moved on before this tick).
                for (xml, at) in std::mem::take(&mut explosions) {
                    sim.explode_at(&xml, at, controlled);
                    tracing::info!("debug explosion at {at:?}");
                }
                for key in std::mem::take(&mut fx_keys) {
                    health_fx.debug_key(&mut sim, controlled, &key);
                }
                particles.update(&env, step, particle_limit);
                console.tick(&mut sim);
                {
                    let _hitch = tracing::trace_span!(target: "abyssal::hitch", "sim").entered();
                    let started = Instant::now();
                    if let Some(link) = link.as_deref_mut() {
                        link.look_at(sim_point(camera.camera.position, drift));
                        link.before_tick(&mut sim);
                    }
                    let eye = abyssal_render::world::Camera {
                        position: sim_point(camera.camera.position, drift),
                        ..camera.camera
                    };
                    mod_hud.before_tick(&mut sim, &eye, size);
                    sim.tick();
                    super::scripts::update(&mut sim, step, false);
                    pace.tick(started.elapsed());
                }
                if sim.ticks() == SETTLED {
                    crate::memory::workers_hand_back();
                }
                if end_action.is_none() {
                    let mut rv = abyssal_world::round::RoundView {
                        session: session.as_mut(),
                        records: &records,
                        sim: &mut sim,
                        info: &info,
                        level: &round_level,
                        campaign: &mut campaign,
                    };
                    if let Some(link) = link.as_deref_mut() {
                        link.after_tick(&mut rv, step);
                    }
                    end_action = super::campaign::CampaignHud::tick(&mut rv, step);
                }
                ai_trace_tick += 1;
                physics_ticks += 1;
                if ai_trace_tick.is_multiple_of(60) && session.is_some() {
                    visitors.watch(&sim, &content.prefabs, info.main_sub);
                }
                if ai_trace_tick.is_multiple_of(60)
                    && tracing::enabled!(target: "ai_trace", tracing::Level::DEBUG)
                {
                    trace_bots(&sim, controlled, ai_trace_tick / 60);
                }
                crew_view.tick(&sim, step);
                // Item sprite states after the tick (`item-sprites.md` §4.1).
                item_views.tick(
                    &sim,
                    &content.prefabs,
                    view_rect(&camera.camera, size),
                    step,
                );
                health_fx.tick(&mut sim, controlled);
                events.note_hits(&mut sim, &content.characters);
                drift = sub_drift(&sim, &sub_positions);
                let weapon_events = sim.take_weapon_events();
                // Turret HUD flashes start with `PickItemFail`
                // (`turret-hud.md` §11).
                if turret_views.tick(&mut sim, &weapon_events, step, controlled) {
                    sound.play_ui(abyssal_ui::UiSound::PickItemFail);
                }
                inventory.set_turret(&sim, &content.prefabs, turret_views.hud());
                label_views.tick(step);
                char_hud.set_turret_aim(turret_views.aim());
                let noise = |x: f32, y: f32| level_noise.sample(x, y);
                let end_scene = campaign.missions.end_scene();
                super::end_scene::EndScenes::shake(end_scene.as_ref(), &mut camera, &noise);
                if let Some(s) = &end_scene {
                    end_scenes.eyes(s, &mut sim);
                }
                if let (Some(v), Some(c)) = (&mut level_view, controlled) {
                    let strength = sim.collapse_strength(c);
                    let me = sim.character_brief(c);
                    let at = me
                        .as_ref()
                        .and_then(|b| sim.physics().submarine_world_position(b.sub?))
                        .or(me.map(|b| b.position))
                        .unwrap_or_default();
                    end_scenes.pulled(strength, at, step, &mut camera, &mut v.effects, &noise);
                }
                // What a psychosis shows the player (`afflictions.md` §7.3).
                let [x, y, w, h] = sim_rect(view_rect(&camera.camera, size), drift);
                if let Some(blow) = sim.tick_psychosis(controlled, [x, x + w, y - h, y]) {
                    camera.imagined_blow(blow.shake, blow.spin);
                    world_audio.damage_sound_at(
                        "StructureBlunt",
                        blow.damage,
                        blow.position,
                        super::audio::DAMAGE_RANGE,
                        sound.engine(),
                    );
                }
                screen_flash.take(&weapon_events, sim_point(camera.camera.position, drift));
                camera_link.tick(
                    &mut camera,
                    &mut sim,
                    controlled,
                    &camera_ui,
                    &weapon_events,
                    drift,
                    size,
                    step,
                );
                // The level's look (`level-rendering.md` §3).
                let mut level_flash = false;
                if let Some(v) = &mut level_view {
                    if let Some(c) = campaign.missions.end_scene().and_then(|s| s.collapse) {
                        v.effects.set_collapse(c.strength, c.origin);
                    }
                    let centre = sim_point(camera.camera.position, drift);
                    if let Some(o) = &mut level_objects {
                        sim.read_level_objects(&mut level_states);
                        o.set_states(&mut level_states);
                    }
                    let flow = level_objects.as_ref().map_or([0.0; 2], |o| o.flow(centre));
                    level_flash = v.effects.tick(
                        step,
                        flow,
                        &mut |a, b| a + (b - a) * level_rng.f32(),
                        &|x, y| level_noise.sample(x, y),
                    );
                }
                if let Some(v) = &mut level_view {
                    let scene = campaign.missions.end_scene();
                    let boss = scene
                        .and_then(|s| sim.character_brief(s.boss?))
                        .filter(|b| !b.removed)
                        .map(|b| draw_point(b.position, drift));
                    let g = &setup.settings.graphics;
                    let out = end_scenes.tick(
                        scene,
                        boss,
                        abyssal_font::GuiScale::new(size.0, size.1, g.hud_scale, g.inventory_scale)
                            .y_scale,
                        step,
                        &mut camera,
                        &mut v.effects,
                        &mut |a, b| a + (b - a) * level_rng.f32(),
                    );
                    level_flash |= out.flash;
                    if let Some(tag) = &out.sound {
                        world_audio.play_tag_everywhere(tag, sound.engine());
                    }
                    if out.music {
                        music.refresh();
                        sound.refresh_music();
                    }
                }
                if let Some(b) = &mut backdrop {
                    b.tick(level_view.as_ref().map(|v| v.effects.velocity()), step);
                }
                let feats = sim.take_feats();
                if !feats.is_empty() {
                    setup.steam.borrow().feats(&feats);
                }
                let interaction_events = sim.take_interaction_events();
                let health_events = sim.take_health_events();
                let character_events = sim.take_character_events();
                let item_contacts = sim.take_item_contacts();
                let wall_events = sim.drain_wall_events();
                let bodies = super::body_particles::BodyEvents {
                    health: &health_events,
                    characters: &character_events,
                    items: &item_contacts,
                };
                let failed_doors = door_shakes.tick(&sim, &interaction_events, step);
                let mut hud_sounds = Vec::new();
                char_hud.tick(
                    &mut sim,
                    controlled,
                    &content.prefabs,
                    &weapon_events,
                    &interaction_events,
                    health_fx.attacked(),
                    &mut hud_sounds,
                    drift,
                );
                hud_sounds.extend(char_hud.husk_messages(&sim, &health_events, controlled));
                for s in hud_sounds {
                    sound.play_ui(s);
                }
                // Everything that happened is taken before anybody looks: from
                // here on the simulation stands still, and the sounds are made
                // beside the particles.
                let heard = super::audio::TickSounds::take(&mut sim);
                let misc_events = sim.take_misc_events();
                let flora_events = sim.take_ballast_flora_events();
                let ice_impacts = sim.take_level_ice_impacts();
                let level_wall_events = sim.take_level_wall_events();
                let repair_events = sim.take_repair_tool_events();
                let failed_repairs = sim.take_repair_events();
                let fire_steam = sim.take_fire_steam();
                let people = abyssal_sim::sim::characters::snapshot(sim.world());
                let flow = abyssal_sim::sim::water::flow_view(sim.world());
                let audio_inputs = super::audio::TickInputs {
                    controlled,
                    view_centre: sim_point(camera.camera.position, drift),
                    prefabs: &content.prefabs,
                    characters: &content.characters,
                    weapon_events: &weapon_events,
                    interaction_events: &interaction_events,
                    failed_doors: &failed_doors,
                    wall_events: &wall_events,
                    bodies,
                    people: &people,
                    flow: &flow,
                };
                let engine = sound.engine();
                let seen = &sim;
                let sounds = || world_audio.tick(seen, heard, &audio_inputs, engine);
                // The frame that follows the last tick shows its items.
                let mut reading = || {
                    (tick == ticks).then(|| {
                        item_views.read_ahead(seen);
                        (seen.doors(), seen.projectiles())
                    })
                };
                let apart = view_workers.is_some();
                let aside = || {
                    if apart {
                        rayon::join(sounds, reading).1
                    } else {
                        sounds();
                        reading()
                    }
                };
                let looks = || {
                    // Shots and tools report where they were before the
                    // submarines moved in this tick: their particles are placed
                    // with the submarines of then.
                    let before = std::mem::replace(
                        &mut env,
                        particle_env_of(
                            &flow,
                            &sim,
                            sim_rect(view_rect(&camera.camera, size), drift),
                        ),
                    );
                    if let Some(o) = &mut level_objects {
                        o.tick(step, &mut particles, &env, level_noise);
                    }
                    weapon_fx.tick(
                        &weapon_events,
                        &sim,
                        &content.prefabs,
                        &mut particles,
                        [&before, &env],
                        step,
                    );
                    super::wall_effects::wall_particles(
                        &wall_events,
                        &content.prefabs,
                        &hull_index,
                        &mut particles,
                        &env,
                        &mut || level_rng.f32(),
                    );
                    // Blood, gibs, splashes and drips (`particles.md` §9).
                    body_particles.tick(
                        &sim,
                        &content.characters,
                        bodies,
                        &hull_index,
                        &mut particles,
                        &env,
                        step,
                    );
                    // Discharge and propulsion particles
                    // (`misc-item-components.md` §2.13, §5.2).
                    let refused = |e: &abyssal_sim::sim::misc_items::MiscEvent| {
                        use abyssal_sim::sim::misc_items::MiscEvent::CannotTakeBack;
                        matches!(e, CannotTakeBack { user } if Some(*user) == controlled)
                    };
                    if misc_events.iter().any(refused)
                        && let Some(s) = char_hud.refuse("catalog.detachfailure")
                    {
                        sound.play_ui(s);
                    }
                    misc_fx.tick(&misc_events, &content.prefabs, &mut particles, &env);
                    singularities.tick(&sim, &mut particles, &env, step);
                    nests.tick(
                        &misc_events,
                        &content.prefabs,
                        &mut particles,
                        &env,
                        step,
                        &find_file,
                    );
                    let flora_hits =
                        flora_fx.tick(&flora_events, &content.prefabs, &mut particles, &env);
                    // Ice particles of level impacts (`physics.md` §6.8.7).
                    for hit in ice_impacts {
                        super::ice_impacts::ice_impact(&mut particles, &env, &hit);
                    }
                    if let (Some(b), Some(l)) = (&mut back_creatures, &round_level.level) {
                        let view = sim_rect(view_rect(&camera.camera, size), drift);
                        let centre = sim_point(camera.camera.position, drift);
                        b.tick(step, view, centre, l, level_noise);
                    }
                    if let Some(v) = &mut level_view {
                        v.fragments.tick(step);
                        v.fragments.take(level_wall_events, &mut particles, &env);
                    }
                    hints.tick(
                        &sim,
                        controlled,
                        &content.prefabs.items,
                        &super::hints::HintEvents {
                            interactions: &interaction_events,
                            health: &health_events,
                            characters: &character_events,
                            tools: &repair_events,
                            repairs: &failed_repairs,
                        },
                    );
                    repair_fx.tick(
                        &repair_events,
                        &content.prefabs,
                        &mut particles,
                        &before,
                        step,
                    );
                    repair_visuals.tick(
                        &sim,
                        &content.prefabs,
                        controlled,
                        &mut particles,
                        &env,
                        step,
                    );
                    machine_particles.tick(
                        &sim,
                        &content.prefabs,
                        &mut particles,
                        &env,
                        &mut machine_rng,
                        step,
                    );
                    gap_particles.emit(&mut particles, &env);
                    for (hull, s) in fire_steam {
                        let hull = hull_index.get(&hull).copied();
                        super::particles::fire::steam(&mut particles, &env, &s, hull);
                    }
                    let fires = sim.fires();
                    if !fires.is_empty() || !fire_visuals.is_empty() {
                        let hull_info =
                            |f: &abyssal_sim::sim::FireSnapshot| super::particles::fire::FireHull {
                                index: hull_index.get(&f.hull).copied(),
                                oxygen_fraction: sim.hull_oxygen_fraction(f.hull).unwrap_or(0.0),
                            };
                        fire_visuals.update(&mut particles, &env, &fires, hull_info, step);
                    }
                    flora_hits
                };
                let (read, flora_hits, waited) =
                    super::items::beside(view_workers.as_deref(), aside, looks);
                if let Some((doors, projectiles)) = read {
                    read_ahead = Some((people, doors, projectiles));
                }
                pace.waited(super::pacing::Partner::Sounds, waited);
                // Sounds that belong to what is seen.
                if let Some(o) = &level_objects {
                    let thunder = round_level
                        .level
                        .as_ref()
                        .filter(|_| level_flash)
                        .and_then(|l| content.levels.get(&l.params.identifier))
                        .and_then(|e| e.flash_sound.as_ref());
                    world_audio.level_sounds(&o.sounds(), thunder, engine);
                }
                for b in flora_hits {
                    world_audio.damage_sound_at(&b.kind, b.damage, b.position, b.range, engine);
                }
                world_audio.repair_loops(repair_visuals.repair_loops(), engine);
                let lines = sim.turret_lines();
                world_audio.line_loop(turret_lines.followed(&lines, controlled), engine);
            }
            particles.interpolate(clock.alpha());
            if director.active() && !pause.pauses_game() {
                let rv = abyssal_world::round::RoundView {
                    session: session.as_mut(),
                    records: &records,
                    sim: &mut sim,
                    info: &info,
                    level: &round_level,
                    campaign: &mut campaign,
                };
                director.frame(frame_dt, &rv, controlled, drift, &mut camera);
            }
            // The interpolated camera of this frame (`camera.md` §12.1).
            camera.frame(clock.alpha());
            // The listener (`world-audio.md` §3.1): the controlled
            // character's view target or the character, else the camera
            // centre; in simulation space, z from the current zoom.
            {
                let listener_at = CameraLink::listener(&sim, controlled, &camera, drift);
                let listener = abyssal_audio::spatial::Listener::new(listener_at, camera.zoom);
                let mutes = world_audio.frame(listener, sound.engine());
                if let Some(link) = link.as_deref_mut() {
                    super::voices::frame(
                        link,
                        super::voices::Screen {
                            sim: &mut sim,
                            audio: &mut world_audio,
                            sound: &mut sound,
                            crew: &mut crew_view,
                            settings: pause.settings(),
                            in_settings: pause.settings_open(),
                            typing: machines.has_text_focus() || console.window.is_open(),
                            listener,
                            dt: frame_dt,
                        },
                    );
                }
                sound.set_music_muted(mutes);
                let fitting = music.update(
                    &abyssal_world::round::RoundView {
                        session: session.as_mut(),
                        records: &records,
                        sim: &mut sim,
                        info: &info,
                        level: &round_level,
                        campaign: &mut campaign,
                    },
                    &content.characters,
                    &content.levels,
                    &music_types,
                    sim_point(camera.camera.position, drift)[1],
                    director.active(),
                );
                sound.set_game_music(Some(fitting));
                let now = Instant::now();
                sound.update(now.duration_since(last_sound).as_secs_f32());
                last_sound = now;
            }
            // Mods draw what they show, and say what else they want.
            if !paused {
                for s in mod_hud.frame(&mut sim, frame_dt) {
                    sound.play_ui(s);
                }
                let wishes = abyssal_modding::csharp::take_wishes(sim.world_mut());
                mod_controls_off = wishes.no_controls;
                if wishes.shake > 0.0 {
                    camera.shake_at_least(wishes.shake);
                }
                for (s, at) in super::mod_hud::sounds(wishes) {
                    world_audio.play_at(&s, at, sound.engine());
                }
            }
            // Each submarine drawn at its own position (`sub_frames.rs`).
            let sub_offsets = super::sub_frames::sub_offsets(&sim, &sub_positions, drift);
            // The collapse of the last level pulls the things outside the
            // player's submarines away.
            let noise = |x: f32, y: f32| level_noise.sample(x, y);
            let pull = level_view.as_ref().and_then(|v| {
                let (strength, origin) = v.effects.collapse()?;
                Some(super::end_scene::Pull {
                    strength,
                    origin: draw_point(origin, drift),
                    time: v.effects.time(),
                    noise: &noise,
                })
            });
            let shades: abyssal_core::collections::HashMap<EntityId, f32> = sim
                .thalami()
                .into_iter()
                .filter(|t| t.color < 1.0)
                .flat_map(|t| t.entities.into_iter().map(move |id| (id, 1.0 - t.color)))
                .filter(|(id, _)| loose.is_fading(*id))
                .collect();
            let sub_shades = loose.shades(sub_offsets.len(), &shades);
            item_views.set_shades(shades);
            let sub_offsets =
                loose.table(&sub_offsets, pull.as_ref(), &|id| sim.hidden_by_layer(id));
            let player_sub = |sub: usize| {
                let sub = records.submarines.get(sub);
                sub.is_some_and(|s| s.sub_type.eq_ignore_ascii_case("player"))
            };
            let pull = pull.as_ref().map(|p| {
                move |id: EntityId, sub: usize, at: [f32; 2]| {
                    if player_sub(sub) {
                        [0.0; 2]
                    } else {
                        p.offset(id, at)
                    }
                }
            });
            let shown = view_rect(&camera.camera, size);
            item_views.set_view(shown);
            label_views.set_view(shown);
            item_views.set_sub_offsets(&sub_offsets);
            item_views.set_world_origin(draw_point([0.0; 2], drift));
            label_views.set_sub_offsets(&sub_offsets);
            // The light timer follows the ticks: lights stand still while the
            // game is paused (`world-rendering.md` §4.2).
            let light_time = (sim.ticks() as f64 * f64::from(step) % 100_000.0) as f32;
            let mut held_prefabs: Vec<usize> = Vec::new();
            // The characters as this frame draws them.
            let (people, moved) = match read_ahead {
                Some((people, doors, projectiles)) => (people, Some((doors, projectiles))),
                None => {
                    let people = abyssal_sim::sim::characters::snapshot(sim.world());
                    (people, None)
                }
            };
            let drawn = abyssal_sim::sim::characters::drawn_from(sim.world(), people.clone());
            let drawn = shifted_characters(drawn, drift);
            let mut characters = {
                if let Some(c) = controlled.and_then(|id| drawn.iter().find(|c| c.id == id)) {
                    held_prefabs = c
                        .held
                        .iter()
                        .filter(|h| !h.worn)
                        .map(|h| h.prefab)
                        .collect();
                }
                let view = controlled.and_then(|id| sim.interaction(id));
                if let Some(v) = &view {
                    super::interaction::log_changes(&last_view, v);
                    last_view = v.clone();
                }
                // The boss's lids stop glowing once its eyes are open.
                let boss = campaign.missions.end_scene().and_then(|s| s.boss);
                let lids = boss
                    .filter(|_| end_scenes.awake())
                    .and_then(|b| Some((b, sim.character_brief(b)?.species)))
                    .and_then(|(b, s)| Some((b, content.characters.ragdoll(&s)?)));
                let asleep_light_out = |id: EntityId, limb: usize| {
                    lids.is_some_and(|(b, r)| {
                        b == id && r.limbs.get(limb).is_some_and(|l| l.blink_frequency > 0.0)
                    })
                };
                let ambient = |id: EntityId| {
                    hull_index
                        .get(&id)
                        .and_then(|&i| scene.hulls.get(i))
                        .map(|h| h.ambient)
                };
                character_views.set_places(super::characters::places::places(
                    &sim,
                    &content.prefabs,
                    &records,
                ));
                let held = drawn.iter().flat_map(|c| &c.held);
                let held: Vec<EntityId> = held.map(|h| h.id).collect();
                character_views.set_held_lights(sim.lights_of(&held));
                character_views.frame(
                    &content.characters,
                    &FrameInputs {
                        characters: &drawn,
                        alpha: clock.alpha(),
                        skin: &|id| sim.skin_look(id),
                        invisible: &|id| sim.invisible(id),
                        ticks,
                        dt: step,
                        view: ViewRect::of(&camera.camera, size),
                        zoom: camera.camera.zoom,
                        hull_ambient: &ambient,
                        items: &content.prefabs.items,
                        focused: view.as_ref().and_then(|v| v.focused_character),
                        lights: lighting.then_some(super::characters::LightInputs {
                            time: light_time,
                            textures: &light_files,
                            default_texture: light_texture,
                            limb_holds: &|id, limb, l| {
                                !asleep_light_out(id, limb)
                                    && sim.limb_conditionals_hold(
                                        id,
                                        (!l.on_character).then_some(limb),
                                        &l.conditionals,
                                        l.logic,
                                    )
                            },
                        }),
                        holds: &|id, limb, list, op| sim.limb_conditionals_hold(id, limb, list, op),
                    },
                )
            };
            let mut particle_lists =
                super::particles::draw::lists(&particles, &particle_table, &env);
            shift_particles(&mut particle_lists, drift);
            // Hull decals at their submarine's position in the drawn frame.
            let sub_at = |sub: usize| {
                let at = sim
                    .physics()
                    .submarine_world_position(sub)
                    .or_else(|| sub_positions.get(sub).copied())
                    .unwrap_or([0.0; 2]);
                draw_point(at, drift)
            };
            particle_lists.hull_decals = decal_views.sprites(&sim.decal_snapshot(), &sub_at);
            // Paint covers the decals.
            particle_lists
                .hull_decals
                .extend(decal_views.paint(&sim.painted_cells(), &sub_at));
            if let Some(b) = &backdrop {
                (particle_lists.backdrop, particle_lists.water_layers) =
                    b.sprites(&camera.camera, size, drift);
            }
            let mut bodies: Vec<BodyTransform> = dynamic
                .iter()
                .map(|id| body_transform(sim.physics(), &sub_positions, *id))
                .collect();
            // Door leaves after the moving items (`SceneBuilder::set_doors`).
            if let Some((doors, projectiles)) = moved {
                (doors_read, projectiles_read) = (doors, projectiles);
            } else if reread_items {
                doors_read = sim.doors();
                projectiles_read = sim.projectiles();
            }
            let snapshot_doors = &doors_read;
            // A broken door blocks neither light nor sight (§4.7).
            let open_by_id: abyssal_core::collections::HashMap<EntityId, f32> = snapshot_doors
                .iter()
                .map(|d| (d.id, if d.broken { 1.0 } else { d.amount }))
                .collect();
            let door_open: Vec<f32> = door_ids
                .iter()
                .map(|id| open_by_id.get(id).copied().unwrap_or(0.0))
                .collect();
            let doors_now: Vec<_> = snapshot_doors
                .iter()
                .map(|d| (*d, door_shakes.offset(d.id)))
                .collect();
            bodies.extend(doors_now.iter().map(|(d, shake)| {
                super::items::doors::leaf(d, wrecked_look.contains(&d.id), *shake)
            }));
            // A submarine's origin in the drawn frame.
            let sub_origin = |sub: usize| {
                let at = sim
                    .physics()
                    .submarine_world_position(sub)
                    .or_else(|| sub_positions.get(sub).copied())
                    .unwrap_or([0.0; 2]);
                draw_point(at, drift)
            };
            let item_interaction = controlled.and_then(|id| sim.interaction(id));
            let item_focus = character_views.take_focus();
            let flying = projectiles_read
                .iter()
                .map(|&(id, _, p, angle)| (id, (draw_point(p, drift), angle)))
                .collect();
            // Items drawn per frame and the highlight map join the
            // character lists (`item-sprites.md` §8, §17). They are drawn beside
            // the interface, which has nothing to do with them (ADR 0031).
            let item_inputs = super::items::FrameInputs {
                fresh: reread_items,
                bodies: &bodies,
                doors: &doors_now,
                controlled,
                interaction: item_interaction.as_ref(),
                time: sim.ticks() as f64 * f64::from(step),
                held: &held_prefabs,
                turrets: turret_views.poses(),
                projectiles: &flying,
                debug_wiring: console.debug_wiring() || char_hud.debug_wiring(),
                view_centre: camera.camera.position,
                focus: &item_focus,
                pull: pull.as_ref().map(|p| p as &super::items::PullOffset<'_>),
            };
            let seen = &sim;
            let draw_items = || {
                item_views.frame(seen, &content.prefabs, &item_inputs, &mut |p| {
                    character_views.register_texture(p)
                })
            };
            let draw_rest = || {
                // Label texts with their items (`misc-item-components.md`
                // §6.4).
                label_views.prepare_frame(&sim, reread_items);
                let hull_water = hull_water(&sim, &hull_ids, &sub_positions);
                // Section damage for the damage shader (§8.1).
                let mut wall_damage = vec![0.0f32; scene.wall_sections.len()];
                let mut damaged_walls: Vec<EntityId> = Vec::new();
                for w in sim.wall_snapshots() {
                    damaged_walls.push(w.id);
                    if let Some(&(base, count)) = walls.get(&w.id) {
                        for (section, ratio) in w.sections {
                            if section < count {
                                wall_damage[base + section] = ratio;
                            }
                        }
                    }
                }
                if std::mem::take(&mut place_eye) {
                    eye = match eye {
                        Some(_) => None,
                        None => Some(camera.camera.screen_to_world(cursor, size)),
                    };
                }
                let casters = caster_view.update(&sim);
                // The view point (`world-rendering.md` §5.1–§5.2): the
                // controlled character's head, else the debug eye.
                // Viewing through a turret (operating its periscope), the LOS
                // eye is the turret's barrel (`world-rendering.md` §5.2 step 2),
                // so the outside and the searchlight beams are visible.
                let turret_eye = turret_views.aim().map(|aim| draw_point(aim.pivot, drift));
                let eye = turret_eye
                    .or_else(|| {
                        let segments = abyssal_render::world::placed_los_segments(
                            casters.as_ref().unwrap_or(&scene.casters),
                            &door_open,
                            &sub_offsets,
                        );
                        controlled
                            .and_then(|id| view_point(&sim, id, clock.alpha(), drift, &segments))
                    })
                    .or(eye);
                // This frame's ambient light outside (`level-rendering.md`
                // §4.1).
                let ambient_now = level_view.as_ref().map_or(scene.ambient, |v| {
                    v.ambient_at(sim_point(camera.camera.position, drift)[1])
                });
                // Obstructed vision counts only while the character looks through
                // its own eyes.
                let obstructed = controlled.filter(|_| turret_eye.is_none()).and_then(|id| {
                    let c = abyssal_sim::sim::characters::snapshot_one(sim.world(), id)?;
                    let at = drawn_body(main_body(&c), clock.alpha(), drift);
                    vision.sprite(&sim, id, at, camera.camera.screen_to_world(cursor, size))
                });
                // The sight fades in at the end of the opening pan (§5.5).
                let sight = director.sight();
                let los = match (eye.filter(|_| console.los() && sight > 0.0), los_mode) {
                    (Some(eye), LosMode::Opaque) => Some(LosView {
                        eye,
                        color: [0.0, 0.0, 0.0, 1.0],
                        alpha: sight,
                        vision: obstructed,
                    }),
                    (Some(eye), LosMode::Transparent) => Some(LosView {
                        eye,
                        color: los_color(ambient_now, health_fx.overlay_timer()),
                        alpha: sight,
                        vision: obstructed,
                    }),
                    _ => None,
                };
                let mut ui = UiDrawList::new(size);
                ui.warm = gui_warm.clone();
                ui.clear = [0.0, 0.0, 0.0, 0.0];
                // Discharge arcs while visible (`misc-item-components.md`
                // §2.13), in the drawn frame.
                let mut electrical_arcs = misc_fx.arc_sprites(
                    &sim.discharge_arcs(),
                    &content.prefabs,
                    electricity,
                    sim.ticks(),
                    &|p| draw_point(p, drift),
                );
                // The lines of turrets glow in the same way.
                electrical_arcs.extend(turret_lines.sprites(
                    &sim.turret_lines(),
                    camera.camera.zoom,
                    &|p| draw_point(p, drift),
                ));
                // Light-map glows (`world-rendering.md` §4.5 step 4, §8.3).
                let (gap_glows, halos) = if lighting {
                    let position = |c: &abyssal_sim::sim::characters::CharacterSnapshot| {
                        drawn_body(main_body(c), clock.alpha(), drift)
                    };
                    (
                        glows.gap_glows(&sim, &damaged_walls, ambient_now, light_time, &sub_origin),
                        glows.halos(&people, controlled, ambient_now, &position),
                    )
                } else {
                    (Vec::new(), Vec::new())
                };
                // The console's debug drawing (`debugdraw`): world lines for the
                // renderer, section damage texts under the HUD.
                let debug_lines = if console.debug_draw() {
                    let surfaces: Vec<f32> = hull_water.iter().map(|w| w.surface).collect();
                    let labels =
                        super::debug_draw::wall_labels(&scene, &wall_damage, camera.camera.zoom);
                    debug_texts.draw_wall_labels(&mut ui, &labels, &camera.camera, size);
                    super::debug_draw::lines(&super::debug_draw::DebugInputs {
                        sim: &sim,
                        scene: &scene,
                        surfaces: &surfaces,
                        drift,
                        origin: &sub_origin,
                    })
                } else {
                    Vec::new()
                };
                // Name tags and health bars of other characters (§12); flying
                // projectiles are drawn as items. Those the LOS pass hides get
                // no tag (they are world draws under the LOS in the original).
                // They follow this frame's camera and interpolated positions.
                char_hud.place_for_frame(
                    &sim,
                    &people,
                    controlled,
                    &camera.camera,
                    clock.alpha(),
                    drift,
                );
                if let Some(view) = &los {
                    let segments = abyssal_render::world::placed_los_segments(
                        casters.as_ref().unwrap_or(&scene.casters),
                        &door_open,
                        &sub_offsets,
                    );
                    char_hud.hide_occluded_tags(view.eye, &segments, &|other| {
                        controlled.is_some_and(|c| sim.stands_below(other, c))
                    });
                }
                // `togglehud` hides the HUD and its cursor, the campaign map the
                // HUD (`npc-interactions.md` §5.2).
                let hud_hidden = console.hud_hidden || director.active();
                if !hud_hidden && !campaign_hud.map_open() {
                    let eye = abyssal_render::world::Camera {
                        position: sim_point(camera.camera.position, drift),
                        ..camera.camera
                    };
                    mod_hud.draw_world(&mut ui, &eye, size);
                    char_hud.draw_world(&mut ui);
                    char_hud.draw_messages_above(&mut ui, &people, clock.alpha(), drift);
                    if let Some(c) = controlled {
                        crew_view.draw_order_icons(&mut ui, &sim, c, &char_hud.hud_camera(), drift);
                    }
                    // Broken-item icons (`character-hud.md` §11.4): the list of
                    // the last 1 s rebuild, each frame only the items the
                    // controlled character may interact with; the distance alpha
                    // is measured from the character.
                    if let Some(c) = controlled
                        && !repair_visuals.broken_items().is_empty()
                    {
                        let me = abyssal_sim::sim::characters::snapshot_one(sim.world(), c)
                            .map(|s| draw_point(s.collider.position, drift));
                        let broken: Vec<_> = repair_visuals
                            .broken_items()
                            .iter()
                            .filter(|b| sim.item_interactable_by(c, b.id))
                            .map(|b| abyssal_ui::hud::character::indicators::BrokenItem {
                                position: draw_point(b.position, drift),
                                condition: b.condition,
                                max_condition: b.max_condition,
                            })
                            .collect();
                        if let Some(me) = me {
                            char_hud.draw_broken_items(&mut ui, me, &broken);
                        }
                    }
                    crew_view.draw_bubbles(&mut ui, &camera.camera, size, drift, clock.alpha());
                    events.draw_world(
                        &mut ui,
                        &sim,
                        &people,
                        controlled,
                        &char_hud,
                        clock.alpha(),
                        drift,
                        cursor,
                    );
                    events.draw_missions(
                        &mut ui,
                        &sim,
                        controlled,
                        &char_hud,
                        &content.map.missions,
                        &content.characters,
                        drift,
                        frame_dt,
                        campaign.button.is_some(),
                        campaign_hud.give_in_height(),
                    );
                    // Draw order (`inventory-hud.md` §7, `character-hud.md` §4.3,
                    // §4.4): prompts, labels, progress bars and the crosshair; the
                    // portrait; character inventories, interface frames, their
                    // containers, slot overlays; the health bar or window; the front
                    // layer; messages, tooltips and the cursor.
                    inventory.draw_turret(&mut ui);
                    char_hud.draw_prompts(&mut ui);
                    char_hud.draw_portrait(&mut ui);
                    let (rects, selected, command_off) = crew_view.top_buttons(tab_menu.is_open());
                    top_buttons = rects;
                    // The FPS counter goes right of these buttons.
                    console.overlay.anchor = services
                        .place_door(&rects)
                        .map(|r| [(r.x + r.w) as f32, r.y as f32 + r.h as f32 / 2.0]);
                    crew_view.draw(&mut ui);
                    // The tab menu covers the crew list and chat; the top-left
                    // buttons and C's own HUD stay above it (§2.5).
                    tab_menu.draw(&mut ui);
                    tab_menu.draw_top_buttons(&mut ui, rects, selected, command_off);
                    services.draw_door(&mut ui);
                    inventory.draw_characters(&mut ui);
                    machines.draw(&mut ui);
                    inventory.draw_windows(&mut ui);
                    machines.draw_overlays(&mut ui, &mut inventory);
                    mod_hud.draw(&mut ui);
                    char_hud.draw_health(&mut ui);
                    inventory.draw_health_panel(&mut ui);
                    inventory.draw_front_layer(&mut ui);
                    machines.draw_tooltip(&mut ui);
                    events.draw(&mut ui, inventory.inventory_top());
                    events.draw_tooltip(&mut ui);
                    crew_view.draw_front(&mut ui);
                    tab_menu.draw_preview(&mut ui);
                    char_hud.draw_front(
                        &mut ui,
                        pause.blocks_input() || store.blocks_input() || services.is_open(),
                    );
                    hints.draw(&mut ui);
                    votes.draw(&mut ui);
                    ready.draw(&mut ui);
                    if link.is_some() {
                        corner.draw(&mut ui);
                        death.draw(&mut ui);
                    }
                }
                store.draw(&mut ui);
                services.draw(&mut ui);
                campaign_hud.draw(&mut ui);
                if campaign_hud.map_open() {
                    // Chat, reports, message boxes and conversations stay above
                    // the map.
                    if !hud_hidden {
                        crew_view.draw(&mut ui);
                        crew_view.draw_front(&mut ui);
                    }
                    events.draw(&mut ui, inventory.inventory_top());
                    hints.draw(&mut ui);
                }
                if let Some(s) = &mut summary {
                    s.draw(&mut ui, !pause.blocks_input() && !console.window.is_open());
                }
                // Unless a menu above draws its own.
                if !pause.blocks_input() && !console.window.is_open() && summary.is_none() {
                    campaign_hud.draw_cursor(&mut ui);
                }
                // The one game cursor, after every HUD layer (`character-hud.md`
                // §14); `togglehud` hides it.
                if !hud_hidden {
                    let cursor_kind = campaign_hud
                        .cursor_kind()
                        .or(inventory.cursor_kind())
                        .or(crew_view.cursor_kind())
                        .or(death.cursor_kind());
                    char_hud.draw_cursor(
                        &mut ui,
                        cursor_kind,
                        // The open console draws its own cursor.
                        pause.blocks_input()
                            || store.blocks_input()
                            || services.is_open()
                            || campaign_hud.blocks_input()
                            || summary.is_some()
                            || console.window.is_open(),
                    );
                }
                let g = &setup.settings.graphics;
                let unit =
                    abyssal_font::GuiScale::new(size.0, size.1, g.hud_scale, g.inventory_scale);
                screen_flash.draw(&mut ui, size, if paused { 0.0 } else { frame_dt });
                director.draw(&mut ui, unit.scale);
                // Above the HUD, also when `togglehud` hid it (`pause-menu.md`
                // §10).
                pause.draw(&mut ui);
                if physics_window.elapsed() >= Duration::from_secs(1) {
                    // Shown once the round has run for more than a second.
                    console.overlay.physics = (ai_trace_tick > 60).then_some(physics_ticks);
                    physics_ticks = 0;
                    physics_window = Instant::now();
                }
                console.overlay.draw(&mut ui);
                console.window.draw(&mut ui);
                pause.draw_cursor(&mut ui);
                Interface {
                    hull_water,
                    wall_damage,
                    casters,
                    ambient_now,
                    los,
                    ui,
                    electrical_arcs,
                    gap_glows,
                    halos,
                    debug_lines,
                }
            };
            let (mut frame, shown, waited) =
                super::items::beside(view_workers.as_deref(), draw_items, draw_rest);
            pace.waited(super::pacing::Partner::Items, waited);
            let Interface {
                hull_water,
                wall_damage,
                casters,
                ambient_now,
                los,
                ui,
                electrical_arcs,
                gap_glows,
                halos,
                debug_lines,
            } = shown;
            {
                rope_views.add_to(&sim, &content.prefabs, drift, &mut frame, &mut |p| {
                    character_views.register_texture(p)
                });
                nests.add_to(
                    &sim,
                    &content.prefabs,
                    &|p| draw_point(p, drift),
                    &mut frame,
                    &find_file,
                    &mut |p| character_views.register_texture(p),
                );
                char_hud.add_links(
                    &mut item_views,
                    &content.prefabs,
                    &|p| draw_point(p, drift),
                    &mut frame,
                    &mut |p| character_views.register_texture(p),
                );
                char_hud.add_placing(
                    &mut item_views,
                    &content.prefabs,
                    &|p| draw_point(p, drift),
                    &mut frame,
                    &mut |p| character_views.register_texture(p),
                );
                let pages =
                    label_views.add_to(&mut frame, &mut |p| character_views.register_texture(p));
                characters.generated.extend(pages);
                frame.back.extend(flora_fx.sprites(
                    &sim,
                    &content.prefabs,
                    &|sub| {
                        let at = sim
                            .physics()
                            .submarine_world_position(sub)
                            .or_else(|| sub_positions.get(sub).copied())
                            .unwrap_or([0.0; 2]);
                        draw_point(at, drift)
                    },
                    &mut |p| character_views.register_texture(p),
                ));
                characters.textures = character_views.textures().to_vec();
                frame.merge_into(&mut characters);
            }
            // Item lights per frame and the static lamps' power brightness
            // (`light-component.md` §7–§9).
            let item_lights = item_views.light_frame(
                &sim,
                &content.prefabs,
                &super::items::lights::LightInputs {
                    characters: &drawn,
                    alpha: clock.alpha(),
                    time: light_time,
                    tick: sim.ticks(),
                    view: view_rect(&camera.camera, size),
                },
            );
            // Turret searchlights (`turrets.md` §13), already in the drawn
            // frame; their place among the frame's lights below.
            let searchlights = match light_texture {
                Some(_) => turret_views.lights(&content.prefabs, &sub_offsets, light_time),
                None => Vec::new(),
            };
            let fires_shown = fire_visuals.lights(&sim.fires()).count();
            let turret_lights = fires_shown..fires_shown + searchlights.len();
            // Fire lights (`fire.md` §14.1): ordinary shadow-casting point
            // lights with the default texture.
            let mut dynamic_lights: Vec<abyssal_render::world::WorldLight> = match light_texture {
                Some(texture) => fire_visuals
                    .lights(&sim.fires())
                    .map(|l| abyssal_render::world::WorldLight {
                        position: draw_point(l.position, drift),
                        range: l.range,
                        color: l.color,
                        texture,
                        cast_shadows: true,
                        behind_subs: false,
                        anim: Default::default(),
                        origin: abyssal_render::world::WorldLight::CENTRED,
                        rotation: 0.0,
                    })
                    .chain(searchlights)
                    // Lights of active repair tools (`repair-tool.md`
                    // §10.3).
                    .chain(
                        repair_fx
                            .lights(
                                &sim.active_repair_tools(),
                                &content.prefabs,
                                light_time,
                                clock.alpha(),
                            )
                            .into_iter()
                            .map(|l| abyssal_render::world::WorldLight {
                                position: draw_point(l.position, drift),
                                range: l.range,
                                color: l.color,
                                texture,
                                cast_shadows: l.cast_shadows,
                                behind_subs: false,
                                anim: Default::default(),
                                origin: abyssal_render::world::WorldLight::CENTRED,
                                rotation: 0.0,
                            }),
                    )
                    // Explosion flashes (`attacks-and-explosions.md` §10).
                    .chain(
                        weapon_fx
                            .flashes()
                            .map(|f| abyssal_render::world::WorldLight {
                                position: draw_point(f.position, drift),
                                range: f.range,
                                color: f.color,
                                texture,
                                cast_shadows: true,
                                behind_subs: false,
                                anim: Default::default(),
                                origin: abyssal_render::world::WorldLight::CENTRED,
                                rotation: 0.0,
                            }),
                    )
                    .collect(),
                None => Vec::new(),
            };
            dynamic_lights.extend(item_lights.lights);
            dynamic_lights.extend(character_views.take_lights());
            // The visible level objects and their lights
            // (`level-objects.md` §6.4–§6.5), last: they give way when there
            // are too many lights.
            if let Some(o) = &mut level_objects {
                let view = sim_rect(view_rect(&camera.camera, size), drift);
                let now = started.elapsed().as_secs_f32();
                o.update_visible(view, camera.camera.zoom, now - level_drawn);
                level_drawn = now;
                dynamic_lights.extend(o.lights(view, light_time, drift));
                let centre = sim_point(camera.camera.position, drift);
                let zoom = camera.camera.zoom;
                o.draw(
                    centre,
                    drift,
                    zoom,
                    back_creatures.as_ref(),
                    &mut characters,
                );
            }
            // The visible light limit (`world-rendering.md` §4.5 step 1).
            let mut light_power = item_lights.power;
            super::light_limit::apply(
                &super::light_limit::LimitInput {
                    limit: setup.settings.graphics.visible_light_limit,
                    view: view_rect(&camera.camera, size),
                    own: controlled
                        .and_then(|id| sim.character(id)?.1.sub)
                        .and_then(|s| {
                            let b = sim.physics().submarine_borders(s)?;
                            let at = sim.physics().submarine_world_position(s)?;
                            let at = draw_point(at, drift);
                            let corner = [at[0] + b.x as f32, at[1] + b.y as f32];
                            Some([corner[0], corner[1], b.w as f32, b.h as f32])
                        }),
                    turrets: &turret_lights,
                },
                &abyssal_render::world::placed_lights(&scene, &sub_offsets),
                &mut light_power,
                &mut dynamic_lights,
            );
            // Debug wiring glows in the light map (`wiring.md` §7.10).
            particle_lists
                .light_air
                .extend(item_views.take_debug_light_map());
            // `WavePos` (`level-rendering.md` §3.4): still without a level.
            let wave_pos = level_view
                .as_ref()
                .map_or([0.0; 2], |v| v.effects.wave_pos());
            frames.write(Frame {
                ui,
                world: Some(WorldFrame {
                    scene: Arc::clone(&scene),
                    camera: camera.camera,
                    lighting,
                    chromatic_aberration: aberration,
                    brightness: scene
                        .lights
                        .iter()
                        .map(|l| light_brightness(&l.anim, light_time))
                        .collect(),
                    light_power,
                    los,
                    bodies,
                    hull_water,
                    door_open,
                    wall_damage,
                    particles: particle_lists,
                    characters,
                    dynamic_lights,
                    screen: {
                        let mut fx = health_fx.frame(setup.settings.graphics.radial_distortion);
                        fx.distort_offset = wave_pos.map(|v| v * 0.001);
                        let place = |p| draw_point(p, drift);
                        fx.pulls = super::singularities::pulls(&sim, &place);
                        fx
                    },
                    gap_glows,
                    halos,
                    debug_lines,
                    sub_offsets,
                    sub_shades,
                    electrical_arcs,
                    level: level_view
                        .as_mut()
                        .map(|v| v.frame(&sim, drift, ambient_now)),
                    water: abyssal_render::world::WaterScroll {
                        outdoor: sim_point(wave_pos, drift),
                        wave_pos,
                    },
                    light: abyssal_render::world::LightFrame {
                        colors: item_lights
                            .colors
                            .iter()
                            .zip(&scene.lights)
                            .map(|(now, built)| now.unwrap_or(built.color))
                            .collect(),
                        casters,
                        sprites: item_lights.sprites,
                        tunnels: super::casters::tunnels(&sim, &sub_origin),
                        map_scale: setup.settings.graphics.lightmap_scale,
                    },
                }),
                loading: false,
                videos: Vec::new(),
            });
            drop(hitch_frame);
            // How many new frames there are, for measurements
            // (`RUST_LOG=abyssal::pace=debug`).
            pace.frame();
            if rate.is_unlimited() {
                let written = Instant::now();
                frames.wait_taken(super::pacing::LONGEST);
                next = Instant::now();
                pace.waited(super::pacing::Partner::Renderer, next - written);
                continue;
            }
            next += rate.game_tick();
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                None => next = now,
            }
        }
    })();
    if result.is_ok()
        && let Some((settings, size, action)) = leaving
        && let Some(sim) = sim_back
    {
        let back = ToMainMenu {
            content,
            settings,
            size,
            sound: sound_slot,
            backdrop: destination,
            console_feed: setup.console_feed,
            steam: setup.steam.into_inner(),
            input,
            frames,
        };
        let round = BuiltRound {
            mode,
            session,
            records,
            sim,
            info,
            level: round_level,
            campaign,
        };
        return Some((back, round, action));
    }
    let _ = proxy.send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
    None
}

/// Where a controlled character looks from (`world-rendering.md` §5.2
/// step 2): its head's interpolated draw position, else the collider's.
/// When the head pokes through one of the LOS `segments` it is the body's.
fn view_point(
    sim: &Simulation,
    id: EntityId,
    alpha: f32,
    drift: [f32; 2],
    segments: &[[f32; 4]],
) -> Option<[f32; 2]> {
    let c = abyssal_sim::sim::characters::snapshot_one(sim.world(), id)?;
    let body = drawn_body(main_body(&c), alpha, drift);
    let head = c
        .limbs
        .iter()
        .find(|l| l.limb_type == abyssal_content::characters::LimbType::Head && !l.severed)
        .map_or(body, |l| drawn_body(&l.body, alpha, drift));
    let through = segments
        .iter()
        .any(|s| super::vision::segments_cross(body, head, [s[0], s[1]], [s[2], s[3]]));
    Some(if through { body } else { head })
}

/// Where a body is drawn: interpolated, in the drawn frame.
fn drawn_body(
    b: &abyssal_sim::sim::characters::BodySnapshot,
    alpha: f32,
    drift: [f32; 2],
) -> [f32; 2] {
    let lerp = |a: f32, b: f32| a + (b - a) * alpha;
    draw_point(
        [
            lerp(b.prev_position[0], b.position[0]),
            lerp(b.prev_position[1], b.position[1]),
        ],
        drift,
    )
}

/// The body a character is drawn at: its torso, or its collider without
/// one.
fn main_body(
    c: &abyssal_sim::sim::characters::CharacterSnapshot,
) -> &abyssal_sim::sim::characters::BodySnapshot {
    c.limbs
        .iter()
        .find(|l| l.limb_type == abyssal_content::characters::LimbType::Torso)
        .map_or(&c.collider, |l| &l.body)
}

/// Tags of a structure's prefab (damage sound `requiredtag`, §2.3).
fn structure_tags(
    sim: &Simulation,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
    id: EntityId,
) -> Vec<String> {
    let world = sim.world();
    world
        .get_resource::<abyssal_sim::sim::EntityIndex>()
        .and_then(|index| index.get(id))
        .and_then(|e| world.get::<abyssal_sim::sim::StructureRef>(e))
        .and_then(|s| prefabs.structures.get(s.prefab))
        .map(|p| p.tags.iter().map(|t| t.to_lowercase()).collect())
        .unwrap_or_default()
}

/// World water of every scene hull from the simulation.
fn hull_water(
    sim: &Simulation,
    hull_ids: &[EntityId],
    sub_positions: &[[f32; 2]],
) -> Vec<HullWater> {
    let hulls = sim.hull_snapshots();
    let by_id: abyssal_core::collections::HashMap<EntityId, &abyssal_sim::sim::HullSnapshot> =
        hulls.iter().map(|h| (h.id, h)).collect();
    hull_ids
        .iter()
        .map(|id| match by_id.get(id) {
            Some(h) => {
                let y = sub_positions.get(h.sub).map_or(0.0, |p| p[1]);
                HullWater {
                    surface: y + h.draw_surface,
                    waves: h.waves.clone(),
                }
            }
            None => HullWater {
                surface: f32::NAN,
                waves: Vec::new(),
            },
        })
        .collect()
}

/// How far a moving item is from where the scene was built.
fn body_transform(
    physics: &PhysicsScene,
    sub_positions: &[[f32; 2]],
    id: EntityId,
) -> BodyTransform {
    let (Some(rest), Some(now)) = (physics.rest_transform(id), physics.item_transform(id)) else {
        return BodyTransform::default();
    };
    let sub = physics
        .item_submarine(id)
        .and_then(|i| sub_positions.get(i))
        .copied()
        .unwrap_or([0.0; 2]);
    BodyTransform {
        center: [sub[0] + rest.position[0], sub[1] + rest.position[1]],
        delta: [
            now.position[0] - rest.position[0],
            now.position[1] - rest.position[1],
        ],
        angle: now.rotation - rest.rotation,
        ..BodyTransform::default()
    }
}

/// Somebody types into something of the game screen.
fn typing(
    machines: &super::machines::MachineView,
    crew: &super::crew::CrewView,
    corner: &super::corner::CornerHud,
    tab_menu: &super::tab_menu::TabMenuView,
    death: &super::death::DeathScreen,
) -> bool {
    machines.has_text_focus()
        || crew.has_text_focus()
        || corner.has_text_focus()
        || tab_menu.has_text_focus()
        || death.has_text_focus()
}

/// How far submarine 0 has moved since it was loaded (world px).
fn sub_drift(sim: &Simulation, loaded: &[[f32; 2]]) -> [f32; 2] {
    super::sub_frames::drift(sim.physics().submarine_world_position(0), loaded)
}

/// A point picked in the drawn scene, in the simulation's world space.
fn sim_point(p: [f32; 2], drift: [f32; 2]) -> [f32; 2] {
    [p[0] + drift[0], p[1] + drift[1]]
}

/// A simulation world point where it is drawn.
fn draw_point(p: [f32; 2], drift: [f32; 2]) -> [f32; 2] {
    [p[0] - drift[0], p[1] - drift[1]]
}

/// A drawn view rect (left, top, width, height) in simulation space.
fn sim_rect(r: [f32; 4], drift: [f32; 2]) -> [f32; 4] {
    [r[0] + drift[0], r[1] + drift[1], r[2], r[3]]
}

/// Character snapshots moved into the drawn frame.
fn shifted_characters(
    mut characters: Vec<abyssal_sim::sim::CharacterSnapshot>,
    drift: [f32; 2],
) -> Vec<abyssal_sim::sim::CharacterSnapshot> {
    let shift = |b: &mut abyssal_sim::sim::BodySnapshot| {
        b.position = draw_point(b.position, drift);
        b.prev_position = draw_point(b.prev_position, drift);
    };
    for c in &mut characters {
        shift(&mut c.collider);
        for l in &mut c.limbs {
            shift(&mut l.body);
        }
        for h in &mut c.held {
            if let Some(p) = &mut h.pose {
                p.position = draw_point(p.position, drift);
                p.prev_position = draw_point(p.prev_position, drift);
            }
        }
    }
    characters
}

/// Particle quads moved into the drawn frame.
fn shift_particles(lists: &mut abyssal_render::world::ParticleLists, drift: [f32; 2]) {
    if drift == [0.0; 2] {
        return;
    }
    for list in [
        &mut lists.behind_alpha,
        &mut lists.behind_additive,
        &mut lists.water_alpha,
        &mut lists.air_alpha,
        &mut lists.air_additive,
        &mut lists.sub_additive,
        &mut lists.light_water,
        &mut lists.light_air,
        &mut lists.level_background,
    ] {
        for q in list.iter_mut() {
            q.sprite.pivot = draw_point(q.sprite.pivot, drift);
        }
    }
}

/// Logs every bot's position, facing and objective chain (target
/// `ai_trace`, debug level): a record of what the crew did, for bugs seen
/// while playing.
fn trace_bots(sim: &Simulation, controlled: Option<EntityId>, second: u64) {
    for c in sim.drawn_characters() {
        if Some(c.id) == controlled || !c.alive {
            continue;
        }
        let line = sim.ai_debug(c.id);
        if line.is_empty() {
            continue;
        }
        let name = c.info.as_ref().map_or("", |i| i.name.as_str());
        tracing::debug!(
            target: "ai_trace",
            "{second}s #{} {name} at ({:.0}, {:.0}) dir {} | {line}",
            c.id.0,
            c.collider.position[0],
            c.collider.position[1],
            c.dir
        );
    }
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod device_tests;
#[cfg(test)]
#[path = "end_scene_tests.rs"]
mod end_scene_tests;
#[cfg(test)]
#[path = "garden_tests.rs"]
mod garden_tests;
#[cfg(test)]
#[path = "level_scene_tests.rs"]
mod level_scene_tests;

#[cfg(test)]
mod install_tests {
    use super::*;
    use abyssal_platform::GameInstall;
    use abyssal_sim::sim::characters::MovementInput;

    /// The view setup and the test round of `play --sub Humpback` with the
    /// given options (seeds fixed).
    pub(super) struct TestRun {
        pub(super) setup: ViewSetup,
        reactor_on: bool,
        supplies: bool,
    }

    pub(super) fn setup(reactor_on: bool, supplies: bool) -> TestRun {
        TestRun {
            setup: ViewSetup {
                settings: Settings::default(),
                size: (1920, 1080),
                rate_hz: crate::play::GuiRate::new(60),
                sub: PathBuf::from("Humpback"),
                camera: None,
                biome: None,
                dev: false,
                session: super::super::pause::TEST_MODE,
                event: None,
                settings_path: None,
                console_feed: Default::default(),
                steam: Default::default(),
                system: Default::default(),
                scripted: true,
                summary: Default::default(),
            },
            reactor_on,
            supplies,
        }
    }

    /// Builds the test round (as the round flow's `StartTest` job does)
    /// and the client's scene for it.
    pub(super) fn build(content: &Content, run: &TestRun) -> Loaded {
        let path = find_sub(&content.install_root, &run.setup.sub).expect("sub");
        let test = abyssal_world::round::TestSetup {
            sub: path,
            reactor_on: run.reactor_on,
            supplies: run
                .supplies
                .then_some(abyssal_world::round::SuppliesRules::Test),
            supplies_seed: Some(1),
            start_item_set: String::new(),
            unsynced_seed: 0,
            outpost: None,
            level: None,
        };
        let rc = crate::play::flow::round_content(content, &run.setup.settings);
        let round = abyssal_world::round::test_round::build_test_round(
            &rc,
            test,
            &abyssal_world::flow::JobContext::detached(),
        )
        .expect("round");
        load_scene(
            content,
            &round.records,
            round.sim,
            round.info.main_sub,
            round.info.crew.clone(),
            None,
            None,
            &run.setup,
        )
        .expect("scene")
    }

    fn position(sim: &Simulation, id: EntityId) -> [f32; 2] {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == id)
            .map(|c| c.collider.position)
            .expect("controlled character")
    }

    /// Without the old select-to-repair stand-in, a damaged Humpback pump
    /// shows only its repair interface (`hudpriority` 10 hides the pump's
    /// own) and a click on its Repair button repairs it (`repair.md` §8).
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    #[allow(clippy::print_stderr)]
    fn the_repair_interface_repairs_a_pump() {
        use abyssal_ui::{InputEvent, MouseButton};
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = crate::play::load_content(&install, &Settings::default()).expect("content");
        let setup = setup(true, false);
        let mut loaded = build(&content, &setup);
        let sim = &mut loaded.sim;
        assert!(!sim.repair_config().start_on_select);
        let pump = sim
            .repair_snapshots()
            .into_iter()
            .find(|r| content.prefabs.items[r.prefab].identifier == "pump")
            .expect("a pump")
            .id;
        let (r, _) = sim.item_interaction_rects(pump).expect("rect");
        let ch = sim
            .spawn_crew_human(&content.characters, [r[0] + r[2] / 2.0, r[1] - r[3] + 80.0])
            .expect("human");
        sim.set_controlled(Some(ch));
        sim.set_character_input(ch, Some(MovementInput::default()));
        for _ in 0..60 {
            sim.tick();
        }
        let wrench = sim.spawn_item_in_inventory(ch, "wrench").expect("wrench");
        assert!(sim.equip_item(ch, wrench));
        assert!(sim.set_character_skill(ch, "mechanical", 100.0));
        assert!(sim.set_item_condition(pump, 30.0));
        assert!(sim.select_item(ch, Some(pump)));
        let mut machines = super::super::machines::MachineView::new(
            &content,
            &setup.setup.settings,
            setup.setup.size,
        )
        .expect("machines");
        let area = abyssal_ui::Rect::new(0, 61, 1920, 989);
        machines.update(sim, Some(ch), &content.prefabs, area, 1.0 / 60.0);
        let frames = machines.frames();
        assert_eq!(frames.len(), 1, "only the repair interface: {frames:?}");
        let f = frames[0];
        assert_eq!((f.w, f.h), (400, 180), "the pump's repair frame");
        // The Repair button fills the right 40 % of the bar row (group 80 %
        // of the frame, centred); find its row by clicking down the frame.
        let x = f.x as f32 + f.w as f32 * (0.1 + 0.8 * 0.8);
        let mut y = f.y as f32 + 2.0;
        let mut started = false;
        while y < f.bottom() as f32 && !started {
            for (pressed, ev) in [
                (None, InputEvent::PointerMoved([x, y])),
                (
                    Some(true),
                    InputEvent::Button {
                        button: MouseButton::Left,
                        pressed: true,
                    },
                ),
                (
                    Some(false),
                    InputEvent::Button {
                        button: MouseButton::Left,
                        pressed: false,
                    },
                ),
            ] {
                let _ = pressed;
                machines.event(&ev);
                machines.update(sim, Some(ch), &content.prefabs, area, 1.0 / 60.0);
            }
            sim.tick();
            started = sim
                .repair_interfaces(ch, pump)
                .iter()
                .any(|v| v.viewer_is_fixer);
            y += 3.0;
        }
        assert!(started, "a click on the Repair button starts the repair");
        eprintln!("Repair button row at y {y}");
        let mut n = 0;
        while sim.repair_progress(pump).is_some_and(|p| !p.full) {
            sim.tick();
            machines.update(sim, Some(ch), &content.prefabs, area, 1.0 / 60.0);
            n += 1;
            assert!(n < 1000, "repair stalled");
        }
        eprintln!("repaired in {n} ticks");
    }

    /// Kastrull's drone undocks and drifts: the view draws its part of the
    /// scene at its own position (`sub_frames.rs`, `WorldFrame::sub_offsets`)
    /// while Kastrull stays in its frame. Checked against the simulation's
    /// world rects of the drone's doors.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    #[allow(clippy::print_stderr)]
    fn an_undocked_drone_is_drawn_where_it_drifts() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = crate::play::load_content(&install, &Settings::default()).expect("content");
        let mut setup = setup(false, false);
        setup.setup.sub = PathBuf::from("Kastrull");
        let mut loaded = build(&content, &setup);
        assert_eq!(loaded.sub_positions.len(), 2, "Kastrull + drone");
        let scene = Arc::clone(&loaded.scene);
        let tagged = |tag: u32| {
            let l = &scene.lists;
            l.back_structures
                .iter()
                .chain(&l.back)
                .chain(&l.walls)
                .chain(&l.front)
                .filter(|s| s.sprite.pad[1] as u32 == tag)
                .count()
        };
        eprintln!("sprites: Kastrull {}, drone {}", tagged(1), tagged(2));
        assert!(
            tagged(1) > 0 && tagged(2) > 0,
            "every sprite carries its sub"
        );
        assert_eq!(tagged(0), 0);
        // The drone's doors: their places in the scene at the drone's offset
        // must match the simulation's world rects in the drawn frame.
        let drone_doors: Vec<(usize, EntityId)> = loaded
            .door_ids
            .iter()
            .enumerate()
            .filter(|(i, _)| scene.casters.subs.door(*i) == 2)
            .map(|(i, id)| (i, *id))
            .collect();
        assert!(!drone_doors.is_empty(), "the drone has doors");
        let check = |sim: &Simulation, offsets: &[[f32; 2]], drift: [f32; 2]| {
            for &(i, id) in &drone_doors {
                let (r, _) = sim.item_interaction_rects(id).expect("door rect");
                let d = scene.casters.door_shadows[i].rect;
                let o = abyssal_render::world::sub_offset(offsets, 2);
                // The centres: the shadow is as large as the leaf, which is
                // thinner than the item of a hatch.
                let centre = |r: [f32; 4]| [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0];
                let at = centre(d);
                let drawn = [at[0] + o[0], at[1] + o[1]];
                let want = draw_point(centre(r), drift);
                assert!(
                    (drawn[0] - want[0]).abs() < 1.5 && (drawn[1] - want[1]).abs() < 1.5,
                    "door {}: drawn {drawn:?}, simulation {want:?}",
                    id.0
                );
            }
        };
        let sim = &mut loaded.sim;
        for _ in 0..30 {
            sim.tick();
        }
        let drift = sub_drift(sim, &loaded.sub_positions);
        let offsets = super::super::sub_frames::sub_offsets(sim, &loaded.sub_positions, drift);
        eprintln!("docked: drift {drift:?}, offsets {offsets:?}");
        assert!(
            offsets[1][0].abs() < 1.0 && offsets[1][1].abs() < 1.0,
            "docked"
        );
        check(sim, &offsets, drift);
        // Undock with the drone port's toggle, then let it drift; a push
        // makes the drift large whatever the buoyancy does.
        let port = sim
            .docking_ports()
            .into_iter()
            .find(|p| p.sub == Some(1) && p.docked)
            .expect("the drone's docked port");
        assert!(sim.deliver_signal(port.id, "toggle", "1"));
        assert!(sim.docked_to(1).is_empty(), "undocked");
        for _ in 0..120 {
            sim.tick();
        }
        sim.world_mut()
            .resource_mut::<abyssal_sim::sim::Physics>()
            .0
            .move_submarine(1, [-150.0, -250.0]);
        for _ in 0..60 {
            sim.tick();
        }
        let drift = sub_drift(sim, &loaded.sub_positions);
        let offsets = super::super::sub_frames::sub_offsets(sim, &loaded.sub_positions, drift);
        eprintln!("undocked: drift {drift:?}, offsets {offsets:?}");
        assert_eq!(offsets[0], [0.0, 0.0], "Kastrull stays in its own frame");
        assert!(
            offsets[1][0] < -100.0 && offsets[1][1] < -200.0,
            "the drone drifted away: {offsets:?}"
        );
        check(sim, &offsets, drift);
        // Lights and LOS segments of the drone move with it.
        let lights = abyssal_render::world::placed_lights(&scene, &offsets);
        let moved = (0..scene.lights.len())
            .filter(|&i| scene.subs.light(i) == 2)
            .inspect(|&i| {
                let (a, b) = (scene.lights[i].position, lights[i].position);
                let by = [b[0] - a[0], b[1] - a[1]];
                let off = (by[0] - offsets[1][0]).hypot(by[1] - offsets[1][1]);
                assert!(off < 0.01, "light {i} moved by {by:?}: {offsets:?}");
            })
            .count();
        eprintln!("drone lights moved: {moved}");
        let open = vec![0.0; scene.casters.door_shadows.len()];
        assert_ne!(
            abyssal_render::world::placed_los_segments(&scene.casters, &open, &offsets),
            abyssal_render::world::los_segments_now(&scene.casters, &open)
        );
    }

    /// A vanilla discharge coil (Orca's, `misc-item-components.md` §2.2,
    /// §12) fires on `trigger_in`: the simulation reports its arcs while
    /// they are visible and the view turns them into sprites of the
    /// install's `Electricity.png` (§2.13).
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    #[allow(clippy::print_stderr)]
    fn a_vanilla_coil_draws_its_arcs() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = crate::play::load_content(&install, &Settings::default()).expect("content");
        // Orca's supercapacitor is saved charged (§2.2); other coils may
        // start without power.
        {
            let sub = "Orca";
            let mut setup = setup(false, false);
            setup.setup.sub = PathBuf::from(sub);
            let mut loaded = build(&content, &setup);
            let texture = loaded.electricity.expect("Electricity.png in the scene");
            let path = &loaded.scene.textures[texture as usize];
            assert!(
                path.to_string_lossy()
                    .to_lowercase()
                    .ends_with("content/lights/electricity.png"),
                "{}",
                path.display()
            );
            let sim = &mut loaded.sim;
            let coils: Vec<EntityId> = {
                let world = sim.world();
                world
                    .resource::<abyssal_sim::sim::EntityOrder>()
                    .items
                    .iter()
                    .filter(|&&e| {
                        world
                            .get::<abyssal_sim::sim::ItemRef>(e)
                            .and_then(|r| content.prefabs.items.get(r.prefab))
                            .is_some_and(|p| p.identifier == "dischargecoil")
                    })
                    .filter_map(|&e| world.get::<abyssal_sim::sim::GameId>(e).map(|g| g.0))
                    .collect()
            };
            assert!(!coils.is_empty(), "{sub} has a coil");
            for _ in 0..10 {
                sim.tick();
            }
            assert!(sim.discharge_arcs().is_empty(), "nothing before a use");
            assert!(sim.deliver_signal(coils[0], "trigger_in", "1"));
            let mut crackles = false;
            let mut visible = 0;
            let mut quads = 0;
            let mut visuals = super::super::misc_items::MiscVisuals::default();
            for _ in 0..40 {
                sim.tick();
                crackles |= sim.effect_hooks().iter().any(|h| {
                    let file = |s: &abyssal_xml::Element| s.attr("file").unwrap_or("").to_owned();
                    let mut files = h.effect.sounds.iter().map(file);
                    files.any(|f| f.to_lowercase().contains("electricaldischarge"))
                });
                let arcs = sim.discharge_arcs();
                if arcs.is_empty() {
                    continue;
                }
                visible += 1;
                let sprites = visuals.arc_sprites(
                    &arcs,
                    &content.prefabs,
                    Some(texture),
                    sim.ticks(),
                    &|p| p,
                );
                if quads == 0 {
                    eprintln!(
                        "{sub}: {} nodes, {} sprites",
                        arcs[0].nodes.len(),
                        sprites.len()
                    );
                }
                assert!(sprites.iter().all(|q| q.texture == texture));
                quads = quads.max(sprites.len());
            }
            eprintln!("{sub}: arcs visible for {visible} ticks, up to {quads} sprites");
            assert_eq!(visible, 16, "{sub}: the discharge tick and 15 more (§2.5)");
            assert!(quads > 0, "{sub}: the arcs are drawn");
            assert!(crackles, "{sub}: the discharge has its sound");
        }
    }

    /// `play --sub Humpback --reactor-on`: the controlled captain walks
    /// when the movement binding is held.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    #[allow(clippy::print_stderr)]
    fn the_controlled_captain_walks_in_the_play_setup() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = crate::play::load_content(&install, &Settings::default()).expect("content");
        for (reactor, supplies) in [(true, true), (false, false), (true, false), (false, true)] {
            let setup = setup(reactor, supplies);
            let mut loaded = build(&content, &setup);
            let sim = &mut loaded.sim;
            let id = *loaded.crew.first().expect("crew");
            sim.set_controlled(Some(id));
            sim.set_character_input(id, Some(MovementInput::default()));
            for _ in 0..60 {
                sim.tick();
            }
            let start = position(sim, id);
            sim.set_character_input(
                id,
                Some(MovementInput {
                    right: true,
                    ..MovementInput::default()
                }),
            );
            let mut track = Vec::new();
            for t in 0..120 {
                sim.tick();
                if t % 20 == 0 {
                    track.push(position(sim, id));
                }
            }
            let end = position(sim, id);
            eprintln!("reactor {reactor} supplies {supplies}: {start:?} -> {end:?} {track:?}");
            assert!(
                (end[0] - start[0]).abs() > 50.0,
                "captain did not walk (reactor {reactor}, supplies {supplies}): {start:?} -> {end:?}"
            );
        }
    }
}
