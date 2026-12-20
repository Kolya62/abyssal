// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU side of the character draw lists: frame textures cached by path,
//! per-frame instance buffers and the draws of each pass
//! (`docs/specs/character-rendering.md` §3, §6.2, §10.1; ADR 0015).

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::characters::{
    CharacterFrame, CharacterSprite, DeformMesh, FRAME_TEXTURE_BASE, MeshInstance,
};
use super::{WHITE_TEXTURE, WorldSprite};
use crate::{GpuContext, Texture};

pub(crate) const CHARACTER_SHADER: &str = include_str!("../../shaders/character.wgsl");

/// A loaded frame texture: clamp sampler group (base) and wrap sampler
/// group (masks, §5.4 sampling).
#[derive(Debug)]
struct FrameTexture {
    _texture: Texture,
    clamp: wgpu::BindGroup,
    wrap: wgpu::BindGroup,
}

/// Uploaded instances of one frame.
#[derive(Debug, Default)]
struct FrameBuffers {
    sprites: Option<wgpu::Buffer>,
    meshes: Option<wgpu::Buffer>,
    grid: Option<wgpu::BindGroup>,
    /// Ranges into `sprites`: sorted, deferred, silhouettes, silhouette
    /// mesh sprites.
    sorted: Range<u32>,
    deferred: Range<u32>,
    silhouettes: Range<u32>,
    silhouette_queued: Range<u32>,
    /// Ranges into `meshes`: deferred, silhouettes.
    deferred_meshes: Range<u32>,
    silhouette_meshes: Range<u32>,
    /// Texture and mask per sprite instance, cells per mesh instance.
    sprite_keys: Vec<(u32, Option<u32>)>,
    mesh_keys: Vec<(u32, u32)>,
}

