// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character draw lists for the world renderer.
//!
//! Rules: docs/specs/character-rendering.md — passes §3, depth §4.2, limb
//! draw §5, deformable sprites §6, interpolation §8, culling §9,
//! silhouettes §10.1, per-tick visual update §12, heads §13. Design:
//! ADR 0015. The client keeps per-character visual state (layer, head,
//! random colours, deformation instances, dead colour timers) keyed by
//! game id, updates it once per simulation tick and turns the snapshot into
//! a [`CharacterFrame`] every frame.
//!
//! Worn items (§5.5 step 4, §5.6, §5.7) and held items (§4.4, at the pose
//! the simulation placed them) are drawn; see `characters/worn.rs`.
//!
//! Not drawn yet (hooks): conditional sprites (no conditionals
//! are evaluated, so they count as inactive), decorative sprites on limbs
//! (§5.8), the simple physics outline (§3.2), front overlays (§11) and the
//! highlight map (§10.3).

use abyssal_core::collections::{HashMap, HashSet};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::appearance::{
    AttachmentKind, ConditionalSprite, HeadChoice, HeadLooks, LimbSprite, RagdollAppearance,
    WearableSprite,
};
use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_content::characters::{LimbType, RagdollParams};
use abyssal_content::prefabs::item::ItemPrefab;
use abyssal_content::status_effects::{Comparison, LogicOp};
use abyssal_core::perlin::NoiseMap;
use abyssal_core::random::{MtRandom, range_i32};
use abyssal_render::world::characters::{
    CharacterFrame, CharacterSprite, ClipShape, DeformMesh, FRAME_TEXTURE_BASE, GeneratedTexture,
    MeshInstance, SpriteMode,
};
use abyssal_render::world::{WorldLight, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::lights::LightView;
use abyssal_sim::sim::presentation::SkinLook;
use abyssal_sim::sim::{CharacterSnapshot, LimbSnapshot};
use abyssal_ui::screens::new_game::{CrewArt, HeadPainter};

use super::deform::{Deformation, combine};
use super::items::anim::{self, DecoState};

mod limb_lights;
pub mod places;
mod portrait;
mod worn;
pub use limb_lights::LightInputs;
use worn::{HeldDraw, Worn, WornSprite};

/// Seconds between two looks at the afflictions.
const SKIN_INTERVAL: f32 = 0.5;
/// The wearable depth step `s` (§5.5).
pub const STEP: f32 = 0.000_001;
/// Base of the per-character layer (§4.2).
const LAYER_BASE: f32 = 0.1;
/// Layer per other character.
const LAYER_PER_CHARACTER: f32 = 0.001;
/// Depth of a limb that inherits another limb's depth, relative to it.
const INHERITED_DEPTH: f32 = -0.000_000_1;
/// Silhouettes are drawn above this zoom (§10.1).
pub const SILHOUETTE_ZOOM: f32 = 0.5;

/// Depths and draw order of a character's limbs (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct LimbLayers {
    /// Final depth per limb; `None` for limbs without an active sprite.
    pub depths: Vec<Option<f32>>,
    /// Added to every depth while the character sits, climbs or is inside
    /// something (§4.3).
    pub offset: f32,
    /// Limb indices in draw order (back first).
    pub order: Vec<usize>,
}

impl LimbLayers {
    /// The depth a limb is drawn at.
    pub fn depth(&self, limb: usize) -> Option<f32> {
        self.depths
            .get(limb)
            .copied()
            .flatten()
            .map(|d| d + self.offset)
    }
}

/// Assigns limb depths: `default_depths` are the XML depths of each limb's
/// active sprite (`None` without one), `inherit` the limb whose depth a limb
/// takes (`inheritlimbdepth`), `others` the number of other characters
/// alive when this one was built.
pub fn limb_layers(
    default_depths: &[Option<f32>],
    inherit: &[Option<usize>],
    others: usize,
) -> LimbLayers {
    let start = LAYER_BASE + LAYER_PER_CHARACTER * others as f32;
    let inc = (0.000_05f32).min(0.0009 / default_depths.len().max(1) as f32);
    let mut sorted: Vec<usize> = (0..default_depths.len())
        .filter(|&i| default_depths[i].is_some())
        .collect();
    sorted.sort_by(|&a, &b| {
        default_depths[a]
            .unwrap_or(0.0)
            .total_cmp(&default_depths[b].unwrap_or(0.0))
    });
    let mut depths = vec![None; default_depths.len()];
    for (rank, &i) in sorted.iter().enumerate() {
        depths[i] = Some(start + rank as f32 * inc);
    }
    for (i, from) in inherit.iter().enumerate() {
        if let (Some(from), Some(_)) = (from, depths[i])
            && let Some(Some(d)) = depths.get(*from)
        {
            depths[i] = Some(d + INHERITED_DEPTH);
        }
    }
    sorted.reverse();
    LimbLayers {
        depths,
        offset: 0.0,
        order: sorted,
    }
}

/// A byte colour multiply with truncation (`world-rendering.md` §1.2).
fn mul(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| ((u32::from(a[i]) * u32::from(b[i])) / 255) as u8)
}

fn unit(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// The three colours a limb draws with (§5.3), 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimbColors {
    /// Tinted colour (base sprite, plain conditional sprites).
    pub color: [f32; 4],
    /// Untinted colour (damaged overlay).
    pub untinted: [f32; 4],
    /// Brightness only (wearables).
    pub blank: [f32; 4],
}

/// Inputs of the limb colour (§5.3) that do not come from the sprite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorInputs {
    /// The limb's random colour.
    pub random: Option<[u8; 4]>,
    /// Ragdoll `color`.
    pub ragdoll: [u8; 4],
    /// Skin colour of characters with info.
    pub skin: Option<[u8; 4]>,
    /// Tint of the head (only given for it) and of the body, their alpha
    /// is the strength.
    pub tints: [[u8; 4]; 2],
    /// Burn overlay strength 0..1.
    pub burn: f32,
    /// Dead colour progress (timer ÷ time), 0 when alive.
    pub dead: f32,
    /// Limb alpha.
    pub alpha: f32,
    /// Seconds left of a severed limb's fade.
    pub fade_left: Option<f32>,
    /// Override colour (silhouettes, highlight).
    pub override_color: Option<[f32; 4]>,
}

/// The colour pipeline of §5.3.
pub fn limb_colors(params: &LimbSprite, inputs: &ColorInputs) -> LimbColors {
    let base = inputs.random.unwrap_or(params.color);
    let mut tinted = base;
    if !params.ignore_tint {
        tinted = mul(tinted, inputs.ragdoll);
        if let Some(skin) = inputs.skin {
            tinted = mul(tinted, skin);
        }
        for t in inputs.tints {
            let k = u32::from(t[3]);
            let to = [t[0], t[1], t[2], 255];
            tinted = std::array::from_fn(|i| {
                let (a, b) = (u32::from(tinted[i]), u32::from(to[i]));
                ((a * (255 - k) + b * k) / 255) as u8
            });
        }
    }
    let burn = if params.ignore_tint { 0.0 } else { inputs.burn };
    let brightness = (1.0 - burn).max(0.2);
    let bright = |c: [u8; 4]| {
        let f = unit(c);
        [
            f[0] * brightness,
            f[1] * brightness,
            f[2] * brightness,
            f[3],
        ]
    };
    let mut color = bright(tinted);
    let mut untinted = bright(base);
    let mut blank = [brightness, brightness, brightness, 1.0];
    if inputs.dead > 0.0 {
        let dead = unit(params.dead_color);
        let t = inputs.dead.clamp(0.0, 1.0);
        let lerp = |c: [f32; 4]| std::array::from_fn(|i| c[i] + (dead[i] - c[i]) * t);
        color = lerp(color);
        untinted = lerp(untinted);
    }
    if let Some(o) = inputs.override_color {
        color = o;
        untinted = o;
        blank = o;
    }
    // Matches original behaviour: only the alpha is scaled.
    color[3] *= inputs.alpha;
    blank[3] *= inputs.alpha;
    if let Some(left) = inputs.fade_left
        && left < 1.0
    {
        let k = left.max(0.0);
        color[3] *= k;
        untinted[3] *= k;
    }
    LimbColors {
        color,
        untinted,
        blank,
    }
}

/// Inputs of one sprite quad.
struct Quad {
    texture: u32,
    position: [f32; 2],
    /// Rotation as submitted to the batch (clockwise on screen).
    rotation: f32,
    src: [f32; 4],
    /// Pixel origin, already mirrored when the limb flipped.
    origin: [f32; 2],
    scale: [f32; 2],
    flip: [bool; 2],
    color: [f32; 4],
    depth: f32,
    mode: SpriteMode,
    mask: Option<u32>,
}

fn quad(q: Quad) -> CharacterSprite {
    let [x, y, w, h] = q.src;
    let mut src = [x, y, w, h];
    if q.flip[0] {
        src[0] = x + w;
        src[2] = -w;
    }
    if q.flip[1] {
        src[1] = y + h;
        src[3] = -h;
    }
    CharacterSprite {
        texture: q.texture,
        mask: q.mask,
        depth: q.depth,
        sprite: WorldSprite {
            pivot: q.position,
            offset: [-q.origin[0] * q.scale[0], -q.origin[1] * q.scale[1]],
            size: [w * q.scale[0], h * q.scale[1]],
            rotation: q.rotation,
            light: 0.0,
            src,
            color: q.color,
            body: 0.0,
            pad: [0.0, q.mode.value(), 0.0],
        },
    }
}

