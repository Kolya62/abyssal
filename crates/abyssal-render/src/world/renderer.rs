// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU side of the world: targets, pipelines and the pass order of
//! `docs/specs/world-rendering.md` §3.2 for a level-less view.

use std::ops::Range;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::{
    SceneSprite, WHITE_TEXTURE, WaterColumn, WorldFrame, WorldScene, WorldSprite, water_columns,
};
use crate::{GpuContext, Texture};

pub(crate) const WORLD_SHADER: &str = include_str!("../../shaders/world.wgsl");
pub(crate) const SCREEN_SHADER: &str = include_str!("../../shaders/screen.wgsl");
pub(crate) const WATER_SHADER: &str = include_str!("../../shaders/water.wgsl");
pub(crate) const LIGHT_SHADER: &str = include_str!("../../shaders/light.wgsl");
pub(crate) const LOS_SHADER: &str = include_str!("../../shaders/los.wgsl");

/// Format of the intermediate targets (8-bit like the original's).
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Shadow mask atlas size (must match `ATLAS` in light.wgsl).
const ATLAS: u32 = 8192;

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct CameraUniform {
    position: [f32; 2],
    zoom: f32,
    scale: f32,
    target: [f32; 2],
    pad: [f32; 2],
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vec4Uniform([f32; 4]);

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LightInstance {
    position: [f32; 2],
    range: f32,
    shadowed: f32,
    color: [f32; 4],
    tile: [f32; 4],
    index: f32,
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct EdgeInstance {
    light: [f32; 3],
    pad: f32,
    edge: [f32; 4],
    tile: [f32; 4],
}

/// An uploaded sprite list: one buffer, one draw per texture run.
#[derive(Debug)]
struct SpriteList {
    buffer: Option<wgpu::Buffer>,
    runs: Vec<(u32, Range<u32>)>,
}

/// Texture runs of consecutive sprites, as instance ranges from `base`.
fn texture_runs(sprites: &[SceneSprite], base: u32) -> Vec<(u32, Range<u32>)> {
    let mut runs: Vec<(u32, Range<u32>)> = Vec::new();
    for (i, s) in sprites.iter().enumerate() {
        let i = base + i as u32;
        match runs.last_mut() {
            Some((t, r)) if *t == s.texture => r.end = i + 1,
            _ => runs.push((s.texture, i..i + 1)),
        }
    }
    runs
}

/// Particle quads of the current frame: one growable buffer and the
/// texture runs of each [`super::ParticleLists`] list.
#[derive(Debug, Default)]
struct ParticleBuffer {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    runs: [Vec<(u32, Range<u32>)>; 8],
}

impl ParticleBuffer {
    /// Uploads this frame's lists.
    fn upload(&mut self, gpu: &GpuContext, lists: &super::ParticleLists) {
        let all = lists.all();
        let total: usize = all.iter().map(|l| l.len()).sum();
        if total > self.capacity || self.buffer.is_none() {
            self.capacity = total.next_power_of_two().max(256);
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size: (self.capacity * size_of::<WorldSprite>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let mut data: Vec<WorldSprite> = Vec::with_capacity(total);
        for (slot, list) in all.iter().enumerate() {
            self.runs[slot] = texture_runs(list, data.len() as u32);
            data.extend(list.iter().map(|s| s.sprite));
        }
        if let Some(buffer) = &self.buffer
            && !data.is_empty()
        {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&data));
        }
    }

    /// As a sprite list view for `draw_list` (list `slot`).
    fn list(&self, slot: usize) -> SpriteListRef<'_> {
        SpriteListRef {
            buffer: self.buffer.as_ref(),
            runs: &self.runs[slot],
        }
    }
}

/// A borrowed sprite list: buffer and texture runs.
struct SpriteListRef<'a> {
    buffer: Option<&'a wgpu::Buffer>,
    runs: &'a [(u32, Range<u32>)],
}

impl SpriteList {
    fn as_ref(&self) -> SpriteListRef<'_> {
        SpriteListRef {
            buffer: self.buffer.as_ref(),
            runs: &self.runs,
        }
    }

    fn upload(gpu: &GpuContext, label: &str, sprites: &[SceneSprite]) -> Self {
        let runs = texture_runs(sprites, 0);
        let data: Vec<WorldSprite> = sprites.iter().map(|s| s.sprite).collect();
        let buffer = (!data.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(&data),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        Self { buffer, runs }
    }
}

/// The scene once it is on the GPU.
#[derive(Debug)]
struct Uploaded {
    generation: u64,
    scene: Arc<WorldScene>,
    lists: [SpriteList; 5],
    hull_fill: SpriteList,
    /// Water columns (vertex instances), how many fit and how many are
    /// drawn.
    hulls: wgpu::Buffer,
    hull_capacity: usize,
    hull_count: u32,
    /// Background lights, then the others (ranges into one buffer).
    lights: Option<wgpu::Buffer>,
    behind: Range<u32>,
    normal: Range<u32>,
    /// Light texture per instance (for bind groups).
    light_textures: Vec<u32>,
    /// Shadow-casting lights with a mask tile: scene light index, tile clip
    /// rect and tile uv rect.
    shadow_lights: Vec<(usize, [f32; 4], [f32; 4])>,
    /// Door open amounts the masks were drawn with (`WorldScene::door_shadows`).
    door_applied: Vec<f32>,
    /// LOS segments.
    los_segments: Option<(wgpu::Buffer, u32)>,
    /// Segment ends for the penumbra wedges: end, other end.
    los_ends: Option<(wgpu::Buffer, u32)>,
    /// Brightness per light (storage) and its bind group.
    brightness: wgpu::Buffer,
    brightness_group: wgpu::BindGroup,
    light_count: usize,
    /// Shadow-mask tiles reserved for per-frame lights: clip and uv rects.
    dynamic_tiles: Vec<([f32; 4], [f32; 4])>,
    /// This frame's per-frame lights (instances) and their textures.
    dynamic: Option<wgpu::Buffer>,
    dynamic_textures: Vec<u32>,
    /// Moving body transforms (storage) and how many fit.
    bodies: wgpu::Buffer,
    body_capacity: usize,
    /// The damage shader's bind group and its per-section damage buffer.
    wall_group: wgpu::BindGroup,
    wall_damage: wgpu::Buffer,
}

/// Screen-sized targets.
#[derive(Debug)]
struct Targets {
    size: (u32, u32),
    map: Texture,
    background: Texture,
    water_copy: Texture,
    final_: Texture,
    damageable: Texture,
    lightmap: Texture,
    los: Texture,
    los_group: wgpu::BindGroup,
    map_group: wgpu::BindGroup,
    background_group: wgpu::BindGroup,
    final_group: wgpu::BindGroup,
    damageable_group: wgpu::BindGroup,
    lightmap_group: wgpu::BindGroup,
    water_group: Option<wgpu::BindGroup>,
}

