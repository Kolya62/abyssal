// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// The "video-yuv" pass: one decoded I420 picture (three R8Uint planes) to
// an Rgba8Unorm texture of the picture size. Integer BT.601 studio-range
// maths with nearest chroma, so the bytes equal the CPU reference
// (docs/specs/video-playback.md §5.1, abyssal-video's convert.rs).

@group(0) @binding(0) var plane_y: texture_2d<u32>;
@group(0) @binding(1) var plane_u: texture_2d<u32>;
@group(0) @binding(2) var plane_v: texture_2d<u32>;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
};

// A triangle that covers the whole target.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    var out: VertexOut;
    out.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return out;
}

// Arithmetic shift right by 8 (floor division by 256), then [0, 255].
fn channel(sum: i32) -> f32 {
    return f32(clamp(sum >> 8u, 0, 255)) / 255.0;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    let chroma = p / 2;
    let c = i32(textureLoad(plane_y, p, 0).r) - 16;
    let d = i32(textureLoad(plane_u, chroma, 0).r) - 128;
    let e = i32(textureLoad(plane_v, chroma, 0).r) - 128;
    return vec4<f32>(
        channel(298 * c + 409 * e + 128),
        channel(298 * c - 100 * d - 208 * e + 128),
        channel(298 * c + 516 * d + 128),
        1.0,
    );
}
