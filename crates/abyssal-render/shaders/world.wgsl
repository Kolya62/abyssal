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
    // Clockwise on screen (world-rendering.md §2.1).
    rotation: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(3) @binding(0) var sprite_texture: texture_2d<f32>;
@group(3) @binding(1) var sprite_sampler: sampler;
// One light this frame (light-component.md §8): animation factor a, power
// brightness b, and the colour C.
struct LightNow {
    factor: vec2<f32>,
    pad: vec2<f32>,
    color: vec4<f32>,
};
@group(1) @binding(0) var<storage, read> lights: array<LightNow>;

// Colour bytes C x b, truncated (light-component.md §8.1).
fn powered(l: LightNow) -> vec4<f32> {
    if (l.factor.y >= 1.0) {
        return l.color;
    }
    return floor(clamp(l.color * l.factor.y, vec4<f32>(0.0), vec4<f32>(1.0)) * 255.0 + 0.001) / 255.0;
}

// Moving bodies: rest centre, movement, rotation (counter-clockwise, Y up).
struct Body {
    center: vec2<f32>,
    delta: vec2<f32>,
    angle: f32,
    // Door leaf cut: fraction and axis (0 none, 1 Y, 2 X). Scalars, not a
    // vec3, so the layout is 32 bytes like the Rust side.
    crop: f32,
    crop_axis: f32,
    // How much darker its sprites are, 0 to 1.
    shade: f32,
};
@group(1) @binding(1) var<storage, read> bodies: array<Body>;
// Submarine offsets (xy): where each sub is drawn this frame relative to
// where the scene placed it (world-rendering.md §1.1, placement.rs), and how
// much darker its sprites are (z, 0 to 1).
@group(1) @binding(2) var<storage, read> subs: array<vec4<f32>>;

// The offset of a sprite's submarine (tag = load index + 1, 0 = none).
fn sub_offset(tag: f32) -> vec2<f32> {
    if (tag < 0.5) {
        return vec2<f32>(0.0, 0.0);
    }
    let i = u32(tag) - 1u;
    if (i >= arrayLength(&subs)) {
        return vec2<f32>(0.0, 0.0);
    }
    return subs[i].xy;
}

// A sprite's colour darkened with its submarine (or loose thing).
fn sub_shaded(color: vec4<f32>, tag: f32) -> vec4<f32> {
    if (tag < 0.5 || u32(tag) - 1u >= arrayLength(&subs)) {
        return color;
    }
    return vec4<f32>(color.rgb * (1.0 - subs[u32(tag) - 1u].z), color.a);
}

