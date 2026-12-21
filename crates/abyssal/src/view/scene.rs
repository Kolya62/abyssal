// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Builds the static world scene of loaded submarines: sprite quads per
//! pass, lights, shadow casters and hulls.
//!
//! Rules: `docs/specs/map-entity-prefabs.md` §2–§5, `world-rendering.md`
//! §4; design: `docs/adr/0010-submarine-view-and-world-renderer.md`.

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::prefabs::{
    AnimKind, Condition, DecorativeSprite, ItemPrefab, MapPrefabs, SpriteDef, StructurePrefab,
    candidates,
};
use abyssal_render::world::{
    DoorShadow, HullView, LightAnim, Occluder, SceneLists, SceneSprite, SubTags, WallView,
    WorldLight, WorldScene, WorldSprite,
};
use abyssal_sim::entities::{Item, Structure};
use abyssal_sim::{EntityId, EntityKind, MapEntity, Submarine, World};

use super::tiling::tiled;

/// Default light texture (`world-rendering.md` §4.1).
pub const DEFAULT_LIGHT_TEXTURE: &str = "Content/Lights/pointlight_bright.png";
/// Water bump texture (§6.3).
pub const WATER_BUMP: &str = "Content/Effects/waterbump.png";
/// LOS penumbra texture (§5.2).
pub const PENUMBRA: &str = "Content/Lights/penumbra.png";
/// The wall damage stencil (`world-rendering.md` §8.1).
pub const WALL_STENCIL: &str = "Content/Map/walldamage.png";

/// Which pass list a part goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    BackStructures,
    Back,
    Walls,
    Front,
    LightSprites,
}

fn slot(list: List) -> usize {
    match list {
        List::BackStructures => 0,
        List::Back => 1,
        List::Walls => 2,
        List::Front => 3,
        List::LightSprites => 4,
    }
}

/// A shadow caster's LOS segment before merging (`world-rendering.md`
/// §4.7).
#[derive(Debug, Clone, Copy)]
struct LosHull {
    a: [f32; 2],
    b: [f32; 2],
    thickness: f32,
    min: [f32; 2],
    max: [f32; 2],
    max_stretch: Option<f32>,
    /// Submarine tag (load index + 1): segments merge only within a sub.
    sub: u32,
}

fn sub2(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn length2(a: [f32; 2]) -> f32 {
    dot2(a, a).sqrt()
}

/// The closest point to `p` on segment `a`–`b`.
fn closest_on_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let ab = sub2(b, a);
    let len = dot2(ab, ab);
    if len <= f32::EPSILON {
        return a;
    }
    let t = (dot2(sub2(p, a), ab) / len).clamp(0.0, 1.0);
    [a[0] + ab[0] * t, a[1] + ab[1] * t]
}

/// Stretches each LOS segment end to meet a neighbouring segment, so walls
/// meeting at corners leave no gaps (§4.7): along the segment by at most
/// clamp(0.65 × neighbour thickness, 16, 512) (or the neighbour's own
/// limit), half the segment length when the end does not touch the
/// neighbour's box, and sideways by at most min(along, 0.35 × own
/// thickness). The end moves to the lines' intersection when that lies
/// outward and within reach, else to the nearest point of the neighbour.
fn merge_los_segments(hulls: &[LosHull]) -> Vec<[f32; 4]> {
    hulls
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let len = length2(sub2(h.b, h.a));
            let mut ends = [h.a, h.b];
            for (end, other) in [(0usize, h.b), (1usize, h.a)] {
                let e = [h.a, h.b][end];
                let out = sub2(e, other);
                let out_len = length2(out);
                if out_len < 0.001 {
                    continue;
                }
                let dir = [out[0] / out_len, out[1] / out_len];
                let mut best: Option<([f32; 2], f32)> = None;
                for (j, n) in hulls.iter().enumerate() {
                    // Neighbours in the same submarine only (§4.7).
                    if i == j || n.sub != h.sub {
                        continue;
                    }
                    let touches = e[0] >= n.min[0] - 2.0
                        && e[0] <= n.max[0] + 2.0
                        && e[1] >= n.min[1] - 2.0
                        && e[1] <= n.max[1] + 2.0;
                    let mut along_limit = n
                        .max_stretch
                        .unwrap_or_else(|| (0.65 * n.thickness).clamp(16.0, 512.0));
                    if !touches {
                        along_limit = along_limit.min(len / 2.0);
                    }
                    let side_limit = along_limit.min(0.35 * h.thickness);
                    let mut candidate = None;
                    // Intersection of the two centre lines, outward.
                    let nd = sub2(n.b, n.a);
                    let denom = cross2(dir, nd);
                    if denom.abs() > 1e-4 {
                        let t = cross2(sub2(n.a, e), nd) / denom;
                        let u = cross2(sub2(n.a, e), dir) / denom;
                        if t >= 0.0 && t <= along_limit && (-0.01..=1.01).contains(&u) {
                            candidate = Some([e[0] + dir[0] * t, e[1] + dir[1] * t]);
                        }
                    }
                    if candidate.is_none() {
                        let q = closest_on_segment(e, n.a, n.b);
                        let d = sub2(q, e);
                        let along = dot2(d, dir).abs();
                        let side = cross2(dir, d).abs();
                        if along <= along_limit && side <= side_limit {
                            candidate = Some(q);
                        }
                    }
                    if let Some(c) = candidate {
                        let dist = length2(sub2(c, e));
                        // Do not move the end too close to the other end.
                        if length2(sub2(c, other)) > 1.0 && best.is_none_or(|(_, d)| dist < d) {
                            best = Some((c, dist));
                        }
                    }
                }
                if let Some((c, _)) = best {
                    ends[end] = c;
                }
            }
            [ends[0][0], ends[0][1], ends[1][0], ends[1][1]]
        })
        .collect()
}

/// Does this structure cast light shadows and block sight
/// (`world-rendering.md` §4.7)? Only structures with a wall body do:
/// `castshadow` alone is not enough, so body-less decorations (the
/// separatist sub parts many subs use as background), `DisableCollision`
/// instances and stairs cast nothing.
fn casts_convex_hull(prefab: &StructurePrefab, s: &Structure) -> bool {
    s.cast_shadow && prefab.body && !s.disable_collision && !prefab.is_stairs()
}

struct Part {
    depth: f32,
    sprite: SceneSprite,
}

fn rgba(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// A small deterministic hash in 0..1 for the "random" parts of
/// decorative sprites (the original's are not reproducible, §4.7).
fn unit_hash(id: u16, salt: u32) -> f32 {
    let mut x = u32::from(id).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65_535.0
}

/// Builds world scenes; textures get indices in first-use order.
pub struct SceneBuilder<'a> {
    prefabs: &'a MapPrefabs,
    resolve_install: &'a dyn Fn(&str) -> Option<PathBuf>,
    textures: Vec<Arc<Path>>,
    index: HashMap<Arc<Path>, u32>,
    dims: HashMap<Arc<Path>, Option<[f32; 2]>>,
    lists: [Vec<Part>; 5],
    lights: Vec<WorldLight>,
    occluders: Vec<Occluder>,
    los_hulls: Vec<LosHull>,
    hulls: Vec<HullView>,
    /// Game ids of [`Self::hulls`], in the same order.
    hull_ids: Vec<EntityId>,
    default_light: Option<u32>,
    /// Items with moving bodies: their body index + 1 (`WorldSprite::body`).
    dynamic: HashMap<EntityId, f32>,
    /// Body tag of the item being built.
    current_body: f32,
    /// Door leaves' body tags (after the moving items' tags).
    door_tags: HashMap<EntityId, f32>,
    /// Doors as light shadow casters and their game ids (same order).
    door_shadows: Vec<DoorShadow>,
    door_ids: Vec<EntityId>,
    /// False while adding an occluder that is only a LOS hull (doors cast
    /// light shadows through `door_shadows`).
    light_occluders: bool,
    /// Damageable walls, their game ids and their sections (§8.1).
    walls: Vec<WallView>,
    wall_ids: Vec<EntityId>,
    wall_sections: Vec<[f32; 2]>,
    /// Wall tag (index + 1) of the sprites being pushed.
    current_wall: f32,
    /// Items drawn per frame (`view/items`): their main, broken and
    /// decorative sprites and contained items stay out of the scene.
    item_views: HashSet<EntityId>,
    /// The item whose sprites are being pushed.
    current_item: Option<EntityId>,
    /// Copies of each item's scene sprites (the highlight map draws them,
    /// `item-sprites.md` §17.3).
    item_parts: HashMap<EntityId, Vec<SceneSprite>>,
    /// Submarine tag (load index + 1) of everything being added; the
    /// renderer draws it at that sub's offset (`placement.rs`).
    current_sub: u32,
    /// Tags of the lights, occluders, doors and hulls (same orders).
    subs: SubTags,
    /// The item light behind each scene light (same order as the lights).
    light_items: Vec<SceneLightItem>,
}

