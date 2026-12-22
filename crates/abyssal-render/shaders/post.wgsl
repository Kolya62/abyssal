// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Health-driven screen effects (docs/specs/world-rendering.md §3.2 steps 16–17,
// §7; docs/specs/character-hud.md §8): the grain over the composed image, the
// post-process combining blur, chromatic aberration and distortion, and the
// full-screen overlays of the health HUD.

struct Fx {
    // Radial distortion strength per channel (R, G, B); 0 = exact.
    aberration: vec4<f32>,
    // x: blur tap distance (uv), y: distortion scale, zw: distortion uv offset.
    params: vec4<f32>,
    // Grain colour (rgb) and unused alpha.
    grain_color: vec4<f32>,
    // x: grain intensity, y: seed of this frame.
    grain: vec4<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> VertexOut {
    // One triangle covering the screen.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

// --- Grain (step 16) -------------------------------------------------------

@group(0) @binding(0) var<uniform> grain_fx: Fx;

// A per-pixel pseudo-random value in 0..1: the common one-line sine hash.
// Matches original behaviour: the seed (0..1) scales the direction, so a
// small seed gives visible streaks for a frame.
fn noise(uv: vec2<f32>, seed: f32) -> f32 {
    return fract(sin(dot(uv, vec2<f32>(12.9898, 78.233) * seed)) * 43758.5453);
}

@fragment
fn fs_grain(in: VertexOut) -> @location(0) vec4<f32> {
    let c = in.uv - vec2<f32>(0.5, 0.5);
    let n = noise(in.uv, grain_fx.grain.y);
    let alpha = clamp(grain_fx.grain.x * dot(c, c), 0.0, 1.0);
    return vec4<f32>(grain_fx.grain_color.rgb * n, alpha);
}

// --- Post-process (step 17) ------------------------------------------------

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(1) @binding(0) var<uniform> fx: Fx;
@group(2) @binding(0) var normals: texture_2d<f32>;
@group(2) @binding(1) var normals_sampler: sampler;

fn radial(uv: vec2<f32>, k: f32) -> vec2<f32> {
    let c = uv - vec2<f32>(0.5, 0.5);
    let d = k * dot(c, c);
    return uv + (d * d + d) * c;
}

// Average of four diagonal taps (distance 0 = one plain sample).
fn blurred(uv: vec2<f32>) -> vec4<f32> {
    let d = fx.params.x;
    return (textureSample(source, source_sampler, uv + vec2<f32>(d, d))
        + textureSample(source, source_sampler, uv + vec2<f32>(-d, d))
        + textureSample(source, source_sampler, uv + vec2<f32>(d, -d))
        + textureSample(source, source_sampler, uv + vec2<f32>(-d, -d))) * 0.25;
}

@fragment
fn fs_post(in: VertexOut) -> @location(0) vec4<f32> {
    // Distortion moves the sampling point by the normal map; then each
    // channel is sampled at its radially distorted point through the blur.
    let offset = fx.params.zw;
    let n = (textureSample(normals, normals_sampler, in.uv + offset)
        + textureSample(normals, normals_sampler, in.uv - 2.0 * offset)) * 0.5;
    let uv = in.uv + (n.rg - vec2<f32>(0.5, 0.5)) * fx.params.y;
    let r = blurred(radial(uv, fx.aberration.x)).r;
    let g = blurred(radial(uv, fx.aberration.y)).g;
    let b = blurred(radial(uv, fx.aberration.z)).b;
    return vec4<f32>(r, g, b, 1.0);
}

// --- Health HUD overlays ---------------------------------------------------

struct OverlayIn {
    // Source rectangle in uv: u0, v0, u1, v1.
    @location(0) src: vec4<f32>,
    // x: alpha.
    @location(1) params: vec4<f32>,
};

struct OverlayOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
};

@vertex
fn vs_overlay(@builtin(vertex_index) index: u32, inst: OverlayIn) -> OverlayOut {
    // A strip quad stretched over the whole screen.
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    var out: OverlayOut;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.src.xy, inst.src.zw, corner);
    out.alpha = inst.params.x;
    return out;
}

@group(0) @binding(0) var overlay: texture_2d<f32>;
@group(0) @binding(1) var overlay_sampler: sampler;

@fragment
fn fs_overlay(in: OverlayOut) -> @location(0) vec4<f32> {
    let c = textureSample(overlay, overlay_sampler, in.uv);
    return vec4<f32>(c.rgb, c.a * in.alpha);
}
