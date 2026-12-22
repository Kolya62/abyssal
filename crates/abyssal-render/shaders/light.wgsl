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
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var light_texture: texture_2d<f32>;
@group(1) @binding(1) var light_sampler: sampler;
// One light this frame (light-component.md §8): animation factor a, power
// brightness b, and the colour C.
struct LightNow {
    factor: vec2<f32>,
    pad: vec2<f32>,
    color: vec4<f32>,
};
@group(2) @binding(0) var<storage, read> lights: array<LightNow>;

// Colour bytes C x b, truncated (light-component.md §8.1).
fn powered(l: LightNow) -> vec4<f32> {
    if (l.factor.y >= 1.0) {
        return l.color;
    }
    return floor(clamp(l.color * l.factor.y, vec4<f32>(0.0), vec4<f32>(1.0)) * 255.0 + 0.001) / 255.0;
}

// The camera rotation applied to an offset from the view centre (Y down).
fn rotate_view(d: vec2<f32>) -> vec2<f32> {
    let c = cos(camera.rotation);
    let s = sin(camera.rotation);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
}

// World position to clip space (Y up in the world, down on screen).
fn to_clip(world: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(world.x - camera.position.x, camera.position.y - world.y) * camera.zoom * camera.scale;
    let pixel = rotate_view(d) + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// ---- lights without shadows ----

struct LightInstance {
    @location(0) position: vec2<f32>,
    @location(1) range: f32,
    // Index of the light in the light buffer.
    @location(2) index: f32,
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
    // b is folded into all colour channels (`light-component.md` §8.1)
    // and plain sprites multiply all channels by a again
    // (`world-rendering.md` §4.4): rgb x alpha scales with a^2 b^2.
    let now = lights[u32(l.index)];
    out.color = powered(now) * now.factor.x;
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
    // Texture rotation (rad, counter-clockwise).
    @location(5) rotation: f32,
    // Texture origin (0-1, V down).
    @location(7) origin: vec2<f32>,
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
    // The light texture spans 2 x range, placed at its origin and turned
    // by the light's rotation (world-rendering.md §4.4), V flipped.
    let d = v.position - v.light;
    let c = cos(v.rotation);
    let s = sin(v.rotation);
    let local = vec2<f32>(d.x * c + d.y * s, -d.x * s + d.y * c) / (2.0 * max(v.range, 1e-3));
    out.uv = vec2<f32>(v.origin.x + local.x, v.origin.y - local.y);
    out.alpha = v.alpha;
    // b is folded into all colour channels, a applied once
    // (`light-component.md` §8.3): rgb x alpha scales with a b^2.
    let now = lights[u32(v.index)];
    let lit = powered(now);
    out.color = vec4<f32>(lit.rgb * now.factor.x, lit.a);
    return out;
}

@fragment
fn fs_volume(in: VolumeOut) -> @location(0) vec4<f32> {
    let t = textureSample(light_texture, light_sampler, in.uv);
    // Only the alpha of the vertex colour falls over the rim, so the
    // additive (source alpha) blend fades linearly.
    return vec4<f32>(t.rgb * in.color.rgb * in.color.a * in.alpha, 1.0);
}
