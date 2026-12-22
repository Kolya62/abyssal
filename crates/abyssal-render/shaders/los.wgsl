// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Line of sight (docs/specs/world-rendering.md §5): wall centre-line
// segments extruded away from the eye darken the LOS texture; the overlay
// then shows the background target, tinted, where sight is blocked.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    scale: f32,
    viewport: vec2<f32>,
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    pad: f32,
};

struct Los {
    // Eye position (world) and alpha.
    eye: vec4<f32>,
    // Colour of hidden areas.
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<uniform> los: Los;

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

@vertex
fn vs_shadow(@builtin(vertex_index) index: u32, @location(0) segment: vec4<f32>) -> @builtin(position) vec4<f32> {
    let a = segment.xy;
    let b = segment.zw;
    let eye = los.eye.xy;
    var p = a;
    if (index == 1u) { p = b; }
    if (index == 2u) { p = a + normalize(a - eye) * 9000.0; }
    if (index == 3u) { p = b + normalize(b - eye) * 9000.0; }
    return world_to_clip(p);
}

@fragment
fn fs_shadow() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

// Penumbra wedges at segment ends: apex at the end, far edge 9000 units out
// between the ray from an eye moved 20 units outward and one moved 1 unit
// inward (§5.2 step 4).
@group(1) @binding(0) var penumbra_texture: texture_2d<f32>;
@group(1) @binding(1) var penumbra_sampler: sampler;

struct WedgeOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_penumbra(@builtin(vertex_index) index: u32, @location(0) ends: vec4<f32>) -> WedgeOut {
    let e = ends.xy;
    let other = ends.zw;
    let eye = los.eye.xy;
    let to_end = normalize(e - eye);
    // Sideways direction pointing away from the rest of the segment.
    var side = vec2<f32>(-to_end.y, to_end.x);
    if (dot(side, other - e) > 0.0) { side = -side; }
    var out: WedgeOut;
    if (index == 0u) {
        out.position = world_to_clip(e);
        out.uv = vec2<f32>(0.0, 1.0);
    } else if (index == 1u) {
        // The eye moved 20 units toward the segment: the ray tilts outward.
        let outer = normalize(e - (eye - side * 20.0));
        out.position = world_to_clip(e + outer * 9000.0);
        out.uv = vec2<f32>(0.05, 0.0);
    } else {
        let inner = normalize(e - (eye + side * 1.0));
        out.position = world_to_clip(e + inner * 9000.0);
        out.uv = vec2<f32>(1.0, 0.0);
    }
    return out;
}

@fragment
fn fs_penumbra(in: WedgeOut) -> @location(0) vec4<f32> {
    let a = textureSample(penumbra_texture, penumbra_sampler, in.uv).a;
    return vec4<f32>(0.0, 0.0, 0.0, a);
}

@group(1) @binding(0) var los_texture: texture_2d<f32>;
@group(1) @binding(1) var background: texture_2d<f32>;
@group(1) @binding(2) var point_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_overlay(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_overlay(in: VertexOut) -> @location(0) vec4<f32> {
    let o = 0.005;
    let visible = (textureSample(los_texture, point_sampler, in.uv + vec2<f32>(o, o)).r
        + textureSample(los_texture, point_sampler, in.uv - vec2<f32>(o, o)).r
        + textureSample(los_texture, point_sampler, in.uv + vec2<f32>(o, -o)).r
        + textureSample(los_texture, point_sampler, in.uv - vec2<f32>(o, -o)).r) * 0.25;
    let bg = textureSample(background, point_sampler, in.uv).rgb;
    return vec4<f32>(bg * los.color.rgb, (1.0 - visible) * los.eye.z);
}
