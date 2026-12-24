// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Render-thread side: turns a [`UiDrawList`] into GPU draws.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, mpsc};

use abyssal_font::{FontError, TextItem, TextRenderer};
use abyssal_render::{
    BlendMode, ClipRect, GpuContext, Sprite, SpriteBatch, SpriteRenderer, Texels, Texture,
    TextureId, TextureLoader, wgpu,
};

use rayon::prelude::*;

use crate::draw::{DrawCmd, GuiWarm, TextureKey, UiDrawList, repeat};

/// Background-loaded GUI textures uploaded per frame at most
/// (`docs/adr/0027-interface-hitches.md`).
pub const PRELOAD_PER_FRAME: usize = 2;
/// A frame stops taking preloaded textures once it uploaded this many
/// bytes (one large sheet is enough for a frame).
const PRELOAD_BYTES_PER_FRAME: usize = 4 << 20;
/// Warmed-up font faces taken over per frame at most.
const FONTS_PER_FRAME: usize = 1;

/// Frames after a change of the preload list until pictures nobody drew
/// since are dropped.
const TRIM_FRAMES: u64 = 600;
/// Frames between two looks for pictures the world has loaded meanwhile.
const SHARE_FRAMES: u64 = 120;

/// A picture on the card.
#[derive(Debug, Clone, Copy)]
struct Loaded {
    slot: TextureId,
    /// In texels.
    size: [f32; 2],
    /// The frame it was last drawn in.
    drawn: u64,
}

/// One GUI texture file read: its texels or the error text.
type Decoded = Result<Texels, String>;

/// Reads and decodes a GUI texture file. The only decoder of GUI files, so
/// a preloaded texture is the same texture a first use would load.
fn decode(loader: &TextureLoader, path: &Path) -> Decoded {
    loader.read(path).map_err(|e| e.to_string())
}

/// The background loader of a GUI preload list: a thread that decodes the
/// files in list order, handing them over through a short queue.
#[derive(Debug)]
struct Preload {
    warm: GuiWarm,
    receiver: Option<mpsc::Receiver<(Arc<Path>, Decoded)>>,
}

impl Preload {
    fn start(warm: GuiWarm, loader: TextureLoader) -> Self {
        let (send, receive) = mpsc::sync_channel(PRELOAD_PER_FRAME);
        let files = Arc::clone(&warm.textures);
        let spawned = std::thread::Builder::new()
            .name("gui preload".into())
            .spawn(move || {
                for path in files.iter() {
                    // Stops when the renderer dropped the receiver.
                    let decoded = decode(&loader, path);
                    if send.send((Arc::clone(path), decoded)).is_err() {
                        return;
                    }
                }
            });
        let receiver = match spawned {
            Ok(_) => Some(receive),
            Err(e) => {
                tracing::warn!("gui preload thread: {e}");
                None
            }
        };
        Self { warm, receiver }
    }
}

/// GPU state for drawing GUI draw lists into targets of one format.
#[derive(Debug)]
pub struct UiRenderer {
    sprites: SpriteRenderer,
    text: TextRenderer,
    textures: HashMap<TextureKey, Option<Loaded>>,
    batch: SpriteBatch,
    /// Sprite slots of finished videos and dropped pictures, reused.
    free_slots: Vec<TextureId>,
    frame: u64,
    /// When to drop what the last preload list left unused, and whether
    /// large pictures too.
    trim: Option<(u64, bool)>,
    /// [`abyssal_render::SharedTextures::count`] at the last look.
    shared: u64,
    /// The current background preload.
    preload: Option<Preload>,
    loader: TextureLoader,
}

impl UiRenderer {
    /// Creates the renderer for targets of `format`.
    pub fn new(gpu: &GpuContext, format: wgpu::TextureFormat) -> Result<Self, FontError> {
        // Straight alpha for sprites and text: docs/specs/ui-style.md §2.5.
        let mut sprites = SpriteRenderer::new(gpu, format, BlendMode::Alpha);
        let white = Texture::from_rgba(gpu, 1, 1, &[255; 4], "white");
        let white = sprites.add_texture(gpu, white);
        let mut textures = HashMap::default();
        let white = Loaded {
            slot: white,
            size: [1.0, 1.0],
            drawn: 0,
        };
        textures.insert(TextureKey::White, Some(white));
        Ok(Self {
            sprites,
            text: TextRenderer::new()?,
            textures,
            batch: SpriteBatch::default(),
            free_slots: Vec::new(),
            frame: 0,
            trim: None,
            shared: 0,
            preload: None,
            loader: TextureLoader::uncompressed(),
        })
    }

