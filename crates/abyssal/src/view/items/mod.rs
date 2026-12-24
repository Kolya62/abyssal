// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items drawn from per-frame state: every item whose picture can change
//! (it can be picked up or moved, breaks, animates, switches decorative
//! sprites, shows contents or a charge) is left out of the static scene and
//! drawn here each frame from the simulation, with per-item decorative
//! sprite states advanced once per tick; plus the highlight map of the
//! focused item.
//!
//! Rules: `docs/specs/item-sprites.md` (§3–§7 states and drawing, §17
//! highlight map), `docs/specs/map-entity-prefabs.md` §4.5–§4.8,
//! `docs/specs/machine-interfaces.md` §9.5, `docs/specs/inventory.md` and
//! `docs/specs/item-containers.md` (where items are). Held and worn items
//! are drawn by the character pass (`character-rendering.md` §4.4).

pub mod anim;
pub mod area;
pub mod doors;
pub mod draw;
pub mod highlight;
pub mod lights;
pub mod plants;
pub mod ropes;
pub mod turret;
pub mod wires;

use abyssal_core::collections::{HashMap, HashSet};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, SpriteDef};
use abyssal_render::world::characters::{CharacterSprite, SpriteMode};
use abyssal_render::world::{
    BodyTransform, CharacterFrame, HighlightFrame, SceneSprite, WHITE_TEXTURE, WorldSprite,
};
use abyssal_sim::sim::DoorSnapshot;
use abyssal_sim::sim::components::NO_SUB;
use abyssal_sim::sim::inventory::InventorySnapshot;
use abyssal_sim::sim::item_view::{ItemDrawState, ItemPlace};
use abyssal_sim::{EntityId, EntityKind, Simulation, World};

use self::anim::{BlinkTimers, DecoState, UpdateInputs};
use self::draw::{Active, DrawCtx, Indicator, Part, Pose, Tex};

/// The scanline texture of the highlight map (`item-sprites.md` §17.3).
pub const HIGHLIGHT_RASTER: &str = "Content/UI/HighlightRaster.png";

/// Matches original behaviour: entity culling margin and move threshold
/// (px) and rebuild interval (s) (`item-sprites.md` §7).
const CULL_MARGIN: f32 = 50.0;
const CULL_INTERVAL: f32 = 0.25;

/// Whether an item prefab's picture can change at runtime, so it is drawn
/// per frame instead of baked into the static scene. Wires, doors and
/// resizable (tiled) items stay static.
pub fn is_dynamic(prefab: &ItemPrefab) -> bool {
    if prefab.wire.is_some() || prefab.door.is_some() || prefab.resize[0] || prefab.resize[1] {
        return false;
    }
    let animated = prefab.decoratives.iter().any(|d| {
        !d.active_conditionals.is_empty()
            || !d.animation_conditionals.is_empty()
            || d.rotation_speed != 0.0
            || d.offset_anim_speed > 0.0
            || d.scale_anim_speed > 0.0
            || d.blink_frequency > 0.0
    });
    !prefab.inventory.pickables.is_empty()
        || prefab.has_body
        || animated
        || !prefab.broken.is_empty()
        || !prefab.contained_sprites.is_empty()
        || prefab.container.as_ref().is_some_and(|c| !c.hide_items)
        || Indicator::of(prefab).is_some()
        || prefab.turret.is_some()
        || prefab.planter.is_some()
}

/// Colour and depth override of an item as loaded from the `.sub`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Loaded {
    color: [u8; 4],
    depth: Option<f32>,
}

/// What the items add to a frame.
#[derive(Debug, Default)]
pub struct ItemFrame {
    /// Below water (joins the characters' sorted batch).
    pub back: Vec<CharacterSprite>,
    /// Over water.
    pub front: Vec<CharacterSprite>,
    /// The highlight map.
    pub highlight: Option<HighlightFrame>,
}

impl ItemFrame {
    /// Adds the items to a character frame: below-water sprites merge
    /// into its sorted batch (stable, back to front).
    pub fn merge_into(self, frame: &mut CharacterFrame) {
        if !self.back.is_empty() {
            frame.sorted.extend(self.back);
            frame.sorted.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        }
        frame.front = self.front;
        frame.highlight = self.highlight;
    }
}

/// Per-frame inputs of [`ItemViews::frame`].
pub struct FrameInputs<'a> {
    /// Body transforms of the static scene this frame (door leaves,
    /// moving items' leftover static parts).
    pub bodies: &'a [BodyTransform],
    /// The doors, each with how far it rattles off its place.
    pub doors: &'a [(DoorSnapshot, [f32; 2])],
    /// The controlled character.
    pub controlled: Option<EntityId>,
    /// Its interaction state.
    pub interaction: Option<&'a abyssal_sim::sim::interaction::InteractionView>,
    /// Game time in seconds (the highlight pulse).
    pub time: f64,
    /// Prefabs of the items in the controlled character's hands.
    pub held: &'a [usize],
    /// Turret barrels this frame (`turrets.md` §13).
    pub turrets: &'a HashMap<EntityId, turret::TurretPose>,
    /// Flying and stuck projectiles: drawn position and body angle (rad,
    /// counter-clockwise), for items whose body the item states do not
    /// report.
    pub projectiles: &'a HashMap<EntityId, ([f32; 2], f32)>,
    /// The debug wiring view is on (`wiring.md` §5.9: console toggle or
    /// an equipped status HUD).
    pub debug_wiring: bool,
    /// The simulation may have changed since the last frame: read the
    /// items again. Else the frame is drawn from what was read then.
    pub fresh: bool,
    /// The camera's view centre (drawn frame).
    pub view_centre: [f32; 2],
    /// The focused character's sprites, highlighted like an item (§17.3).
    pub focus: &'a [CharacterSprite],
    /// How far an item (of a submarine, drawn at a place) is pulled away by
    /// the collapse of the level (`level-rendering.md` §11.2).
    pub pull: Option<&'a PullOffset<'a>>,
}

/// See [`FrameInputs::pull`].
pub type PullOffset<'a> = dyn Fn(EntityId, usize, [f32; 2]) -> [f32; 2] + Sync + 'a;

fn pulled(inputs: &FrameInputs<'_>, id: EntityId, sub: usize, parts: &mut [Part]) {
    let (Some(pull), Some(at)) = (inputs.pull, parts.first().map(|p| p.sprite.pivot)) else {
        return;
    };
    let o = pull(id, sub, at);
    for p in parts {
        p.sprite.pivot[0] += o[0];
        p.sprite.pivot[1] += o[1];
    }
}

/// The items as last drawn.
#[derive(Debug)]
struct Drawn {
    back: Vec<CharacterSprite>,
    front: Vec<CharacterSprite>,
    /// The parts of each loose item, for its highlight.
    per_item: Vec<(EntityId, f32, Vec<Part>)>,
    from: DrawnFrom,
}

/// What the items were drawn from besides the state read once per tick.
#[derive(Debug)]
struct DrawnFrom {
    sub_positions: Vec<[f32; 2]>,
    world_origin: [f32; 2],
    shades: HashMap<EntityId, f32>,
    turrets: HashMap<EntityId, turret::TurretPose>,
    projectiles: HashMap<EntityId, ([f32; 2], f32)>,
    doors: Vec<(DoorSnapshot, [f32; 2])>,
    controlled: Option<EntityId>,
    /// Something in it moves with every frame.
    moving: bool,
    /// What was near this was drawn; `None`: everything.
    area: Option<area::Area>,
}

impl Drawn {
    /// Would drawing the items again give the same?
    fn still_right(&self, views: &ItemViews, inputs: &FrameInputs<'_>) -> bool {
        let f = &self.from;
        !f.moving
            && !inputs.debug_wiring
            && inputs.pull.is_none()
            && f.controlled == inputs.controlled
            && f.world_origin == views.world_origin
            && f.sub_positions == views.sub_positions
            && f.doors == inputs.doors
            && f.turrets == *inputs.turrets
            && f.projectiles == *inputs.projectiles
            && f.shades == views.shades
            && f.area
                .is_none_or(|a| views.view.is_some_and(|v| a.covers(v)))
    }
}

