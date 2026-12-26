// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! GPU side of the world: targets, pipelines and the pass order of
//! `docs/specs/world-rendering.md` §3.2 for a level-less view.

use std::ops::Range;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::characters::LevelLayer;
use super::cover::{self, Cover};
use super::light_volume::{self, VolumeVertex};
use super::placement;
use super::pulls;
use super::scene_list::{SceneList, View, runs_between, texture_runs};
use super::smoothing::{AntiAliasing, ImageQuality, Smoothing};
use super::{
    BandPhase, Casters, HullView, SceneSprite, WHITE_TEXTURE, WaterColumn, WorldFrame, WorldScene,
    WorldSprite, water_columns,
};
use crate::gpu_times::GpuTimes;
use crate::{GpuContext, Texture};

pub(crate) const WORLD_SHADER: &str = include_str!("../../shaders/world.wgsl");
pub(crate) const SCREEN_SHADER: &str = include_str!("../../shaders/screen.wgsl");
pub(crate) const FXAA_SHADER: &str = include_str!("../../shaders/fxaa.wgsl");
pub(crate) const WATER_SHADER: &str = include_str!("../../shaders/water.wgsl");
pub(crate) const LIGHT_SHADER: &str = include_str!("../../shaders/light.wgsl");
pub(crate) const LOS_SHADER: &str = include_str!("../../shaders/los.wgsl");

/// How far (world units, either axis) a submarine may move from where its
/// lights, light volumes and LOS segments were placed before they are
/// placed again; sprites and water follow exactly. Keeps a welded sub's
/// sub-unit joint jitter from rebuilding light volumes every frame.
const SUB_TOLERANCE: f32 = 0.5;

/// Format of the intermediate targets (8-bit like the original's).
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct CameraUniform {
    position: [f32; 2],
    zoom: f32,
    scale: f32,
    target: [f32; 2],
    rotation: f32,
    pad: f32,
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vec4Uniform([f32; 4]);

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct WaterUniform {
    /// 1 when indoor water is drawn.
    indoor: f32,
    pad0: f32,
    /// Uv shift of the bump pattern outside and inside hulls.
    outdoor: [f32; 2],
    indoors: [f32; 2],
    pad: [f32; 2],
}

/// One light this frame (storage buffer).
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LightNow {
    /// Animation factor a, power brightness b (`light-component.md` §8).
    factor: [f32; 2],
    pad: [f32; 2],
    /// Colour C.
    color: [f32; 4],
}

/// The texture and the light (index into the light buffer) of each instance.
type LightInstances = Vec<(u32, usize)>;

/// A light drawn as a plain additive sprite (no shadows).
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LightInstance {
    position: [f32; 2],
    range: f32,
    /// Index into the light buffer.
    index: f32,
    /// Texture origin (0–1, V down).
    origin: [f32; 2],
    /// Rotation (rad, counter-clockwise).
    rotation: f32,
    pad: f32,
}

/// Light volumes (`world-rendering.md` §4.4) in one vertex buffer, one draw
/// per light.
#[derive(Debug, Default)]
struct VolumeBuffer {
    buffer: Option<wgpu::Buffer>,
    /// Vertices that fit.
    capacity: usize,
    /// Light texture, light (index into the light buffer) and vertex range
    /// per light.
    draws: Vec<(u32, usize, Range<u32>)>,
}

impl VolumeBuffer {
    /// Replaces the contents with the meshes of `volumes` (light, scene
    /// brightness index, polygon), growing the buffer when needed.
    fn write<'a>(
        &mut self,
        gpu: &GpuContext,
        volumes: impl IntoIterator<Item = (&'a super::WorldLight, usize, &'a [[f32; 2]])>,
    ) {
        let mut vertices: Vec<VolumeVertex> = Vec::new();
        self.draws.clear();
        for (light, index, polygon) in volumes {
            let first = vertices.len() as u32;
            light_volume::push_mesh(&mut vertices, light, index, polygon);
            let end = vertices.len() as u32;
            if end > first {
                self.draws.push((light.texture, index, first..end));
            }
        }
        if vertices.is_empty() {
            return;
        }
        if vertices.len() > self.capacity || self.buffer.is_none() {
            self.capacity = vertices.len().next_power_of_two();
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light volumes"),
                size: (self.capacity * size_of::<VolumeVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.buffer {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&vertices));
        }
    }
}

/// Visibility polygons of these lights against `occluders`, computed in
/// parallel; the result keeps the input order.
fn light_polygons(
    lights: &[&super::WorldLight],
    occluders: &[super::Occluder],
) -> Vec<Option<Vec<[f32; 2]>>> {
    use rayon::prelude::*;
    lights
        .par_iter()
        .map(|l| light_volume::light_polygon(l, occluders))
        .collect()
}

/// Particle quads of the current frame: one growable buffer and the
/// texture runs of each [`super::ParticleLists`] list.
#[derive(Debug, Default)]
struct ParticleBuffer {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    runs: [Vec<(u32, Range<u32>)>; super::PARTICLE_LISTS],
}

impl ParticleBuffer {
    /// Uploads this frame's lists.
    fn upload(&mut self, gpu: &GpuContext, lists: &super::ParticleLists) {
        let all = lists.all();
        let total: usize = all.iter().map(|l| l.len()).sum();
        if total > self.capacity || self.buffer.is_none() {
            self.capacity = total.next_power_of_two().max(256);
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size: (self.capacity * size_of::<WorldSprite>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let mut data: Vec<WorldSprite> = Vec::with_capacity(total);
        for (slot, list) in all.iter().enumerate() {
            self.runs[slot] = texture_runs(list.iter().map(|s| s.texture), data.len() as u32);
            data.extend(list.iter().map(|s| s.sprite));
        }
        if let Some(buffer) = &self.buffer
            && !data.is_empty()
        {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&data));
        }
    }

    /// As a sprite list view for `draw_list` (list `slot`).
    fn list(&self, slot: usize) -> SpriteListRef<'_> {
        SpriteListRef {
            buffer: self.buffer.as_ref(),
            runs: &self.runs[slot],
        }
    }
}

/// A borrowed sprite list: buffer and texture runs.
struct SpriteListRef<'a> {
    buffer: Option<&'a wgpu::Buffer>,
    runs: &'a [(u32, Range<u32>)],
}

/// Does `scene` need a new upload? A different scene object always does,
/// whatever its generation: every round's scene is built with generation 1,
/// and the render thread keeps its renderer across rounds, so comparing
/// generations alone kept drawing the first round's textures and sprite
/// lists with every later round's indices. The uploaded scene is held, so
/// its address cannot be reused by a new scene while it is compared.
pub(crate) fn scene_changed(uploaded: (u64, &Arc<WorldScene>), scene: &Arc<WorldScene>) -> bool {
    uploaded.0 != scene.generation || !Arc::ptr_eq(uploaded.1, scene)
}

/// The scene once it is on the GPU.
#[derive(Debug)]
struct Uploaded {
    generation: u64,
    scene: Arc<WorldScene>,
    lists: [SceneList; 5],
    hull_fill: SceneList,
    /// Water columns (vertex instances), how many fit and how many are
    /// drawn.
    hulls: wgpu::Buffer,
    hull_capacity: usize,
    hull_count: u32,
    /// Background lights, then the others (ranges into one buffer).
    lights: Option<wgpu::Buffer>,
    behind: Range<u32>,
    normal: Range<u32>,
    /// Texture (for bind groups) and light per instance.
    light_textures: LightInstances,
    /// Shadow-casting scene lights with their shapes (§4.4).
    shadow_lights: Vec<ShadowLight>,
    /// Their light volumes.
    volumes: VolumeBuffer,
    /// Door open amounts the volumes were built with (`Casters::door_shadows`).
    door_applied: Vec<f32>,
    /// LOS segments.
    los_segments: Option<(wgpu::Buffer, u32)>,
    /// Segment ends for the penumbra wedges: end, other end.
    los_ends: Option<(wgpu::Buffer, u32)>,
    /// [`LightNow`] per light (storage) and its bind group.
    brightness: wgpu::Buffer,
    brightness_group: wgpu::BindGroup,
    light_count: usize,
    /// This frame's per-frame lights without shadows (instances) and their
    /// textures.
    dynamic: Option<wgpu::Buffer>,
    dynamic_textures: LightInstances,
    /// How many of them (first) are background lights.
    dynamic_behind: u32,
    /// The light volumes of the per-frame lights, and what they show: light
    /// and its place among the lights of the frame.
    dynamic_volumes: VolumeBuffer,
    dynamic_drawn: Vec<(usize, super::WorldLight)>,
    /// The shapes of the per-frame lights among `occluders`: most of them
    /// (the lamps of an outpost) stay where they are.
    shapes: Vec<(super::WorldLight, Shape)>,
    /// The lights of this frame: scene, then per-frame.
    now: Vec<LightNow>,
    /// Which of them add anything to this frame.
    lit: Vec<bool>,
    /// The occluders where they are now, for per-frame lights.
    occluders: PlacedOccluders,
    /// The casters the light volumes and LOS segments were built with.
    casters: Arc<Casters>,
    /// Moving body transforms (storage) and how many fit.
    bodies: wgpu::Buffer,
    body_capacity: usize,
    /// Submarine offsets (storage, one `vec4` per sub, offset in `xy`) and
    /// how many fit (`placement.rs`).
    subs: wgpu::Buffer,
    sub_capacity: usize,
    /// The sub offsets the lights, light volumes and LOS segments were last
    /// placed with.
    sub_applied: Vec<[f32; 2]>,
    /// The scene's lights at `sub_applied`.
    placed_lights: Vec<super::WorldLight>,
    /// Each sub's shadow-caster box as built (by load index).
    caster_bounds: Vec<Option<[f32; 4]>>,
    /// The damage shader's bind group and its per-section damage buffer.
    wall_group: wgpu::BindGroup,
    wall_damage: wgpu::Buffer,
}

/// The part of the world a light reaches; `None`: nothing.
type Shape = Option<Vec<[f32; 2]>>;

/// A shadow-casting light of the scene.
#[derive(Debug)]
struct ShadowLight {
    /// Its index in the scene.
    light: usize,
    shape: Shape,
    /// Something moved since its shape was computed. That is done when the
    /// light is seen again.
    stale: bool,
}

/// Two lights at the same place reach the same: everything a shape depends
/// on besides the occluders.
fn same_shape(a: &super::WorldLight, b: &super::WorldLight) -> bool {
    a.position == b.position
        && a.range == b.range
        && a.origin == b.origin
        && a.rotation == b.rotation
}

/// Occluders at the places of their submarines and doors, with what they
/// were placed by: lamps in hands need them in every frame, and doors and
/// submarines seldom move.
#[derive(Debug, Default)]
struct PlacedOccluders {
    placed: Vec<super::Occluder>,
    casters: Option<Arc<Casters>>,
    doors: Vec<f32>,
    subs: Vec<[f32; 2]>,
}

impl PlacedOccluders {
    fn new(casters: &Arc<Casters>, doors: &[f32], subs: &[[f32; 2]]) -> Self {
        Self {
            placed: placement::placed_occluders(casters, doors, subs),
            casters: Some(Arc::clone(casters)),
            doors: doors.to_vec(),
            subs: subs.to_vec(),
        }
    }

    fn fits(&self, casters: &Arc<Casters>, doors: &[f32], subs: &[[f32; 2]]) -> bool {
        self.casters
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, casters))
            && self.doors == doors
            && self.subs == subs
    }
}

impl Uploaded {
    /// Places the occluders where doors and submarines are now. Returns
    /// whether they have changed.
    fn place_occluders(&mut self) -> bool {
        let (casters, doors, subs) = (&self.casters, &self.door_applied, &self.sub_applied);
        let changed = !self.occluders.fits(casters, doors, subs);
        if changed {
            self.occluders = PlacedOccluders::new(casters, doors, subs);
            self.shapes.clear();
        }
        changed
    }

    /// Something these shadow lights (indices into `shadow_lights`) reach has
    /// moved.
    fn mark_stale(&mut self, affected: &[usize]) {
        for &k in affected {
            self.shadow_lights[k].stale = true;
        }
    }

    fn is_lit(&self, light: usize) -> bool {
        self.lit.get(light).copied().unwrap_or(true)
    }
}