    /// Loads files with the compression of `loader` from now on (the
    /// `compresstextures` setting; `docs/adr/0023-texture-pipeline.md` §4).
    /// Without this the interface draws their exact pixels.
    pub fn set_texture_loader(&mut self, loader: TextureLoader) {
        // Drawn at about their own size.
        self.loader = loader.with_mipmaps(false);
    }

    /// Starts a new background preload when `warm` is new, then takes a few
    /// finished loads and warmed-up fonts (`docs/adr/0027-interface-hitches.md`).
    /// What is drawn never waits for this: a texture or face needed before
    /// it arrives is loaded on the spot, as without a preload.
    fn warm_up(&mut self, gpu: &GpuContext, warm: Option<&GuiWarm>) {
        if let Some(warm) = warm
            && self.preload.as_ref().is_none_or(|p| p.warm != *warm)
        {
            tracing::info!(
                "gui preload: {} texture files{}",
                warm.textures.len(),
                if warm.fonts.is_some() {
                    ", fonts warming up"
                } else {
                    ""
                }
            );
            self.text.set_warmup(warm.fonts.clone());
            let large = self
                .preload
                .as_ref()
                .is_some_and(|p| p.warm.round != warm.round);
            self.trim = Some((self.frame + TRIM_FRAMES, large));
            self.preload = Some(Preload::start(warm.clone(), self.loader.clone()));
        }
        if self.text.warmup().is_some() {
            self.text
                .adopt_warm(gpu, &mut self.sprites, FONTS_PER_FRAME);
        }
        let Some(receiver) = self.preload.as_mut().and_then(|p| p.receiver.as_ref()) else {
            return;
        };
        let mut bytes = 0;
        let mut ready = Vec::new();
        while ready.len() < PRELOAD_PER_FRAME && bytes < PRELOAD_BYTES_PER_FRAME {
            match receiver.try_recv() {
                Ok((path, decoded)) => {
                    bytes += decoded.as_ref().map_or(0, |t| t.bytes().len());
                    ready.push((path, decoded));
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(p) = self.preload.as_mut() {
                        p.receiver = None;
                    }
                    break;
                }
            }
        }
        for (path, decoded) in ready {
            let key = TextureKey::File(path);
            if !self.textures.contains_key(&key) {
                let _hitch =
                    tracing::trace_span!(target: "abyssal::hitch", "texture_upload").entered();
                self.store_file(gpu, key, decoded);
            }
        }
    }

    /// True when no background preload is running or it handed over every
    /// file, and every warmed-up face was taken over (tests, measurements).
    pub fn warm_up_done(&self) -> bool {
        let textures = self.preload.as_ref().is_none_or(|p| p.receiver.is_none());
        let fonts = self
            .text
            .warmup()
            .is_none_or(|w| w.is_done() && w.all_taken());
        textures && fonts
    }

    /// Uploads a decoded file texture under `key` (a failed one is
    /// remembered as missing, so its error is reported once).
    fn store_file(&mut self, gpu: &GpuContext, key: TextureKey, decoded: Decoded) {
        let TextureKey::File(path) = &key else {
            return;
        };
        let loaded = match decoded {
            Ok(texels) => {
                // The world may have it: an item's icon is often its sheet.
                let texture = gpu
                    .textures
                    .find_full_size(path, self.loader.compresses())
                    .unwrap_or_else(|| TextureLoader::upload(gpu, path, &texels));
                Some(self.add(gpu, texture))
            }
            Err(e) => {
                tracing::warn!("{}: {e}", path.display());
                None
            }
        };
        self.textures.insert(key, loaded);
    }