/// Runs `aside` on one of the view's threads while `here` runs on this one;
/// returns when both are done, with how long this one had to wait. Both only
/// look at what they share.
pub fn beside<A: Send, B>(
    workers: Option<&rayon::ThreadPool>,
    aside: impl FnOnce() -> A + Send,
    here: impl FnOnce() -> B,
) -> (A, B, Duration) {
    let Some(workers) = workers else {
        return (aside(), here(), Duration::ZERO);
    };
    let mut done = None;
    let (mine, ready) = workers.in_place_scope(|s| {
        s.spawn(|_| done = Some(aside()));
        (here(), Instant::now())
    });
    // The scope waits for its threads, and passes on their panics.
    match done {
        Some(theirs) => (theirs, mine, ready.elapsed()),
        None => unreachable!("the scope has waited"),
    }
}

/// Submarines farther from the view than this are not read (px): lights
/// reach at most half as far.
const FAR: f32 = 6000.0;

/// Threads of the view beside the client's own, at least, and with eight
/// cores or more.
const WORKERS: [usize; 2] = [3, 4];
/// Parts the list of items is read in.
const PARTS: usize = 6;

fn workers() -> Option<Arc<rayon::ThreadPool>> {
    let cores = std::thread::available_parallelism().map_or(8, std::num::NonZero::get);
    // With few cores the simulation and the renderer need them all.
    if cores < 2 + WORKERS[0] {
        return None;
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(WORKERS[usize::from(cores >= 8)])
        .thread_name(|i| format!("view-{i}"))
        .build()
        .inspect_err(|e| tracing::warn!("no threads to read the items: {e}"))
        .ok()
        .map(Arc::new)
}

/// Item drawing state of the view.
#[derive(Debug)]
pub struct ItemViews {
    /// Loaded items drawn per frame (items created later always are).
    dynamic: HashSet<EntityId>,
    /// What the static scene leaves out: the dynamic items and every wire
    /// (wires are drawn per frame from the simulation, `wiring.md` §7.10).
    scene_skip: HashSet<EntityId>,
    /// The default wire sprite (`map-entity-prefabs.md` §4.8).
    wire_sprite: Option<SpriteDef>,
    /// The submarines whose items were not read ([`Self::far_subs`]).
    far: Vec<bool>,
    /// [`Self::read_ahead`] has run since the last frame.
    is_read: bool,
    /// The threads that read the world after a tick. Their own, so that no
    /// picture or sound being loaded in the shared pool holds up a frame.
    workers: Option<Arc<rayon::ThreadPool>>,
    /// Every loaded item's colour and depth override.
    loaded: HashMap<EntityId, Loaded>,
    /// Decorative sprite states per item.
    states: HashMap<EntityId, Vec<DecoState>>,
    blink: BlinkTimers,
    /// Items with an external highlight (event `HighlightAction`,
    /// `item-sprites.md` §17.2 step 4), in the order they were set.
    external: Vec<EntityId>,
    /// Static scene sprites of each item (highlight of the parts that stay
    /// in the scene).
    static_parts: HashMap<EntityId, Vec<SceneSprite>>,
    scene_textures: Vec<Arc<Path>>,
    dims: RefCell<HashMap<Arc<Path>, Option<[f32; 2]>>>,
    indicators: HashMap<usize, Option<Indicator>>,
    raster: Option<PathBuf>,
    /// The items as last drawn, for the other frames of the tick.
    drawn: Option<Drawn>,
    /// Submarine origins in the drawn frame this frame: the positions at
    /// load moved by [`Self::set_sub_offsets`].
    sub_positions: Vec<[f32; 2]>,
    /// Submarine positions at load.
    loaded_subs: Vec<[f32; 2]>,
    /// This frame's submarine offsets (`abyssal_render::world::placement`).
    sub_offsets: Vec<[f32; 2]>,
    /// How much darker some items are this frame (a dead wreck's).
    shades: HashMap<EntityId, f32>,
    /// Where the simulation's world origin is drawn this frame.
    world_origin: [f32; 2],
    /// The last frame's item states and contents.
    draws: Vec<ItemDrawState>,
    by_id: HashMap<EntityId, usize>,
    /// The wires as last read, and those installed: they are drawn as
    /// sections, not as items.
    wires: Vec<abyssal_sim::sim::wiring::WireView>,
    installed: HashSet<EntityId>,
    contents: Arc<InventorySnapshot>,
    /// Battery charge and effective capacity by item.
    charges: HashMap<EntityId, (f32, f32)>,
    /// Culling (§7): visible free items and their containers' contents.
    visible: HashSet<EntityId>,
    cull_view: Option<[f32; 4]>,
    /// What the frame shows (left, top, width, height, drawn frame); `None`:
    /// everything.
    view: Option<[f32; 4]>,
    cull_timer: f32,
    /// This frame's turret poses and projectile poses ([`FrameInputs`]).
    turret_poses: HashMap<EntityId, turret::TurretPose>,
    projectile_poses: HashMap<EntityId, ([f32; 2], f32)>,
    /// Per-frame item lights ([`lights`]).
    lights: lights::LightViews,
    /// This frame's debug wiring shapes for the light map.
    debug_light: Vec<SceneSprite>,
}

impl ItemViews {
    /// The view of the loaded world. `raster` is the resolved scanline
    /// texture (`None`: no scanlines).
    pub fn new(world: &World, prefabs: &MapPrefabs, raster: Option<PathBuf>) -> Self {
        let mut dynamic = HashSet::default();
        let mut scene_skip = HashSet::default();
        let mut loaded = HashMap::default();
        for sub in &world.submarines {
            for e in &sub.entities {
                let EntityKind::Item(item) = &e.kind else {
                    continue;
                };
                loaded.insert(
                    e.id,
                    Loaded {
                        color: item.sprite_color,
                        depth: e.sprite_depth,
                    },
                );
                let installed_wire = !item.wire_nodes.is_empty() || item.wire_links > 0;
                if installed_wire
                    && prefabs
                        .items
                        .get(item.prefab)
                        .is_some_and(|p| p.wire.is_some())
                {
                    scene_skip.insert(e.id);
                }
                if !e.visible() {
                    // An event may show its layer later; until then the
                    // simulation has nothing to draw.
                    if e.disabled && !e.hidden_in_game && !e.layer.is_empty() {
                        dynamic.insert(e.id);
                    }
                    continue;
                }
                if prefabs
                    .items
                    .get(item.prefab)
                    .is_some_and(|p| is_dynamic(p))
                {
                    dynamic.insert(e.id);
                }
            }
        }
        scene_skip.extend(dynamic.iter().copied());
        Self {
            dynamic,
            scene_skip,
            wire_sprite: None,
            workers: workers(),
            is_read: false,
            far: Vec::new(),
            loaded,
            states: HashMap::default(),
            blink: BlinkTimers::default(),
            external: Vec::new(),
            static_parts: HashMap::default(),
            scene_textures: Vec::new(),
            dims: RefCell::new(HashMap::default()),
            drawn: None,
            indicators: HashMap::default(),
            raster,
            sub_positions: world.submarines.iter().map(|s| s.position).collect(),
            loaded_subs: world.submarines.iter().map(|s| s.position).collect(),
            sub_offsets: Vec::new(),
            shades: HashMap::default(),
            world_origin: [0.0; 2],
            draws: Vec::new(),
            by_id: HashMap::default(),
            wires: Vec::new(),
            installed: HashSet::default(),
            contents: Arc::default(),
            charges: HashMap::default(),
            visible: HashSet::default(),
            cull_view: None,
            view: None,
            cull_timer: 0.0,
            turret_poses: HashMap::default(),
            projectile_poses: HashMap::default(),
            lights: lights::LightViews::default(),
            debug_light: Vec::new(),
        }
    }

    /// The debug wiring shapes of this frame for the light map
    /// (`wiring.md` §7.10: drawn there additively at alpha 0.4).
    pub fn take_debug_light_map(&mut self) -> Vec<SceneSprite> {
        std::mem::take(&mut self.debug_light)
    }

    /// Loaded items the static scene must leave out.
    pub fn dynamic_ids(&self) -> &HashSet<EntityId> {
        &self.scene_skip
    }

    /// Sets the default wire sprite from its resolved texture
    /// (`Content/Items/Electricity/signalcomp.png`, `map-entity-prefabs.md`
    /// §4.8).
    pub fn set_default_wire_texture(&mut self, texture: Option<PathBuf>) {
        self.wire_sprite = texture.map(|path| SpriteDef {
            texture_raw: String::new(),
            texture: Some(Arc::from(path.as_path())),
            // Matches original behaviour: the default wire sprite rect and
            // depth.
            source: [970.0, 47.0, 14.0, 16.0],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth: 0.855,
            can_flip: [true; 2],
            flip: [false; 2],
            color: [255; 4],
        });
    }

    /// The static scene's sprites per item and its texture list.
    pub fn set_static_parts(
        &mut self,
        parts: HashMap<EntityId, Vec<SceneSprite>>,
        textures: Vec<Arc<Path>>,
    ) {
        self.static_parts = parts;
        self.scene_textures = textures;
    }

    fn drawn_here(&self, id: EntityId) -> bool {
        self.dynamic.contains(&id) || !self.loaded.contains_key(&id)
    }

    /// Draws each submarine's items where that sub is drawn this frame:
    /// `offsets[k]` is how far sub `k` is drawn from where it was loaded
    /// (`WorldFrame::sub_offsets`; missing = 0).
    pub fn set_sub_offsets(&mut self, offsets: &[[f32; 2]]) {
        self.sub_offsets = offsets.to_vec();
        self.sub_positions = self
            .loaded_subs
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let o = offsets.get(k).copied().unwrap_or([0.0; 2]);
                [p[0] + o[0], p[1] + o[1]]
            })
            .collect();
    }

    /// How much darker some items are drawn from now on, 0 to 1.
    pub fn set_shades(&mut self, shades: HashMap<EntityId, f32>) {
        self.shades = shades;
    }

    /// Sets where the simulation's world origin is drawn: items outside
    /// every submarine are placed in world coordinates.
    pub fn set_world_origin(&mut self, origin: [f32; 2]) {
        self.world_origin = origin;
    }

    fn sub_position(&self, sub: usize) -> [f32; 2] {
        if sub == NO_SUB {
            return self.world_origin;
        }
        self.sub_positions.get(sub).copied().unwrap_or([0.0; 2])
    }

    fn loaded_of(&self, id: EntityId, prefab: &ItemPrefab) -> Loaded {
        self.loaded.get(&id).copied().unwrap_or(Loaded {
            color: prefab.sprite_color,
            depth: None,
        })
    }

    /// Where a free item is drawn and how (§6.3 call sites).
    fn free_pose(&self, st: &ItemDrawState) -> Pose {
        let p = self.sub_position(st.sub);
        if st.body.is_none()
            && let Some(&(at, angle)) = self.projectile_poses.get(&st.id)
        {
            return Pose {
                pos: at,
                r: angle,
                flip: st.flipped,
                scale: st.scale,
            };
        }
        match &st.body {
            Some(b) => Pose {
                pos: [p[0] + b.position[0], p[1] + b.position[1]],
                r: b.rotation,
                flip: st.flipped,
                scale: st.scale,
            },
            None => {
                let c = st.rect.center();
                Pose {
                    pos: [p[0] + c[0], p[1] + c[1]],
                    r: -st.rotation,
                    flip: st.flipped,
                    scale: st.scale,
                }
            }
        }
    }

    /// The container item an item is in, and the root of its chain.
    fn container_of<'s>(&'s self, st: &ItemDrawState) -> Option<&'s ItemDrawState> {
        match st.place {
            ItemPlace::Container { container, .. } => {
                self.by_id.get(&container).map(|&i| &self.draws[i])
            }
            _ => None,
        }
    }

    fn root_free<'s>(&'s self, st: &'s ItemDrawState) -> Option<&'s ItemDrawState> {
        let mut cur = st;
        for _ in 0..16 {
            match cur.place {
                ItemPlace::Free => return Some(cur),
                ItemPlace::Character { .. } => return None,
                ItemPlace::Container { .. } => cur = self.container_of(cur)?,
            }
        }
        None
    }

    /// Is anything within `reach` px of a point near the view?
    fn in_view(&self, at: [f32; 2], reach: f32) -> bool {
        self.cull_view.is_none_or(|[l, t, w, h]| {
            let m = reach + 2.0 * CULL_MARGIN;
            at[0] + m >= l && at[0] - m <= l + w && at[1] - m <= t && at[1] + m >= t - h
        })
    }

    /// Rebuilds the visible set when the view moved by ≥ 50 px on any edge
    /// or 0.25 s passed (§7); `view` is the drawn view rect (left, top,
    /// width, height).
    fn cull(&mut self, view: [f32; 4], dt: f32, prefabs: &MapPrefabs) {
        self.cull_timer -= dt;
        let moved = self.cull_view.is_none_or(|v| {
            (v[0] - view[0]).abs() >= CULL_MARGIN
                || (v[1] - view[1]).abs() >= CULL_MARGIN
                || ((v[0] + v[2]) - (view[0] + view[2])).abs() >= CULL_MARGIN
                || ((v[1] - v[3]) - (view[1] - view[3])).abs() >= CULL_MARGIN
        });
        if !moved && self.cull_timer > 0.0 {
            return;
        }
        self.cull_view = Some(view);
        self.cull_timer = CULL_INTERVAL;
        let [l, t, w, h] = view;
        let (l, r, top, bottom) = (
            l - CULL_MARGIN,
            l + w + CULL_MARGIN,
            t + CULL_MARGIN,
            t - h - CULL_MARGIN,
        );
        let mut visible = HashSet::default();
        for st in &self.draws {
            let Some(root) = self.root_free(st) else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(root.prefab) else {
                continue;
            };
            let pose = self.free_pose(root);
            // Extents: the rect plus every decorative sprite's scaled size
            // (offsets not included, §7).
            let mut ext = (root.rect.w.max(root.rect.h) as f32) * 0.75;
            // Turret barrels reach beyond the rect.
            if let Some(t) = &prefab.turret {
                for s in [&t.barrel, &t.rail].into_iter().flatten() {
                    let size = s.source_size();
                    ext = ext.max(size[0].max(size[1]) * 1.5 * root.scale);
                }
            }
            for d in &prefab.decoratives {
                if let Some(s) = &d.sprite {
                    let size = s.source_size();
                    ext =
                        ext.max(size[0].max(size[1]) * d.scale.max(d.random_scale[1]) * root.scale);
                }
            }
            if pose.pos[0] + ext >= l
                && pose.pos[0] - ext <= r
                && pose.pos[1] - ext <= top
                && pose.pos[1] + ext >= bottom
            {
                visible.insert(st.id);
            }
        }
        self.visible = visible;
    }

    /// The per-tick sprite state update of the visible items
    /// (`item-sprites.md` §4.1–§4.2), after the simulation tick. `view` is
    /// the drawn view rect.
    pub fn tick(&mut self, sim: &Simulation, prefabs: &MapPrefabs, view: [f32; 4], dt: f32) {
        if self.draws.is_empty() {
            self.refresh(sim);
        }
        self.cull(view, dt, prefabs);
        for k in 0..self.draws.len() {
            let st = &self.draws[k];
            if !self.visible.contains(&st.id) || !self.drawn_here(st.id) {
                continue;
            }
            let Some(prefab) = prefabs.items.get(st.prefab) else {
                continue;
            };
            if prefab.decoratives.is_empty() {
                continue;
            }
            let container = self
                .container_of(st)
                .and_then(|c| prefabs.items.get(c.prefab))
                .map(|p| &**p);
            let pct = draw::condition_percent(st.condition);
            let active = draw::active_sprite(prefab, st.attached, container, pct);
            let id = st.id;
            let holds = |list: &[abyssal_content::status_effects::Comparison]| {
                sim.item_conditionals_hold(id, list)
            };
            let input = UpdateInputs {
                id: id.0,
                prefab: st.prefab,
                contained: &prefab.contained_sprites,
                active_contained: active.and_then(|a| a.contained),
                holds: &holds,
                dt,
            };
            let states = self
                .states
                .entry(id)
                .or_insert_with(|| initial_states(prefab, id));
            anim::update(&prefab.decoratives, states, &input, &mut self.blink);
        }
    }

    /// Reads the items for the next frame at once, beside the other work
    /// after a tick; [`Self::frame`] does it otherwise.
    pub fn read_ahead(&mut self, sim: &Simulation) {
        self.refresh(sim);
        self.is_read = true;
    }

    /// Which submarines (outposts, wrecks) are so far away that nothing of
    /// them, not even a light, is seen.
    fn far_subs(&self, sim: &Simulation) -> Vec<bool> {
        let Some(area) = self.view.map(area::Area::around) else {
            return Vec::new();
        };
        let physics = sim.physics();
        let far = |sub: usize| {
            let at = self.sub_position(sub);
            physics.submarine_borders(sub).is_some_and(|b| {
                let left_top = [at[0] + b.x as f32, at[1] + b.y as f32];
                let rect = [left_top[0], left_top[1], b.w as f32, b.h as f32];
                !area.is_near(rect, FAR)
            })
        };
        (0..self.sub_positions.len()).map(far).collect()
    }

    /// Reads the items' state after the last tick.
    fn refresh(&mut self, sim: &Simulation) {
        let far = self.far_subs(sim);
        // Four independent readings of the world after a tick, while the
        // frame waits for them.
        let parts = PARTS.min(sim.item_count().max(1));
        let part = sim.item_count().div_ceil(parts);
        let mut draws: Vec<Vec<ItemDrawState>> = vec![Vec::new(); parts];
        let mut wires = Vec::new();
        let charges = |sim: &Simulation| {
            let devices = sim.power().snapshot().into_iter();
            devices.filter_map(|p| Some((p.id, p.charge?))).collect()
        };
        if let Some(workers) = self.workers.clone() {
            let far = &far;
            workers.in_place_scope(|s| {
                for (k, out) in draws.iter_mut().enumerate() {
                    s.spawn(move |_| *out = sim.item_draw_states_of(k * part..(k + 1) * part, far));
                }
                s.spawn(|_| wires = sim.wire_views());
                self.refresh_lights(sim);
                self.contents = sim.inventory_snapshot();
                self.charges = charges(sim);
            });
        } else {
            draws = vec![sim.item_draw_states_of(0..usize::MAX, &far)];
            wires = sim.wire_views();
            self.refresh_lights(sim);
            self.contents = sim.inventory_snapshot();
            self.charges = charges(sim);
        }
        self.far = far;
        self.draws = draws.concat();
        self.by_id = self
            .draws
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id, i))
            .collect();
        self.wires = wires;
        self.installed = self
            .wires
            .iter()
            .filter(|w| !w.nodes.is_empty() || w.ends.iter().any(Option::is_some))
            .map(|w| w.item)
            .collect();
    }

    fn indicator(&mut self, prefab_index: usize, prefab: &ItemPrefab) -> Option<Indicator> {
        *self
            .indicators
            .entry(prefab_index)
            .or_insert_with(|| Indicator::of(prefab))
    }

    /// What the next frames show (left, top, width, height, drawn frame).
    pub fn set_view(&mut self, view: [f32; 4]) {
        self.view = Some(view);
    }

    /// The threads that read the simulation beside the client's own; none
    /// with few cores.
    pub fn workers(&self) -> Option<Arc<rayon::ThreadPool>> {
        self.workers.clone()
    }

    /// The items with an external highlight (events); they join the
    /// highlight map after the focused item (`item-sprites.md` §17.2).
    pub fn set_external_highlights(&mut self, items: &[EntityId]) {
        self.external.clear();
        self.external.extend_from_slice(items);
    }

    /// This frame's item sprites and highlight map; textures are
    /// registered with `register` (frame texture ids).
    pub fn frame(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        inputs: &FrameInputs<'_>,
        register: &mut dyn FnMut(&Path) -> u32,
    ) -> ItemFrame {
        let read = std::mem::take(&mut self.is_read);
        // The camera may have jumped to a submarine that was not read.
        let comes_near = |(was, is): (&bool, &bool)| *was && !*is;
        let appears = self.far.contains(&true) && {
            let far = self.far_subs(sim);
            self.far.iter().zip(&far).any(comes_near)
        };
        if (inputs.fresh && !read) || appears || self.draws.is_empty() {
            self.refresh(sim);
        }
        self.turret_poses.clone_from(inputs.turrets);
        self.projectile_poses.clone_from(inputs.projectiles);
        // Several frames are drawn from one tick: the items then look the
        // same, unless something that moves with the frame has.
        let drawn = match self.drawn.take() {
            Some(d) if !inputs.fresh && d.still_right(self, inputs) => d,
            _ => self.draw_all(sim, prefabs, inputs, register),
        };
        let mut out = ItemFrame {
            back: drawn.back.clone(),
            front: drawn.front.clone(),
            highlight: None,
        };
        let per_item = &drawn.per_item;
        // The highlight map (§17.2–§17.3).
        let allowed = highlights_allowed(sim, prefabs, inputs.controlled, inputs.held);
        let mut entries = highlight::entries(allowed, inputs.interaction);
        if allowed {
            for id in &self.external {
                if !entries.contains(id) {
                    entries.push(*id);
                }
            }
        }
        let focus = if allowed { inputs.focus } else { &[] };
        if !entries.is_empty() || !focus.is_empty() {
            let k = highlight::pulse(inputs.time);
            let mut hl = HighlightFrame {
                raster: self.raster.as_deref().map(&mut *register),
                ..HighlightFrame::default()
            };
            for part in focus {
                let mut part = *part;
                part.mask = None;
                // Not blurred: its inside is evenly darkened.
                part.sprite.pad = [0.0, SpriteMode::Solid.value(), 0.0];
                part.sprite.color = highlight::LIGHT_BLUE;
                hl.silhouettes.push(part);
                part.sprite.color = [0.0, 0.0, 0.0, k];
                hl.blurred.push(part);
            }
            for id in entries {
                let mut parts: Vec<Part> = per_item
                    .iter()
                    .find(|(i, _, _)| *i == id)
                    .map(|(_, _, p)| p.clone())
                    .unwrap_or_default();
                for s in self.static_parts.get(&id).into_iter().flatten() {
                    let Some(path) = self.scene_textures.get(s.texture as usize) else {
                        continue;
                    };
                    parts.push(Part {
                        tex: Tex::File(Arc::clone(path)),
                        sprite: abyssal_render::world::place_sprite(
                            apply_body(s.sprite, inputs.bodies),
                            &self.sub_offsets,
                        ),
                        depth: 0.0,
                        decorative: false,
                    });
                }
                for p in &parts {
                    let Tex::File(path) = &p.tex else { continue };
                    let texture = register(path);
                    let mut sprite = p.sprite;
                    sprite.pad = [0.0, SpriteMode::Solid.value(), 0.0];
                    sprite.color = highlight::LIGHT_BLUE;
                    hl.silhouettes.push(CharacterSprite {
                        texture,
                        mask: None,
                        depth: 0.0,
                        sprite,
                    });
                    let dims = self.texture_dims(path);
                    sprite.color = [0.0, 0.0, 0.0, k];
                    sprite.pad[2] = highlight::blur_distance(p.decorative, p.sprite.src, dims);
                    hl.blurred.push(CharacterSprite {
                        texture,
                        mask: None,
                        depth: 0.0,
                        sprite,
                    });
                }
            }
            out.highlight = Some(hl);
        }
        self.drawn = Some(drawn);
        out
    }

    /// The sprites of every item, door and wire in drawing order.
    fn draw_all(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        inputs: &FrameInputs<'_>,
        register: &mut dyn FnMut(&Path) -> u32,
    ) -> Drawn {
        let mut per_item: Vec<(EntityId, f32, Vec<Part>)> = Vec::new();
        let wire_views = std::mem::take(&mut self.wires);
        let mut garden: HashMap<EntityId, Vec<_>> = HashMap::default();
        for p in sim.plants() {
            garden.entry(p.planter).or_default().push(p);
        }
        // What a collapsing level pulls away may come into view.
        let area = { self.view.filter(|_| inputs.pull.is_none()) }.map(area::Area::around);
        for k in 0..self.draws.len() {
            let st = &self.draws[k];
            if st.place != ItemPlace::Free
                || !self.drawn_here(st.id)
                || self.installed.contains(&st.id)
            {
                continue;
            }
            let size = (st.rect.w.abs() + st.rect.h.abs()) as f32;
            if area.is_some_and(|a| !a.meets(self.free_pose(st).pos, size)) {
                continue;
            }
            let st = st.clone();
            let mut parts = Vec::new();
            if let Some(d) = self.draw_free(prefabs, &st, &mut parts) {
                let at = self.free_pose(&st).pos;
                for p in garden.get(&st.id).into_iter().flatten() {
                    if self.in_view(at, plants::reach(p)) {
                        plants::parts(p, at, d, &|s| self.source(s), &mut parts);
                    }
                }
                pulled(inputs, st.id, st.sub, &mut parts);
                if let Some(shade) = self.shades.get(&st.id) {
                    for p in &mut parts {
                        for c in &mut p.sprite.color[..3] {
                            *c *= 1.0 - shade;
                        }
                    }
                }
                per_item.push((st.id, d, parts));
            }
        }
        let mut out = ItemFrame::default();
        // The parts of a wire, and many others in a row, share one file.
        let mut last: Option<(Arc<Path>, u32)> = None;
        let mut sprite_of = |p: &Part| CharacterSprite {
            texture: match &p.tex {
                Tex::File(path) => match &last {
                    Some((known, id)) if Arc::ptr_eq(known, path) => *id,
                    _ => {
                        let id = register(path);
                        last = Some((Arc::clone(path), id));
                        id
                    }
                },
                Tex::White => WHITE_TEXTURE,
            },
            mask: None,
            depth: p.depth,
            sprite: p.sprite,
        };
        for (_, d, parts) in &per_item {
            let list = if *d > 0.5 {
                &mut out.back
            } else {
                &mut out.front
            };
            list.extend(parts.iter().map(&mut sprite_of));
        }
        let mut door_parts = Vec::new();
        for (d, shake) in inputs.doors {
            let Some(st) = self.by_id.get(&d.id).map(|&k| &self.draws[k]) else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(st.prefab) else {
                continue;
            };
            let Some(def) = &prefab.door else { continue };
            let place = doors::Place {
                rect: st.rect,
                origin: self.sub_position(st.sub),
                shake: *shake,
                scale: st.scale,
                flip: [0, 1].map(|k| {
                    st.flipped[k] && prefab.sprite.as_ref().is_some_and(|s| s.can_flip[k])
                }),
            };
            let source = |s: &SpriteDef| self.source(s);
            let loaded = self.loaded_of(d.id, prefab);
            doors::parts(def, d, &place, loaded, &source, &mut door_parts);
        }
        for p in &door_parts {
            let list = if p.depth > 0.5 {
                &mut out.back
            } else {
                &mut out.front
            };
            list.push(sprite_of(p));
        }
        let loaded = &self.loaded;
        for p in wires::wire_parts(
            &wire_views,
            prefabs,
            self.wire_sprite.as_ref(),
            &self.sub_positions,
            &|id| loaded.get(&id).and_then(|l| l.depth),
            inputs.controlled,
        ) {
            let list = if p.depth > 0.5 {
                &mut out.back
            } else {
                &mut out.front
            };
            list.push(sprite_of(&p));
        }
        // The debug wiring view (`wiring.md` §7.10), at depth 0.
        self.debug_light.clear();
        if inputs.debug_wiring {
            let debug = sim.wire_debug();
            let (parts, light) = wires::debug_parts(
                &wire_views,
                &debug,
                prefabs,
                self.wire_sprite.as_ref(),
                &self.sub_positions,
                inputs.time as f32,
                inputs.view_centre,
            );
            out.front.extend(parts.iter().map(&mut sprite_of));
            self.debug_light = light;
        }
        out.back.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        out.front.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        self.wires = wire_views;
        Drawn {
            back: out.back,
            front: out.front,
            per_item,
            from: DrawnFrom {
                sub_positions: self.sub_positions.clone(),
                world_origin: self.world_origin,
                shades: self.shades.clone(),
                turrets: inputs.turrets.clone(),
                projectiles: inputs.projectiles.clone(),
                doors: inputs.doors.to_vec(),
                controlled: inputs.controlled,
                moving: inputs.debug_wiring || inputs.pull.is_some(),
                area,
            },
        }
    }

    fn texture_dims(&self, path: &Arc<Path>) -> Option<[f32; 2]> {
        *self
            .dims
            .borrow_mut()
            .entry(Arc::clone(path))
            .or_insert_with(|| {
                image::image_dimensions(path.as_ref())
                    .ok()
                    .map(|(w, h)| [w as f32, h as f32])
            })
    }

    fn source(&self, sprite: &SpriteDef) -> Option<[f32; 4]> {
        let path = sprite.texture.as_ref()?;
        if !sprite.uses_whole_texture() {
            return Some(sprite.source);
        }
        self.texture_dims(path)
            .map(|[w, h]| [sprite.source[0], sprite.source[1], w, h])
    }

    /// Draws a free item with its contents; returns its depth.
    fn draw_free(
        &mut self,
        prefabs: &MapPrefabs,
        st: &ItemDrawState,
        out: &mut Vec<Part>,
    ) -> Option<f32> {
        let prefab = prefabs.items.get(st.prefab)?;
        // A disabled body draws neither the main nor decorative sprites
        // (`map-entity-prefabs.md` §4.6).
        if st.has_body && st.body.is_none() && !st.attached {
            return None;
        }
        let pose = self.free_pose(st);
        let pct = draw::condition_percent(st.condition);
        let active = draw::active_sprite(prefab, st.attached, None, pct)?;
        let loaded = self.loaded_of(st.id, prefab);
        let own = st.depth.or(loaded.depth).unwrap_or(active.sprite.depth);
        let depth = draw::tie_broken(
            draw::lying_depth(prefab, st.attached, own),
            texture_number(active.sprite),
            st.id,
        );
        self.draw_item(st, prefab, &active, &pose, loaded.color, depth, out);
        if let Some(def) = &prefab.turret
            && let Some(tp) = self.turret_poses.get(&st.id)
        {
            let at = turret::TurretDraw {
                pivot: turret::pivot(
                    st.rect,
                    self.sub_position(st.sub),
                    st.scale,
                    st.rotation,
                    if st.flipped[0] {
                        abyssal_content::prefabs::weapons::mirrored_barrel(
                            def.barrel_pos,
                            tp.limits.map(f32::to_degrees),
                            st.rect.w as f32 / st.scale,
                        )
                    } else {
                        def.barrel_pos
                    },
                ),
                scale: st.scale,
                item_rotation: st.rotation,
                depth,
                main_depth: prefab.sprite.as_ref().map_or(0.5, |s| s.depth),
                color: loaded.color,
                broken: pct <= 0.0,
            };
            let source = |s: &SpriteDef| self.source(s);
            turret::parts(def, &at, tp, &source, out);
        }
        if let Some(ind) = self.indicator(st.prefab, prefab)
            && let Some(&(charge, capacity)) = self.charges.get(&st.id)
            && let Some(src) = self.source(active.sprite)
        {
            draw::charge_indicator(
                &ind,
                active.sprite,
                src,
                &pose,
                charge,
                capacity,
                depth,
                out,
            );
        }
        let main_depth = prefab.sprite.as_ref().map_or(0.5, |s| s.depth);
        self.draw_contents(
            prefabs, st, prefab, &pose, depth, main_depth, st.flipped, 0, out,
        );
        self.glow_parts(prefabs, st, depth, out);
        Some(depth)
    }

    /// Draws what the player aims to put up at its place (drawn), tinted
    /// with a colour that is as strong as its last part.
    pub fn ghost(
        &self,
        prefabs: &MapPrefabs,
        v: &abyssal_sim::sim::misc_items::furnishing::PlacementView,
        (at, tint): ([f32; 2], [f32; 4]),
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        let Some(prefab) = prefabs.items.get(v.shown) else {
            return;
        };
        let Some(active) = draw::active_sprite(prefab, true, None, 100.0) else {
            return;
        };
        let sprite = active.sprite;
        let (Some(src), Some(path)) = (self.source(sprite), sprite.texture.clone()) else {
            return;
        };
        let own = draw::unit(prefab.sprite_color);
        let color = std::array::from_fn(|k| own[k] * tint[k]);
        let flip = [v.mirrored == Some(true), false];
        let scale = [prefab.scale; 2];
        let tex = Tex::File(Arc::clone(&path));
        let part = draw::simple(
            tex,
            src,
            sprite.origin,
            at,
            scale,
            0.0,
            flip,
            color,
            v.depth,
        );
        let list = if v.depth > 0.5 {
            &mut frame.back
        } else {
            &mut frame.front
        };
        list.push(CharacterSprite {
            texture: register(&path),
            mask: None,
            depth: v.depth,
            sprite: part.sprite,
        });
    }

    /// Draws an item once more in one colour, just in front of itself.
    pub fn tinted(
        &mut self,
        prefabs: &MapPrefabs,
        id: EntityId,
        color: [f32; 4],
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        let Some(st) = self.by_id.get(&id).map(|&k| self.draws[k].clone()) else {
            return;
        };
        let Some(prefab) = prefabs.items.get(st.prefab) else {
            return;
        };
        let pct = draw::condition_percent(st.condition);
        let Some(active) = draw::active_sprite(prefab, st.attached, None, pct) else {
            return;
        };
        let own = self.loaded_of(id, prefab).depth;
        let own = st.depth.or(own).unwrap_or(active.sprite.depth);
        let depth = (draw::lying_depth(prefab, st.attached, own) - 0.01).max(0.0);
        let pose = self.free_pose(&st);
        let mut parts = Vec::new();
        self.draw_item(&st, prefab, &active, &pose, [255; 4], depth, &mut parts);
        let list = if depth > 0.5 {
            &mut frame.back
        } else {
            &mut frame.front
        };
        for p in &parts {
            let mut sprite = p.sprite;
            sprite.color = color;
            list.push(CharacterSprite {
                texture: match &p.tex {
                    Tex::File(path) => register(path),
                    Tex::White => WHITE_TEXTURE,
                },
                mask: None,
                depth: p.depth,
                sprite,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_item(
        &mut self,
        st: &ItemDrawState,
        prefab: &ItemPrefab,
        active: &Active<'_>,
        pose: &Pose,
        color: [u8; 4],
        depth: f32,
        out: &mut Vec<Part>,
    ) {
        let mut states = self
            .states
            .remove(&st.id)
            .unwrap_or_else(|| initial_states(prefab, st.id));
        {
            let source = |s: &SpriteDef| self.source(s);
            let ctx = DrawCtx {
                noise: abyssal_core::perlin::noise_map(),
                source: &source,
            };
            draw::item_body(
                &ctx,
                prefab,
                active,
                &mut states,
                pose,
                st.condition,
                color,
                depth,
                out,
            );
        }
        self.states.insert(st.id, states);
    }

    /// Contained items of a container that shows them
    /// (`map-entity-prefabs.md` §4.8 ItemContainer).
    #[allow(clippy::too_many_arguments)]
    fn draw_contents(
        &mut self,
        prefabs: &MapPrefabs,
        st: &ItemDrawState,
        prefab: &ItemPrefab,
        pose: &Pose,
        depth: f32,
        main_depth: f32,
        root_flip: [bool; 2],
        level: usize,
        out: &mut Vec<Part>,
    ) {
        let Some(def) = &prefab.container else { return };
        if def.hide_items || level > 8 || (st.has_body && st.body.is_none()) {
            return;
        }
        let Some(contents) = self
            .contents
            .containers
            .iter()
            .find(|c| c.id == st.id && c.index == 0)
            .cloned()
        else {
            return;
        };
        let r = st.rect;
        let k = st.scale;
        let rho = -pose.r;
        let flip = [
            root_flip[0] && prefab.sprite.as_ref().is_some_and(|s| s.can_flip[0]),
            root_flip[1] && prefab.sprite.as_ref().is_some_and(|s| s.can_flip[1]),
        ];
        let mut drawn = 0usize;
        for slot in &contents.slots {
            for id in &slot.items {
                let Some(&ci) = self.by_id.get(id) else {
                    continue;
                };
                let cst = self.draws[ci].clone();
                let Some(cp) = prefabs.items.get(cst.prefab) else {
                    continue;
                };
                let hidden = def.containables.iter().any(|c| {
                    c.hide
                        && c.items.iter().any(|t| {
                            cp.identifier.eq_ignore_ascii_case(t)
                                || cp.tags.iter().any(|g| g.eq_ignore_ascii_case(t))
                        })
                });
                let pct = draw::condition_percent(cst.condition);
                let Some(active) = draw::active_sprite(cp, cst.attached, Some(prefab), pct) else {
                    continue;
                };
                if hidden {
                    continue;
                }
                let i = if def.use_inventory_placement {
                    slot.slot
                } else {
                    drawn
                };
                drawn += 1;
                let interval = def.item_interval;
                let step = if interval[0] != 0.0 && interval[1] != 0.0 {
                    let per_row = def.items_per_row.max(1) as usize;
                    [
                        (i % per_row) as f32 * interval[0],
                        (i / per_row) as f32 * interval[1],
                    ]
                } else {
                    [i as f32 * interval[0], i as f32 * interval[1]]
                };
                let mut local = [
                    (def.item_pos[0] + step[0]) * k,
                    (def.item_pos[1] + step[1]) * k,
                ];
                if flip[0] {
                    local[0] = r.w as f32 - local[0];
                }
                if flip[1] {
                    local[1] = -(r.h as f32) - local[1];
                }
                let centre = r.center();
                let raw = [
                    r.x as f32 + local[0] - centre[0],
                    r.y as f32 + local[1] - centre[1],
                ];
                let rel = rotate_cw(raw, rho);
                let at = [pose.pos[0] + rel[0], pose.pos[1] + rel[1]];
                let csd = def
                    .contained_sprite_depths
                    .get(i)
                    .copied()
                    .or((def.contained_sprite_depth >= 0.0).then_some(def.contained_sprite_depth))
                    .unwrap_or(active.sprite.depth);
                let cd = depth + (csd - main_depth) / 10_000.0;
                // A contained item with a body turns by minus its body
                // rotation, which the container sets to `itemrotation`;
                // body-less items draw unrotated.
                let crot = if cp.body.is_some() {
                    rho - def.item_rotation.to_radians()
                } else {
                    0.0
                };
                let cpose = Pose {
                    pos: at,
                    r: -crot,
                    flip: root_flip,
                    scale: cst.scale,
                };
                let color = self.loaded_of(cst.id, cp).color;
                self.draw_item(&cst, cp, &active, &cpose, color, cd, out);
                let cmain = cp.sprite.as_ref().map_or(0.5, |s| s.depth);
                self.draw_contents(
                    prefabs,
                    &cst,
                    cp,
                    &cpose,
                    cd,
                    cmain,
                    root_flip,
                    level + 1,
                    out,
                );
            }
        }
    }
}

/// §17.2: highlights need a controlled character that does not aim, or
/// aims while holding an item without a `Sprayer`.
fn highlights_allowed(
    sim: &Simulation,
    prefabs: &MapPrefabs,
    controlled: Option<EntityId>,
    held: &[usize],
) -> bool {
    let Some(id) = controlled else {
        return false;
    };
    let non_sprayer = held.iter().any(|&p| {
        prefabs.items.get(p).is_some_and(|p| {
            !p.components
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("sprayer"))
        })
    });
    highlight::allowed(true, sim.aim_held(id), non_sprayer)
}

/// Initial decorative states of an item (§3).
fn initial_states(prefab: &ItemPrefab, id: EntityId) -> Vec<DecoState> {
    // Random groups decide the active flags before the first update.
    let candidates = abyssal_content::prefabs::candidates(&prefab.decoratives, id.0);
    (0..prefab.decoratives.len())
        .map(|i| DecoState {
            active: candidates.contains(&i),
            ..DecoState::new(id.0, i)
        })
        .collect()
}

/// A deterministic number of a sprite's texture for the depth
/// tie-breaker (ADR 0010).
fn texture_number(sprite: &SpriteDef) -> u32 {
    sprite.texture.as_deref().map_or(0, path_number)
}

fn path_number(path: &Path) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in path.as_os_str().as_encoded_bytes() {
        h = (h ^ u32::from(*b)).wrapping_mul(0x0100_0193);
    }
    h
}

/// Rotates a Y-up vector clockwise on screen by `angle` radians.
fn rotate_cw(v: [f32; 2], angle: f32) -> [f32; 2] {
    draw::rotate_ccw(v, -angle)
}

/// A static scene sprite with its body transform applied on the CPU (as
/// `world.wgsl` does): door leaf crop, movement and rotation.
pub fn apply_body(mut s: WorldSprite, bodies: &[BodyTransform]) -> WorldSprite {
    if s.body < 0.5 {
        return s;
    }
    let Some(b) = bodies.get(s.body as usize - 1) else {
        return s;
    };
    s.body = 0.0;
    for c in &mut s.color[..3] {
        *c *= 1.0 - b.shade.clamp(0.0, 1.0);
    }
    let cut = b.crop.clamp(0.0, 1.0);
    let axis = if b.crop_axis > 1.5 {
        Some(0)
    } else if b.crop_axis > 0.5 {
        Some(1)
    } else {
        None
    };
    if let Some(a) = axis {
        if s.src[a + 2] < 0.0 {
            // A mirrored leaf slides the other way.
            s.offset[a] += cut * s.size[a];
        } else {
            s.src[a] += cut * s.src[a + 2];
        }
        s.src[a + 2] *= 1.0 - cut;
        s.size[a] *= 1.0 - cut;
    }
    if b.angle != 0.0 || b.delta != [0.0; 2] {
        let rel = [s.pivot[0] - b.center[0], s.pivot[1] - b.center[1]];
        let r = draw::rotate_ccw(rel, b.angle);
        s.pivot = [
            b.center[0] + b.delta[0] + r[0],
            b.center[1] + b.delta[1] + r[1],
        ];
        // A counter-clockwise turn is a negative clockwise rotation.
        s.rotation -= b.angle;
    }
    s
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An item prefab with no sprites (test fixture).
    pub(crate) fn empty_prefab() -> ItemPrefab {
        let doc = abyssal_xml::Document::parse(r#"<Item identifier="t" name="t"/>"#).unwrap();
        let none = |_: &str| -> Option<PathBuf> { None };
        let ctx = abyssal_content::prefabs::TextureContext {
            folder: "Content/Items",
            resolve: &none,
        };
        abyssal_content::prefabs::item::parse_item(&doc.root, "t".into(), ctx)
    }

    #[test]
    fn two_threads_or_one_do_the_same() {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build();
        for workers in [None, pool.ok()] {
            let shared = [1, 2, 3];
            let mut list = Vec::new();
            let there = || shared.iter().sum::<i32>();
            let here = || list.extend(shared);
            let (sum, (), _) = beside(workers.as_ref(), there, here);
            assert_eq!((sum, list), (6, vec![1, 2, 3]));
        }
    }

    #[test]
    fn dynamic_rule() {
        let mut p = empty_prefab();
        assert!(!is_dynamic(&p), "a plain decoration stays static");
        p.broken.push(abyssal_content::prefabs::BrokenSprite {
            sprite: SpriteDef {
                texture_raw: String::new(),
                texture: None,
                source: [0.0; 4],
                origin: [0.5; 2],
                size: [1.0; 2],
                depth: 0.5,
                can_flip: [true; 2],
                flip: [false; 2],
                color: [255; 4],
            },
            max_condition: 0.0,
            fade_in: false,
            offset: [0.0; 2],
        });
        assert!(is_dynamic(&p), "broken sprites follow the condition");
    }

    /// `holdable.md` §10: a detached attachable thing comes to the front.
    #[test]
    fn depth_of_things_that_lie_about() {
        let mut p = empty_prefab();
        assert_eq!(p.dropped_depth, 0.55);
        assert_eq!(draw::lying_depth(&p, false, 0.8), 0.8);
        p.attachable = true;
        p.dropped_depth = 0.6;
        assert_eq!(draw::lying_depth(&p, false, 0.8), 0.6);
        assert_eq!(draw::lying_depth(&p, true, 0.8), 0.8);
    }

    #[test]
    fn door_leaf_crop_on_the_cpu() {
        let s = WorldSprite {
            pivot: [0.0, 0.0],
            offset: [-5.0, 0.0],
            size: [10.0, 100.0],
            rotation: 0.0,
            light: 0.0,
            body: 1.0,
            pad: [0.0; 3],
            src: [0.0, 0.0, 20.0, 200.0],
            color: [1.0; 4],
        };
        let b = BodyTransform {
            crop: 0.25,
            crop_axis: 1.0,
            ..BodyTransform::default()
        };
        let c = apply_body(s, &[b]);
        assert_eq!(c.size, [10.0, 75.0]);
        assert_eq!(c.src, [0.0, 50.0, 20.0, 150.0]);
        assert_eq!(c.body, 0.0);
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

    fn vanilla() -> (GameInstall, MapPrefabs) {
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
        (install, prefabs)
    }

    /// Every decorative sprite of every vanilla item resolves to an
    /// existing texture with a usable source rect, every animated or
    /// conditional one names components the item has (`item-sprites.md`
    /// §10, §14), and the vent, pump and battery data match the spec.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn every_vanilla_item_decorative_sprite_resolves() {
        let (install, prefabs) = vanilla();
        let mut problems = Vec::new();
        let mut animated = 0;
        for p in &prefabs.items {
            let mut is_animated = false;
            for (i, d) in p.decoratives.iter().enumerate() {
                let Some(s) = &d.sprite else { continue };
                match &s.texture {
                    Some(t) if t.exists() => {
                        if s.uses_whole_texture() && image::image_dimensions(t.as_ref()).is_err() {
                            problems.push(format!(
                                "{} #{i}: unreadable {}",
                                p.identifier,
                                t.display()
                            ));
                        }
                    }
                    _ => problems.push(format!("{} #{i}: missing {}", p.identifier, s.texture_raw)),
                }
                let moves = d.rotation_speed != 0.0
                    || d.offset_anim_speed > 0.0
                    || d.scale_anim_speed > 0.0
                    || d.random_group > 0
                    || !d.active_conditionals.is_empty()
                    || !d.animation_conditionals.is_empty();
                is_animated |= moves;
                for c in d
                    .active_conditionals
                    .iter()
                    .chain(&d.animation_conditionals)
                {
                    let target = &c.target_item_component;
                    if !target.is_empty() && !p.components.iter().any(|k| k.name == *target) {
                        problems.push(format!("{} #{i}: no component {target}", p.identifier));
                    }
                }
            }
            for c in &p.contained_sprites {
                if c.sprite.texture.as_ref().is_none_or(|t| !t.exists()) {
                    problems.push(format!(
                        "{}: contained sprite {}",
                        p.identifier, c.sprite.texture_raw
                    ));
                }
            }
            for b in &p.broken {
                if b.sprite.texture.as_ref().is_none_or(|t| !t.exists()) {
                    problems.push(format!(
                        "{}: broken sprite {}",
                        p.identifier, b.sprite.texture_raw
                    ));
                }
            }
            animated += usize::from(is_animated);
        }
        assert!(problems.is_empty(), "{problems:#?}");
        assert!(
            animated >= 100,
            "§10: 104 animated/random/conditional prefabs, got {animated}"
        );
        let item = |id: &str| {
            prefabs
                .items
                .iter()
                .find(|p| p.identifier.eq_ignore_ascii_case(id))
                .unwrap_or_else(|| panic!("{id}"))
        };
        // §12.1: the vent fan.
        let fan = item("vent")
            .decoratives
            .iter()
            .find(|d| d.rotation_speed == 360.0)
            .expect("vent fan");
        assert_eq!(
            fan.animation_conditionals[0].name,
            "smoothedtotaloxygenflow"
        );
        assert_eq!(fan.animation_conditionals[0].target_item_component, "Vent");
        // The variant keeps the parent's speed and conditional (§2.3).
        assert!(
            item("descendantvent")
                .decoratives
                .iter()
                .any(|d| d.rotation_speed == 360.0 && !d.animation_conditionals.is_empty())
        );
        // §12.3: the pump impeller turns counter-clockwise.
        assert!(
            item("pump")
                .decoratives
                .iter()
                .any(|d| d.rotation_speed == -360.0)
        );
        // machine-interfaces.md §9.5.
        assert_eq!(
            Indicator::of(item("battery")),
            Some(Indicator {
                position: [65.0, 33.0],
                size: [34.0, 46.0],
                horizontal: false,
                flip: false,
            })
        );
        assert!(Indicator::of(item("supercapacitor")).is_some_and(|i| i.horizontal));
        assert!(install.root.join("Content/UI").exists());
    }

    /// The conditionals of every animated item in Humpback evaluate against
    /// the simulation (`item-sprites.md` §14), and the vent fans turn once
    /// the oxygen generator feeds them.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn humpback_conditionals_evaluate() {
        let (install, prefabs) = vanilla();
        let path = CaseInsensitiveResolver::new()
            .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
            .expect("Humpback")
            .path;
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, abyssal_sim::sim::SimOptions::default());
        // The batteries alone feed nothing: they are switched off.
        assert!(sim.power_up_reactors() > 0);
        for _ in 0..600 {
            sim.tick();
        }
        let mut views = ItemViews::new(&world, &prefabs, None);
        let mut evaluated = 0;
        let mut fans_turning = 0;
        for st in sim.item_draw_states() {
            let p = &prefabs.items[st.prefab];
            for d in &p.decoratives {
                let a = sim.item_conditionals_hold(st.id, &d.active_conditionals);
                let b = sim.item_conditionals_hold(st.id, &d.animation_conditionals);
                evaluated += 1;
                if p.identifier.eq_ignore_ascii_case("vent") && d.rotation_speed != 0.0 && a && b {
                    fans_turning += 1;
                }
            }
        }
        eprintln!("decorative sprites evaluated: {evaluated}");
        assert!(evaluated > 20);
        // The per-tick update over a view of the whole sub.
        for _ in 0..60 {
            sim.tick();
            views.tick(&sim, &prefabs, [-1e5, 1e5, 2e5, 2e5], 1.0 / 60.0);
        }
        let turned = views
            .states
            .values()
            .flatten()
            .filter(|s| s.rotation_t > 0.0)
            .count();
        eprintln!("vent fans with flow: {fans_turning}, animated decorative states: {turned}");
        assert!(fans_turning > 0, "the generator feeds the vents");
        assert!(turned > 0, "animated states advanced");
    }

    /// Items far from the view are left out, and what remains is what a
    /// frame with all of them shows there.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn what_is_out_of_sight_is_not_drawn() {
        let (install, prefabs) = vanilla();
        let path = CaseInsensitiveResolver::new()
            .resolve(&install.root.join("Content/Submarines/Berilia.sub"))
            .expect("Berilia")
            .path;
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, abyssal_sim::sim::SimOptions::default());
        sim.tick();
        let (no_turrets, no_projectiles) = (HashMap::default(), HashMap::default());
        let inputs = FrameInputs {
            bodies: &[],
            doors: &[],
            controlled: None,
            interaction: None,
            time: 0.0,
            held: &[],
            turrets: &no_turrets,
            projectiles: &no_projectiles,
            debug_wiring: false,
            fresh: true,
            view_centre: [0.0; 2],
            focus: &[],
            pull: None,
        };
        let mut names: Vec<PathBuf> = Vec::new();
        let mut draw = |view: Option<[f32; 4]>| {
            let mut views = ItemViews::new(&world, &prefabs, None);
            views.view = view;
            let frame = views.frame(&sim, &prefabs, &inputs, &mut |p| {
                let known = names.iter().position(|r| r == p);
                known.unwrap_or_else(|| {
                    names.push(p.to_path_buf());
                    names.len() - 1
                }) as u32
            });
            (frame.back, frame.front)
        };
        let all = draw(None);
        let seen = |s: &CharacterSprite, [l, t, w, h]: [f32; 4]| {
            let (q, p) = (&s.sprite, s.sprite.pivot);
            let far = [0, 1].map(|k| q.offset[k].abs().max((q.offset[k] + q.size[k]).abs()));
            let r = far[0].hypot(far[1]);
            p[0] + r >= l && p[0] - r <= l + w && p[1] - r <= t && p[1] + r >= t - h
        };
        let hulls = sim.snapshot().hulls;
        assert!(hulls.len() > 20, "{}", hulls.len());
        let (mut most, mut least) = (0, usize::MAX);
        for x in (-6000..=6000).step_by(1500) {
            let view = [x as f32, 300.0, 960.0, 540.0];
            let near = draw(Some(view));
            for (all, near) in [(&all.0, &near.0), (&all.1, &near.1)] {
                let of = |list: &[CharacterSprite]| -> Vec<CharacterSprite> {
                    list.iter().filter(|s| seen(s, view)).cloned().collect()
                };
                assert_eq!(
                    of(all),
                    of(near),
                    "the same is seen from {x} on, in the same order"
                );
            }
            let drawn = near.0.len() + near.1.len();
            (most, least) = (most.max(drawn), least.min(drawn));
        }
        let whole = all.0.len() + all.1.len();
        eprintln!("of {whole} sprites {least} to {most} drawn");
        assert!(least < whole / 2, "{least} of {whole}");
    }

    /// Humpback's turrets are drawn per frame with their rail and barrel
    /// at the simulated rotation and a searchlight each (`turrets.md`
    /// §13); its labels have texts (`misc-item-components.md` §6).
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn humpback_turrets_and_labels_draw() {
        let (install, prefabs) = vanilla();
        let path = CaseInsensitiveResolver::new()
            .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
            .expect("Humpback")
            .path;
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, abyssal_sim::sim::SimOptions::default());
        sim.tick();
        let mut turrets =
            crate::view::turrets::TurretViews::new(&world, &prefabs, &mut |_| Some(1), Some(0));
        turrets.tick(&mut sim, &[], 1.0 / 60.0, None);
        assert!(turrets.poses().len() >= 3, "{}", turrets.poses().len());
        let lights = turrets.lights(&prefabs, &[], 0.0);
        assert!(lights.len() >= 2, "coilgun searchlights: {}", lights.len());
        assert!(lights.iter().all(|l| l.behind_subs && !l.cast_shadows));
        // The coilguns' cones start at the item (texture origin 0, 0.5).
        assert!(lights.iter().filter(|l| l.origin == [0.0, 0.5]).count() >= 2);
        let mut views = ItemViews::new(&world, &prefabs, None);
        let no_bodies = Vec::new();
        let projectiles = HashMap::default();
        let mut registered = Vec::new();
        let frame = views.frame(
            &sim,
            &prefabs,
            &FrameInputs {
                bodies: &no_bodies,
                doors: &[],
                controlled: None,
                interaction: None,
                time: 0.0,
                held: &[],
                turrets: turrets.poses(),
                projectiles: &projectiles,
                debug_wiring: false,
                fresh: true,
                view_centre: [0.0; 2],
                focus: &[],
                pull: None,
            },
            &mut |p| match registered.iter().position(|r| r == p) {
                Some(i) => i as u32,
                None => {
                    registered.push(p.to_path_buf());
                    registered.len() as u32 - 1
                }
            },
        );
        let turret_texture = registered
            .iter()
            .position(|p| p.ends_with("Content/Items/Weapons/Turrets.png"))
            .expect("turret texture registered") as u32;
        let parts = frame
            .back
            .iter()
            .chain(&frame.front)
            .filter(|s| s.texture == turret_texture)
            .count();
        // Coilguns and the railgun: base, rail and barrel each.
        assert!(parts >= 9, "turret parts: {parts}");
        // Their searchlights are not among the items' own lights: a second,
        // unturned beam lit the hull's edge beside the turret.
        views.set_lights(&prefabs, &[], &mut |_| Some((1, [0.0; 4])), Some(0));
        let own = views.light_frame(
            &sim,
            &prefabs,
            &lights::LightInputs {
                characters: &[],
                alpha: 0.0,
                time: 0.0,
                tick: sim.ticks(),
                view: [-1e5, 1e5, 2e5, 2e5],
            },
        );
        let barrels: Vec<[f32; 2]> = turrets
            .lights(&prefabs, &[], 0.0)
            .iter()
            .map(|l| l.position)
            .collect();
        assert!(
            own.lights
                .iter()
                .all(|l| !(l.behind_subs && barrels.contains(&l.position)))
        );
        assert!(own.lights.iter().all(|l| l.origin != [0.0, 0.5]));
        // A projectile is drawn at the pose the simulation reports for it
        // (`projectiles.md` client drawing), turned by its body angle.
        let spear = sim
            .spawn_item_at("spear", [500.0, 0.0], Some(0))
            .expect("spear");
        let spear_prefab = &prefabs.items[sim.item_draw_state(spear).expect("state").prefab];
        let spear_texture = spear_prefab
            .sprite
            .as_ref()
            .and_then(|s| s.texture.clone())
            .expect("spear sprite");
        let projectiles = HashMap::from_iter([(spear, ([640.0, -30.0], 0.5))]);
        let frame = views.frame(
            &sim,
            &prefabs,
            &FrameInputs {
                bodies: &no_bodies,
                doors: &[],
                controlled: None,
                interaction: None,
                time: 0.0,
                held: &[],
                turrets: turrets.poses(),
                projectiles: &projectiles,
                debug_wiring: false,
                fresh: true,
                view_centre: [0.0; 2],
                focus: &[],
                pull: None,
            },
            &mut |p| match registered.iter().position(|r| r == p) {
                Some(i) => i as u32,
                None => {
                    registered.push(p.to_path_buf());
                    registered.len() as u32 - 1
                }
            },
        );
        let id = registered
            .iter()
            .position(|p| p.as_path() == spear_texture.as_ref())
            .expect("spear texture") as u32;
        // An item whose state reports a body is drawn at the body pose;
        // otherwise at the projectile pose.
        let st = sim.item_draw_state(spear).expect("state");
        let (at, angle) = match st.body {
            Some(b) => {
                let o = world.submarines[0].position;
                ([o[0] + b.position[0], o[1] + b.position[1]], b.rotation)
            }
            None => ([640.0, -30.0], 0.5),
        };
        let drawn = frame
            .back
            .iter()
            .chain(&frame.front)
            .find(|s| s.texture == id && s.sprite.pivot == at)
            .unwrap_or_else(|| panic!("spear drawn at its pose: {st:?}"));
        assert!((drawn.sprite.rotation + angle).abs() < 1e-6);
        let labels = crate::view::labels::LabelViews::new(
            &world,
            &prefabs,
            &abyssal_l10n::TextStore::default(),
            None,
        );
        assert!(format!("{labels:?}").contains("labels"));
    }
}
