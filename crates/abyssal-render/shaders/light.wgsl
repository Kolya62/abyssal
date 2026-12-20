// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Lights in the light map (docs/specs/world-rendering.md §4.4, docs/adr/0016).
// Lights without shadows are additive sprites of their texture. Shadow-casting
// lights are light volumes: a mesh built on the CPU from the light's
// visibility polygon (a fan, opaque) and its soft rim (fading to transparent
// outward), textured with the light texture around the light.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    scale: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var light_texture: texture_2d<f32>;
@group(1) @binding(1) var light_sampler: sampler;
@group(2) @binding(0) var<storage, read> brightness: array<f32>;

// World position to clip space (Y up in the world, down on screen).
fn to_clip(world: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(world.x - camera.position.x, camera.position.y - world.y) * camera.zoom * camera.scale;
    let pixel = d + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// ---- lights without shadows ----

struct LightInstance {
    @location(0) position: vec2<f32>,
    @location(1) range: f32,
    // Index of the light in the brightness buffer.
    @location(2) index: f32,
    @location(3) color: vec4<f32>,
    // Texture origin (0-1, V down) and rotation (rad, counter-clockwise).
    @location(4) origin: vec2<f32>,
    @location(5) rotation: f32,
};

struct LightOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_light(@builtin(vertex_index) index: u32, l: LightInstance) -> LightOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    // The texture spans 2 x range, placed at its origin and rotated
    // (`world-rendering.md` §4.4, lights without shadows).
    let local = (corner - l.origin) * vec2<f32>(2.0 * l.range, -2.0 * l.range);
    let c = cos(l.rotation);
    let s = sin(l.rotation);
    let world = l.position + vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    var out: LightOut;
    out.position = to_clip(world);
    out.uv = corner;
    // Plain additive sprites scale with the square of the brightness
    // (`world-rendering.md` §4.4).
    let b = brightness[u32(l.index)];
    out.color = l.color * (b * b);
    return out;
}

@fragment
fn fs_light(in: LightOut) -> @location(0) vec4<f32> {
    let t = textureSample(light_texture, light_sampler, in.uv);
    return vec4<f32>(t.rgb * in.color.rgb * in.color.a, 1.0);
}

// ---- light volumes ----

struct VolumeVertex {
    @location(0) position: vec2<f32>,
    @location(1) light: vec2<f32>,
    @location(2) range: f32,
    // Vertex colour: 1 inside the polygon, 0 on the rim's outer edge.
    @location(3) alpha: f32,
    @location(4) index: f32,
    @location(5) color: vec4<f32>,
};

struct VolumeOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_volume(v: VolumeVertex) -> VolumeOut {
    var out: VolumeOut;
    out.position = to_clip(v.position);
    // The light texture spans the light's range around it, V flipped.
    let offset = (v.position - v.light) / (2.0 * max(v.range, 1e-3));
    out.uv = vec2<f32>(0.5 + offset.x, 0.5 - offset.y);
    out.alpha = v.alpha;
    // Shadowed volumes scale with the brightness itself.
    out.color = v.color * brightness[u32(v.index)];
    return out;
}

@fragment
fn fs_volume(in: VolumeOut) -> @location(0) vec4<f32> {
    let t = textureSample(light_texture, light_sampler, in.uv);
    // The vertex colour multiplies both the colour and the alpha of the
    // additive (source alpha) blend, so the rim fades with its square.
    let fade = in.alpha * in.alpha;
    return vec4<f32>(t.rgb * in.color.rgb * in.color.a * fade, 1.0);
}
