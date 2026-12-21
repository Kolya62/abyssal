// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Level wall meshes (docs/specs/level-generation.md §19): textured,
// vertex-coloured triangles in world space (Y up), drawn into the
// background target. Texture coordinates repeat (position ÷ texture size
// for the inner wall, wrapped angles for the edge strips).

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    pad0: f32,
    viewport: vec2<f32>,
    // Where the level is drawn relative to the simulation's world (the
    // view's submarine frame shift).
    offset: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var wall_texture: texture_2d<f32>;
@group(1) @binding(1) var wall_sampler: sampler;

struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(v: Vertex) -> VertexOut {
    let p = v.position + camera.offset;
    let pixel = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom;
    let ndc = vec2<f32>(pixel.x / (camera.viewport.x * 0.5), -pixel.y / (camera.viewport.y * 0.5));
    var out: VertexOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(v: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(wall_texture, wall_sampler, v.uv) * v.color;
}