/// The item light component a scene light belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneLightItem {
    /// Item.
    pub item: EntityId,
    /// Prefab component index of the light.
    pub component: usize,
    /// `IsOn` as loaded (for a view without simulation).
    pub is_on: bool,
}

impl<'a> SceneBuilder<'a> {
    /// A builder; `resolve_install` finds files of the install by content
    /// path.
    pub fn new(
        prefabs: &'a MapPrefabs,
        resolve_install: &'a dyn Fn(&str) -> Option<PathBuf>,
    ) -> Self {
        Self {
            prefabs,
            resolve_install,
            textures: Vec::new(),
            index: HashMap::new(),
            dims: HashMap::new(),
            lists: Default::default(),
            lights: Vec::new(),
            occluders: Vec::new(),
            los_hulls: Vec::new(),
            hulls: Vec::new(),
            hull_ids: Vec::new(),
            default_light: None,
            dynamic: HashMap::new(),
            current_body: 0.0,
            door_tags: HashMap::new(),
            door_shadows: Vec::new(),
            door_ids: Vec::new(),
            light_occluders: true,
            walls: Vec::new(),
            wall_ids: Vec::new(),
            wall_sections: Vec::new(),
            current_wall: 0.0,
            item_views: HashSet::new(),
            current_item: None,
            item_parts: HashMap::new(),
            current_sub: 0,
            subs: SubTags::default(),
            light_items: Vec::new(),
        }
    }

    /// The item light behind each scene light, in [`WorldScene::lights`]
    /// order.
    pub fn light_items(&self) -> &[SceneLightItem] {
        &self.light_items
    }

    /// Game ids of the damageable walls, in [`WorldScene::walls`] order.
    pub fn wall_ids(&self) -> &[EntityId] {
        &self.wall_ids
    }

    /// Game ids of the scene's doors, in [`WorldScene::door_shadows`] order.
    pub fn door_ids(&self) -> &[EntityId] {
        &self.door_ids
    }

