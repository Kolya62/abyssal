// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Batched, instanced sprite drawing.
//!
//! A [`SpriteBatch`] is plain data (no GPU access), so it can be filled on any
//! thread; [`SpriteRenderer::draw`] uploads it and records one draw per run of
//! sprites that share a texture, keeping submission order.

use wgpu::util::DeviceExt;

use crate::{GpuContext, Texture};

/// Index of a texture registered with [`SpriteRenderer::add_texture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureId(usize);

/// Added to a sprite's blend mode when its texture is a glyph page
/// ([`Texture::from_glyphs`]).
pub const GLYPHS: f32 = 8.0;

/// One sprite instance.
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Sprite {
    /// Destination rectangle in pixels: x, y, width, height.
    pub dst: [f32; 4],
    /// Source rectangle in texture coordinates (0..1): u, v, width, height.
    pub uv: [f32; 4],
    /// Tint colour, straight alpha.
    pub color: [f32; 4],
    /// Rotation: angle in radians (clockwise on screen), pivot x and y in
    /// pixels, then the blend mode (0 = normal, 2 = "2× multiply" emulated
    /// through the alpha blend for grey sources, 3 = additive; additive needs
    /// the [`BlendMode::Alpha`] pipeline), plus [`GLYPHS`] for a glyph page.
    /// All zero = not rotated.
    pub rotation: [f32; 4],
}

impl Sprite {
    /// The whole texture stretched over `dst`, untinted.
    pub fn whole(dst: [f32; 4]) -> Self {
        Self {
            dst,
            uv: [0.0, 0.0, 1.0, 1.0],
            color: [1.0; 4],
            rotation: [0.0; 4],
        }
    }
}

/// A clip rectangle in target pixels: x, y, width, height.
pub type ClipRect = [u32; 4];

/// Consecutive sprites that share a texture and a clip rectangle.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    texture: TextureId,
    clip: Option<ClipRect>,
    range: std::ops::Range<u32>,
}

/// Sprites to draw this frame, in order.
#[derive(Debug, Default, Clone)]
pub struct SpriteBatch {
    runs: Vec<Run>,
    instances: Vec<Sprite>,
    clip: Option<ClipRect>,
    mode: f32,
}

impl SpriteBatch {
    /// Adds a sprite drawn with `texture`, clipped to the current clip
    /// rectangle.
    pub fn push(&mut self, texture: TextureId, mut sprite: Sprite) {
        if self.mode != 0.0 {
            let glyphs = if sprite.rotation[3] >= GLYPHS {
                GLYPHS
            } else {
                0.0
            };
            sprite.rotation[3] = self.mode + glyphs;
        }
        let index = u32::try_from(self.instances.len()).unwrap_or(u32::MAX);
        match self.runs.last_mut() {
            Some(run) if run.texture == texture && run.clip == self.clip => {
                run.range.end = index + 1;
            }
            _ => self.runs.push(Run {
                texture,
                clip: self.clip,
                range: index..index + 1,
            }),
        }
        self.instances.push(sprite);
    }

    /// Clips the sprites pushed from now on to `clip` (`None`: no clipping).
    /// Returns the previous clip so nested clips can restore it.
    pub fn set_clip(&mut self, clip: Option<ClipRect>) -> Option<ClipRect> {
        std::mem::replace(&mut self.clip, clip)
    }

    /// Draws the sprites pushed from now on with blend mode `mode` (see
    /// [`Sprite::rotation`]; 0 = each sprite's own mode).
    pub fn set_mode(&mut self, mode: f32) {
        self.mode = mode;
    }

    /// The current clip rectangle.
    pub fn clip(&self) -> Option<ClipRect> {
        self.clip
    }

    /// Removes all sprites and the clip rectangle.
    pub fn clear(&mut self) {
        self.runs.clear();
        self.instances.clear();
        self.clip = None;
        self.mode = 0.0;
    }

    /// Number of sprites.
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// True if there are no sprites.
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }
}

/// How sprite colours combine with the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    /// Straight alpha: `src × a + dst × (1 − a)` (premultiplied in the
    /// shader, so mode-3 sprites can add).
    #[default]
    Alpha,
    /// Premultiplied alpha: `src + dst × (1 − a)`. Textures and tint colours
    /// must be premultiplied.
    Premultiplied,
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct ScreenUniform {
    size: [f32; 2],
    pad: [f32; 2],
}

/// GPU state for drawing sprites into a target of one format.
#[derive(Debug)]
pub struct SpriteRenderer {
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    screen_buffer: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    textures: Vec<(Texture, wgpu::BindGroup)>,
    instance_buffer: Option<(wgpu::Buffer, u64)>,
}

/// The sprite shader source.
pub(crate) const SHADER: &str = include_str!("../shaders/sprite.wgsl");