struct Instance {
    @location(0) pivot: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(6) light: f32,
    @location(7) body: f32,
    @location(9) sub: f32,
    @location(4) src: vec4<f32>,
    @location(5) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

// The camera rotation applied to an offset from the view centre (Y down).
fn rotate_view(d: vec2<f32>) -> vec2<f32> {
    let c = cos(camera.rotation);
    let s = sin(camera.rotation);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
}

// World point (Y up) to clip space.
fn world_to_clip(p: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(p.x - camera.position.x, camera.position.y - p.y) * camera.zoom * camera.scale;
    let pixel = rotate_view(d) + camera.viewport * 0.5;
    return vec4<f32>(pixel / camera.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    // Door leaves (map-entity-prefabs.md §4.8): the source rect is cut by
    // the open amount along the leaf's axis; the remaining part keeps the
    // leaf's anchor, so the leaf slides into its frame.
    var extent = vec2<f32>(1.0, 1.0);
    var skip = vec2<f32>(0.0, 0.0);
    if (instance.body > 0.5) {
        let door = bodies[u32(instance.body) - 1u];
        let cut = clamp(door.crop, 0.0, 1.0);
        if (door.crop_axis > 1.5) {
            extent.x = 1.0 - cut;
            skip.x = cut;
        } else if (door.crop_axis > 0.5) {
            extent.y = 1.0 - cut;
            skip.y = cut;
        }
    }
    // A mirrored leaf slides the other way: the same texels go, the rest
    // stays at the far end.
    let mirrored = instance.src.zw < vec2<f32>(0.0, 0.0);
    let shift = select(vec2<f32>(0.0, 0.0), skip, mirrored);
    skip = select(skip, vec2<f32>(0.0, 0.0), mirrored);
    let local = instance.offset + (shift + corner * extent) * instance.size;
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
    // Then with its submarine.
    world = world + sub_offset(instance.sub);
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: VertexOut;
    out.position = world_to_clip(world);
    out.uv = (instance.src.xy + (skip + corner * extent) * instance.src.zw) / dims;
    var color = sub_shaded(instance.color, instance.sub);
    if (instance.body > 0.5) {
        let shade = clamp(bodies[u32(instance.body) - 1u].shade, 0.0, 1.0);
        color = vec4<f32>(color.rgb * (1.0 - shade), color.a);
    }
    if (instance.light > 0.5) {
        // The light sprite drawn on the item: only the alpha x b, not
        // animated (light-component.md §9.4).
        let now = lights[u32(instance.light) - 1u];
        let a = select(now.color.a, color.a, color.a >= 0.0);
        color = vec4<f32>(now.color.rgb, a * now.factor.y);
    } else if (instance.light < -0.5) {
        // In the light map: the light's powered colour, its alpha or the
        // sprite's own x a (§9.3). A light without power is off.
        let now = lights[u32(-instance.light) - 1u];
        let c = powered(now);
        let a = select(c.a, color.a, color.a >= 0.0);
        color = vec4<f32>(c.rgb, select(0.0, a * now.factor.x, now.factor.y > 0.0));
    }
    out.color = color;
    return out;
}

// ---- damageable walls (world-rendering.md §8.1) ----

struct Wall {
    // Pivot and rotation the wall's sprites are drawn with.
    center: vec2<f32>,
    rotation: f32,
    // 1 if the sections run along X, else along Y.
    horizontal: f32,
    // Its sections in `sections` / `damage`.
    base: u32,
    count: u32,
    pad0: u32,
    pad1: u32,
};
@group(2) @binding(0) var<storage, read> walls: array<Wall>;
// Section extent along the wall axis (world, unrotated): start, end.
@group(2) @binding(1) var<storage, read> sections: array<vec2<f32>>;
// Damage ÷ max health per section.
@group(2) @binding(2) var<storage, read> damage: array<f32>;
@group(2) @binding(3) var stencil: texture_2d<f32>;
@group(2) @binding(4) var stencil_sampler: sampler;

struct WallInstance {
    @location(0) pivot: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(6) light: f32,
    @location(7) body: f32,
    @location(8) wall: f32,
    @location(9) sub: f32,
    @location(4) src: vec4<f32>,
    @location(5) color: vec4<f32>,
};

struct WallOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec2<f32>,
    @location(3) @interpolate(flat) wall: f32,
};

@vertex
fn vs_wall(@builtin(vertex_index) index: u32, instance: WallInstance) -> WallOut {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let local = instance.offset + corner * instance.size;
    let c = cos(instance.rotation);
    let s = sin(instance.rotation);
    let turned = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let world = instance.pivot + vec2<f32>(turned.x, -turned.y);
    let dims = vec2<f32>(textureDimensions(sprite_texture));
    var out: WallOut;
    // Drawn with its submarine; sections are looked up where it was built.
    out.position = world_to_clip(world + sub_offset(instance.sub));
    out.uv = (instance.src.xy + corner * instance.src.zw) / dims;
    out.color = sub_shaded(instance.color, instance.sub);
    out.world = world;
    out.wall = instance.wall;
    return out;
}

@fragment
fn fs_wall(in: WallOut) -> @location(0) vec4<f32> {
    let tex = textureSample(sprite_texture, sprite_sampler, in.uv) * in.color;
    let st = textureSample(stencil, stencil_sampler, in.uv);
    if (in.wall < 0.5) {
        return tex;
    }
    let w = walls[u32(in.wall) - 1u];
    // World → the wall's unrotated frame (inverse of the sprite rotation).
    let d = in.world - w.center;
    let yd = vec2<f32>(d.x, -d.y);
    let c = cos(-w.rotation);
    let s = sin(-w.rotation);
    let t = vec2<f32>(yd.x * c - yd.y * s, yd.x * s + yd.y * c);
    let local = w.center + vec2<f32>(t.x, -t.y);
    let along = select(local.y, local.x, w.horizontal > 0.5);
    var ratio = 0.0;
    for (var i = 0u; i < w.count; i = i + 1u) {
        let sec = sections[w.base + i];
        if (along >= sec.x && along <= sec.y) {
            ratio = damage[w.base + i];
            break;
        }
    }
    if (ratio <= 0.0) {
        return tex;
    }
    let cutoff = 0.65 * clamp(ratio, 0.0, 1.0);
    if (st.a < cutoff) {
        discard;
    }
    let alpha = min((st.a - cutoff) * 50.0, tex.a);
    let k = clamp((st.a - 1.2 * cutoff) * 200.0, 0.0, 1.0);
    return vec4<f32>(mix(st.rgb, tex.rgb, k), alpha);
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