/// Draws [`CharacterFrame`]s.
#[derive(Debug)]
pub(crate) struct CharacterPass {
    texture_layout: wgpu::BindGroupLayout,
    grid_layout: wgpu::BindGroupLayout,
    sprite_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    linear: wgpu::Sampler,
    wrap: wgpu::Sampler,
    white: FrameTexture,
    loaded: HashMap<Arc<Path>, Option<FrameTexture>>,
    /// This frame's texture list (ids `FRAME_TEXTURE_BASE + i`).
    current: Vec<Arc<Path>>,
    frame: FrameBuffers,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn attr(format: wgpu::VertexFormat, offset: u64, location: u32) -> wgpu::VertexAttribute {
    wgpu::VertexAttribute {
        format,
        offset,
        shader_location: location,
    }
}

impl CharacterPass {
    /// Creates the pipelines; `camera_layout` is the world renderer's
    /// one-uniform layout, `format` the intermediate target format.
    pub(crate) fn new(
        gpu: &GpuContext,
        camera_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> Self {
        let device = &gpu.device;
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("character texture"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let grid_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("deformation grids"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("character shader"),
            source: wgpu::ShaderSource::Wgsl(CHARACTER_SHADER.into()),
        });
        use wgpu::VertexFormat::{Float32, Float32x2, Float32x4};
        let sprite_attrs = [
            attr(Float32x2, 0, 0),
            attr(Float32x2, 8, 1),
            attr(Float32x2, 16, 2),
            attr(Float32, 24, 3),
            attr(Float32x4, 32, 4),
            attr(Float32x4, 48, 5),
            // `pad[1]` of `WorldSprite`: the sprite mode.
            attr(Float32, 72, 6),
        ];
        let mesh_attrs = [
            attr(Float32x2, 0, 0),
            attr(Float32, 8, 1),
            attr(Float32, 12, 2),
            attr(Float32x2, 16, 3),
            attr(Float32x2, 24, 4),
            attr(Float32x4, 32, 5),
            attr(Float32x4, 48, 6),
            attr(Float32x2, 64, 7),
            attr(Float32x2, 72, 8),
            attr(Float32, 80, 9),
            attr(Float32, 84, 10),
        ];
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    group2: &wgpu::BindGroupLayout,
                    stride: u64,
                    attributes: &[wgpu::VertexAttribute],
                    topology: wgpu::PrimitiveTopology| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(camera_layout), Some(&texture_layout), Some(group2)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    // NonPremultiplied (`world-rendering.md` §1.2).
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sprite_pipeline = make(
            "character sprites",
            "vs_sprite",
            "fs_sprite",
            &texture_layout,
            size_of::<WorldSprite>() as u64,
            &sprite_attrs,
            wgpu::PrimitiveTopology::TriangleStrip,
        );
        let mesh_pipeline = make(
            "character meshes",
            "vs_mesh",
            "fs_mesh",
            &grid_layout,
            size_of::<MeshInstance>() as u64,
            &mesh_attrs,
            wgpu::PrimitiveTopology::TriangleList,
        );
        let sampler = |mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("character sampler"),
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        let linear = sampler(wgpu::AddressMode::ClampToEdge);
        let wrap = sampler(wgpu::AddressMode::Repeat);
        let white = Self::frame_texture(
            gpu,
            &texture_layout,
            &linear,
            &wrap,
            Texture::from_rgba(gpu, 1, 1, &[255; 4], "character white"),
        );
        Self {
            texture_layout,
            grid_layout,
            sprite_pipeline,
            mesh_pipeline,
            linear,
            wrap,
            white,
            loaded: HashMap::new(),
            current: Vec::new(),
            frame: FrameBuffers::default(),
        }
    }

    fn frame_texture(
        gpu: &GpuContext,
        layout: &wgpu::BindGroupLayout,
        linear: &wgpu::Sampler,
        wrap: &wgpu::Sampler,
        texture: Texture,
    ) -> FrameTexture {
        let group = |sampler: &wgpu::Sampler| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("character texture"),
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
        FrameTexture {
            clamp: group(linear),
            wrap: group(wrap),
            _texture: texture,
        }
    }

    /// Loads textures seen for the first time (decoded in parallel) and
    /// uploads this frame's instances.
    pub(crate) fn prepare(&mut self, gpu: &GpuContext, frame: &CharacterFrame) {
        let missing: Vec<Arc<Path>> = frame
            .textures
            .iter()
            .filter(|p| !self.loaded.contains_key(*p))
            .cloned()
            .collect();
        if !missing.is_empty() {
            use rayon::prelude::*;
            let decoded: Vec<Option<image::RgbaImage>> = missing
                .par_iter()
                .map(|path| {
                    std::fs::read(path.as_ref())
                        .map_err(|e| e.to_string())
                        .and_then(|b| {
                            image::load_from_memory(&b)
                                .map(image::DynamicImage::into_rgba8)
                                .map_err(|e| e.to_string())
                        })
                        .map_err(|e| tracing::warn!("{}: {e}", path.display()))
                        .ok()
                })
                .collect();
            for (path, img) in missing.into_iter().zip(decoded) {
                let texture = img.map(|img| {
                    let (w, h) = img.dimensions();
                    let texture =
                        Texture::from_rgba(gpu, w, h, img.as_raw(), &path.display().to_string());
                    Self::frame_texture(
                        gpu,
                        &self.texture_layout,
                        &self.linear,
                        &self.wrap,
                        texture,
                    )
                });
                self.loaded.insert(path, texture);
            }
        }
        self.current.clone_from(&frame.textures);

        let mut sprites: Vec<WorldSprite> = Vec::new();
        let mut sprite_keys = Vec::new();
        let mut push_sprites = |list: &[CharacterSprite]| {
            let start = sprites.len() as u32;
            for s in list {
                sprites.push(s.sprite);
                sprite_keys.push((s.texture, s.mask));
            }
            start..sprites.len() as u32
        };
        let sorted = push_sprites(&frame.sorted);
        let deferred = push_sprites(&frame.deferred_sprites);
        let silhouettes = push_sprites(&frame.silhouettes.sprites);
        let silhouette_queued = push_sprites(&frame.silhouettes.mesh_sprites);
        let mut meshes: Vec<MeshInstance> = Vec::new();
        let mut mesh_keys = Vec::new();
        let mut push_meshes = |list: &[DeformMesh]| {
            let start = meshes.len() as u32;
            for m in list {
                meshes.push(m.instance);
                let cells = (m.instance.cells[0].max(1.0) * m.instance.cells[1].max(1.0)) as u32;
                mesh_keys.push((m.texture, cells));
            }
            start..meshes.len() as u32
        };
        let deferred_meshes = push_meshes(&frame.deferred_meshes);
        let silhouette_meshes = push_meshes(&frame.silhouettes.meshes);
        let buffer = |label: &str, bytes: &[u8], usage: wgpu::BufferUsages| {
            (!bytes.is_empty()).then(|| {
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytes,
                        usage,
                    })
            })
        };
        let grid_data: Vec<[f32; 2]> = if frame.grids.is_empty() {
            vec![[0.0; 2]]
        } else {
            frame.grids.clone()
        };
        let grid = (!meshes.is_empty())
            .then(|| {
                buffer(
                    "deformation grids",
                    bytemuck::cast_slice(&grid_data),
                    wgpu::BufferUsages::STORAGE,
                )
            })
            .flatten()
            .map(|b| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("deformation grids"),
                    layout: &self.grid_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 2,
                        resource: b.as_entire_binding(),
                    }],
                })
            });
        self.frame = FrameBuffers {
            sprites: buffer(
                "character sprites",
                bytemuck::cast_slice(&sprites),
                wgpu::BufferUsages::VERTEX,
            ),
            meshes: buffer(
                "character meshes",
                bytemuck::cast_slice(&meshes),
                wgpu::BufferUsages::VERTEX,
            ),
            grid,
            sorted,
            deferred,
            silhouettes,
            silhouette_queued,
            deferred_meshes,
            silhouette_meshes,
            sprite_keys,
            mesh_keys,
        };
    }

    /// The texture of an id; `None` when it failed to load (nothing is
    /// drawn, `map-entity-prefabs.md` §2.5).
    fn texture(&self, id: u32) -> Option<&FrameTexture> {
        if id == WHITE_TEXTURE {
            return Some(&self.white);
        }
        let i = id.checked_sub(FRAME_TEXTURE_BASE)? as usize;
        self.loaded.get(self.current.get(i)?)?.as_ref()
    }

    fn draw_sprites(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<u32>,
    ) {
        let Some(buffer) = &self.frame.sprites else {
            return;
        };
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(&self.sprite_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let mut i = range.start;
        while i < range.end {
            let key = self.frame.sprite_keys[i as usize];
            let mut end = i + 1;
            while end < range.end && self.frame.sprite_keys[end as usize] == key {
                end += 1;
            }
            let base = self.texture(key.0);
            let mask = match key.1 {
                Some(m) => self.texture(m),
                None => Some(&self.white),
            };
            if let (Some(base), Some(mask)) = (base, mask) {
                pass.set_bind_group(1, &base.clamp, &[]);
                pass.set_bind_group(2, &mask.wrap, &[]);
                pass.draw(0..4, i..end);
            }
            i = end;
        }
    }

    fn draw_meshes(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<u32>,
    ) {
        let (Some(buffer), Some(grid)) = (&self.frame.meshes, &self.frame.grid) else {
            return;
        };
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(&self.mesh_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(2, grid, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for i in range {
            let (texture, cells) = self.frame.mesh_keys[i as usize];
            if let Some(t) = self.texture(texture) {
                pass.set_bind_group(1, &t.clamp, &[]);
                pass.draw(0..cells * 6, i..i + 1);
            }
        }
    }

    /// A part of the sorted batch (indices into [`CharacterFrame::sorted`]).
    pub(crate) fn draw_sorted(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<usize>,
    ) {
        let s = self.frame.sorted.start;
        let r = (s + range.start as u32).min(self.frame.sorted.end)
            ..(s + range.end as u32).min(self.frame.sorted.end);
        self.draw_sprites(pass, camera, r);
    }

    /// The deferred batch: meshes as they come, then the queued sprites
    /// (§3.1).
    pub(crate) fn draw_deferred(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        self.draw_meshes(pass, camera, self.frame.deferred_meshes.clone());
        self.draw_sprites(pass, camera, self.frame.deferred.clone());
    }

    /// Light map silhouettes (§10.1): the solid batch, then the deformable
    /// batch (meshes first, its queued sprites at its end).
    pub(crate) fn draw_silhouettes(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
    ) {
        self.draw_sprites(pass, camera, self.frame.silhouettes.clone());
        self.draw_meshes(pass, camera, self.frame.silhouette_meshes.clone());
        self.draw_sprites(pass, camera, self.frame.silhouette_queued.clone());
    }
}