/// Draws world frames.
#[derive(Debug)]
pub struct WorldRenderer {
    texture_layout: wgpu::BindGroupLayout,
    storage_layout: wgpu::BindGroupLayout,
    /// Wall table, sections, damage and stencil for the damage shader.
    wall_layout: wgpu::BindGroupLayout,
    water_layout: wgpu::BindGroupLayout,
    los_layout: wgpu::BindGroupLayout,
    los_buffer: wgpu::Buffer,
    los_uniform_group: wgpu::BindGroup,
    los_shadow: wgpu::RenderPipeline,
    los_penumbra: wgpu::RenderPipeline,
    los_overlay: wgpu::RenderPipeline,
    linear: wgpu::Sampler,
    point: wgpu::Sampler,
    wrap: wgpu::Sampler,
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    light_camera_buffer: wgpu::Buffer,
    light_camera_group: wgpu::BindGroup,
    water_buffer: wgpu::Buffer,
    water_uniform_group: wgpu::BindGroup,
    post_buffer: wgpu::Buffer,
    post_group: wgpu::BindGroup,
    sprite_alpha: wgpu::RenderPipeline,
    /// Damageable walls through the damage shader (§8.1).
    sprite_wall: wgpu::RenderPipeline,
    sprite_additive: wgpu::RenderPipeline,
    sprite_replace: wgpu::RenderPipeline,
    copy_replace: wgpu::RenderPipeline,
    copy_alpha: wgpu::RenderPipeline,
    black_out: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,
    aberration: wgpu::RenderPipeline,
    copy_surface: wgpu::RenderPipeline,
    water_full: wgpu::RenderPipeline,
    water_hull: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    /// Clears one atlas tile (scissored) before a redraw.
    mask_clear: wgpu::RenderPipeline,
    white: (Texture, wgpu::BindGroup),
    textures: Vec<Option<(Texture, wgpu::BindGroup)>>,
    atlas: Texture,
    atlas_group: wgpu::BindGroup,
    uploaded: Option<Uploaded>,
    targets: Option<Targets>,
    /// This frame's particles (`particles.md` §8.4).
    particles: ParticleBuffer,
    /// This frame's characters (`character-rendering.md`).
    characters: super::character_pass::CharacterPass,
    /// Grain, post-process effects and health overlays (§3.2 steps 16–17).
    screen_fx: super::screen_fx::ScreenFx,
}

fn blend(src: wgpu::BlendFactor, dst: wgpu::BlendFactor) -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        },
        // Keep the target's alpha.
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

struct PipelineSpec<'a> {
    label: &'a str,
    module: &'a wgpu::ShaderModule,
    vs: &'a str,
    fs: &'a str,
    layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    strip: bool,
}

fn pipeline(device: &wgpu::Device, spec: PipelineSpec<'_>) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(spec.label),
        bind_group_layouts: spec.layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: spec.module,
            entry_point: Some(spec.vs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: spec.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if spec.strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: spec.module,
            entry_point: Some(spec.fs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: spec.format,
                blend: spec.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn uniform_layout(device: &wgpu::Device, count: u32) -> wgpu::BindGroupLayout {
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..count)
        .map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("world uniforms"),
        entries: &entries,
    })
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

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn uniform_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffers: &[&wgpu::Buffer],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = buffers
        .iter()
        .enumerate()
        .map(|(i, b)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: b.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("world uniforms"),
        layout,
        entries: &entries,
    })
}

fn target_texture(
    gpu: &GpuContext,
    size: (u32, u32),
    label: &str,
    format: wgpu::TextureFormat,
) -> Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Texture {
        texture,
        view,
        width: size.0.max(1),
        height: size.1.max(1),
    }
}

fn color(c: [f32; 4]) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(c[0]),
        g: f64::from(c[1]),
        b: f64::from(c[2]),
        a: f64::from(c[3]),
    }
}

fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &'e wgpu::TextureView,
    clear: Option<[f32; 4]>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: clear.map_or(wgpu::LoadOp::Load, |c| wgpu::LoadOp::Clear(color(c))),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// Tile `index` of `per_row` × `per_row` tiles: clip rect and uv rect.
fn tile_rects(index: usize, per_row: usize) -> ([f32; 4], [f32; 4]) {
    let size = 1.0 / per_row as f32;
    let col = (index % per_row) as f32;
    let row = (index / per_row) as f32;
    let (u0, v0) = (col * size, row * size);
    let (u1, v1) = (u0 + size, v0 + size);
    (
        [
            u0 * 2.0 - 1.0,
            1.0 - v0 * 2.0,
            u1 * 2.0 - 1.0,
            1.0 - v1 * 2.0,
        ],
        [u0, v0, u1, v1],
    )
}

