// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing a generated level's walls: the static wall batches, the extra
//! walls (ice chunks, spires, the sea floor) that move, take damage and
//! fade, and the barrier strips above and below the level.
//!
//! Rules: `docs/specs/level-rendering.md` §7 (walls), §8 (barriers); mesh
//! data: `docs/specs/level-generation.md` §19, built by `abyssal-world`
//! and converted by the client into a [`LevelScene`]. The walls go into the
//! background target after the backdrop, the back level objects and the
//! water particles; the barriers go over the lit image (§4.2, §4.6).
//!
//! The pass owns its textures (loaded through the renderer's
//! [`crate::TextureLoader`] on first use), its pipeline and its sampler
//! (linear, repeating), so it does not touch the scene texture slots. All
//! wall vertices are uploaded once; each draw reads its transform and
//! colour factor of the frame from a storage buffer by its instance index.

mod barriers;
mod scene;

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::world::cover::Cover;
use crate::{GpuContext, Texture, TextureLoader};

pub use scene::{
    DRAW_EXTRA_WALLS_WITHOUT_STATIC, ExtraWallMesh, LevelBarriers, LevelDraw, LevelMaterial,
    LevelScene, LevelVertex, StaticBatch, WallTextures,
};

const LEVEL_SHADER: &str = include_str!("../../shaders/level.wgsl");
/// Format of the targets the pass draws into (background and final image).
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Alpha of the damage overlay at (almost) no damage (§7.4).
const OVERLAY_MIN_ALPHA: f32 = 0.2;

/// An extra wall this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LevelWall {
    /// Body origin (world, display units).
    pub position: [f32; 2],
    /// Body angle (radians, counter-clockwise, Y up).
    pub angle: f32,
    /// Drawn (a destroyed wall is not).
    pub visible: bool,
    /// Alpha (1 except in the last second of a fade-out).
    pub alpha: f32,
    /// Damage ÷ maximum health, 0–1.
    pub damage: f32,
}

