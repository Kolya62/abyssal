// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Characters (docs/specs/character-rendering.md): limb sprite quads with the
// threshold tint through a tint mask (§5.4) and solid silhouettes (§10.1),
// and deformable sprite meshes whose vertices follow a deformation grid
// (§6.2, §6.5).

struct Camera {
    position: vec2<f32>,
    zoom: f32,
    scale: f32,
    viewport: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

fn world_to_clip(p: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom * camera.scale;
    let pixel = d + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    // 0 plain, 1 tint mask, 2 solid.
    @location(2) @interpolate(flat) mode: f32,
};

// Shading shared by quads and meshes. `mask` is the tint mask texel.
fn shade(base: vec4<f32>, mask: vec4<f32>, color: vec4<f32>, mode: f32) -> vec4<f32> {
    if (mode > 1.5) {
        return color * base.a;
    }
    if (mode > 0.5) {
        // Masked areas take the colour, bright texels pushed toward white;
        // unmasked areas keep the texture colour (§5.4).
        let hl = clamp((base.rgb - vec3<f32>(0.6)) * 0.8, vec3<f32>(0.0), vec3<f32>(1.0));
        let t = clamp(base.rgb * color.rgb + hl, vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(t * mask.rgb + base.rgb * (vec3<f32>(1.0) - mask.rgb), base.a * color.a);
    }
    return base * color;
}

// ---- quads ----

@group(2) @binding(0) var mask_texture: texture_2d<f32>;
@group(2) @binding(1) var mask_sampler: sampler;

struct Instance {
    @location(0) pivot: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(4) src: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) mode: f32,
};

@vertex
fn vs_sprite(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let local = instance.offset + corner * instance.size;
    let c = cos(instance.rotation);
    let s = sin(instance.rotation);
    let turned = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let world = instance.pivot + vec2<f32>(turned.x, -turned.y);
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.uv = (instance.src.xy + corner * instance.src.zw) / dims;
    out.color = instance.color;
    out.mode = instance.mode;
    return out;
}

@fragment
fn fs_sprite(in: VertexOut) -> @location(0) vec4<f32> {
    let base = textureSample(sprite_texture, sprite_sampler, in.uv);
    let mask = textureSample(mask_texture, mask_sampler, in.uv);
    return shade(base, mask, in.color, in.mode);
}

// ---- deformable meshes ----

@group(2) @binding(2) var<storage, read> grids: array<vec2<f32>>;

struct Mesh {
    @location(0) position: vec2<f32>,
    @location(1) rotation: f32,
    @location(2) mirror: f32,
    @location(3) scale: vec2<f32>,
    @location(4) origin: vec2<f32>,
    @location(5) src: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) cells: vec2<f32>,
    @location(8) grid_res: vec2<f32>,
    @location(9) grid_base: f32,
    @location(10) mode: f32,
};

fn grid_at(base: u32, res: vec2<u32>, x: u32, y: u32) -> vec2<f32> {
    return grids[base + min(y, res.y - 1u) * res.x + min(x, res.x - 1u)];
}

// Bilinear sample of the deformation grid at a normalized mesh position.
fn deform(m: Mesh, n: vec2<f32>) -> vec2<f32> {
    if (m.grid_res.x < 1.5 || m.grid_res.y < 1.5) {
        return vec2<f32>(0.0, 0.0);
    }
    let res = vec2<u32>(m.grid_res);
    let g = clamp(n, vec2<f32>(0.0), vec2<f32>(1.0)) * (m.grid_res - vec2<f32>(1.0));
    let i0 = min(vec2<u32>(floor(g)), res - vec2<u32>(1u));
    let f = g - vec2<f32>(i0);
    let base = u32(m.grid_base);
    let a = grid_at(base, res, i0.x, i0.y);
    let b = grid_at(base, res, i0.x + 1u, i0.y);
    let c = grid_at(base, res, i0.x, i0.y + 1u);
    let d = grid_at(base, res, i0.x + 1u, i0.y + 1u);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

@vertex
fn vs_mesh(@builtin(vertex_index) index: u32, m: Mesh) -> VertexOut {
    let cells = vec2<u32>(max(m.cells, vec2<f32>(1.0)));
    let cell = index / 6u;
    let k = index % 6u;
    // Two triangles per cell.
    var corner = vec2<f32>(0.0, 0.0);
    if (k == 1u || k == 3u) {
        corner = vec2<f32>(1.0, 0.0);
    } else if (k == 2u || k == 5u) {
        corner = vec2<f32>(0.0, 1.0);
    } else if (k == 4u) {
        corner = vec2<f32>(1.0, 1.0);
    }
    let cxy = vec2<f32>(f32(cell % cells.x), f32(cell / cells.x));
    // Geometric position (the grid is indexed by geometry, not texture).
    let n = (cxy + corner) / vec2<f32>(cells);
    let local = n * m.src.zw + deform(m, n) - m.origin;
    let v = vec2<f32>(local.x * m.scale.x, -local.y * m.scale.y);
    let c = cos(m.rotation);
    let s = sin(m.rotation);
    let world = m.position + vec2<f32>(v.x * c - v.y * s, v.x * s + v.y * c);
    var u = n.x;
    if (m.mirror > 0.5) {
        u = 1.0 - n.x;
    }
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.uv = (m.src.xy + vec2<f32>(u, n.y) * m.src.zw) / dims;
    out.color = m.color;
    out.mode = m.mode;
    return out;
}

@fragment
fn fs_mesh(in: VertexOut) -> @location(0) vec4<f32> {
    let base = textureSample(sprite_texture, sprite_sampler, in.uv);
    return shade(base, vec4<f32>(0.0), in.color, in.mode);
}
