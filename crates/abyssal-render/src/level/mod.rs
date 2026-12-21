// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing a generated level's walls: the batch meshes (solid fill, inner
//! textured wall, wall edge) and the extra walls (ice chunks, spires, the
//! sea floor wall), each with the biome's or the cave's wall textures, into
//! the background target after the biome background (`world-rendering.md`
//! §3.2 step 5, §3.4: level walls are part of the background, so they stay
//! visible in LOS-hidden areas and are lit by the light map).
//!
//! Mesh data: `docs/specs/level-generation.md` §19 (built by
//! `abyssal-world`; the client converts it into a [`LevelScene`]). The
//! level renderer of the original is not specified in detail yet
//! (`world-rendering.md` §3.4 "details belong to a level-rendering spec"):
//! draw order and blending here are Abyssal's choice, listed in
//! `level-generation.md` §33.
//!
//! The pass owns its textures (loaded through the renderer's
//! [`crate::TextureLoader`] on first use), its pipeline and its sampler
//! (linear, repeating), so it does not touch the scene texture slots.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use crate::{GpuContext, Texture, TextureLoader};

const LEVEL_SHADER: &str = include_str!("../../shaders/level.wgsl");
/// Format of the background target the pass draws into.
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One mesh vertex: position (world, or body-local for body meshes),
/// texture coordinates, straight-alpha colour 0–1.
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct LevelVertex {
    /// Position (display units, Y up).
    pub position: [f32; 2],
    /// Texture coordinates (repeating).
    pub uv: [f32; 2],
    /// Colour, straight alpha.
    pub color: [f32; 4],
}

/// A triangle list with one texture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelMesh {
    /// Index into [`LevelScene::textures`]; `None` = solid white (the
    /// vertex colour alone).
    pub texture: Option<u32>,
    /// Vertices, three per triangle.
    pub vertices: Vec<LevelVertex>,
    /// The body this mesh moves with (index into [`LevelFrame::bodies`]);
    /// `None` = static, vertices in world space.
    pub body: Option<u32>,
}

/// Everything static about the drawn level.
#[derive(Debug, Clone, Default)]
pub struct LevelScene {
    /// Changes when the level changes (re-upload).
    pub generation: u64,
    /// Texture files referenced by index.
    pub textures: Vec<Arc<Path>>,
    /// Meshes in drawing order.
    pub meshes: Vec<LevelMesh>,
}

/// Where a moving wall's body is this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LevelBody {
    /// Body origin (world, display units).
    pub position: [f32; 2],
    /// Body angle (radians, counter-clockwise, Y up).
    pub angle: f32,
    /// Drawn (a destroyed wall is not).
    pub visible: bool,
}

/// What the level pass draws this frame.
#[derive(Debug, Clone)]
pub struct LevelFrame {
    /// The static level.
    pub scene: Arc<LevelScene>,
    /// Added to every world position (the view's frame shift).
    pub offset: [f32; 2],
    /// Body transforms of the body meshes.
    pub bodies: Vec<LevelBody>,
    /// The level ambient light this frame (`world-rendering.md` §3.4),
    /// replacing the scene's ambient in the light map; `None` = the
    /// scene's.
    pub ambient: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LevelCamera {
    position: [f32; 2],
    zoom: f32,
    pad0: f32,
    viewport: [f32; 2],
    offset: [f32; 2],
}

/// A run of vertices drawn with one texture.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    texture: Option<u32>,
    range: Range<u32>,
}

/// Static and moving meshes as uploaded.
#[derive(Debug)]
struct Uploaded {
    generation: u64,
    scene: Arc<LevelScene>,
    statics: Option<wgpu::Buffer>,
    static_runs: Vec<Run>,
    /// Indices of the body meshes, in drawing order.
    moving: Vec<usize>,
    dynamic: Option<wgpu::Buffer>,
    dynamic_capacity: usize,
    dynamic_runs: Vec<Run>,
    /// Scratch for the per-frame transform.
    scratch: Vec<LevelVertex>,
}

/// The level wall pass (`world-rendering.md` §3.2 step 5).
#[derive(Debug)]
pub struct LevelPass {
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    camera: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    white: wgpu::BindGroup,
    _white_texture: Texture,
    /// Loaded textures by file (a failed load is remembered as `None`).
    textures: HashMap<Arc<Path>, Option<(Texture, wgpu::BindGroup)>>,
    uploaded: Option<Uploaded>,
    active: bool,
}

