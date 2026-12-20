// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU side of the world: targets, pipelines and the pass order of
//! `docs/specs/world-rendering.md` §3.2 for a level-less view.

use std::ops::Range;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::{SceneSprite, WHITE_TEXTURE, WorldFrame, WorldScene, WorldSprite};
use crate::{GpuContext, Texture};

pub(crate) const WORLD_SHADER: &str = include_str!("../../shaders/world.wgsl");
pub(crate) const SCREEN_SHADER: &str = include_str!("../../shaders/screen.wgsl");
pub(crate) const WATER_SHADER: &str = include_str!("../../shaders/water.wgsl");
pub(crate) const LIGHT_SHADER: &str = include_str!("../../shaders/light.wgsl");
pub(crate) const LOS_SHADER: &str = include_str!("../../shaders/los.wgsl");

/// Format of the intermediate targets (8-bit like the original's).
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Shadow mask atlas size (must match `ATLAS` in light.wgsl).
const ATLAS: u32 = 4096;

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

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct HullInstance {
    rect: [f32; 4],
    surface: f32,
    pad: [f32; 3],
}

/// An uploaded sprite list: one buffer, one draw per texture run.
#[derive(Debug)]
struct SpriteList {
    buffer: Option<wgpu::Buffer>,
    runs: Vec<(u32, Range<u32>)>,
}

