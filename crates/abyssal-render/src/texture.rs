// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU textures.

use std::sync::Arc;

use crate::{GpuContext, RenderError};

/// How many textures a renderer holds and their GPU bytes (measurements,
/// `AGENTS.md` §4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextureMemory {
    /// Textures.
    pub count: usize,
    /// Their bytes in GPU memory.
    pub bytes: u64,
}

impl TextureMemory {
    /// Counts `texture`; one that others hold too counts in each list.
    pub fn add(&mut self, texture: &Texture) {
        self.count += 1;
        self.bytes += texture.gpu_bytes();
    }
}

impl std::ops::Add for TextureMemory {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            count: self.count + other.count,
            bytes: self.bytes + other.bytes,
        }
    }
}

/// A sampled 2D texture with its view.
#[derive(Debug)]
pub struct Texture {
    /// The texture.
    pub texture: wgpu::Texture,
    /// Default view.
    pub view: wgpu::TextureView,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The texture this is a copy of ([`crate::SharedTextures`]): on the
    /// card there is one, for as long as anybody holds a copy.
    #[expect(dead_code, reason = "held, not read")]
    pub(crate) shared: Option<Arc<Texture>>,
}

impl Texture {
    /// The largest level of a shared texture alone: drawn like the same file
    /// without smaller levels.
    pub(crate) fn largest_level_of(shared: Arc<Self>) -> Self {
        let view = shared.texture.create_view(&wgpu::TextureViewDescriptor {
            mip_level_count: Some(1),
            ..wgpu::TextureViewDescriptor::default()
        });
        Self {
            view,
            ..Self::copy_of(shared)
        }
    }

    /// Another handle to a shared texture.
    pub(crate) fn copy_of(shared: Arc<Self>) -> Self {
        Self {
            texture: shared.texture.clone(),
            view: shared.view.clone(),
            width: shared.width,
            height: shared.height,
            shared: Some(shared),
        }
    }

    /// Uploads RGBA8 pixels (straight alpha).
    pub fn from_rgba(gpu: &GpuContext, width: u32, height: u32, rgba: &[u8], label: &str) -> Self {
        Self::upload(
            gpu,
            (width, height),
            wgpu::TextureFormat::Rgba8Unorm,
            rgba,
            1,
            label,
        )
    }

    /// Uploads a glyph page: two bytes a pixel, the coverage and 255 where a
    /// glyph is. Its sprites are marked with [`crate::GLYPHS`].
    pub fn from_glyphs(gpu: &GpuContext, size: u32, pixels: &[u8], label: &str) -> Self {
        let format = wgpu::TextureFormat::Rg8Unorm;
        Self::upload(gpu, (size, size), format, pixels, 1, label)
    }

    /// Uploads loaded texels: RGBA8 or BC7 blocks, both straight alpha
    /// (`docs/adr/0023-texture-pipeline.md`).
    pub fn from_texels(gpu: &GpuContext, texels: &crate::Texels, label: &str) -> Self {
        let format = if texels.is_bc7() {
            wgpu::TextureFormat::Bc7RgbaUnorm
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let (size, levels) = (texels.size(), texels.levels());
        Self::upload(gpu, size, format, texels.bytes(), levels, label)
    }

    fn upload(
        gpu: &GpuContext,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
        bytes: &[u8],
        levels: u32,
        label: &str,
    ) -> Self {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (block_w, block_h) = format.block_dimensions();
        let block_bytes = format.block_copy_size(None).unwrap_or(4);
        let mut at = 0;
        let sizes = crate::mips::sizes(width, height);
        for (level, &(w, h)) in sizes.iter().take(levels as usize).enumerate() {
            let (columns, rows) = (w.div_ceil(block_w), h.div_ceil(block_h));
            let end = at + columns as usize * rows as usize * block_bytes as usize;
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes[at..end],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(columns * block_bytes),
                    rows_per_image: Some(rows),
                },
                // Whole blocks, also where the level is smaller.
                wgpu::Extent3d {
                    width: columns * block_w,
                    height: rows * block_h,
                    depth_or_array_layers: 1,
                },
            );
            at = end;
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width,
            height,
            shared: None,
        }
    }

    /// Replaces the whole texture's pixels: data of the same size and format
    /// (RGBA8, or a glyph page's two bytes).
    pub fn write_pixels(&self, gpu: &GpuContext, pixels: &[u8]) {
        let bytes = self.texture.format().block_copy_size(None).unwrap_or(4);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes * self.width),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Replaces whole rows of the first level, from `first` on.
    pub fn write_rows(&self, gpu: &GpuContext, first: u32, pixels: &[u8]) {
        let bytes = self.texture.format().block_copy_size(None).unwrap_or(4);
        let row = bytes * self.width;
        let rows = (pixels.len() as u32 / row).min(self.height.saturating_sub(first));
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: first,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(rows),
            },
            wgpu::Extent3d {
                width: self.width,
                height: rows,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Bytes the texture takes in GPU memory (all levels, no padding).
    pub fn gpu_bytes(&self) -> u64 {
        let format = self.texture.format();
        let (bw, bh) = format.block_dimensions();
        let block = u64::from(format.block_copy_size(None).unwrap_or(4));
        let levels = self.texture.mip_level_count() as usize;
        crate::mips::sizes(self.width, self.height)
            .into_iter()
            .take(levels)
            .map(|(w, h)| u64::from(w.div_ceil(bw)) * u64::from(h.div_ceil(bh)) * block)
            .sum()
    }

    /// Decodes a PNG (or other supported image) and uploads it.
    pub fn from_image_bytes(
        gpu: &GpuContext,
        bytes: &[u8],
        label: &str,
    ) -> Result<Self, RenderError> {
        let image = image::load_from_memory(bytes)?.into_rgba8();
        let (width, height) = image.dimensions();
        Ok(Self::from_rgba(gpu, width, height, image.as_raw(), label))
    }
}
