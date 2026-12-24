// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pictures of the interface that are shrunk
//! (`docs/adr/0030-shrunk-pictures.md`). Needs a Vulkan GPU, so ignored by
//! default: `cargo test -p abyssal-render --test shrunk_gpu -- --ignored`.

use abyssal_render::{
    BlendMode, GpuContext, Sprite, SpriteBatch, SpriteRenderer, Texture, read_rgba,
};

const SIDE: u32 = 64;

/// Draws one sprite over black and returns the red of every pixel.
fn draw(gpu: &GpuContext, texels: (u32, Vec<u8>), sprite: Sprite) -> Vec<u8> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut sprites = SpriteRenderer::new(gpu, format, BlendMode::Alpha);
    let (side, pixels) = texels;
    let picture = Texture::from_rgba(gpu, side, side, &pixels, "picture");
    let id = sprites.add_texture(gpu, picture);
    let mut batch = SpriteBatch::default();
    batch.push(id, sprite);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width: SIDE,
            height: SIDE,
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
        sprites.draw(gpu, &mut pass, &batch, (SIDE, SIDE));
    }
    gpu.queue.submit([encoder.finish()]);
    let rgba = read_rgba(gpu, &target).expect("read back");
    rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
}

/// A picture of `side` texels from its red and alpha.
fn picture(side: u32, texel: impl Fn(u32, u32) -> [u8; 2]) -> (u32, Vec<u8>) {
    let at = |i: u32| texel(i % side, i / side);
    let pixels = (0..side * side).flat_map(|i| {
        let [v, a] = at(i);
        [v, v, v, a]
    });
    (side, pixels.collect())
}

#[test]
#[ignore = "needs a Vulkan GPU"]
fn every_texel_of_a_shrunk_picture_counts() {
    let gpu = GpuContext::headless().expect("a graphics card");
    // One white column in three, shown at a third: every pixel has one.
    let lines = picture(192, |x, _| [if x % 3 == 0 { 255 } else { 0 }, 255]);
    let whole = Sprite::whole([0.0, 0.0, 64.0, 64.0]);
    let out = draw(&gpu, lines, whole);
    assert!(
        out.iter().all(|v| (80..=90).contains(v)),
        "{:?}",
        &out[..16]
    );

    // Two pictures side by side: nothing of the right one gets into the
    // left one.
    let two = picture(192, |x, _| [if x < 96 { 0 } else { 255 }, 255]);
    let left = Sprite {
        uv: [0.0, 0.0, 0.5, 1.0],
        ..whole
    };
    let out = draw(&gpu, two, left);
    assert!(out.iter().all(|v| *v == 0), "{:?}", &out[48..64]);

    // Transparent texels are white: they do not make the edge lighter.
    let edge = picture(192, |x, _| if x % 3 == 0 { [90, 255] } else { [255, 0] });
    let out = draw(&gpu, edge, whole);
    assert!(
        out.iter().all(|v| (27..=33).contains(v)),
        "{:?}",
        &out[..16]
    );

    // At its own size it is what it was.
    let own = picture(64, |x, y| [((x * 7 + y * 13) % 256) as u8, 255]);
    let expected: Vec<u8> = own.1.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
    assert_eq!(draw(&gpu, own, whole), expected);
}
