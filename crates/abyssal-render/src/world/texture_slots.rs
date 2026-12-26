// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which scene textures to load and when (`docs/adr/0023-texture-pipeline.md`
//! §2): the static parts' textures when the scene arrives, every other one
//! when a frame first draws it, and the rest in the background in index
//! order. A texture a frame draws is always loaded before the frame is
//! recorded, so when a texture arrives never changes the image.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, mpsc};

use super::WHITE_TEXTURE as WHITE;
use super::renderer::Slot;
use super::{WorldFrame, WorldScene};
use crate::{GpuContext, Texels, TextureLoadError, TextureLoader};

/// Background-loaded textures uploaded per frame at most (bounds the
/// upload work a frame does for textures nothing draws yet).
pub(super) const PREFETCH_PER_FRAME: usize = 2;

/// The scene textures the static parts draw: the sprite lists, the lights,
/// the wall damage stencil, the water bump map and the LOS penumbra.
pub(super) fn static_textures(scene: &WorldScene) -> Vec<u32> {
    let lists = &scene.lists;
    let sprites = [
        &lists.back_structures,
        &lists.back,
        &lists.walls,
        &lists.front,
        &lists.light_sprites,
    ];
    sprites
        .into_iter()
        .flat_map(|l| l.iter().map(|s| s.texture))
        .chain(scene.lights.iter().map(|l| l.texture))
        .chain(scene.wall_stencil)
        .chain(scene.bump_texture)
        .chain(scene.penumbra_texture)
        .collect()
}

/// The scene textures this frame's per-frame parts draw: particles,
/// decals, backdrop, glows, discharge arcs and per-frame lights.
pub(super) fn frame_textures(frame: &WorldFrame) -> Vec<u32> {
    frame
        .particles
        .all()
        .into_iter()
        .chain([
            frame.gap_glows.as_slice(),
            frame.halos.as_slice(),
            frame.electrical_arcs.as_slice(),
            frame.light.sprites.as_slice(),
        ])
        .flat_map(|l| l.iter().map(|s| s.texture))
        .chain(frame.dynamic_lights.iter().map(|l| l.texture))
        .chain(
            frame
                .los
                .iter()
                .filter_map(|l| l.vision.as_ref())
                .map(|s| s.texture),
        )
        .collect()
}

/// The indices in `wanted` whose slot is still unloaded, ascending and
/// without repeats (the load order; independent of frame timing).
pub(super) fn unloaded(slots: &[Slot], mut wanted: Vec<u32>) -> Vec<u32> {
    wanted.retain(|&i| i != WHITE && slots.get(i as usize).is_some_and(Slot::is_unloaded));
    wanted.sort_unstable();
    wanted.dedup();
    wanted
}

/// What was made of files for one scene, sorted for the files of the next; `None`: the next has to
/// load it. What the next does not use is dropped.
pub(super) fn carried<T>(
    before: impl Iterator<Item = (Arc<Path>, T)>,
    files: &[Arc<Path>],
) -> Vec<Option<T>> {
    let mut before: HashMap<Arc<Path>, T> = before.collect();
    files.iter().map(|path| before.remove(path)).collect()
}

/// Submits the uploads recorded so far and lets wgpu free the staging
/// memory of finished ones, so a long load does not hold every texture's
/// texels in staging buffers at once.
pub(super) fn flush_uploads(gpu: &GpuContext) {
    gpu.queue.submit(std::iter::empty());
    if let Err(e) = gpu.device.poll(wgpu::PollType::Poll) {
        tracing::debug!("poll after texture uploads: {e}");
    }
}

/// One decoded background load.
type Loaded = (u32, Result<Texels, TextureLoadError>);

/// The background loader of one scene: a thread that reads the textures
/// not loaded when it starts, in index order, handing them over through a
/// short queue (so decoded texels never pile up in memory).
#[derive(Debug, Default)]
pub(super) struct Prefetch {
    started: bool,
    receiver: Option<mpsc::Receiver<Loaded>>,
}

