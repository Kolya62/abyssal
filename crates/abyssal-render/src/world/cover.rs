// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Leaves out what an opaque image will cover: before a pass draws the
//! things behind, the cover's opaque pixels are marked in a depth buffer,
//! and the graphics card rejects everything drawn there without shading it.
//! The finished picture is the same, since the cover replaces those pixels
//! whatever was in them.
//!
//! All quads of the world lie at depth 0. The buffer starts at 1, a covered
//! pixel gets 0, and what is behind passes where 0 is less than the buffer.

use crate::{GpuContext, Texture};

/// Format of the depth buffer.
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;

/// What a pipeline does with the marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cover {
    /// Its pass has none.
    None,
    /// Marks the pixels it draws and leaves the colours alone.
    Mark,
    /// Draws only where nothing is marked.
    Behind,
    /// Draws everywhere.
    Over,
}

impl Cover {
    /// The depth state of a pipeline.
    pub fn state(self) -> Option<wgpu::DepthStencilState> {
        let (write, compare) = match self {
            Self::None => return None,
            Self::Mark => (true, wgpu::CompareFunction::Always),
            Self::Behind => (false, wgpu::CompareFunction::Less),
            Self::Over => (false, wgpu::CompareFunction::Always),
        };
        Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        })
    }

    /// Which colours a pipeline writes.
    pub fn colors(self) -> wgpu::ColorWrites {
        match self {
            Self::Mark => wgpu::ColorWrites::empty(),
            _ => wgpu::ColorWrites::ALL,
        }
    }
}

/// The depth buffer of a target of `size`.
pub(crate) fn buffer(gpu: &GpuContext, size: (u32, u32)) -> Texture {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cover"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Texture {
        texture,
        view,
        width,
        height,
        shared: None,
    }
}

/// The depth attachment of a pass: nothing is marked at its start, and the
/// marks end with it.
pub(crate) fn attachment(cover: &Texture) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view: &cover.view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Discard,
        }),
        stencil_ops: None,
    }
}