/// Does a light add anything to what `view` shows? Not when it is off or
/// black, nor when its texture cannot reach the picture.
fn lights_up(now: &LightNow, light: &super::WorldLight, view: &View) -> bool {
    let [animation, power] = now.factor;
    let [r, g, b, a] = now.color;
    if power <= 0.0 || animation == 0.0 || a <= 0.0 || (r <= 0.0 && g <= 0.0 && b <= 0.0) {
        return false;
    }
    // The texture spans twice the range from its origin, turned.
    let reach = 2.0 * light.range * std::f32::consts::SQRT_2 + 1.5 * light_volume::RIM_MITRE_MAX;
    !reach.is_finite() || view.touches(light.position, reach)
}

/// A scene texture.
#[derive(Debug)]
pub(super) enum Slot {
    /// Not referenced yet (lazy loading).
    Unloaded,
    /// On the GPU, with its bind group.
    Loaded(Texture, wgpu::BindGroup),
    /// The file could not be loaded (reported once; its sprites are skipped).
    Missing,
}

impl Slot {
    /// True until a load was tried.
    pub(super) fn is_unloaded(&self) -> bool {
        matches!(self, Self::Unloaded)
    }
}

/// How the world renderer loads textures
/// (`docs/adr/0023-texture-pipeline.md`).
#[derive(Debug, Clone)]
pub struct TextureOptions {
    /// Decoding, BC7 compression and its cache.
    pub loader: crate::TextureLoader,
    /// Load a scene texture when something first draws it (otherwise all
    /// at once when the scene arrives, as before).
    pub lazy: bool,
    /// With lazy loading: load the scene's other textures in the
    /// background, a few per frame, so later first uses do not wait.
    pub prefetch: bool,
    /// Textures decoded at once before they are uploaded and freed.
    pub chunk: usize,
}

impl Default for TextureOptions {
    fn default() -> Self {
        Self {
            loader: crate::TextureLoader::uncompressed(),
            lazy: true,
            prefetch: true,
            chunk: rayon::current_num_threads().max(1),
        }
    }
}

impl TextureOptions {
    /// The pipeline before `docs/adr/0023-texture-pipeline.md`: every scene
    /// texture decoded at once as RGBA8, then uploaded. Render checks
    /// compare against it.
    pub fn reference() -> Self {
        Self {
            loader: crate::TextureLoader::uncompressed(),
            lazy: false,
            prefetch: false,
            chunk: usize::MAX,
        }
    }
}

/// Screen-sized targets.
#[derive(Debug)]
struct Targets {
    size: (u32, u32),
    /// Size of the light, highlight and LOS maps.
    map_size: (u32, u32),
    map: Texture,
    background: Texture,
    /// What the submarine covers of the background.
    cover: Texture,
    water_copy: Texture,
    final_: Texture,
    damageable: Texture,
    lightmap: Texture,
    /// The highlight map (`item-sprites.md` §17.3).
    highlight: Texture,
    highlight_group: wgpu::BindGroup,
    /// Glow sprites of limbs (`character-rendering.md` §7).
    limb_lights: Texture,
    limb_lights_group: wgpu::BindGroup,
    los: Texture,
    los_group: wgpu::BindGroup,
    map_group: wgpu::BindGroup,
    background_group: wgpu::BindGroup,
    final_group: wgpu::BindGroup,
    damageable_group: wgpu::BindGroup,
    lightmap_group: wgpu::BindGroup,
    /// The water shader's textures: with a copy of the scene that got water
    /// particles, and with the scene itself.
    water_group: Option<[wgpu::BindGroup; 2]>,
}

/// Draws world frames.
#[derive(Debug)]
pub struct WorldRenderer {
    texture_layout: wgpu::BindGroupLayout,
    storage_layout: wgpu::BindGroupLayout,
    /// Wall table, sections, damage and stencil for the damage shader.
    wall_layout: wgpu::BindGroupLayout,
    water_layout: wgpu::BindGroupLayout,
    los_layout: wgpu::BindGroupLayout,
    los_buffer: wgpu::Buffer,
    los_uniform_group: wgpu::BindGroup,
    los_shadow: wgpu::RenderPipeline,
    los_penumbra: wgpu::RenderPipeline,
    los_overlay: wgpu::RenderPipeline,
    linear: wgpu::Sampler,
    point: wgpu::Sampler,
    wrap: wgpu::Sampler,
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    light_camera_buffer: wgpu::Buffer,
    light_camera_group: wgpu::BindGroup,
    water_buffer: wgpu::Buffer,
    water_uniform_group: wgpu::BindGroup,
    post_buffer: wgpu::Buffer,
    post_group: wgpu::BindGroup,
    sprite_alpha: wgpu::RenderPipeline,
    /// Damageable walls through the damage shader (§8.1).
    sprite_wall: wgpu::RenderPipeline,
    sprite_additive: wgpu::RenderPipeline,
    sprite_replace: wgpu::RenderPipeline,
    /// Sprites left out where the submarine covers them, the marks of what
    /// it covers, and the submarine's image over them (`cover.rs`).
    alpha_behind: wgpu::RenderPipeline,
    additive_behind: wgpu::RenderPipeline,
    mark_cover: wgpu::RenderPipeline,
    cover_over: wgpu::RenderPipeline,
    copy_replace: wgpu::RenderPipeline,
    copy_alpha: wgpu::RenderPipeline,
    black_out: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,
    /// The highlight map added to the light map (`item-sprites.md` §17.4).
    add_highlight: wgpu::RenderPipeline,
    aberration: wgpu::RenderPipeline,
    copy_surface: wgpu::RenderPipeline,
    water_full: wgpu::RenderPipeline,
    water_hull: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    /// Light volumes of shadow-casting lights (§4.4).
    volume: wgpu::RenderPipeline,
    white: (Texture, wgpu::BindGroup),
    /// Scene textures by [`WorldScene::textures`] index, loaded when first
    /// referenced (`docs/adr/0023-texture-pipeline.md`).
    textures: Vec<Slot>,
    /// How textures are loaded.
    options: TextureOptions,
    /// Background loads of scene textures not referenced yet.
    prefetch: super::texture_slots::Prefetch,
    uploaded: Option<Uploaded>,
    targets: Option<Targets>,
    /// Anti-aliasing and the size of the world image.
    quality: ImageQuality,
    /// How long each pass takes (measurements).
    times: GpuTimes,
    fxaa: wgpu::RenderPipeline,
    smoothing: Option<Smoothing>,
    /// Bends the finished picture (`pulls.rs`): how, with what, into what,
    /// and whether in this frame.
    pull: wgpu::RenderPipeline,
    pull_buffer: wgpu::Buffer,
    pull_group: wgpu::BindGroup,
    bent: Option<pulls::Bent>,
    pulls_on: bool,
    /// This frame's particles (`particles.md` §8.4).
    particles: ParticleBuffer,
    /// This frame's characters (`character-rendering.md`).
    characters: super::character_pass::CharacterPass,
    /// Grain, post-process effects and health overlays (§3.2 steps 16–17).
    screen_fx: super::screen_fx::ScreenFx,
    /// This frame's light-map glows: gap glow (slot 0), halo (slot 1), and
    /// the electrical discharge arcs (slot 2, light map and final image).
    glows: super::overlay::FrameSprites,
    /// Debug lines over the finished image (console debug drawing).
    debug: super::overlay::DebugPass,
    /// The level walls (`crate::level`), drawn into the background.
    level: crate::level::LevelPass,
}

fn blend(src: wgpu::BlendFactor, dst: wgpu::BlendFactor) -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        },
        // Keep the target's alpha.
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

struct PipelineSpec<'a> {
    label: &'a str,
    module: &'a wgpu::ShaderModule,
    vs: &'a str,
    fs: &'a str,
    layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    strip: bool,
    cover: Cover,
}

fn pipeline(device: &wgpu::Device, spec: PipelineSpec<'_>) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(spec.label),
        bind_group_layouts: spec.layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: spec.module,
            entry_point: Some(spec.vs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: spec.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if spec.strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: spec.cover.state(),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: spec.module,
            entry_point: Some(spec.fs),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: spec.format,
                blend: spec.blend,
                write_mask: spec.cover.colors(),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn uniform_layout(device: &wgpu::Device, count: u32) -> wgpu::BindGroupLayout {
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..count)
        .map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("world uniforms"),
        entries: &entries,
    })
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn uniform_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffers: &[&wgpu::Buffer],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = buffers
        .iter()
        .enumerate()
        .map(|(i, b)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: b.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("world uniforms"),
        layout,
        entries: &entries,
    })
}

fn target_texture(
    gpu: &GpuContext,
    size: (u32, u32),
    label: &str,
    format: wgpu::TextureFormat,
) -> Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Texture {
        texture,
        view,
        width: size.0.max(1),
        height: size.1.max(1),
        shared: None,
    }
}

fn color(c: [f32; 4]) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(c[0]),
        g: f64::from(c[1]),
        b: f64::from(c[2]),
        a: f64::from(c[3]),
    }
}

fn begin<'e>(
    times: &'e GpuTimes,
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &'e wgpu::TextureView,
    clear: Option<[f32; 4]>,
) -> wgpu::RenderPass<'e> {
    begin_covered(times, encoder, label, view, clear, None)
}

