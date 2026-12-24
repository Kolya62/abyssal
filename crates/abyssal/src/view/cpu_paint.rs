// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Paints a GUI draw list on the CPU, for looking at headless tests without
//! a GPU or a window: the test writes a PNG when `ABYSSAL_SHOTS` names a
//! folder (and with `ABYSSAL_SHOTS_GPU` a second one through the real
//! renderer, on a GPU without a window). Roughly what the renderer draws (nearest texels, no additive or
//! multiply blending).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{TextRenderer, layout_aligned};
use abyssal_render::{GpuContext, read_rgba, wgpu};
use abyssal_ui::{DrawCmd, TextureKey, UiDrawList, UiRenderer, repeat};
use image::RgbaImage;

/// Keeps textures and fonts between pictures.
pub struct Painter {
    folder: PathBuf,
    textures: HashMap<Arc<Path>, Option<RgbaImage>>,
    text: TextRenderer,
}

impl Painter {
    /// A painter when pictures are wanted.
    pub fn from_env() -> Option<Self> {
        Some(Self {
            folder: PathBuf::from(std::env::var_os("ABYSSAL_SHOTS")?),
            textures: HashMap::default(),
            text: TextRenderer::new().ok()?,
        })
    }

    /// Writes `<name>.png`.
    pub fn save(&mut self, list: &UiDrawList, name: &str) {
        let (w, h) = list.screen;
        let mut out = RgbaImage::from_pixel(w, h, image::Rgba([40, 60, 80, 255]));
        let full = [0.0, 0.0, w as f32, h as f32];
        let mut clip = full;
        for cmd in &list.cmds {
            match cmd {
                DrawCmd::Clip(c) => clip = c.unwrap_or(full),
                DrawCmd::Quad {
                    texture,
                    dst,
                    src,
                    color,
                }
                | DrawCmd::Multiply {
                    texture,
                    dst,
                    src,
                    color,
                } => self.quad(&mut out, clip, texture, *dst, *src, *color, 0.0, [0.0; 2]),
                DrawCmd::Rotated {
                    texture,
                    dst,
                    src,
                    color,
                    rotation,
                    pivot,
                } => self.quad(
                    &mut out, clip, texture, *dst, *src, *color, *rotation, *pivot,
                ),
                DrawCmd::Text {
                    font,
                    text,
                    origin,
                    color,
                    scale,
                    align,
                    colors,
                } => {
                    let text = TextRenderer::prepare(font, text);
                    let Some(spec) = font.face_for(&text).cloned() else {
                        continue;
                    };
                    let Ok(face) = self.text.face(&spec) else {
                        continue;
                    };
                    for (i, g) in layout_aligned(&text, face, *align).into_iter().enumerate() {
                        let origin = [origin[0].trunc(), origin[1].trunc()];
                        let Ok(Some((info, dst))) = face.letter(&g, origin, *scale) else {
                            continue;
                        };
                        let c = colors.as_ref().and_then(|c| c.get(i)).unwrap_or(color);
                        let [x, y, gw, gh] = info.rect.map(|v| v as f32);
                        let page = &face.pages[info.page];
                        let pixel = |u: f32, v: f32| {
                            let at = page.covered((x + u * gw) as u32, (y + v * gh) as u32, 1);
                            at.first().map_or([0; 4], |&c| [255, 255, 255, c])
                        };
                        fill(&mut out, clip, dst, *c, 0.0, [0.0; 2], &pixel);
                    }
                }
                DrawCmd::Noise {
                    texture,
                    source,
                    dst,
                    scale,
                    color,
                } => {
                    let start = [fastrand::f32() * source[2], fastrand::f32() * source[3]];
                    repeat(*source, *dst, start, *scale, |dst, src| {
                        self.quad(
                            &mut out,
                            clip,
                            texture,
                            dst,
                            Some(src),
                            *color,
                            0.0,
                            [0.0; 2],
                        );
                    });
                }
                DrawCmd::Additive(_) => {}
            }
        }
        let _ = std::fs::create_dir_all(&self.folder);
        let _ = out.save(self.folder.join(format!("{name}.png")));
        if std::env::var_os("ABYSSAL_SHOTS_GPU").is_some() {
            self.save_gpu(list, name);
        }
    }

