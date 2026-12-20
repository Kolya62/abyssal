// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client thread of the submarine view: loads the sub, builds the
//! scene and moves the free camera (`docs/adr/0010`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::LosMode;
use abyssal_config::Settings;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::world::{BodyTransform, HullWater, LosView, WorldFrame};
use abyssal_sim::World;
use abyssal_sim::{EntityId, PhysicsScene, SimOptions, Simulation};
use abyssal_ui::{InputEvent, MouseButton, UiDrawList};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;

use super::camera::{CameraInput, FreeCamera};
use super::characters::{CharacterViews, FrameInputs, ViewRect};
use super::particles::draw::{SpriteTable, sprite_table};
use super::particles::gaps::GapEmitter;
use super::particles::{Env, ParticleSystem};
use super::scene::{SceneBuilder, light_brightness};
use super::screen_effects::{ViewerFx, los_color};
use crate::play::render::Frame;
use crate::play::{Content, UserEvent};

/// What the view needs besides the content.
pub struct ViewSetup {
    /// Player settings (key bindings, chromatic aberration).
    pub settings: Settings,
    /// Window size.
    pub size: (u32, u32),
    /// Display rate.
    pub rate_hz: u32,
    /// The submarine: a file path or a name from `Content/Submarines`.
    pub sub: PathBuf,
    /// Initial camera: x, y, zoom.
    pub camera: Option<[f32; 3]>,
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
    walls: std::collections::HashMap<EntityId, (usize, usize)>,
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
    /// Texture of per-frame point lights (fires).
    light_texture: Option<u32>,
}

fn load_scene(content: &Content, sub: &Path) -> anyhow::Result<Loaded> {
    let path = find_sub(&content.install_root, sub)
        .ok_or_else(|| anyhow::anyhow!("submarine not found: {}", sub.display()))?;
    let started = Instant::now();
    let doc = abyssal_formats::sub_file::read_submarine_file(&path)?;
    let mut world = World::new();
    let index = world.load_submarine(&doc.root, &content.prefabs, [0.0, 0.0])?;
    for sub in &world.submarines {
        for issue in &sub.issues {
            tracing::warn!("{}: {issue}", sub.name);
        }
    }
    let name = world.submarines[index].name.clone();
    let entities: usize = world.submarines.iter().map(|s| s.entities.len()).sum();
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let resolve = move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
    // Like the original's sub editor test mode (`physics.md` §6.4.1): the
    // submarine bodies get buoyancy and drag without a level, and every
    // loaded sub's ballast is neutralised once. The view follows sub 0
    // (`sub_drift`).
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    let mut sim = Simulation::new(&world, &content.prefabs, options);
    for sub in 0..world.submarines.len() {
        sim.neutralize_ballast(sub);
    }
    // No repair interface yet (`repair.md` §9 hooks): selecting a damaged
    // item starts repairing it with the held tools.
    let mut repair = sim.repair_config();
    repair.start_on_select = true;
    sim.set_repair_config(repair);
    for issue in sim.physics().issues() {
        tracing::warn!("physics: {issue}");
    }
    let dynamic: Vec<EntityId> = sim.physics().dynamic_items().collect();
    let doors: Vec<EntityId> = sim.snapshot().doors.iter().map(|d| d.id).collect();
    let mut builder = SceneBuilder::new(&content.prefabs, &resolve);
    builder.set_dynamic(&dynamic);
    builder.set_doors(&doors);
    builder.add_world(&world);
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
    let hull_ids = builder.hull_ids().to_vec();
    let door_ids = builder.door_ids().to_vec();
    let wall_ids = builder.wall_ids().to_vec();
    let light_texture = builder.default_light_texture();
    let scene = builder.finish(1);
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
        light_texture,
    })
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
fn particle_env(sim: &Simulation, view: [f32; 4]) -> Env {
    let flow = abyssal_sim::sim::water::flow_view(sim.world());
    let velocities = (0..flow.sub_world.len())
        .map(|i| {
            let v = sim.physics().submarine_velocity(i);
            [v.x, v.y]
        })
        .collect();
    Env::from_flow(&flow, velocities, view)
}

