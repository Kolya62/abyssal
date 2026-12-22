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
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    pad: f32,
};

struct Water {
    // 1 when indoor water is drawn (zoom > 0.6).
    indoor: f32,
    pad0: f32,
    // Shift of the bump pattern outside and inside hulls (uv).
    outdoor: vec2<f32>,
    indoors: vec2<f32>,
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

// One water column of a hull (§6.4): the drawn area and the wavy surface
// at both ends of its wave interval.
struct ColumnInstance {
    // x, top, width, height (world, Y up).
    @location(0) rect: vec4<f32>,
    // x of the wave points at both ends.
    @location(1) span: vec2<f32>,
    // Surface height at both ends.
    @location(2) surface: vec2<f32>,
    // Lower edge of the surface band at both ends.
    @location(3) band: vec2<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) @interpolate(flat) span: vec2<f32>,
    @location(2) @interpolate(flat) surface: vec2<f32>,
    @location(3) @interpolate(flat) hull: f32,
    // Hull bottom (world Y) of the column.
    @location(4) @interpolate(flat) bottom: f32,
    @location(5) @interpolate(flat) band: vec2<f32>,
};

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

// The full-view quad: covers the screen; the pattern does not turn with
// the camera.
@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    let pixel = uv * camera.viewport;
    var out: VertexOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.world = vec2<f32>(
        camera.position.x + (pixel.x - camera.viewport.x * 0.5) / (camera.zoom * camera.scale),
        camera.position.y - (pixel.y - camera.viewport.y * 0.5) / (camera.zoom * camera.scale),
    );
    out.span = vec2<f32>(0.0, 1.0);
    out.surface = vec2<f32>(0.0, 0.0);
    out.hull = 0.0;
    out.bottom = 0.0;
    out.band = vec2<f32>(0.0, 0.0);
    return out;
}

@vertex
fn vs_hull(@builtin(vertex_index) index: u32, instance: ColumnInstance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let world = vec2<f32>(
        instance.rect.x + corner.x * instance.rect.z,
        instance.rect.y - corner.y * instance.rect.w,
    );
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.world = world;
    out.span = instance.span;
    out.surface = instance.surface;
    out.hull = 1.0;
    out.bottom = instance.rect.y - instance.rect.w;
    out.band = instance.band;
    return out;
}

// Water colour: (0.375, 0.4, 0.45) stored as bytes.
const WATER_COLOR: vec3<f32> = vec3<f32>(95.0, 102.0, 114.0) / 255.0;

// params: R/G distortion strength, B tint strength, A alpha.
fn water_sample(position: vec2<f32>, world: vec2<f32>, shift: vec2<f32>, params: vec4<f32>) -> vec4<f32> {
    let uv = position / camera.viewport;
    // The bump pattern repeats every W/2 world units across and H/1.5 down,
    // anchored in world space and scrolled by the level (W, H: the window,
    // also when the world image is larger).
    let window = camera.viewport / camera.scale;
    let bump_uv = vec2<f32>(world.x * 2.0, -world.y * 1.5) / window + shift;
    let b = textureSample(bump, wrap_sampler, bump_uv);
    let wave = vec2<f32>(0.01, 0.33) * camera.zoom;
    let at = uv + vec2<f32>((b.r - 0.5) * wave.x * params.r, (b.g - 0.5) * wave.y * params.g);
    // Beyond the screen's edge the picture repeats, as in the original.
    let c = textureSample(water_copy, wrap_sampler, at).rgb;
    return vec4<f32>(mix(c, c * WATER_COLOR, params.b), params.a);
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    let full = vec4<f32>(0.1, 0.1, 0.5, 1.0);
    if (in.hull < 0.5) {
        return water_sample(in.position.xy, in.world, water.outdoor, full);
    }
    // The surface is linear between the column's two wave points.
    let t = clamp((in.world.x - in.span.x) / max(in.span.y - in.span.x, 0.001), 0.0, 1.0);
    let surface = mix(in.surface.x, in.surface.y, t);
    // Abyssal choice (world-rendering.md §15): water thinner than one screen
    // pixel is drawn as air. Otherwise the tiny wave noise of a nearly empty
    // hull flips the row above the floor between air and the distorted
    // surface band every tick, which flickers.
    let pixel = 1.0 / (camera.zoom * camera.scale);
    if (in.world.y > surface || surface - in.bottom < pixel) {
        // Air: the scene exactly as drawn, without distortion or tint.
        return textureSample(scene, point_sampler, in.position.xy / camera.viewport);
    }
    if (water.indoor < 0.5) {
        discard;
    }
    let line = mix(in.band.x, in.band.y, t);
    if (in.world.y > line) {
        let k = clamp((surface - in.world.y) / max(surface - line, 0.001), 0.0, 1.0);
        let params = mix(vec4<f32>(0.5, 0.5, 0.0, 1.0), vec4<f32>(0.2, 0.1, 0.9, 1.0), k);
        return water_sample(in.position.xy, in.world, water.indoors, params);
    }
    return water_sample(in.position.xy, in.world, water.indoors, full);
}