/// A part drawn with another shading. Clipped parts keep theirs: the clip
/// replaces the effect of the batch.
fn in_mode(mut s: CharacterSprite, mode: SpriteMode) -> CharacterSprite {
    if s.sprite.pad[1] != SpriteMode::Clip.value() {
        s.sprite.pad[1] = mode.value();
        s.mask = None;
    }
    s
}

/// `s` cut by the shape of `clipper`, a sprite worn on the same limb
/// (§5.6).
fn clip_by(s: &mut CharacterSprite, clipper: &CharacterSprite, grids: &mut Vec<[f32; 2]>) {
    let c = &clipper.sprite;
    let shape = ClipShape {
        offset: c.offset,
        size: c.size,
        src: c.src,
        rotation: c.rotation,
    };
    s.mask = Some(clipper.texture);
    s.sprite.pad[1] = SpriteMode::Clip.value();
    s.sprite.pad[2] = shape.store(grids) as f32;
}

/// What a species looks like, shared by its characters.
#[derive(Debug)]
struct Art {
    ragdoll: RagdollParams,
    looks: RagdollAppearance,
    head: Option<HeadLooks>,
    /// Max body extent per limb in px (§9).
    extents: Vec<f32>,
    deformable: bool,
    /// A husk: its head shows the husk overlay.
    husk: bool,
}

impl Art {
    /// `appendages`: the husk afflictions whose limbs have grown on the
    /// body, after those of the species (`afflictions.md` §7.2.1).
    fn build(prefabs: &CharacterPrefabs, species: &str, appendages: &[String]) -> Option<Self> {
        let prefab = prefabs.get(species)?;
        let mut ragdoll = prefabs.scaled_ragdoll(species)?;
        for a in appendages {
            let Some((appendage, at)) = prefabs.husk_appendage(species, a) else {
                continue;
            };
            let grown = appendage.fit(&ragdoll.limbs, at, &|_| false);
            ragdoll.limbs.extend(grown.limbs.into_iter().map(|l| l.0));
            ragdoll.joints.extend(grown.joints);
        }
        let variant_texture = prefab.variant.as_ref().and_then(|v| v.texture.as_deref());
        let looks = RagdollAppearance::read(&prefab.element, &ragdoll, variant_texture);
        for e in &looks.errors {
            tracing::warn!("character {species}: {e}");
        }
        // A husk has the head of the one it was (`character-params.md` §4.4 step 7).
        let person = { prefab.non_husked.as_deref() }.and_then(|s| prefabs.get(s));
        let heads = |p: &CharacterPrefab| HeadLooks::read(&p.element);
        let head = (prefab.params.humanoid && prefab.has_character_info)
            .then(|| heads(prefab).or_else(|| person.and_then(heads)))
            .flatten();
        let extents = ragdoll
            .limbs
            .iter()
            .map(|l| {
                let k = l.scale * ragdoll.limb_scale;
                ((l.width.max(l.height)) / 2.0 + l.radius).max(1.0) * k
            })
            .collect();
        let deformable = looks.limbs.iter().any(|l| l.deformable.is_some());
        Some(Self {
            ragdoll,
            looks,
            head,
            extents,
            deformable,
            husk: prefab.params.husk,
        })
    }

    fn limb_of_type(&self, t: LimbType) -> Option<usize> {
        self.ragdoll.limbs.iter().position(|l| l.limb_type == t)
    }
}

/// Resolved textures and source rect of a limb.
#[derive(Debug, Clone, Default)]
struct LimbTextures {
    base: Option<u32>,
    mask: Option<u32>,
    /// The tint mask with the husk's cut-off in its alpha.
    cut_mask: Option<u32>,
    /// `<damagedsprite>`: texture and source rect.
    damaged: Option<(u32, [f32; 4])>,
    /// Active sprite source rect (whole texture resolved, head cell applied).
    src: [f32; 4],
}

/// A limb's look while one of its exclusive conditional sprites is active
/// (§4.1), e.g. a dead moloch.
#[derive(Debug, Clone)]
struct OtherLook {
    limb: usize,
    /// Index among the limb's conditional sprites.
    conditional: usize,
    texture: Option<u32>,
    src: [f32; 4],
    /// Its own deformations.
    deforms: Vec<usize>,
    active: bool,
}

/// A decorative sprite on a limb (§5.8): rotors, glows.
#[derive(Debug, Clone)]
struct Decoration {
    limb: usize,
    /// Index among the limb's decorative sprites.
    index: usize,
    texture: u32,
    src: [f32; 4],
    state: DecoState,
    /// Where the animation is now: px (Y up), clockwise rad, factors.
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
}

/// A head attachment ready to draw.
#[derive(Debug, Clone)]
struct Attachment {
    kind: AttachmentKind,
    texture: Option<u32>,
    sprite: WearableSprite,
}

/// Per-character visual state.
#[derive(Debug)]
struct Visual {
    art: Arc<Art>,
    species: String,
    /// The appendages it has grown.
    grown: Vec<String>,
    layers: LimbLayers,
    head: Option<HeadChoice>,
    textures: Vec<LimbTextures>,
    /// "Other" wearables of the head limb in drawing order (§13.4).
    attachments: Vec<Attachment>,
    /// The "hair with hat" sprites drawn instead of hidden hair (§13.3,
    /// §5.5 step 3c).
    hair_with_hat: Vec<Attachment>,
    random: Vec<Option<[u8; 4]>>,
    deforms: Vec<Deformation>,
    limb_deforms: Vec<Vec<usize>>,
    /// The exclusive conditional sprites, in document order.
    others: Vec<OtherLook>,
    decorations: Vec<Decoration>,
    dead: Vec<f32>,
    /// What afflictions change (§5.3, §5.5), and the time to the next
    /// look at them (s).
    skin: SkinLook,
    skin_timer: f32,
    /// It was dead at the last look.
    skin_final: bool,
    /// The husk and the herpes overlay of the head (§5.5 steps 3a, 3b).
    husk: Option<Attachment>,
    herpes: Option<Attachment>,
    visible: bool,
    /// Lights on the limbs with their files.
    lights: Vec<limb_lights::LightArt>,
}

impl Visual {
    /// The first active exclusive conditional sprite of a limb that `wanted`
    /// accepts (§4.1).
    fn other_look(
        &self,
        limb: usize,
        wanted: impl Fn(&ConditionalSprite) -> bool,
    ) -> Option<(&OtherLook, &ConditionalSprite)> {
        self.others
            .iter()
            .filter(|o| o.active && o.limb == limb)
            .filter_map(|o| {
                let def = self.art.looks.limbs[limb].conditionals.get(o.conditional)?;
                Some((o, def))
            })
            .find(|(_, def)| wanted(def))
    }

    /// The limb draws as a mesh now.
    fn is_mesh(&self, limb: usize) -> bool {
        self.art.looks.limbs[limb].deformable.is_some()
            || self.other_look(limb, |c| c.deformable.is_some()).is_some()
    }
}

/// The view rectangle in world units (§9).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewRect {
    /// Left edge.
    pub left: f32,
    /// Right edge.
    pub right: f32,
    /// Top edge (Y up).
    pub top: f32,
    /// Height.
    pub height: f32,
}

impl ViewRect {
    /// The rectangle a camera sees on a screen of `size`.
    pub fn of(camera: &abyssal_render::world::Camera, size: (u32, u32)) -> Self {
        let w = size.0 as f32 / camera.zoom;
        let h = size.1 as f32 / camera.zoom;
        Self {
            left: camera.position[0] - w / 2.0,
            right: camera.position[0] + w / 2.0,
            top: camera.position[1] + h / 2.0,
            height: h,
        }
    }

    /// Whether a point within `e` of the rectangle is near the view.
    pub fn near(&self, p: [f32; 2], e: f32) -> bool {
        p[0] >= self.left - e
            && p[0] <= self.right + e
            && p[1] >= self.top - self.height - e
            && p[1] <= self.top + e
    }
}

/// Whether conditions hold for a limb of a character, or for all of it.
type Holds<'a> = dyn Fn(EntityId, Option<usize>, &[Comparison], LogicOp) -> bool + 'a;

/// What the frame builder needs besides the snapshot.
pub struct FrameInputs<'a> {
    /// Characters in list order.
    pub characters: &'a [CharacterSnapshot],
    /// Fixed-update accumulator fraction (§8).
    pub alpha: f32,
    /// How a character's afflictions make it look.
    pub skin: &'a dyn Fn(EntityId) -> Option<SkinLook>,
    /// It cannot be seen (cloaking).
    pub invisible: &'a dyn Fn(EntityId) -> bool,
    /// Simulation ticks since the last frame (visual updates, §12).
    pub ticks: u32,
    /// Tick length.
    pub dt: f32,
    /// View.
    pub view: ViewRect,
    /// Camera zoom.
    pub zoom: f32,
    /// Ambient light of a hull by id (0–1), for silhouettes.
    pub hull_ambient: &'a dyn Fn(EntityId) -> Option<[f32; 4]>,
    /// Item prefabs, for worn and held items (`snapshot.worn`/`held`).
    pub items: &'a [Arc<ItemPrefab>],
    /// The character the controlled one focuses: highlighted, and it does
    /// not hide glows (`world-rendering.md` §4.5).
    pub focused: Option<EntityId>,
    /// The lights on limbs; `None` draws none.
    pub lights: Option<LightInputs<'a>>,
    /// Conditions of a sprite hold for a limb, or for the whole character.
    pub holds: &'a Holds<'a>,
}

