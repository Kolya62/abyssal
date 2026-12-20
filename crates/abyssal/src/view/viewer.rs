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
use abyssal_render::world::{BodyTransform, LosView, WorldFrame};
use abyssal_sim::World;
use abyssal_sim::{EntityId, PhysicsScene};
use abyssal_ui::{InputEvent, MouseButton, UiDrawList};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;

use super::camera::{CameraInput, FreeCamera};
use super::scene::{SceneBuilder, light_brightness};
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
    physics: PhysicsScene,
    /// Items with moving bodies, in `WorldFrame::bodies` order.
    dynamic: Vec<EntityId>,
    /// World position of each submarine.
    sub_positions: Vec<[f32; 2]>,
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
    let physics = PhysicsScene::new(&world, &content.prefabs);
    for issue in physics.issues() {
        tracing::warn!("physics: {issue}");
    }
    let dynamic: Vec<EntityId> = physics.dynamic_items().collect();
    let mut builder = SceneBuilder::new(&content.prefabs, &resolve);
    builder.set_dynamic(&dynamic);
    builder.add_world(&world);
    let scene = builder.finish(1);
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
        physics,
        dynamic,
        sub_positions: world.submarines.iter().map(|s| s.position).collect(),
    })
}

/// Runs until the window closes or Escape is pressed.
pub fn run(
    content: Content,
    setup: ViewSetup,
    input: Receiver<InputEvent>,
    mut frames: triple_buffer::Input<Frame>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let result = (|| -> anyhow::Result<()> {
        let Loaded {
            scene,
            origin,
            mut physics,
            dynamic,
            sub_positions,
        } = load_scene(&content, &setup.sub)?;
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
        let mut held: Vec<String> = Vec::new();
        let mut cursor = [size.0 as f32 / 2.0, size.1 as f32 / 2.0];
        let mut middle = false;
        let mut lighting = true;
        let mut aberration = setup.settings.graphics.chromatic_aberration;
        // Debug view point for line of sight (the view has no character).
        let mut eye: Option<[f32; 2]> = None;
        let mut place_eye = false;
        let los_mode = setup.settings.graphics.los_mode;
        let tick = Duration::from_secs_f64(1.0 / f64::from(setup.rate_hz.max(1)));
        let step = 1.0 / 60.0;
        let mut accumulator = 0.0_f32;
        let mut wheel = 0.0;
        let mut pan = [0.0_f32; 2];
        let mut last = Instant::now();
        let mut next = Instant::now();
        let started = Instant::now();
        loop {
            loop {
                match input.try_recv() {
                    Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => size = (w, h),
                    Ok(InputEvent::PointerMoved(p)) => {
                        if middle {
                            pan[0] += p[0] - cursor[0];
                            pan[1] += p[1] - cursor[1];
                        }
                        cursor = p;
                    }
                    Ok(InputEvent::Button {
                        button: MouseButton::Middle,
                        pressed,
                    }) => middle = pressed,
                    Ok(InputEvent::Wheel(lines)) => wheel += lines,
                    Ok(InputEvent::Key {
                        key,
                        pressed,
                        code,
                        repeat,
                    }) => {
                        if key == abyssal_ui::Key::Escape && pressed {
                            return Ok(());
                        }
                        let Some(code) = code else { continue };
                        if pressed && !repeat {
                            match code.as_str() {
                                "L" => lighting = !lighting,
                                "C" => aberration = !aberration,
                                "V" => place_eye = true,
                                _ => {}
                            }
                        }
                        held.retain(|k| *k != code);
                        if pressed {
                            held.push(code);
                        }
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let now = Instant::now();
            accumulator += now.duration_since(last).as_secs_f32().min(0.25);
            last = now;
            let is = |b: &str| held.iter().any(|k| k.eq_ignore_ascii_case(b));
            while accumulator >= step {
                accumulator -= step;
                let direction = [
                    f32::from(u8::from(is(&right))) - f32::from(u8::from(is(&left))),
                    f32::from(u8::from(is(&up))) - f32::from(u8::from(is(&down))),
                ];
                let input = CameraInput {
                    direction,
                    fast: is("LeftShift"),
                    slow: is("LeftControl"),
                    wheel: std::mem::take(&mut wheel),
                    cursor,
                    pan: std::mem::take(&mut pan),
                };
                camera.update(&input, step, size);
                physics.step();
            }
            let bodies: Vec<BodyTransform> = dynamic
                .iter()
                .map(|id| body_transform(&physics, &sub_positions, *id))
                .collect();
            if std::mem::take(&mut place_eye) {
                eye = match eye {
                    Some(_) => None,
                    None => Some(camera.camera.screen_to_world(cursor, size)),
                };
            }
            let los = match (eye, los_mode) {
                (Some(eye), LosMode::Opaque) => Some(LosView {
                    eye,
                    color: [0.0, 0.0, 0.0, 1.0],
                }),
                (Some(eye), LosMode::Transparent) => Some(LosView {
                    eye,
                    color: scene.ambient,
                }),
                _ => None,
            };
            let mut ui = UiDrawList::new(size);
            ui.clear = [0.0, 0.0, 0.0, 0.0];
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
        pad: [0.0; 3],
    }
}
