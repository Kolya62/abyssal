// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Optional image quality of the world (`docs/adr/0026-anti-aliasing-and-mipmaps.md`):
//! anti-aliasing of the composed image, before the post-process and the GUI,
//! and rendering the world larger than the window. Both off by default: the
//! frame is then exactly the one without this module.

use smaa::{SmaaMode, SmaaTarget};

use crate::{GpuContext, Texture};

/// Edge smoothing of the finished world image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntiAliasing {
    /// None, like the original.
    #[default]
    Off,
    /// One cheap pass.
    Fxaa,
    /// Subpixel morphological anti-aliasing: three passes, sharper.
    Smaa,
}

/// How the world image is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageQuality {
    /// Edge smoothing.
    pub anti_aliasing: AntiAliasing,
    /// Size of the world image ÷ the window, per axis (1 = off).
    pub supersampling: f32,
}

impl Default for ImageQuality {
    fn default() -> Self {
        Self {
            anti_aliasing: AntiAliasing::Off,
            supersampling: 1.0,
        }
    }
}

impl ImageQuality {
    /// The size of the world image for a window, and its factor. A factor
    /// the GPU has no room for is reduced to what fits.
    pub(super) fn world_size(&self, window: (u32, u32), largest: u32) -> ((u32, u32), f32) {
        let wanted = self.supersampling.clamp(1.0, 4.0);
        let side = window.0.max(window.1).max(1);
        let scale = wanted.min((largest as f32 / side as f32).max(1.0));
        if scale <= 1.0 {
            return (window, 1.0);
        }
        let size = |v: u32| ((v as f32 * scale) as u32).clamp(1, largest);
        ((size(window.0), size(window.1)), scale)
    }
}

/// The smoothed world image and what makes it.
pub(super) struct Smoothing {
    pub(super) kind: AntiAliasing,
    pub(super) size: (u32, u32),
    /// The result, read by the post-process.
    pub(super) image: Texture,
    pub(super) group: wgpu::BindGroup,
    smaa: Option<SmaaTarget>,
}

impl std::fmt::Debug for Smoothing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smoothing")
            .field("kind", &self.kind)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Smoothing {
    pub(super) fn new(
        gpu: &GpuContext,
        kind: AntiAliasing,
        size: (u32, u32),
        image: Texture,
        group: wgpu::BindGroup,
    ) -> Self {
        let smaa = (kind == AntiAliasing::Smaa).then(|| {
            SmaaTarget::new(
                &gpu.device,
                &gpu.queue,
                size.0,
                size.1,
                image.texture.format(),
                SmaaMode::Smaa1X,
            )
        });
        Self {
            kind,
            size,
            image,
            group,
            smaa,
        }
    }

    /// Runs SMAA over the image `fill` draws. The library submits its own
    /// commands, so everything recorded so far is submitted first and
    /// `encoder` starts anew.
    pub(super) fn smaa(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        fill: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView),
    ) {
        let Some(smaa) = &mut self.smaa else { return };
        let input = smaa.start_frame(&gpu.device, &gpu.queue, &self.image.view);
        fill(encoder, &input);
        let next = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame after smaa"),
            });
        let before = std::mem::replace(encoder, next);
        gpu.queue.submit(Some(before.finish()));
        input.resolve();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_sizes() {
        let q = |supersampling| ImageQuality {
            supersampling,
            ..ImageQuality::default()
        };
        assert_eq!(q(1.0).world_size((1281, 721), 8192), ((1281, 721), 1.0));
        assert_eq!(q(1.5).world_size((1280, 720), 8192), ((1920, 1080), 1.5));
        assert_eq!(q(2.0).world_size((1920, 1080), 8192), ((3840, 2160), 2.0));
        // No room for ×2: as large as fits, never smaller than the window.
        assert_eq!(q(2.0).world_size((5120, 2880), 8192), ((8192, 4608), 1.6));
        assert_eq!(q(2.0).world_size((8192, 4608), 8192), ((8192, 4608), 1.0));
    }
}
