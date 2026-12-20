// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// World sprites: instanced quads placed in world space (Y up) and drawn
// through the camera (docs/specs/world-rendering.md §2.1). Each instance has
// a pivot, a local rectangle around it in screen axes (Y down), a clockwise
// rotation and a source rectangle in texels (negative size = mirrored).

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    // Target size ÷ screen size (light map scale).
    scale: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;
// Light brightness this frame (light sprites follow their light).
@group(2) @binding(0) var<storage, read> brightness: array<f32>;

// Moving bodies: rest centre, movement, rotation (counter-clockwise, Y up).
struct Body {
    center: vec2<f32>,
    delta: vec2<f32>,
    angle: f32,
    // Scalars, not a vec3, so the layout is 32 bytes like the Rust side.
    pad0: f32,
    pad1: f32,
    pad2: f32,
};
@group(2) @binding(1) var<storage, read> bodies: array<Body>;

struct Instance {
    @location(0) pivot: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(6) light: f32,
    @location(7) body: f32,
    @location(4) src: vec4<f32>,
    @location(5) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

// World point (Y up) to clip space.
fn world_to_clip(p: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom * camera.scale;
    let pixel = d + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let local = instance.offset + corner * instance.size;
    let c = cos(instance.rotation);
    let s = sin(instance.rotation);
    // Clockwise on screen in Y-down axes.
    let turned = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    // Back to Y-up world space.
    var world = instance.pivot + vec2<f32>(turned.x, -turned.y);
    if (instance.body > 0.5) {
        let b = bodies[u32(instance.body) - 1u];
        let bc = cos(b.angle);
        let bs = sin(b.angle);
        let rel = world - b.center;
        world = b.center + b.delta + vec2<f32>(rel.x * bc - rel.y * bs, rel.x * bs + rel.y * bc);
    }
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.uv = (instance.src.xy + corner * instance.src.zw) / dims;
    var color = instance.color;
    if (instance.light > 0.5) {
        color = color * brightness[u32(instance.light) - 1u];
    } else if (instance.light < -0.5) {
        color.a = color.a * brightness[u32(-instance.light) - 1u];
    }
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
}

// Additive light sprites: colour scaled by alpha, added.
@fragment
fn fs_additive(in: VertexOut) -> @location(0) vec4<f32> {
    let c = textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
    return vec4<f32>(c.rgb * c.a, 1.0);
}
