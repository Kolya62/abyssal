// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU side of the character draw lists: frame textures cached by path,
//! per-frame instance buffers and the draws of each pass
//! (`docs/specs/character-rendering.md` §3, §6.2, §10.1; ADR 0015), plus
//! the per-frame item sprites over water and the highlight map
//! (`docs/specs/item-sprites.md` §8, §17.3), which use the same frame
//! textures.

use abyssal_core::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::characters::{
    CharacterFrame, CharacterSprite, DeformMesh, FRAME_TEXTURE_BASE, HighlightFrame, LevelLayer,
    MeshInstance,
};
use super::cover::Cover;
use super::{WHITE_TEXTURE, WorldSprite};
use crate::{GpuContext, Texture};

pub(crate) const CHARACTER_SHADER: &str = include_str!("../../shaders/character.wgsl");
pub(crate) const HIGHLIGHT_SHADER: &str = include_str!("../../shaders/highlight.wgsl");

/// Frames a new round has to show what it needs of the last one's textures.
const FORGET_AFTER: u32 = 1200;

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
    /// Items over water; highlight silhouettes and blurred copies.
    front: Range<u32>,
    highlight_solid: Range<u32>,
    highlight_blur: Range<u32>,
    /// The highlight map is drawn this frame; its raster texture.
    highlight: bool,
    raster: Option<u32>,
    /// Ranges into `meshes`: deferred, silhouettes.
    deferred_meshes: Range<u32>,
    silhouette_meshes: Range<u32>,
    /// The limbs' glow sprites.
    limb_glows: Range<u32>,
    limb_glow_meshes: Range<u32>,
    background_glows: Range<u32>,
    background_glow_meshes: Range<u32>,
    /// Level objects per layer: the mesh and sprite range of every run.
    level_objects: [Vec<(Range<u32>, Range<u32>)>; 3],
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
    sprite_additive: wgpu::RenderPipeline,
    mesh_additive: wgpu::RenderPipeline,
    /// For what a submarine covers (`cover.rs`).
    sprite_behind: wgpu::RenderPipeline,
    mesh_behind: wgpu::RenderPipeline,
    /// Highlight map passes (`item-sprites.md` §17.3): silhouettes
    /// (Additive), blurred black (NonPremultiplied), scanlines.
    highlight_solid: wgpu::RenderPipeline,
    highlight_blur: wgpu::RenderPipeline,
    highlight_raster: wgpu::RenderPipeline,
    linear: wgpu::Sampler,
    wrap: wgpu::Sampler,
    white: FrameTexture,
    /// Decoding and compression of texture files.
    loader: crate::TextureLoader,
    loaded: HashMap<Arc<Path>, Option<FrameTexture>>,
    /// Versions of the uploaded generated textures.
    generated: HashMap<Arc<Path>, u64>,
    /// This frame's texture list (ids `FRAME_TEXTURE_BASE + i`).
    current: Vec<Arc<Path>>,
    /// Frames until the textures only the last round used are let go.
    forget_in: Option<u32>,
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
        loader: crate::TextureLoader,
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
            // `pad[2]`: the clip shape of `SpriteMode::Clip`.
            attr(Float32, 76, 7),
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
                    mask: Option<&wgpu::BindGroupLayout>,
                    stride: u64,
                    attributes: &[wgpu::VertexAttribute],
                    topology: wgpu::PrimitiveTopology,
                    (blend, cover): (wgpu::BlendState, Cover)| {
            // The texture changes most often and comes last.
            let bind_group_layouts = [
                Some(camera_layout),
                Some(&grid_layout),
                mask,
                Some(&texture_layout),
            ];
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &bind_group_layouts,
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
                depth_stencil: cover.state(),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // NonPremultiplied and Additive (`world-rendering.md` §1.2).
        let add = |src_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let additive = wgpu::BlendState {
            color: add(wgpu::BlendFactor::SrcAlpha),
            alpha: add(wgpu::BlendFactor::Zero),
        };
        let alpha = wgpu::BlendState::ALPHA_BLENDING;
        let kinds = [
            (alpha, Cover::None),
            (additive, Cover::None),
            (alpha, Cover::Behind),
        ];
        let [sprite_pipeline, sprite_additive, sprite_behind] = kinds.map(|blend| {
            make(
                "character sprites",
                "vs_sprite",
                "fs_sprite",
                Some(&texture_layout),
                size_of::<WorldSprite>() as u64,
                &sprite_attrs,
                wgpu::PrimitiveTopology::TriangleStrip,
                blend,
            )
        });
        let [mesh_pipeline, mesh_additive, mesh_behind] = kinds.map(|blend| {
            make(
                "character meshes",
                "vs_mesh",
                "fs_mesh",
                None,
                size_of::<MeshInstance>() as u64,
                &mesh_attrs,
                wgpu::PrimitiveTopology::TriangleList,
                blend,
            )
        });
        let (highlight_solid, highlight_blur, highlight_raster) =
            highlight_pipelines(gpu, camera_layout, &texture_layout, format);
        let sampler = |mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("character sampler"),
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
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
            sprite_additive,
            mesh_additive,
            sprite_behind,
            mesh_behind,
            highlight_solid,
            highlight_blur,
            highlight_raster,
            linear,
            wrap,
            white,
            loader,
            loaded: HashMap::default(),
            generated: HashMap::default(),
            current: Vec::new(),
            forget_in: None,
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

    /// Loads texture files with `loader` from now on.
    pub(crate) fn set_loader(&mut self, loader: crate::TextureLoader) {
        self.loader = loader;
    }

    /// A new round began: soon what only the last one used is not needed any
    /// more. Not at once, because both mostly share their characters and
    /// tools, and the list of a round grows as they are drawn.
    pub(crate) fn new_round(&mut self) {
        self.forget_in = Some(FORGET_AFTER);
    }

    fn forget_unused(&mut self) {
        match &mut self.forget_in {
            None => return,
            Some(0) => self.forget_in = None,
            Some(n) => {
                *n -= 1;
                return;
            }
        }
        let used: HashSet<&Arc<Path>> = self.current.iter().collect();
        let before = self.loaded.len();
        self.loaded.retain(|path, _| used.contains(path));
        self.generated.retain(|path, _| used.contains(path));
        let gone = before - self.loaded.len();
        tracing::debug!("{gone} textures of the last round are let go");
    }

    /// The loaded textures' GPU memory.
    pub(crate) fn texture_memory(&self) -> crate::TextureMemory {
        let mut memory = crate::TextureMemory::default();
        for t in self.loaded.values().flatten() {
            memory.add(&t._texture);
        }
        memory
    }

    /// Loads textures seen for the first time (decoded in parallel) and
    /// uploads this frame's instances.
    pub(crate) fn prepare(&mut self, gpu: &GpuContext, frame: &CharacterFrame) {
        // Client-made textures: uploaded when new or changed.
        for g in &frame.generated {
            if self.generated.get(&g.key) == Some(&g.version)
                || g.rgba.len() != (g.size[0] as usize * g.size[1] as usize * 4)
            {
                continue;
            }
            let texture = Texture::from_rgba(
                gpu,
                g.size[0],
                g.size[1],
                &g.rgba,
                &g.key.display().to_string(),
            );
            let texture =
                Self::frame_texture(gpu, &self.texture_layout, &self.linear, &self.wrap, texture);
            self.loaded.insert(Arc::clone(&g.key), Some(texture));
            self.generated.insert(Arc::clone(&g.key), g.version);
        }
        let missing: Vec<Arc<Path>> = frame
            .textures
            .iter()
            .filter(|p| !self.loaded.contains_key(*p))
            .cloned()
            .collect();
        let missing: Vec<Arc<Path>> = missing
            .into_iter()
            .filter(|path| {
                let Some(texture) = self.loader.find(gpu, path) else {
                    return true;
                };
                let (layout, wrap) = (&self.texture_layout, &self.wrap);
                let texture = Self::frame_texture(gpu, layout, &self.linear, wrap, texture);
                self.loaded.insert(Arc::clone(path), Some(texture));
                false
            })
            .collect();
        if !missing.is_empty() {
            use rayon::prelude::*;
            let decoded: Vec<Option<crate::Texels>> = missing
                .par_iter()
                .map(|path| {
                    self.loader
                        .read(path.as_ref())
                        .map_err(|e| tracing::warn!("{}: {e}", path.display()))
                        .ok()
                })
                .collect();
            for (path, texels) in missing.into_iter().zip(decoded) {
                let texture = texels.map(|texels| {
                    let texture = crate::TextureLoader::upload(gpu, &path, &texels);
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
        self.forget_unused();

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
        let front = push_sprites(&frame.front);
        let limb_glows = push_sprites(&frame.limb_lights.sprites);
        let background_glows = push_sprites(&frame.background_lights.sprites);
        let empty = HighlightFrame::default();
        let highlight = frame.highlight.as_ref().unwrap_or(&empty);
        let highlight_solid = push_sprites(&highlight.silhouettes);
        let highlight_blur = push_sprites(&highlight.blurred);
        let object_sprites = frame
            .level_objects
            .each_ref()
            .map(|runs| -> Vec<Range<u32>> {
                runs.iter().map(|r| push_sprites(&r.sprites)).collect()
            });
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
        let limb_glow_meshes = push_meshes(&frame.limb_lights.meshes);
        let background_glow_meshes = push_meshes(&frame.background_lights.meshes);
        let mut object_sprites = object_sprites.into_iter();
        let level_objects = frame.level_objects.each_ref().map(|runs| {
            runs.iter()
                .map(|r| push_meshes(&r.meshes))
                .zip(object_sprites.next().unwrap_or_default())
                .collect()
        });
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
        let grid = (!meshes.is_empty() || !sprites.is_empty())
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
            front,
            highlight_solid,
            highlight_blur,
            highlight: frame.highlight.is_some(),
            raster: highlight.raster,
            deferred_meshes,
            silhouette_meshes,
            limb_glows,
            limb_glow_meshes,
            background_glows,
            background_glow_meshes,
            level_objects,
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
        self.draw_sprites_with(&self.sprite_pipeline, pass, camera, range);
    }

    fn draw_sprites_with(
        &self,
        pipeline: &wgpu::RenderPipeline,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<u32>,
    ) {
        let (Some(buffer), Some(grid)) = (&self.frame.sprites, &self.frame.grid) else {
            return;
        };
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, grid, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let mut masked = None;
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
                if masked != Some(key.1) {
                    masked = Some(key.1);
                    pass.set_bind_group(2, &mask.wrap, &[]);
                }
                pass.set_bind_group(3, &base.clamp, &[]);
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
        self.draw_meshes_with(&self.mesh_pipeline, pass, camera, range);
    }

    fn draw_meshes_with(
        &self,
        pipeline: &wgpu::RenderPipeline,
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
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, grid, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for i in range {
            let (texture, cells) = self.frame.mesh_keys[i as usize];
            if let Some(t) = self.texture(texture) {
                pass.set_bind_group(3, &t.clamp, &[]);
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

    /// A part of the items over water (indices into
    /// [`CharacterFrame::front`]).
    pub(crate) fn draw_front(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<usize>,
    ) {
        let s = self.frame.front.start;
        let r = (s + range.start as u32).min(self.frame.front.end)
            ..(s + range.end as u32).min(self.frame.front.end);
        self.draw_sprites(pass, camera, r);
    }

    /// The frame has a highlight map.
    pub(crate) fn has_highlight(&self) -> bool {
        self.frame.highlight
    }

    /// The highlight map passes 1, 3 and 4 into a target cleared to opaque
    /// black (`item-sprites.md` §17.3); `camera` is the light map camera.
    pub(crate) fn draw_highlight(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        let Some(buffer) = &self.frame.sprites else {
            return;
        };
        for (range, pipeline, wrap) in [
            (
                self.frame.highlight_solid.clone(),
                &self.highlight_solid,
                false,
            ),
            (
                self.frame.highlight_blur.clone(),
                &self.highlight_blur,
                true,
            ),
        ] {
            if range.is_empty() {
                continue;
            }
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, camera, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            for i in range {
                let Some(t) = self.texture(self.frame.sprite_keys[i as usize].0) else {
                    continue;
                };
                pass.set_bind_group(1, if wrap { &t.wrap } else { &t.clamp }, &[]);
                pass.draw(0..4, i..i + 1);
            }
        }
        if let Some(t) = self.frame.raster.and_then(|r| self.texture(r)) {
            pass.set_pipeline(&self.highlight_raster);
            pass.set_bind_group(0, camera, &[]);
            pass.set_bind_group(1, &t.wrap, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// The deferred batch: meshes as they come, then the queued sprites
    /// (§3.1).
    pub(crate) fn draw_deferred(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        self.draw_meshes(pass, camera, self.frame.deferred_meshes.clone());
        self.draw_sprites(pass, camera, self.frame.deferred.clone());
    }

    /// One layer of the level objects: run by run, meshes first
    /// (`level-rendering.md` §9).
    pub(crate) fn draw_level_objects(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        layer: LevelLayer,
    ) {
        // The front layer is drawn over the submarines, the others behind.
        let (mesh, sprite) = match layer {
            LevelLayer::Front => (&self.mesh_pipeline, &self.sprite_pipeline),
            LevelLayer::Back | LevelLayer::Mid => (&self.mesh_behind, &self.sprite_behind),
        };
        for (meshes, sprites) in &self.frame.level_objects[layer as usize] {
            self.draw_meshes_with(mesh, pass, camera, meshes.clone());
            self.draw_sprites_with(sprite, pass, camera, sprites.clone());
        }
    }

    /// Some limb has a glow sprite this frame.
    pub(crate) fn has_limb_lights(&self) -> bool {
        !self.frame.limb_glows.is_empty() || !self.frame.limb_glow_meshes.is_empty()
    }

    /// The limbs' glow sprites into their own black map (§7).
    pub(crate) fn draw_limb_lights(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
    ) {
        self.draw_meshes(pass, camera, self.frame.limb_glow_meshes.clone());
        self.draw_sprites(pass, camera, self.frame.limb_glows.clone());
    }

    /// The light of background creatures (`world-rendering.md` §4.5 step 3),
    /// before the hulls are filled: it stays behind submarines.
    pub(crate) fn draw_background_lights(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
    ) {
        let f = &self.frame;
        let (meshes, sprites) = (&f.background_glow_meshes, &f.background_glows);
        self.draw_meshes_with(&self.mesh_additive, pass, camera, meshes.clone());
        self.draw_sprites_with(&self.sprite_additive, pass, camera, sprites.clone());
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

/// The highlight map pipelines (`item-sprites.md` §17.3): solid colour with
/// the XNA Additive state, solid colour blur and scanlines with the XNA
/// NonPremultiplied state.
fn highlight_pipelines(
    gpu: &GpuContext,
    camera_layout: &wgpu::BindGroupLayout,
    texture_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> (
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
) {
    use wgpu::VertexFormat::{Float32, Float32x2, Float32x4};
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("highlight shader"),
        source: wgpu::ShaderSource::Wgsl(HIGHLIGHT_SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("highlight"),
        bind_group_layouts: &[Some(camera_layout), Some(texture_layout)],
        immediate_size: 0,
    });
    let attrs = [
        attr(Float32x2, 0, 0),
        attr(Float32x2, 8, 1),
        attr(Float32x2, 16, 2),
        attr(Float32, 24, 3),
        attr(Float32x4, 32, 4),
        attr(Float32x4, 48, 5),
        // `pad[2]` of `WorldSprite`: the blur distance.
        attr(Float32, 76, 6),
    ];
    let component = |src, dst| wgpu::BlendComponent {
        src_factor: src,
        dst_factor: dst,
        operation: wgpu::BlendOperation::Add,
    };
    use wgpu::BlendFactor::{One, OneMinusSrcAlpha, SrcAlpha};
    // The original's graphics library blends this state's alpha with One,
    // so the opaque map stays opaque (`world-rendering.md` §1.2).
    let additive = wgpu::BlendState {
        color: component(SrcAlpha, One),
        alpha: component(SrcAlpha, One),
    };
    let non_premultiplied = wgpu::BlendState {
        color: component(SrcAlpha, OneMinusSrcAlpha),
        alpha: component(One, OneMinusSrcAlpha),
    };
    let make = |label: &str, vs: &str, fs: &str, sprites: bool, blend: wgpu::BlendState| {
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<WorldSprite>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(vs),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: if sprites { &buffers } else { &[] },
            },
            primitive: wgpu::PrimitiveState {
                topology: if sprites {
                    wgpu::PrimitiveTopology::TriangleStrip
                } else {
                    wgpu::PrimitiveTopology::TriangleList
                },
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fs),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    (
        make("highlight solid", "vs_sprite", "fs_solid", true, additive),
        make(
            "highlight blur",
            "vs_sprite",
            "fs_blur",
            true,
            non_premultiplied,
        ),
        make(
            "highlight raster",
            "vs_screen",
            "fs_raster",
            false,
            non_premultiplied,
        ),
    )
}
