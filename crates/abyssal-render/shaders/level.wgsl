// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Level walls and barrier strips (docs/specs/level-rendering.md §7, §8):
// textured, vertex-coloured triangles in world space (Y up). The instance
// index picks the draw's transform and colour factor. Texture coordinates
// repeat.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

struct Draw {
    offset: vec2<f32>,
    // Cosine and sine of the counter-clockwise angle.
    turn: vec2<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var wall_texture: texture_2d<f32>;
@group(1) @binding(1) var wall_sampler: sampler;
@group(2) @binding(0) var<storage, read> draws: array<Draw>;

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
fn vs_main(v: Vertex, @builtin(instance_index) index: u32) -> VertexOut {
    let d = draws[index];
    let turned = vec2<f32>(
        v.position.x * d.turn.x - v.position.y * d.turn.y,
        v.position.x * d.turn.y + v.position.y * d.turn.x,
    );
    let p = turned + d.offset;
    let flat = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom;
    let c = cos(camera.rotation);
    let s = sin(camera.rotation);
    let pixel = vec2<f32>(flat.x * c - flat.y * s, flat.x * s + flat.y * c);
    var out: VertexOut;
    out.position = vec4<f32>(pixel / (camera.viewport * 0.5) * vec2<f32>(1.0, -1.0), 0.0, 1.0);
    out.uv = v.uv;
    out.color = v.color * d.color;
    return out;
}

@fragment
fn fs_main(v: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(wall_texture, wall_sampler, v.uv) * v.color;
}
