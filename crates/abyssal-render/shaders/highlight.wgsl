// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// The highlight map (docs/specs/item-sprites.md §17.3): highlighted items
// drawn as solid-colour silhouettes, darkened inside by a blurred copy, then
// overlaid with screen-space scanlines. Only the texel alpha of a sprite
// matters; the instance colour is the parameter colour.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    // Target size ÷ screen size (light map scale).
    scale: f32,
    viewport: vec2<f32>,
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

// The camera rotation applied to an offset from the view centre (Y down).
fn rotate_view(d: vec2<f32>) -> vec2<f32> {
    let c = cos(camera.rotation);
    let s = sin(camera.rotation);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
}

fn world_to_clip(p: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom * camera.scale;
    let pixel = rotate_view(d) + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

struct Instance {
    @location(0) pivot: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(4) src: vec4<f32>,
    @location(5) color: vec4<f32>,
    // Blur distance in whole-texture UV (pass 3).
    @location(6) blur: f32,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) blur: f32,
};

@vertex
fn vs_sprite(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let local = instance.offset + corner * instance.size;
    let c = cos(instance.rotation);
    let s = sin(instance.rotation);
    // Clockwise on screen in Y-down axes, then back to Y-up world space.
    let turned = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let world = instance.pivot + vec2<f32>(turned.x, -turned.y);
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.uv = (instance.src.xy + corner * instance.src.zw) / dims;
    out.color = instance.color;
    out.blur = instance.blur;
    return out;
}

// Solid colour: the parameter colour scaled by the texel alpha.
@fragment
fn fs_solid(in: VertexOut) -> @location(0) vec4<f32> {
    let t = textureSample(sprite_texture, sprite_sampler, in.uv).a;
    return in.color * t;
}

// Solid colour blur: the parameter colour scaled by the mean texel alpha
// at the four diagonal offsets (wrapping sampler).
@fragment
fn fs_blur(in: VertexOut) -> @location(0) vec4<f32> {
    let b = in.blur;
    let s = (textureSample(sprite_texture, sprite_sampler, in.uv + vec2<f32>(b, b)).a
        + textureSample(sprite_texture, sprite_sampler, in.uv + vec2<f32>(-b, b)).a
        + textureSample(sprite_texture, sprite_sampler, in.uv + vec2<f32>(b, -b)).a
        + textureSample(sprite_texture, sprite_sampler, in.uv + vec2<f32>(-b, -b)).a) * 0.25;
    return in.color * s;
}

struct ScreenOut {
    @builtin(position) position: vec4<f32>,
};

// One triangle covering the target.
@vertex
fn vs_screen(@builtin(vertex_index) index: u32) -> ScreenOut {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: ScreenOut;
    out.position = vec4<f32>(p * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

// Scanlines: the raster texture tiled at one texel per two screen pixels
// (source rect = map size ÷ light map scale × 0.5), white × 0.5
// (`item-sprites.md` §17.3 pass 4).
@fragment
fn fs_raster(in: ScreenOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    let uv = in.position.xy * 0.5 / max(camera.scale, 0.0001) / dims;
    let t = textureSample(sprite_texture, sprite_sampler, uv);
    return t * (127.0 / 255.0);
}
