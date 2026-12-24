// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One copy of a picture on the graphics card for everybody who draws it
//! (`docs/adr/0023-texture-pipeline.md` §2). The scene, the characters and
//! the interface each keep their own list of textures, and many files are in
//! two of them: an item's sheet lies on the floor, in a hand and in a slot.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use abyssal_core::collections::HashMap;

use crate::Texture;

/// What of a file is on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureKind {
    /// BC7 blocks instead of RGBA8.
    pub bc7: bool,
    /// With smaller levels.
    pub mipmaps: bool,
}

impl TextureKind {
    /// The pixels of the file as they are.
    pub const PLAIN: Self = Self {
        bc7: false,
        mipmaps: false,
    };

    fn of(texture: &Texture) -> Self {
        Self {
            bc7: texture.texture.format() == wgpu::TextureFormat::Bc7RgbaUnorm,
            mipmaps: texture.texture.mip_level_count() > 1,
        }
    }
}

/// The textures of files that somebody holds. It holds none itself.
#[derive(Debug, Default)]
pub struct SharedTextures {
    /// Only the render thread asks, a few times for each new texture.
    held: Mutex<HashMap<(PathBuf, TextureKind), Weak<Texture>>>,
    /// How many textures were shared so far.
    count: AtomicU64,
}

impl SharedTextures {
    fn lock(&self) -> MutexGuard<'_, HashMap<(PathBuf, TextureKind), Weak<Texture>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The texture of `path`, if somebody holds it in exactly this kind.
    pub fn find(&self, path: &Path, kind: TextureKind) -> Option<Texture> {
        let shared = self.lock().get(&(path.to_owned(), kind))?.upgrade()?;
        Some(Texture::copy_of(shared))
    }

    /// `path` in full size, if somebody holds it: also a texture with smaller
    /// levels, of which only the largest is drawn. That one is preferred, so
    /// that no other copy is kept beside it. With `bc7` a compressed one will
    /// do too, else only the exact pixels.
    pub fn find_full_size(&self, path: &Path, bc7: bool) -> Option<Texture> {
        self.find_with_levels(path, bc7).or_else(|| {
            let compressed = TextureKind {
                bc7: true,
                ..TextureKind::PLAIN
            };
            bc7.then(|| self.find(path, compressed))
                .flatten()
                .or_else(|| self.find(path, TextureKind::PLAIN))
        })
    }

    /// As [`SharedTextures::find_full_size`], only from a texture with
    /// smaller levels.
    pub fn find_with_levels(&self, path: &Path, bc7: bool) -> Option<Texture> {
        let held = self.lock();
        let shared = [true, false]
            .into_iter()
            .filter(|&k| bc7 || !k)
            .find_map(|bc7| {
                let kind = TextureKind { bc7, mipmaps: true };
                held.get(&(path.to_owned(), kind))?.upgrade()
            })?;
        drop(held);
        Some(Texture::largest_level_of(shared))
    }

    /// Changes when a texture was shared.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Lets others find `texture`, just made from `path`.
    pub fn share(&self, path: &Path, texture: Texture) -> Texture {
        let kind = TextureKind::of(&texture);
        let texture = Arc::new(texture);
        let mut held = self.lock();
        held.retain(|_, t| t.strong_count() > 0);
        held.insert((path.to_owned(), kind), Arc::downgrade(&texture));
        self.count.fetch_add(1, Ordering::Relaxed);
        Texture::copy_of(texture)
    }
}
