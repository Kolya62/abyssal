// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `video-yuv` pass: uploads a decoded picture's Y, U and V planes and
//! converts them on the GPU into an RGBA texture that the GUI samples like
//! any other texture.
//! Rules: `docs/specs/video-playback.md` §5 (conversion, black start);
//! design: `docs/adr/0022-video-playback.md` ("Threads and data flow").
//! Runs before the GUI pass, only when a new picture arrived.

use crate::{GpuContext, Texture};

/// The shader source.
pub(crate) const SHADER: &str = include_str!("../shaders/video_yuv.wgsl");

/// One picture's planes: 8-bit I420 with tight strides (`width` for Y,
/// `⌈width/2⌉` for U and V).
#[derive(Debug, Clone, Copy)]
pub struct YuvPlanes<'a> {
    /// Picture width.
    pub width: u32,
    /// Picture height.
    pub height: u32,
    /// Luma.
    pub y: &'a [u8],
    /// Blue difference.
    pub u: &'a [u8],
    /// Red difference.
    pub v: &'a [u8],
}

impl YuvPlanes<'_> {
    fn chroma(&self) -> (u32, u32) {
        (self.width.div_ceil(2), self.height.div_ceil(2))
    }

    /// True when the planes have the sizes the picture size asks for.
    pub fn is_valid(&self) -> bool {
        let (cw, ch) = self.chroma();
        let luma = self.width as usize * self.height as usize;
        let chroma = cw as usize * ch as usize;
        self.width > 0
            && self.height > 0
            && self.y.len() == luma
            && self.u.len() == chroma
            && self.v.len() == chroma
    }
}

/// The conversion pipeline (one per renderer).
#[derive(Debug)]
pub struct VideoConverter {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

/// One video's textures: the three planes and the RGBA picture.
#[derive(Debug)]
pub struct VideoTarget {
    size: (u32, u32),
    planes: [wgpu::Texture; 3],
    group: wgpu::BindGroup,
    output: Texture,
}

impl VideoTarget {
    /// Picture size.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The RGBA picture (opaque black until the first conversion).
    pub fn output(&self) -> &Texture {
        &self.output
    }

    /// Another handle to the RGBA picture, for a sprite renderer.
    pub fn shared_output(&self) -> Texture {
        Texture {
            texture: self.output.texture.clone(),
            view: self.output.view.clone(),
            width: self.output.width,
            height: self.output.height,
            shared: None,
        }
    }
}

fn plane_layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

impl VideoConverter {
    /// Creates the pipeline.
    pub fn new(gpu: &GpuContext) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("video-yuv shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video-yuv planes"),
            entries: &[
                plane_layout_entry(0),
                plane_layout_entry(1),
                plane_layout_entry(2),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video-yuv layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video-yuv pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    /// Textures for a `width × height` picture; the picture starts opaque
    /// black (§3 step 8).
    pub fn create_target(&self, gpu: &GpuContext, width: u32, height: u32) -> VideoTarget {
        let (width, height) = (width.max(1), height.max(1));
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let plane = |label: &str, w: u32, h: u32| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let planes = [
            plane("video y", width, height),
            plane("video u", cw, ch),
            plane("video v", cw, ch),
        ];
        let views: Vec<wgpu::TextureView> = planes
            .iter()
            .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()))
            .collect();
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("video-yuv planes"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&views[2]),
                },
            ],
        });
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let output = Texture {
            texture,
            view,
            width,
            height,
            shared: None,
        };
        let black: Vec<u8> = [0, 0, 0, 255].repeat(width as usize * height as usize);
        output.write_pixels(gpu, &black);
        VideoTarget {
            size: (width, height),
            planes,
            group,
            output,
        }
    }

    /// Uploads `planes` and records their conversion into `target`'s
    /// picture. Planes of the wrong size are ignored (the picture keeps its
    /// last content).
    pub fn convert(
        &self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &VideoTarget,
        planes: YuvPlanes<'_>,
    ) -> bool {
        if !planes.is_valid() || (planes.width, planes.height) != target.size {
            return false;
        }
        let (cw, ch) = planes.chroma();
        for (texture, (data, w, h)) in target.planes.iter().zip([
            (planes.y, planes.width, planes.height),
            (planes.u, cw, ch),
            (planes.v, cw, ch),
        ]) {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("video-yuv"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.output.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &target.group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_validates() {
        let module = naga::front::wgsl::parse_str(SHADER).expect("parse video_yuv.wgsl");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("valid video_yuv.wgsl");
    }

    #[test]
    fn plane_sizes_are_checked() {
        let y = [0u8; 6];
        let c = [0u8; 2];
        let p = YuvPlanes {
            width: 3,
            height: 2,
            y: &y,
            u: &c,
            v: &c,
        };
        assert!(p.is_valid());
        assert!(!YuvPlanes { y: &y[..5], ..p }.is_valid());
        assert!(!YuvPlanes { width: 0, ..p }.is_valid());
    }
}
