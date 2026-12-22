// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Fast approximate anti-aliasing (docs/adr/0026-anti-aliasing-and-mipmaps.md):
// where the brightness of the four diagonal neighbours differs enough, the
// pixel is blended along the edge they suggest. Our own short form of the
// well-known technique (T. Lottes, "FXAA", 2009).

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

// Contrast below which nothing is done: this part of the brightest
// neighbour, and at least this much.
const RELATIVE_CONTRAST: f32 = 0.125;
const LEAST_CONTRAST: f32 = 0.03;
// Longest blend along the edge, in pixels.
const LONGEST: f32 = 8.0;

@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn brightness(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source, source_sampler, uv, 0.0).rgb;
}

@fragment
fn fs_fxaa(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    let middle = at(in.uv);
    let m = brightness(middle);
    let nw = brightness(at(in.uv + vec2<f32>(-1.0, -1.0) * texel));
    let ne = brightness(at(in.uv + vec2<f32>(1.0, -1.0) * texel));
    let sw = brightness(at(in.uv + vec2<f32>(-1.0, 1.0) * texel));
    let se = brightness(at(in.uv + vec2<f32>(1.0, 1.0) * texel));
    let low = min(m, min(min(nw, ne), min(sw, se)));
    let high = max(m, max(max(nw, ne), max(sw, se)));
    if (high - low < max(LEAST_CONTRAST, high * RELATIVE_CONTRAST)) {
        return vec4<f32>(middle, 1.0);
    }
    // Along the edge: across the brightness gradient.
    var along = vec2<f32>((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    let soften = max((nw + ne + sw + se) * 0.03125, 1.0 / 128.0);
    let shortest = min(abs(along.x), abs(along.y)) + soften;
    along = clamp(along / shortest, vec2<f32>(-LONGEST), vec2<f32>(LONGEST)) * texel;
    let near = 0.5 * (at(in.uv - along / 6.0) + at(in.uv + along / 6.0));
    let far = 0.5 * near + 0.25 * (at(in.uv - along * 0.5) + at(in.uv + along * 0.5));
    // The far samples crossed something else: keep to the near ones.
    let f = brightness(far);
    if (f < low || f > high) {
        return vec4<f32>(near, 1.0);
    }
    return vec4<f32>(far, 1.0);
}