/// Runs until the window closes or Escape is pressed.
pub fn run(
    mut content: Content,
    setup: ViewSetup,
    input: Receiver<InputEvent>,
    mut frames: triple_buffer::Input<Frame>,
    proxy: EventLoopProxy<UserEvent>,
) {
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
            light_texture,
        } = load_scene(&content, &setup.sub)?;
        // World sounds (`world-audio.md`): the view is the game screen; the
        // music follows the in-game type rules (§14.1).
        let mut sound_content = std::mem::take(&mut content.sounds);
        let world_sounds = std::mem::take(&mut sound_content.world);
        let mut audio_settings = setup.settings.audio.clone();
        let mut sound = crate::play::sound::SoundSystem::start(&mut audio_settings, sound_content);
        sound.set_game_music(Some(crate::play::sound::GameMusic {
            kind: "default".to_owned(),
            intensity: 0.0,
        }));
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
        let mut camera = FreeCamera::new(origin, size);
        if let Some([x, y, z]) = setup.camera {
            camera.camera.position = [x, y];
            camera.camera.zoom = z;
            camera.target_zoom = z;
        }
        let controls = &setup.settings.controls;
        let bind = |name: &str| controls.binding(name);
        let (left, right, up, down) = (bind("Left"), bind("Right"), bind("Up"), bind("Down"));
        let (run_key, crouch_key, ragdoll_key) = (bind("Run"), bind("Crouch"), bind("Ragdoll"));
        // Debug character control: H spawns a human and takes control of
        // it; Q cycles control through the spawned characters and back to
        // the free camera. The movement bindings then drive the character
        // (`animation.md` §4) and the camera follows it.
        let mut spawned: Vec<EntityId> = Vec::new();
        let mut controlled: Option<EntityId> = None;
        let mut cycle_control = false;
        let mut held: Vec<String> = Vec::new();
        // Interaction (`interaction.md` §2): bindings hit since the last
        // tick, and the controlled character's last interaction state.
        let interaction_keys = super::interaction::InteractionKeys::new(controls);
        // The inventory interface (`inventory-hud.md`); K gives the
        // controlled human the equipment of its screenshot scenario.
        let mut inventory = super::inventory::InventoryView::new(&content, &setup.settings, size)?;
        let mut give_kit = false;
        let mut last_frame = Instant::now();
        let mut hits: Vec<String> = Vec::new();
        let mut last_view = abyssal_sim::sim::interaction::InteractionView::default();
        let mut cursor = [size.0 as f32 / 2.0, size.1 as f32 / 2.0];
        let mut middle = false;
        let mut lighting = true;
        let mut aberration = setup.settings.graphics.chromatic_aberration;
        // Debug view point for line of sight (the view has no character).
        let mut eye: Option<[f32; 2]> = None;
        let mut place_eye = false;
        let mut toggle_door = false;
        // Pending B presses (scripted presses may arrive in one frame).
        let mut break_walls = 0u32;
        let mut fix_walls = false;
        // Debug: O opens (or closes again) every door and hatch.
        let mut all_doors: Option<bool> = None;
        let mut doors_open = false;
        let los_mode = setup.settings.graphics.los_mode;
        let tick = Duration::from_secs_f64(1.0 / f64::from(setup.rate_hz.max(1)));
        let step = abyssal_sim::sim::STEP as f32;
        let mut wheel = 0.0;
        let mut pan = [0.0_f32; 2];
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
        };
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
        let mut fx_keys: Vec<String> = Vec::new();
        // Weapons (`handheld-weapons.md`, `projectiles.md`): Y gives the
        // controlled human a revolver with 6 rounds, U a harpoon gun with
        // spears (aim with the Aim binding, fire with Shoot); X detonates
        // a debug explosion at the cursor.
        let mut weapon_fx = super::weapons::WeaponVisuals::default();
        let mut kits: Vec<String> = Vec::new();
        let mut explode = 0u32;
        let hull_index: std::collections::HashMap<EntityId, usize> = hull_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        loop {
            loop {
                let received = input.try_recv();
                if let Ok(ev) = &received {
                    inventory.event(ev);
                }
                match received {
                    Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => size = (w, h),
                    Ok(InputEvent::PointerMoved(p)) => {
                        if middle {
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
                            held.retain(|k| k != code);
                            if pressed {
                                held.push(code.to_owned());
                            } else {
                                hits.push(code.to_owned());
                            }
                        }
                    }
                    Ok(InputEvent::Wheel(lines)) => wheel += lines,
                    Ok(InputEvent::Key {
                        key,
                        pressed,
                        code,
                        repeat,
                    }) => {
                        if key == abyssal_ui::Key::Escape && pressed {
                            // Escape closes a container window first.
                            if inventory.window_open()
                                && let Some(id) = controlled
                            {
                                sim.select_item(id, None);
                                continue;
                            }
                            return Ok(());
                        }
                        let Some(code) = code else { continue };
                        if pressed && !repeat {
                            match code.as_str() {
                                "L" => lighting = !lighting,
                                "C" => aberration = !aberration,
                                "V" => place_eye = true,
                                // Debug door toggle only with the free
                                // camera (E is `Use` while controlling).
                                "E" if controlled.is_none() => toggle_door = true,
                                "B" => break_walls += 1,
                                "N" => fix_walls = true,
                                "O" => {
                                    doors_open = !doors_open;
                                    all_doors = Some(doors_open);
                                }
                                "H" => spawns.push(("human", cursor)),
                                "Q" => cycle_control = true,
                                "R" => start_fire += 1,
                                "J" => spawns.push(("crawler", cursor)),
                                "K" if controlled.is_some() => give_kit = true,
                                "Y" | "U" if controlled.is_some() => kits.push(code.clone()),
                                "X" => explode += 1,
                                "F5" | "F6" | "F7" | "F8" => fx_keys.push(code.clone()),
                                _ => {}
                            }
                        }
                        if pressed && !repeat {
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
            if std::mem::take(&mut give_kit)
                && let Some(id) = controlled
            {
                super::inventory::give_test_kit(&mut sim, id);
            }
            // The inventory interface takes the mouse first (§8.2, §8.5):
            // over it, or when a drag is released, the world sees no mouse
            // buttons.
            let frame_dt = last_frame.elapsed().as_secs_f32();
            last_frame = Instant::now();
            let to_world_drag = inventory.dragging()
                && controlled
                    .and_then(|id| sim.interaction(id))
                    .is_some_and(|v| v.selected.is_none());
            let hud = inventory.update(&mut sim, controlled, &content.prefabs, frame_dt);
            for s in &hud.sounds {
                sound.play_ui(*s);
            }
            if hud.close_window
                && let Some(id) = controlled
            {
                sim.select_item(id, None);
            }
            let ui_mouse = hud.mouse_on_inventory || hud.mouse_on_window || hud.clear_inputs;
            if ui_mouse {
                hits.retain(|h| {
                    !h.eq_ignore_ascii_case("PrimaryMouse")
                        && !h.eq_ignore_ascii_case("SecondaryMouse")
                });
            }
            let now = Instant::now();
            let ticks = clock.advance(now.duration_since(last).as_secs_f64());
            last = now;
            let is = |b: &str| held.iter().any(|k| k.eq_ignore_ascii_case(b));
            for _ in 0..ticks {
                // The movement bindings, and the arrow keys as well.
                let axis = |a: bool, b: bool| f32::from(u8::from(a)) - f32::from(u8::from(b));
                let direction = [
                    axis(is(&right) || is("Right"), is(&left) || is("Left")),
                    axis(is(&up) || is("Up"), is(&down) || is("Down")),
                ];
                if let Some(id) = controlled {
                    let movement = abyssal_sim::sim::characters::MovementInput {
                        left: is(&left) || is("Left"),
                        right: is(&right) || is("Right"),
                        up: is(&up) || is("Up"),
                        down: is(&down) || is("Down"),
                        run: is(&run_key),
                        crouch: is(&crouch_key),
                        ragdoll: is(&ragdoll_key),
                    };
                    sim.set_character_input(id, Some(movement));
                    let aim = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    sim.set_character_cursor(id, Some(aim));
                    let world_held = |b: &str| {
                        !(ui_mouse
                            && (b.eq_ignore_ascii_case("PrimaryMouse")
                                || b.eq_ignore_ascii_case("SecondaryMouse")))
                            && is(b)
                    };
                    let mut input = interaction_keys.input(&world_held, &hits);
                    // Over the inventory (unless an item is dragged to the
                    // world) the cursor counts as over UI (`interaction.md`
                    // §4.1).
                    input.cursor_over_ui = ui_mouse && !to_world_drag;
                    sim.set_interaction_input(id, input);
                }
                // Hits count for one tick.
                hits.clear();
                let input = CameraInput {
                    direction: if controlled.is_some() {
                        [0.0; 2]
                    } else {
                        direction
                    },
                    fast: is("LeftShift"),
                    slow: is("LeftControl"),
                    wheel: std::mem::take(&mut wheel),
                    cursor,
                    pan: std::mem::take(&mut pan),
                };
                camera.update(&input, step, size);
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
                let edit = f32::from(u8::from(is("F"))) - f32::from(u8::from(is("G")));
                // G is `Grab` while controlling: water edits need the free
                // camera.
                if edit != 0.0 && controlled.is_none() {
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    sim.edit_water(at, edit * 100_000.0 * step);
                }
                for (species, at) in std::mem::take(&mut spawns) {
                    let at = sim_point(camera.camera.screen_to_world(at, size), drift);
                    match sim.spawn_character(&content.characters, species, at) {
                        Ok(id) => {
                            tracing::info!("spawned {species} {} at {at:?}", id.0);
                            spawned.push(id);
                            if species == "human" {
                                super::interaction::equip_human(&mut sim, &content.characters, id);
                                if let Some(old) = controlled.replace(id) {
                                    sim.set_character_input(old, None);
                                    sim.set_character_cursor(old, None);
                                }
                                tracing::info!("controlling {species} {}", id.0);
                            }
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
                if explode > 0 {
                    explode -= 1;
                    let at = sim_point(camera.camera.screen_to_world(cursor, size), drift);
                    sim.explode_at(super::weapons::DEBUG_EXPLOSION, at, controlled);
                    tracing::info!("debug explosion at {at:?}");
                }
                for key in std::mem::take(&mut fx_keys) {
                    health_fx.debug_key(&mut sim, controlled, &key);
                }
                particles.update(&env, step, particle_limit);
                sim.tick();
                health_fx.tick(&mut sim, controlled);
                drift = sub_drift(&sim, &sub_positions);
                let weapon_events = sim.take_weapon_events();
                world_audio.tick(
                    &mut sim,
                    &super::audio::TickInputs {
                        controlled,
                        view_centre: sim_point(camera.camera.position, drift),
                        prefabs: &content.prefabs,
                        characters: &content.characters,
                        weapon_events: &weapon_events,
                    },
                    sound.engine(),
                );
                env = particle_env(&sim, sim_rect(view_rect(&camera.camera, size), drift));
                weapon_fx.tick(
                    &weapon_events,
                    &sim,
                    &content.prefabs,
                    &mut particles,
                    &env,
                    step,
                );
                gap_particles.emit(&mut particles, &env);
                let fires = sim.fires();
                if !fires.is_empty() || !fire_visuals.is_empty() {
                    let hull_info =
                        |f: &abyssal_sim::sim::FireSnapshot| super::particles::fire::FireHull {
                            index: hull_index.get(&f.hull).copied(),
                            oxygen_fraction: sim.hull_oxygen_fraction(f.hull).unwrap_or(0.0),
                        };
                    fire_visuals.update(&mut particles, &env, &fires, hull_info, step);
                }
            }
            particles.interpolate(clock.alpha());
            // The listener (`world-audio.md` §3.1): the controlled
            // character, else the camera centre; in simulation space.
            {
                let listener_at = controlled
                    .and_then(|id| {
                        abyssal_sim::sim::characters::snapshot(sim.world())
                            .into_iter()
                            .find(|s| s.id == id)
                    })
                    .map_or_else(
                        || sim_point(camera.camera.position, drift),
                        |c| c.collider.position,
                    );
                let mutes = world_audio.frame(
                    abyssal_audio::spatial::Listener::new(listener_at, camera.camera.zoom),
                    sound.engine(),
                );
                sound.set_music_muted(mutes);
                sound.set_game_music(Some(crate::play::sound::GameMusic {
                    kind: world_audio.music_type().to_owned(),
                    intensity: 0.0,
                }));
                let now = Instant::now();
                sound.update(now.duration_since(last_sound).as_secs_f32());
                last_sound = now;
            }
            let characters = {
                let snapshot = sim.snapshot();
                // The camera follows the controlled character.
                let view = controlled.and_then(|id| sim.interaction(id));
                if let Some(v) = &view {
                    super::interaction::log_changes(&last_view, v);
                    last_view = v.clone();
                }
                if let Some(c) =
                    controlled.and_then(|id| snapshot.characters.iter().find(|c| c.id == id))
                {
                    // A controller's focus target (periscope → turret,
                    // `interaction.md` §9.5) takes the camera.
                    let followed = view
                        .as_ref()
                        .and_then(|v| v.camera)
                        .map_or(c.collider.position, |(p, _)| p);
                    let target = draw_point(followed, drift);
                    let p = &mut camera.camera.position;
                    p[0] += (target[0] - p[0]) * 0.15;
                    p[1] += (target[1] - p[1]) * 0.15;
                }
                let ambient = |id: EntityId| {
                    hull_index
                        .get(&id)
                        .and_then(|&i| scene.hulls.get(i))
                        .map(|h| h.ambient)
                };
                character_views.frame(
                    &content.characters,
                    &FrameInputs {
                        characters: &shifted_characters(&snapshot.characters, drift),
                        alpha: clock.alpha(),
                        ticks,
                        dt: step,
                        view: ViewRect::of(&camera.camera, size),
                        zoom: camera.camera.zoom,
                        hull_ambient: &ambient,
                    },
                )
            };
            let mut particle_lists =
                super::particles::draw::lists(&particles, &particle_table, &env);
            shift_particles(&mut particle_lists, drift);
            let mut bodies: Vec<BodyTransform> = dynamic
                .iter()
                .map(|id| body_transform(sim.physics(), &sub_positions, *id))
                .collect();
            // Door leaves after the moving items (`SceneBuilder::set_doors`).
            let snapshot_doors = sim.snapshot().doors;
            let open_by_id: std::collections::HashMap<EntityId, f32> =
                snapshot_doors.iter().map(|d| (d.id, d.amount)).collect();
            let door_open: Vec<f32> = door_ids
                .iter()
                .map(|id| open_by_id.get(id).copied().unwrap_or(0.0))
                .collect();
            bodies.extend(snapshot_doors.iter().map(|d| BodyTransform {
                crop: d.amount,
                crop_axis: if d.horizontal { 2.0 } else { 1.0 },
                ..BodyTransform::default()
            }));
            let hull_water = hull_water(&sim, &hull_ids, &sub_positions);
            // Section damage for the damage shader (§8.1).
            let mut wall_damage = vec![0.0f32; scene.wall_sections.len()];
            for w in sim.snapshot().walls {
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
            // The view point (`world-rendering.md` §5.1–§5.2): the
            // controlled character's head, else the debug eye.
            let eye = controlled
                .and_then(|id| view_point(&sim, id, clock.alpha(), drift))
                .or(eye);
            let los = match (eye, los_mode) {
                (Some(eye), LosMode::Opaque) => Some(LosView {
                    eye,
                    color: [0.0, 0.0, 0.0, 1.0],
                }),
                (Some(eye), LosMode::Transparent) => Some(LosView {
                    eye,
                    color: los_color(scene.ambient, health_fx.overlay_timer()),
                }),
                _ => None,
            };
            // Fire lights (`fire.md` §14.1): ordinary shadow-casting point
            // lights with the default texture.
            let dynamic_lights: Vec<abyssal_render::world::WorldLight> = match light_texture {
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
                    })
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
                            }),
                    )
                    .collect(),
                None => Vec::new(),
            };
            let mut ui = UiDrawList::new(size);
            ui.clear = [0.0, 0.0, 0.0, 0.0];
            // The focused item's highlight (`interaction.md` §4.7).
            if let Some(rect) = controlled
                .and_then(|id| sim.interaction(id))
                .and_then(|v| v.focused_rect)
            {
                let to_screen =
                    |p: [f32; 2]| camera.camera.world_to_screen(draw_point(p, drift), size);
                super::interaction::highlight(&mut ui, rect, &to_screen);
            }
            // Flying projectiles and the aimed weapon's crosshair.
            {
                let to_screen =
                    |p: [f32; 2]| camera.camera.world_to_screen(draw_point(p, drift), size);
                super::weapons::draw_projectiles(&mut ui, &sim.projectiles(), &to_screen);
                if let Some(id) = controlled
                    && is(&controls.binding("Aim"))
                    && let Some((_, reloading)) = super::weapons::held_ranged(&sim, id)
                {
                    super::weapons::draw_crosshair(&mut ui, cursor, reloading);
                }
            }
            inventory.draw(&mut ui);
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
                        .map(|l| light_brightness(&l.anim, started.elapsed().as_secs_f32()))
                        .collect(),
                    los,
                    bodies,
                    hull_water,
                    door_open,
                    wall_damage,
                    particles: particle_lists,
                    characters,
                    dynamic_lights,
                    screen: health_fx.frame(setup.settings.graphics.radial_distortion),
                }),
            });
            next += tick;
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                None => next = now,
            }
        }
    })();
    let _ = proxy.send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
}