impl Prefetch {
    /// Starts loading the unloaded textures of `scene` (once per scene).
    pub(super) fn start(
        &mut self,
        scene: &Arc<WorldScene>,
        slots: &[Slot],
        loader: &TextureLoader,
    ) {
        if self.started {
            return;
        }
        self.started = true;
        let todo = unloaded(slots, (0..slots.len() as u32).collect());
        if todo.is_empty() {
            return;
        }
        let (send, receive) = mpsc::sync_channel(PREFETCH_PER_FRAME);
        let scene = Arc::clone(scene);
        let loader = loader.clone();
        let spawned = std::thread::Builder::new()
            .name("texture prefetch".into())
            .spawn(move || {
                for i in todo {
                    let Some(path) = scene.textures.get(i as usize) else {
                        continue;
                    };
                    // Stops when the renderer dropped the receiver.
                    if send.send((i, loader.read(path.as_ref()))).is_err() {
                        return;
                    }
                }
            });
        match spawned {
            Ok(_) => self.receiver = Some(receive),
            Err(e) => tracing::warn!("texture prefetch thread: {e}"),
        }
    }

    /// Up to `limit` finished loads.
    pub(super) fn take_ready(&mut self, limit: usize) -> Vec<Loaded> {
        let Some(receiver) = &self.receiver else {
            return Vec::new();
        };
        let mut ready = Vec::new();
        while ready.len() < limit {
            match receiver.try_recv() {
                Ok(loaded) => ready.push(loaded),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.receiver = None;
                    break;
                }
            }
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{SceneSprite, WorldLight, WorldSprite};

    fn sprite(texture: u32) -> SceneSprite {
        SceneSprite {
            texture,
            sprite: <WorldSprite as bytemuck::Zeroable>::zeroed(),
        }
    }

    #[test]
    fn a_new_scene_keeps_what_the_last_one_has_loaded() {
        let path = |name: &str| Arc::<Path>::from(Path::new(name));
        let before = [("a", 1), ("b", 2), ("c", 3)].map(|(p, v)| (path(p), v));
        // Another order, one that is new, and one that nobody wants any more.
        let now = carried(before.into_iter(), &["c", "new", "a"].map(path));
        assert_eq!(now, [Some(3), None, Some(1)]);
    }

    #[test]
    fn unloaded_is_sorted_unique_and_skips_loaded_missing_and_white() {
        let slots = vec![
            Slot::Unloaded,
            Slot::Missing,
            Slot::Unloaded,
            Slot::Unloaded,
        ];
        assert_eq!(
            unloaded(&slots, vec![3, 0, WHITE, 3, 1, 9, 0]),
            vec![0, 3],
            "ascending, deduplicated, only unloaded slots that exist"
        );
    }

    #[test]
    fn load_order_does_not_depend_on_reference_order() {
        let slots: Vec<Slot> = (0..6).map(|_| Slot::Unloaded).collect();
        let a = unloaded(&slots, vec![5, 1, 3, 1]);
        let b = unloaded(&slots, vec![3, 1, 5]);
        assert_eq!(a, b);
        assert_eq!(a, vec![1, 3, 5]);
    }

    #[test]
    fn static_textures_cover_lists_lights_and_special_maps() {
        let mut scene = WorldScene::default();
        scene.lists.back = vec![sprite(4), sprite(WHITE)];
        scene.lists.front = vec![sprite(2)];
        scene.lists.light_sprites = vec![sprite(7)];
        scene.lights = vec![WorldLight {
            position: [0.0; 2],
            range: 1.0,
            color: [1.0; 4],
            texture: 1,
            cast_shadows: false,
            behind_subs: false,
            anim: Default::default(),
            origin: WorldLight::CENTRED,
            rotation: 0.0,
        }];
        scene.wall_stencil = Some(9);
        scene.bump_texture = Some(8);
        scene.penumbra_texture = Some(3);
        let mut got = static_textures(&scene);
        got.sort_unstable();
        assert_eq!(got, vec![1, 2, 3, 4, 7, 8, 9, WHITE]);
    }
}
