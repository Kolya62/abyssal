// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Lights and their shadow masks (docs/adr/0010, docs/specs/world-rendering.md
// §4.4). Shadow masks live in an atlas: each shadow-casting light owns a
// tile that maps its square (light ± range) in world space. Occluder edges
// that face the light are extruded away from it and write the darkness
// behind them, with the original's 25-unit soft rim.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    scale: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

// ---- shadow masks ----

struct EdgeInstance {
    // Light position and half-size of its square.
    @location(0) light: vec3<f32>,
    // Edge end points.
    @location(1) edge: vec4<f32>,
    // Tile rectangle in the atlas, in clip space: x0, y0, x1, y1.
    @location(2) tile: vec4<f32>,
};

struct EdgeOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) @interpolate(flat) edge: vec4<f32>,
    @location(2) @interpolate(flat) light: vec2<f32>,
    @location(3) @interpolate(flat) tile: vec4<f32>,
};

@vertex
fn vs_edge(@builtin(vertex_index) index: u32, e: EdgeInstance) -> EdgeOut {
    let a = e.edge.xy;
    let b = e.edge.zw;
    let far = e.light.z * 4.0;
    // Corners: a, b, a extruded, b extruded.
    var p = a;
    if (index == 1u) { p = b; }
    if (index == 2u) { p = a + normalize(a - e.light.xy) * far; }
    if (index == 3u) { p = b + normalize(b - e.light.xy) * far; }
    // Light square → tile.
    let rel = (p - e.light.xy) / e.light.z * 0.5 + vec2<f32>(0.5, 0.5);
    var out: EdgeOut;
    let xy = mix(e.tile.xy, e.tile.zw, vec2<f32>(rel.x, 1.0 - rel.y));
    out.position = vec4<f32>(xy, 0.0, 1.0);
    out.world = p;
    out.edge = e.edge;
    out.light = e.light.xy;
    out.tile = e.tile;
    return out;
}

@fragment
fn fs_edge(in: EdgeOut) -> @location(0) vec4<f32> {
    // Keep writes inside the light's tile.
    let ndc = vec2<f32>(
        in.position.x / f32(ATLAS) * 2.0 - 1.0,
        1.0 - in.position.y / f32(ATLAS) * 2.0,
    );
    if (ndc.x < in.tile.x || ndc.x > in.tile.z || ndc.y > in.tile.y || ndc.y < in.tile.w) {
        discard;
    }
    let a = in.edge.xy;
    let b = in.edge.zw;
    let dir = normalize(b - a);
    var n = vec2<f32>(-dir.y, dir.x);
    // Make the normal point away from the light.
    if (dot(n, a - in.light) < 0.0) { n = -n; }
    let behind = dot(in.world - a, n);
    let t = clamp(behind / 25.0, 0.0, 1.0);
    let lit = (1.0 - t) * (1.0 - t);
    return vec4<f32>(1.0 - lit, 0.0, 0.0, 1.0);
}

// Atlas size in pixels (replaced when the pipeline is built).
const ATLAS: u32 = 4096u;

// ---- lights ----

@group(1) @binding(0) var light_texture: texture_2d<f32>;
@group(1) @binding(1) var light_sampler: sampler;
@group(2) @binding(0) var mask: texture_2d<f32>;
@group(2) @binding(1) var mask_sampler: sampler;
@group(3) @binding(0) var<storage, read> brightness: array<f32>;

struct LightInstance {
    @location(0) position: vec2<f32>,
    @location(1) range: f32,
    // 1 if it has a shadow mask tile.
    @location(2) shadowed: f32,
    @location(3) color: vec4<f32>,
    // Tile in the atlas, in uv: u0, v0, u1, v1.
    @location(4) tile: vec4<f32>,
    // Index of the light in the scene (for the brightness).
    @location(5) pad_index: f32,
};

struct LightOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) shadowed: f32,
    @location(3) @interpolate(flat) tile: vec4<f32>,
};

@vertex
fn vs_light(@builtin(vertex_index) index: u32, l: LightInstance) -> LightOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let world = l.position + (corner * 2.0 - vec2<f32>(1.0, 1.0)) * vec2<f32>(l.range, -l.range);
    let d = vec2<f32>(world.x - camera.position.x, camera.position.y - world.y) * camera.zoom * camera.scale;
    let pixel = d + camera.viewport * 0.5;
    var out: LightOut;
    out.position = vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = corner;
    // Shadowed volumes scale with the brightness, plain additive sprites
    // with its square (`world-rendering.md` §4.4).
    let b = brightness[u32(l.pad_index)];
    out.color = l.color * select(b * b, b, l.shadowed > 0.5);
    out.shadowed = l.shadowed;
    out.tile = l.tile;
    return out;
}

@fragment
fn fs_light(in: LightOut) -> @location(0) vec4<f32> {
    let t = textureSample(light_texture, light_sampler, in.uv);
    let m = textureSample(mask, mask_sampler, mix(in.tile.xy, in.tile.zw, in.uv)).r;
    let shade = select(1.0, 1.0 - m, in.shadowed > 0.5);
    return vec4<f32>(t.rgb * in.color.rgb * in.color.a * shade, 1.0);
}