    /// Writes `<name>-gpu.png`: the same list through the real renderer.
    fn save_gpu(&self, list: &UiDrawList, name: &str) {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let gpu = GpuContext::headless().expect("Vulkan GPU");
        let mut ui = UiRenderer::new(&gpu, format).expect("renderer");
        let (width, height) = list.screen;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture of a GUI"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        ui.prepare(&gpu, list);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            ui.draw(&gpu, &mut pass, list.screen);
        }
        gpu.queue.submit([encoder.finish()]);
        let rgba = read_rgba(&gpu, &target).expect("read back");
        let path = self.folder.join(format!("{name}-gpu.png"));
        let color = image::ExtendedColorType::Rgba8;
        let _ = image::save_buffer(path, &rgba, width, height, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn quad(
        &mut self,
        out: &mut RgbaImage,
        clip: [f32; 4],
        texture: &TextureKey,
        dst: [f32; 4],
        src: Option<[f32; 4]>,
        color: [f32; 4],
        rotation: f32,
        pivot: [f32; 2],
    ) {
        match texture {
            TextureKey::White => fill(out, clip, dst, color, rotation, pivot, &|_, _| [255; 4]),
            TextureKey::File(path) => {
                let image = self
                    .textures
                    .entry(Arc::clone(path))
                    .or_insert_with(|| image::open(path).ok().map(|i| i.to_rgba8()));
                let Some(i) = image else { return };
                let (w, h) = (i.width() as f32, i.height() as f32);
                let [sx, sy, sw, sh] = src.unwrap_or([0.0, 0.0, w, h]);
                let pixel = |u: f32, v: f32| {
                    let x = (sx + u * sw).clamp(0.0, w - 1.0) as u32;
                    let y = (sy + v * sh).clamp(0.0, h - 1.0) as u32;
                    i.get_pixel(x, y).0
                };
                fill(out, clip, dst, color, rotation, pivot, &pixel);
            }
            TextureKey::Image(i) => {
                let [w, h] = i.size.map(|v| v as f32);
                let [sx, sy, sw, sh] = src.unwrap_or([0.0, 0.0, w, h]);
                let pixel = |u: f32, v: f32| {
                    let x = (sx + u * sw).clamp(0.0, w - 1.0) as usize;
                    let y = (sy + v * sh).clamp(0.0, h - 1.0) as usize;
                    let k = (y * i.size[0] as usize + x) * 4;
                    i.rgba[k..k + 4].try_into().unwrap_or([0; 4])
                };
                fill(out, clip, dst, color, rotation, pivot, &pixel);
            }
            _ => {}
        }
    }
}

/// Blends a rectangle turned around `pivot` over the picture.
fn fill(
    out: &mut RgbaImage,
    clip: [f32; 4],
    [x, y, w, h]: [f32; 4],
    color: [f32; 4],
    rotation: f32,
    pivot: [f32; 2],
    pixel: &dyn Fn(f32, f32) -> [u8; 4],
) {
    let (sin, cos) = rotation.sin_cos();
    let corners = [[x, y], [x + w, y], [x, y + h], [x + w, y + h]].map(|p| {
        let (dx, dy) = (p[0] - pivot[0], p[1] - pivot[1]);
        [
            pivot[0] + dx * cos - dy * sin,
            pivot[1] + dx * sin + dy * cos,
        ]
    });
    let range = |k: usize, len: u32| {
        let lo = corners.iter().map(|c| c[k]).fold(f32::MAX, f32::min);
        let hi = corners.iter().map(|c| c[k]).fold(f32::MIN, f32::max);
        let lo = lo.max(clip[k]).max(0.0).round() as u32;
        let hi = hi
            .min(clip[k] + clip[k + 2])
            .min(len as f32)
            .max(0.0)
            .round() as u32;
        lo..hi
    };
    let rows = range(1, out.height());
    for px in range(0, out.width()) {
        for py in rows.clone() {
            let (dx, dy) = (px as f32 + 0.5 - pivot[0], py as f32 + 0.5 - pivot[1]);
            let u = (pivot[0] + dx * cos + dy * sin - x) / w;
            let v = (pivot[1] - dx * sin + dy * cos - y) / h;
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                continue;
            }
            let t = pixel(u, v);
            let a = f32::from(t[3]) / 255.0 * color[3];
            let to = out.get_pixel_mut(px, py);
            for k in 0..3 {
                let c = f32::from(t[k]) * color[k];
                to.0[k] = (f32::from(to.0[k]) * (1.0 - a) + c * a) as u8;
            }
        }
    }
}
