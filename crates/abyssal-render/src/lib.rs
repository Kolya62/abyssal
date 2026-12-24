// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The renderer: wgpu on the Vulkan backend only.
//! Design: `docs/ARCHITECTURE.md` §9, `docs/adr/0001-vulkan-via-wgpu.md`.

mod capture;
mod gpu;
mod gpu_times;
pub mod level;
mod mips;
mod shared;
mod sprite;
mod surface;
mod texture;
mod texture_load;
mod video;
pub mod world;

pub use capture::{CaptureError, read_rgba};
pub use gpu::{GpuContext, GpuInfo, GpuOptions, RenderError, list_gpus};
pub use shared::{SharedTextures, TextureKind};
pub use sprite::{BlendMode, ClipRect, GLYPHS, Sprite, SpriteBatch, SpriteRenderer, TextureId};
pub use surface::WindowSurface;
pub use texture::{Texture, TextureMemory};
pub use texture_load::{
    BC7_ENCODER, Bc7Cache, Texels, TextureLoadError, TextureLoader, bc7_size_ok, encode_bc7,
};
pub use video::{VideoConverter, VideoTarget, YuvPlanes};

/// Re-export so the launcher and the game use the same wgpu.
pub use wgpu;
