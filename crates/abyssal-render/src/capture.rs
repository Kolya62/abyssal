// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reading rendered frames back to the CPU (screenshots, visual parity tests).

use crate::GpuContext;

/// Error while reading a texture back.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// The texture format cannot be converted to RGBA8.
    #[error("cannot capture texture format {0:?}")]
    Format(wgpu::TextureFormat),
    /// Mapping the read-back buffer failed.
    #[error("reading the frame back failed: {0}")]
    Map(String),
}

/// Copies `texture` (RGBA8 or BGRA8, created with `COPY_SRC`) to CPU memory
/// as tightly packed RGBA8 rows. Blocks until the GPU is done.
pub fn read_rgba(gpu: &GpuContext, texture: &wgpu::Texture) -> Result<Vec<u8>, CaptureError> {
    let format = texture.format();
    let swap_red_blue = match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        other => return Err(CaptureError::Format(other)),
    };
    let (width, height) = (texture.width(), texture.height());
    let unpadded = 4 * width;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame read-back"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("read-back"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| CaptureError::Map(e.to_string()))?;
    receiver
        .recv()
        .map_err(|e| CaptureError::Map(e.to_string()))?
        .map_err(|e| CaptureError::Map(e.to_string()))?;
    let view = buffer
        .get_mapped_range(..)
        .map_err(|e| CaptureError::Map(e.to_string()))?;
    let mut rgba = Vec::with_capacity((unpadded * height) as usize);
    for row in view.chunks(padded as usize) {
        rgba.extend_from_slice(&row[..unpadded as usize]);
    }
    if swap_red_blue {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(rgba)
}