impl WorldRenderer {
    /// Creates the pipelines; `surface` is the window's format.
    pub fn new(gpu: &GpuContext, surface: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world texture"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let water_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water textures"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
                sampler_entry(4),
                sampler_entry(5),
            ],
        });
        let los_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("los textures"),
            entries: &[texture_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let one_uniform = uniform_layout(device, 1);
        let storage_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light brightness and bodies"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let two_uniforms = uniform_layout(device, 2);
        let sampler = |filter: wgpu::FilterMode, mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("world sampler"),
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: filter,
                min_filter: filter,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        let linear = sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::ClampToEdge);
        let point = sampler(wgpu::FilterMode::Nearest, wgpu::AddressMode::ClampToEdge);
        let wrap = sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::Repeat);
        let camera_buffer = uniform_buffer(device, "camera", size_of::<CameraUniform>());
        let light_camera_buffer =
            uniform_buffer(device, "light camera", size_of::<CameraUniform>());
        let water_buffer = uniform_buffer(device, "water", size_of::<Vec4Uniform>());
        let post_buffer = uniform_buffer(device, "post", size_of::<Vec4Uniform>());
        let camera_group = uniform_group(device, &one_uniform, &[&camera_buffer]);
        let light_camera_group = uniform_group(device, &one_uniform, &[&light_camera_buffer]);
        let water_uniform_group =
            uniform_group(device, &two_uniforms, &[&camera_buffer, &water_buffer]);
        let post_group = uniform_group(device, &one_uniform, &[&post_buffer]);
        let los_buffer = uniform_buffer(device, "los", 2 * size_of::<Vec4Uniform>());
        let los_uniform_group =
            uniform_group(device, &two_uniforms, &[&camera_buffer, &los_buffer]);

        let world = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world shader"),
            source: wgpu::ShaderSource::Wgsl(WORLD_SHADER.into()),
        });
        let screen = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("screen shader"),
            source: wgpu::ShaderSource::Wgsl(SCREEN_SHADER.into()),
        });
        let water = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water shader"),
            source: wgpu::ShaderSource::Wgsl(WATER_SHADER.into()),
        });
        let light = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("light shader"),
            source: wgpu::ShaderSource::Wgsl(LIGHT_SHADER.into()),
        });
        let sprite_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<WorldSprite>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 16,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 24,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 28,
                    shader_location: 6,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 48,
                    shader_location: 5,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 64,
                    shader_location: 7,
                },
            ],
        };
        let sprite_layouts = [
            Some(&one_uniform),
            Some(&texture_layout),
            Some(&storage_layout),
        ];
        // Damageable walls: the sprite attributes plus the wall index.
        let mut wall_attributes = sprite_buffer.attributes.to_vec();
        wall_attributes.push(wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 68,
            shader_location: 8,
        });
        let wall_buffer = wgpu::VertexBufferLayout {
            attributes: &wall_attributes,
            ..sprite_buffer.clone()
        };
        let fragment_storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let wall_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wall damage"),
            entries: &[
                fragment_storage(0),
                fragment_storage(1),
                fragment_storage(2),
                texture_entry(3),
                sampler_entry(4),
            ],
        });
        let sprite_wall = pipeline(
            device,
            PipelineSpec {
                label: "damageable walls",
                module: &world,
                vs: "vs_wall",
                fs: "fs_wall",
                layouts: &[
                    Some(&one_uniform),
                    Some(&texture_layout),
                    Some(&storage_layout),
                    Some(&wall_layout),
                ],
                buffers: &[Some(wall_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: true,
            },
        );
        let sprite = |label, fs, blend| {
            pipeline(
                device,
                PipelineSpec {
                    label,
                    module: &world,
                    vs: "vs_main",
                    fs,
                    layouts: &sprite_layouts,
                    buffers: &[Some(sprite_buffer.clone())],
                    format: TARGET,
                    blend,
                    strip: true,
                },
            )
        };
        let sprite_alpha = sprite(
            "world sprites",
            "fs_main",
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let sprite_additive = sprite(
            "world additive sprites",
            "fs_additive",
            Some(blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One)),
        );
        let sprite_replace = sprite("world solid sprites", "fs_main", None);
        let screen_layouts = [Some(&texture_layout), Some(&one_uniform)];
        let full = |label, fs, format, blend| {
            pipeline(
                device,
                PipelineSpec {
                    label,
                    module: &screen,
                    vs: "vs_main",
                    fs,
                    layouts: &screen_layouts,
                    buffers: &[],
                    format,
                    blend,
                    strip: false,
                },
            )
        };
        let copy_replace = full("copy", "fs_copy", TARGET, None);
        let copy_alpha = full(
            "copy alpha",
            "fs_copy",
            TARGET,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let black_out = full(
            "wall black-out",
            "fs_black",
            TARGET,
            Some(blend(
                wgpu::BlendFactor::Zero,
                wgpu::BlendFactor::OneMinusSrcAlpha,
            )),
        );
        // final = 2 × light × final (`world-rendering.md` §4.5).
        let multiply = full(
            "light multiply",
            "fs_copy",
            TARGET,
            Some(blend(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Src)),
        );
        let aberration = full("post", "fs_aberration", surface, None);
        let copy_surface = full("post copy", "fs_copy", surface, None);
        let water_layouts = [Some(&two_uniforms), Some(&water_layout)];
        let water_full = pipeline(
            device,
            PipelineSpec {
                label: "water full",
                module: &water,
                vs: "vs_full",
                fs: "fs_water",
                layouts: &water_layouts,
                buffers: &[],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
            },
        );
        let hull_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<WaterColumn>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 16,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
            ],
        };
        let water_hull = pipeline(
            device,
            PipelineSpec {
                label: "water hulls",
                module: &water,
                vs: "vs_hull",
                fs: "fs_water",
                layouts: &water_layouts,
                buffers: &[Some(hull_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: true,
            },
        );
        let light_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<LightInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 12,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 48,
                    shader_location: 5,
                },
            ],
        };
        let light_layouts = [
            Some(&one_uniform),
            Some(&texture_layout),
            Some(&texture_layout),
            Some(&storage_layout),
        ];
        let light_pipeline = pipeline(
            device,
            PipelineSpec {
                label: "lights",
                module: &light,
                vs: "vs_light",
                fs: "fs_light",
                layouts: &light_layouts,
                buffers: &[Some(light_buffer)],
                format: TARGET,
                blend: Some(blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One)),
                strip: true,
            },
        );
        let edge_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<EdgeInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 2,
                },
            ],
        };
        let edge_layouts = [Some(&one_uniform)];
        let edge = pipeline(
            device,
            PipelineSpec {
                label: "shadow edges",
                module: &light,
                vs: "vs_edge",
                fs: "fs_edge",
                layouts: &edge_layouts,
                buffers: &[Some(edge_buffer)],
                format: wgpu::TextureFormat::R8Unorm,
                blend: Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Max,
                    },
                    alpha: wgpu::BlendComponent::REPLACE,
                }),
                strip: true,
            },
        );
        let mask_clear = pipeline(
            device,
            PipelineSpec {
                label: "shadow tile clear",
                module: &light,
                vs: "vs_clear",
                fs: "fs_clear",
                layouts: &edge_layouts,
                buffers: &[],
                format: wgpu::TextureFormat::R8Unorm,
                blend: None,
                strip: false,
            },
        );
        let los_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("los shader"),
            source: wgpu::ShaderSource::Wgsl(LOS_SHADER.into()),
        });
        let segment_buffer = wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
        };
        let los_shadow = pipeline(
            device,
            PipelineSpec {
                label: "los shadows",
                module: &los_module,
                vs: "vs_shadow",
                fs: "fs_shadow",
                layouts: &[Some(&two_uniforms)],
                buffers: &[Some(segment_buffer)],
                format: TARGET,
                blend: None,
                strip: true,
            },
        );
        let wedge_buffer = wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
        };
        let los_penumbra = pipeline(
            device,
            PipelineSpec {
                label: "los penumbra",
                module: &los_module,
                vs: "vs_penumbra",
                fs: "fs_penumbra",
                layouts: &[Some(&two_uniforms), Some(&texture_layout)],
                buffers: &[Some(wedge_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
            },
        );
        let los_overlay = pipeline(
            device,
            PipelineSpec {
                label: "los overlay",
                module: &los_module,
                vs: "vs_overlay",
                fs: "fs_overlay",
                layouts: &[Some(&two_uniforms), Some(&los_layout)],
                buffers: &[],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
            },
        );
        let white_texture = Texture::from_rgba(gpu, 1, 1, &[255; 4], "white");
        let make_group = |view: &wgpu::TextureView, sampler: &wgpu::Sampler| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("world texture"),
                layout: &texture_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let white_group = make_group(&white_texture.view, &linear);
        let atlas = target_texture(
            gpu,
            (ATLAS, ATLAS),
            "shadow atlas",
            wgpu::TextureFormat::R8Unorm,
        );
        let atlas_group = make_group(&atlas.view, &linear);
        let screen_fx = super::screen_fx::ScreenFx::new(gpu, &texture_layout, TARGET, surface);
        Self {
            texture_layout,
            storage_layout,
            wall_layout,
            water_layout,
            los_layout,
            los_buffer,
            los_uniform_group,
            los_shadow,
            los_penumbra,
            los_overlay,
            linear,
            point,
            wrap,
            camera_buffer,
            camera_group,
            light_camera_buffer,
            light_camera_group,
            water_buffer,
            water_uniform_group,
            post_buffer,
            post_group,
            sprite_alpha,
            sprite_wall,
            sprite_additive,
            sprite_replace,
            copy_replace,
            copy_alpha,
            black_out,
            multiply,
            aberration,
            copy_surface,
            water_full,
            water_hull,
            light: light_pipeline,
            edge,
            mask_clear,
            white: (white_texture, white_group),
            textures: Vec::new(),
            atlas,
            atlas_group,
            uploaded: None,
            targets: None,
            particles: ParticleBuffer::default(),
            characters: super::character_pass::CharacterPass::new(gpu, &one_uniform, TARGET),
            screen_fx,
        }
    }

    fn group(
        &self,
        gpu: &GpuContext,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Loads the scene's textures (decoded in parallel) and uploads its
    /// buffers; draws the shadow masks.
    fn upload(&mut self, gpu: &GpuContext, scene: &Arc<WorldScene>) {
        let decoded: Vec<Option<image::RgbaImage>> = {
            use rayon::prelude::*;
            scene
                .textures
                .par_iter()
                .map(|path| {
                    match std::fs::read(path.as_ref())
                        .map_err(|e| e.to_string())
                        .and_then(|b| {
                            image::load_from_memory(&b)
                                .map(image::DynamicImage::into_rgba8)
                                .map_err(|e| e.to_string())
                        }) {
                        Ok(img) => Some(img),
                        Err(e) => {
                            tracing::warn!("{}: {e}", path.display());
                            None
                        }
                    }
                })
                .collect()
        };
        self.textures = decoded
            .into_iter()
            .zip(&scene.textures)
            .map(|(img, path)| {
                img.map(|img| {
                    let (w, h) = img.dimensions();
                    let texture =
                        Texture::from_rgba(gpu, w, h, img.as_raw(), &path.display().to_string());
                    let group = self.group(gpu, &texture.view, &self.linear);
                    (texture, group)
                })
            })
            .collect();
        let lists = [
            SpriteList::upload(gpu, "back structures", &scene.lists.back_structures),
            SpriteList::upload(gpu, "back", &scene.lists.back),
            SpriteList::upload(gpu, "walls", &scene.lists.walls),
            SpriteList::upload(gpu, "front", &scene.lists.front),
            SpriteList::upload(gpu, "light sprites", &scene.lists.light_sprites),
        ];
        // Hull ambient fill: rgb × alpha, black by default.
        let fill: Vec<SceneSprite> = scene
            .hulls
            .iter()
            .map(|h| {
                let a = h.ambient[3];
                SceneSprite {
                    texture: WHITE_TEXTURE,
                    sprite: WorldSprite {
                        pivot: [h.rect[0], h.rect[1]],
                        offset: [0.0, 0.0],
                        size: [h.rect[2], h.rect[3]],
                        rotation: 0.0,
                        light: 0.0,
                        body: 0.0,
                        pad: [0.0; 3],
                        src: [0.0, 0.0, 1.0, 1.0],
                        color: [h.ambient[0] * a, h.ambient[1] * a, h.ambient[2] * a, 1.0],
                    },
                }
            })
            .collect();
        let hull_fill = SpriteList::upload(gpu, "hull fill", &fill);
        let columns: Vec<WaterColumn> = scene
            .hulls
            .iter()
            .flat_map(|h| water_columns(h.rect, h.surface, &[]))
            .collect();
        let hulls = column_buffer(gpu, columns.len().max(16));
        if !columns.is_empty() {
            gpu.queue
                .write_buffer(&hulls, 0, bytemuck::cast_slice(&columns));
        }
        let hull_capacity = columns.len().max(16);
        let hull_count = columns.len() as u32;

        // Shadow mask tiles for shadow-casting lights.
        let shadowed: Vec<usize> = scene
            .lights
            .iter()
            .enumerate()
            .filter(|(_, l)| l.cast_shadows && !l.behind_subs)
            .map(|(i, _)| i)
            .collect();
        let per_row: usize = match shadowed.len() + super::DYNAMIC_LIGHTS {
            0..=64 => 8,
            65..=256 => 16,
            _ => 32,
        };
        let static_slots = (per_row * per_row).saturating_sub(super::DYNAMIC_LIGHTS);
        let mut tiles: Vec<Option<usize>> = vec![None; scene.lights.len()];
        for (slot, &light) in shadowed.iter().take(static_slots).enumerate() {
            tiles[light] = Some(slot);
        }
        let used = shadowed.len().min(static_slots);
        let dynamic_tiles: Vec<_> = (used..per_row * per_row)
            .take(super::DYNAMIC_LIGHTS)
            .map(|t| tile_rects(t, per_row))
            .collect();
        let mut instances = Vec::new();
        let mut light_textures = Vec::new();
        let mut order: Vec<usize> = (0..scene.lights.len())
            .filter(|&i| scene.lights[i].behind_subs)
            .collect();
        let behind = 0..order.len() as u32;
        order.extend((0..scene.lights.len()).filter(|&i| !scene.lights[i].behind_subs));
        let normal = behind.end..order.len() as u32;
        let mut edges = Vec::new();
        let door_applied: Vec<f32> = scene.door_shadows.iter().map(|d| d.open).collect();
        let occluders = shadow_occluders(scene, &door_applied);
        let mut shadow_lights = Vec::new();
        for &i in &order {
            let l = &scene.lights[i];
            let (clip, uv) = tiles[i].map_or(([0.0; 4], [0.0; 4]), |t| tile_rects(t, per_row));
            instances.push(LightInstance {
                position: l.position,
                range: l.range,
                shadowed: if tiles[i].is_some() { 1.0 } else { 0.0 },
                color: l.color,
                tile: uv,
                index: i as f32,
            });
            light_textures.push(l.texture);
            if tiles[i].is_some() {
                push_edges(&mut edges, l.position, l.range, &occluders, clip);
                shadow_lights.push((i, clip, uv));
            }
        }
        let lights = (!instances.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("lights"),
                    contents: bytemuck::cast_slice(&instances),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        self.draw_masks(gpu, &edges);
        let (los_segments, los_ends) = los_buffers(gpu, scene, &door_applied);
        tracing::info!(
            "world scene: {} textures, {} sprites, {} lights ({} shadowed), {} shadow edges",
            scene.textures.len(),
            scene.lists.back_structures.len()
                + scene.lists.back.len()
                + scene.lists.walls.len()
                + scene.lists.front.len(),
            scene.lights.len(),
            shadowed.len(),
            edges.len()
        );
        let brightness = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("light brightness"),
                contents: bytemuck::cast_slice(&vec![
                    1.0_f32;
                    scene.lights.len() + super::DYNAMIC_LIGHTS
                ]),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
        let bodies = body_buffer(gpu, 16);
        let brightness_group = self.storage_group(gpu, &brightness, &bodies);
        let (wall_group, wall_damage) = self.wall_group(gpu, scene);
        self.uploaded = Some(Uploaded {
            brightness,
            brightness_group,
            bodies,
            body_capacity: 16,
            wall_group,
            wall_damage,
            light_count: scene.lights.len(),
            dynamic_tiles,
            dynamic: None,
            dynamic_textures: Vec::new(),
            generation: scene.generation,
            scene: Arc::clone(scene),
            lists,
            hull_fill,
            hulls,
            hull_capacity,
            hull_count,
            lights,
            behind,
            normal,
            light_textures,
            shadow_lights,
            door_applied,
            los_segments,
            los_ends,
        });
        if let Some(t) = &mut self.targets {
            t.water_group = None;
        }
    }

    /// The damage shader's bind group (§8.1) and its damage buffer.
    fn wall_group(&self, gpu: &GpuContext, scene: &WorldScene) -> (wgpu::BindGroup, wgpu::Buffer) {
        let storage = |label: &str, bytes: &[u8], copy: bool| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: if copy {
                        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                    } else {
                        wgpu::BufferUsages::STORAGE
                    },
                })
        };
        let walls = if scene.walls.is_empty() {
            vec![super::WallView::default()]
        } else {
            scene.walls.clone()
        };
        let sections = if scene.wall_sections.is_empty() {
            vec![[0.0f32; 2]]
        } else {
            scene.wall_sections.clone()
        };
        let walls = storage("walls", bytemuck::cast_slice(&walls), false);
        let section_buffer = storage("wall sections", bytemuck::cast_slice(&sections), false);
        let damage = storage(
            "wall damage",
            bytemuck::cast_slice(&vec![0.0f32; sections.len()]),
            true,
        );
        let stencil = scene
            .wall_stencil
            .and_then(|t| self.textures.get(t as usize))
            .and_then(Option::as_ref)
            .map_or(&self.white.0.view, |(t, _)| &t.view);
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wall damage"),
            layout: &self.wall_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: walls.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: section_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: damage.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(stencil),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.wrap),
                },
            ],
        });
        (group, damage)
    }

    fn storage_group(
        &self,
        gpu: &GpuContext,
        brightness: &wgpu::Buffer,
        bodies: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light brightness and bodies"),
            layout: &self.storage_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: brightness.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bodies.as_entire_binding(),
                },
            ],
        })
    }

    fn draw_masks(&self, gpu: &GpuContext, edges: &[EdgeInstance]) {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shadow masks"),
            });
        let buffer = (!edges.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("shadow edges"),
                    contents: bytemuck::cast_slice(edges),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        {
            let mut pass = begin(
                &mut encoder,
                "shadow masks",
                &self.atlas.view,
                Some([0.0; 4]),
            );
            if let Some(buffer) = &buffer {
                pass.set_pipeline(&self.edge);
                pass.set_bind_group(0, &self.camera_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..4, 0..edges.len() as u32);
            }
        }
        gpu.queue.submit([encoder.finish()]);
    }

    /// Redraws the mask tiles of the lights reached by doors that moved.
    fn update_door_shadows(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WorldFrame,
    ) {
        let Some(up) = &mut self.uploaded else { return };
        if frame.door_open.is_empty() || up.door_applied.is_empty() {
            return;
        }
        let scene = Arc::clone(&up.scene);
        let mut moved: Vec<usize> = Vec::new();
        for (i, d) in scene.door_shadows.iter().enumerate() {
            let (Some(&open), Some(applied)) = (frame.door_open.get(i), up.door_applied.get_mut(i))
            else {
                continue;
            };
            if door_moved(d, *applied, open) {
                *applied = open;
                moved.push(i);
            }
        }
        if moved.is_empty() {
            return;
        }
        if moved.iter().any(|&d| scene.door_shadows[d].los.is_some()) {
            let (segments, ends) = los_buffers(gpu, &scene, &up.door_applied);
            up.los_segments = segments;
            up.los_ends = ends;
        }
        let occluders = shadow_occluders(&scene, &up.door_applied);
        let reaches = |l: &super::WorldLight, d: &super::DoorShadow| {
            let [x, top, w, h] = d.rect;
            x + w >= l.position[0] - l.range
                && x <= l.position[0] + l.range
                && top >= l.position[1] - l.range
                && top - h <= l.position[1] + l.range
        };
        let mut work: Vec<([f32; 4], Vec<EdgeInstance>)> = Vec::new();
        for &(i, clip, uv) in &up.shadow_lights {
            let Some(l) = scene.lights.get(i) else {
                continue;
            };
            if !moved.iter().any(|&d| reaches(l, &scene.door_shadows[d])) {
                continue;
            }
            let mut edges = Vec::new();
            push_edges(&mut edges, l.position, l.range, &occluders, clip);
            work.push((uv, edges));
        }
        let all: Vec<EdgeInstance> = work.iter().flat_map(|(_, e)| e.iter().copied()).collect();
        let buffer = (!all.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("door shadow edges"),
                    contents: bytemuck::cast_slice(&all),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        let mut pass = begin(encoder, "door shadows", &self.atlas.view, None);
        let mut first = 0u32;
        for (uv, edges) in &work {
            let px = |v: f32| (v * ATLAS as f32).round() as u32;
            let (x0, y0, x1, y1) = (px(uv[0]), px(uv[1]), px(uv[2]), px(uv[3]));
            pass.set_scissor_rect(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
            pass.set_pipeline(&self.mask_clear);
            pass.set_bind_group(0, &self.camera_group, &[]);
            pass.draw(0..3, 0..1);
            if let Some(buffer) = &buffer
                && !edges.is_empty()
            {
                pass.set_pipeline(&self.edge);
                pass.set_vertex_buffer(0, buffer.slice(..));
                let n = edges.len() as u32;
                pass.draw(0..4, first..first + n);
                first += n;
            }
        }
    }

    fn ensure_targets(&mut self, gpu: &GpuContext, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |label| target_texture(gpu, size, label, TARGET);
        let map = make("map");
        let background = make("background");
        let water_copy = make("water copy");
        let final_ = make("final");
        let damageable = make("damageable");
        let lightmap = make("light map");
        let los = make("los");
        let los_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("los"),
            layout: &self.los_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&los.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&background.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.point),
                },
            ],
        });
        let targets = Targets {
            los,
            los_group,
            size,
            map_group: self.group(gpu, &map.view, &self.linear),
            background_group: self.group(gpu, &background.view, &self.linear),
            final_group: self.group(gpu, &final_.view, &self.linear),
            damageable_group: self.group(gpu, &damageable.view, &self.linear),
            lightmap_group: self.group(gpu, &lightmap.view, &self.linear),
            map,
            background,
            water_copy,
            final_,
            damageable,
            lightmap,
            water_group: None,
        };
        self.targets = Some(targets);
    }

    fn water_group(&self, gpu: &GpuContext, targets: &Targets) -> wgpu::BindGroup {
        let bump = self
            .uploaded
            .as_ref()
            .and_then(|u| u.scene.bump_texture)
            .and_then(|i| self.textures.get(i as usize))
            .and_then(Option::as_ref)
            .map_or(&self.white.0.view, |(t, _)| &t.view);
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout: &self.water_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.water_copy.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.map.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(bump),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.linear),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.wrap),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.point),
                },
            ],
        })
    }

    fn texture_bind(&self, texture: u32) -> &wgpu::BindGroup {
        if texture == WHITE_TEXTURE {
            return &self.white.1;
        }
        self.textures
            .get(texture as usize)
            .and_then(Option::as_ref)
            .map_or(&self.white.1, |(_, g)| g)
    }

    fn draw_list(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        list: &SpriteList,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        self.draw_runs(pass, list.as_ref(), pipeline, camera);
    }

    /// The below-water list with this frame's sorted character sprites
    /// interleaved by depth (`character-rendering.md` §3 step 1, ADR 0015).
    fn draw_back_with_characters(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        up: &Uploaded,
        frame: &WorldFrame,
    ) {
        let list = &up.lists[1];
        let total = list.runs.last().map_or(0, |(_, r)| r.end) as usize;
        let depths = &up.scene.lists.back_depths;
        let sorted = &frame.characters.sorted;
        let parts = if depths.len() == total {
            super::characters::interleave(depths, sorted)
        } else {
            vec![(total, 0..sorted.len())]
        };
        let draw_static = |pass: &mut wgpu::RenderPass<'_>, from: usize, to: usize| {
            if to <= from {
                return;
            }
            let (from, to) = (from as u32, to as u32);
            let runs: Vec<(u32, Range<u32>)> = list
                .runs
                .iter()
                .filter_map(|(t, r)| {
                    let (a, b) = (r.start.max(from), r.end.min(to));
                    (a < b).then_some((*t, a..b))
                })
                .collect();
            let clipped = SpriteListRef {
                buffer: list.buffer.as_ref(),
                runs: &runs,
            };
            self.draw_runs(pass, clipped, &self.sprite_alpha, &self.camera_group);
        };
        let mut start = 0;
        for (k, range) in parts {
            draw_static(pass, start, k);
            start = start.max(k);
            self.characters.draw_sorted(pass, &self.camera_group, range);
        }
        draw_static(pass, start, total);
    }

    /// Draws one particle list (`particles.md` §8.4) with `pipeline`.
    fn draw_particles(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: usize,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        self.draw_runs(pass, self.particles.list(slot), pipeline, camera);
    }

    fn draw_runs(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        list: SpriteListRef<'_>,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        if list.runs.is_empty() {
            return;
        }
        let Some(buffer) = list.buffer else { return };
        let Some(up) = &self.uploaded else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(2, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (texture, range) in list.runs {
            // Sprites whose texture failed to load are skipped.
            if *texture != WHITE_TEXTURE
                && self
                    .textures
                    .get(*texture as usize)
                    .is_none_or(Option::is_none)
            {
                continue;
            }
            pass.set_bind_group(1, self.texture_bind(*texture), &[]);
            pass.draw(0..4, range.clone());
        }
    }

    /// Uploads this frame's per-frame lights and redraws their shadow
    /// masks against the current occluders (doors as last applied).
    fn update_dynamic_lights(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WorldFrame,
    ) {
        let Some(up) = &mut self.uploaded else { return };
        up.dynamic = None;
        up.dynamic_textures.clear();
        if frame.dynamic_lights.is_empty() {
            return;
        }
        let scene = Arc::clone(&up.scene);
        let occluders = shadow_occluders(&scene, &up.door_applied);
        let mut instances = Vec::new();
        let mut work: Vec<([f32; 4], Vec<EdgeInstance>)> = Vec::new();
        let mut free = up.dynamic_tiles.iter();
        for (k, l) in frame
            .dynamic_lights
            .iter()
            .take(super::DYNAMIC_LIGHTS)
            .enumerate()
        {
            let tile = (l.cast_shadows && !l.behind_subs)
                .then(|| free.next())
                .flatten();
            if let Some(&(clip, uv)) = tile {
                let mut edges = Vec::new();
                push_edges(&mut edges, l.position, l.range, &occluders, clip);
                work.push((uv, edges));
            }
            instances.push(LightInstance {
                position: l.position,
                range: l.range,
                shadowed: if tile.is_some() { 1.0 } else { 0.0 },
                color: l.color,
                tile: tile.map_or([0.0; 4], |t| t.1),
                index: (up.light_count + k) as f32,
            });
            up.dynamic_textures.push(l.texture);
        }
        up.dynamic = Some(
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("dynamic lights"),
                    contents: bytemuck::cast_slice(&instances),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
        );
        if work.is_empty() {
            return;
        }
        let all: Vec<EdgeInstance> = work.iter().flat_map(|(_, e)| e.iter().copied()).collect();
        let buffer = (!all.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("dynamic shadow edges"),
                    contents: bytemuck::cast_slice(&all),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        let mut pass = begin(encoder, "dynamic shadows", &self.atlas.view, None);
        let mut first = 0u32;
        for (uv, edges) in &work {
            let px = |v: f32| (v * ATLAS as f32).round() as u32;
            let (x0, y0, x1, y1) = (px(uv[0]), px(uv[1]), px(uv[2]), px(uv[3]));
            pass.set_scissor_rect(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
            pass.set_pipeline(&self.mask_clear);
            pass.set_bind_group(0, &self.camera_group, &[]);
            pass.draw(0..3, 0..1);
            if let Some(buffer) = &buffer
                && !edges.is_empty()
            {
                pass.set_pipeline(&self.edge);
                pass.set_vertex_buffer(0, buffer.slice(..));
                let n = edges.len() as u32;
                pass.draw(0..4, first..first + n);
                first += n;
            }
        }
    }

    fn draw_dynamic_lights(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded) {
        let Some(buffer) = &up.dynamic else { return };
        pass.set_pipeline(&self.light);
        pass.set_bind_group(0, &self.light_camera_group, &[]);
        pass.set_bind_group(2, &self.atlas_group, &[]);
        pass.set_bind_group(3, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (i, &texture) in up.dynamic_textures.iter().enumerate() {
            pass.set_bind_group(1, self.texture_bind(texture), &[]);
            let i = i as u32;
            pass.draw(0..4, i..i + 1);
        }
    }

    fn draw_lights(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded, range: Range<u32>) {
        let Some(buffer) = &up.lights else { return };
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(&self.light);
        pass.set_bind_group(0, &self.light_camera_group, &[]);
        pass.set_bind_group(2, &self.atlas_group, &[]);
        pass.set_bind_group(3, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for i in range {
            let texture = up
                .light_textures
                .get(i as usize)
                .copied()
                .unwrap_or(WHITE_TEXTURE);
            pass.set_bind_group(1, self.texture_bind(texture), &[]);
            pass.draw(0..4, i..i + 1);
        }
    }

    fn screen_pass(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        source: &wgpu::BindGroup,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, source, &[]);
        pass.set_bind_group(1, &self.post_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Records the world frame into `encoder`, ending with the composed image
    /// in `surface` (cleared first). `size` is the surface size.
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WorldFrame,
        surface: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        if self
            .uploaded
            .as_ref()
            .is_none_or(|u| u.generation != frame.scene.generation)
        {
            self.upload(gpu, &frame.scene);
        }
        self.ensure_targets(gpu, size);
        let camera = CameraUniform {
            position: frame.camera.position,
            zoom: frame.camera.zoom,
            scale: 1.0,
            target: [size.0 as f32, size.1 as f32],
            pad: [0.0; 2],
        };
        gpu.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
        gpu.queue
            .write_buffer(&self.light_camera_buffer, 0, bytemuck::bytes_of(&camera));
        let indoor = if frame.camera.zoom > 0.6 { 1.0 } else { 0.0 };
        gpu.queue.write_buffer(
            &self.water_buffer,
            0,
            bytemuck::bytes_of(&Vec4Uniform([indoor, 0.0, 0.0, 0.0])),
        );
        let aberration = post_aberration(frame.chromatic_aberration, &frame.screen);
        self.screen_fx.prepare(gpu, &frame.screen, aberration);
        gpu.queue.write_buffer(
            &self.post_buffer,
            0,
            bytemuck::bytes_of(&Vec4Uniform(aberration)),
        );
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.water_group.is_none())
        {
            let group = self.targets.as_ref().map(|t| self.water_group(gpu, t));
            if let Some(t) = &mut self.targets {
                t.water_group = group;
            }
        }
        // Water columns of this frame's hull water.
        if !frame.hull_water.is_empty() {
            let columns: Vec<WaterColumn> = frame
                .scene
                .hulls
                .iter()
                .enumerate()
                .flat_map(|(i, h)| match frame.hull_water.get(i) {
                    Some(w) if w.surface.is_finite() => water_columns(h.rect, w.surface, &w.waves),
                    _ => water_columns(h.rect, h.surface, &[]),
                })
                .collect();
            if let Some(up) = &mut self.uploaded {
                if columns.len() > up.hull_capacity {
                    up.hull_capacity = columns.len().next_power_of_two();
                    up.hulls = column_buffer(gpu, up.hull_capacity);
                }
                gpu.queue
                    .write_buffer(&up.hulls, 0, bytemuck::cast_slice(&columns));
                up.hull_count = columns.len() as u32;
            }
        }
        // Grow the body buffer when more bodies move than fit.
        if let Some(up) = &self.uploaded
            && frame.bodies.len() > up.body_capacity
        {
            let capacity = frame.bodies.len().next_power_of_two();
            let bodies = body_buffer(gpu, capacity);
            let group = self.storage_group(gpu, &up.brightness, &bodies);
            if let Some(up) = &mut self.uploaded {
                up.bodies = bodies;
                up.brightness_group = group;
                up.body_capacity = capacity;
            }
        }
        self.update_door_shadows(gpu, encoder, frame);
        self.update_dynamic_lights(gpu, encoder, frame);
        self.particles.upload(gpu, &frame.particles);
        self.characters.prepare(gpu, &frame.characters);
        let (Some(up), Some(t)) = (&self.uploaded, &self.targets) else {
            return;
        };
        if !frame.bodies.is_empty() {
            gpu.queue
                .write_buffer(&up.bodies, 0, bytemuck::cast_slice(&frame.bodies));
        }
        if !frame.wall_damage.is_empty() && !up.scene.wall_sections.is_empty() {
            let n = frame.wall_damage.len().min(up.scene.wall_sections.len());
            gpu.queue.write_buffer(
                &up.wall_damage,
                0,
                bytemuck::cast_slice(&frame.wall_damage[..n]),
            );
        }
        {
            // Per-frame lights read brightness 1 after the scene's lights.
            let mut values = frame.brightness.clone();
            values.resize(up.light_count, 1.0);
            values.resize(up.light_count + super::DYNAMIC_LIGHTS, 1.0);
            gpu.queue
                .write_buffer(&up.brightness, 0, bytemuck::cast_slice(&values));
        }
        let scene = &up.scene;
        // 2. Back structures → map.
        {
            let mut pass = begin(encoder, "back structures", &t.map.view, Some([0.0; 4]));
            self.draw_list(
                &mut pass,
                &up.lists[0],
                &self.sprite_alpha,
                &self.camera_group,
            );
        }
        // 3. Damageable walls.
        {
            let mut pass = begin(encoder, "walls", &t.damageable.view, Some([0.0; 4]));
            pass.set_bind_group(3, &up.wall_group, &[]);
            self.draw_list(
                &mut pass,
                &up.lists[2],
                &self.sprite_wall,
                &self.camera_group,
            );
        }
        // 4. Light map (§4.5).
        if frame.lighting {
            let mut pass = begin(encoder, "light map", &t.lightmap.view, Some(scene.ambient));
            self.draw_lights(&mut pass, up, up.behind.clone());
            // Additive water particles (§4.5 step 3, first additive group).
            self.draw_particles(
                &mut pass,
                6,
                &self.sprite_additive,
                &self.light_camera_group,
            );
            self.draw_list(
                &mut pass,
                &up.hull_fill,
                &self.sprite_replace,
                &self.light_camera_group,
            );
            self.screen_pass(&mut pass, &self.black_out, &t.damageable_group);
            self.draw_list(
                &mut pass,
                &up.lists[4],
                &self.sprite_additive,
                &self.light_camera_group,
            );
            // Character silhouettes (zoom > 0.5, `character-rendering.md`
            // §10.1); the frame has none otherwise.
            self.characters
                .draw_silhouettes(&mut pass, &self.light_camera_group);
            self.draw_lights(&mut pass, up, up.normal.clone());
            self.draw_dynamic_lights(&mut pass, up);
            // Additive air particles (last additive group, before the halo).
            self.draw_particles(
                &mut pass,
                7,
                &self.sprite_additive,
                &self.light_camera_group,
            );
        }
        // 1. LOS texture (§5.2).
        if let Some(view) = &frame.los {
            let data = [
                Vec4Uniform([view.eye[0], view.eye[1], 1.0, 0.0]),
                Vec4Uniform(view.color),
            ];
            gpu.queue
                .write_buffer(&self.los_buffer, 0, bytemuck::cast_slice(&data));
            let mut pass = begin(encoder, "los", &t.los.view, Some([1.0; 4]));
            if let Some((buffer, count)) = &up.los_segments {
                pass.set_pipeline(&self.los_shadow);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..4, 0..*count);
            }
            if let (Some((buffer, count)), Some(texture)) =
                (&up.los_ends, up.scene.penumbra_texture)
            {
                pass.set_pipeline(&self.los_penumbra);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_bind_group(1, self.texture_bind(texture), &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..3, 0..*count);
            }
        }
        // 5. Background, with the back structures on top.
        {
            let mut pass = begin(
                encoder,
                "background",
                &t.background.view,
                Some(scene.background),
            );
            // Water particles behind subs (`particles.md` §8.4).
            self.draw_particles(&mut pass, 0, &self.sprite_alpha, &self.camera_group);
            self.draw_particles(&mut pass, 1, &self.sprite_additive, &self.camera_group);
            self.screen_pass(&mut pass, &self.copy_alpha, &t.map_group);
        }
        // 6. Main scene below water.
        {
            let mut pass = begin(encoder, "scene", &t.map.view, Some([0.0; 4]));
            self.screen_pass(&mut pass, &self.copy_replace, &t.background_group);
            // Characters: the sorted batch interleaved by depth, then the
            // deferred batch (`character-rendering.md` §3).
            self.draw_back_with_characters(&mut pass, up, frame);
            self.characters.draw_deferred(&mut pass, &self.camera_group);
        }
        // 7. Copy for the water shader.
        encoder.copy_texture_to_texture(
            t.map.texture.as_image_copy(),
            t.water_copy.texture.as_image_copy(),
            wgpu::Extent3d {
                width: t.map.width,
                height: t.map.height,
                depth_or_array_layers: 1,
            },
        );
        // 7 (cont.). Alpha water particles in hulls into the water copy.
        if !self.particles.runs[2].is_empty() {
            let mut pass = begin(encoder, "water particles", &t.water_copy.view, None);
            self.draw_particles(&mut pass, 2, &self.sprite_alpha, &self.camera_group);
        }
        // 8. Air particles into the scene (seen only through the air pass).
        if !self.particles.runs[3].is_empty() || !self.particles.runs[4].is_empty() {
            let mut pass = begin(encoder, "air particles", &t.map.view, None);
            self.draw_particles(&mut pass, 3, &self.sprite_alpha, &self.camera_group);
            self.draw_particles(&mut pass, 4, &self.sprite_additive, &self.camera_group);
        }
        // 9–13. Water and air, walls, front entities, lighting.
        {
            let mut pass = begin(encoder, "final", &t.final_.view, Some([0.0, 0.0, 0.0, 1.0]));
            if let Some(water) = &t.water_group {
                pass.set_pipeline(&self.water_full);
                pass.set_bind_group(0, &self.water_uniform_group, &[]);
                pass.set_bind_group(1, water, &[]);
                pass.draw(0..3, 0..1);
                if up.hull_count > 0 {
                    pass.set_pipeline(&self.water_hull);
                    pass.set_vertex_buffer(0, up.hulls.slice(..));
                    pass.draw(0..4, 0..up.hull_count);
                }
            }
            self.screen_pass(&mut pass, &self.copy_alpha, &t.damageable_group);
            self.draw_list(
                &mut pass,
                &up.lists[3],
                &self.sprite_alpha,
                &self.camera_group,
            );
            // 12. Additive water particles in hulls.
            self.draw_particles(&mut pass, 5, &self.sprite_additive, &self.camera_group);
            if frame.lighting {
                self.screen_pass(&mut pass, &self.multiply, &t.lightmap_group);
            }
            // 15. LOS overlay.
            if frame.los.is_some() {
                pass.set_pipeline(&self.los_overlay);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_bind_group(1, &t.los_group, &[]);
                pass.draw(0..3, 0..1);
            }
            // 16. Grain (controlled character only; zero otherwise).
            self.screen_fx.draw_grain(&mut pass);
        }
        // 17. Post-process into the surface: blur / aberration /
        // distortion combined, aberration alone, or a plain copy.
        {
            let mut pass = begin(encoder, "post", surface, Some([0.0, 0.0, 0.0, 1.0]));
            if !self.screen_fx.draw_post(&mut pass, &t.final_group) {
                let pipeline = if aberration[..3].iter().any(|&k| k != 0.0) {
                    &self.aberration
                } else {
                    &self.copy_surface
                };
                self.screen_pass(&mut pass, pipeline, &t.final_group);
            }
            // 19 (health HUD part): affliction overlays, then the damage
            // overlay (`character-hud.md` §8.2–§8.3), before the GUI.
            self.screen_fx.draw_overlays(&mut pass);
        }
    }
}

/// Radial strength per channel of the post-process (`world-rendering.md`
/// §7): with the aberration setting on, the base strengths plus the
/// controlled character's afflictions and radial distortion; zero
/// otherwise.
fn post_aberration(setting: bool, fx: &super::ScreenEffects) -> [f32; 4] {
    if !setting {
        return [0.0; 4];
    }
    // Matches original behaviour: base (−0.02, −0.01, 0), afflictions add
    // (−0.03, −0.015, 0) × strength, radial distortion −strength on all.
    let a = fx.chromatic_aberration;
    let r = fx.radial_distort;
    [-0.02 - 0.03 * a - r, -0.01 - 0.015 * a - r, -r, 0.0]
}

/// LOS segments (doors cut to their closed part) and their penumbra ends.
fn los_lists(scene: &WorldScene, door_open: &[f32]) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let mut doors: Vec<Option<(usize, &super::DoorShadow)>> = vec![None; scene.los_segments.len()];
    for (i, d) in scene.door_shadows.iter().enumerate() {
        if let Some(slot) = d.los.and_then(|s| doors.get_mut(s as usize)) {
            *slot = Some((i, d));
        }
    }
    let segments: Vec<[f32; 4]> = scene
        .los_segments
        .iter()
        .zip(&doors)
        .flat_map(|(&s, door)| match door {
            Some((i, d)) => d.los_segments(s, door_open.get(*i).copied().unwrap_or(d.open)),
            None => vec![s],
        })
        .collect();
    let ends = segments
        .iter()
        .flat_map(|s| [[s[0], s[1], s[2], s[3]], [s[2], s[3], s[0], s[1]]])
        .collect();
    (segments, ends)
}

