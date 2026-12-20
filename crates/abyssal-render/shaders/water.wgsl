// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Water and air (docs/specs/world-rendering.md §6.3, §6.4): the full-view
// water quad, indoor water with its surface band, and the undistorted air
// above hull water surfaces.

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    scale: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

struct Water {
    // 1 when indoor water is drawn (zoom > 0.6).
    indoor: f32,
    // Phase of the surface sines (static without a level).
    wave_pos: f32,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<uniform> water: Water;
@group(1) @binding(0) var water_copy: texture_2d<f32>;
@group(1) @binding(1) var scene: texture_2d<f32>;
@group(1) @binding(2) var bump: texture_2d<f32>;
@group(1) @binding(3) var clamp_sampler: sampler;
@group(1) @binding(4) var wrap_sampler: sampler;
@group(1) @binding(5) var point_sampler: sampler;

struct HullInstance {
    // x, top, width, height (world, Y up).
    @location(0) rect: vec4<f32>,
    @location(1) surface: f32,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) @interpolate(flat) surface: f32,
    @location(2) @interpolate(flat) hull: f32,
};

fn world_to_clip(p: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom;
    let pixel = d + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// The full-view quad: covers the screen.
@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    let pixel = uv * camera.viewport;
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.world = vec2<f32>(
        camera.position.x + (pixel.x - camera.viewport.x * 0.5) / camera.zoom,
        camera.position.y - (pixel.y - camera.viewport.y * 0.5) / camera.zoom,
    );
    out.surface = 0.0;
    out.hull = 0.0;
    return out;
}

@vertex
fn vs_hull(@builtin(vertex_index) index: u32, instance: HullInstance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let world = vec2<f32>(
        instance.rect.x + corner.x * instance.rect.z,
        instance.rect.y - corner.y * instance.rect.w,
    );
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.world = world;
    out.surface = instance.surface;
    out.hull = 1.0;
    return out;
}

// Water colour: (0.375, 0.4, 0.45) stored as bytes.
const WATER_COLOR: vec3<f32> = vec3<f32>(95.0, 102.0, 114.0) / 255.0;

// params: R/G distortion strength, B tint strength, A alpha.
fn water_sample(position: vec2<f32>, world: vec2<f32>, params: vec4<f32>) -> vec4<f32> {
    let uv = position / camera.viewport;
    // The bump pattern repeats every W/2 world units across and H/1.5 down,
    // anchored in world space.
    let bump_uv = vec2<f32>(world.x * 2.0, -world.y * 1.5) / camera.viewport;
    let b = textureSample(bump, wrap_sampler, bump_uv);
    let wave = vec2<f32>(0.01, 0.33) * camera.zoom;
    let at = uv + vec2<f32>((b.r - 0.5) * wave.x * params.r, (b.g - 0.5) * wave.y * params.g);
    let c = textureSample(water_copy, clamp_sampler, at).rgb;
    return vec4<f32>(mix(c, c * WATER_COLOR, params.b), params.a);
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    let full = vec4<f32>(0.1, 0.1, 0.5, 1.0);
    if (in.hull < 0.5) {
        return water_sample(in.position.xy, in.world, full);
    }
    if (in.world.y > in.surface) {
        // Air: the scene exactly as drawn, without distortion or tint.
        return textureSample(scene, point_sampler, in.position.xy / camera.viewport);
    }
    if (water.indoor < 0.5) {
        discard;
    }
    let x = in.world.x;
    let line = in.surface - 10.0 + 2.0 * sin(0.01 * x + water.wave_pos * 0.25)
        + 2.0 * sin(0.05 * x - water.wave_pos);
    if (in.world.y > line) {
        let t = clamp((in.surface - in.world.y) / max(in.surface - line, 0.001), 0.0, 1.0);
        let params = mix(vec4<f32>(0.5, 0.5, 0.0, 1.0), vec4<f32>(0.2, 0.1, 0.9, 1.0), t);
        return water_sample(in.position.xy, in.world, params);
    }
    return water_sample(in.position.xy, in.world, full);
}
