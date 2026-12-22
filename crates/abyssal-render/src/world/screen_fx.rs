// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Health-driven screen effects on the GPU: the grain pass (§3.2 step 16),
//! the post-process with blur, chromatic aberration and distortion (step 17,
//! §7) and the health HUD's full-screen overlays (`character-hud.md` §8.2,
//! §8.3), which the original draws in the HUD batch before the GUI.
//!
//! Rules: `docs/specs/world-rendering.md` §3.2, §7;
//! `docs/specs/character-hud.md` §8. The values come computed in
//! [`ScreenEffects`]; this module only draws them.

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::ScreenEffects;
use crate::{GpuContext, Texture};

pub(crate) const POST_SHADER: &str = include_str!("../../shaders/post.wgsl");

/// Blur tap distance per unit of blur strength (`world-rendering.md` §7).
// Matches original behaviour: blur distance = strength × 0.005.
const BLUR_DISTANCE: f32 = 0.005;

#[derive(Debug, Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct FxUniform {
    aberration: [f32; 4],
    params: [f32; 4],
    grain_color: [f32; 4],
    grain: [f32; 4],
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct OverlayInstance {
    src: [f32; 4],
    params: [f32; 4],
}

/// A loaded file texture: its bind groups (clamped and wrapping) and
/// size in texels.
#[derive(Debug)]
struct FileTexture {
    _texture: Texture,
    clamp: wgpu::BindGroup,
    wrap: wgpu::BindGroup,
    size: [f32; 2],
}

/// Pipelines and per-frame state of the screen effects.
#[derive(Debug)]
pub(crate) struct ScreenFx {
    texture_layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    wrap: wgpu::Sampler,
    buffer: wgpu::Buffer,
    uniform_group: wgpu::BindGroup,
    grain: wgpu::RenderPipeline,
    post: wgpu::RenderPipeline,
    overlay: wgpu::RenderPipeline,
    /// Neutral normal map (0.5, 0.5): no displacement.
    flat_normals: FileTexture,
    /// Decoding and compression of texture files.
    loader: crate::TextureLoader,
    textures: HashMap<Arc<Path>, Option<FileTexture>>,
    instances: Option<wgpu::Buffer>,
    capacity: usize,
    /// This frame: overlay textures in instance order, grain on, the
    /// post-process on, its normal map.
    overlays: Vec<Arc<Path>>,
    grain_on: bool,
    post_on: bool,
    normals: Option<Arc<Path>>,
    /// Frame counter for the grain seed (a new seed every frame).
    frame: u32,
}