type LosBuffer = Option<(wgpu::Buffer, u32)>;

/// Uploads the LOS segment and penumbra end buffers.
fn los_buffers(gpu: &GpuContext, scene: &WorldScene, door_open: &[f32]) -> (LosBuffer, LosBuffer) {
    let (segments, ends) = los_lists(scene, door_open);
    let upload = |label: &str, data: &[[f32; 4]]| {
        (!data.is_empty()).then(|| {
            (
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytemuck::cast_slice(data),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                data.len() as u32,
            )
        })
    };
    (upload("los segments", &segments), upload("los ends", &ends))
}

/// Static occluders plus the closed parts of the doors at these open amounts.
fn shadow_occluders(scene: &WorldScene, door_open: &[f32]) -> Vec<super::Occluder> {
    let mut out = scene.occluders.clone();
    out.extend(
        scene
            .door_shadows
            .iter()
            .zip(door_open)
            .flat_map(|(d, &open)| d.occluders(open)),
    );
    out
}

/// True when a door moved enough to rebuild shadows (`world-rendering.md`
/// §4.7: more than 5 units of its extent, or reaching fully open/closed).
fn door_moved(d: &super::DoorShadow, applied: f32, open: f32) -> bool {
    if open == applied {
        return false;
    }
    let extent = if d.horizontal { d.rect[2] } else { d.rect[3] };
    (open - applied).abs() * extent > 5.0 || open <= 0.0 || open >= 1.0
}

