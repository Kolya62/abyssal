// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `video-yuv` pass against the CPU reference of
//! `docs/specs/video-playback.md` §5.1 on every (Y, U, V) combination, byte
//! for byte (`docs/adr/0022-video-playback.md`, "Testing"). Needs a Vulkan
//! GPU, so ignored by default:
//! `cargo test -p abyssal-render --test video_gpu -- --ignored`.

use abyssal_render::{GpuContext, VideoConverter, YuvPlanes, read_rgba};
use abyssal_video::convert::yuv_to_rgba;

/// 4096 × 4096 pixels: every (U, V) pair owns 64 chroma samples whose 2 × 2
/// luma blocks hold Y = 0…255.
const SIDE: u32 = 4096;

#[test]
#[ignore = "needs a Vulkan GPU"]
fn gpu_conversion_matches_the_cpu_reference() {
    let gpu = GpuContext::headless().expect("Vulkan GPU");
    let side = SIDE as usize;
    let cside = side / 2;
    let mut y = vec![0u8; side * side];
    let mut u = vec![0u8; cside * cside];
    let mut v = vec![0u8; cside * cside];
    for c in 0..cside * cside {
        let pair = c / 64;
        u[c] = (pair >> 8) as u8;
        v[c] = (pair & 255) as u8;
        let (cx, cy) = (c % cside, c / cside);
        for sub in 0..4 {
            let (px, py) = (2 * cx + sub % 2, 2 * cy + sub / 2);
            y[py * side + px] = ((c % 64) * 4 + sub) as u8;
        }
    }
    let converter = VideoConverter::new(&gpu);
    let target = converter.create_target(&gpu, SIDE, SIDE);
    // Starts opaque black.
    let black = read_rgba(&gpu, &target.output().texture).expect("readback");
    assert!(black.chunks(4).all(|p| p == [0, 0, 0, 255]));
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let planes = YuvPlanes {
        width: SIDE,
        height: SIDE,
        y: &y,
        u: &u,
        v: &v,
    };
    assert!(converter.convert(&gpu, &mut encoder, &target, planes));
    gpu.queue.submit([encoder.finish()]);
    let rgba = read_rgba(&gpu, &target.output().texture).expect("readback");
    let mut seen = vec![false; 1 << 24];
    for py in 0..side {
        for px in 0..side {
            let c = (py / 2) * cside + px / 2;
            let (yy, uu, vv) = (y[py * side + px], u[c], v[c]);
            let at = (py * side + px) * 4;
            assert_eq!(
                &rgba[at..at + 4],
                &yuv_to_rgba(yy, uu, vv),
                "Y {yy} U {uu} V {vv} at ({px}, {py})"
            );
            seen[(usize::from(yy) << 16) | (usize::from(uu) << 8) | usize::from(vv)] = true;
        }
    }
    assert!(seen.iter().all(|s| *s), "every combination tested");
}