    /// Doors whose leaves follow the simulation, in `WorldFrame::bodies`
    /// order after the moving items set with [`Self::set_dynamic`].
    pub fn set_doors(&mut self, doors: &[EntityId]) {
        let first = self.dynamic.len();
        self.door_tags = doors
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, (first + i + 1) as f32))
            .collect();
    }

    /// Marks items whose sprites follow a moving body: `bodies[i]` is the
    /// item drawn with transform `i` of `WorldFrame::bodies`.
    pub fn set_dynamic(&mut self, bodies: &[EntityId]) {
        self.dynamic = bodies
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, (i + 1) as f32))
            .collect();
    }

    fn texture(&mut self, path: &Arc<Path>) -> u32 {
        if let Some(&i) = self.index.get(path) {
            return i;
        }
        let i = self.textures.len() as u32;
        self.textures.push(Arc::clone(path));
        self.index.insert(Arc::clone(path), i);
        i
    }

    /// Registers a sprite's texture for drawing outside the static lists
    /// (particles): its texture index and source rect, the whole texture
    /// for a zero source size. `None` when the texture is missing.
    pub fn sprite_texture(&mut self, sprite: &SpriteDef) -> Option<(u32, [f32; 4])> {
        let source = self.source(sprite)?;
        let index = self.texture(sprite.texture.as_ref()?);
        Some((index, source))
    }

    fn install_texture(&mut self, raw: &str) -> Option<u32> {
        let path: Arc<Path> = Arc::from((self.resolve_install)(raw)?.as_path());
        Some(self.texture(&path))
    }

    /// The sprite's source rectangle; a zero size uses the whole texture.
    fn source(&mut self, sprite: &SpriteDef) -> Option<[f32; 4]> {
        let path = sprite.texture.as_ref()?;
        if !sprite.uses_whole_texture() {
            return Some(sprite.source);
        }
        let dims = *self.dims.entry(Arc::clone(path)).or_insert_with(|| {
            image::image_dimensions(path.as_ref())
                .ok()
                .map(|(w, h)| [w as f32, h as f32])
        });
        dims.map(|[w, h]| [sprite.source[0], sprite.source[1], w, h])
    }

    /// The original's tie-broken draw depth (§5.2), with a deterministic
    /// texture index (ADR 0010).
    fn tie_broken(&mut self, base: f32, sprite: Option<&SpriteDef>, id: EntityId) -> f32 {
        let tex = sprite
            .and_then(|s| s.texture.as_ref())
            .map_or(0, |p| self.texture(p));
        (base + (tex % 100) as f32 * 1e-6 + f32::from(id.0 % 100) * 1e-7).min(1.0)
    }

    /// Marks the sprites pushed to `list` since `from` as following a light.
    fn tag_from(&mut self, list: List, from: usize, tag: f32) {
        for part in &mut self.lists[slot(list)][from..] {
            part.sprite.sprite.light = tag;
        }
    }

    /// Items whose changing parts are drawn per frame (`view/items`).
    pub fn set_item_views(&mut self, ids: &HashSet<EntityId>) {
        self.item_views = ids.clone();
    }

    /// Takes the copies of each item's scene sprites (call before
    /// [`Self::finish`]).
    pub fn take_item_parts(&mut self) -> HashMap<EntityId, Vec<SceneSprite>> {
        std::mem::take(&mut self.item_parts)
    }

    fn push(&mut self, list: List, depth: f32, texture: u32, mut sprite: WorldSprite) {
        sprite.body = self.current_body;
        sprite.pad[0] = self.current_wall;
        sprite.pad[1] = self.current_sub as f32;
        if let Some(id) = self.current_item
            && matches!(list, List::Back | List::Front)
        {
            self.item_parts
                .entry(id)
                .or_default()
                .push(SceneSprite { texture, sprite });
        }
        self.lists[slot(list)].push(Part {
            depth,
            sprite: SceneSprite { texture, sprite },
        });
    }

    /// A simple sprite draw: `origin` in texels, mirrored on flipped axes.
    #[allow(clippy::too_many_arguments)]
    fn simple(
        &mut self,
        list: List,
        depth: f32,
        sprite: &SpriteDef,
        pos: [f32; 2],
        scale: [f32; 2],
        rotation: f32,
        flip: [bool; 2],
        color: [f32; 4],
    ) {
        let Some(src) = self.source(sprite) else {
            return;
        };
        let Some(path) = sprite.texture.clone() else {
            return;
        };
        let texture = self.texture(&path);
        let mut origin = [sprite.origin[0] * src[2], sprite.origin[1] * src[3]];
        let mut s = src;
        if flip[0] {
            origin[0] = src[2] - origin[0];
            s[0] += src[2];
            s[2] = -src[2];
        }
        if flip[1] {
            origin[1] = src[3] - origin[1];
            s[1] += src[3];
            s[3] = -src[3];
        }
        self.push(
            list,
            depth,
            texture,
            WorldSprite {
                pivot: pos,
                offset: [-origin[0] * scale[0], -origin[1] * scale[1]],
                size: [src[2] * scale[0], src[3] * scale[1]],
                rotation,
                light: 0.0,
                body: 0.0,
                pad: [0.0; 3],
                src: s,
                color,
            },
        );
    }

    /// A tiled draw (§2.8) about `pivot` with `origin` in screen pixels.
    #[allow(clippy::too_many_arguments)]
    fn tiled(
        &mut self,
        list: List,
        depth: f32,
        sprite: &SpriteDef,
        pivot: [f32; 2],
        origin: [f32; 2],
        target: [f32; 2],
        k: [f32; 2],
        start: [f32; 2],
        flip: [bool; 2],
        rotation: f32,
        color: [f32; 4],
    ) {
        let Some(src) = self.source(sprite) else {
            return;
        };
        let Some(path) = sprite.texture.clone() else {
            return;
        };
        let texture = self.texture(&path);
        for slice in tiled(target, src, k, start, flip) {
            self.push(
                list,
                depth,
                texture,
                WorldSprite {
                    pivot,
                    offset: [slice.pos[0] - origin[0], slice.pos[1] - origin[1]],
                    size: slice.size,
                    rotation,
                    light: 0.0,
                    body: 0.0,
                    pad: [0.0; 3],
                    src: slice.src,
                    color,
                },
            );
        }
    }

    /// Adds every loaded submarine.
    pub fn add_world(&mut self, world: &World) {
        for (k, sub) in world.submarines.iter().enumerate() {
            self.current_sub = k as u32 + 1;
            self.add_submarine(sub);
        }
        self.current_sub = 0;
    }

    /// The docking hulls and the client convex hulls of the locks that
    /// exist when the scene is built (`docking-port.md` §8.1 steps 7 and 9,
    /// §8.2 step 10, §14): the hulls join the light-map fill, the water and
    /// the hull list; the convex hulls (zero-width segments from the
    /// locking port to its partner along the port's edges) cast light
    /// shadows and block the line of sight. `world` gives each sub's loaded
    /// position.
    pub fn add_docking(
        &mut self,
        world: &World,
        hulls: &[abyssal_sim::sim::docking::DockingHullView],
        segments: &[abyssal_sim::sim::docking::DockingOccluderView],
    ) {
        let at = |sub: usize| world.submarines.get(sub).map(|s| s.position);
        for h in hulls {
            let Some(p) = at(h.sub) else { continue };
            let r = h.rect;
            let rect = [p[0] + r.x as f32, p[1] + r.y as f32, r.w as f32, r.h as f32];
            self.hull_ids.push(h.id.unwrap_or(EntityId(u16::MAX)));
            self.subs.hulls.push(h.sub as u32 + 1);
            self.hulls.push(HullView {
                rect,
                // Dry at build time; the frame's water follows the
                // simulation.
                surface: rect[1] - rect[3],
                ambient: [0.0; 4],
            });
        }
        for s in segments {
            let Some(p) = at(s.sub) else { continue };
            let (a, b) = (
                [p[0] + s.a[0], p[1] + s.a[1]],
                [p[0] + s.b[0], p[1] + s.b[1]],
            );
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 1.0 {
                continue;
            }
            self.current_sub = s.sub as u32 + 1;
            // Zero width in the original; 1 px keeps the caster a quad.
            self.add_occluder(
                [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                [len, 1.0],
                (b[1] - a[1]).atan2(b[0] - a[0]),
                None,
            );
            self.current_sub = 0;
        }
    }

    fn add_submarine(&mut self, sub: &Submarine) {
        let by_id: HashMap<EntityId, &MapEntity> = sub.entities.iter().map(|e| (e.id, e)).collect();
        for e in &sub.entities {
            if !e.visible() {
                continue;
            }
            match &e.kind {
                EntityKind::Structure(s) => self.structure(sub, e, s),
                EntityKind::Item(item) => {
                    if item.container.is_none() {
                        self.current_body = self.dynamic.get(&e.id).copied().unwrap_or(0.0);
                        self.current_item = Some(e.id);
                        self.item(sub, e, item, &by_id);
                        self.current_item = None;
                        self.current_body = 0.0;
                    }
                }
                EntityKind::Hull(h) => {
                    let p = sub.position;
                    let rect = [
                        p[0] + e.rect.x as f32,
                        p[1] + e.rect.y as f32,
                        e.rect.w as f32,
                        e.rect.h as f32,
                    ];
                    let surface = p[1] + h.surface(&e.rect);
                    // A dry hull draws no water at all (§6.4).
                    let surface = if h.water <= 0.0 {
                        rect[1] - rect[3]
                    } else {
                        surface
                    };
                    self.hull_ids.push(e.id);
                    self.subs.hulls.push(self.current_sub);
                    self.hulls.push(HullView {
                        rect,
                        surface,
                        ambient: rgba(h.ambient_light),
                    });
                }
                _ => {}
            }
        }
    }

    /// Structure drawing (§3.6) and its shadow casters (`world-rendering.md`
    /// §4.7).
    fn structure(&mut self, sub: &Submarine, e: &MapEntity, s: &Structure) {
        let prefab = &self.prefabs.structures[s.prefab];
        let Some(sprite) = prefab.sprite.clone() else {
            return;
        };
        let background = prefab.background.clone();
        let base = e.sprite_depth.unwrap_or(sprite.depth);
        let d = self.tie_broken(base, Some(&sprite), e.id);
        let p = sub.position;
        let r = e.rect;
        // Integer halves: odd sizes put the picture half a pixel left/up.
        let c = [p[0] + (r.x + r.w / 2) as f32, p[1] + (r.y - r.h / 2) as f32];
        let size = [r.w as f32, r.h as f32];
        let origin = [(r.w / 2) as f32, (r.h / 2) as f32];
        let inst_flip = [
            s.flipped[0] && sprite.can_flip[0],
            s.flipped[1] && sprite.can_flip[1],
        ];
        let effects = [sprite.flip[0] ^ inst_flip[0], sprite.flip[1] ^ inst_flip[1]];
        let one_axis = inst_flip[0] ^ inst_flip[1];
        let rho = s.rotation.to_radians();
        let rotation = if one_axis { -rho } else { rho };
        let k = [s.texture_scale[0] * e.scale, s.texture_scale[1] * e.scale];
        let start = |src: [f32; 2]| {
            [
                positive_mod(-s.texture_offset[0], src[0] * k[0]),
                positive_mod(-s.texture_offset[1], src[1] * k[1]),
            ]
        };
        let color = rgba(s.sprite_color);
        let is_back = d > 0.5;
        let is_wall = prefab.is_wall();
        // Back pass: A for depth ≥ 0.9 or a background sprite, B for
        // depth < 0.9; structures with both are drawn in both (§5.4).
        let mut back_lists = Vec::new();
        if is_back || background.is_some() {
            if base >= 0.9 || background.is_some() {
                back_lists.push(List::BackStructures);
            }
            if base < 0.9 {
                back_lists.push(List::Back);
            }
        }
        for &list in &back_lists {
            if let Some(bg) = &background {
                let bd = self.tie_broken(bg.depth, Some(bg), e.id).max(d + 0.000_001);
                let bg_effects = [bg.flip[0] ^ inst_flip[0], bg.flip[1] ^ inst_flip[1]];
                let bsrc = bg.source_size();
                let bstart = start(bsrc);
                self.tiled(
                    list,
                    bd,
                    bg,
                    c,
                    origin,
                    size,
                    k,
                    bstart,
                    bg_effects,
                    rotation,
                    rgba(bg.color),
                );
                if s.use_drop_shadow {
                    let offset = if s.drop_shadow_offset != [0.0, 0.0] {
                        s.drop_shadow_offset
                    } else {
                        let centre = r.center();
                        let horizontal = prefab.is_horizontal.unwrap_or(r.w as f32 > r.h as f32);
                        if horizontal {
                            [0.0, -centre[1].signum() * 10.0]
                        } else {
                            [-centre[0].signum() * 10.0, 0.0]
                        }
                    };
                    let sd = (d + bg.depth) / 2.0;
                    self.tiled(
                        list,
                        sd,
                        bg,
                        [c[0] + offset[0], c[1] + offset[1]],
                        origin,
                        size,
                        k,
                        bstart,
                        bg_effects,
                        rotation,
                        [0.0, 0.0, 0.0, 127.0 / 255.0],
                    );
                }
            }
            if is_back {
                self.structure_main(
                    list,
                    d,
                    &sprite,
                    c,
                    origin,
                    size,
                    k,
                    start(sprite.source_size()),
                    effects,
                    rotation,
                    color,
                );
                self.structure_decoratives(
                    list,
                    sub,
                    e,
                    s,
                    d,
                    sprite.depth,
                    inst_flip,
                    effects,
                    color,
                );
            }
        }
        if !is_back {
            let list = if is_wall { List::Walls } else { List::Front };
            if is_wall {
                self.current_wall = self.add_wall(sub, e, s, prefab, c, rotation);
            }
            self.structure_main(
                list,
                d,
                &sprite,
                c,
                origin,
                size,
                k,
                start(sprite.source_size()),
                effects,
                rotation,
                color,
            );
            self.structure_decoratives(list, sub, e, s, d, sprite.depth, inst_flip, effects, color);
            self.current_wall = 0.0;
        }
        // Shadows come from the physics body rectangle (§4.7), which for
        // hull plating is often narrower and rotated against the sprite.
        if casts_convex_hull(prefab, s) {
            let (bc, bsize, angle) = abyssal_sim::physics::structure_body_rect(e, s, prefab);
            self.add_occluder([p[0] + bc[0], p[1] + bc[1]], bsize, angle, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn structure_main(
        &mut self,
        list: List,
        d: f32,
        sprite: &SpriteDef,
        c: [f32; 2],
        origin: [f32; 2],
        size: [f32; 2],
        k: [f32; 2],
        start: [f32; 2],
        effects: [bool; 2],
        rotation: f32,
        color: [f32; 4],
    ) {
        self.tiled(
            list, d, sprite, c, origin, size, k, start, effects, rotation, color,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn structure_decoratives(
        &mut self,
        list: List,
        sub: &Submarine,
        e: &MapEntity,
        s: &Structure,
        d: f32,
        prefab_depth: f32,
        inst_flip: [bool; 2],
        effects: [bool; 2],
        color: [f32; 4],
    ) {
        let decoratives = self.prefabs.structures[s.prefab].decoratives.clone();
        let pos = world_center(sub, e);
        let rho = s.rotation.to_radians();
        for i in candidates(&decoratives, e.id.0) {
            let dec = &decoratives[i];
            // Conditions naming item components are false for structures.
            if !dec.conditions.is_empty() {
                continue;
            }
            let Some(sprite) = &dec.sprite else { continue };
            let (offset, rot, scale) = resting(dec, e.id);
            let mut off = [offset[0] * e.scale, offset[1] * e.scale];
            if inst_flip[0] {
                off[0] = -off[0];
            }
            if inst_flip[1] {
                off[1] = -off[1];
            }
            let off = rotate_cw(off, rho);
            let dd = (d + (sprite.depth - prefab_depth)).min(0.999);
            let flip = [effects[0] ^ dec.flip[0], effects[1] ^ dec.flip[1]];
            let col = mul_f(color, rgba(dec.color));
            self.simple(
                list,
                dd,
                sprite,
                [pos[0] + off[0], pos[1] + off[1]],
                [scale * e.scale; 2],
                rho + rot,
                flip,
                col,
            );
        }
    }

    /// Registers a damageable wall and its sections (§8.1); returns its tag
    /// for the wall's sprites.
    fn add_wall(
        &mut self,
        sub: &Submarine,
        e: &MapEntity,
        s: &Structure,
        prefab: &StructurePrefab,
        center: [f32; 2],
        rotation: f32,
    ) -> f32 {
        let geometry = abyssal_sim::sim::walls::WallGeometry::new(
            e.rect, prefab, s.flipped, s.rotation, e.scale,
        );
        let p = sub.position;
        let base = self.wall_sections.len() as u32;
        for r in geometry.split() {
            self.wall_sections.push(if geometry.horizontal {
                [p[0] + r.x as f32, p[0] + (r.x + r.w) as f32]
            } else {
                [p[1] + (r.y - r.h) as f32, p[1] + r.y as f32]
            });
        }
        self.walls.push(WallView {
            center,
            rotation,
            horizontal: if geometry.horizontal { 1.0 } else { 0.0 },
            base,
            count: self.wall_sections.len() as u32 - base,
            pad: [0; 2],
        });
        self.wall_ids.push(e.id);
        self.walls.len() as f32
    }

    /// A convex caster for a rectangle centred at `c`, rotated by `angle`
    /// (counter-clockwise, Y up); split into pieces of at most 1024 units.
    fn add_occluder(&mut self, c: [f32; 2], size: [f32; 2], angle: f32, max_stretch: Option<f32>) {
        let long = size[0].max(size[1]);
        let pieces = (long / 1024.0).ceil().max(1.0) as usize;
        let horizontal = size[0] >= size[1];
        let (cs, sn) = (angle.cos(), angle.sin());
        for i in 0..pieces {
            let (w, h, cx, cy) = if horizontal {
                let w = size[0] / pieces as f32;
                (w, size[1], -size[0] / 2.0 + w * (i as f32 + 0.5), 0.0)
            } else {
                let h = size[1] / pieces as f32;
                (size[0], h, 0.0, size[1] / 2.0 - h * (i as f32 + 0.5))
            };
            let corners = [
                [-w / 2.0, h / 2.0],
                [w / 2.0, h / 2.0],
                [w / 2.0, -h / 2.0],
                [-w / 2.0, -h / 2.0],
            ]
            .map(|[x, y]| {
                let (x, y) = (x + cx, y + cy);
                [c[0] + x * cs - y * sn, c[1] + x * sn + y * cs]
            });
            if self.light_occluders {
                self.subs.occluders.push(self.current_sub);
                self.occluders.push(Occluder { corners });
            }
        }
        // The LOS segment runs along the centre line of the long axis; its
        // ends are merged with neighbouring segments in `finish` (§4.7).
        let (half, thickness) = if horizontal {
            ([size[0] / 2.0, 0.0], size[1])
        } else {
            ([0.0, size[1] / 2.0], size[0])
        };
        let a = [
            c[0] - half[0] * cs + half[1] * sn,
            c[1] - half[0] * sn - half[1] * cs,
        ];
        let b = [
            c[0] + half[0] * cs - half[1] * sn,
            c[1] + half[0] * sn + half[1] * cs,
        ];
        let corners = [
            [-size[0] / 2.0, size[1] / 2.0],
            [size[0] / 2.0, -size[1] / 2.0],
        ]
        .map(|[x, y]| [c[0] + x * cs - y * sn, c[1] + x * sn + y * cs]);
        let min = [
            corners[0][0].min(corners[1][0]).min(a[0]).min(b[0]),
            corners[0][1].min(corners[1][1]).min(a[1]).min(b[1]),
        ];
        let max = [
            corners[0][0].max(corners[1][0]).max(a[0]).max(b[0]),
            corners[0][1].max(corners[1][1]).max(a[1]).max(b[1]),
        ];
        self.los_hulls.push(LosHull {
            a,
            b,
            thickness,
            min,
            max,
            max_stretch,
            sub: self.current_sub,
        });
    }

    fn active_sprite<'p>(
        &self,
        prefab: &'p ItemPrefab,
        item: &Item,
        container: Option<&MapEntity>,
    ) -> Option<(&'p SpriteDef, [f32; 2])> {
        if item.attached
            && let Some(c) = prefab
                .contained_sprites
                .iter()
                .find(|c| c.use_when_attached)
        {
            return Some((&c.sprite, [0.0; 2]));
        }
        if let Some(container) = container
            && let EntityKind::Item(ci) = &container.kind
        {
            let cp = &self.prefabs.items[ci.prefab];
            let id = cp.identifier.to_ascii_lowercase();
            if let Some(c) = prefab.contained_sprites.iter().find(|c| {
                c.allowed_containers.contains(&id)
                    || c.allowed_tags
                        .iter()
                        .any(|t| cp.tags.iter().any(|ct| ct.eq_ignore_ascii_case(t)))
            }) {
                return Some((&c.sprite, [0.0; 2]));
            }
        }
        if item.condition < 100.0
            && let Some(b) = prefab
                .broken
                .iter()
                .find(|b| !b.fade_in && b.max_condition >= item.condition)
        {
            return Some((&b.sprite, b.offset));
        }
        prefab.sprite.as_ref().map(|s| (s, [0.0; 2]))
    }

    /// Item drawing (§4.6) with its components (§4.8).
    fn item(
        &mut self,
        sub: &Submarine,
        e: &MapEntity,
        item: &Item,
        by_id: &HashMap<EntityId, &MapEntity>,
    ) {
        let prefab = &self.prefabs.items[item.prefab];
        let Some((sprite, broken_offset)) = self.active_sprite(prefab, item, None) else {
            return;
        };
        let sprite = sprite.clone();
        let base = e.sprite_depth.unwrap_or(sprite.depth);
        let d = self.tie_broken(base, Some(&sprite), e.id);
        let list = if d > 0.5 { List::Back } else { List::Front };
        let color = rgba(item.sprite_color);
        let pos = world_center(sub, e);
        let rho = item.rotation.to_radians();
        let inst_flip = [
            item.flipped[0] && sprite.can_flip[0],
            item.flipped[1] && sprite.can_flip[1],
        ];
        let is_wire = prefab.wire.is_some() && (!item.wire_nodes.is_empty() || item.wire_links > 0);
        // Items drawn per frame keep only their other components here.
        if !is_wire && !self.item_views.contains(&e.id) {
            if prefab.resize[0] || prefab.resize[1] {
                let p = sub.position;
                let tl = [p[0] + e.rect.x as f32, p[1] + e.rect.y as f32];
                self.tiled(
                    list,
                    d,
                    &sprite,
                    tl,
                    [0.0; 2],
                    [e.rect.w as f32, e.rect.h as f32],
                    [e.scale; 2],
                    [0.0; 2],
                    inst_flip,
                    0.0,
                    color,
                );
            } else {
                let p = [
                    pos[0] + broken_offset[0] * e.scale,
                    pos[1] + broken_offset[1] * e.scale,
                ];
                self.simple(list, d, &sprite, p, [e.scale; 2], rho, inst_flip, color);
            }
            self.item_decoratives(
                list,
                e,
                item,
                prefab,
                pos,
                d,
                sprite.depth,
                inst_flip,
                color,
            );
        }
        self.components(sub, e, item, list, d, pos, inst_flip, color, by_id);
    }

    #[allow(clippy::too_many_arguments)]
    fn item_decoratives(
        &mut self,
        list: List,
        e: &MapEntity,
        item: &Item,
        prefab: &ItemPrefab,
        pos: [f32; 2],
        d: f32,
        active_depth: f32,
        inst_flip: [bool; 2],
        color: [f32; 4],
    ) {
        let decoratives = prefab.decoratives.clone();
        let rho = item.rotation.to_radians();
        for i in candidates(&decoratives, e.id.0) {
            let dec = &decoratives[i];
            if !dec
                .conditions
                .iter()
                .all(|c| condition_holds(c, item, self.prefabs))
            {
                continue;
            }
            let Some(sprite) = &dec.sprite else { continue };
            let (offset, rot, scale) = resting(dec, e.id);
            let mut off = [offset[0] * e.scale, offset[1] * e.scale];
            if inst_flip[0] {
                off[0] = -off[0];
            }
            if inst_flip[1] {
                off[1] = -off[1];
            }
            let off = rotate_cw(off, rho);
            let flip = [inst_flip[0] ^ dec.flip[0], inst_flip[1] ^ dec.flip[1]];
            let dd = d + (sprite.depth - active_depth);
            self.simple(
                list,
                dd,
                sprite,
                [pos[0] + off[0], pos[1] + off[1]],
                [scale * e.scale; 2],
                rho + rot,
                flip,
                mul_f(color, rgba(dec.color)),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn components(
        &mut self,
        sub: &Submarine,
        e: &MapEntity,
        item: &Item,
        list: List,
        d: f32,
        pos: [f32; 2],
        inst_flip: [bool; 2],
        color: [f32; 4],
        by_id: &HashMap<EntityId, &MapEntity>,
    ) {
        let prefab = &self.prefabs.items[item.prefab];
        let p = sub.position;
        let rho = item.rotation.to_radians();
        // Wire sections (§4.8).
        // Wires drawn per frame (`view/items/wires.rs`) are left out.
        if let Some(wire) = prefab.wire.clone()
            && item.wire_nodes.len() >= 2
            && !self.item_views.contains(&e.id)
        {
            let sprite = wire.sprite.clone().or_else(|| self.default_wire_sprite());
            if let Some(sprite) = sprite
                && let Some(src) = self.source(&sprite)
                && let Some(path) = sprite.texture.clone()
            {
                let texture = self.texture(&path);
                let depth = if wire.use_sprite_depth {
                    e.sprite_depth.unwrap_or(sprite.depth)
                } else {
                    sprite.depth
                } + f32::from(e.id.0 % 100) * 0.000_001;
                let thickness = wire.width * src[3];
                for pair in item.wire_nodes.windows(2) {
                    let a = [p[0] + pair[0][0], p[1] + pair[0][1]];
                    let b = [p[0] + pair[1][0], p[1] + pair[1][1]];
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let length = (dx * dx + dy * dy).sqrt();
                    if length < 0.01 {
                        continue;
                    }
                    self.push(
                        list,
                        depth,
                        texture,
                        WorldSprite {
                            pivot: a,
                            offset: [0.0, -thickness / 2.0],
                            size: [length, thickness],
                            rotation: (-dy).atan2(dx),
                            light: 0.0,
                            body: 0.0,
                            pad: [0.0; 3],
                            src,
                            color,
                        },
                    );
                }
            }
        }
        // Door leaf: always drawn; the simulation's open amount cuts it per
        // frame through the door's body transform (`set_doors`).
        // Without a tag an open door shows no leaf (static picture).
        let animated = self.door_tags.contains_key(&e.id);
        if let Some(door) = prefab.door.clone()
            && (animated || !item.door_open)
            && let Some(leaf) = &door.sprite
        {
            {
                let saved = self.current_body;
                if let Some(&tag) = self.door_tags.get(&e.id) {
                    self.current_body = tag;
                }
                let r = e.rect;
                let at = if door.horizontal {
                    [p[0] + r.x as f32, p[1] + r.y as f32 - r.h as f32 / 2.0]
                } else {
                    [p[0] + r.x as f32 + r.w as f32 / 2.0, p[1] + r.y as f32]
                };
                let ratio = (item.condition / 100.0).clamp(0.0, 1.0);
                let leaf_color = [color[0] * ratio, color[1] * ratio, color[2] * ratio, 1.0];
                self.simple(
                    list,
                    leaf.depth,
                    leaf,
                    at,
                    [e.scale; 2],
                    0.0,
                    inst_flip,
                    leaf_color,
                );
                self.current_body = saved;
            }
        }
        // Doors cast light shadows from their closed part, updated by the
        // renderer as they move; their LOS segment is still static (closed
        // at load only).
        if let Some(door) = &prefab.door {
            let r = e.rect;
            // Every door gets a LOS segment (merged as if closed, §4.7); the
            // renderer cuts it to the closed part each frame.
            let los = u32::try_from(self.los_hulls.len()).ok();
            self.light_occluders = false;
            self.add_occluder(
                [
                    p[0] + r.x as f32 + r.w as f32 / 2.0,
                    p[1] + r.y as f32 - r.h as f32 / 2.0,
                ],
                [r.w as f32, r.h as f32],
                0.0,
                // Doors merge their LOS segments within 35 units (§4.7).
                Some(35.0),
            );
            self.light_occluders = true;
            self.door_ids.push(e.id);
            self.subs.door_shadows.push(self.current_sub);
            self.door_shadows.push(DoorShadow {
                rect: [p[0] + r.x as f32, p[1] + r.y as f32, r.w as f32, r.h as f32],
                horizontal: door.horizontal,
                open: if item.door_open { 1.0 } else { 0.0 },
                los,
                leaf: door
                    .sprite
                    .as_ref()
                    .map(|s| s.source_size()[usize::from(!door.horizontal)] * e.scale)
                    .unwrap_or(if door.horizontal {
                        r.w as f32
                    } else {
                        r.h as f32
                    }),
                // `window` is x, y, w, h in unscaled leaf pixels from the
                // leaf's top-left, y negative downwards (doors.md §2.1).
                window: door.window.filter(|w| w[2] > 0.0 && w[3] > 0.0).map(|w| {
                    if door.horizontal {
                        [w[0] * e.scale, (w[0] + w[2]) * e.scale]
                    } else {
                        [-w[1] * e.scale, (-w[1] + w[3]) * e.scale]
                    }
                }),
            });
        }
        // Ladder background.
        if let Some(bg) = prefab.ladder.clone()
            && let Some(src) = self.source(&bg)
        {
            let r = e.rect;
            let tl = [
                pos[0] - (r.w / 2) as f32 * e.scale - bg.origin[0] * src[2] * e.scale,
                p[1] + r.y as f32 + bg.origin[1] * src[3] * e.scale,
            ];
            self.tiled(
                list,
                d + 0.05,
                &bg,
                tl,
                [0.0; 2],
                [src[2] * e.scale, r.h as f32],
                [e.scale; 2],
                [0.0; 2],
                [false; 2],
                0.0,
                color,
            );
        }
        // Turret barrel and rail at the middle of the rotation limits
        // (turrets drawn per frame turn them with the simulation instead).
        if let Some(turret) = prefab.turret.clone()
            && !self.item_views.contains(&e.id)
        {
            let limits = item.rotation_limits.unwrap_or(turret.rotation_limits);
            let barrel_rot = ((limits[0] + limits[1]) / 2.0).to_radians();
            let r = e.rect;
            let local = [
                turret.barrel_pos[0] * e.scale,
                turret.barrel_pos[1] * e.scale,
            ];
            let tl = [p[0] + r.x as f32, p[1] + r.y as f32];
            let raw = [tl[0] + local[0], tl[1] - local[1]];
            let centre = world_center(sub, e);
            let rel = rotate_cw([raw[0] - centre[0], raw[1] - centre[1]], rho);
            let at = [centre[0] + rel[0], centre[1] + rel[1]];
            let item_depth = e
                .sprite_depth
                .unwrap_or(prefab.sprite.as_ref().map_or(0.5, |s| s.depth));
            let main_depth = prefab.sprite.as_ref().map_or(0.5, |s| s.depth);
            for part in [&turret.rail, &turret.barrel].into_iter().flatten() {
                let pd = item_depth + (part.depth - main_depth);
                self.simple(
                    list,
                    pd,
                    part,
                    at,
                    [e.scale; 2],
                    barrel_rot + PI / 2.0,
                    [false; 2],
                    color,
                );
            }
        }
        // Lights: the light map source and the light sprite.
        for state in &item.lights {
            let Some(def) = prefab.lights.get(state.light).cloned() else {
                continue;
            };
            // Turret searchlights turn with the barrel: drawn per frame
            // (`view/turrets.rs`).
            if def.parent.is_some() && def.parent == prefab.turret.as_ref().map(|t| t.component) {
                continue;
            }
            // Lights of items drawn per frame follow the item and are
            // drawn per frame too (`light-component.md` §7, §9.1).
            if self.item_views.contains(&e.id) {
                continue;
            }
            // Switched-off lights stay in the scene: the simulation may
            // switch them on (`light-component.md` §4); the frame's power
            // brightness hides them while off.
            if state.color[3] == 0 || state.range < 1.0 {
                continue;
            }
            let mut off = [def.offset[0] * e.scale, def.offset[1] * e.scale];
            if inst_flip[0] {
                off[0] = -off[0];
            }
            if inst_flip[1] {
                off[1] = -off[1];
            }
            let off = rotate_cw(off, rho);
            let at = [pos[0] + off[0], pos[1] + off[1]];
            let texture = match def.texture.as_ref().and_then(|t| t.texture.clone()) {
                Some(path) => Some(self.texture(&path)),
                None => self.default_light_texture(),
            };
            let light_index = self.lights.len();
            if let Some(texture) = texture {
                self.subs.lights.push(self.current_sub);
                self.light_items.push(SceneLightItem {
                    item: e.id,
                    component: def.component,
                    is_on: state.is_on,
                });
                self.lights.push(WorldLight {
                    position: at,
                    range: state.range,
                    color: rgba(state.color),
                    texture,
                    cast_shadows: state.cast_shadows && !state.draw_behind_subs,
                    behind_subs: state.draw_behind_subs,
                    anim: LightAnim {
                        flicker: def.flicker,
                        flicker_speed: def.flicker_speed,
                        pulse_frequency: def.pulse_frequency,
                        pulse_amount: def.pulse_amount,
                        blink_frequency: def.blink_frequency,
                    },
                    origin: WorldLight::CENTRED,
                    rotation: 0.0,
                });
            }
            let has_light = self.lights.len() > light_index;
            if let Some(ls) = &def.sprite {
                let mut c = rgba(state.color);
                if let Some(a) = def.sprite_alpha {
                    c[3] = a;
                }
                let scale = [e.scale * def.sprite_scale; 2];
                // Light sprites follow the light's brightness: the scene
                // sprite in all channels, the light-map sprite in alpha.
                let tag = (light_index + 1) as f32;
                if def.alpha_blend {
                    let before = self.lists[slot(list)].len();
                    self.simple(list, d - 0.0001, ls, at, scale, 0.0, inst_flip, c);
                    if has_light {
                        self.tag_from(list, before, tag);
                    }
                }
                let before = self.lists[slot(List::LightSprites)].len();
                self.simple(List::LightSprites, d, ls, at, scale, 0.0, inst_flip, c);
                if has_light {
                    self.tag_from(List::LightSprites, before, -tag);
                }
            }
        }
        // Contained items (§4.8 ItemContainer).
        if let Some(container) = prefab.container.clone()
            && !container.hide_items
            && !self.item_views.contains(&e.id)
        {
            let r = e.rect;
            let main_depth = prefab.sprite.as_ref().map_or(0.5, |s| s.depth);
            let mut slot_index = 0usize;
            for (slot, stack) in item.contained.iter().enumerate() {
                for id in stack {
                    let Some(ce) = by_id.get(id) else { continue };
                    let EntityKind::Item(ci) = &ce.kind else {
                        continue;
                    };
                    let i = if container.use_inventory_placement {
                        slot
                    } else {
                        slot_index
                    };
                    slot_index += 1;
                    let cp = &self.prefabs.items[ci.prefab];
                    let hidden = container.containables.iter().any(|c| {
                        c.hide
                            && c.items.iter().any(|t| {
                                cp.identifier.eq_ignore_ascii_case(t)
                                    || cp.tags.iter().any(|g| g.eq_ignore_ascii_case(t))
                            })
                    });
                    if hidden {
                        continue;
                    }
                    let interval = container.item_interval;
                    let step = if interval[0] != 0.0 && interval[1] != 0.0 {
                        let per_row = container.items_per_row.max(1) as usize;
                        [
                            (i % per_row) as f32 * interval[0],
                            (i / per_row) as f32 * interval[1],
                        ]
                    } else {
                        [i as f32 * interval[0], i as f32 * interval[1]]
                    };
                    let mut local = [
                        (container.item_pos[0] + step[0]) * e.scale,
                        (container.item_pos[1] + step[1]) * e.scale,
                    ];
                    if inst_flip[0] {
                        local[0] = r.w as f32 - local[0];
                    }
                    if inst_flip[1] {
                        local[1] = -(r.h as f32) - local[1];
                    }
                    let raw = [p[0] + r.x as f32 + local[0], p[1] + r.y as f32 + local[1]];
                    let rel = rotate_cw([raw[0] - pos[0], raw[1] - pos[1]], rho);
                    let at = [pos[0] + rel[0], pos[1] + rel[1]];
                    let Some((csprite, _)) = self.active_sprite(cp, ci, Some(e)) else {
                        continue;
                    };
                    let csprite = csprite.clone();
                    let csd = container
                        .contained_sprite_depths
                        .get(i)
                        .copied()
                        .or((container.contained_sprite_depth >= 0.0)
                            .then_some(container.contained_sprite_depth))
                        .unwrap_or(csprite.depth);
                    let cd = d + (csd - main_depth) / 10_000.0;
                    let cflip = [
                        inst_flip[0] && csprite.can_flip[0],
                        inst_flip[1] && csprite.can_flip[1],
                    ];
                    // §4.8: a contained item with a body is drawn at minus its
                    // body rotation, which the container sets to `itemrotation`
                    // (counter-clockwise); body-less items draw unrotated. The
                    // container's own rotation is added (UNVERIFIED: vanilla
                    // racks are never rotated).
                    let crot = if cp.body.is_some() {
                        rho - container.item_rotation.to_radians()
                    } else {
                        0.0
                    };
                    self.simple(
                        list,
                        cd,
                        &csprite,
                        at,
                        [ce.scale; 2],
                        crot,
                        cflip,
                        rgba(ci.sprite_color),
                    );
                }
            }
        }
    }

    /// The default point light texture (loaded on first use), for lights
    /// added per frame such as fires (`fire.md` §14.1).
    pub fn default_light_texture(&mut self) -> Option<u32> {
        if self.default_light.is_none() {
            self.default_light = self.install_texture(DEFAULT_LIGHT_TEXTURE);
        }
        self.default_light
    }

    /// An install texture drawn whole by per-frame sprites (light-map
    /// glows): its index and size in texels.
    pub fn whole_texture(&mut self, raw: &str) -> Option<(u32, [f32; 2])> {
        let index = self.install_texture(raw)?;
        let path = self.textures.get(index as usize)?.clone();
        let (w, h) = image::image_dimensions(path.as_ref()).ok()?;
        Some((index, [w as f32, h as f32]))
    }

    /// The original's built-in wire sprite (§4.8).
    fn default_wire_sprite(&self) -> Option<SpriteDef> {
        let path = (self.resolve_install)("Content/Items/Electricity/signalcomp.png")?;
        Some(SpriteDef {
            texture_raw: String::new(),
            texture: Some(Arc::from(path.as_path())),
            source: [970.0, 47.0, 14.0, 16.0],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth: 0.855,
            can_flip: [true; 2],
            flip: [false; 2],
            color: [255; 4],
        })
    }

    /// Game ids of the scene's hulls, in [`WorldScene::hulls`] order.
    pub fn hull_ids(&self) -> &[EntityId] {
        &self.hull_ids
    }

    /// Finishes the scene: sorts every list back to front (stable).
    pub fn finish(mut self, generation: u64) -> WorldScene {
        let bump = self.install_texture(WATER_BUMP);
        let wall_stencil = self.install_texture(WALL_STENCIL);
        let penumbra = self.install_texture(PENUMBRA);
        let mut lists: [Vec<SceneSprite>; 5] = Default::default();
        for (slot, parts) in self.lists.iter_mut().enumerate() {
            // Larger depth first; ties keep insertion order (ADR 0010).
            parts.sort_by(|a, b| b.depth.total_cmp(&a.depth));
            lists[slot] = parts.iter().map(|p| p.sprite).collect();
        }
        // Characters interleave with this batch by depth (ADR 0015).
        let back_depths = self.lists[slot(List::Back)]
            .iter()
            .map(|p| p.depth)
            .collect();
        let front_depths = self.lists[slot(List::Front)]
            .iter()
            .map(|p| p.depth)
            .collect();
        let [back_structures, back, walls, front, light_sprites] = lists;
        WorldScene {
            generation,
            textures: self.textures,
            lists: SceneLists {
                back_structures,
                back,
                walls,
                front,
                light_sprites,
                back_depths,
                front_depths,
            },
            lights: self.lights,
            occluders: self.occluders,
            door_shadows: self.door_shadows,
            walls: self.walls,
            wall_sections: self.wall_sections,
            wall_stencil,
            subs: SubTags {
                los_segments: self.los_hulls.iter().map(|h| h.sub).collect(),
                ..self.subs
            },
            los_segments: merge_los_segments(&self.los_hulls),
            hulls: self.hulls,
            bump_texture: bump,
            penumbra_texture: penumbra,
            // Default biome colours (ADR 0010, `world-rendering.md` §3.5).
            ambient: rgba([27, 30, 36, 255]),
            background: rgba([20, 40, 50, 255]),
        }
    }
}

/// Brightness of an animated light at time `t` seconds (§4.2 of
/// `world-rendering.md`). The flicker noise is Perlin noise at (u, u/2)
/// (UNVERIFIED which noise function the original uses).
pub fn light_brightness(anim: &LightAnim, t: f32) -> f32 {
    let t = t % 100_000.0;
    if anim.blink_frequency > 0.0 && (t * anim.blink_frequency).fract() > 0.5 {
        return 0.0;
    }
    let mut b = 1.0;
    if anim.pulse_frequency > 0.0 && anim.pulse_amount > 0.0 {
        let phase = (t * anim.pulse_frequency).fract();
        b *= 1.0 - anim.pulse_amount * ((2.0 * PI * phase).sin() + 1.0) / 2.0;
    }
    if anim.flicker > 0.0 {
        let u = f64::from((t * anim.flicker_speed) % 255.0);
        b *= 1.0 - anim.flicker * abyssal_core::perlin::noise01(u, u / 2.0, 0.0) as f32;
    }
    b
}

fn mul_f(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

fn positive_mod(a: f32, m: f32) -> f32 {
    if m <= 0.0 {
        return 0.0;
    }
    ((a % m) + m) % m
}

/// Rotates a Y-up vector clockwise on screen by `angle` radians.
fn rotate_cw(v: [f32; 2], angle: f32) -> [f32; 2] {
    if angle.abs() < 1e-6 {
        return v;
    }
    let (s, c) = angle.sin_cos();
    [v[0] * c + v[1] * s, -v[0] * s + v[1] * c]
}

fn world_center(sub: &Submarine, e: &MapEntity) -> [f32; 2] {
    let c = e.rect.center();
    [sub.position[0] + c[0], sub.position[1] + c[1]]
}

/// Resting offset, rotation (radians) and scale of a decorative sprite
/// (§4.7), with deterministic "random" factors from the entity id.
fn resting(dec: &DecorativeSprite, id: EntityId) -> ([f32; 2], f32, f32) {
    let r = |salt| unit_hash(id.0, salt) * 2.0 - 1.0;
    let mut offset = match dec.offset_anim {
        _ if dec.offset_anim_speed == 0.0 => dec.offset,
        AnimKind::None => dec.offset,
        AnimKind::Sine => [0.0; 2],
        AnimKind::Circle => [dec.offset[0], 0.0],
        AnimKind::Noise => [
            dec.offset[0] * (unit_hash(id.0, 1) - 0.5),
            dec.offset[1] * (unit_hash(id.0, 2) - 0.5),
        ],
    };
    offset[0] += dec.random_offset[0] * r(3);
    offset[1] += dec.random_offset[1] * r(4);
    let lerp = |range: [f32; 2], t: f32| range[0] + (range[1] - range[0]) * t;
    let mut rotation = match dec.rotation_anim {
        AnimKind::Sine => 0.0,
        AnimKind::Noise => dec.rotation * (unit_hash(id.0, 5) - 0.5),
        _ => dec.rotation,
    };
    rotation += lerp(dec.random_rotation, unit_hash(id.0, 6));
    let scale = if dec.random_scale != [0.0, 0.0] {
        lerp(dec.random_scale, unit_hash(id.0, 7))
    } else {
        dec.scale
    };
    (offset, rotation.to_radians(), scale)
}

/// Evaluates a property condition with the item's loaded state. Unknown
/// properties are false (they need the simulation).
fn condition_holds(c: &Condition, item: &Item, prefabs: &MapPrefabs) -> bool {
    let value = c.value.trim();
    let (op, operand) = match value.split_once(' ') {
        Some((op, rest))
            if matches!(
                op.to_ascii_lowercase().as_str(),
                "gt" | "lt" | "gte" | "lte" | "eq" | "neq" | "ge" | "le"
            ) =>
        {
            (op.to_ascii_lowercase(), rest.trim())
        }
        _ => ("eq".to_owned(), value),
    };
    let number = |actual: f32| {
        let Ok(want) = operand.parse::<f32>() else {
            return false;
        };
        match op.as_str() {
            "gt" => actual > want,
            "lt" => actual < want,
            "gte" | "ge" => actual >= want,
            "lte" | "le" => actual <= want,
            "neq" => (actual - want).abs() > f32::EPSILON,
            _ => (actual - want).abs() <= f32::EPSILON,
        }
    };
    let boolean = |actual: bool| {
        let want = operand.eq_ignore_ascii_case("true");
        if op == "neq" {
            actual != want
        } else {
            actual == want
        }
    };
    match c.property.as_str() {
        "ison" => boolean(item.lights.iter().any(|l| l.is_on)),
        "isopen" => boolean(item.door_open),
        "condition" | "conditionpercentage" => number(item.condition),
        "isbroken" => boolean(item.condition <= 0.0),
        "hasitems" | "containsitems" => boolean(item.contained.iter().any(|s| !s.is_empty())),
        _ => {
            let _ = prefabs;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_segments_meet_at_corners() {
        // A horizontal wall ending at a vertical wall's centre line.
        let wall = |a: [f32; 2], b: [f32; 2], t: f32| LosHull {
            a,
            b,
            thickness: t,
            min: [a[0].min(b[0]) - t / 2.0, a[1].min(b[1]) - t / 2.0],
            max: [a[0].max(b[0]) + t / 2.0, a[1].max(b[1]) + t / 2.0],
            max_stretch: None,
            sub: 1,
        };
        let horizontal = wall([0.0, 0.0], [90.0, 0.0], 20.0);
        let vertical = wall([100.0, -50.0], [100.0, 50.0], 20.0);
        let merged = merge_los_segments(&[horizontal, vertical]);
        assert_eq!(merged[0][2], 100.0);
        assert_eq!(merged[0][3], 0.0);
        // Far walls stay as they are.
        let far = wall([500.0, -50.0], [500.0, 50.0], 20.0);
        let merged = merge_los_segments(&[horizontal, far]);
        assert_eq!(merged[0], [0.0, 0.0, 90.0, 0.0]);
        // A wall of another submarine is no neighbour (§4.7).
        let other = LosHull { sub: 2, ..vertical };
        let merged = merge_los_segments(&[horizontal, other]);
        assert_eq!(merged[0], [0.0, 0.0, 90.0, 0.0]);
    }

    /// Only structures with a wall body cast light shadows and block sight
    /// (`world-rendering.md` §4.7). A body-less decoration with
    /// `castshadow="true"` (like the separatist sub parts the Mule uses as
    /// background) used to get a sprite-sized occluder that drew a
    /// full-height black band across the room in front of it.
    #[test]
    fn only_wall_bodies_cast_shadows() {
        use abyssal_content::prefabs::{PrefabFile, PrefabKind};
        let none = |_: &str| -> Option<PathBuf> { None };
        let doc = abyssal_xml::Document::parse(
            r#"<prefabs>
  <wall identifier="wall" body="true" resizehorizontal="true" castshadow="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <deco identifier="deco" castshadow="true"><Sprite texture="w.png" sourcerect="0,0,16,16" depth="0.99"/></deco>
  <stairs identifier="stairs" stairdirection="Right" castshadow="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></stairs>
</prefabs>"#,
        )
        .expect("prefabs");
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        }]);
        let sub = abyssal_xml::Document::parse(
            r#"<Submarine name="Shadows" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,256,800,256"/>
  <Structure ID="2" name="" identifier="wall" rect="-400,0,800,32"/>
  <Structure ID="3" name="" identifier="deco" rect="-136,331,272,662"/>
  <Structure ID="4" name="" identifier="stairs" rect="100,200,128,160"/>
  <Structure ID="5" name="" identifier="wall" rect="-400,288,800,32" DisableCollision="true"/>
</Submarine>"#,
        )
        .expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&sub.root, &prefabs, [0.0; 2])
            .expect("loads");
        let resolve = |_: &str| -> Option<PathBuf> { None };
        let mut builder = SceneBuilder::new(&prefabs, &resolve);
        builder.add_world(&world);
        let scene = builder.finish(1);
        // The floor alone: one light occluder and one LOS segment, both
        // below the hull's interior.
        assert_eq!(scene.occluders.len(), 1, "{:?}", scene.occluders);
        assert_eq!(scene.los_segments.len(), 1, "{:?}", scene.los_segments);
        let hull = scene.hulls[0].rect;
        let inside = |p: [f32; 2]| {
            p[0] > hull[0] && p[0] < hull[0] + hull[2] && p[1] < hull[1] && p[1] > hull[1] - hull[3]
        };
        assert!(
            scene.occluders[0].corners.iter().all(|&c| !inside(c)),
            "{:?} inside {hull:?}",
            scene.occluders[0]
        );
    }

    #[test]
    fn brightness_animation() {
        let steady = LightAnim::default();
        assert_eq!(light_brightness(&steady, 3.0), 1.0);
        let blink = LightAnim {
            blink_frequency: 1.0,
            ..steady
        };
        assert_eq!(light_brightness(&blink, 0.25), 1.0);
        assert_eq!(light_brightness(&blink, 0.75), 0.0);
        let pulse = LightAnim {
            pulse_frequency: 1.0,
            pulse_amount: 1.0,
            ..steady
        };
        // sin(π/2) = 1 → 1 − (1 + 1)/2 = 0 at a quarter period.
        assert!(light_brightness(&pulse, 0.25).abs() < 1e-5);
        assert!((light_brightness(&pulse, 0.75) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn rotation_and_hash() {
        let v = rotate_cw([1.0, 0.0], PI / 2.0);
        assert!((v[0]).abs() < 1e-6 && (v[1] + 1.0).abs() < 1e-6);
        assert_eq!(unit_hash(5, 1), unit_hash(5, 1));
        assert!((0.0..=1.0).contains(&unit_hash(123, 9)));
        assert_eq!(positive_mod(-5.0, 16.0), 11.0);
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

    fn sub_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                sub_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "sub") {
                out.push(path);
            }
        }
    }

    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn every_install_sub_builds_a_scene() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
        let mut shipped: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| {
                matches!(
                    p.origin,
                    abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
                )
            })
            .cloned()
            .collect();
        shipped.sort_by_key(|p| !p.is_core);
        let resolver = CaseInsensitiveResolver::new();
        let reports = abyssal_content::load_package_files(
            &shipped,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let prefabs = abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let root = install.root.clone();
        let resolve = move |raw: &str| {
            CaseInsensitiveResolver::new()
                .resolve(&root.join(raw))
                .map(|r| r.path)
        };
        let mut files = Vec::new();
        sub_files(&install.root, &mut files);
        let mut empty = Vec::new();
        for path in &files {
            let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
            let mut world = World::new();
            world
                .load_submarine(&doc.root, &prefabs, [0.0; 2])
                .expect("loads");
            let mut builder = SceneBuilder::new(&prefabs, &resolve);
            builder.add_world(&world);
            let scene = builder.finish(1);
            let sprites =
                scene.lists.back.len() + scene.lists.front.len() + scene.lists.walls.len();
            if sprites == 0 || scene.textures.iter().any(|t| !t.exists()) {
                empty.push(path.display().to_string());
            }
        }
        assert!(empty.is_empty(), "{empty:#?}");
    }

    /// No light occluder of a vanilla sub reaches into one of its hulls (`world-rendering.md` §4.7: only wall bodies cast shadows).
    /// The Mule's body-less `piratesub10` background parts used to, which
    /// drew a black band across its middle deck.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn no_shadow_caster_fills_a_room() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
        let mut shipped: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
            .cloned()
            .collect();
        shipped.sort_by_key(|p| !p.is_core);
        let resolver = CaseInsensitiveResolver::new();
        let reports = abyssal_content::load_package_files(
            &shipped,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let prefabs = abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let root = install.root.clone();
        let resolve = move |raw: &str| {
            CaseInsensitiveResolver::new()
                .resolve(&root.join(raw))
                .map(|r| r.path)
        };
        let mut files = Vec::new();
        sub_files(&install.root.join("Content/Submarines"), &mut files);
        assert!(
            files.iter().any(|f| f.ends_with("Mule.sub")),
            "the Mule is checked"
        );
        let mut bad = Vec::new();
        for path in &files {
            let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
            let mut world = World::new();
            world
                .load_submarine(&doc.root, &prefabs, [0.0; 2])
                .expect("loads");
            let mut builder = SceneBuilder::new(&prefabs, &resolve);
            builder.add_world(&world);
            let scene = builder.finish(1);
            // Walls lie on hull edges (a tall hull may hold whole decks, so
            // only its middle line is checked): nothing that casts a shadow
            // crosses the middle of a room, 80 units clear of its sides.
            for h in &scene.hulls {
                let [x, top, w, ht] = h.rect;
                let y = top - ht / 2.0;
                let points: Vec<[f32; 2]> = (0..)
                    .map(|i| x + 80.0 + 8.0 * i as f32)
                    .take_while(|&px| px <= x + w - 80.0)
                    .map(|px| [px, y])
                    .collect();
                for o in &scene.occluders {
                    if points.iter().any(|&p| contains(&o.corners, p)) {
                        bad.push(format!("{}: hull {:?}: {o:?}", path.display(), h.rect));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Is `p` inside the convex quad `q`?
    fn contains(q: &[[f32; 2]; 4], p: [f32; 2]) -> bool {
        let side = |a: [f32; 2], b: [f32; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        let s: Vec<f32> = (0..4).map(|i| side(q[i], q[(i + 1) % 4])).collect();
        s.iter().all(|&v| v > 0.0) || s.iter().all(|&v| v < 0.0)
    }
}