    /// GPU memory of the loaded GUI textures (glyph atlases not counted).
    pub fn texture_memory(&self) -> abyssal_render::TextureMemory {
        self.sprites.texture_memory()
    }

    /// Size of a texture in pixels, loading it on first use.
    pub fn texture_size(&mut self, gpu: &GpuContext, key: &TextureKey) -> Option<[f32; 2]> {
        self.texture(gpu, key).map(|(_, size)| size)
    }

    fn texture(&mut self, gpu: &GpuContext, key: &TextureKey) -> Option<(TextureId, [f32; 2])> {
        if !self.textures.contains_key(key) {
            self.load(gpu, std::slice::from_ref(key));
        }
        let loaded = self.textures.get_mut(key)?.as_mut()?;
        loaded.drawn = self.frame;
        Some((loaded.slot, loaded.size))
    }

    /// Registers a texture, in a free slot if there is one.
    fn add(&mut self, gpu: &GpuContext, texture: Texture) -> Loaded {
        let size = [texture.width as f32, texture.height as f32];
        let slot = match self.free_slots.pop() {
            Some(slot) => {
                self.sprites.replace_texture(gpu, slot, texture);
                slot
            }
            None => self.sprites.add_texture(gpu, texture),
        };
        Loaded {
            slot,
            size,
            drawn: self.frame,
        }
    }

    /// Frees a slot: it keeps a 1 × 1 texture.
    fn free(&mut self, gpu: &GpuContext, slot: TextureId) {
        let empty = Texture::from_rgba(gpu, 1, 1, &[0, 0, 0, 255], "free slot");
        self.sprites.replace_texture(gpu, slot, empty);
        self.free_slots.push(slot);
    }

    /// Drops the pictures of files that the current preload list does not
    /// name and that were not drawn since it came: the menu's art in a
    /// round, icons of the last round. Drawn again, they load again. Large
    /// pictures stay between two rounds (the map would stop a frame anew).
    fn trim(&mut self, gpu: &GpuContext) {
        let Some((at, large)) = self.trim else {
            return;
        };
        if self.frame < at {
            return;
        }
        self.trim = None;
        let Some(warm) = self.preload.as_ref().map(|p| p.warm.clone()) else {
            return;
        };
        let listed: HashSet<&Path> = warm.textures.iter().map(AsRef::as_ref).collect();
        let since = at.saturating_sub(TRIM_FRAMES);
        let mut freed = Vec::new();
        self.textures.retain(|key, loaded| {
            let (TextureKey::File(path), Some(l)) = (key, loaded) else {
                return true;
            };
            let small =
                f64::from(l.size[0]) * f64::from(l.size[1]) * 4.0 <= PRELOAD_BYTES_PER_FRAME as f64;
            let keep = l.drawn > since || listed.contains(path.as_ref()) || !(large || small);
            if !keep {
                freed.push(l.slot);
            }
            keep
        });
        tracing::debug!("{} pictures of the interface dropped", freed.len());
        for slot in freed {
            self.free(gpu, slot);
        }
    }

    /// Takes the world's texture of a file, when the world loaded it with
    /// smaller levels after the interface loaded it without: one copy is
    /// enough.
    fn share_later(&mut self, gpu: &GpuContext) {
        let count = gpu.textures.count();
        if !self.frame.is_multiple_of(SHARE_FRAMES) || count == self.shared {
            return;
        }
        self.shared = count;
        for (key, loaded) in &self.textures {
            let (TextureKey::File(path), Some(l)) = (key, loaded) else {
                continue;
            };
            let own = self
                .sprites
                .texture(l.slot)
                .is_some_and(|t| t.texture.mip_level_count() == 1);
            if own
                && let Some(texture) = gpu
                    .textures
                    .find_with_levels(path, self.loader.compresses())
            {
                self.sprites.replace_texture(gpu, l.slot, texture);
            }
        }
    }