impl SpriteList {
    fn upload(gpu: &GpuContext, label: &str, sprites: &[SceneSprite]) -> Self {
        let mut runs: Vec<(u32, Range<u32>)> = Vec::new();
        for (i, s) in sprites.iter().enumerate() {
            let i = i as u32;
            match runs.last_mut() {
                Some((t, r)) if *t == s.texture => r.end = i + 1,
                _ => runs.push((s.texture, i..i + 1)),
            }
        }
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
    hulls: Option<(wgpu::Buffer, u32)>,
    /// Background lights, then the others (ranges into one buffer).
    lights: Option<wgpu::Buffer>,
    behind: Range<u32>,
    normal: Range<u32>,
    /// Light texture per instance (for bind groups).
    light_textures: Vec<u32>,
    /// LOS segments.
    los_segments: Option<(wgpu::Buffer, u32)>,
    /// Segment ends for the penumbra wedges: end, other end.
    los_ends: Option<(wgpu::Buffer, u32)>,
    /// Brightness per light (storage) and its bind group.
    brightness: wgpu::Buffer,
    brightness_group: wgpu::BindGroup,
    light_count: usize,
    /// Moving body transforms (storage) and how many fit.
    bodies: wgpu::Buffer,
    body_capacity: usize,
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
    white: (Texture, wgpu::BindGroup),
    textures: Vec<Option<(Texture, wgpu::BindGroup)>>,
    atlas: Texture,
    atlas_group: wgpu::BindGroup,
    uploaded: Option<Uploaded>,
    targets: Option<Targets>,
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
            array_stride: size_of::<HullInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 16,
                    shader_location: 1,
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
        Self {
            texture_layout,
            storage_layout,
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
            white: (white_texture, white_group),
            textures: Vec::new(),
            atlas,
            atlas_group,
            uploaded: None,
            targets: None,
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
        let hull_data: Vec<HullInstance> = scene
            .hulls
            .iter()
            .map(|h| HullInstance {
                rect: h.rect,
                surface: h.surface,
                pad: [0.0; 3],
            })
            .collect();
        let hulls = (!hull_data.is_empty()).then(|| {
            (
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("hulls"),
                        contents: bytemuck::cast_slice(&hull_data),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                hull_data.len() as u32,
            )
        });

        // Shadow mask tiles for shadow-casting lights.
        let shadowed: Vec<usize> = scene
            .lights
            .iter()
            .enumerate()
            .filter(|(_, l)| l.cast_shadows && !l.behind_subs)
            .map(|(i, _)| i)
            .collect();
        let per_row = match shadowed.len() {
            0..=64 => 8,
            65..=256 => 16,
            _ => 32,
        };
        let mut tiles: Vec<Option<usize>> = vec![None; scene.lights.len()];
        for (slot, &light) in shadowed.iter().take(per_row * per_row).enumerate() {
            tiles[light] = Some(slot);
        }
        let mut instances = Vec::new();
        let mut light_textures = Vec::new();
        let mut order: Vec<usize> = (0..scene.lights.len())
            .filter(|&i| scene.lights[i].behind_subs)
            .collect();
        let behind = 0..order.len() as u32;
        order.extend((0..scene.lights.len()).filter(|&i| !scene.lights[i].behind_subs));
        let normal = behind.end..order.len() as u32;
        let mut edges = Vec::new();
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
                push_edges(&mut edges, l.position, l.range, &scene.occluders, clip);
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
        let los_segments = (!scene.los_segments.is_empty()).then(|| {
            (
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("los segments"),
                        contents: bytemuck::cast_slice(&scene.los_segments),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                scene.los_segments.len() as u32,
            )
        });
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
        let ends: Vec<[f32; 4]> = scene
            .los_segments
            .iter()
            .flat_map(|s| [[s[0], s[1], s[2], s[3]], [s[2], s[3], s[0], s[1]]])
            .collect();
        let los_ends = (!ends.is_empty()).then(|| {
            (
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("los ends"),
                        contents: bytemuck::cast_slice(&ends),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                ends.len() as u32,
            )
        });
        let brightness = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("light brightness"),
                contents: bytemuck::cast_slice(&vec![1.0_f32; scene.lights.len().max(1)]),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
        let bodies = body_buffer(gpu, 16);
        let brightness_group = self.storage_group(gpu, &brightness, &bodies);
        self.uploaded = Some(Uploaded {
            brightness,
            brightness_group,
            bodies,
            body_capacity: 16,
            light_count: scene.lights.len(),
            generation: scene.generation,
            scene: Arc::clone(scene),
            lists,
            hull_fill,
            hulls,
            lights,
            behind,
            normal,
            light_textures,
            los_segments,
            los_ends,
        });
        if let Some(t) = &mut self.targets {
            t.water_group = None;
        }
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
        let Some(buffer) = &list.buffer else { return };
        let Some(up) = &self.uploaded else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(2, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (texture, range) in &list.runs {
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
        let aberration = if frame.chromatic_aberration {
            [-0.02, -0.01, 0.0, 0.0]
        } else {
            [0.0; 4]
        };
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
        let (Some(up), Some(t)) = (&self.uploaded, &self.targets) else {
            return;
        };
        if !frame.bodies.is_empty() {
            gpu.queue
                .write_buffer(&up.bodies, 0, bytemuck::cast_slice(&frame.bodies));
        }
        if up.light_count > 0 {
            let mut values = frame.brightness.clone();
            values.resize(up.light_count, 1.0);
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
            self.draw_list(
                &mut pass,
                &up.lists[2],
                &self.sprite_alpha,
                &self.camera_group,
            );
        }
        // 4. Light map (§4.5).
        if frame.lighting {
            let mut pass = begin(encoder, "light map", &t.lightmap.view, Some(scene.ambient));
            self.draw_lights(&mut pass, up, up.behind.clone());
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
            self.draw_lights(&mut pass, up, up.normal.clone());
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
            self.screen_pass(&mut pass, &self.copy_alpha, &t.map_group);
        }
        // 6. Main scene below water.
        {
            let mut pass = begin(encoder, "scene", &t.map.view, Some([0.0; 4]));
            self.screen_pass(&mut pass, &self.copy_replace, &t.background_group);
            self.draw_list(
                &mut pass,
                &up.lists[1],
                &self.sprite_alpha,
                &self.camera_group,
            );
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
        // 9–13. Water and air, walls, front entities, lighting.
        {
            let mut pass = begin(encoder, "final", &t.final_.view, Some([0.0, 0.0, 0.0, 1.0]));
            if let Some(water) = &t.water_group {
                pass.set_pipeline(&self.water_full);
                pass.set_bind_group(0, &self.water_uniform_group, &[]);
                pass.set_bind_group(1, water, &[]);
                pass.draw(0..3, 0..1);
                if let Some((buffer, count)) = &up.hulls {
                    pass.set_pipeline(&self.water_hull);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, 0..*count);
                }
            }
            self.screen_pass(&mut pass, &self.copy_alpha, &t.damageable_group);
            self.draw_list(
                &mut pass,
                &up.lists[3],
                &self.sprite_alpha,
                &self.camera_group,
            );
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
        }
        // 17. Post-process into the surface.
        {
            let mut pass = begin(encoder, "post", surface, Some([0.0, 0.0, 0.0, 1.0]));
            let pipeline = if frame.chromatic_aberration {
                &self.aberration
            } else {
                &self.copy_surface
            };
            self.screen_pass(&mut pass, pipeline, &t.final_group);
        }
    }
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