/// Where a controlled character looks from (`world-rendering.md` §5.2
/// step 2): its head's interpolated draw position, else the collider's.
/// The head-through-a-wall check is not done yet.
fn view_point(sim: &Simulation, id: EntityId, alpha: f32, drift: [f32; 2]) -> Option<[f32; 2]> {
    let c = abyssal_sim::sim::characters::snapshot(sim.world())
        .into_iter()
        .find(|c| c.id == id)?;
    let body = c
        .limbs
        .iter()
        .find(|l| l.limb_type == abyssal_content::characters::LimbType::Head && !l.severed)
        .map_or(&c.collider, |l| &l.body);
    let lerp = |a: f32, b: f32| a + (b - a) * alpha;
    let p = [
        lerp(body.prev_position[0], body.position[0]),
        lerp(body.prev_position[1], body.position[1]),
    ];
    Some(draw_point(p, drift))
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
    let snapshot = sim.snapshot();
    let by_id: std::collections::HashMap<EntityId, &abyssal_sim::sim::HullSnapshot> =
        snapshot.hulls.iter().map(|h| (h.id, h)).collect();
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

/// How far submarine 0 has moved since it was loaded (world px).
fn sub_drift(sim: &Simulation, loaded: &[[f32; 2]]) -> [f32; 2] {
    match (sim.physics().submarine_world_position(0), loaded.first()) {
        (Some(now), Some(at)) => [now[0] - at[0], now[1] - at[1]],
        _ => [0.0; 2],
    }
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
    characters: &[abyssal_sim::sim::CharacterSnapshot],
    drift: [f32; 2],
) -> Vec<abyssal_sim::sim::CharacterSnapshot> {
    let shift = |b: &mut abyssal_sim::sim::BodySnapshot| {
        b.position = draw_point(b.position, drift);
        b.prev_position = draw_point(b.prev_position, drift);
    };
    characters
        .iter()
        .cloned()
        .map(|mut c| {
            shift(&mut c.collider);
            for l in &mut c.limbs {
                shift(&mut l.body);
            }
            c
        })
        .collect()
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
    ] {
        for q in list.iter_mut() {
            q.sprite.pivot = draw_point(q.sprite.pivot, drift);
        }
    }
}
