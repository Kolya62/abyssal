// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Full-screen passes: copies, wall black-out, light map multiply and the
// chromatic aberration post-process (docs/specs/world-rendering.md §3.2, §7).

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Post {
    // Radial distortion strength per channel (R, G, B).
    aberration: vec4<f32>,
};
@group(1) @binding(0) var<uniform> post: Post;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    // One triangle covering the screen.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_copy(in: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(source, source_sampler, in.uv);
}

// Only where the source is opaque (it writes depth, no colour).
@fragment
fn fs_opaque(in: VertexOut) -> @location(0) vec4<f32> {
    if (textureSample(source, source_sampler, in.uv).a < 1.0) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

// Black with the source's alpha (walls blacked out in the light map).
@fragment
fn fs_black(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, textureSample(source, source_sampler, in.uv).a);
}

fn radial(uv: vec2<f32>, k: f32) -> vec2<f32> {
    let c = uv - vec2<f32>(0.5, 0.5);
    let d = k * dot(c, c);
    return uv + (d * d + d) * c;
}

@fragment
fn fs_aberration(in: VertexOut) -> @location(0) vec4<f32> {
    let r = textureSample(source, source_sampler, radial(in.uv, post.aberration.x)).r;
    let g = textureSample(source, source_sampler, radial(in.uv, post.aberration.y)).g;
    let b = textureSample(source, source_sampler, radial(in.uv, post.aberration.z)).b;
    return vec4<f32>(r, g, b, 1.0);
}
