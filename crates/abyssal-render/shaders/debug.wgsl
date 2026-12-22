// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Debug lines (console `debugdraw`): world-space segments drawn as quads of
// a constant width in screen pixels over the finished world image.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    viewport: vec2<f32>,
    pad1: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

struct Line {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) width: f32,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// World point (Y up) to screen pixels (Y down).
fn to_pixel(p: vec2<f32>) -> vec2<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom;
    let c = cos(camera.rotation);
    let s = sin(camera.rotation);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c) + camera.viewport * 0.5;
}

@vertex
fn vs_line(@builtin(vertex_index) index: u32, line: Line) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let pa = to_pixel(line.a);
    let pb = to_pixel(line.b);
    let d = pb - pa;
    let len = length(d);
    var dir = vec2<f32>(1.0, 0.0);
    if (len > 0.0001) {
        dir = d / len;
    }
    let normal = vec2<f32>(-dir.y, dir.x);
    let half_width = max(line.width, 1.0) * 0.5;
    // Square caps: each end reaches half a width past its point, so the
    // corners of outlines close.
    let along = mix(pa - dir * half_width, pb + dir * half_width, corner.x);
    let pixel = along + normal * (corner.y * 2.0 - 1.0) * half_width;
    var out: VertexOut;
    out.position = vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.color = line.color;
    return out;
}

@fragment
fn fs_line(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}
