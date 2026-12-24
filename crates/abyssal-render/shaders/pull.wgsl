// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// The picture bent around points (docs/specs/home-harbor/10-singularity.md
// §4): each of them draws it together or blows it up.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Pulls {
    // How many there are, and width / height of the screen.
    count: vec4<f32>,
    // Per point: place (uv), radius (part of the width), strength.
    points: array<vec4<f32>, 10>,
};
@group(1) @binding(0) var<uniform> pulls: Pulls;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_pull(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

// Where the picture at `uv` comes from with one point.
fn bent(uv: vec2<f32>, p: vec4<f32>) -> vec2<f32> {
    let aspect = vec2<f32>(1.0, pulls.count.y);
    let away = (uv - p.xy) / aspect;
    let far = length(away);
    let near = max(0.0, 1.0 - (far * far) / max(p.z * p.z, 1e-12));
    let by = near * p.w * min(near * p.z, far) / (far + 1e-6);
    return uv + away * by * aspect;
}

@fragment
fn fs_pull(in: VertexOut) -> @location(0) vec4<f32> {
    // The last one bends what the others have bent.
    var uv = in.uv;
    for (var i = i32(pulls.count.x) - 1; i >= 0; i--) {
        uv = bent(uv, pulls.points[i]);
    }
    return vec4<f32>(textureSampleLevel(source, source_sampler, uv, 0.0).rgb, 1.0);
}
