// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Render checks for the texture pipeline (`docs/adr/0023-texture-pipeline.md`
//! §6): one world frame drawn offscreen by fresh renderers with different
//! [`TextureOptions`], compared pixel by pixel.

use std::time::{Duration, Instant};

use super::{ImageQuality, TextureOptions, WorldFrame, WorldRenderer};
use crate::{CaptureError, GpuContext};

/// Draws `frame` into a new offscreen target of `format` and `size` with a
/// fresh renderer loading textures as `options` say; RGBA8 pixels.
pub fn render_offscreen(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    options: TextureOptions,
    frame: &WorldFrame,
    size: (u32, u32),
) -> Result<Vec<u8>, CaptureError> {
    // One frame in, one image out.
    render_offscreen_sequence(gpu, format, options, &[frame], size)
        .map(|mut images| images.pop().unwrap_or_default())
}

/// Draws `frames` one after another with **one** fresh renderer (as the
/// render thread does across rounds); the RGBA8 pixels of each.
pub fn render_offscreen_sequence(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    options: TextureOptions,
    frames: &[&WorldFrame],
    size: (u32, u32),
) -> Result<Vec<Vec<u8>>, CaptureError> {
    render_offscreen_as(gpu, format, options, ImageQuality::default(), frames, size)
}

/// As [`render_offscreen_sequence`] with an image quality.
pub fn render_offscreen_as(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    options: TextureOptions,
    quality: ImageQuality,
    frames: &[&WorldFrame],
    size: (u32, u32),
) -> Result<Vec<Vec<u8>>, CaptureError> {
    let mut images = Vec::with_capacity(frames.len());
    render_each(gpu, format, options, quality, frames, size, |image| {
        images.push(image);
    })?;
    Ok(images)
}

/// Draws one frame again and again: `warm` times until its textures are
/// loaded, then `measured` times. Returns the last picture and the time of
/// every measured frame, read-back (so the GPU's work) included.
pub fn time_offscreen(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    options: TextureOptions,
    quality: ImageQuality,
    frame: &WorldFrame,
    size: (u32, u32),
    (warm, measured): (usize, usize),
) -> Result<(Vec<u8>, Vec<Duration>), CaptureError> {
    let frames = vec![frame; warm + measured];
    let mut last = Vec::new();
    let mut times = Vec::with_capacity(frames.len());
    let mut started = Instant::now();
    render_each(gpu, format, options, quality, &frames, size, |image| {
        times.push(started.elapsed());
        last = image;
        started = Instant::now();
    })?;
    Ok((last, times.split_off(warm.min(times.len()))))
}

fn render_each(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    options: TextureOptions,
    quality: ImageQuality,
    frames: &[&WorldFrame],
    size: (u32, u32),
    mut done: impl FnMut(Vec<u8>),
) -> Result<(), CaptureError> {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("render check"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = WorldRenderer::with_textures(gpu, format, options);
    renderer.set_quality(quality);
    for frame in frames {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render check"),
            });
        renderer.render(gpu, &mut encoder, frame, &view, size);
        gpu.queue.submit([encoder.finish()]);
        done(crate::read_rgba(gpu, &target)?);
    }
    Ok(())
}

/// How two images of the same size differ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageDiff {
    /// Pixels.
    pub pixels: usize,
    /// Pixels with any channel different.
    pub differing: usize,
    /// Largest difference of one channel.
    pub max: u8,
    /// PSNR over the RGB channels in dB (infinite when identical).
    pub psnr: f64,
}

impl ImageDiff {
    /// Compares two RGBA8 images of the same size.
    pub fn of(a: &[u8], b: &[u8]) -> Self {
        let mut differing = 0;
        let mut max = 0;
        let mut squared = 0.0;
        for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            if p != q {
                differing += 1;
            }
            for c in 0..3 {
                let d = p[c].abs_diff(q[c]);
                max = max.max(d);
                squared += f64::from(d) * f64::from(d);
            }
            max = max.max(p[3].abs_diff(q[3]));
        }
        let pixels = a.len().min(b.len()) / 4;
        let mse = squared / (pixels.max(1) * 3) as f64;
        Self {
            pixels,
            differing: differing + (a.len().abs_diff(b.len()) / 4),
            max,
            psnr: if mse == 0.0 {
                f64::INFINITY
            } else {
                10.0 * (255.0 * 255.0 / mse).log10()
            },
        }
    }

    /// True when the images are the same.
    pub fn identical(&self) -> bool {
        self.differing == 0
    }
}

impl std::fmt::Display for ImageDiff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.identical() {
            write!(f, "identical ({} pixels)", self.pixels)
        } else {
            write!(
                f,
                "{} of {} pixels differ, max channel difference {}, PSNR {:.1} dB",
                self.differing, self.pixels, self.max, self.psnr
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_counts_pixels_and_psnr() {
        let a = [10u8, 20, 30, 255, 0, 0, 0, 255];
        assert!(ImageDiff::of(&a, &a).identical());
        assert_eq!(ImageDiff::of(&a, &a).psnr, f64::INFINITY);
        let b = [10u8, 20, 31, 255, 0, 0, 0, 255];
        let d = ImageDiff::of(&a, &b);
        assert_eq!((d.differing, d.max, d.pixels), (1, 1, 2));
        assert!((d.psnr - 10.0 * (255.0f64 * 255.0 * 6.0).log10()).abs() < 1e-9);
    }
}