/// Where a limb's parts go.
#[derive(Default)]
struct Parts {
    mesh: Option<DeformMesh>,
    sprites: Vec<CharacterSprite>,
    /// Depths of the worn item sprites drawn (held item depth, §4.4).
    worn_depths: Vec<f32>,
}

/// The part of a texture that a limb shows.
#[derive(Debug, Clone, PartialEq)]
pub struct LimbFile {
    /// The texture.
    pub path: Arc<Path>,
    /// Its size.
    pub size: [f32; 2],
    /// The part: left, top, width, height.
    pub source: [f32; 4],
}

/// Maps a content path to a real file.
pub type ResolvePath = Box<dyn Fn(&str) -> Option<PathBuf> + Send>;

/// Builds character draw lists frame by frame.
pub struct CharacterViews {
    resolve: ResolvePath,
    textures: Vec<Arc<Path>>,
    /// By the path as text: hashing a `Path` walks its parts, and every
    /// sprite of every frame asks.
    texture_ids: HashMap<OsString, u32>,
    dims: HashMap<u32, Option<[f32; 2]>>,
    art: HashMap<(String, Vec<String>), Option<Arc<Art>>>,
    visuals: HashMap<EntityId, Visual>,
    warned: HashSet<String>,
    /// Masks made from two files ([`Self::cut_mask`]).
    generated: Vec<GeneratedTexture>,
    /// Light sources on limbs of the last frame.
    lights: Vec<WorldLight>,
    /// The focused character's sprites of the last frame.
    focus: Vec<CharacterSprite>,
    /// What characters sit in, climb or are inside of.
    places: HashMap<EntityId, places::Place>,
    /// The lights of held items.
    held_lights: Vec<LightView>,
    /// Paints the heads of people for the interface.
    faces: RefCell<HeadPainter>,
}

impl std::fmt::Debug for CharacterViews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharacterViews")
            .field("textures", &self.textures.len())
            .field("characters", &self.visuals.len())
            .finish_non_exhaustive()
    }
}

/// The tags of a sprite-tag file name: the parts between `[` and `]`.
fn bracket_tags(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = name;
    while let Some(start) = rest.find('[') {
        let Some(len) = rest[start + 1..].find(']') else {
            break;
        };
        out.push(rest[start + 1..start + 1 + len].to_owned());
        rest = &rest[start + 2 + len..];
    }
    out
}