#[allow(clippy::too_many_arguments)]
fn fx_pipeline(
    device: &wgpu::Device,
    label: &str,
    module: &wgpu::ShaderModule,
    (vs, fs): (&str, &str),
    layouts: &[Option<&wgpu::BindGroupLayout>],
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    strip: bool,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Non-premultiplied alpha over the colour; the target's alpha is kept.
fn straight_alpha() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

impl ScreenFx {
    /// Creates the pipelines. `texture_layout` is the world renderer's
    /// texture + sampler layout (the source target is bound with it);
    /// `target` is the intermediate format, `surface` the window's.
    pub(crate) fn new(
        gpu: &GpuContext,
        texture_layout: &wgpu::BindGroupLayout,
        target: wgpu::TextureFormat,
        surface: wgpu::TextureFormat,
        loader: crate::TextureLoader,
    ) -> Self {
        let device = &gpu.device;
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen fx uniform"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen fx"),
            size: size_of::<FxUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen fx uniform"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let sampler = |mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("screen fx sampler"),
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        let linear = sampler(wgpu::AddressMode::ClampToEdge);
        let wrap = sampler(wgpu::AddressMode::Repeat);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post shader"),
            source: wgpu::ShaderSource::Wgsl(POST_SHADER.into()),
        });
        let grain = fx_pipeline(
            device,
            "grain",
            &module,
            ("vs_full", "fs_grain"),
            &[Some(&uniform_layout)],
            &[],
            target,
            Some(straight_alpha()),
            false,
        );
        let post = fx_pipeline(
            device,
            "post effects",
            &module,
            ("vs_full", "fs_post"),
            &[
                Some(texture_layout),
                Some(&uniform_layout),
                Some(texture_layout),
            ],
            &[],
            surface,
            None,
            false,
        );
        let overlay_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<OverlayInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 1,
                },
            ],
        };
        let overlay = fx_pipeline(
            device,
            "health overlays",
            &module,
            ("vs_overlay", "fs_overlay"),
            &[Some(texture_layout)],
            &[Some(overlay_buffer)],
            surface,
            Some(straight_alpha()),
            true,
        );
        let flat = Texture::from_rgba(gpu, 1, 1, &[128, 128, 255, 255], "flat normals");
        let flat_normals = Self::file_texture(gpu, texture_layout, &linear, &wrap, flat);
        Self {
            texture_layout: texture_layout.clone(),
            linear,
            wrap,
            buffer,
            uniform_group,
            grain,
            post,
            overlay,
            flat_normals,
            loader,
            textures: HashMap::default(),
            instances: None,
            capacity: 0,
            overlays: Vec::new(),
            grain_on: false,
            post_on: false,
            normals: None,
            frame: 0,
        }
    }

    fn file_texture(
        gpu: &GpuContext,
        layout: &wgpu::BindGroupLayout,
        linear: &wgpu::Sampler,
        wrap: &wgpu::Sampler,
        texture: Texture,
    ) -> FileTexture {
        let group = |sampler: &wgpu::Sampler| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("screen fx texture"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&texture.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        FileTexture {
            clamp: group(linear),
            wrap: group(wrap),
            size: [texture.width as f32, texture.height as f32],
            _texture: texture,
        }
    }

    /// Loads texture files with `loader` from now on.
    pub(crate) fn set_loader(&mut self, loader: crate::TextureLoader) {
        self.loader = loader;
    }

    /// The loaded textures' GPU memory.
    pub(crate) fn texture_memory(&self) -> crate::TextureMemory {
        let mut memory = crate::TextureMemory::default();
        for t in self.textures.values().flatten() {
            memory.add(&t._texture);
        }
        memory
    }

    /// Loads a texture file once; a file that fails to load is reported
    /// once and skipped afterwards.
    fn load(&mut self, gpu: &GpuContext, path: &Arc<Path>) {
        if self.textures.contains_key(path) {
            return;
        }
        let texture = self
            .loader
            .load(gpu, path.as_ref())
            .map_err(|e| tracing::warn!("{}: {e}", path.display()))
            .ok()
            .map(|texture| {
                Self::file_texture(gpu, &self.texture_layout, &self.linear, &self.wrap, texture)
            });
        self.textures.insert(Arc::clone(path), texture);
    }

    /// Uploads this frame's values. `aberration` is the per-channel radial
    /// strength the post-process uses (already including the base and the
    /// afflictions' share, `world-rendering.md` §7).
    pub(crate) fn prepare(&mut self, gpu: &GpuContext, fx: &ScreenEffects, aberration: [f32; 4]) {
        self.frame = self.frame.wrapping_add(1);
        if let Some(path) = &fx.distort_texture {
            self.load(gpu, path);
        }
        self.normals = fx
            .distort_texture
            .clone()
            .filter(|p| self.textures.get(p).is_some_and(Option::is_some));
        let distort = if self.normals.is_some() {
            fx.distort
        } else {
            0.0
        };
        let blur = fx.blur.max(0.0) * BLUR_DISTANCE;
        self.post_on = blur > 0.0 || distort != 0.0;
        self.grain_on = fx.grain > 0.0;
        // A new seed every frame (visual noise only).
        let seed = (self.frame as f32 * 0.618_034).fract();
        let uniform = FxUniform {
            aberration,
            params: [blur, distort, fx.distort_offset[0], fx.distort_offset[1]],
            grain_color: fx.grain_color,
            grain: [fx.grain, seed, 0.0, 0.0],
        };
        gpu.queue
            .write_buffer(&self.buffer, 0, bytemuck::bytes_of(&uniform));
        // Overlays: textures loaded on first use, source rects to uv.
        for o in &fx.overlays {
            self.load(gpu, &o.texture);
        }
        self.overlays.clear();
        let mut data: Vec<OverlayInstance> = Vec::new();
        for o in fx.overlays.iter().filter(|o| o.alpha > 0.0) {
            let Some(Some(t)) = self.textures.get(&o.texture) else {
                continue;
            };
            let [w, h] = t.size;
            let src = match o.source {
                Some([x, y, sw, sh]) => [x / w, y / h, (x + sw) / w, (y + sh) / h],
                None => [0.0, 0.0, 1.0, 1.0],
            };
            data.push(OverlayInstance {
                src,
                params: [o.alpha.min(1.0), 0.0, 0.0, 0.0],
            });
            self.overlays.push(Arc::clone(&o.texture));
        }
        if data.is_empty() {
            return;
        }
        if data.len() > self.capacity || self.instances.is_none() {
            self.capacity = data.len().next_power_of_two().max(8);
            self.instances = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("health overlays"),
                size: (self.capacity * size_of::<OverlayInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.instances {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&data));
        }
    }

    /// Step 16: the grain over the composed image, when there is any.
    pub(crate) fn draw_grain(&self, pass: &mut wgpu::RenderPass<'_>) {
        if !self.grain_on {
            return;
        }
        pass.set_pipeline(&self.grain);
        pass.set_bind_group(0, &self.uniform_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Step 17 with blur or distortion active: the combined post-process
    /// from `source`. False when neither is active (the caller draws the
    /// aberration-only or plain copy).
    pub(crate) fn draw_post(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        source: &wgpu::BindGroup,
    ) -> bool {
        if !self.post_on {
            return false;
        }
        let normals = self
            .normals
            .as_ref()
            .and_then(|p| self.textures.get(p))
            .and_then(Option::as_ref)
            .unwrap_or(&self.flat_normals);
        pass.set_pipeline(&self.post);
        pass.set_bind_group(0, source, &[]);
        pass.set_bind_group(1, &self.uniform_group, &[]);
        pass.set_bind_group(2, &normals.wrap, &[]);
        pass.draw(0..3, 0..1);
        true
    }

    /// The health HUD's full-screen overlays, in order.
    pub(crate) fn draw_overlays(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(buffer) = &self.instances else {
            return;
        };
        if self.overlays.is_empty() {
            return;
        }
        pass.set_pipeline(&self.overlay);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (i, path) in self.overlays.iter().enumerate() {
            let Some(Some(t)) = self.textures.get(path) else {
                continue;
            };
            pass.set_bind_group(0, &t.clamp, &[]);
            let i = i as u32;
            pass.draw(0..4, i..i + 1);
        }
    }
}