fn column_buffer(gpu: &GpuContext, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("water columns"),
        size: (capacity.max(1) * size_of::<WaterColumn>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn body_buffer(gpu: &GpuContext, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("moving bodies"),
        size: (capacity.max(1) * size_of::<super::BodyTransform>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Light-facing edges of occluders near a light, as extrusion instances
/// (ADR 0010).
fn push_edges(
    out: &mut Vec<EdgeInstance>,
    light: [f32; 2],
    range: f32,
    occluders: &[super::Occluder],
    tile: [f32; 4],
) {
    for o in occluders {
        let (min, max) = o
            .corners
            .iter()
            .fold(([f32::MAX; 2], [f32::MIN; 2]), |(mn, mx), c| {
                (
                    [mn[0].min(c[0]), mn[1].min(c[1])],
                    [mx[0].max(c[0]), mx[1].max(c[1])],
                )
            });
        if max[0] < light[0] - range
            || min[0] > light[0] + range
            || max[1] < light[1] - range
            || min[1] > light[1] + range
        {
            continue;
        }
        // A light inside an occluder would be fully shadowed; skip it.
        if light[0] > min[0] && light[0] < max[0] && light[1] > min[1] && light[1] < max[1] {
            continue;
        }
        let centre = [
            o.corners.iter().map(|c| c[0]).sum::<f32>() / 4.0,
            o.corners.iter().map(|c| c[1]).sum::<f32>() / 4.0,
        ];
        for i in 0..4 {
            let a = o.corners[i];
            let b = o.corners[(i + 1) % 4];
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let mut n = [-(b[1] - a[1]), b[0] - a[0]];
            if n[0] * (mid[0] - centre[0]) + n[1] * (mid[1] - centre[1]) < 0.0 {
                n = [-n[0], -n[1]];
            }
            if n[0] * (light[0] - mid[0]) + n[1] * (light[1] - mid[1]) <= 0.0 {
                continue;
            }
            out.push(EdgeInstance {
                light: [light[0], light[1], range],
                pad: 0.0,
                edge: [a[0], a[1], b[0], b[1]],
                tile,
            });
        }
    }
}

#[cfg(test)]
mod door_shadow_tests {
    use super::*;

    #[test]
    fn aberration_adds_afflictions_and_radial_distortion() {
        let mut fx = super::super::ScreenEffects::default();
        assert_eq!(post_aberration(true, &fx), [-0.02, -0.01, 0.0, 0.0]);
        fx.chromatic_aberration = 2.0;
        fx.radial_distort = 0.5;
        let k = post_aberration(true, &fx);
        assert!(
            (k[0] + 0.58).abs() < 1e-6 && (k[1] + 0.54).abs() < 1e-6,
            "{k:?}"
        );
        assert_eq!(k[2], -0.5);
        assert_eq!(post_aberration(false, &fx), [0.0; 4], "setting off");
    }

    #[test]
    fn doors_rebuild_after_five_units_or_at_the_ends() {
        let d = super::super::DoorShadow {
            rect: [0.0, 0.0, 24.0, 208.0],
            horizontal: false,
            open: 0.0,
            los: None,
            leaf: 208.0,
            window: None,
        };
        assert!(!door_moved(&d, 0.0, 0.0));
        assert!(!door_moved(&d, 0.0, 0.02), "4.16 units");
        assert!(door_moved(&d, 0.0, 0.03), "6.24 units");
        assert!(door_moved(&d, 0.99, 1.0), "fully open");
        assert!(door_moved(&d, 0.01, 0.0), "fully closed");
    }
}