/// Consecutive meshes with the same texture become one run.
fn runs<'a>(meshes: impl Iterator<Item = &'a LevelMesh>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut at = 0u32;
    for m in meshes {
        let n = m.vertices.len() as u32;
        if n == 0 {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.texture == m.texture && last.range.end == at => {
                last.range.end = at + n;
            }
            _ => out.push(Run {
                texture: m.texture,
                range: at..at + n,
            }),
        }
        at += n;
    }
    out
}

/// A body-local vertex moved by its body: rotated counter-clockwise by the
/// angle, then translated.
fn transformed(v: &LevelVertex, body: &LevelBody) -> LevelVertex {
    let (s, c) = body.angle.sin_cos();
    let [x, y] = v.position;
    LevelVertex {
        position: [
            body.position[0] + x * c - y * s,
            body.position[1] + x * s + y * c,
        ],
        ..*v
    }
}

impl LevelPass {
    /// The pipeline for the background target.
    pub fn new(gpu: &GpuContext) -> Self {
        let device = &gpu.device;
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("level camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("level texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("level camera"),
            size: size_of::<LevelCamera>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("level camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("level wrap"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let white_texture = Texture::from_rgba(gpu, 1, 1, &[255; 4], "level white");
        let white = Self::bind(gpu, &texture_layout, &sampler, &white_texture);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("level shader"),
            source: wgpu::ShaderSource::Wgsl(LEVEL_SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("level walls"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let attributes = [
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
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 2,
            },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("level walls"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<LevelVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TARGET,
                    // Non-premultiplied alpha, like the sprite batches.
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            texture_layout,
            sampler,
            camera,
            camera_group,
            white,
            _white_texture: white_texture,
            textures: HashMap::new(),
            uploaded: None,
            active: false,
        }
    }

    fn bind(
        gpu: &GpuContext,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        texture: &Texture,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("level texture"),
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
    }

    fn vertex_buffer(gpu: &GpuContext, label: &str, count: usize) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (count.max(1) * size_of::<LevelVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn upload(&mut self, gpu: &GpuContext, scene: &Arc<LevelScene>, loader: &TextureLoader) {
        let statics: Vec<&LevelMesh> = scene.meshes.iter().filter(|m| m.body.is_none()).collect();
        let vertices: Vec<LevelVertex> = statics
            .iter()
            .flat_map(|m| m.vertices.iter().copied())
            .collect();
        let buffer = (!vertices.is_empty()).then(|| {
            let b = Self::vertex_buffer(gpu, "level walls", vertices.len());
            gpu.queue
                .write_buffer(&b, 0, bytemuck::cast_slice(&vertices));
            b
        });
        let moving: Vec<usize> = (0..scene.meshes.len())
            .filter(|&i| scene.meshes[i].body.is_some())
            .collect();
        // Textures on first use of the level (a few per biome and cave).
        for path in &scene.textures {
            if self.textures.contains_key(path) {
                continue;
            }
            let loaded = match loader.load(gpu, path) {
                Ok(t) => {
                    let group = Self::bind(gpu, &self.texture_layout, &self.sampler, &t);
                    Some((t, group))
                }
                Err(e) => {
                    tracing::warn!("level texture {}: {e}", path.display());
                    None
                }
            };
            self.textures.insert(Arc::clone(path), loaded);
        }
        self.uploaded = Some(Uploaded {
            generation: scene.generation,
            scene: Arc::clone(scene),
            statics: buffer,
            static_runs: runs(statics.into_iter()),
            moving,
            dynamic: None,
            dynamic_capacity: 0,
            dynamic_runs: Vec::new(),
            scratch: Vec::new(),
        });
    }

    /// Uploads this frame's level (`None`: nothing is drawn).
    pub fn prepare(
        &mut self,
        gpu: &GpuContext,
        frame: Option<&LevelFrame>,
        camera: &crate::world::Camera,
        size: (u32, u32),
        loader: &TextureLoader,
    ) {
        self.active = false;
        let Some(frame) = frame else {
            return;
        };
        if self
            .uploaded
            .as_ref()
            // A new level object always re-uploads: every round's level
            // scene has generation 1 and the renderer outlives rounds.
            .is_none_or(|u| {
                u.generation != frame.scene.generation || !Arc::ptr_eq(&u.scene, &frame.scene)
            })
        {
            self.upload(gpu, &frame.scene, loader);
        }
        let uniform = LevelCamera {
            position: camera.position,
            zoom: camera.zoom,
            pad0: 0.0,
            viewport: [size.0 as f32, size.1 as f32],
            offset: frame.offset,
        };
        gpu.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&uniform));
        let Some(up) = &mut self.uploaded else {
            return;
        };
        // Moving walls: transformed on the CPU (a few hundred vertices).
        up.scratch.clear();
        let mut visible: Vec<&LevelMesh> = Vec::with_capacity(up.moving.len());
        for &i in &up.moving {
            let mesh = &up.scene.meshes[i];
            let Some(body) = mesh
                .body
                .and_then(|b| frame.bodies.get(b as usize))
                .filter(|b| b.visible)
            else {
                continue;
            };
            up.scratch
                .extend(mesh.vertices.iter().map(|v| transformed(v, body)));
            visible.push(mesh);
        }
        up.dynamic_runs = runs(visible.into_iter());
        if !up.scratch.is_empty() {
            if up.scratch.len() > up.dynamic_capacity || up.dynamic.is_none() {
                up.dynamic_capacity = up.scratch.len().next_power_of_two();
                up.dynamic = Some(Self::vertex_buffer(
                    gpu,
                    "level moving walls",
                    up.dynamic_capacity,
                ));
            }
            if let Some(b) = &up.dynamic {
                gpu.queue
                    .write_buffer(b, 0, bytemuck::cast_slice(&up.scratch));
            }
        }
        self.active = true;
    }

    fn group(&self, scene: &LevelScene, texture: Option<u32>) -> Option<&wgpu::BindGroup> {
        match texture {
            None => Some(&self.white),
            Some(t) => {
                let path = scene.textures.get(t as usize)?;
                self.textures
                    .get(path)
                    .and_then(|l| l.as_ref())
                    .map(|(_, g)| g)
            }
        }
    }

    /// Draws the prepared level into the open background pass.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(up) = self.uploaded.as_ref().filter(|_| self.active) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_group, &[]);
        for (buffer, list) in [
            (&up.statics, &up.static_runs),
            (&up.dynamic, &up.dynamic_runs),
        ] {
            let Some(buffer) = buffer else {
                continue;
            };
            if list.is_empty() {
                continue;
            }
            pass.set_vertex_buffer(0, buffer.slice(..));
            for run in list {
                // A texture that failed to load leaves its meshes out.
                let Some(group) = self.group(&up.scene, run.texture) else {
                    continue;
                };
                pass.set_bind_group(1, group, &[]);
                pass.draw(run.range.clone(), 0..1);
            }
        }
    }

    /// GPU memory of the level textures.
    pub fn texture_memory(&self) -> crate::TextureMemory {
        let mut m = crate::TextureMemory::default();
        for (t, _) in self.textures.values().flatten() {
            m.add(t);
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(texture: Option<u32>, n: usize) -> LevelMesh {
        LevelMesh {
            texture,
            vertices: vec![LevelVertex::default(); n],
            body: None,
        }
    }

    #[test]
    fn consecutive_meshes_with_one_texture_share_a_run() {
        let meshes = [
            mesh(None, 3),
            mesh(Some(0), 6),
            mesh(Some(0), 3),
            mesh(Some(1), 0),
            mesh(Some(1), 3),
            mesh(Some(0), 3),
        ];
        let r = runs(meshes.iter());
        assert_eq!(
            r,
            vec![
                Run {
                    texture: None,
                    range: 0..3
                },
                Run {
                    texture: Some(0),
                    range: 3..12
                },
                Run {
                    texture: Some(1),
                    range: 12..15
                },
                Run {
                    texture: Some(0),
                    range: 15..18
                },
            ]
        );
    }

    #[test]
    fn body_vertices_rotate_counter_clockwise_then_move() {
        let v = LevelVertex {
            position: [10.0, 0.0],
            ..LevelVertex::default()
        };
        let body = LevelBody {
            position: [100.0, 50.0],
            angle: std::f32::consts::FRAC_PI_2,
            visible: true,
        };
        let t = transformed(&v, &body);
        assert!((t.position[0] - 100.0).abs() < 1e-4);
        assert!((t.position[1] - 60.0).abs() < 1e-4);
    }
}
