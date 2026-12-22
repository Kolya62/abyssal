// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Per-frame additions to the world image that are not scene sprites:
//! the light-map glows (gap glow, `world-rendering.md` §8.3; halo, §4.5
//! step 4), uploaded here and drawn with the renderer's additive sprite
//! pipeline, and the debug line pass of the console's debug drawing
//! (`debug-console.md` §10.5), drawn over the finished world image before
//! the GUI.

use std::ops::Range;

use super::SceneSprite;
use crate::GpuContext;

pub(crate) const DEBUG_SHADER: &str = include_str!("../../shaders/debug.wgsl");

/// One debug line segment in world space (Y up).
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct DebugLine {
    /// Start (world).
    pub a: [f32; 2],
    /// End (world).
    pub b: [f32; 2],
    /// Colour, straight alpha.
    pub color: [f32; 4],
    /// Width in screen pixels (at least 1).
    pub width: f32,
    /// Padding.
    pub pad: [f32; 3],
}

/// Builds debug line lists from simple shapes. Everything is outlines:
/// debug drawing never fills.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DebugShapes {
    /// The lines so far.
    pub lines: Vec<DebugLine>,
}

impl DebugShapes {
    /// A segment.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], color: [f32; 4], width: f32) {
        self.lines.push(DebugLine {
            a,
            b,
            color,
            width,
            pad: [0.0; 3],
        });
    }

    /// A closed polygon outline (nothing for fewer than two points).
    pub fn polygon(&mut self, points: &[[f32; 2]], color: [f32; 4], width: f32) {
        if points.len() < 2 {
            return;
        }
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if points.len() == 2 && i == 1 {
                break;
            }
            self.line(a, b, color, width);
        }
    }

    /// A rectangle outline: x, top, width, height (world, Y up).
    pub fn rect(&mut self, rect: [f32; 4], color: [f32; 4], width: f32) {
        let [x, top, w, h] = rect;
        self.polygon(
            &[[x, top], [x + w, top], [x + w, top - h], [x, top - h]],
            color,
            width,
        );
    }

    /// A circle outline with one segment per ~1/24 turn (at least 12).
    pub fn circle(&mut self, centre: [f32; 2], radius: f32, color: [f32; 4], width: f32) {
        self.arc(
            centre,
            radius,
            0.0,
            std::f32::consts::TAU,
            color,
            width,
            false,
        );
    }

    /// A sector of `angle` radians around the direction `dir` (radians,
    /// counter-clockwise): its arc and both radii.
    pub fn sector(
        &mut self,
        centre: [f32; 2],
        radius: f32,
        dir: f32,
        angle: f32,
        color: [f32; 4],
        width: f32,
    ) {
        self.arc(centre, radius, dir - angle / 2.0, angle, color, width, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn arc(
        &mut self,
        c: [f32; 2],
        radius: f32,
        start: f32,
        sweep: f32,
        color: [f32; 4],
        width: f32,
        radii: bool,
    ) {
        if !radius.is_finite() || radius <= 0.0 {
            return;
        }
        let steps = ((sweep.abs() / std::f32::consts::TAU * 24.0).ceil() as usize).max(12);
        let at = |t: f32| [c[0] + radius * t.cos(), c[1] + radius * t.sin()];
        let points: Vec<[f32; 2]> = (0..=steps)
            .map(|i| at(start + sweep * i as f32 / steps as f32))
            .collect();
        for w in points.windows(2) {
            self.line(w[0], w[1], color, width);
        }
        if radii {
            self.line(c, points[0], color, width);
            self.line(c, points[steps], color, width);
        }
    }

    /// A small cross (`size` world units across).
    pub fn cross(&mut self, p: [f32; 2], size: f32, color: [f32; 4], width: f32) {
        let h = size / 2.0;
        self.line([p[0] - h, p[1]], [p[0] + h, p[1]], color, width);
        self.line([p[0], p[1] - h], [p[0], p[1] + h], color, width);
    }
}

/// Texture runs of consecutive sprites, as instance ranges from `base`.
fn runs_of(sprites: &[SceneSprite], base: u32) -> Vec<(u32, Range<u32>)> {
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

/// Per-frame sprite lists in one growable instance buffer (the light-map
/// glows): one list of texture runs per slot.
#[derive(Debug, Default)]
pub(crate) struct FrameSprites {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    runs: Vec<Vec<(u32, Range<u32>)>>,
}

impl FrameSprites {
    /// Uploads this frame's lists (slot `i` = `lists[i]`).
    pub(crate) fn upload(&mut self, gpu: &GpuContext, lists: &[&[SceneSprite]]) {
        let total: usize = lists.iter().map(|l| l.len()).sum();
        self.runs.clear();
        if total == 0 {
            self.runs.resize(lists.len(), Vec::new());
            return;
        }
        if total > self.capacity || self.buffer.is_none() {
            self.capacity = total.next_power_of_two().max(16);
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light glows"),
                size: (self.capacity * size_of::<super::WorldSprite>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let mut data: Vec<super::WorldSprite> = Vec::with_capacity(total);
        for list in lists {
            self.runs.push(runs_of(list, data.len() as u32));
            data.extend(list.iter().map(|s| s.sprite));
        }
        if let Some(buffer) = &self.buffer {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&data));
        }
    }

    /// The buffer and the texture runs of slot `slot`.
    pub(crate) fn list(&self, slot: usize) -> (Option<&wgpu::Buffer>, &[(u32, Range<u32>)]) {
        (
            self.buffer.as_ref(),
            self.runs.get(slot).map_or(&[][..], Vec::as_slice),
        )
    }
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct DebugCamera {
    position: [f32; 2],
    zoom: f32,
    rotation: f32,
    viewport: [f32; 2],
    pad1: [f32; 2],
}

/// The debug line pass: its pipeline, camera and instance buffer.
#[derive(Debug)]
pub(crate) struct DebugPass {
    pipeline: wgpu::RenderPipeline,
    camera: wgpu::Buffer,
    group: wgpu::BindGroup,
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    count: u32,
}

impl DebugPass {
    /// The pipeline for the surface format.
    pub(crate) fn new(gpu: &GpuContext, surface: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("debug camera"),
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
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("debug camera"),
            size: size_of::<DebugCamera>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("debug camera"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("debug shader"),
            source: wgpu::ShaderSource::Wgsl(DEBUG_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("debug lines"),
            bind_group_layouts: &[Some(&layout)],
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
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 32,
                shader_location: 3,
            },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("debug lines"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_line"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<DebugLine>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_line"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            camera,
            group,
            buffer: None,
            capacity: 0,
            count: 0,
        }
    }

    /// Uploads this frame's lines and camera.
    pub(crate) fn prepare(
        &mut self,
        gpu: &GpuContext,
        lines: &[DebugLine],
        camera: &super::Camera,
        size: (u32, u32),
    ) {
        self.count = 0;
        if lines.is_empty() {
            return;
        }
        let uniform = DebugCamera {
            position: camera.position,
            zoom: camera.zoom,
            rotation: camera.rotation,
            viewport: [size.0 as f32, size.1 as f32],
            pad1: [0.0; 2],
        };
        gpu.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&uniform));
        if lines.len() > self.capacity || self.buffer.is_none() {
            self.capacity = lines.len().next_power_of_two().max(64);
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("debug lines"),
                size: (self.capacity * size_of::<DebugLine>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.buffer {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(lines));
            self.count = lines.len() as u32;
        }
    }

    /// True when this frame has lines.
    pub(crate) fn has_lines(&self) -> bool {
        self.count > 0
    }

    /// Draws the lines (alpha-blended) into the current pass.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(buffer) = &self.buffer else { return };
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..4, 0..self.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

    #[test]
    fn debug_line_layout_matches_the_shader() {
        // a, b, colour, width at offsets 0, 8, 16, 32; 48-byte stride.
        assert_eq!(size_of::<DebugLine>(), 48);
        let module = naga::front::wgsl::parse_str(DEBUG_SHADER).expect("parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("valid");
    }

    #[test]
    fn shapes_produce_outlines() {
        let mut s = DebugShapes::default();
        s.rect([0.0, 10.0, 20.0, 10.0], RED, 1.0);
        assert_eq!(s.lines.len(), 4);
        assert_eq!(s.lines[1].a, [20.0, 10.0]);
        assert_eq!(s.lines[1].b, [20.0, 0.0]);
        assert_eq!(s.lines[3].b, [0.0, 10.0], "closed");
        let mut c = DebugShapes::default();
        c.circle([5.0, 5.0], 10.0, RED, 1.0);
        assert_eq!(c.lines.len(), 24);
        let first = c.lines[0].a;
        let last = c.lines[23].b;
        assert!((first[0] - last[0]).abs() < 1e-3 && (first[1] - last[1]).abs() < 1e-3);
        for l in &c.lines {
            let r = ((l.a[0] - 5.0).powi(2) + (l.a[1] - 5.0).powi(2)).sqrt();
            assert!((r - 10.0).abs() < 1e-3);
        }
        let mut q = DebugShapes::default();
        q.sector([0.0; 2], 100.0, 0.0, std::f32::consts::FRAC_PI_2, RED, 1.0);
        assert_eq!(q.lines.len(), 12 + 2, "arc of 12 segments and two radii");
        let mut none = DebugShapes::default();
        none.circle([0.0; 2], 0.0, RED, 1.0);
        none.circle([0.0; 2], f32::NAN, RED, 1.0);
        none.polygon(&[[0.0; 2]], RED, 1.0);
        assert!(none.lines.is_empty());
        let mut two = DebugShapes::default();
        two.polygon(&[[0.0; 2], [1.0, 0.0]], RED, 1.0);
        assert_eq!(two.lines.len(), 1, "two points: one segment");
        let mut x = DebugShapes::default();
        x.cross([1.0, 1.0], 4.0, RED, 1.0);
        assert_eq!(x.lines[0].a, [-1.0, 1.0]);
        assert_eq!(x.lines[1].b, [1.0, 3.0]);
    }

    #[test]
    fn runs_split_by_texture() {
        let s = |t| SceneSprite {
            texture: t,
            sprite: bytemuck::Zeroable::zeroed(),
        };
        let runs = runs_of(&[s(1), s(1), s(2), s(1)], 3);
        assert_eq!(runs, vec![(1, 3..5), (2, 5..6), (1, 6..7)]);
    }
}