    /// Loads textures that are not loaded yet. Files are read and decoded in
    /// parallel on the worker pool; only the GPU upload happens here.
    fn load(&mut self, gpu: &GpuContext, keys: &[TextureKey]) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "texture_load").entered();
        for key in keys {
            if let TextureKey::Image(image) = key
                && !self.textures.contains_key(key)
            {
                let [w, h] = image.size;
                let loaded = (image.rgba.len() == (w as usize) * (h as usize) * 4
                    && w > 0
                    && h > 0)
                    .then(|| {
                        let texture = Texture::from_rgba(gpu, w, h, &image.rgba, "ui image");
                        self.add(gpu, texture)
                    });
                // Keyed by id only (see `UiImage`'s `Eq`): the map keeps no
                // copy of the pixels once they are on the GPU.
                let key = TextureKey::Image(Arc::new(crate::draw::UiImage {
                    id: image.id,
                    size: image.size,
                    rgba: Vec::new(),
                }));
                self.textures.insert(key, loaded);
            }
        }
        let mut wanted: Vec<&Arc<Path>> = keys
            .iter()
            .filter(|k| !self.textures.contains_key(*k))
            .filter_map(|k| match k {
                TextureKey::File(path) => Some(path),
                TextureKey::White | TextureKey::Image(_) | TextureKey::Video(_) => None,
            })
            .collect();
        wanted.sort();
        wanted.dedup();
        for path in &wanted {
            // What a preload missed (`RUST_LOG=abyssal::hitch=debug`).
            tracing::debug!(
                target: "abyssal::hitch",
                "GUI texture loaded on first use: {}",
                path.display()
            );
        }
        let mut missing = Vec::new();
        for path in wanted {
            let Some(texture) = gpu.textures.find_full_size(path, self.loader.compresses()) else {
                missing.push(path);
                continue;
            };
            let loaded = self.add(gpu, texture);
            let key = TextureKey::File(Arc::clone(path));
            self.textures.insert(key, Some(loaded));
        }
        let loader = &self.loader;
        let decoded: Vec<_> = missing
            .par_iter()
            .map(|path| (Arc::clone(path), decode(loader, path)))
            .collect();
        for (path, image) in decoded {
            self.store_file(gpu, TextureKey::File(path), image);
        }
    }

    /// Registers (or replaces) a video's picture texture for
    /// [`TextureKey::Video`] (`docs/adr/0022-video-playback.md`).
    pub fn set_video_texture(&mut self, gpu: &GpuContext, id: u64, texture: Texture) {
        let key = TextureKey::Video(id);
        if let Some(Some(old)) = self.textures.remove(&key) {
            self.free_slots.push(old.slot);
        }
        let loaded = self.add(gpu, texture);
        self.textures.insert(key, Some(loaded));
    }

    /// Forgets a finished video: its slot keeps a 1 × 1 texture, so the
    /// picture's memory is freed, and its key draws nothing.
    pub fn remove_video_texture(&mut self, gpu: &GpuContext, id: u64) {
        if let Some(Some(l)) = self.textures.remove(&TextureKey::Video(id)) {
            self.free(gpu, l.slot);
        }
    }

    /// Prepares `list` for drawing: loads textures, rasterises glyphs and
    /// fills the sprite batch. Call before [`UiRenderer::draw`].
    pub fn prepare(&mut self, gpu: &GpuContext, list: &UiDrawList) {
        self.frame += 1;
        self.warm_up(gpu, list.warm.as_ref());
        self.trim(gpu);
        self.share_later(gpu);
        let missing: Vec<TextureKey> = list
            .cmds
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Quad { texture, .. }
                | DrawCmd::Rotated { texture, .. }
                | DrawCmd::Multiply { texture, .. }
                | DrawCmd::Noise { texture, .. }
                    if !self.textures.contains_key(texture) =>
                {
                    Some(texture.clone())
                }
                _ => None,
            })
            .collect();
        if !missing.is_empty() {
            self.load(gpu, &missing);
        }
        let mut batch = std::mem::take(&mut self.batch);
        batch.clear();
        for cmd in &list.cmds {
            match cmd {
                DrawCmd::Quad {
                    texture,
                    dst,
                    src,
                    color,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [0.0; 4],
                        },
                    );
                }
                DrawCmd::Rotated {
                    texture,
                    dst,
                    src,
                    color,
                    rotation,
                    pivot,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [*rotation, pivot[0], pivot[1], 0.0],
                        },
                    );
                }
                DrawCmd::Multiply {
                    texture,
                    dst,
                    src,
                    color,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [0.0, 0.0, 0.0, 2.0],
                        },
                    );
                }
                DrawCmd::Noise {
                    texture,
                    source,
                    dst,
                    scale,
                    color,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let start = [fastrand::f32() * source[2], fastrand::f32() * source[3]];
                    repeat(*source, *dst, start, *scale, |dst, [x, y, w, h]| {
                        batch.push(
                            id,
                            Sprite {
                                dst,
                                uv: [x / size[0], y / size[1], w / size[0], h / size[1]],
                                color: *color,
                                rotation: [0.0; 4],
                            },
                        );
                    });
                }
                DrawCmd::Text {
                    font,
                    text,
                    origin,
                    color,
                    scale,
                    align,
                    colors,
                } => {
                    let item = TextItem {
                        font: Arc::as_ref(font),
                        text,
                        origin: *origin,
                        color: *color,
                        scale: *scale,
                        align: *align,
                        glyph_colors: colors.as_deref(),
                    };
                    if let Err(e) = self.text.draw(gpu, &mut self.sprites, &mut batch, &item) {
                        tracing::warn!("text: {e}");
                    }
                }
                DrawCmd::Clip(clip) => {
                    batch.set_clip(clip.map(to_pixels));
                }
                DrawCmd::Additive(on) => batch.set_mode(if *on { 3.0 } else { 0.0 }),
            }
        }
        self.batch = batch;
    }

    /// Records the prepared list into `pass`.
    pub fn draw(
        &mut self,
        gpu: &GpuContext,
        pass: &mut wgpu::RenderPass<'_>,
        target_size: (u32, u32),
    ) {
        self.sprites.draw(gpu, pass, &self.batch, target_size);
    }
}

