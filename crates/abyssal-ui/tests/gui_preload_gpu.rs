// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The GUI warm-up never changes the image (`docs/adr/0027-interface-hitches.md`):
//! a static GUI frame drawn by a renderer that preloaded its textures (and,
//! with the install, warmed up its fonts) is pixel-identical to one drawn by a
//! renderer that loads everything on first use, also when the frame needs a
//! texture before its preload arrives. Needs a Vulkan GPU:
//! `cargo test -p abyssal-ui --test gui_preload_gpu -- --ignored`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{FaceSpec, FontWarmup, LineAlign, ResolvedFont};
use abyssal_render::{GpuContext, read_rgba, wgpu};
use abyssal_ui::{DrawCmd, GuiWarm, TextureKey, UiDrawList, UiRenderer};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (256, 192);

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("abyssal-gui-preload-gpu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A texture with detail and soft alpha.
fn texture(dir: &Path, name: &str, (w, h): (u32, u32), seed: u32) -> Arc<Path> {
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let v = ((x * (7 + seed)) ^ (y * (13 + seed))) as u8;
            rgba.extend_from_slice(&[v, (x * 255 / w) as u8, (y * 255 / h) as u8, 128 + v / 2]);
        }
    }
    let path = dir.join(name);
    image::save_buffer(&path, &rgba, w, h, image::ExtendedColorType::Rgba8).expect("png");
    Arc::from(path.as_path())
}

fn quad(path: &Arc<Path>, dst: [f32; 4], src: Option<[f32; 4]>) -> DrawCmd {
    DrawCmd::Quad {
        texture: TextureKey::File(Arc::clone(path)),
        dst,
        src,
        color: [1.0, 0.9, 0.8, 1.0],
    }
}

/// Draws `list` once into a fresh target.
fn draw(gpu: &GpuContext, ui: &mut UiRenderer, list: &UiDrawList) -> Vec<u8> {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gui preload check"),
        size: wgpu::Extent3d {
            width: SIZE.0,
            height: SIZE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    ui.prepare(gpu, list);
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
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
        ui.draw(gpu, &mut pass, SIZE);
    }
    gpu.queue.submit([encoder.finish()]);
    read_rgba(gpu, &target).expect("read back")
}

/// The install's font for the text part, if the install is there.
fn font() -> Option<Arc<ResolvedFont>> {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR")?);
    let face = |file: &str, px, dynamic| FaceSpec {
        file: root.join(file),
        px,
        dynamic,
    };
    Some(Arc::new(ResolvedFont {
        main: Some(face("Content/Fonts/Exo2-SemiBold.otf", 15, false)),
        claims: Default::default(),
        force_uppercase: false,
        cjk: Some(face(
            "Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf",
            15,
            true,
        )),
        japanese: None,
        cyrillic: None,
    }))
}

#[test]
#[ignore = "needs a Vulkan GPU"]
fn the_warm_up_draws_the_same_image_as_loading_on_first_use() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let dir = temp_dir();
    let files = [
        texture(&dir, "a.png", (64, 48), 1),
        texture(&dir, "b.png", (33, 17), 2),
        texture(&dir, "c.png", (128, 128), 3),
    ];
    let mut list = UiDrawList::new(SIZE);
    list.cmds = vec![
        quad(&files[0], [10.0, 10.0, 64.0, 48.0], None),
        quad(
            &files[1],
            [80.5, 12.25, 70.0, 40.0],
            Some([2.0, 1.0, 20.0, 12.0]),
        ),
        quad(
            &files[2],
            [20.0, 70.0, 100.0, 90.0],
            Some([8.0, 8.0, 96.0, 80.0]),
        ),
    ];
    let font = font();
    if let Some(f) = &font {
        for (i, (text, scale)) in [("Реактор ВКЛ 0123", 1.0), ("漢字 Scaled text", 1.37)]
            .into_iter()
            .enumerate()
        {
            list.cmds.push(DrawCmd::Text {
                font: Arc::clone(f),
                text: text.into(),
                origin: [130.0, 20.0 + 40.0 * i as f32],
                color: [1.0, 1.0, 0.9, 1.0],
                scale,
                align: LineAlign::Left,
                colors: None,
            });
        }
    }

    // On first use only.
    let mut plain = UiRenderer::new(&gpu, FORMAT).expect("renderer");
    let reference = draw(&gpu, &mut plain, &list);
    let mut colours: Vec<&[u8; 4]> = reference.as_chunks::<4>().0.iter().collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(
        colours.len() > 200,
        "the frame shows detail: {}",
        colours.len()
    );

    // Warmed up completely before the frame.
    let fonts = font.as_ref().map(|f| {
        let w = FontWarmup::start(
            FontWarmup::faces_of([f.as_ref()]),
            FontWarmup::charset(["Реактор ВКЛ", "漢字"]),
        );
        w.wait();
        w
    });
    let warm = GuiWarm {
        textures: files.to_vec().into(),
        fonts,
    };
    let mut warmed = UiRenderer::new(&gpu, FORMAT).expect("renderer");
    let mut empty = UiDrawList::new(SIZE);
    empty.warm = Some(warm.clone());
    for _ in 0..1000 {
        if warmed.warm_up_done() {
            break;
        }
        let _ = draw(&gpu, &mut warmed, &empty);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(warmed.warm_up_done(), "warm-up finished");
    let mut with_warm = list.clone();
    with_warm.warm = Some(warm.clone());
    let image = draw(&gpu, &mut warmed, &with_warm);
    assert!(image == reference, "preloaded frame differs");

    // The frame comes before the preload: loaded on the spot, same image.
    let mut early = UiRenderer::new(&gpu, FORMAT).expect("renderer");
    let image = draw(&gpu, &mut early, &with_warm);
    assert!(image == reference, "early frame differs");
    let _ = std::fs::remove_dir_all(dir);
}