/// [`begin`] with the marks of `cover`, none at first.
fn begin_covered<'e>(
    times: &'e GpuTimes,
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &'e wgpu::TextureView,
    clear: Option<[f32; 4]>,
    cover: Option<&'e Texture>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: clear.map_or(wgpu::LoadOp::Load, |c| wgpu::LoadOp::Clear(color(c))),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: cover.map(cover::attachment),
        timestamp_writes: times.pass(label),
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl WorldRenderer {
    /// Creates the pipelines; `surface` is the window's format.
    pub fn new(gpu: &GpuContext, surface: wgpu::TextureFormat) -> Self {
        Self::with_textures(gpu, surface, TextureOptions::default())
    }

    /// As [`Self::new`], loading textures as `options` say.
    pub fn with_textures(
        gpu: &GpuContext,
        surface: wgpu::TextureFormat,
        options: TextureOptions,
    ) -> Self {
        let device = &gpu.device;
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world texture"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let water_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water textures"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
                sampler_entry(4),
                sampler_entry(5),
            ],
        });
        let los_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("los textures"),
            entries: &[texture_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let one_uniform = uniform_layout(device, 1);
        let storage_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light brightness and bodies"),
            entries: &[0, 1, 2].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let two_uniforms = uniform_layout(device, 2);
        let sampler = |filter: wgpu::FilterMode, mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("world sampler"),
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        let linear = sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::ClampToEdge);
        let point = sampler(wgpu::FilterMode::Nearest, wgpu::AddressMode::ClampToEdge);
        let wrap = sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::Repeat);
        let camera_buffer = uniform_buffer(device, "camera", size_of::<CameraUniform>());
        let light_camera_buffer =
            uniform_buffer(device, "light camera", size_of::<CameraUniform>());
        let water_buffer = uniform_buffer(device, "water", size_of::<WaterUniform>());
        let post_buffer = uniform_buffer(device, "post", size_of::<Vec4Uniform>());
        let camera_group = uniform_group(device, &one_uniform, &[&camera_buffer]);
        let light_camera_group = uniform_group(device, &one_uniform, &[&light_camera_buffer]);
        let water_uniform_group =
            uniform_group(device, &two_uniforms, &[&camera_buffer, &water_buffer]);
        let post_group = uniform_group(device, &one_uniform, &[&post_buffer]);
        let los_buffer = uniform_buffer(device, "los", 2 * size_of::<Vec4Uniform>());
        let los_uniform_group =
            uniform_group(device, &two_uniforms, &[&camera_buffer, &los_buffer]);

        let world = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world shader"),
            source: wgpu::ShaderSource::Wgsl(WORLD_SHADER.into()),
        });
        let screen = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("screen shader"),
            source: wgpu::ShaderSource::Wgsl(SCREEN_SHADER.into()),
        });
        let water = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water shader"),
            source: wgpu::ShaderSource::Wgsl(WATER_SHADER.into()),
        });
        let light = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("light shader"),
            source: wgpu::ShaderSource::Wgsl(LIGHT_SHADER.into()),
        });
        let sprite_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<WorldSprite>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 16,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 24,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 28,
                    shader_location: 6,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 48,
                    shader_location: 5,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 64,
                    shader_location: 7,
                },
                // `pad[1]`: the sprite's submarine (`placement.rs`).
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 72,
                    shader_location: 9,
                },
            ],
        };
        // The texture changes most often: a group that changes takes all the
        // later ones with it, so it comes last.
        let sprite_layouts = [
            Some(&one_uniform),
            Some(&storage_layout),
            None,
            Some(&texture_layout),
        ];
        // Damageable walls: the sprite attributes plus the wall index.
        let mut wall_attributes = sprite_buffer.attributes.to_vec();
        wall_attributes.push(wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 68,
            shader_location: 8,
        });
        let wall_buffer = wgpu::VertexBufferLayout {
            attributes: &wall_attributes,
            ..sprite_buffer.clone()
        };
        let fragment_storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let wall_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wall damage"),
            entries: &[
                fragment_storage(0),
                fragment_storage(1),
                fragment_storage(2),
                texture_entry(3),
                sampler_entry(4),
            ],
        });
        let sprite_wall = pipeline(
            device,
            PipelineSpec {
                label: "damageable walls",
                module: &world,
                vs: "vs_wall",
                fs: "fs_wall",
                layouts: &[
                    Some(&one_uniform),
                    Some(&storage_layout),
                    Some(&wall_layout),
                    Some(&texture_layout),
                ],
                buffers: &[Some(wall_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: true,
                cover: Cover::None,
            },
        );
        let sprite = |label, fs, blend, cover| {
            pipeline(
                device,
                PipelineSpec {
                    label,
                    module: &world,
                    vs: "vs_main",
                    fs,
                    layouts: &sprite_layouts,
                    buffers: &[Some(sprite_buffer.clone())],
                    format: TARGET,
                    blend,
                    strip: true,
                    cover,
                },
            )
        };
        let sprite_alpha = sprite(
            "world sprites",
            "fs_main",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            Cover::None,
        );
        let additive = Some(blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One));
        let sprite_additive = sprite(
            "world additive sprites",
            "fs_additive",
            additive,
            Cover::None,
        );
        let sprite_replace = sprite("world solid sprites", "fs_main", None, Cover::None);
        // What a submarine covers (`cover.rs`).
        let alpha_behind = sprite(
            "world sprites behind",
            "fs_main",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            Cover::Behind,
        );
        let additive_behind = sprite(
            "world additive sprites behind",
            "fs_additive",
            additive,
            Cover::Behind,
        );
        let screen_layouts = [Some(&texture_layout), Some(&one_uniform)];
        let full_with = |label, fs, format, blend, cover| {
            pipeline(
                device,
                PipelineSpec {
                    label,
                    module: &screen,
                    vs: "vs_main",
                    fs,
                    layouts: &screen_layouts,
                    buffers: &[],
                    format,
                    blend,
                    strip: false,
                    cover,
                },
            )
        };
        let full = |label, fs, format, blend| full_with(label, fs, format, blend, Cover::None);
        let mark_cover = full_with("cover marks", "fs_opaque", TARGET, None, Cover::Mark);
        let cover_over = full_with(
            "cover",
            "fs_copy",
            TARGET,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            Cover::Over,
        );
        let copy_replace = full("copy", "fs_copy", TARGET, None);
        let smoothing_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fxaa"),
            source: wgpu::ShaderSource::Wgsl(FXAA_SHADER.into()),
        });
        let fxaa = pipeline(
            device,
            PipelineSpec {
                label: "fxaa",
                module: &smoothing_shader,
                vs: "vs_full",
                fs: "fs_fxaa",
                layouts: &screen_layouts,
                buffers: &[],
                format: TARGET,
                blend: None,
                strip: false,
                cover: Cover::None,
            },
        );
        let pull_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pull"),
            source: wgpu::ShaderSource::Wgsl(pulls::SHADER.into()),
        });
        let pull = pipeline(
            device,
            PipelineSpec {
                label: "pull",
                module: &pull_shader,
                vs: "vs_pull",
                fs: "fs_pull",
                layouts: &screen_layouts,
                buffers: &[],
                format: TARGET,
                blend: None,
                strip: false,
                cover: Cover::None,
            },
        );
        let pull_buffer = uniform_buffer(device, "pull", size_of::<pulls::Uniform>());
        let pull_group = uniform_group(device, &one_uniform, &[&pull_buffer]);
        let copy_alpha = full(
            "copy alpha",
            "fs_copy",
            TARGET,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let black_out = full(
            "wall black-out",
            "fs_black",
            TARGET,
            Some(blend(
                wgpu::BlendFactor::Zero,
                wgpu::BlendFactor::OneMinusSrcAlpha,
            )),
        );
        // final = 2 × light × final (`world-rendering.md` §4.5).
        let multiply = full(
            "light multiply",
            "fs_copy",
            TARGET,
            Some(blend(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Src)),
        );
        // light += highlight.rgb × highlight.a (Additive, `item-sprites.md`
        // §17.4).
        let add_highlight = full(
            "highlight add",
            "fs_copy",
            TARGET,
            Some(blend(wgpu::BlendFactor::SrcAlpha, wgpu::BlendFactor::One)),
        );
        let aberration = full("post", "fs_aberration", surface, None);
        let copy_surface = full("post copy", "fs_copy", surface, None);
        let water_layouts = [Some(&two_uniforms), Some(&water_layout)];
        let water_full = pipeline(
            device,
            PipelineSpec {
                label: "water full",
                module: &water,
                vs: "vs_full",
                fs: "fs_water",
                layouts: &water_layouts,
                buffers: &[],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
                cover: Cover::None,
            },
        );
        let hull_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<WaterColumn>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 16,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 32,
                    shader_location: 3,
                },
            ],
        };
        let water_hull = pipeline(
            device,
            PipelineSpec {
                label: "water hulls",
                module: &water,
                vs: "vs_hull",
                fs: "fs_water",
                layouts: &water_layouts,
                buffers: &[Some(hull_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: true,
                cover: Cover::None,
            },
        );
        let attr = |format, offset, shader_location| wgpu::VertexAttribute {
            format,
            offset,
            shader_location,
        };
        let light_attributes = [
            attr(wgpu::VertexFormat::Float32x2, 0, 0),
            attr(wgpu::VertexFormat::Float32, 8, 1),
            attr(wgpu::VertexFormat::Float32, 12, 2),
            attr(wgpu::VertexFormat::Float32x2, 16, 4),
            attr(wgpu::VertexFormat::Float32, 24, 5),
        ];
        let light_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<LightInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &light_attributes,
        };
        let light_layouts = sprite_layouts;
        let light_pipeline = pipeline(
            device,
            PipelineSpec {
                label: "lights",
                module: &light,
                vs: "vs_light",
                fs: "fs_light",
                layouts: &light_layouts,
                buffers: &[Some(light_buffer)],
                format: TARGET,
                blend: Some(blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One)),
                strip: true,
                cover: Cover::None,
            },
        );
        let volume_attributes = [
            attr(wgpu::VertexFormat::Float32x2, 0, 0),
            attr(wgpu::VertexFormat::Float32x2, 8, 1),
            attr(wgpu::VertexFormat::Float32, 16, 2),
            attr(wgpu::VertexFormat::Float32, 20, 3),
            attr(wgpu::VertexFormat::Float32, 24, 4),
            attr(wgpu::VertexFormat::Float32, 28, 5),
            attr(wgpu::VertexFormat::Float32x2, 32, 7),
        ];
        let volume_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<VolumeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &volume_attributes,
        };
        let volume = pipeline(
            device,
            PipelineSpec {
                label: "light volumes",
                module: &light,
                vs: "vs_volume",
                fs: "fs_volume",
                layouts: &light_layouts,
                buffers: &[Some(volume_buffer)],
                format: TARGET,
                blend: Some(blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One)),
                strip: false,
                cover: Cover::None,
            },
        );
        let los_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("los shader"),
            source: wgpu::ShaderSource::Wgsl(LOS_SHADER.into()),
        });
        let segment_buffer = wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
        };
        let los_shadow = pipeline(
            device,
            PipelineSpec {
                label: "los shadows",
                module: &los_module,
                vs: "vs_shadow",
                fs: "fs_shadow",
                layouts: &[Some(&two_uniforms)],
                buffers: &[Some(segment_buffer)],
                format: TARGET,
                blend: None,
                strip: true,
                cover: Cover::None,
            },
        );
        let wedge_buffer = wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
        };
        let los_penumbra = pipeline(
            device,
            PipelineSpec {
                label: "los penumbra",
                module: &los_module,
                vs: "vs_penumbra",
                fs: "fs_penumbra",
                layouts: &[Some(&two_uniforms), Some(&texture_layout)],
                buffers: &[Some(wedge_buffer)],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
                cover: Cover::None,
            },
        );
        let los_overlay = pipeline(
            device,
            PipelineSpec {
                label: "los overlay",
                module: &los_module,
                vs: "vs_overlay",
                fs: "fs_overlay",
                layouts: &[Some(&two_uniforms), Some(&los_layout)],
                buffers: &[],
                format: TARGET,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                strip: false,
                cover: Cover::None,
            },
        );
        let white_texture = Texture::from_rgba(gpu, 1, 1, &[255; 4], "white");
        let make_group = |view: &wgpu::TextureView, sampler: &wgpu::Sampler| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("world texture"),
                layout: &texture_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let white_group = make_group(&white_texture.view, &linear);
        let screen_fx = super::screen_fx::ScreenFx::new(
            gpu,
            &texture_layout,
            TARGET,
            surface,
            options.loader.clone(),
        );
        Self {
            texture_layout,
            storage_layout,
            wall_layout,
            water_layout,
            los_layout,
            los_buffer,
            los_uniform_group,
            los_shadow,
            los_penumbra,
            los_overlay,
            linear,
            point,
            wrap,
            camera_buffer,
            camera_group,
            light_camera_buffer,
            light_camera_group,
            water_buffer,
            water_uniform_group,
            post_buffer,
            post_group,
            sprite_alpha,
            sprite_wall,
            sprite_additive,
            sprite_replace,
            alpha_behind,
            additive_behind,
            mark_cover,
            cover_over,
            copy_replace,
            copy_alpha,
            black_out,
            multiply,
            add_highlight,
            aberration,
            copy_surface,
            water_full,
            water_hull,
            light: light_pipeline,
            volume,
            white: (white_texture, white_group),
            textures: Vec::new(),
            prefetch: super::texture_slots::Prefetch::default(),
            uploaded: None,
            targets: None,
            quality: ImageQuality::default(),
            times: GpuTimes::new(gpu),
            fxaa,
            smoothing: None,
            pull,
            pull_buffer,
            pull_group,
            bent: None,
            pulls_on: false,
            particles: ParticleBuffer::default(),
            characters: super::character_pass::CharacterPass::new(
                gpu,
                &one_uniform,
                TARGET,
                options.loader.clone(),
            ),
            screen_fx,
            options,
            glows: super::overlay::FrameSprites::default(),
            debug: super::overlay::DebugPass::new(gpu, surface),
            level: crate::level::LevelPass::new(gpu),
        }
    }

    fn group(
        &self,
        gpu: &GpuContext,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Loads the scene's textures that its static parts draw (all of them
    /// without lazy loading) and uploads its buffers; builds the light
    /// volumes.
    fn upload(&mut self, gpu: &GpuContext, scene: &Arc<WorldScene>) {
        let texture_start = std::time::Instant::now();
        // What the last scene had loaded stays loaded: the editors make a new scene for every change,
        // even when only another thing is lit up under the mouse.
        let before = std::mem::take(&mut self.textures);
        let paths = self.uploaded.as_ref().map(|u| u.scene.textures.as_slice());
        let loaded = paths.unwrap_or_default().iter().cloned().zip(before);
        let loaded = loaded.filter(|(_, slot)| matches!(slot, Slot::Loaded(..)));
        self.textures = super::texture_slots::carried(loaded, &scene.textures)
            .into_iter()
            .map(|slot| slot.unwrap_or(Slot::Unloaded))
            .collect();
        self.prefetch = super::texture_slots::Prefetch::default();
        self.characters.new_round();
        let wanted: Vec<u32> = if self.options.lazy {
            super::texture_slots::static_textures(scene)
        } else {
            (0..scene.textures.len() as u32).collect()
        };
        self.load_textures(gpu, scene, wanted);
        tracing::info!(
            "scene textures: {} of {} loaded at the start ({:.1} MiB) in {:.0} ms",
            self.textures
                .iter()
                .filter(|t| matches!(t, Slot::Loaded(..)))
                .count(),
            scene.textures.len(),
            self.scene_texture_memory().bytes as f64 / (1024.0 * 1024.0),
            texture_start.elapsed().as_secs_f64() * 1000.0,
        );
        let lists = [
            SceneList::new(gpu, "back structures", &scene.lists.back_structures, &[]),
            SceneList::new(gpu, "back", &scene.lists.back, &scene.lists.back_depths),
            SceneList::new(gpu, "walls", &scene.lists.walls, &[]),
            SceneList::new(gpu, "front", &scene.lists.front, &scene.lists.front_depths),
            SceneList::new(gpu, "light sprites", &scene.lists.light_sprites, &[]),
        ];
        // The fill moves with the hull's sub.
        let fill: Vec<SceneSprite> = scene
            .hulls
            .iter()
            .enumerate()
            .map(|(i, h)| hull_fill(h, scene.subs.hull(i)))
            .collect();
        let hull_fill = SceneList::new(gpu, "hull fill", &fill, &[]);
        let columns: Vec<WaterColumn> = scene
            .hulls
            .iter()
            .flat_map(|h| water_columns(h.rect, h.surface, &[], BandPhase::default()))
            .collect();
        let hulls = column_buffer(gpu, columns.len().max(16));
        if !columns.is_empty() {
            gpu.queue
                .write_buffer(&hulls, 0, bytemuck::cast_slice(&columns));
        }
        let hull_capacity = columns.len().max(16);
        let hull_count = columns.len() as u32;

        let (lights, light_textures, behind, normal) = light_buffer(gpu, &scene.lights);
        let shadowed = |l: &super::WorldLight| l.cast_shadows && !l.behind_subs;
        let casters = Arc::clone(&scene.casters);
        let door_applied: Vec<f32> = casters.door_shadows.iter().map(|d| d.open).collect();
        let occluders = placement::placed_occluders(&casters, &door_applied, &[]);
        let started = std::time::Instant::now();
        let volume_lights: Vec<usize> = (0..scene.lights.len())
            .filter(|&i| shadowed(&scene.lights[i]))
            .collect();
        let refs: Vec<&super::WorldLight> =
            volume_lights.iter().map(|&i| &scene.lights[i]).collect();
        let shadow_lights: Vec<ShadowLight> = volume_lights
            .iter()
            .zip(light_polygons(&refs, &occluders))
            .map(|(&light, shape)| ShadowLight {
                light,
                shape,
                stale: false,
            })
            .collect();
        let mut volumes = VolumeBuffer::default();
        volumes.write(gpu, static_volumes(&scene.lights, &shadow_lights));
        let vertices: usize = volumes.draws.iter().map(|d| d.2.len()).sum();
        let (los_segments, los_ends) = los_buffers(gpu, &casters, &door_applied, &[]);
        tracing::info!(
            "world scene: {} textures, {} sprites, {} lights ({} light \
             volumes, {} vertices, built in {:.1} ms)",
            scene.textures.len(),
            scene.lists.back_structures.len()
                + scene.lists.back.len()
                + scene.lists.walls.len()
                + scene.lists.front.len(),
            scene.lights.len(),
            volumes.draws.len(),
            vertices,
            started.elapsed().as_secs_f64() * 1000.0,
        );
        let brightness = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("light brightness"),
                contents: bytemuck::cast_slice(&vec![
                    LightNow {
                        factor: [1.0; 2],
                        pad: [0.0; 2],
                        color: [1.0; 4],
                    };
                    scene.lights.len() + super::DYNAMIC_LIGHTS
                ]),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
        let bodies = body_buffer(gpu, 16);
        let subs = sub_buffer(gpu, 16);
        let brightness_group = self.storage_group(gpu, &brightness, &bodies, &subs);
        let (wall_group, wall_damage) = self.wall_group(gpu, scene);
        self.uploaded = Some(Uploaded {
            brightness,
            brightness_group,
            bodies,
            body_capacity: 16,
            subs,
            sub_capacity: 16,
            sub_applied: Vec::new(),
            placed_lights: scene.lights.clone(),
            caster_bounds: placement::caster_bounds(&casters),
            casters,
            wall_group,
            wall_damage,
            light_count: scene.lights.len(),
            dynamic_volumes: VolumeBuffer::default(),
            dynamic_drawn: Vec::new(),
            shapes: Vec::new(),
            occluders: PlacedOccluders::default(),
            now: Vec::new(),
            lit: Vec::new(),
            dynamic: None,
            dynamic_textures: Vec::new(),
            dynamic_behind: 0,
            generation: scene.generation,
            scene: Arc::clone(scene),
            lists,
            hull_fill,
            hulls,
            hull_capacity,
            hull_count,
            lights,
            behind,
            normal,
            light_textures,
            shadow_lights,
            volumes,
            door_applied,
            los_segments,
            los_ends,
        });
        if let Some(t) = &mut self.targets {
            t.water_group = None;
        }
    }

    /// The damage shader's bind group (§8.1) and its damage buffer.
    fn wall_group(&self, gpu: &GpuContext, scene: &WorldScene) -> (wgpu::BindGroup, wgpu::Buffer) {
        let storage = |label: &str, bytes: &[u8], copy: bool| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: if copy {
                        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                    } else {
                        wgpu::BufferUsages::STORAGE
                    },
                })
        };
        let walls = if scene.walls.is_empty() {
            vec![super::WallView::default()]
        } else {
            scene.walls.clone()
        };
        let sections = if scene.wall_sections.is_empty() {
            vec![[0.0f32; 2]]
        } else {
            scene.wall_sections.clone()
        };
        let walls = storage("walls", bytemuck::cast_slice(&walls), false);
        let section_buffer = storage("wall sections", bytemuck::cast_slice(&sections), false);
        let damage = storage(
            "wall damage",
            bytemuck::cast_slice(&vec![0.0f32; sections.len()]),
            true,
        );
        let stencil = scene
            .wall_stencil
            .and_then(|t| self.loaded(t))
            .map_or(&self.white.0.view, |(t, _)| &t.view);
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wall damage"),
            layout: &self.wall_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: walls.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: section_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: damage.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(stencil),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.wrap),
                },
            ],
        });
        (group, damage)
    }

    fn storage_group(
        &self,
        gpu: &GpuContext,
        brightness: &wgpu::Buffer,
        bodies: &wgpu::Buffer,
        subs: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light brightness and bodies"),
            layout: &self.storage_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: brightness.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bodies.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: subs.as_entire_binding(),
                },
            ],
        })
    }

    /// Places the lights, light volumes and LOS segments at the frame's sub
    /// offsets (`placement.rs`) when a sub moved more than half a unit from
    /// where they were last placed: the lights of the moved subs and the
    /// lights reaching a moved sub's casters (before or after) get new
    /// volumes.
    fn update_sub_placement(&mut self, gpu: &GpuContext, frame: &WorldFrame) {
        let Some(up) = &mut self.uploaded else { return };
        let moved = placement::moved_subs(&up.sub_applied, &frame.sub_offsets, SUB_TOLERANCE);
        if moved.is_empty() {
            return;
        }
        let started = std::time::Instant::now();
        let scene = Arc::clone(&up.scene);
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        let n = up.sub_applied.len().max(frame.sub_offsets.len());
        up.sub_applied.resize(n, [0.0; 2]);
        for &i in &moved {
            let now = frame.sub_offsets.get(i).copied().unwrap_or([0.0; 2]);
            if let Some(Some(b)) = up.caster_bounds.get(i) {
                boxes.push(placement::shifted_box(*b, up.sub_applied[i]));
                boxes.push(placement::shifted_box(*b, now));
            }
            up.sub_applied[i] = now;
        }
        up.placed_lights = placement::placed_lights(&scene, &up.sub_applied);
        let (lights, textures, behind, normal) = light_buffer(gpu, &up.placed_lights);
        up.lights = lights;
        up.light_textures = textures;
        up.behind = behind;
        up.normal = normal;
        let (segments, ends) = los_buffers(gpu, &up.casters, &up.door_applied, &up.sub_applied);
        up.los_segments = segments;
        up.los_ends = ends;
        let affected: Vec<usize> = up
            .shadow_lights
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let in_moved = scene
                    .subs
                    .light(s.light)
                    .checked_sub(1)
                    .is_some_and(|s| moved.contains(&(s as usize)));
                in_moved
                    || up
                        .placed_lights
                        .get(s.light)
                        .is_some_and(|l| boxes.iter().any(|b| placement::light_reaches(l, *b)))
            })
            .map(|(k, _)| k)
            .collect();
        up.mark_stale(&affected);
        tracing::debug!(
            "sub placement: {} sub(s) moved, {} light volumes changed, {:.2} ms",
            moved.len(),
            affected.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    /// Takes over this frame's casters when they were replaced (a wall broke
    /// or was repaired, ports docked): all volumes and LOS segments are
    /// built again.
    fn update_casters(&mut self, gpu: &GpuContext, frame: &WorldFrame) {
        let Some(up) = &mut self.uploaded else { return };
        if Arc::ptr_eq(&up.casters, frame.casters()) {
            return;
        }
        let started = std::time::Instant::now();
        up.casters = Arc::clone(frame.casters());
        up.caster_bounds = placement::caster_bounds(&up.casters);
        up.door_applied = up
            .casters
            .door_shadows
            .iter()
            .enumerate()
            .map(|(i, d)| frame.door_open.get(i).copied().unwrap_or(d.open))
            .collect();
        let (segments, ends) = los_buffers(gpu, &up.casters, &up.door_applied, &up.sub_applied);
        up.los_segments = segments;
        up.los_ends = ends;
        let all: Vec<usize> = (0..up.shadow_lights.len()).collect();
        up.mark_stale(&all);
        tracing::debug!(
            "shadow casters replaced: {} light volumes changed, {:.2} ms",
            all.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    /// Rebuilds the light volumes of the lights reached by doors that moved
    /// (§10 triggers) and the LOS segments of those doors.
    fn update_door_shadows(&mut self, gpu: &GpuContext, frame: &WorldFrame) {
        let Some(up) = &mut self.uploaded else { return };
        if frame.door_open.is_empty() || up.door_applied.is_empty() {
            return;
        }
        let casters = Arc::clone(&up.casters);
        let mut moved: Vec<usize> = Vec::new();
        for (i, d) in casters.door_shadows.iter().enumerate() {
            let (Some(&open), Some(applied)) = (frame.door_open.get(i), up.door_applied.get_mut(i))
            else {
                continue;
            };
            if door_moved(d, *applied, open) {
                *applied = open;
                moved.push(i);
            }
        }
        if moved.is_empty() {
            return;
        }
        if moved.iter().any(|&d| casters.door_shadows[d].los.is_some()) {
            let (segments, ends) = los_buffers(gpu, &casters, &up.door_applied, &up.sub_applied);
            up.los_segments = segments;
            up.los_ends = ends;
        }
        // Door rects at their sub's applied offset.
        let door_box = |d: usize| {
            let [x, top, w, h] = casters.door_shadows[d].rect;
            let o = placement::sub_offset(&up.sub_applied, casters.subs.door(d));
            placement::shifted_box([x, top - h, x + w, top], o)
        };
        let affected: Vec<usize> = up
            .shadow_lights
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                up.placed_lights.get(s.light).is_some_and(|l| {
                    moved
                        .iter()
                        .any(|&d| placement::light_reaches(l, door_box(d)))
                })
            })
            .map(|(k, _)| k)
            .collect();
        if affected.is_empty() {
            return;
        }
        up.mark_stale(&affected);
        tracing::debug!("door shadows: {} light volumes changed", affected.len());
    }

    /// The screen-sized targets, and the light maps at `map_size`.
    fn ensure_targets(&mut self, gpu: &GpuContext, size: (u32, u32), map_size: (u32, u32)) {
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == size && t.map_size == map_size)
        {
            return;
        }
        let make = |label| target_texture(gpu, size, label, TARGET);
        let make_map = |label| target_texture(gpu, map_size, label, TARGET);
        let map = make("map");
        let background = make("background");
        let water_copy = make("water copy");
        let final_ = make("final");
        let damageable = make("damageable");
        let lightmap = make_map("light map");
        let highlight = make_map("highlight map");
        let limb_lights = make_map("limb light map");
        let los = make_map("los");
        let los_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("los"),
            layout: &self.los_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&los.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&background.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.point),
                },
            ],
        });
        let targets = Targets {
            los,
            los_group,
            size,
            map_size,
            map_group: self.group(gpu, &map.view, &self.linear),
            background_group: self.group(gpu, &background.view, &self.linear),
            final_group: self.group(gpu, &final_.view, &self.linear),
            damageable_group: self.group(gpu, &damageable.view, &self.linear),
            lightmap_group: self.group(gpu, &lightmap.view, &self.linear),
            highlight_group: self.group(gpu, &highlight.view, &self.linear),
            highlight,
            limb_lights_group: self.group(gpu, &limb_lights.view, &self.linear),
            limb_lights,
            map,
            background,
            cover: cover::buffer(gpu, size),
            water_copy,
            final_,
            damageable,
            lightmap,
            water_group: None,
        };
        self.targets = Some(targets);
    }

    fn water_group(&self, gpu: &GpuContext, targets: &Targets, seen: &Texture) -> wgpu::BindGroup {
        let bump = self
            .uploaded
            .as_ref()
            .and_then(|u| u.scene.bump_texture)
            .and_then(|i| self.loaded(i))
            .map_or(&self.white.0.view, |(t, _)| &t.view);
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout: &self.water_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&seen.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.map.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(bump),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.linear),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.wrap),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.point),
                },
            ],
        })
    }

    fn texture_bind(&self, texture: u32) -> &wgpu::BindGroup {
        if texture == WHITE_TEXTURE {
            return &self.white.1;
        }
        self.loaded(texture).map_or(&self.white.1, |(_, g)| g)
    }

    /// A loaded scene texture and its bind group.
    fn loaded(&self, texture: u32) -> Option<(&Texture, &wgpu::BindGroup)> {
        match self.textures.get(texture as usize) {
            Some(Slot::Loaded(t, g)) => Some((t, g)),
            _ => None,
        }
    }

    /// GPU memory of the loaded scene textures.
    fn scene_texture_memory(&self) -> crate::TextureMemory {
        let mut memory = crate::TextureMemory::default();
        for t in &self.textures {
            if let Slot::Loaded(texture, _) = t {
                memory.add(texture);
            }
        }
        memory
    }

    /// Loads the scene textures in `wanted` that are not loaded yet, in
    /// index order: files are read and decoded on the worker pool a chunk
    /// at a time and uploaded on this thread, and each chunk's texels are
    /// freed (staging memory too) before the next is decoded.
    fn load_textures(&mut self, gpu: &GpuContext, scene: &WorldScene, wanted: Vec<u32>) {
        use rayon::prelude::*;
        let todo = super::texture_slots::unloaded(&self.textures, wanted);
        if todo.is_empty() {
            return;
        }
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "texture_load").entered();
        let todo: Vec<u32> = todo
            .into_iter()
            .filter(|&i| !self.take_shared(gpu, scene, i))
            .collect();
        let chunk = self.options.chunk.max(1);
        for indices in todo.chunks(chunk) {
            let decoded: Vec<_> = indices
                .par_iter()
                .map(|&i| {
                    let path = &scene.textures[i as usize];
                    (i, self.options.loader.read(path.as_ref()))
                })
                .collect();
            for (i, texels) in decoded {
                self.store(gpu, scene, i, texels);
            }
            if chunk < todo.len() {
                super::texture_slots::flush_uploads(gpu);
            }
        }
    }

    /// Fills a slot with the texture somebody else has on the card; false
    /// when nobody has.
    fn take_shared(&mut self, gpu: &GpuContext, scene: &WorldScene, index: u32) -> bool {
        let path = scene.textures.get(index as usize);
        let Some(texture) = path.and_then(|p| self.options.loader.find(gpu, p)) else {
            return false;
        };
        let group = self.group(gpu, &texture.view, &self.linear);
        if let Some(slot) = self.textures.get_mut(index as usize) {
            *slot = Slot::Loaded(texture, group);
        }
        true
    }

    /// Uploads one decoded scene texture into its slot.
    fn store(
        &mut self,
        gpu: &GpuContext,
        scene: &WorldScene,
        index: u32,
        texels: Result<crate::Texels, crate::TextureLoadError>,
    ) {
        let Some(path) = scene.textures.get(index as usize) else {
            return;
        };
        let slot = match texels {
            Ok(texels) => {
                tracing::trace!(
                    "scene texture {index}: {} {:?}{}",
                    path.display(),
                    texels.size(),
                    if texels.is_bc7() { " BC7" } else { "" }
                );
                let texture = crate::TextureLoader::upload(gpu, path, &texels);
                drop(texels);
                let group = self.group(gpu, &texture.view, &self.linear);
                Slot::Loaded(texture, group)
            }
            Err(e) => {
                tracing::warn!("{}: {e}", path.display());
                Slot::Missing
            }
        };
        if let Some(s) = self.textures.get_mut(index as usize) {
            *s = slot;
        }
    }

    /// Makes sure every scene texture this frame draws is loaded, then
    /// takes finished background loads and starts new ones.
    fn prepare_textures(&mut self, gpu: &GpuContext, frame: &WorldFrame) {
        if !self.options.lazy {
            return;
        }
        let scene = Arc::clone(&frame.scene);
        let wanted = super::texture_slots::frame_textures(frame);
        let missing = super::texture_slots::unloaded(&self.textures, wanted);
        if !missing.is_empty() {
            let started = std::time::Instant::now();
            let count = missing.len();
            self.load_textures(gpu, &scene, missing);
            tracing::debug!(
                "{count} scene texture(s) loaded on first use in {:.1} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        if self.options.prefetch {
            for (i, texels) in self
                .prefetch
                .take_ready(super::texture_slots::PREFETCH_PER_FRAME)
            {
                if matches!(self.textures.get(i as usize), Some(Slot::Unloaded))
                    && !self.take_shared(gpu, &scene, i)
                {
                    let _hitch =
                        tracing::trace_span!(target: "abyssal::hitch", "texture_upload").entered();
                    self.store(gpu, &scene, i, texels);
                }
            }
            self.prefetch
                .start(&scene, &self.textures, &self.options.loader);
        }
    }

    fn draw_list(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        list: &SceneList,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        let (buffer, runs) = list.drawn();
        self.draw_runs(pass, SpriteListRef { buffer, runs }, pipeline, camera);
    }

    /// The below-water list with this frame's sorted character sprites
    /// interleaved by depth (`character-rendering.md` §3 step 1, ADR 0015).
    fn draw_back_with_characters(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        up: &Uploaded,
        frame: &WorldFrame,
    ) {
        let list = &up.lists[1];
        let total = list.len();
        let sorted = &frame.characters.sorted;
        let parts = match list.depths() {
            Some(depths) => super::characters::interleave(depths, sorted),
            None => vec![(total, 0..sorted.len())],
        };
        let (buffer, all) = list.drawn();
        let mut cursor = 0;
        let mut draw_static = |pass: &mut wgpu::RenderPass<'_>, from: usize, to: usize| {
            if to <= from {
                return;
            }
            let runs = runs_between(all, &mut cursor, from, to);
            let clipped = SpriteListRef {
                buffer,
                runs: &runs,
            };
            self.draw_runs(pass, clipped, &self.sprite_alpha, &self.camera_group);
        };
        let mut start = 0;
        for (k, range) in parts {
            draw_static(pass, start, k);
            start = start.max(k);
            self.characters.draw_sorted(pass, &self.camera_group, range);
        }
        draw_static(pass, start, total);
    }

    /// The over-water list with this frame's items interleaved by depth
    /// (`item-sprites.md` §8).
    fn draw_front_with_items(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        up: &Uploaded,
        frame: &WorldFrame,
    ) {
        let list = &up.lists[3];
        let total = list.len();
        let items = &frame.characters.front;
        let parts = match list.depths() {
            Some(depths) => super::characters::interleave(depths, items),
            None => vec![(total, 0..items.len())],
        };
        let (buffer, all) = list.drawn();
        let mut cursor = 0;
        let mut draw_static = |pass: &mut wgpu::RenderPass<'_>, from: usize, to: usize| {
            if to <= from {
                return;
            }
            let runs = runs_between(all, &mut cursor, from, to);
            let clipped = SpriteListRef {
                buffer,
                runs: &runs,
            };
            self.draw_runs(pass, clipped, &self.sprite_alpha, &self.camera_group);
        };
        let mut start = 0;
        for (k, range) in parts {
            draw_static(pass, start, k);
            start = start.max(k);
            self.characters.draw_front(pass, &self.camera_group, range);
        }
        draw_static(pass, start, total);
    }

    /// Draws one particle list (`particles.md` §8.4) with `pipeline`.
    fn draw_particles(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: usize,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        self.draw_runs(pass, self.particles.list(slot), pipeline, camera);
    }

    /// Additive light-map glows of slot `slot` (0 gap glow, 1 halo, 2
    /// electrical arcs, 3 glow sprites of per-frame lights).
    fn draw_glows(&self, pass: &mut wgpu::RenderPass<'_>, slot: usize) {
        self.draw_frame_sprites(pass, slot, &self.light_camera_group);
    }

    /// Additive per-frame sprites of slot `slot` through `camera`.
    fn draw_frame_sprites(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: usize,
        camera: &wgpu::BindGroup,
    ) {
        let (buffer, runs) = self.glows.list(slot);
        self.draw_runs(
            pass,
            SpriteListRef { buffer, runs },
            &self.sprite_additive,
            camera,
        );
    }

    /// Per-frame sprites of slot `slot` with another pipeline (4: the
    /// tunnels' ambient fill, 5: the area of obstructed vision).
    fn draw_frame_list(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: usize,
        pipeline: &wgpu::RenderPipeline,
    ) {
        let (buffer, runs) = self.glows.list(slot);
        self.draw_runs(
            pass,
            SpriteListRef { buffer, runs },
            pipeline,
            &self.light_camera_group,
        );
    }

    fn draw_runs(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        list: SpriteListRef<'_>,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::BindGroup,
    ) {
        if list.runs.is_empty() {
            return;
        }
        let Some(buffer) = list.buffer else { return };
        let Some(up) = &self.uploaded else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (texture, range) in list.runs {
            // Sprites whose texture failed to load are skipped.
            if *texture != WHITE_TEXTURE && self.loaded(*texture).is_none() {
                continue;
            }
            pass.set_bind_group(3, self.texture_bind(*texture), &[]);
            pass.draw(0..4, range.clone());
        }
    }

    /// Uploads this frame's per-frame lights: plain sprites, and light
    /// volumes against the current occluders (doors as last applied) for
    /// shadow-casting ones that are seen. A shape is computed again only when
    /// its light or an occluder has moved.
    fn update_dynamic_lights(&mut self, gpu: &GpuContext, frame: &WorldFrame) {
        let Some(up) = &mut self.uploaded else { return };
        up.dynamic = None;
        up.dynamic_textures.clear();
        up.dynamic_behind = 0;
        if frame.dynamic_lights.is_empty() {
            up.dynamic_volumes.draws.clear();
            up.dynamic_drawn.clear();
            return;
        }
        let lights: Vec<(usize, &super::WorldLight)> = frame
            .dynamic_lights
            .iter()
            .take(super::DYNAMIC_LIGHTS)
            .enumerate()
            .map(|(k, l)| (up.light_count + k, l))
            .collect();
        let mut instances = Vec::new();
        // Background lights first: they are drawn before the hulls are
        // filled (`world-rendering.md` §4.5), the others after.
        let mut plain: Vec<(usize, &super::WorldLight)> = lights
            .iter()
            .copied()
            .filter(|(_, l)| l.behind_subs || !l.cast_shadows)
            .collect();
        plain.sort_by_key(|(_, l)| !l.behind_subs);
        up.dynamic_behind = plain.iter().filter(|(_, l)| l.behind_subs).count() as u32;
        for &(index, l) in &plain {
            instances.push(LightInstance {
                position: l.position,
                range: l.range,
                index: index as f32,
                origin: l.origin,
                rotation: l.rotation,
                pad: 0.0,
            });
            up.dynamic_textures.push((l.texture, index));
        }
        if !instances.is_empty() {
            up.dynamic = Some(
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("dynamic lights"),
                        contents: bytemuck::cast_slice(&instances),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            );
        }
        up.place_occluders();
        let shadowed: Vec<&(usize, &super::WorldLight)> = lights
            .iter()
            .filter(|(_, l)| l.cast_shadows && !l.behind_subs)
            .collect();
        // Shapes of lights that are gone are let go; one that only flickers
        // keeps its own.
        up.shapes
            .retain(|(old, _)| shadowed.iter().any(|(_, l)| same_shape(old, l)));
        let shown: Vec<(usize, super::WorldLight)> = shadowed
            .iter()
            .filter(|(index, _)| up.is_lit(*index))
            .map(|&&(index, l)| (index, *l))
            .collect();
        let mut wanted: Vec<&super::WorldLight> = Vec::new();
        for (_, l) in &shown {
            let known = up.shapes.iter().any(|(old, _)| same_shape(old, l));
            if !known && !wanted.iter().any(|w| same_shape(w, l)) {
                wanted.push(l);
            }
        }
        // Colour and brightness are not part of the meshes.
        type Placed = (usize, super::WorldLight);
        let as_drawn = |((i, a), (j, b)): (&Placed, &Placed)| {
            i == j && a.texture == b.texture && same_shape(a, b)
        };
        if wanted.is_empty()
            && up.dynamic_drawn.len() == shown.len()
            && up.dynamic_drawn.iter().zip(&shown).all(as_drawn)
        {
            return;
        }
        let made = light_polygons(&wanted, &up.occluders.placed);
        up.shapes.extend(wanted.into_iter().copied().zip(made));
        let shape_of = |l: &super::WorldLight| {
            let found = up.shapes.iter().find(|(old, _)| same_shape(old, l));
            found.and_then(|(_, shape)| shape.as_deref())
        };
        let volumes = shown
            .iter()
            .filter_map(|(index, l)| Some((l, *index, shape_of(l)?)));
        up.dynamic_volumes.write(gpu, volumes);
        up.dynamic_drawn = shown;
    }

    /// The per-frame lights: background ones (`behind`) or the others
    /// with the per-frame light volumes.
    fn draw_dynamic_lights(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded, behind: bool) {
        if let Some(buffer) = &up.dynamic {
            pass.set_pipeline(&self.light);
            pass.set_bind_group(0, &self.light_camera_group, &[]);
            pass.set_bind_group(1, &up.brightness_group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            for (i, &(texture, light)) in up.dynamic_textures.iter().enumerate() {
                let i = i as u32;
                if (i < up.dynamic_behind) != behind || !up.is_lit(light) {
                    continue;
                }
                pass.set_bind_group(3, self.texture_bind(texture), &[]);
                pass.draw(0..4, i..i + 1);
            }
        }
        if !behind {
            self.draw_volumes(pass, up, &up.dynamic_volumes);
        }
    }

    fn draw_lights(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded, range: Range<u32>) {
        let Some(buffer) = &up.lights else { return };
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(&self.light);
        pass.set_bind_group(0, &self.light_camera_group, &[]);
        pass.set_bind_group(1, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for i in range {
            let Some(&(texture, light)) = up.light_textures.get(i as usize) else {
                continue;
            };
            if !up.is_lit(light) {
                continue;
            }
            pass.set_bind_group(3, self.texture_bind(texture), &[]);
            pass.draw(0..4, i..i + 1);
        }
    }

    /// Draws light volumes (§4.4), one draw per light.
    fn draw_volumes(&self, pass: &mut wgpu::RenderPass<'_>, up: &Uploaded, volumes: &VolumeBuffer) {
        let Some(buffer) = &volumes.buffer else {
            return;
        };
        if volumes.draws.is_empty() {
            return;
        }
        pass.set_pipeline(&self.volume);
        pass.set_bind_group(0, &self.light_camera_group, &[]);
        pass.set_bind_group(1, &up.brightness_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (texture, light, range) in &volumes.draws {
            if !up.is_lit(*light) {
                continue;
            }
            pass.set_bind_group(3, self.texture_bind(*texture), &[]);
            pass.draw(range.clone(), 0..1);
        }
    }

    fn screen_pass(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        source: &wgpu::BindGroup,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, source, &[]);
        pass.set_bind_group(1, &self.post_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Loads textures from now on with `loader` (a settings change);
    /// loaded textures stay as they are.
    pub fn set_texture_loader(&mut self, loader: crate::TextureLoader) {
        self.characters.set_loader(loader.clone());
        self.screen_fx.set_loader(loader.clone());
        self.options.loader = loader;
    }

    /// Changes the image quality from the next frame on.
    pub fn set_quality(&mut self, quality: ImageQuality) {
        self.quality = quality;
        if quality.anti_aliasing == AntiAliasing::Off {
            self.smoothing = None;
        }
    }

    /// The target of the anti-aliasing, made anew when its size or kind
    /// changed.
    fn ensure_smoothing(&mut self, gpu: &GpuContext, size: (u32, u32)) {
        let kind = self.quality.anti_aliasing;
        let fits = |s: &Smoothing| s.kind == kind && s.size == size;
        if kind == AntiAliasing::Off || self.smoothing.as_ref().is_some_and(fits) {
            return;
        }
        let image = target_texture(gpu, size, "smoothed", TARGET);
        let group = self.group(gpu, &image.view, &self.linear);
        self.smoothing = Some(Smoothing::new(gpu, kind, size, image, group));
    }

    /// Smooths the finished world image (`docs/adr/0026-anti-aliasing-and-mipmaps.md`);
    /// false when that is off.
    fn smooth(&mut self, gpu: &GpuContext, encoder: &mut wgpu::CommandEncoder) -> bool {
        let Some(mut smoothing) = self.smoothing.take() else {
            return false;
        };
        let Some(t) = &self.targets else {
            return false;
        };
        match smoothing.kind {
            AntiAliasing::Off => {}
            AntiAliasing::Fxaa => {
                let black = Some([0.0, 0.0, 0.0, 1.0]);
                let mut pass = begin(&self.times, encoder, "fxaa", &smoothing.image.view, black);
                self.screen_pass(&mut pass, &self.fxaa, &t.final_group);
            }
            AntiAliasing::Smaa => smoothing.smaa(gpu, encoder, |encoder, input| {
                let black = Some([0.0, 0.0, 0.0, 1.0]);
                let mut pass = begin(&self.times, encoder, "smaa input", input, black);
                self.screen_pass(&mut pass, &self.copy_replace, &t.final_group);
            }),
        }
        self.smoothing = Some(smoothing);
        true
    }

    /// GPU memory of the textures loaded so far (scene, characters,
    /// screen effects).
    pub fn texture_memory(&self) -> crate::TextureMemory {
        let mut memory = self.scene_texture_memory();
        memory.add(&self.white.0);
        memory
            + self.characters.texture_memory()
            + self.screen_fx.texture_memory()
            + self.level.texture_memory()
    }

    /// Records the world frame into `encoder`, ending with the composed image
    /// in `surface` (cleared first). `size` is the surface size.
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WorldFrame,
        surface: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        self.times.begin_frame();
        self.record(gpu, encoder, frame, surface, size);
        self.times.end_frame(encoder);
    }

    fn record(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WorldFrame,
        surface: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        if self
            .uploaded
            .as_ref()
            .is_none_or(|u| scene_changed((u.generation, &u.scene), &frame.scene))
        {
            self.upload(gpu, &frame.scene);
        }
        let map_scale = if frame.light.map_scale > 0.0 {
            frame.light.map_scale.clamp(0.1, 1.0)
        } else {
            1.0
        };
        // Truncated like the original's target size.
        let map_size = (
            ((size.0 as f32 * map_scale) as u32).max(1),
            ((size.1 as f32 * map_scale) as u32).max(1),
        );
        let largest = gpu.device.limits().max_texture_dimension_2d;
        let (world_size, world_scale) = self.quality.world_size(size, largest);
        self.ensure_targets(gpu, world_size, map_size);
        self.ensure_smoothing(gpu, world_size);
        let camera = CameraUniform {
            position: frame.camera.position,
            zoom: frame.camera.zoom,
            scale: world_scale,
            target: [world_size.0 as f32, world_size.1 as f32],
            rotation: frame.camera.rotation,
            pad: 0.0,
        };
        gpu.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
        gpu.queue.write_buffer(
            &self.light_camera_buffer,
            0,
            bytemuck::bytes_of(&CameraUniform {
                scale: map_scale,
                target: [map_size.0 as f32, map_size.1 as f32],
                ..camera
            }),
        );
        if let Some(up) = &mut self.uploaded {
            let view = View::of(&frame.camera, size);
            for list in up.lists.iter_mut().chain([&mut up.hull_fill]) {
                list.choose(gpu, &view, &frame.sub_offsets);
            }
        }
        let indoor = if frame.camera.zoom > 0.6 { 1.0 } else { 0.0 };
        let (outdoor, indoors, wave_pos) = frame.water.uniform(size);
        gpu.queue.write_buffer(
            &self.water_buffer,
            0,
            bytemuck::bytes_of(&WaterUniform {
                indoor,
                pad0: 0.0,
                outdoor,
                indoors,
                pad: [0.0; 2],
            }),
        );
        let aberration = post_aberration(
            frame.chromatic_aberration,
            &frame.screen,
            frame.level.as_ref().map_or(0.0, |l| l.aberration),
        );
        self.screen_fx.prepare(gpu, &frame.screen, aberration);
        let pulls = pulls::uniform(&frame.screen.pulls, &frame.camera, size);
        self.pulls_on = pulls.is_some();
        if let Some(u) = pulls {
            gpu.queue
                .write_buffer(&self.pull_buffer, 0, bytemuck::bytes_of(&u));
            if self.bent.as_ref().is_none_or(|b| b.size != world_size) {
                let image = target_texture(gpu, world_size, "bent", TARGET);
                let group = self.group(gpu, &image.view, &self.linear);
                self.bent = Some(pulls::Bent {
                    size: world_size,
                    image,
                    group,
                });
            }
        } else {
            // Nothing bends the picture any more: its image is not needed.
            self.bent = None;
        }
        gpu.queue.write_buffer(
            &self.post_buffer,
            0,
            bytemuck::bytes_of(&Vec4Uniform(aberration)),
        );
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.water_group.is_none())
        {
            let group = self
                .targets
                .as_ref()
                .map(|t| [&t.water_copy, &t.map].map(|seen| self.water_group(gpu, t, seen)));
            if let Some(t) = &mut self.targets {
                t.water_group = group;
            }
        }
        // Water columns of this frame's hull water, each hull at its sub's
        // offset.
        if !frame.hull_water.is_empty()
            || !frame.sub_offsets.is_empty()
            || !frame.light.tunnels.is_empty()
        {
            let tunnels = frame.light.tunnels.iter().flat_map(|(h, w)| {
                let phase = BandPhase {
                    x: h.rect[0],
                    wave: wave_pos,
                };
                water_columns(h.rect, w.surface, &w.waves, phase)
            });
            let columns: Vec<WaterColumn> = frame
                .scene
                .hulls
                .iter()
                .enumerate()
                .flat_map(|(i, h)| {
                    let [dx, dy] =
                        placement::sub_offset(&frame.sub_offsets, frame.scene.subs.hull(i));
                    let rect = [h.rect[0] + dx, h.rect[1] + dy, h.rect[2], h.rect[3]];
                    let phase = BandPhase {
                        x: h.rect[0],
                        wave: wave_pos,
                    };
                    match frame.hull_water.get(i) {
                        Some(w) if w.surface.is_finite() => {
                            water_columns(rect, w.surface + dy, &w.waves, phase)
                        }
                        _ => water_columns(rect, h.surface + dy, &[], phase),
                    }
                })
                .chain(tunnels)
                .collect();
            if let Some(up) = &mut self.uploaded {
                if columns.len() > up.hull_capacity {
                    up.hull_capacity = columns.len().next_power_of_two();
                    up.hulls = column_buffer(gpu, up.hull_capacity);
                }
                gpu.queue
                    .write_buffer(&up.hulls, 0, bytemuck::cast_slice(&columns));
                up.hull_count = columns.len() as u32;
            }
        }
        // Grow the body buffer when more bodies move than fit.
        if let Some(up) = &self.uploaded
            && frame.bodies.len() > up.body_capacity
        {
            let capacity = frame.bodies.len().next_power_of_two();
            let bodies = body_buffer(gpu, capacity);
            let group = self.storage_group(gpu, &up.brightness, &bodies, &up.subs);
            if let Some(up) = &mut self.uploaded {
                up.bodies = bodies;
                up.brightness_group = group;
                up.body_capacity = capacity;
            }
        }
        // Grow the submarine buffer the same way.
        if let Some(up) = &self.uploaded
            && frame.sub_offsets.len() > up.sub_capacity
        {
            let capacity = frame.sub_offsets.len().next_power_of_two();
            let subs = sub_buffer(gpu, capacity);
            let group = self.storage_group(gpu, &up.brightness, &up.bodies, &subs);
            if let Some(up) = &mut self.uploaded {
                up.subs = subs;
                up.brightness_group = group;
                up.sub_capacity = capacity;
            }
        }
        self.update_sub_placement(gpu, frame);
        self.update_casters(gpu, frame);
        self.update_door_shadows(gpu, frame);
        // Which lights are seen, before their shadows are computed.
        if let Some(up) = &mut self.uploaded {
            up.now.clear();
            // The scene's lights, then the per-frame lights with factors
            // of 1 (theirs are in their colour).
            let scene = up.scene.lights.iter().enumerate();
            up.now.extend(scene.map(|(i, l)| LightNow {
                factor: [
                    frame.brightness.get(i).copied().unwrap_or(1.0),
                    frame.light_power.get(i).copied().unwrap_or(1.0),
                ],
                pad: [0.0; 2],
                color: frame.light.colors.get(i).copied().unwrap_or(l.color),
            }));
            let dynamic = frame.dynamic_lights.iter().take(super::DYNAMIC_LIGHTS);
            up.now.extend(dynamic.clone().map(|l| LightNow {
                factor: [1.0; 2],
                pad: [0.0; 2],
                color: l.color,
            }));
            let view = View::of(&frame.camera, size);
            up.lit.clear();
            up.lit.extend(
                up.now
                    .iter()
                    .zip(up.placed_lights.iter().chain(dynamic))
                    .map(|(now, l)| lights_up(now, l, &view)),
            );
        }
        if let Some(up) = &mut self.uploaded {
            refresh_shadow_lights(gpu, up);
        }
        self.prepare_textures(gpu, frame);
        self.update_dynamic_lights(gpu, frame);
        self.particles.upload(gpu, &frame.particles);
        self.characters.prepare(gpu, &frame.characters);
        let tunnel_fill: Vec<SceneSprite> = frame
            .light
            .tunnels
            .iter()
            .map(|(h, _)| hull_fill(h, 0))
            .collect();
        let vision = frame.los.as_ref().and_then(|l| l.vision);
        self.glows.upload(
            gpu,
            &[
                &frame.gap_glows,
                &frame.halos,
                &frame.electrical_arcs,
                &frame.light.sprites,
                &tunnel_fill,
                vision.as_slice(),
            ],
        );
        self.debug
            .prepare(gpu, &frame.debug_lines, &frame.camera, size);
        self.level.prepare(
            gpu,
            frame.level.as_ref(),
            &frame.camera,
            frame.lighting,
            size,
            &self.options.loader,
        );
        let (Some(up), Some(t)) = (&self.uploaded, &self.targets) else {
            return;
        };
        if !frame.bodies.is_empty() {
            gpu.queue
                .write_buffer(&up.bodies, 0, bytemuck::cast_slice(&frame.bodies));
        }
        {
            // Every slot is written, so subs missing this frame read zero.
            let mut offsets = vec![[0.0f32; 4]; up.sub_capacity];
            for (slot, o) in offsets.iter_mut().zip(&frame.sub_offsets) {
                *slot = [o[0], o[1], 0.0, 0.0];
            }
            for (slot, shade) in offsets.iter_mut().zip(&frame.sub_shades) {
                slot[2] = shade.clamp(0.0, 1.0);
            }
            gpu.queue
                .write_buffer(&up.subs, 0, bytemuck::cast_slice(&offsets));
        }
        if !frame.wall_damage.is_empty() && !up.scene.wall_sections.is_empty() {
            let n = frame.wall_damage.len().min(up.scene.wall_sections.len());
            gpu.queue.write_buffer(
                &up.wall_damage,
                0,
                bytemuck::cast_slice(&frame.wall_damage[..n]),
            );
        }
        {
            gpu.queue
                .write_buffer(&up.brightness, 0, bytemuck::cast_slice(&up.now));
        }
        let scene = &up.scene;
        // 2. Back structures → map.
        {
            let mut pass = begin(
                &self.times,
                encoder,
                "back structures",
                &t.map.view,
                Some([0.0; 4]),
            );
            self.draw_list(
                &mut pass,
                &up.lists[0],
                &self.sprite_alpha,
                &self.camera_group,
            );
        }
        // 3. Damageable walls.
        {
            let mut pass = begin(
                &self.times,
                encoder,
                "walls",
                &t.damageable.view,
                Some([0.0; 4]),
            );
            pass.set_bind_group(2, &up.wall_group, &[]);
            self.draw_list(
                &mut pass,
                &up.lists[2],
                &self.sprite_wall,
                &self.camera_group,
            );
        }
        // 4. Highlight map (`item-sprites.md` §17.3), part of the light map
        // rendering: cleared to opaque black.
        let highlight = frame.lighting && self.characters.has_highlight();
        if highlight {
            let mut pass = begin(
                &self.times,
                encoder,
                "highlight map",
                &t.highlight.view,
                Some([0.0, 0.0, 0.0, 1.0]),
            );
            self.characters
                .draw_highlight(&mut pass, &self.light_camera_group);
        }
        // The limbs' glow sprites cover each other in a map of their own.
        let limb_lights = frame.lighting && self.characters.has_limb_lights();
        if limb_lights {
            let mut pass = begin(
                &self.times,
                encoder,
                "limb light map",
                &t.limb_lights.view,
                Some([0.0, 0.0, 0.0, 1.0]),
            );
            self.characters
                .draw_limb_lights(&mut pass, &self.light_camera_group);
        }
        // 4. Light map (§4.5).
        if frame.lighting {
            let ambient = frame
                .level
                .as_ref()
                .map_or(scene.ambient, |l| l.light_ambient);
            let mut pass = begin(
                &self.times,
                encoder,
                "light map",
                &t.lightmap.view,
                Some(ambient),
            );
            self.characters
                .draw_background_lights(&mut pass, &self.light_camera_group);
            self.draw_lights(&mut pass, up, up.behind.clone());
            self.draw_dynamic_lights(&mut pass, up, true);
            // Additive water particles (§4.5 step 3, first additive group).
            self.draw_particles(
                &mut pass,
                6,
                &self.sprite_additive,
                &self.light_camera_group,
            );
            self.draw_list(
                &mut pass,
                &up.hull_fill,
                &self.sprite_replace,
                &self.light_camera_group,
            );
            self.draw_frame_list(&mut pass, 4, &self.sprite_replace);
            // Gap glow at open breaches (§8.3), before the blackout.
            self.draw_glows(&mut pass, 0);
            self.screen_pass(&mut pass, &self.black_out, &t.damageable_group);
            self.draw_list(
                &mut pass,
                &up.lists[4],
                &self.sprite_additive,
                &self.light_camera_group,
            );
            self.draw_glows(&mut pass, 3);
            // The highlight map, before the character silhouettes
            // (`item-sprites.md` §17.4).
            if highlight {
                self.screen_pass(&mut pass, &self.add_highlight, &t.highlight_group);
            }
            // Character silhouettes (zoom > 0.5, `character-rendering.md`
            // §10.1); the frame has none otherwise.
            self.characters
                .draw_silhouettes(&mut pass, &self.light_camera_group);
            if limb_lights {
                self.screen_pass(&mut pass, &self.add_highlight, &t.limb_lights_group);
            }
            // Electrical discharges (`misc-item-components.md` §2.13).
            self.draw_glows(&mut pass, 2);
            self.draw_lights(&mut pass, up, up.normal.clone());
            self.draw_volumes(&mut pass, up, &up.volumes);
            self.draw_dynamic_lights(&mut pass, up, false);
            // Additive air particles (last additive group, before the halo).
            self.draw_particles(
                &mut pass,
                7,
                &self.sprite_additive,
                &self.light_camera_group,
            );
            // The halo (§4.5 step 4), last.
            self.draw_glows(&mut pass, 1);
        }
        // 1. LOS texture (§5.2).
        if let Some(view) = &frame.los {
            let data = [
                Vec4Uniform([view.eye[0], view.eye[1], view.alpha, 0.0]),
                Vec4Uniform(view.color),
            ];
            gpu.queue
                .write_buffer(&self.los_buffer, 0, bytemuck::cast_slice(&data));
            // Everything is visible, or only the area of obstructed vision.
            let clear = if vision.is_some() { 0.0 } else { 1.0 };
            let clear = Some([clear, clear, clear, 1.0]);
            let mut pass = begin(&self.times, encoder, "los", &t.los.view, clear);
            self.draw_frame_list(&mut pass, 5, &self.sprite_alpha);
            if let Some((buffer, count)) = &up.los_segments {
                pass.set_pipeline(&self.los_shadow);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..4, 0..*count);
            }
            if let (Some((buffer, count)), Some(texture)) =
                (&up.los_ends, up.scene.penumbra_texture)
            {
                pass.set_pipeline(&self.los_penumbra);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_bind_group(1, self.texture_bind(texture), &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..3, 0..*count);
            }
        }
        // 5. Background, with the back structures on top.
        {
            let mut pass = begin_covered(
                &self.times,
                encoder,
                "background",
                &t.background.view,
                Some(scene.background),
                Some(&t.cover),
            );
            // Nothing behind the opaque parts of the submarine is needed.
            if up.lists[0].len() > 0 {
                self.screen_pass(&mut pass, &self.mark_cover, &t.map_group);
            }
            // The biome's background sprites (§3.5), the back level
            // objects, the water particle layers and the background
            // particles, then the level walls and the mid level objects
            // (`level-rendering.md` §4.2).
            self.draw_particles(&mut pass, 8, &self.alpha_behind, &self.camera_group);
            self.characters
                .draw_level_objects(&mut pass, &self.camera_group, LevelLayer::Back);
            self.draw_particles(&mut pass, 10, &self.alpha_behind, &self.camera_group);
            self.draw_particles(&mut pass, 11, &self.alpha_behind, &self.camera_group);
            self.level.draw(&mut pass);
            self.characters
                .draw_level_objects(&mut pass, &self.camera_group, LevelLayer::Mid);
            // Water particles behind subs (`particles.md` §8.4).
            self.draw_particles(&mut pass, 0, &self.alpha_behind, &self.camera_group);
            self.draw_particles(&mut pass, 1, &self.additive_behind, &self.camera_group);
            self.screen_pass(&mut pass, &self.cover_over, &t.map_group);
        }
        // 6. Main scene below water.
        {
            let mut pass = begin(&self.times, encoder, "scene", &t.map.view, Some([0.0; 4]));
            self.screen_pass(&mut pass, &self.copy_replace, &t.background_group);
            // Hull decals lie behind everything else of the batch
            // (`decals.md` §9.1).
            self.draw_particles(&mut pass, 9, &self.sprite_alpha, &self.camera_group);
            // Characters: the sorted batch interleaved by depth, then the
            // deferred batch (`character-rendering.md` §3).
            self.draw_back_with_characters(&mut pass, up, frame);
            self.characters.draw_deferred(&mut pass, &self.camera_group);
            // The front level objects (`level-rendering.md` §4.3).
            self.characters
                .draw_level_objects(&mut pass, &self.camera_group, LevelLayer::Front);
        }
        // 7. Copy for the water shader; without particles it sees the scene
        // itself.
        let copied = self.particles.runs[2..5].iter().any(|r| !r.is_empty());
        if copied {
            encoder.copy_texture_to_texture(
                t.map.texture.as_image_copy(),
                t.water_copy.texture.as_image_copy(),
                wgpu::Extent3d {
                    width: t.map.width,
                    height: t.map.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        // 7 (cont.). Alpha water particles in hulls into the water copy.
        if !self.particles.runs[2].is_empty() {
            let mut pass = begin(
                &self.times,
                encoder,
                "water particles",
                &t.water_copy.view,
                None,
            );
            self.draw_particles(&mut pass, 2, &self.sprite_alpha, &self.camera_group);
        }
        // 8. Air particles into the scene (seen only through the air pass).
        if !self.particles.runs[3].is_empty() || !self.particles.runs[4].is_empty() {
            let mut pass = begin(&self.times, encoder, "air particles", &t.map.view, None);
            self.draw_particles(&mut pass, 3, &self.sprite_alpha, &self.camera_group);
            self.draw_particles(&mut pass, 4, &self.sprite_additive, &self.camera_group);
        }
        // 9–13. Water and air, walls, front entities, lighting.
        {
            let mut pass = begin(
                &self.times,
                encoder,
                "final",
                &t.final_.view,
                Some([0.0, 0.0, 0.0, 1.0]),
            );
            if let Some([with_copy, plain]) = &t.water_group {
                let water = if copied { with_copy } else { plain };
                pass.set_pipeline(&self.water_full);
                pass.set_bind_group(0, &self.water_uniform_group, &[]);
                pass.set_bind_group(1, water, &[]);
                pass.draw(0..3, 0..1);
                if up.hull_count > 0 {
                    pass.set_pipeline(&self.water_hull);
                    pass.set_vertex_buffer(0, up.hulls.slice(..));
                    pass.draw(0..4, 0..up.hull_count);
                }
            }
            self.screen_pass(&mut pass, &self.copy_alpha, &t.damageable_group);
            // 11. Entities over water with the per-frame items interleaved.
            self.draw_front_with_items(&mut pass, up, frame);
            // 12. Additive water particles in hulls, then electrical
            // discharges.
            self.draw_particles(&mut pass, 5, &self.sprite_additive, &self.camera_group);
            self.draw_frame_sprites(&mut pass, 2, &self.camera_group);
            if frame.lighting {
                self.screen_pass(&mut pass, &self.multiply, &t.lightmap_group);
            }
            // 14. The level's barrier strips, not lit (`level-rendering.md`
            // §4.6, §8).
            self.level.draw_barriers(&mut pass);
            // 15. LOS overlay.
            if frame.los.is_some() {
                pass.set_pipeline(&self.los_overlay);
                pass.set_bind_group(0, &self.los_uniform_group, &[]);
                pass.set_bind_group(1, &t.los_group, &[]);
                pass.draw(0..3, 0..1);
            }
            // 16. Grain (controlled character only; zero otherwise).
            self.screen_fx.draw_grain(&mut pass);
        }
        // Anti-aliasing (off by default), before the post-process.
        self.smooth(gpu, encoder);
        let Some(t) = &self.targets else {
            return;
        };
        let mut image = self.smoothing.as_ref().map_or(&t.final_group, |s| &s.group);
        if let Some(bent) = self.bent.as_ref().filter(|_| self.pulls_on) {
            let black = Some([0.0, 0.0, 0.0, 1.0]);
            let mut pass = begin(&self.times, encoder, "pull", &bent.image.view, black);
            pass.set_pipeline(&self.pull);
            pass.set_bind_group(0, image, &[]);
            pass.set_bind_group(1, &self.pull_group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            image = &bent.group;
        }
        // 17. Post-process into the surface: blur / aberration /
        // distortion combined, aberration alone, or a plain copy.
        {
            let mut pass = begin(
                &self.times,
                encoder,
                "post",
                surface,
                Some([0.0, 0.0, 0.0, 1.0]),
            );
            if !self.screen_fx.draw_post(&mut pass, image) {
                let pipeline = if aberration[..3].iter().any(|&k| k != 0.0) {
                    &self.aberration
                } else {
                    &self.copy_surface
                };
                self.screen_pass(&mut pass, pipeline, image);
            }
            // 19 (health HUD part): affliction overlays, then the damage
            // overlay (`character-hud.md` §8.2–§8.3), before the GUI.
            self.screen_fx.draw_overlays(&mut pass);
        }
        // Debug drawing over the world image, under the GUI.
        if self.debug.has_lines() {
            let mut pass = begin(&self.times, encoder, "debug lines", surface, None);
            self.debug.draw(&mut pass);
        }
    }
}

/// Radial strength per channel of the post-process (`world-rendering.md`
/// §7): the base strengths (only these depend on the aberration setting),
/// the controlled character's afflictions and radial distortion, and the
/// level's share (`level-rendering.md` §11.1).
fn post_aberration(setting: bool, fx: &super::ScreenEffects, level: f32) -> [f32; 4] {
    // Matches original behaviour: base (−0.02, −0.01, 0), afflictions and
    // the level add (−0.03, −0.015, 0) × strength, radial distortion
    // −strength on all.
    let base = if setting { [-0.02, -0.01] } else { [0.0; 2] };
    let a = fx.chromatic_aberration + level;
    let r = fx.radial_distort;
    [base[0] - 0.03 * a - r, base[1] - 0.015 * a - r, -r, 0.0]
}

/// LOS segments (doors cut to their closed part) and their penumbra ends,
/// each at its sub's offset.
fn los_lists(
    casters: &Casters,
    door_open: &[f32],
    offsets: &[[f32; 2]],
) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let segments = placement::placed_los_segments(casters, door_open, offsets);
    let ends = segments
        .iter()
        .flat_map(|s| [[s[0], s[1], s[2], s[3]], [s[2], s[3], s[0], s[1]]])
        .collect();
    (segments, ends)
}

/// The LOS segments of this frame as built: the casters' segments with
/// every door's segment cut to its closed part at `door_open` (one amount
/// per [`Casters::door_shadows`] entry). The CPU uses
/// [`placement::placed_los_segments`] (the same list at the frame's sub
/// offsets) to hide what the pass darkens.
pub fn los_segments_now(casters: &Casters, door_open: &[f32]) -> Vec<[f32; 4]> {
    placement::placed_los_segments(casters, door_open, &[])
}

type LosBuffer = Option<(wgpu::Buffer, u32)>;

/// Uploads the LOS segment and penumbra end buffers.
fn los_buffers(
    gpu: &GpuContext,
    casters: &Casters,
    door_open: &[f32],
    offsets: &[[f32; 2]],
) -> (LosBuffer, LosBuffer) {
    let (segments, ends) = los_lists(casters, door_open, offsets);
    let upload = |label: &str, data: &[[f32; 4]]| {
        (!data.is_empty()).then(|| {
            (
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytemuck::cast_slice(data),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                data.len() as u32,
            )
        })
    };
    (upload("los segments", &segments), upload("los ends", &ends))
}

/// The ambient light of a hull as a filled rectangle: rgb × alpha, black by
/// default; `sub` is the hull's submarine tag.
fn hull_fill(h: &HullView, sub: u32) -> SceneSprite {
    let a = h.ambient[3];
    SceneSprite {
        texture: WHITE_TEXTURE,
        sprite: WorldSprite {
            pivot: [h.rect[0], h.rect[1]],
            offset: [0.0, 0.0],
            size: [h.rect[2], h.rect[3]],
            rotation: 0.0,
            light: 0.0,
            body: 0.0,
            pad: [0.0, sub as f32, 0.0],
            src: [0.0, 0.0, 1.0, 1.0],
            color: [h.ambient[0] * a, h.ambient[1] * a, h.ambient[2] * a, 1.0],
        },
    }
}

/// The plain scene lights in one instance buffer: background lights first,
/// then the others; shadow-casting ones (never background lights) become
/// light volumes (§4.4) instead. Returns the buffer, the texture and light
/// of each instance and the two instance ranges.
fn light_buffer(
    gpu: &GpuContext,
    lights: &[super::WorldLight],
) -> (Option<wgpu::Buffer>, LightInstances, Range<u32>, Range<u32>) {
    let shadowed = |l: &super::WorldLight| l.cast_shadows && !l.behind_subs;
    // Lights without a range only carry a glow sprite.
    let shines = |i: &usize| lights[*i].range >= 1.0;
    let mut order: Vec<usize> = (0..lights.len())
        .filter(shines)
        .filter(|&i| lights[i].behind_subs)
        .collect();
    let behind = 0..order.len() as u32;
    order.extend(
        (0..lights.len())
            .filter(shines)
            .filter(|&i| !lights[i].behind_subs && !shadowed(&lights[i])),
    );
    let normal = behind.end..order.len() as u32;
    let mut instances = Vec::with_capacity(order.len());
    let mut textures = Vec::with_capacity(order.len());
    for &i in &order {
        let l = &lights[i];
        instances.push(LightInstance {
            position: l.position,
            range: l.range,
            index: i as f32,
            origin: l.origin,
            rotation: l.rotation,
            pad: 0.0,
        });
        textures.push((l.texture, i));
    }
    let buffer = (!instances.is_empty()).then(|| {
        gpu.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("lights"),
                contents: bytemuck::cast_slice(&instances),
                usage: wgpu::BufferUsages::VERTEX,
            })
    });
    (buffer, textures, behind, normal)
}

/// Recomputes the shapes of the scene's lights that are seen and stale
/// against the current casters and rewrites the static light volumes.
fn refresh_shadow_lights(gpu: &GpuContext, up: &mut Uploaded) {
    let needed: Vec<usize> = (0..up.shadow_lights.len())
        .filter(|&k| up.shadow_lights[k].stale && up.is_lit(up.shadow_lights[k].light))
        .collect();
    if needed.is_empty() {
        return;
    }
    up.place_occluders();
    let light_of = |&k: &usize| up.placed_lights.get(up.shadow_lights[k].light);
    let refs: Vec<&super::WorldLight> = needed.iter().filter_map(light_of).collect();
    let shapes = light_polygons(&refs, &up.occluders.placed);
    for (k, shape) in needed.iter().zip(shapes) {
        let s = &mut up.shadow_lights[*k];
        (s.shape, s.stale) = (shape, false);
    }
    up.volumes
        .write(gpu, static_volumes(&up.placed_lights, &up.shadow_lights));
}

/// True when a door moved enough to rebuild shadows (`world-rendering.md`
/// §4.7: more than 5 units of its extent, or reaching fully open/closed).
fn door_moved(d: &super::DoorShadow, applied: f32, open: f32) -> bool {
    if open == applied {
        return false;
    }
    let extent = if d.horizontal { d.rect[2] } else { d.rect[3] };
    (open - applied).abs() * extent > 5.0 || open <= 0.0 || open >= 1.0
}

fn column_buffer(gpu: &GpuContext, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("water columns"),
        size: (capacity.max(1) * size_of::<WaterColumn>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn sub_buffer(gpu: &GpuContext, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("submarine offsets"),
        size: (capacity.max(1) * size_of::<[f32; 4]>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn body_buffer(gpu: &GpuContext, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("moving bodies"),
        size: (capacity.max(1) * size_of::<super::BodyTransform>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
/// The static light volumes in scene order: light, brightness index and
/// polygon (lights without a polygon have no volume).
fn static_volumes<'a>(
    lights: &'a [super::WorldLight],
    shadow_lights: &'a [ShadowLight],
) -> impl Iterator<Item = (&'a super::WorldLight, usize, &'a [[f32; 2]])> {
    shadow_lights
        .iter()
        .filter_map(|s| Some((lights.get(s.light)?, s.light, s.shape.as_deref()?)))
}
#[cfg(test)]
mod door_shadow_tests {
    use super::*;

    #[test]
    fn a_new_scene_object_is_uploaded_even_with_the_same_generation() {
        let first = Arc::new(WorldScene {
            generation: 1,
            ..WorldScene::default()
        });
        let next_round = Arc::new(WorldScene {
            generation: 1,
            ..WorldScene::default()
        });
        assert!(!scene_changed((1, &first), &Arc::clone(&first)));
        assert!(scene_changed((1, &first), &next_round), "next round");
        assert!(scene_changed((0, &first), &first), "new generation");
    }

    #[test]
    fn aberration_adds_afflictions_and_radial_distortion() {
        let mut fx = super::super::ScreenEffects::default();
        assert_eq!(post_aberration(true, &fx, 0.0), [-0.02, -0.01, 0.0, 0.0]);
        assert_eq!(post_aberration(false, &fx, 0.0), [0.0; 4], "setting off");
        fx.chromatic_aberration = 2.0;
        fx.radial_distort = 0.5;
        let k = post_aberration(true, &fx, 0.0);
        assert!(
            (k[0] + 0.58).abs() < 1e-6 && (k[1] + 0.54).abs() < 1e-6,
            "{k:?}"
        );
        assert_eq!(k[2], -0.5);
        // Only the base share depends on the setting.
        let k = post_aberration(false, &fx, 10.0);
        assert!(
            (k[0] + 0.86).abs() < 1e-6 && (k[1] + 0.68).abs() < 1e-6,
            "{k:?}"
        );
    }

    #[test]
    fn doors_rebuild_after_five_units_or_at_the_ends() {
        let d = super::super::DoorShadow {
            rect: [0.0, 0.0, 24.0, 208.0],
            horizontal: false,
            open: 0.0,
            los: None,
            shadow_scale: [1.0; 2],
            mirrored: false,
            window: None,
        };
        assert!(!door_moved(&d, 0.0, 0.0));
        assert!(!door_moved(&d, 0.0, 0.02), "4.16 units");
        assert!(door_moved(&d, 0.0, 0.03), "6.24 units");
        assert!(door_moved(&d, 0.99, 1.0), "fully open");
        assert!(door_moved(&d, 0.01, 0.0), "fully closed");
    }
}