/// A clip rectangle in whole pixels; fractional edges round outwards.
fn to_pixels([x, y, w, h]: [f32; 4]) -> ClipRect {
    let x0 = x.max(0.0).floor();
    let y0 = y.max(0.0).floor();
    let x1 = (x + w).max(0.0).ceil();
    let y1 = (y + h).max(0.0).ceil();
    // Float-to-int `as` saturates; values are non-negative here.
    [
        x0 as u32,
        y0 as u32,
        (x1 - x0).max(0.0) as u32,
        (y1 - y0).max(0.0) as u32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preload_hands_over_files_in_list_order_with_first_use_pixels() {
        let dir = std::env::temp_dir().join(format!("abyssal-gui-preload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let mut files: Vec<Arc<Path>> = Vec::new();
        for (i, name) in ["c.png", "a.png", "b.png", "missing.png"]
            .iter()
            .enumerate()
        {
            let path = dir.join(name);
            if *name != "missing.png" {
                let px = [i as u8 * 60, 10, 200, 255].repeat(6);
                image::save_buffer(&path, &px, 3, 2, image::ExtendedColorType::Rgba8).expect("png");
            }
            files.push(Arc::from(path.as_path()));
        }
        let warm = GuiWarm {
            textures: files.clone().into(),
            fonts: None,
            round: false,
        };
        let loader = TextureLoader::uncompressed();
        let preload = Preload::start(warm, loader.clone());
        let receiver = preload.receiver.as_ref().expect("thread");
        let got: Vec<(Arc<Path>, Decoded)> = receiver.iter().collect();
        let order: Vec<&Arc<Path>> = got.iter().map(|(p, _)| p).collect();
        assert_eq!(order, files.iter().collect::<Vec<_>>(), "list order");
        for (path, decoded) in &got {
            assert_eq!(
                decoded,
                &decode(&loader, path),
                "same pixels as a first use"
            );
        }
        assert!(
            got[3].1.is_err(),
            "a missing file is handed over as an error"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clip_rounds_outwards_and_clamps() {
        assert_eq!(to_pixels([1.5, 2.2, 3.0, 4.0]), [1, 2, 4, 5]);
        assert_eq!(to_pixels([-5.0, -5.0, 10.0, 10.0]), [0, 0, 5, 5]);
    }
}