/// Sprite tags of a humanoid (§13.1): the candidate files next to the head
/// texture, sorted by file name ignoring case (decision D1), the first one.
fn sprite_tags(head_texture: &Path) -> Vec<String> {
    let (Some(dir), Some(stem)) = (head_texture.parent(), head_texture.file_stem()) else {
        return Vec::new();
    };
    let stem = stem.to_string_lossy();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && n.to_ascii_lowercase().ends_with(".png"))
        .filter(|n| {
            let without = &n[..n.len() - 4];
            without.split('[').next() == Some(stem.as_ref())
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
        .first()
        .map(|n| bracket_tags(&n[..n.len() - 4]))
        .unwrap_or_default()
}

impl CharacterViews {
    /// `resolve` maps a content path to a real file.
    pub fn new(resolve: ResolvePath) -> Self {
        Self {
            resolve,
            textures: Vec::new(),
            texture_ids: HashMap::default(),
            dims: HashMap::default(),
            art: HashMap::default(),
            visuals: HashMap::default(),
            warned: HashSet::default(),
            generated: Vec::new(),
            lights: Vec::new(),
            focus: Vec::new(),
            places: HashMap::default(),
            held_lights: Vec::new(),
            faces: RefCell::new(HeadPainter::new(None, portrait::PORTRAITS)),
        }
    }

    /// The interface shows people with what `art` knows of heads.
    #[must_use]
    pub fn with_faces(mut self, art: Option<Arc<CrewArt>>) -> Self {
        self.faces = RefCell::new(HeadPainter::new(art, portrait::PORTRAITS));
        self
    }

    /// The light sources on limbs found by the last [`Self::frame`].
    pub fn take_lights(&mut self) -> Vec<WorldLight> {
        std::mem::take(&mut self.lights)
    }

    /// The sprites of the focused character of the last [`Self::frame`],
    /// for the highlight map.
    pub fn take_focus(&mut self) -> Vec<CharacterSprite> {
        std::mem::take(&mut self.focus)
    }

    /// Registers a texture file of this frame's list (items drawn per
    /// frame share it, `view/items`): its frame texture id.
    pub fn register_texture(&mut self, path: &Path) -> u32 {
        self.texture_id(path)
    }

    /// What a character's limbs show: the file, its size and the part of it, by limb. Known after a [`Self::frame`]
    /// with the character.
    pub fn limb_sprites(&mut self, id: EntityId) -> Vec<Option<LimbFile>> {
        let Some(v) = self.visuals.get(&id) else {
            return Vec::new();
        };
        let all: Vec<_> = v.textures.iter().map(|t| (t.base, t.src)).collect();
        all.into_iter()
            .map(|(base, source)| {
                let base = base?;
                let size = self.texture_dims(base)?;
                let i = base.checked_sub(FRAME_TEXTURE_BASE)? as usize;
                Some(LimbFile {
                    path: Arc::clone(self.textures.get(i)?),
                    size,
                    source,
                })
            })
            .collect()
    }

    /// The frame texture list so far.
    pub fn textures(&self) -> &[Arc<Path>] {
        &self.textures
    }

    fn texture_id(&mut self, path: &Path) -> u32 {
        if let Some(&id) = self.texture_ids.get(path.as_os_str()) {
            return id;
        }
        let id = FRAME_TEXTURE_BASE + self.textures.len() as u32;
        self.textures.push(Arc::from(path));
        self.texture_ids.insert(path.as_os_str().to_owned(), id);
        id
    }

    /// Texture size, read from the file header once.
    fn texture_dims(&mut self, id: u32) -> Option<[f32; 2]> {
        let path = self
            .textures
            .get(id.checked_sub(FRAME_TEXTURE_BASE)? as usize)?
            .clone();
        *self.dims.entry(id).or_insert_with(|| {
            image::image_dimensions(path.as_ref())
                .ok()
                .map(|(w, h)| [w as f32, h as f32])
        })
    }

    /// A tint mask with the cut-off of a husk mask in its alpha: the husk
    /// mask repeats texel for texel over the mask's sheet (§5.4). Made once
    /// per pair of files.
    fn cut_mask(&mut self, mask: u32, cut: u32) -> Option<u32> {
        let path = |id: u32| {
            let i = id.checked_sub(FRAME_TEXTURE_BASE)? as usize;
            self.textures.get(i).cloned()
        };
        let (mask, cut) = (path(mask)?, path(cut)?);
        let key = PathBuf::from(format!("cut:{}:{}", mask.display(), cut.display()));
        if !self.texture_ids.contains_key(key.as_os_str()) {
            let read = |p: &Path| {
                image::open(p)
                    .map_err(|e| tracing::warn!("{}: {e}", p.display()))
                    .ok()
                    .map(image::DynamicImage::into_rgba8)
            };
            let (mut mask, cut) = (read(&mask)?, read(&cut)?);
            let (w, h) = cut.dimensions();
            for (x, y, p) in mask.enumerate_pixels_mut() {
                p.0[3] = cut.get_pixel(x % w.max(1), y % h.max(1)).0[0];
            }
            let size = [mask.width(), mask.height()];
            self.generated.push(GeneratedTexture {
                key: Arc::from(key.as_path()),
                size,
                rgba: Arc::new(mask.into_raw()),
                version: 1,
            });
        }
        Some(self.texture_id(&key))
    }

    /// Resolves a content path; `None` (logged once) when missing.
    fn resolve_texture(&mut self, raw: &str, tags: &[String]) -> Option<u32> {
        if raw.trim().is_empty() {
            return None;
        }
        let mut path = (self.resolve)(raw);
        if !tags.is_empty()
            && let Some(stem) = raw
                .strip_suffix(".png")
                .or_else(|| raw.strip_suffix(".PNG"))
        {
            let tagged: String = tags.iter().map(|t| format!("[{t}]")).collect();
            if let Some(p) = (self.resolve)(&format!("{stem}{tagged}.png")) {
                path = Some(p);
            }
        }
        match path {
            Some(p) => Some(self.texture_id(&p)),
            None => {
                if self.warned.insert(raw.to_owned()) {
                    tracing::warn!("character texture not found: {raw}");
                }
                None
            }
        }
    }

    fn art(
        &mut self,
        prefabs: &CharacterPrefabs,
        species: &str,
        appendages: &[String],
    ) -> Option<Arc<Art>> {
        self.art
            .entry((species.to_lowercase(), appendages.to_vec()))
            .or_insert_with(|| Art::build(prefabs, species, appendages).map(Arc::new))
            .clone()
    }

    /// The lights of the held items for the next frame
    /// (`Simulation::lights_of`).
    pub fn set_held_lights(&mut self, lights: Vec<LightView>) {
        self.held_lights = lights;
    }

    /// The glow sprites on a held item (`light-component.md` §9.4), the last
    /// light first.
    fn glows(&mut self, item: EntityId, prefab: &ItemPrefab, scale: f32) -> Vec<worn::GlowDraw> {
        let mine = |v: &&LightView| v.item == item && v.enabled && v.brightness > 0.0;
        let lights: Vec<LightView> = self.held_lights.iter().filter(mine).cloned().collect();
        let mut out = Vec::new();
        for v in lights.iter().rev() {
            let Some(def) = prefab.lights.get(v.light).filter(|d| d.alpha_blend) else {
                continue;
            };
            let Some(sprite) = &def.sprite else { continue };
            let Some(path) = &sprite.texture else {
                continue;
            };
            let texture = self.texture_id(path);
            let mut src = sprite.source;
            if sprite.uses_whole_texture()
                && let Some([w, h]) = self.texture_dims(texture)
            {
                (src[2], src[3]) = (w, h);
            }
            let mut color = unit(v.color);
            color[3] = def.sprite_alpha.unwrap_or(color[3]) * v.brightness;
            out.push(worn::GlowDraw {
                texture,
                src,
                origin: sprite.origin,
                scale: scale * def.sprite_scale,
                color,
            });
        }
        out
    }

    /// The worn sprites per limb and the held items of a character this
    /// frame (§5.6, §4.4).
    fn worn<'a>(
        &mut self,
        art: &Art,
        c: &CharacterSnapshot,
        items: &'a [Arc<ItemPrefab>],
        alpha: f32,
    ) -> Worn<'a> {
        let mut out = Worn {
            limbs: vec![Vec::new(); art.looks.limbs.len()],
            held: Vec::new(),
        };
        let list: Vec<(u32, &'a ItemPrefab)> = c
            .worn
            .iter()
            .filter_map(|w| Some((w.slot, &**items.get(w.prefab)?)))
            .collect();
        let slots = c
            .worn
            .iter()
            .filter(|w| items.get(w.prefab).is_some())
            .map(|w| w.slots);
        for (k, (&(slot, prefab), slots)) in list.iter().zip(slots).enumerate() {
            for s in prefab.worn_parts(slots).flat_map(|w| &w.sprites) {
                let Some(limb) = s.limb.and_then(|t| art.limb_of_type(t)) else {
                    continue;
                };
                if limb >= out.limbs.len() || worn::hidden_by_item(s, k, &list) {
                    continue;
                }
                let texture = s.texture.as_ref().map(|p| self.texture_id(p));
                let mut src = s.sprite.source;
                if src[2] == 0.0
                    && src[3] == 0.0
                    && let Some(d) = texture.and_then(|t| self.texture_dims(t))
                {
                    src[2] = d[0];
                    src[3] = d[1];
                }
                out.limbs[limb].push(WornSprite {
                    def: s,
                    texture,
                    src,
                    slot,
                    color: prefab.sprite_color,
                });
            }
        }
        for h in &c.held {
            let (Some(pose), Some(prefab)) = (h.pose, items.get(h.prefab)) else {
                continue;
            };
            let Some(sprite) = &prefab.sprite else {
                continue;
            };
            let Some(path) = &sprite.texture else {
                continue;
            };
            let texture = self.texture_id(path);
            let mut src = sprite.source;
            if sprite.uses_whole_texture()
                && let Some(d) = self.texture_dims(texture)
            {
                src[2] = d[0];
                src[3] = d[1];
            }
            // Held items glide between placements like the limbs holding
            // them; worn holdables were teleported (prev = current)
            // (`item-sprites.md` §6.10 step 3–4).
            let mut pose = pose;
            pose.position = [
                lerp(pose.prev_position[0], pose.position[0], alpha),
                lerp(pose.prev_position[1], pose.position[1], alpha),
            ];
            pose.angle = lerp_angle(pose.prev_angle, pose.angle, alpha);
            let glows = self.glows(h.id, prefab, h.scale);
            out.held.push(HeldDraw {
                glows,
                texture,
                src,
                origin: sprite.origin,
                can_flip_x: sprite.can_flip[0] && prefab.can_flip[0],
                color: prefab.sprite_color,
                scale: h.scale,
                right_hand: h.right_hand,
                worn_depth: h.worn.then_some(sprite.depth),
                pose,
            });
        }
        out
    }

    /// Creates the visual state of a newly seen character.
    fn create(
        &mut self,
        prefabs: &CharacterPrefabs,
        c: &CharacterSnapshot,
        others: usize,
    ) -> Option<Visual> {
        let art = self.art(prefabs, &c.species, &c.appendages)?;
        // The head comes from the character info (`character-info.md` §5);
        // characters without one have none.
        let head = c.info.as_ref().and_then(|i| i.head);
        if head.is_none() && art.head.is_some() {
            tracing::warn!("{} {} has no head of its own", c.species, c.id.0);
        }
        let mut visual = self.create_with(art, c.id, others, head);
        visual.species.clone_from(&c.species);
        visual.grown.clone_from(&c.appendages);
        Some(visual)
    }

    /// [`Self::create`] for a known species with the info's `head`
    /// (`None`: no head attachments, the default head cell).
    fn create_with(
        &mut self,
        art: Arc<Art>,
        id: EntityId,
        others: usize,
        head: Option<HeadChoice>,
    ) -> Visual {
        // Client-side visual randomness (random limb colours,
        // deformations): the unsynced stream stand-in, deterministic per
        // character id (ADR 0015).
        let mut rng = MtRandom::from_u32(u32::from(id.0).wrapping_mul(2_654_435_761));
        let head = head.filter(|h| {
            art.head
                .as_ref()
                .is_some_and(|l| h.preset < l.presets.len())
        });
        let preset = head
            .zip(art.head.as_ref())
            .map(|(choice, looks)| looks.presets[choice.preset].clone());
        let humanoid_path = |raw: &str| match (&art.head, &preset) {
            (Some(looks), Some(p)) => looks.replace_vars(raw, p),
            _ => raw.to_owned(),
        };
        // Sprite tags from the head limb's sprite (§13.1).
        let tags = match (&preset, art.limb_of_type(LimbType::Head)) {
            (Some(_), Some(h)) => art.looks.limbs[h]
                .sprite
                .as_ref()
                .map(|s| humanoid_path(&s.texture))
                .and_then(|raw| (self.resolve)(&raw))
                .map(|p| sprite_tags(&p))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut textures = Vec::with_capacity(art.looks.limbs.len());
        let mut random = Vec::with_capacity(art.looks.limbs.len());
        for (i, limb) in art.looks.limbs.iter().enumerate() {
            let sprite = limb.default_sprite();
            let base = sprite.and_then(|s| self.resolve_texture(&humanoid_path(&s.texture), &tags));
            let mask = limb
                .tint_mask
                .as_ref()
                .and_then(|m| self.resolve_texture(&humanoid_path(m), &tags));
            let mut src = sprite.map_or([0.0; 4], |s| s.source);
            if src[2] == 0.0
                && src[3] == 0.0
                && let Some(dims) = base.and_then(|b| self.texture_dims(b))
            {
                src[2] = dims[0];
                src[3] = dims[1];
            }
            // Head sheet cell (§13.2).
            if let (Some(p), Some(LimbType::Head)) =
                (&preset, art.ragdoll.limbs.get(i).map(|l| l.limb_type))
            {
                src[0] = src[2] * p.sheet_index[0];
                src[1] = src[3] * p.sheet_index[1];
            }
            let damaged = limb.damaged.as_ref().and_then(|s| {
                let texture = self.resolve_texture(&humanoid_path(&s.texture), &tags)?;
                let mut src = s.source;
                if src[2] == 0.0
                    && src[3] == 0.0
                    && let Some(d) = self.texture_dims(texture)
                {
                    src[2..].copy_from_slice(&d);
                }
                Some((texture, src))
            });
            textures.push(LimbTextures {
                base,
                mask,
                cut_mask: None,
                damaged,
                src,
            });
            random.push((!limb.random_colors.is_empty()).then(|| {
                let n = limb.random_colors.len() as i32;
                limb.random_colors[range_i32(&mut rng, 0, n).clamp(0, n - 1) as usize]
            }));
        }
        // Head attachments in drawing order (§13.4).
        let mut attachments = Vec::new();
        if let (Some(choice), Some(looks)) = (head, &art.head) {
            for index in [
                choice.face_attachment,
                choice.beard,
                choice.moustache,
                choice.hair,
            ]
            .into_iter()
            .flatten()
            {
                let Some(a) = looks.attachments.get(index) else {
                    continue;
                };
                for s in &a.sprites {
                    let texture = self.resolve_texture(&humanoid_path(&s.texture), &[]);
                    attachments.push(Attachment {
                        kind: a.kind.clone(),
                        texture,
                        sprite: s.clone(),
                    });
                }
            }
        }
        // "Hair with hat" (§13.3): `replacewhenwearinghat` of the chosen
        // hair indexes the hair list (empty entry first); out of range →
        // the hair itself.
        let mut hair_with_hat = Vec::new();
        if let (Some(choice), Some(looks), Some(p)) = (head, &art.head, &preset)
            && let Some(hair) = choice.hair
            && let Some(replace) = looks
                .attachments
                .get(hair)
                .and_then(|a| a.replace_when_wearing_hat)
        {
            let list = looks.attachment_list(&AttachmentKind::Hair, p);
            let target = usize::try_from(replace)
                .ok()
                .and_then(|r| list.get(r))
                .map_or(Some(hair), |e| e.0);
            if let Some(a) = target.and_then(|t| looks.attachments.get(t)) {
                for s in &a.sprites {
                    let texture = self.resolve_texture(&humanoid_path(&s.texture), &[]);
                    hair_with_hat.push(Attachment {
                        kind: a.kind.clone(),
                        texture,
                        sprite: s.clone(),
                    });
                }
            }
        }
        // Deformation instances; `sync` ≥ 0 shares one per (type, sync).
        let noise = abyssal_core::perlin::noise_map();
        let mut deforms: Vec<Deformation> = Vec::new();
        let mut shared: HashMap<(String, i32), usize> = HashMap::default();
        let limb_deforms = art
            .looks
            .limbs
            .iter()
            .map(|l| {
                l.deformable
                    .iter()
                    .flat_map(|d| &d.deformations)
                    .map(|p| {
                        if p.sync >= 0
                            && let Some(&i) = shared.get(&(p.type_name.clone(), p.sync))
                        {
                            return i;
                        }
                        deforms.push(Deformation::new(p, &mut rng, noise));
                        let i = deforms.len() - 1;
                        if p.sync >= 0 {
                            shared.insert((p.type_name.clone(), p.sync), i);
                        }
                        i
                    })
                    .collect()
            })
            .collect();
        let mut decorations = Vec::new();
        for (limb, l) in art.looks.limbs.iter().enumerate() {
            for (index, d) in l.decorations.iter().enumerate() {
                let Some(texture) = self.resolve_texture(&humanoid_path(&d.look.texture), &tags)
                else {
                    continue;
                };
                let mut src = d.look.source;
                if src[2] == 0.0
                    && src[3] == 0.0
                    && let Some(size) = self.texture_dims(texture)
                {
                    src[2..].copy_from_slice(&size);
                }
                decorations.push(Decoration {
                    limb,
                    index,
                    texture,
                    src,
                    state: DecoState::new(id.0, decorations.len()),
                    offset: [0.0; 2],
                    rotation: 0.0,
                    scale: [1.0; 2],
                });
            }
        }
        // Conditional sprites that take the place of the limb's own.
        let mut other_looks = Vec::new();
        for (limb, l) in art.looks.limbs.iter().enumerate() {
            for (conditional, c) in l.conditionals.iter().enumerate() {
                let own = c.sprite.as_ref();
                let Some(s) = own.or(c.deformable.as_ref().map(|d| &d.sprite)) else {
                    continue;
                };
                if !c.exclusive {
                    continue;
                }
                let texture = self.resolve_texture(&humanoid_path(&s.texture), &tags);
                let mut src = s.source;
                if src[2] == 0.0
                    && src[3] == 0.0
                    && let Some(d) = texture.and_then(|t| self.texture_dims(t))
                {
                    src[2..].copy_from_slice(&d);
                }
                let first = deforms.len();
                for p in c.deformable.iter().flat_map(|d| &d.deformations) {
                    deforms.push(Deformation::new(p, &mut rng, noise));
                }
                other_looks.push(OtherLook {
                    limb,
                    conditional,
                    texture,
                    src,
                    deforms: (first..deforms.len()).collect(),
                    active: false,
                });
            }
        }
        // Overlays of the head (§13.4): the first that fits its tags.
        let mut overlay = |kind: AttachmentKind| {
            let looks = art.head.as_ref()?;
            let index = looks
                .attachment_list(&kind, preset.as_ref()?)
                .into_iter()
                .find_map(|(i, _)| i)?;
            let sprite = looks.attachments.get(index)?.sprites.first()?.clone();
            let texture = self.resolve_texture(&humanoid_path(&sprite.texture), &[]);
            Some(Attachment {
                kind,
                texture,
                sprite,
            })
        };
        let husk = art.husk.then(|| overlay(AttachmentKind::Husk)).flatten();
        let herpes = overlay(AttachmentKind::Herpes);
        if husk.is_some()
            && let Some(h) = art.limb_of_type(LimbType::Head)
            && let (Some(mask), Some(cut)) = (textures[h].mask, &art.looks.limbs[h].husk_mask)
            && let Some(cut) = self.resolve_texture(&humanoid_path(cut), &tags)
        {
            textures[h].cut_mask = self.cut_mask(mask, cut);
        }
        let lights = self.light_art(&art, &tags);
        let default_depths: Vec<Option<f32>> = art
            .looks
            .limbs
            .iter()
            .map(|l| l.params().and(l.default_sprite()).map(|s| s.depth))
            .collect();
        let inherit: Vec<Option<usize>> = art
            .looks
            .limbs
            .iter()
            .map(|l| l.inherit_limb_depth.and_then(|t| art.limb_of_type(t)))
            .collect();
        let layers = limb_layers(&default_depths, &inherit, others);
        Visual {
            layers,
            head,
            textures,
            attachments,
            hair_with_hat,
            random,
            deforms,
            limb_deforms,
            others: other_looks,
            decorations,
            dead: vec![0.0; art.looks.limbs.len()],
            skin: SkinLook::default(),
            skin_timer: 0.0,
            skin_final: false,
            husk,
            herpes,
            visible: false,
            lights,
            art,
            species: String::new(),
            grown: Vec::new(),
        }
    }

    /// The files of the lights on a species' limbs.
    fn light_art(&mut self, art: &Art, tags: &[String]) -> Vec<limb_lights::LightArt> {
        let mut out = Vec::new();
        for (limb, looks) in art.looks.limbs.iter().enumerate() {
            for (light, def) in looks.lights.iter().enumerate() {
                let mut glow = |s: &LimbSprite| {
                    let texture = self.resolve_texture(&s.texture, tags)?;
                    let mut src = s.source;
                    if src[2] == 0.0
                        && src[3] == 0.0
                        && let Some(d) = self.texture_dims(texture)
                    {
                        src[2] = d[0];
                        src[3] = d[1];
                    }
                    Some((texture, src))
                };
                let sprite = def.sprite.as_ref().and_then(&mut glow);
                let deformable = def.deformable.as_ref().and_then(|(s, _)| glow(s));
                out.push(limb_lights::LightArt {
                    limb,
                    light,
                    sprite,
                    deformable,
                    texture: def
                        .texture
                        .as_ref()
                        .and_then(|(raw, _)| (self.resolve)(raw))
                        .map(|p| Arc::from(p.as_path())),
                });
            }
        }
        out
    }

    /// Tells where characters sit, climb or lie, for the next frames
    /// (§4.3).
    pub fn set_places(&mut self, places: HashMap<EntityId, places::Place>) {
        self.places = places;
    }

    /// Builds this frame's draw lists.
    pub fn frame(
        &mut self,
        prefabs: &CharacterPrefabs,
        inputs: &FrameInputs<'_>,
    ) -> CharacterFrame {
        let alive: HashSet<EntityId> = inputs.characters.iter().map(|c| c.id).collect();
        self.visuals.retain(|id, _| alive.contains(id));
        for (i, c) in inputs.characters.iter().enumerate() {
            // Limbs that grow or go change the whole look; a new character
            // can also have got the id of one that is gone.
            let known = self.visuals.get(&c.id).is_some_and(|v| {
                v.grown == c.appendages && v.species.eq_ignore_ascii_case(&c.species)
            });
            if !known && let Some(v) = self.create(prefabs, c, i) {
                self.visuals.insert(c.id, v);
            }
        }
        // Visibility (§9) and the per-tick visual update (§12).
        let noise = abyssal_core::perlin::noise_map();
        for c in inputs.characters {
            let Some(v) = self.visuals.get_mut(&c.id) else {
                continue;
            };
            v.visible = c.limbs.iter().any(|l| {
                let e = v.art.extents.get(l.index).copied().unwrap_or(0.0);
                inputs.view.near(l.body.position, e)
            });
            let art = Arc::clone(&v.art);
            for o in &mut v.others {
                o.active = art.looks.limbs[o.limb]
                    .conditionals
                    .get(o.conditional)
                    .is_some_and(|s| {
                        let limb = (!s.on_character).then_some(o.limb);
                        (inputs.holds)(c.id, limb, &s.conditionals, s.logic)
                    });
            }
            for d in &mut v.decorations {
                let motion = &art.looks.limbs[d.limb].decorations[d.index].motion;
                let holds = |list| (inputs.holds)(c.id, Some(d.limb), list, LogicOp::And);
                d.state.active = holds(&motion.active_conditionals);
                if !d.state.active || !v.visible {
                    continue;
                }
                if inputs.ticks > 0 && holds(&motion.animation_conditionals) {
                    let dt = inputs.dt * inputs.ticks as f32;
                    d.state.offset_t += dt;
                    d.state.rotation_t += dt;
                }
                d.offset = anim::offset(motion, &mut d.state, noise);
                d.rotation = anim::rotation(motion, &mut d.state, noise);
                d.scale = anim::scale(motion, &mut d.state, noise);
            }
            for _ in 0..inputs.ticks.min(10) {
                update_visual(v, c, inputs.dt, noise);
            }
            // The dead keep the looks they died with: one more look at
            // the moment of death.
            v.skin_timer -= inputs.dt * inputs.ticks as f32;
            let died = !c.alive && !v.skin_final;
            if died || (c.alive && v.visible && v.skin_timer <= 0.0) {
                v.skin_timer = SKIN_INTERVAL;
                v.skin_final = !c.alive;
                v.skin = (inputs.skin)(c.id).unwrap_or_default();
            }
            v.visible &= !(inputs.invisible)(c.id);
            v.layers.offset = self
                .places
                .get(&c.id)
                .map_or(0.0, |p| p.offset(&v.layers.depths));
        }
        // Worn and held items of the characters that draw (§4.4, §5.6).
        let mut worn_by: HashMap<EntityId, Worn<'_>> = HashMap::default();
        for c in inputs.characters {
            let Some(art) = self
                .visuals
                .get(&c.id)
                .filter(|v| (v.visible || inputs.lights.is_some()) && !c.simple_physics)
                .map(|v| Arc::clone(&v.art))
            else {
                continue;
            };
            if c.worn.is_empty() && c.held.is_empty() {
                continue;
            }
            let w = self.worn(&art, c, inputs.items, inputs.alpha);
            worn_by.insert(c.id, w);
        }
        let empty = Worn::default();
        let mut out = CharacterFrame {
            generated: self.generated.clone(),
            ..CharacterFrame::default()
        };
        // Main scene: newest first (§3).
        let mut sorted = Vec::new();
        let mut deferred_groups: [Vec<&CharacterSnapshot>; 3] = Default::default();
        for c in inputs.characters.iter().rev() {
            let Some(v) = self.visuals.get(&c.id) else {
                continue;
            };
            if !v.visible || c.simple_physics {
                continue;
            }
            let deformable = v.art.deformable;
            let last = v.art.looks.draw_last;
            match (deformable, last) {
                (false, false) => {
                    let worn = worn_by.get(&c.id).unwrap_or(&empty);
                    let mut depths = vec![Vec::new(); v.art.looks.limbs.len()];
                    for &limb in &v.layers.order {
                        // Never a mesh: the character is not deformable.
                        let parts =
                            limb_parts_worn(v, c, limb, inputs.alpha, None, worn, &mut out.grids);
                        if let Some(d) = depths.get_mut(limb) {
                            *d = parts.worn_depths;
                        }
                        sorted.extend(parts.sprites);
                    }
                    sorted.extend(worn::held_sprites(v, worn, &depths, true));
                }
                (true, false) => deferred_groups[0].push(c),
                (true, true) => deferred_groups[1].push(c),
                (false, true) => deferred_groups[2].push(c),
            }
        }
        // Back to front; ties keep call order.
        sorted.sort_by(|a: &CharacterSprite, b| b.depth.total_cmp(&a.depth));
        out.sorted = sorted;
        for c in deferred_groups.into_iter().flatten() {
            let Some(v) = self.visuals.get(&c.id) else {
                continue;
            };
            let worn = worn_by.get(&c.id).unwrap_or(&empty);
            let mut depths = vec![Vec::new(); v.art.looks.limbs.len()];
            for &limb in &v.layers.order {
                let parts = limb_parts_worn(v, c, limb, inputs.alpha, None, worn, &mut out.grids);
                if let Some(d) = depths.get_mut(limb) {
                    *d = parts.worn_depths;
                }
                out.deferred_meshes.extend(parts.mesh);
                out.deferred_sprites.extend(parts.sprites);
            }
            out.deferred_sprites
                .extend(worn::held_sprites(v, worn, &depths, true));
        }
        // Lights on limbs (§7).
        self.lights.clear();
        if let Some(lights) = &inputs.lights {
            for c in inputs.characters {
                let Some(v) = self.visuals.get(&c.id).filter(|_| !c.simple_physics) else {
                    continue;
                };
                limb_lights::add_limb_lights(
                    v,
                    c,
                    worn_by.get(&c.id).unwrap_or(&empty),
                    inputs.alpha,
                    lights,
                    &mut out.grids,
                    &mut out.limb_lights,
                    &mut self.lights,
                );
            }
            let sprites = &mut out.limb_lights.sprites;
            sprites.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        }
        // The focused character for the highlight map (`item-sprites.md`
        // §17.3); bent sprites are left out.
        self.focus.clear();
        let focused = inputs
            .characters
            .iter()
            .find(|c| Some(c.id) == inputs.focused && !c.simple_physics);
        if let Some((c, v)) = focused.and_then(|c| Some((c, self.visuals.get(&c.id)?)))
            && v.visible
        {
            let worn = worn_by.get(&c.id).unwrap_or(&empty);
            for &limb in &v.layers.order {
                let parts = limb_parts_worn(v, c, limb, inputs.alpha, None, worn, &mut out.grids);
                self.focus.extend(parts.sprites);
            }
        }
        // Light map silhouettes (§10.1): list order, characters in hulls.
        if inputs.zoom > SILHOUETTE_ZOOM {
            let mut second: Vec<(&Visual, &CharacterSnapshot, [f32; 4])> = Vec::new();
            for c in inputs.characters {
                let Some(v) = self.visuals.get(&c.id) else {
                    continue;
                };
                let Some(hull) = c.hull else { continue };
                if !v.visible || c.simple_physics || Some(c.id) == inputs.focused {
                    continue;
                }
                // Held items hide glows in black.
                if let Some(worn) = worn_by.get(&c.id) {
                    out.silhouettes.sprites.extend(
                        worn::held_sprites(v, worn, &[], false)
                            .into_iter()
                            .map(|mut s| {
                                s.sprite.color = [0.0, 0.0, 0.0, 1.0];
                                s.sprite.pad[1] = SpriteMode::Solid.value();
                                s
                            }),
                    );
                }
                let ambient = (inputs.hull_ambient)(hull).unwrap_or([0.0; 4]);
                let a = ambient[3];
                let color = [ambient[0] * a, ambient[1] * a, ambient[2] * a, 1.0];
                for &limb in &v.layers.order {
                    if v.is_mesh(limb) {
                        continue;
                    }
                    let worn = worn_by.get(&c.id).unwrap_or(&empty);
                    let parts = limb_parts_worn(
                        v,
                        c,
                        limb,
                        inputs.alpha,
                        Some(color),
                        worn,
                        &mut out.grids,
                    );
                    out.silhouettes.sprites.extend(
                        parts
                            .sprites
                            .into_iter()
                            .map(|s| in_mode(s, SpriteMode::Solid)),
                    );
                }
                second.push((v, c, color));
            }
            for (v, c, color) in second {
                for &limb in &v.layers.order {
                    if !v.is_mesh(limb) {
                        continue;
                    }
                    let worn = worn_by.get(&c.id).unwrap_or(&empty);
                    let parts = limb_parts_worn(
                        v,
                        c,
                        limb,
                        inputs.alpha,
                        Some(color),
                        worn,
                        &mut out.grids,
                    );
                    out.silhouettes.meshes.extend(parts.mesh.map(|mut m| {
                        m.instance.mode = SpriteMode::Solid.value();
                        m
                    }));
                    // The non-deformed parts draw textured × the override
                    // colour (no threshold tint: another effect is active).
                    out.silhouettes.mesh_sprites.extend(
                        parts
                            .sprites
                            .into_iter()
                            .map(|s| in_mode(s, SpriteMode::Plain)),
                    );
                }
            }
        }
        out.textures.clone_from(&self.textures);
        out
    }
}

/// The per-tick visual update of one character (§12, §6.7, §6.10).
fn update_visual(v: &mut Visual, c: &CharacterSnapshot, dt: f32, noise: &NoiseMap) {
    for l in &c.limbs {
        let Some(app) = v.art.looks.limbs.get(l.index) else {
            continue;
        };
        if !c.alive
            && l.body.enabled
            && let Some(p) = app.params()
        {
            v.dead[l.index] = (v.dead[l.index] + dt).min(p.dead_color_time);
        }
    }
    if !v.visible || v.deforms.is_empty() {
        return;
    }
    // Joint bend inputs from the current physics state (§6.7).
    let rd = &v.art.ragdoll;
    for j in &rd.joints {
        let (Ok(a), Ok(b)) = (usize::try_from(j.limb1), usize::try_from(j.limb2)) else {
            continue;
        };
        let (Some(la), Some(lb)) = (c.limbs.get(a), c.limbs.get(b)) else {
            continue;
        };
        if la.severed || lb.severed {
            continue;
        }
        let bends = |limb: usize| -> Vec<usize> {
            v.limb_deforms
                .get(limb)
                .map(|ds| {
                    ds.iter()
                        .copied()
                        .filter(|&d| v.deforms[d].is_bend())
                        .collect()
                })
                .unwrap_or_default()
        };
        let (ba, bb) = (bends(a), bends(b));
        if ba.is_empty() || bb.is_empty() {
            continue;
        }
        let (mut lower, mut upper) = if j.weld_joint {
            (0.0, 0.0)
        } else {
            j.limits_radians()
        };
        let mirror = if c.flipped { -1.0 } else { 1.0 };
        if c.flipped {
            (lower, upper) = (-upper, -lower);
        }
        let strength = ((upper - lower).abs() / std::f32::consts::PI).clamp(0.0, 1.0);
        let angle = (lb.body.rotation - la.body.rotation) * strength;
        let k = j.scale * rd.joint_scale * 0.01;
        let anchors = [
            [j.limb1_anchor[0] * k * mirror, j.limb1_anchor[1] * k],
            [j.limb2_anchor[0] * k * mirror, j.limb2_anchor[1] * k],
        ];
        for (limb, snap, anchor, sign, list) in
            [(a, la, anchors[0], -1.0, ba), (b, lb, anchors[1], 1.0, bb)]
        {
            let Some(d) = v.art.looks.limbs[limb].deformable.as_ref() else {
                continue;
            };
            let s = &d.sprite;
            let size = [s.source[2] * s.size[0], s.source[3] * s.size[1]];
            let at = snap.blink_origin.unwrap_or(s.origin);
            let origin = pixel_origin(at, [s.source[2], s.source[3]], snap.dir);
            for i in list {
                v.deforms[i].set_bend(anchor, angle * sign, origin, size);
            }
        }
    }
    for d in &mut v.deforms {
        if d.params.stop_when_host_is_dead && !c.alive {
            continue;
        }
        if d.params.only_in_water && !c.in_water {
            continue;
        }
        if d.params.use_movement_sine {
            // The walk cycle position belongs to animation (hook: 0).
            d.set_movement_phase(0.0);
            continue;
        }
        d.update(dt, noise);
    }
}

/// The pixel origin of a sprite, mirrored in x when the limb faces left
/// (§5.2).
fn pixel_origin(origin: [f32; 2], src_size: [f32; 2], dir: f32) -> [f32; 2] {
    let x = origin[0] * src_size[0];
    [
        if dir < 0.0 { src_size[0] - x } else { x },
        origin[1] * src_size[1],
    ]
}

/// Interpolates an angle along the shorter way round.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let d = (b - a + PI).rem_euclid(TAU) - PI;
    b - d * (1.0 - t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// [`limb_parts_worn`] for a character without worn items.
#[cfg(test)]
fn limb_parts(
    v: &Visual,
    c: &CharacterSnapshot,
    limb: usize,
    alpha: f32,
    override_color: Option<[f32; 4]>,
    grids: &mut Vec<[f32; 2]>,
) -> Parts {
    limb_parts_worn(v, c, limb, alpha, override_color, &Worn::default(), grids)
}

/// Whether a limb's own sprites are hidden (§5.7): `hide` or a status
/// effect (the snapshot flag), or a worn or "other" wearable with
/// `hidelimb`.
fn own_hidden(v: &Visual, c: &CharacterSnapshot, worn: &Worn<'_>, limb: usize) -> bool {
    let flag = c.limbs.iter().any(|l| l.index == limb && l.hidden);
    let head_attachment = v.head.is_some()
        && v.art.ragdoll.limbs.get(limb).map(|l| l.limb_type) == Some(LimbType::Head)
        && v.attachments.iter().any(|a| a.sprite.hide_limb);
    flag || worn.hides_limb(limb) || head_attachment
}

/// The scale of a wearable sprite (§5.6).
fn wearable_scale(w: &WearableSprite, limb_scale: f32, rd: &RagdollParams) -> f32 {
    w.scale
        * if w.inherit_scale {
            (if w.ignore_texture_scale {
                1.0
            } else {
                rd.texture_scale
            }) * (if w.ignore_limb_scale { 1.0 } else { limb_scale })
                * (if w.ignore_ragdoll_scale {
                    1.0
                } else {
                    rd.limb_scale
                })
        } else {
            1.0
        }
}

/// Everything one limb draws (§5.5), with deformation grids appended to
/// `grids`. `override_color` replaces the colours (silhouettes); `worn`
/// holds the character's worn item sprites.
fn limb_parts_worn(
    v: &Visual,
    c: &CharacterSnapshot,
    limb: usize,
    alpha: f32,
    override_color: Option<[f32; 4]>,
    worn: &Worn<'_>,
    grids: &mut Vec<[f32; 2]>,
) -> Parts {
    let mut parts = Parts::default();
    let (Some(app), Some(l), Some(tex)) = (
        v.art.looks.limbs.get(limb),
        c.limbs.iter().find(|l| l.index == limb),
        v.textures.get(limb),
    ) else {
        return parts;
    };
    let Some(params) = app.params() else {
        return parts;
    };
    if !l.body.enabled || (l.severed && l.fade_timer > l.fade_time) {
        return parts;
    }
    let Some(depth) = v.layers.depth(limb) else {
        return parts;
    };
    // §4.1: a conditional sprite takes the place of the limb's own.
    let mesh = v.other_look(limb, |c| c.deformable.is_some());
    let deformable = mesh
        .and_then(|(_, c)| c.deformable.as_ref())
        .or(app.deformable.as_ref());
    let look = match deformable {
        Some(_) => mesh,
        None => v.other_look(limb, |_| true),
    };
    let own_sprite = match look {
        Some((_, c)) if deformable.is_none() => c.sprite.as_ref(),
        _ => deformable.map(|d| &d.sprite).or(app.default_sprite()),
    };
    let Some(sprite) = own_sprite else {
        return parts;
    };
    let (base_texture, src) = look.map_or((tex.base, tex.src), |(o, _)| (o.texture, o.src));
    let limb_deforms = look
        .map(|(o, _)| &o.deforms)
        .or_else(|| v.limb_deforms.get(limb));
    let rd = &v.art.ragdoll;
    let Some(lp) = rd.limbs.get(limb) else {
        return parts;
    };
    let colors = limb_colors(
        params,
        &ColorInputs {
            random: v.random.get(limb).copied().flatten(),
            ragdoll: rd.color,
            skin: v.head.map(|h| h.skin_color),
            tints: [
                if lp.limb_type == LimbType::Head {
                    v.skin.face
                } else {
                    [0; 4]
                },
                v.skin.body,
            ],
            burn: v.skin.burns.get(limb).copied().unwrap_or(0.0),
            dead: if params.dead_color_time > 0.0 {
                v.dead[limb] / params.dead_color_time
            } else {
                0.0
            },
            alpha: 1.0,
            fade_left: l.severed.then_some(l.fade_time - l.fade_timer),
            override_color,
        },
    );
    let position = draw_position(l, alpha);
    let rotation = lerp(l.body.prev_rotation, l.body.rotation, alpha);
    let scale = lp.scale * rd.limb_scale * rd.texture_scale;
    let src_size = [src[2], src[3]];
    // A blink moves the sprite over its limb (`animation.md` §3.8.1).
    let origin = pixel_origin(l.blink_origin.unwrap_or(sprite.origin), src_size, l.dir);
    let flip = [
        (l.dir < 0.0) ^ app.mirror_horizontally,
        app.mirror_vertically,
    ];
    // §5.7: `inherithiding` takes another limb type's state as well.
    let hidden = own_hidden(v, c, worn, limb)
        || app
            .inherit_hiding
            .and_then(|t| v.art.limb_of_type(t))
            .is_some_and(|other| own_hidden(v, c, worn, other));
    let hide_others = worn.hides_others(limb);
    let is_head = lp.limb_type == LimbType::Head && v.head.is_some();
    let hidden_types: Vec<&String> = v
        .attachments
        .iter()
        .chain(&v.husk)
        .map(|a| &a.sprite)
        .chain(worn.on(limb).iter().map(|s| &s.def.sprite))
        .flat_map(|s| &s.hide_wearables_of_type)
        .collect();
    let is_hidden = |kind: &str| hidden_types.iter().any(|t| t.as_str() == kind);
    let husk = v.husk.as_ref().filter(|_| is_head && !is_hidden("husk"));
    if !hidden && let Some(texture) = base_texture {
        if let Some(d) = deformable {
            let active: Vec<&Deformation> = limb_deforms
                .map(|ds| ds.iter().map(|&i| &v.deforms[i]).collect())
                .unwrap_or_default();
            let size = [
                src_size[0] * d.sprite.size[0],
                src_size[1] * d.sprite.size[1],
            ];
            let (res, grid, _) = combine(&active, size, c.flipped);
            let base = grids.len();
            grids.extend(grid);
            parts.mesh = Some(DeformMesh {
                texture,
                instance: MeshInstance {
                    position,
                    rotation,
                    mirror: if (l.dir < 0.0) ^ app.mirror_horizontally {
                        1.0
                    } else {
                        0.0
                    },
                    scale: [scale, scale],
                    origin,
                    src,
                    color: colors.color,
                    cells: [d.subdivisions[0] as f32, d.subdivisions[1] as f32],
                    grid_res: [res[0] as f32, res[1] as f32],
                    grid_base: base as f32,
                    mode: SpriteMode::Plain.value(),
                    pad: [0.0; 2],
                },
            });
        } else {
            parts.sprites.push(quad(Quad {
                texture,
                position,
                rotation: -rotation,
                src,
                origin,
                scale: [scale, scale],
                // Normal sprites only (§5.2).
                flip,
                color: colors.color,
                depth,
                mode: match (tex.mask, husk.and(tex.cut_mask)) {
                    (None, _) => SpriteMode::Plain,
                    (Some(_), None) => SpriteMode::TintMask,
                    (Some(_), Some(_)) => SpriteMode::TintCut,
                },
                mask: husk.and(tex.cut_mask).or(tex.mask),
            }));
        }
    }
    let own_parts = parts.sprites.len();
    // The worn sprite that cuts every other one on this limb.
    let mut clipper: Option<usize> = None;
    let mut d = STEP;
    // A sprite of the head that is not an item's (§5.6).
    let on_head = |a: &Attachment, d: f32, color: [f32; 4], mask: Option<u32>| {
        let w = &a.sprite;
        let src = if w.inherit_source_rect {
            match w.sheet_index {
                Some(i) => [
                    src_size[0] * i[0],
                    src_size[1] * i[1],
                    src_size[0],
                    src_size[1],
                ],
                None => tex.src,
            }
        } else {
            w.source
        };
        let scale = wearable_scale(w, lp.scale, rd);
        Some(quad(Quad {
            texture: a.texture?,
            position,
            rotation: -rotation - w.rotation.to_radians() * l.dir,
            src,
            origin: if w.inherit_origin {
                origin
            } else {
                pixel_origin(w.origin, [src[2], src[3]], l.dir)
            },
            scale: [scale, scale],
            flip,
            color: override_color.unwrap_or(color),
            depth: if w.inherit_limb_depth {
                depth + w.relative_depth - d
            } else {
                w.depth
            },
            mode: if mask.is_some() {
                SpriteMode::TintMask
            } else {
                SpriteMode::Plain
            },
            mask,
        }))
    };
    // The herpes and the husk overlay (§5.5 steps 3a, 3b), also over a
    // hidden head.
    if is_head && !hide_others {
        if let Some(a) = v.herpes.as_ref().filter(|_| !is_hidden("herpes"))
            && v.skin.herpes > 0.0
        {
            let [r, g, b, _] = colors.blank;
            let alpha = (v.skin.herpes * 2.0 / 100.0).min(1.0);
            parts.sprites.extend(on_head(a, d, [r, g, b, alpha], None));
            d += STEP;
        }
        if let Some(a) = husk {
            parts.sprites.extend(on_head(a, d, colors.color, tex.mask));
            d += STEP;
        }
    }
    // "Other" wearables of the head (§5.5 step 3c, §5.6).
    if is_head && !hidden && !hide_others {
        // Hidden hair draws the "hair with hat" sprites in its place.
        let mut list: Vec<&Attachment> = Vec::new();
        for a in &v.attachments {
            if a.kind == AttachmentKind::Hair && is_hidden("hair") {
                if !list.iter().any(|x| x.kind == AttachmentKind::Hair) {
                    list.extend(v.hair_with_hat.iter());
                }
                continue;
            }
            list.push(a);
        }
        for a in list {
            if matches!(a.kind, AttachmentKind::Husk | AttachmentKind::Herpes) {
                continue;
            }
            let kind_name = match &a.kind {
                AttachmentKind::Hair => "hair",
                AttachmentKind::Beard => "beard",
                AttachmentKind::Moustache => "moustache",
                AttachmentKind::FaceAttachment => "faceattachment",
                AttachmentKind::Other(n) => n.as_str(),
                AttachmentKind::Husk | AttachmentKind::Herpes => "",
            };
            if a.kind != AttachmentKind::Hair && is_hidden(kind_name) {
                continue;
            }
            let tint = match (&a.kind, v.head) {
                (AttachmentKind::Hair, Some(h)) => unit(h.hair_color),
                (AttachmentKind::Beard | AttachmentKind::Moustache, Some(h)) => {
                    unit(h.facial_hair_color)
                }
                _ => [1.0; 4],
            };
            let b = colors.blank;
            let color = [
                b[0] * tint[0],
                b[1] * tint[1],
                b[2] * tint[2],
                colors.color[3] * f32::from(a.sprite.color[3]) / 255.0,
            ];
            parts.sprites.extend(on_head(a, d, color, None));
            d += STEP;
        }
    }
    // Worn items' wearable sprites (§5.5 step 4, §5.6), in equip order.
    for s in worn.on(limb) {
        if hide_others && !s.def.hide_other_wearables && s.def.can_be_hidden_by_other_wearables {
            continue;
        }
        let w = &s.def.sprite;
        let Some(texture) = s.texture else {
            d += STEP;
            continue;
        };
        let src = if w.inherit_source_rect {
            match w.sheet_index {
                Some(i) => [
                    src_size[0] * i[0],
                    src_size[1] * i[1],
                    src_size[0],
                    src_size[1],
                ],
                None => tex.src,
            }
        } else {
            s.src
        };
        let wsize = [src[2], src[3]];
        let worigin = if w.inherit_origin {
            origin
        } else {
            pixel_origin(w.origin, wsize, l.dir)
        };
        let wdepth = if w.inherit_limb_depth {
            match s.def.depth_limb.and_then(|t| v.art.limb_of_type(t)) {
                Some(dl) => {
                    let base = v.layers.depth(dl).unwrap_or(depth);
                    base + w.relative_depth - d - STEP * worn.on(dl).len() as f32
                }
                None => depth + w.relative_depth - d,
            }
        } else {
            w.depth
        } + worn::slot_depth(s.slot);
        let tint = unit(s.color);
        let b = colors.blank;
        let color = [
            b[0] * tint[0],
            b[1] * tint[1],
            b[2] * tint[2],
            colors.color[3] * tint[3],
        ];
        let wscale = wearable_scale(w, lp.scale, rd);
        parts.worn_depths.push(wdepth);
        if s.def.alpha_clip_other_wearables && clipper.is_none() {
            clipper = Some(parts.sprites.len());
        }
        parts.sprites.push(quad(Quad {
            texture,
            position,
            rotation: -rotation - w.rotation.to_radians() * l.dir,
            src,
            origin: worigin,
            scale: [wscale, wscale],
            flip,
            color: override_color.unwrap_or(color),
            depth: wdepth,
            mode: SpriteMode::Plain,
            mask: None,
        }));
        d += STEP;
    }
    // Decorations (§5.5 step 5a, §5.8).
    if !hidden && !hide_others {
        for deco in v.decorations.iter().filter(|x| x.limb == limb) {
            if !deco.state.active {
                continue;
            }
            let def = &app.decorations[deco.index];
            let (sin, cos) = l.body.rotation.sin_cos();
            let size = lp.scale * rd.limb_scale;
            let [x, y] = deco.offset.map(|v| v * size);
            let mut color = unit(def.look.color);
            let burn = v.skin.burns.get(limb).copied().unwrap_or(0.0);
            for c in &mut color[..3] {
                *c *= (1.0 - burn).max(0.2);
            }
            if def.look.dead_color_time > 0.0 {
                let t = (v.dead[limb] / def.look.dead_color_time).min(1.0);
                let dead = unit(def.look.dead_color);
                for k in 0..3 {
                    color[k] = lerp(color[k], dead[k], t);
                }
            }
            parts.sprites.push(quad(Quad {
                texture: deco.texture,
                position: [
                    position[0] + x * cos - y * sin,
                    position[1] + x * sin + y * cos,
                ],
                rotation: deco.rotation - l.body.rotation,
                src: deco.src,
                // Matches original behaviour: not mirrored with the limb.
                origin: [
                    def.look.origin[0] * deco.src[2],
                    def.look.origin[1] * deco.src[3],
                ],
                scale: deco.scale.map(|v| v * size),
                flip: [flip[0] ^ def.motion.flip[0], flip[1] ^ def.motion.flip[1]],
                color: override_color.unwrap_or(color),
                depth: depth - d,
                mode: SpriteMode::Plain,
                mask: None,
            }));
            d += STEP;
        }
    }
    // The wounds over everything worn (§5.5 step 5b).
    let wounds = if l.severed {
        1.0
    } else {
        v.skin.wounds.get(limb).copied().unwrap_or(0.0)
    };
    let end = parts.sprites.len();
    if wounds > 0.0
        && !l.hidden
        && !hide_others
        && let Some((texture, src)) = tex.damaged
    {
        let mut color = colors.untinted;
        color[3] *= wounds;
        let layers = (worn.on(limb).len() * 2).max(1) as f32;
        parts.sprites.push(quad(Quad {
            texture,
            position,
            rotation: -rotation,
            src,
            origin,
            scale: [scale, scale],
            flip,
            color,
            depth: depth - d * layers,
            mode: SpriteMode::Plain,
            mask: None,
        }));
    }
    if let Some(by) = clipper {
        let shape = parts.sprites[by];
        for (i, s) in parts.sprites[..end].iter_mut().enumerate().skip(own_parts) {
            if i != by {
                clip_by(s, &shape, grids);
            }
        }
    }
    parts
}

/// Interpolated draw position of a limb body (§8).
fn draw_position(l: &LimbSnapshot, alpha: f32) -> [f32; 2] {
    [
        lerp(l.body.prev_position[0], l.body.position[0], alpha),
        lerp(l.body.prev_position[1], l.body.position[1], alpha),
    ]
}

#[cfg(test)]
mod tests;