/// What the level pass draws this frame.
#[derive(Debug, Clone)]
pub struct LevelFrame {
    /// The static level.
    pub scene: Arc<LevelScene>,
    /// Added to every world position (the view's frame shift).
    pub offset: [f32; 2],
    /// The extra walls, by [`LevelDraw::wall`].
    pub walls: Vec<LevelWall>,
    /// The pieces of broken walls ([`LevelScene::pieces`]) and their places.
    pub pieces: Option<(Arc<LevelScene>, Vec<LevelWall>)>,
    /// This frame's ambient light (§4.1): the tint of the barrier strips.
    pub ambient: [f32; 4],
    /// The ambient light the light map starts from: the previous frame's
    /// (§4.1), replacing the scene's.
    pub light_ambient: [f32; 4],
    /// The level's chromatic aberration strength, 0–100 (§11.1).
    pub aberration: f32,
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LevelCamera {
    position: [f32; 2],
    zoom: f32,
    rotation: f32,
    viewport: [f32; 2],
    pad: [f32; 2],
}

/// Transform and colour factor of one draw.
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct DrawParams {
    /// Added after the turn (world units).
    offset: [f32; 2],
    /// Cosine and sine of the angle.
    turn: [f32; 2],
    /// Multiplies texture × vertex colour.
    color: [f32; 4],
}

impl DrawParams {
    /// An unturned draw in the texture's own colours.
    fn plain(offset: [f32; 2]) -> Self {
        Self {
            offset,
            turn: [1.0, 0.0],
            color: [1.0; 4],
        }
    }
}

/// Parameters of a draw this frame; `None` = not drawn (§7.1, §7.4).
fn draw_params(draw: &LevelDraw, offset: [f32; 2], walls: &[LevelWall]) -> Option<DrawParams> {
    let k = draw.material.brightness();
    let Some(wall) = draw.wall else {
        return Some(DrawParams {
            color: [k, k, k, 1.0],
            ..DrawParams::plain(offset)
        });
    };
    let w = walls.get(wall as usize).filter(|w| w.visible)?;
    let alpha = if draw.material == LevelMaterial::Destroyed {
        if w.damage <= 0.0 {
            return None;
        }
        (OVERLAY_MIN_ALPHA + (1.0 - OVERLAY_MIN_ALPHA) * w.damage.min(1.0)) * w.alpha
    } else {
        w.alpha
    };
    if alpha <= 0.0 {
        return None;
    }
    let (s, c) = w.angle.sin_cos();
    // Matches original behaviour: the material colour is premultiplied by
    // the alpha while the blend is not, so a fading wall also darkens.
    let rgb = k * alpha;
    Some(DrawParams {
        offset: [w.position[0] + offset[0], w.position[1] + offset[1]],
        turn: [c, s],
        color: [rgb, rgb, rgb, alpha],
    })
}

/// The level as uploaded.
#[derive(Debug)]
struct Uploaded {
    scene: Arc<LevelScene>,
    generation: u64,
    vertices: Option<wgpu::Buffer>,
    /// Farthest vertex from the body origin, per draw (0 for static ones).
    radius: Vec<f32>,
    /// Parameters of every draw, then those of the barriers.
    params: wgpu::Buffer,
    params_group: wgpu::BindGroup,
    /// The draws of this frame (indices into the scene's).
    visible: Vec<u32>,
    barriers: Option<wgpu::Buffer>,
    /// Per barrier quad: textured.
    barrier_quads: Vec<bool>,
}

impl Uploaded {
    /// Writes this frame's transforms; `view`: centre and radius of what
    /// the camera sees.
    fn place(
        &mut self,
        gpu: &GpuContext,
        offset: [f32; 2],
        walls: &[LevelWall],
        (centre, radius): ([f32; 2], f32),
    ) {
        self.visible.clear();
        let mut params = Vec::with_capacity(self.scene.draws.len() + 1);
        for (i, draw) in self.scene.draws.iter().enumerate() {
            let p = draw_params(draw, offset, walls).filter(|p| {
                draw.wall.is_none()
                    || (p.offset[0] - centre[0]).hypot(p.offset[1] - centre[1])
                        <= radius + self.radius[i]
            });
            if p.is_some() {
                self.visible.push(i as u32);
            }
            params.push(p.unwrap_or(DrawParams::plain([0.0; 2])));
        }
        params.push(DrawParams::plain(offset));
        gpu.queue
            .write_buffer(&self.params, 0, bytemuck::cast_slice(&params));
    }
}

/// Vertices the barrier buffer holds: four quads.
const BARRIER_VERTICES: usize = 24;

/// The level wall pass.
#[derive(Debug)]
pub struct LevelPass {
    pipeline: wgpu::RenderPipeline,
    /// The same, left out where the submarine covers it.
    behind: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    params_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    camera: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    white: wgpu::BindGroup,
    _white_texture: Texture,
    /// Loaded textures by file (a failed load is remembered as `None`).
    textures: HashMap<Arc<Path>, Option<(Texture, wgpu::BindGroup)>>,
    uploaded: Option<Uploaded>,
    /// The pieces of broken walls; rarely there.
    pieces: Option<Uploaded>,
    active: bool,
}

impl LevelPass {
    /// The pipeline for the background and final targets.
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
        let params_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("level draws"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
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
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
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
            bind_group_layouts: &[
                Some(&camera_layout),
                Some(&params_layout),
                // Changes most often: last.
                Some(&texture_layout),
            ],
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
        let make = |cover: Cover| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                depth_stencil: cover.state(),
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
            })
        };
        Self {
            pipeline: make(Cover::None),
            behind: make(Cover::Behind),
            texture_layout,
            params_layout,
            sampler,
            camera,
            camera_group,
            white,
            _white_texture: white_texture,
            textures: HashMap::default(),
            uploaded: None,
            pieces: None,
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

    /// Loads the level's textures (a few per biome and cave) on first use.
    fn load_textures(&mut self, gpu: &GpuContext, scene: &LevelScene, loader: &TextureLoader) {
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
    }

    fn upload(
        &mut self,
        gpu: &GpuContext,
        scene: &Arc<LevelScene>,
        loader: &TextureLoader,
    ) -> Uploaded {
        self.load_textures(gpu, scene, loader);
        let vertices = (!scene.vertices.is_empty()).then(|| {
            let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("level walls"),
                size: size_of_val(scene.vertices.as_slice()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            gpu.queue
                .write_buffer(&b, 0, bytemuck::cast_slice(&scene.vertices));
            b
        });
        let radius = scene
            .draws
            .iter()
            .map(|d| {
                if d.wall.is_none() {
                    return 0.0;
                }
                scene.vertices[d.range.start as usize..d.range.end as usize]
                    .iter()
                    .map(|v| v.position[0].hypot(v.position[1]))
                    .fold(0.0, f32::max)
            })
            .collect();
        let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("level draws"),
            size: ((scene.draws.len() + 1) * size_of::<DrawParams>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("level draws"),
            layout: &self.params_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        let barriers = scene.barriers.is_some().then(|| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("level barriers"),
                size: (BARRIER_VERTICES * size_of::<LevelVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Uploaded {
            scene: Arc::clone(scene),
            generation: scene.generation,
            vertices,
            radius,
            params,
            params_group,
            visible: Vec::new(),
            barriers,
            barrier_quads: Vec::new(),
        }
    }

    /// Uploads this frame's level (`None`: nothing is drawn). `lighting`:
    /// the light map is multiplied over the scene.
    pub fn prepare(
        &mut self,
        gpu: &GpuContext,
        frame: Option<&LevelFrame>,
        camera: &crate::world::Camera,
        lighting: bool,
        size: (u32, u32),
        loader: &TextureLoader,
    ) {
        self.active = false;
        let Some(frame) = frame else {
            return;
        };
        // A new level object always re-uploads: every round's level scene
        // has generation 1 and the renderer outlives rounds.
        let old = |u: &Option<Uploaded>, scene: &Arc<LevelScene>| {
            u.as_ref()
                .is_none_or(|u| u.generation != scene.generation || !Arc::ptr_eq(&u.scene, scene))
        };
        if old(&self.uploaded, &frame.scene) {
            // Another biome looks different: those of the last level can go.
            let pieces = frame.pieces.as_ref().map(|p| &p.0);
            self.textures.retain(|path, _| {
                let mut used = [Some(&frame.scene), pieces].into_iter().flatten();
                used.any(|s| s.textures.contains(path))
            });
            self.uploaded = Some(self.upload(gpu, &frame.scene, loader));
        }
        match &frame.pieces {
            Some((scene, _)) if old(&self.pieces, scene) => {
                self.pieces = Some(self.upload(gpu, scene, loader));
            }
            Some(_) => {}
            None => self.pieces = None,
        }
        let uniform = LevelCamera {
            position: camera.position,
            zoom: camera.zoom,
            rotation: camera.rotation,
            viewport: [size.0 as f32, size.1 as f32],
            pad: [0.0; 2],
        };
        gpu.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&uniform));
        let zoom = camera.zoom.max(1e-4);
        let view_radius = (size.0 as f32).hypot(size.1 as f32) / 2.0 / zoom;
        let Some(up) = &mut self.uploaded else {
            return;
        };
        let view = (camera.position, view_radius);
        up.place(gpu, frame.offset, &frame.walls, view);
        if let (Some(p), Some((_, walls))) = (&mut self.pieces, &frame.pieces) {
            p.place(gpu, frame.offset, walls, view);
        }
        // The barrier strips, in world space.
        up.barrier_quads.clear();
        if let (Some(b), Some(buffer)) = (&up.scene.barriers, &up.barriers)
            && let Some((texture, _)) = up
                .scene
                .textures
                .get(b.texture as usize)
                .and_then(|p| self.textures.get(p))
                .and_then(Option::as_ref)
        {
            let units = [(size.0 as f32 / zoom) as i32, (size.1 as f32 / zoom) as i32];
            let view = barriers::View {
                left: camera.position[0] - frame.offset[0] - units[0] as f32 / 2.0,
                top: camera.position[1] - frame.offset[1] + units[1] as f32 / 2.0,
                size: units,
            };
            let quads = barriers::quads(
                b,
                view,
                [texture.width as f32, texture.height as f32],
                if lighting { frame.ambient } else { b.color },
            );
            if !quads.vertices.is_empty() {
                gpu.queue
                    .write_buffer(buffer, 0, bytemuck::cast_slice(&quads.vertices));
            }
            up.barrier_quads = quads.textured;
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

    /// Draws the prepared walls into the open background pass: the
    /// destructible ones, the pieces of broken ones, the rest (§7.3).
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(up) = self.uploaded.as_ref().filter(|_| self.active) else {
            return;
        };
        let (first, rest) = up.visible.split_at(
            up.visible
                .partition_point(|&i| (i as usize) < up.scene.destructible),
        );
        pass.set_pipeline(&self.behind);
        self.draw_list(pass, up, first);
        if let Some(p) = self.pieces.as_ref().filter(|_| up.vertices.is_some()) {
            self.draw_list(pass, p, &p.visible);
        }
        self.draw_list(pass, up, rest);
    }

    fn draw_list(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded, list: &[u32]) {
        let Some(vertices) = up.vertices.as_ref().filter(|_| !list.is_empty()) else {
            return;
        };
        pass.set_bind_group(0, &self.camera_group, &[]);
        pass.set_bind_group(1, &up.params_group, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        for &i in list {
            let draw = &up.scene.draws[i as usize];
            // A texture that failed to load leaves its meshes out.
            let Some(group) = self.group(&up.scene, draw.texture) else {
                continue;
            };
            pass.set_bind_group(2, group, &[]);
            pass.draw(draw.range.clone(), i..i + 1);
        }
    }

    /// Draws the prepared barrier strips into the open final pass, after
    /// the light map was multiplied (§4.6).
    pub fn draw_barriers(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(up) = self.uploaded.as_ref().filter(|_| self.active) else {
            return;
        };
        let (Some(b), Some(buffer)) = (&up.scene.barriers, &up.barriers) else {
            return;
        };
        if up.barrier_quads.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_group, &[]);
        pass.set_bind_group(1, &up.params_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let instance = up.scene.draws.len() as u32;
        for (i, &textured) in up.barrier_quads.iter().enumerate() {
            let Some(group) = self.group(&up.scene, textured.then_some(b.texture)) else {
                continue;
            };
            let first = i as u32 * 6;
            pass.set_bind_group(2, group, &[]);
            pass.draw(first..first + 6, instance..instance + 1);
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

    fn frame(wall: LevelWall) -> LevelFrame {
        LevelFrame {
            scene: Arc::new(LevelScene::default()),
            offset: [-10.0, 5.0],
            walls: vec![wall],
            pieces: None,
            ambient: [1.0; 4],
            light_ambient: [1.0; 4],
            aberration: 0.0,
        }
    }

    fn draw(material: LevelMaterial, wall: Option<u32>) -> LevelDraw {
        LevelDraw {
            texture: Some(0),
            material,
            wall,
            range: 0..3,
        }
    }

    const WHOLE: LevelWall = LevelWall {
        position: [100.0, 50.0],
        angle: std::f32::consts::FRAC_PI_2,
        visible: true,
        alpha: 1.0,
        damage: 0.0,
    };

    #[test]
    fn walls_follow_their_body_and_static_ones_the_frame_shift() {
        let f = frame(WHOLE);
        let p = draw_params(&draw(LevelMaterial::Wall, Some(0)), f.offset, &f.walls).unwrap();
        assert_eq!(p.offset, [90.0, 55.0]);
        assert!(p.turn[0].abs() < 1e-6 && (p.turn[1] - 1.0).abs() < 1e-6);
        assert_eq!(p.color, [1.0; 4]);
        let p = draw_params(&draw(LevelMaterial::Edge, None), f.offset, &f.walls).unwrap();
        assert_eq!(p.offset, [-10.0, 5.0]);
        assert_eq!(p.turn, [1.0, 0.0]);
        assert_eq!(p.color, [0.8, 0.8, 0.8, 1.0]);
    }

    /// `level-rendering.md` §18.1: a fragment at fade timer 19.5 of 20 s
    /// has alpha 0.5, which multiplies the colour as well.
    #[test]
    fn fading_walls_darken_with_their_alpha() {
        let f = frame(LevelWall {
            alpha: 0.5,
            damage: 1.0,
            ..WHOLE
        });
        let at = |m| {
            draw_params(&draw(m, Some(0)), f.offset, &f.walls)
                .unwrap()
                .color
        };
        assert_eq!(at(LevelMaterial::Wall), [0.5; 4]);
        assert_eq!(at(LevelMaterial::Edge), [0.4, 0.4, 0.4, 0.5]);
        assert_eq!(at(LevelMaterial::Destroyed), [0.5; 4]);
    }

    #[test]
    fn the_overlay_grows_with_damage() {
        let alpha = |damage: f32| {
            draw_params(
                &draw(LevelMaterial::Destroyed, Some(0)),
                [0.0; 2],
                &[LevelWall { damage, ..WHOLE }],
            )
            .map(|p| p.color[3])
        };
        assert_eq!(alpha(0.0), None, "undamaged");
        assert!((alpha(0.5).unwrap() - 0.6).abs() < 1e-6);
        assert!((alpha(1.0).unwrap() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn destroyed_faded_and_unknown_walls_are_not_drawn() {
        let wall = draw(LevelMaterial::Wall, Some(0));
        let hidden = LevelWall {
            visible: false,
            ..WHOLE
        };
        assert_eq!(draw_params(&wall, [0.0; 2], &[hidden]), None);
        let faded = LevelWall {
            alpha: 0.0,
            ..WHOLE
        };
        assert_eq!(draw_params(&wall, [0.0; 2], &[faded]), None);
        assert_eq!(
            draw_params(&draw(LevelMaterial::Wall, Some(7)), [0.0; 2], &[WHOLE]),
            None
        );
    }

    #[test]
    fn the_shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(LEVEL_SHADER).expect("parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("valid");
    }
}