impl SpriteRenderer {
    /// Creates the pipeline for render targets of `format`.
    pub fn new(gpu: &GpuContext, format: wgpu::TextureFormat, blend: BlendMode) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite screen"),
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
            label: Some("sprite texture"),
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite layout"),
            bind_group_layouts: &[Some(&screen_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Sprite>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(instance_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(match blend {
                    BlendMode::Alpha => "fs_straight",
                    BlendMode::Premultiplied => "fs_main",
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(match blend {
                        BlendMode::Alpha | BlendMode::Premultiplied => {
                            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
                        }
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let screen_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sprite screen"),
            contents: bytemuck::bytes_of(&ScreenUniform {
                size: [1.0, 1.0],
                pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let screen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite screen"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buffer.as_entire_binding(),
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            pipeline,
            texture_layout,
            screen_buffer,
            screen_group,
            sampler,
            textures: Vec::new(),
            instance_buffer: None,
        }
    }

    /// Registers a texture for drawing.
    pub fn add_texture(&mut self, gpu: &GpuContext, texture: Texture) -> TextureId {
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.textures.push((texture, group));
        TextureId(self.textures.len() - 1)
    }

    /// Replaces a registered texture (e.g. a finished video's picture by a
    /// 1 × 1 one, so its memory is freed); the id stays valid.
    pub fn replace_texture(&mut self, gpu: &GpuContext, id: TextureId, texture: Texture) {
        if id.0 >= self.textures.len() {
            return;
        }
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.textures[id.0] = (texture, group);
    }

    /// The registered textures' GPU memory.
    pub fn texture_memory(&self) -> crate::TextureMemory {
        let mut memory = crate::TextureMemory::default();
        for (texture, _) in &self.textures {
            memory.add(texture);
        }
        memory
    }

    /// The registered texture.
    pub fn texture(&self, id: TextureId) -> Option<&Texture> {
        self.textures.get(id.0).map(|(t, _)| t)
    }

    /// Records drawing `batch` into `pass`. `target_size` is the size of the
    /// render target in pixels.
    pub fn draw(
        &mut self,
        gpu: &GpuContext,
        pass: &mut wgpu::RenderPass<'_>,
        batch: &SpriteBatch,
        target_size: (u32, u32),
    ) {
        if batch.is_empty() {
            return;
        }
        gpu.queue.write_buffer(
            &self.screen_buffer,
            0,
            bytemuck::bytes_of(&ScreenUniform {
                size: [target_size.0 as f32, target_size.1 as f32],
                pad: [0.0; 2],
            }),
        );
        let bytes: &[u8] = bytemuck::cast_slice(&batch.instances);
        let needed = bytes.len() as u64;
        let reuse = matches!(&self.instance_buffer, Some((_, capacity)) if *capacity >= needed);
        if !reuse {
            let capacity = needed.next_power_of_two().max(4096);
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite instances"),
                size: capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_buffer = Some((buffer, capacity));
        }
        let Some((buffer, _)) = &self.instance_buffer else {
            return;
        };
        gpu.queue.write_buffer(buffer, 0, bytes);

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.screen_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let full = [0, 0, target_size.0, target_size.1];
        let mut scissor = full;
        pass.set_scissor_rect(0, 0, target_size.0, target_size.1);
        for run in &batch.runs {
            let Some((_, group)) = self.textures.get(run.texture.0) else {
                tracing::warn!("sprite batch uses unknown texture {:?}", run.texture);
                continue;
            };
            let wanted = run.clip.map_or(full, |clip| intersect(clip, full));
            if wanted[2] == 0 || wanted[3] == 0 {
                continue;
            }
            if wanted != scissor {
                scissor = wanted;
                pass.set_scissor_rect(wanted[0], wanted[1], wanted[2], wanted[3]);
            }
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..4, run.range.clone());
        }
        if scissor != full {
            pass.set_scissor_rect(0, 0, target_size.0, target_size.1);
        }
    }
}

/// The overlap of two rectangles (zero-sized if they do not overlap).
fn intersect(a: ClipRect, b: ClipRect) -> ClipRect {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0].saturating_add(a[2])).min(b[0].saturating_add(b[2]));
    let y1 = (a[1].saturating_add(a[3])).min(b[1].saturating_add(b[3]));
    [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_groups_runs_by_texture_in_order() {
        let (a, b) = (TextureId(0), TextureId(1));
        let mut batch = SpriteBatch::default();
        for t in [a, a, b, a] {
            batch.push(t, Sprite::whole([0.0; 4]));
        }
        let runs: Vec<_> = batch
            .runs
            .iter()
            .map(|r| (r.texture, r.range.clone()))
            .collect();
        assert_eq!(runs, vec![(a, 0..2), (b, 2..3), (a, 3..4)]);
        assert_eq!(batch.len(), 4);
    }

    #[test]
    fn clip_changes_start_new_runs() {
        let a = TextureId(0);
        let mut batch = SpriteBatch::default();
        batch.push(a, Sprite::whole([0.0; 4]));
        let previous = batch.set_clip(Some([1, 2, 3, 4]));
        assert_eq!(previous, None);
        batch.push(a, Sprite::whole([0.0; 4]));
        batch.push(a, Sprite::whole([0.0; 4]));
        batch.set_clip(previous);
        batch.push(a, Sprite::whole([0.0; 4]));
        let clips: Vec<_> = batch
            .runs
            .iter()
            .map(|r| (r.clip, r.range.clone()))
            .collect();
        assert_eq!(
            clips,
            vec![(None, 0..1), (Some([1, 2, 3, 4]), 1..3), (None, 3..4)]
        );
    }

    #[test]
    fn a_glyph_page_stays_marked_in_another_blend_mode() {
        let mut batch = SpriteBatch::default();
        let mut glyph = Sprite::whole([0.0; 4]);
        glyph.rotation[3] = GLYPHS;
        batch.push(TextureId(0), glyph);
        batch.set_mode(3.0);
        batch.push(TextureId(0), glyph);
        batch.push(TextureId(0), Sprite::whole([0.0; 4]));
        let modes: Vec<f32> = batch.instances.iter().map(|s| s.rotation[3]).collect();
        assert_eq!(modes, [GLYPHS, GLYPHS + 3.0, 3.0]);
    }

    #[test]
    fn intersect_clamps_to_target() {
        assert_eq!(
            intersect([10, 10, 100, 100], [0, 0, 50, 60]),
            [10, 10, 40, 50]
        );
        assert_eq!(intersect([100, 0, 10, 10], [0, 0, 50, 50])[2], 0);
    }

    #[test]
    fn shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(SHADER).expect("parse sprite.wgsl");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("validate sprite.wgsl");
    }
}
