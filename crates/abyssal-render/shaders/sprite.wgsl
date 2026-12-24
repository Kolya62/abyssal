// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Instanced textured quads. Each instance carries its destination rectangle
// in pixels, its source rectangle in normalized texture coordinates and a
// tint colour (straight alpha).

struct Screen {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

struct Instance {
    @location(0) dst: vec4<f32>,   // x, y, width, height in pixels
    @location(1) uv: vec4<f32>,    // u, v, width, height in 0..1
    @location(2) color: vec4<f32>, // tint
    @location(3) rotation: vec4<f32>, // angle (rad), pivot x, pivot y, blend mode
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) mode: f32,
    // The part of the texture that is shown: first and last u, v.
    @location(3) @interpolate(flat) shown: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    // Two triangles as a strip: (0,0) (1,0) (0,1) (1,1).
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let unrotated = instance.dst.xy + corner * instance.dst.zw;
    // Rotation about the pivot; clockwise on screen (y points down).
    let c = cos(instance.rotation.x);
    let s = sin(instance.rotation.x);
    let d = unrotated - instance.rotation.yz;
    let pixel = instance.rotation.yz + vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
    var out: VertexOut;
    out.position = vec4<f32>(pixel / screen.size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = instance.uv.xy + corner * instance.uv.zw;
    out.color = instance.color;
    out.mode = instance.rotation.w;
    let far = instance.uv.xy + instance.uv.zw;
    out.shown = vec4<f32>(min(instance.uv.xy, far), max(instance.uv.xy, far));
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return shade(in, false);
}

// The blend mode without the glyph page mark (+ 8).
fn blend_mode(mode: f32) -> f32 {
    return select(mode, mode - 8.0, mode > 7.5);
}

// Samples per axis of a pixel at most.
const MOST: f32 = 6.0;

// The picture under a pixel. One that is shrunk has several texels there:
// they all count (docs/adr/0030-shrunk-pictures.md), but none from beside
// the shown part, where the atlas has other pictures. `weighted`: the
// colours of transparent texels do not count (straight alpha).
fn picture(in: VertexOut, weighted: bool) -> vec4<f32> {
    let texels = vec2<f32>(textureDimensions(sprite_texture));
    let across = dpdx(in.uv);
    let down = dpdy(in.uv);
    let covered = vec2<f32>(length(across * texels), length(down * texels));
    if (max(covered.x, covered.y) <= 1.1) {
        return textureSampleLevel(sprite_texture, sprite_sampler, in.uv, 0.0);
    }
    let n = clamp(ceil(covered - vec2<f32>(0.1)), vec2<f32>(1.0), vec2<f32>(MOST));
    let middle = (in.shown.xy + in.shown.zw) * 0.5;
    let low = min(in.shown.xy + 0.5 / texels, middle);
    let high = max(in.shown.zw - 0.5 / texels, middle);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < i32(n.y); y++) {
        for (var x = 0; x < i32(n.x); x++) {
            let at = (vec2<f32>(f32(x), f32(y)) + 0.5) / n - 0.5;
            let uv = clamp(in.uv + across * at.x + down * at.y, low, high);
            let c = textureSampleLevel(sprite_texture, sprite_sampler, uv, 0.0);
            sum += vec4<f32>(c.rgb * select(1.0, c.a, weighted), c.a);
        }
    }
    let count = n.x * n.y;
    if (weighted) {
        return vec4<f32>(sum.rgb / max(sum.a, 1e-5), sum.a / count);
    }
    return sum / count;
}

// The shared colour rule of both entry points (WGSL forbids calling an
// entry point from another function).
fn shade(in: VertexOut, straight: bool) -> vec4<f32> {
    let glyphs = in.mode > 7.5;
    var sampled = picture(in, straight && !glyphs);
    if (glyphs) {
        // A glyph page: coverage, and 1 where a glyph is.
        sampled = vec4<f32>(sampled.ggg, sampled.r);
    }
    let texel = sampled * in.color;
    let mode = blend_mode(in.mode);
    if (mode > 1.5 && mode < 2.5) {
        // "2× multiply" (dst × 2 × src) through the straight-alpha blend,
        // for grey sources: darkening is exact (black at 1 − v), brightening
        // blends toward white (an approximation; character-hud.md §7.4).
        let v = 2.0 * dot(texel.rgb, vec3<f32>(0.299, 0.587, 0.114));
        if (v <= 1.0) {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0 - v);
        }
        return vec4<f32>(1.0, 1.0, 1.0, min(v - 1.0, 1.0));
    }
    return texel;
}

// The GUI's entry point: the same colours, premultiplied for a
// `One, OneMinusSrcAlpha` blend, which gives straight-alpha blending for
// ordinary sprites and lets mode 3 add (XNA's additive blend: source ×
// source alpha + destination).
@fragment
fn fs_straight(in: VertexOut) -> @location(0) vec4<f32> {
    let c = shade(in, true);
    if (blend_mode(in.mode) > 2.5) {
        return vec4<f32>(c.rgb * c.a, 0.0);
    }
    return vec4<f32>(c.rgb * c.a, c.a);
}
