// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading a submarine: element dispatch, id remapping, entity creation,
//! recentring and the post-load steps needed to draw it.
//!
//! Rules: `docs/specs/submarine-format.md` §1–§8.

use abyssal_core::collections::HashMap;
use abyssal_core::random::GameRng;

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, StructurePrefab};
use abyssal_xml::{Element, color, values};

use crate::entities::{
    ConnectionRecord, EntityKind, Gap, Hull, Item, LightState, LinkedSubPlaceholder, MapEntity,
    Rect, Structure, WayPoint, WireLink,
};
use crate::sim::inventory::load::ContainerLoadReport;
use crate::{EntityId, EntityIds, IdError, IdRemap};

/// A game version `a.b.c.d`.
pub type Version = [u32; 4];

/// Saved `(wire file id, end)` links of each connection of one panel.
type RawLinks = Vec<Vec<(i64, Option<u8>)>>;

/// Parses `a.b[.c[.d]]`; `None` if it is not a version.
pub fn parse_version(value: &str) -> Option<Version> {
    let mut out = [0; 4];
    let parts: Vec<&str> = value.trim().split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    for (slot, part) in out.iter_mut().zip(&parts) {
        *slot = part.trim().parse().ok()?;
    }
    Some(out)
}

/// Why a submarine could not be loaded at all.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LoadError {
    /// Duplicate ids or no free ids.
    #[error("{0}")]
    Ids(#[from] IdError),
    /// `gameversion` is not a version.
    #[error("invalid game version {0:?}")]
    Version(String),
    /// A structure element without a `name` attribute.
    #[error("a structure has no name attribute")]
    StructureName,
}

/// A loaded submarine.
#[derive(Debug, Clone)]
pub struct Submarine {
    /// The submarine entity's id.
    pub id: EntityId,
    /// Name.
    pub name: String,
    /// `type` as written (`Player` if absent).
    pub sub_type: String,
    /// `gameversion`.
    pub game_version: Version,
    /// Entities in creation order.
    pub entities: Vec<MapEntity>,
    /// World position of the sub origin.
    pub position: [f32; 2],
    /// Errors and warnings reported while loading.
    pub issues: Vec<String>,
    /// The parent sub, for linked subs.
    pub parent: Option<usize>,
    /// What happened to the saved container contents
    /// (`item-containers.md` §10.2).
    pub containers: ContainerLoadReport,
    /// `initialsuppliesspawned` (default false): the automatic item placer
    /// already filled this submarine (`initial-supplies.md` §3).
    pub initial_supplies_spawned: bool,
    /// `ismanuallyoutfitted` (default false): the round-start placer skips
    /// it as a player submarine (`initial-supplies.md` §3, §4).
    pub manually_outfitted: bool,
    /// Saved `<decal>` children of each hull, in order (`decals.md`
    /// §11.2); the simulation creates the decals from them.
    pub hull_decals: Vec<(EntityId, Vec<Element>)>,
    /// A linked sub placed at a docking port at load (§3.7 step 4,
    /// `docking-port.md` §2.4): the parent's port and this sub's port, which
    /// dock and lock when the simulation is built.
    pub docked_at_load: Option<(EntityId, EntityId)>,
    /// A linked sub that lies where it was left in this level (`worldpos`):
    /// it does not move with its parent.
    pub left_here: bool,
    /// The id offset its file ids were remapped from (§4.2); the save
    /// writer rebuilds the same remap from the document (`submarine-format.md`
    /// §4.9). 0 for generated subs.
    pub id_offset: u16,
    /// Tier and class (`upgrades.md` §4.3).
    pub context: crate::upgrades::SubContext,
}

impl Submarine {
    /// The entity with `id`.
    pub fn entity(&self, id: EntityId) -> Option<&MapEntity> {
        self.entities.iter().find(|e| e.id == id)
    }
}

/// What a campaign round says about linked submarines
/// (`submarine-format.md` §3.7 steps 2 and 4).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct LinkedSubRules {
    /// The seed of the round's level: a submarine left behind in another
    /// one is not loaded. `None`: no level, every one is loaded.
    pub level_seed: Option<String>,
    /// Width of a mirrored level (px): saved world positions turn over.
    pub mirrored_width: Option<f32>,
    /// Lost shuttles were bought back: every linked submarine is loaded,
    /// whole and dry.
    pub restore: bool,
}

/// Every loaded submarine and the id registry.
#[derive(Debug, Default, Clone)]
pub struct World {
    /// Taken ids.
    pub ids: EntityIds,
    /// Loaded submarines, in load order.
    pub submarines: Vec<Submarine>,
    /// Which linked submarines the next [`World::load_submarine`] loads.
    pub linked_rules: LinkedSubRules,
    /// The game version that saved the campaign last; `None`: no campaign,
    /// or one that was never saved (§8.3 item 1, `campaignsaveonly`).
    pub save_version: Option<Version>,
}

/// Mends the walls of a bought-back shuttle, pumps it dry and airs it
/// (§3.7 step 4).
fn make_whole(sub: &mut Submarine) {
    for e in &mut sub.entities {
        match &mut e.kind {
            EntityKind::Structure(s) => s.sections.clear(),
            EntityKind::Hull(h) => {
                h.water = 0.0;
                h.oxygen = e.rect.w as f32 * e.rect.h as f32;
                h.ballast_flora = None;
            }
            _ => {}
        }
    }
}

/// The attributes of a component that belong to the item whatever prefab it
/// has now ([`instance_values_only`]).
pub fn instance_values(component: &str) -> &'static [&'static str] {
    match component.to_ascii_lowercase().as_str() {
        "turret" => &["baserotation", "rotationlimits"],
        "lightcomponent" => &["ison", "lightcolor", "castshadows", "drawbehindsubs"],
        "holdable" => &["attached"],
        "itemcontainer" => &["contained"],
        "wire" => &["nodes"],
        _ => &[],
    }
}

/// A component element reduced to what "use prefab values" still reads
/// (§3.3 step 9): the "always use instance values" properties (turret
/// `BaseRotation`, `RotationLimits`; light `IsOn`, `LightColor`,
/// `CastShadows`, `DrawBehindSubs`), the `Attached` state of holdables
/// (§3.3.3) and the load-time state that is not a property (container
/// contents, wire nodes); child elements (connections) are kept.
fn instance_values_only(el: &Element) -> Element {
    let keep = instance_values(&el.name);
    let mut out = el.clone();
    out.attributes
        .retain(|(n, _)| keep.iter().any(|k| n.eq_ignore_ascii_case(k)));
    out
}

fn attr_f32(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

fn attr_bool(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

fn attr_vec2(el: &Element, name: &str, default: [f32; 2]) -> [f32; 2] {
    el.attr(name)
        .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
        .unwrap_or(default)
}

fn attr_color(el: &Element, name: &str, default: [u8; 4]) -> [u8; 4] {
    el.attr(name)
        .map(color::parse_color_or_white)
        .unwrap_or(default)
}

pub(crate) fn file_id(el: &Element) -> Option<i64> {
    el.attr("ID")
        .and_then(|v| values::parse_i32(v).ok())
        .map(i64::from)
}

/// Rotation wrapped to (−180, 180] degrees.
fn wrap_degrees(mut deg: f32) -> f32 {
    deg %= 360.0;
    if deg > 180.0 {
        deg -= 360.0;
    } else if deg <= -180.0 {
        deg += 360.0;
    }
    deg
}

/// Integer list for `linked` (strict items; a bad item aborts the entity).
fn strict_ids(value: &str) -> Result<Vec<i64>, String> {
    value
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            s.trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid link id {s:?}"))
        })
        .collect()
}

/// Applies a prefab's `<Upgrade gameversion=X>` values for `name` when the
/// sub is older than X (§8.3): `*v` multiplies, `+v` adds, else replaces.
fn upgraded(upgrades: &[Element], version: Version, name: &str, value: f32) -> f32 {
    let mut v = value;
    for up in upgrades {
        let Some(target) = up.attr("gameversion").and_then(parse_version) else {
            continue;
        };
        if version >= target {
            continue;
        }
        if let Some(raw) = up.attr(name) {
            let raw = raw.trim();
            if let Some(m) = raw.strip_prefix('*') {
                v *= values::parse_f32(m.trim()).unwrap_or(1.0);
            } else if let Some(a) = raw.strip_prefix('+') {
                v += values::parse_f32(a.trim()).unwrap_or(0.0);
            } else if let Ok(n) = values::parse_f32(raw) {
                v = n;
            }
        }
    }
    v
}

fn positive_mod(a: f32, m: f32) -> f32 {
    if m == 0.0 {
        return 0.0;
    }
    ((a % m) + m) % m
}

/// Converts the texture offset of subs saved by 1.2.7.0 or older (§3.7 of
/// `map-entity-prefabs.md`).
fn legacy_texture_offset(
    offset: [f32; 2],
    rect: Rect,
    source: [f32; 2],
    k: [f32; 2],
    flipped: [bool; 2],
) -> [f32; 2] {
    let mut out = [0.0; 2];
    for axis in 0..2 {
        let s = source[axis];
        if s <= 0.0 || k[axis] <= 0.0 {
            continue;
        }
        let f = if flipped[axis] { -1.0 } else { 1.0 };
        let o = offset[axis] * f;
        let mut q = positive_mod((-o).trunc(), s);
        q = (q / k[axis]) % s;
        let t = if axis == 0 { rect.w } else { rect.h } as f32;
        let g = if flipped[axis] {
            let m = t % (s * k[axis]);
            let g = (s * k[axis] - m) / k[axis];
            if (g - g.round()).abs() < 1e-4 {
                g.round()
            } else {
                g
            }
        } else {
            0.0
        };
        if q + g > s {
            q = (q + (q + g - s) * (k[axis] - 1.0)) % s;
        }
        out[axis] = -(q * k[axis] * f);
    }
    out
}

/// The texture offset a structure of an old file has now; `None`: it needs no change.
pub(crate) fn old_texture_offset(
    el: &Element,
    prefab: &StructurePrefab,
    version: Version,
) -> Option<[f32; 2]> {
    let sprite = prefab.sprite.as_ref().filter(|_| version <= [1, 2, 7, 0])?;
    let offset = attr_vec2(el, "textureoffset", [0.0; 2]);
    let base = upgraded(&prefab.upgrades, version, "scale", prefab.scale);
    let scale = attr_f32(el, "scale", base).clamp(0.01, 10.0);
    let texture = attr_vec2(el, "texturescale", [1.0, 1.0]).map(|t| t.clamp(0.01, 10.0));
    let mut rect = el.attr("rect").and_then(Rect::parse).unwrap_or_default();
    rect = Loader::scaled_rect(rect, prefab.resize, scale, prefab.scale);
    let flipped = ["flippedx", "flippedy"].map(|f| attr_bool(el, f, false));
    let k = texture.map(|t| scale * t);
    let new = legacy_texture_offset(offset, rect, sprite.source_size(), k, flipped);
    (new != offset).then_some(new)
}

struct Loader<'a> {
    prefabs: &'a MapPrefabs,
    version: Version,
    remap: IdRemap,
    offset: u16,
    issues: Vec<String>,
    entities: Vec<MapEntity>,
    /// Raw link ids per created entity index.
    links: Vec<Vec<i64>>,
    /// Raw contained ids per entity index: per container, per slot.
    contained: Vec<Vec<Vec<Vec<i64>>>>,
    /// What happened to the container contents (filled by
    /// `resolve_references`).
    container_report: ContainerLoadReport,
    /// Raw wire ids referenced by connection panels.
    wire_refs: Vec<i64>,
    /// Raw `(wire id, end)` links per connection, by entity index.
    raw_connections: Vec<(usize, RawLinks)>,
    /// Raw `disconnectedwires` ids of connection panels, by entity index.
    raw_hanging: Vec<(usize, Vec<i64>)>,
    /// Inline element of each linked sub placeholder, by entity index.
    linked_elements: Vec<(usize, &'a Element)>,
    /// Raw `ladders` and `gap` ids of waypoints, by entity index.
    waypoint_refs: Vec<(usize, Option<i64>, Option<i64>)>,
    /// Tier and class for upgrade admission (`upgrades.md` §3.2).
    upgrade_sub: crate::upgrades::SubContext,
    /// Saved decals per hull (`decals.md` §11.2).
    hull_decals: Vec<(EntityId, Vec<Element>)>,
    /// Root child index of each created entity.
    sources: Vec<usize>,
    /// Root child index of the element being loaded.
    current: usize,
}

impl<'a> Loader<'a> {
    fn take_id(&mut self, ids: &mut EntityIds, el: &Element) -> Result<EntityId, IdError> {
        let mapped = file_id(el).map_or(EntityId::NULL, |id| self.remap.get(id));
        if mapped.is_null() {
            ids.take_first_free(self.offset)
        } else {
            ids.take(mapped)
        }
    }

    fn common(el: &Element) -> (String, bool, bool, Option<f32>) {
        (
            el.attr("layer").unwrap_or("").to_owned(),
            attr_bool(el, "hiddeningame", false),
            attr_bool(el, "isdisabled", false),
            el.attr("spritedepth")
                .and_then(|v| values::parse_f32(v.trim()).ok()),
        )
    }

    /// Size on non-resizable axes: file size × (scale ÷ prefab scale),
    /// truncated (§2.3).
    fn scaled_rect(mut rect: Rect, resize: [bool; 2], scale: f32, prefab_scale: f32) -> Rect {
        if prefab_scale > 0.0 {
            let ratio = scale / prefab_scale;
            if !resize[0] {
                rect.w = (rect.w as f32 * ratio) as i32;
            }
            if !resize[1] {
                rect.h = (rect.h as f32 * ratio) as i32;
            }
        }
        rect
    }

    fn structure(&mut self, ids: &mut EntityIds, el: &Element) -> Result<Option<()>, LoadError> {
        let Some(name) = el.attr("name") else {
            return Err(LoadError::StructureName);
        };
        let identifier = el.attr("identifier").unwrap_or("").trim();
        let Some(index) = self.prefabs.find_structure_for_sub(identifier, name) else {
            if self.prefabs.find_item_for_sub(identifier, name).is_some() {
                self.issues.push(format!(
                    "could not find a structure with the identifier \"{identifier}\"; converting to an item"
                ));
                return self.item(ids, el);
            }
            self.issues.push(format!(
                "error loading structure - structure prefab \"{name}\" (identifier \"{identifier}\") not found"
            ));
            return Ok(None);
        };
        let prefab: &StructurePrefab = &self.prefabs.structures[index];
        let changes = crate::legacy::structure_changes(el, prefab, self.version);
        let changed = crate::legacy::changed(el, changes);
        let el = changed.as_ref().unwrap_or(el);
        let Some(rect) = el.attr("rect").and_then(Rect::parse) else {
            self.issues
                .push(format!("structure \"{identifier}\": invalid rect"));
            return Ok(None);
        };
        let id = self.take_id(ids, el)?;
        let scale = attr_f32(el, "scale", 1.0).clamp(0.1, 10.0);
        let rect = Self::scaled_rect(rect, prefab.resize, scale, prefab.scale);
        let (layer, hidden, disabled, depth) = Self::common(el);
        let mut flipped = [
            attr_bool(el, "flippedx", false),
            attr_bool(el, "flippedy", false),
        ];
        // Only the sprite flip depends on the prefab; the instance flip
        // is kept for rotation rules.
        flipped = [flipped[0], flipped[1]];
        let ts = attr_vec2(el, "texturescale", [1.0, 1.0]);
        let texture_scale = [ts[0].clamp(0.01, 10.0), ts[1].clamp(0.01, 10.0)];
        let mut texture_offset = attr_vec2(el, "textureoffset", [0.0; 2]);
        if self.version <= [1, 2, 7, 0]
            && let Some(sprite) = &prefab.sprite
        {
            let k = [scale * texture_scale[0], scale * texture_scale[1]];
            texture_offset =
                legacy_texture_offset(texture_offset, rect, sprite.source_size(), k, flipped);
        }
        let sections = el
            .children
            .iter()
            .filter(|c| c.is("section"))
            .filter_map(|c| {
                let i = c.attr("i").and_then(|v| v.trim().parse::<i32>().ok())?;
                (i >= 0).then(|| (i, attr_f32(c, "damage", 0.0)))
            })
            .collect();
        let ignored_sections = el
            .children
            .iter()
            .filter(|c| c.is("section") && attr_bool(c, "orderedtobeignored", false))
            .filter_map(|c| c.attr("i")?.trim().parse().ok())
            .collect();
        let link_ids = match el.attr("linked").map(strict_ids).transpose() {
            Ok(l) => l.unwrap_or_default(),
            Err(e) => {
                self.issues.push(format!(
                    "error while loading entity of the type Structure: {e}"
                ));
                return Ok(None);
            }
        };
        // Stored upgrades (`upgrades.md` §7.7): after the properties.
        let upgraded = crate::upgrades::load_structure(self.prefabs, el, &mut self.issues);
        let structure = Structure {
            prefab: index,
            flipped,
            // Kept as written: the rotation setter converts to radians and
            // wraps there in f32 (wall-damage.md §6.3 step 3); folding in
            // degrees first would change 225° into −135°.
            rotation: attr_f32(el, "rotation", 0.0),
            sprite_color: attr_color(el, "spritecolor", [255; 4]),
            texture_scale,
            texture_offset,
            cast_shadow: attr_bool(el, "castshadow", prefab.cast_shadow),
            use_drop_shadow: attr_bool(el, "usedropshadow", prefab.body),
            drop_shadow_offset: attr_vec2(el, "dropshadowoffset", [0.0; 2]),
            sections,
            ignored_sections,
            max_health: upgraded
                .max_health
                .unwrap_or_else(|| attr_f32(el, "maxhealth", 100.0)),
            indestructible: attr_bool(el, "indestructible", prefab.indestructible),
            disable_collision: attr_bool(el, "disablecollision", false),
            crush_depth: upgraded
                .crush_depth
                .unwrap_or_else(|| attr_f32(el, "crushdepth", 3500.0))
                .max(3500.0),
            upgrades: upgraded.entries,
        };
        self.push(
            MapEntity {
                id,
                rect,
                layer,
                hidden_in_game: hidden,
                disabled,
                sprite_depth: depth.map(|d| d.clamp(0.001, 0.999_999)),
                scale,
                links: Vec::new(),
                kind: EntityKind::Structure(structure),
            },
            link_ids,
            Vec::new(),
        );
        Ok(Some(()))
    }

    fn push(&mut self, entity: MapEntity, links: Vec<i64>, contained: Vec<Vec<Vec<i64>>>) {
        self.sources.push(self.current);
        self.entities.push(entity);
        self.links.push(links);
        self.contained.push(contained);
    }

    fn item(&mut self, ids: &mut EntityIds, el: &Element) -> Result<Option<()>, LoadError> {
        let Some(name) = el.attr("name") else {
            self.issues
                .push("error while loading entity of the type Item: no name attribute".to_owned());
            return Ok(None);
        };
        let identifier = el.attr("identifier").unwrap_or("").trim();
        if name.is_empty() && identifier.is_empty() {
            self.issues
                .push("failed to load an item (both name and identifier were null)".to_owned());
            return Ok(None);
        }
        let Some(index) = self.prefabs.find_item_for_sub(identifier, name) else {
            self.issues.push(format!(
                "error loading item - item prefab \"{name}\" (identifier \"{identifier}\") not found"
            ));
            return Ok(None);
        };
        let prefab: &ItemPrefab = &self.prefabs.items[index];
        let changes = crate::legacy::item_changes(el, prefab, self.version);
        let changed = crate::legacy::changed(el, changes);
        let el = changed.as_ref().unwrap_or(el);
        let mut rect = el.attr("rect").and_then(Rect::parse).unwrap_or_default();
        let base_scale = upgraded(&prefab.upgrades, self.version, "scale", prefab.scale);
        // "Use prefab values" (§3.3 step 9): the saved `isoverride` differs
        // from where the prefab now comes from.
        let use_prefab_values = attr_bool(el, "isoverride", false) != prefab.from_override;
        let scale = if use_prefab_values {
            base_scale
        } else {
            attr_f32(el, "scale", base_scale).clamp(0.01, 10.0)
        };
        if rect.w == 0 && rect.h == 0 {
            rect.w = (prefab.size[0] * prefab.scale) as i32;
            rect.h = (prefab.size[1] * prefab.scale) as i32;
        } else {
            rect = Self::scaled_rect(rect, prefab.resize, scale, prefab.scale);
        }
        let link_ids = match el.attr("linked").map(strict_ids).transpose() {
            Ok(l) => l.unwrap_or_default(),
            Err(e) => {
                self.issues
                    .push(format!("error while loading entity of the type Item: {e}"));
                return Ok(None);
            }
        };
        let id = self.take_id(ids, el)?;
        let (layer, hidden, disabled, depth) = Self::common(el);
        let rotation = if prefab.allow_rotating {
            wrap_degrees(attr_f32(el, "rotation", 0.0))
        } else {
            0.0
        };
        let condition = match el.attr("conditionpercentage") {
            Some(v) => values::parse_f32(v.trim()).unwrap_or(100.0),
            None => el
                .attr("condition")
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .map_or(100.0, |c| if c > 0.0 { 100.0 } else { 0.0 }),
        }
        .clamp(0.0, 100.0);
        // Component elements matched to the first not-yet-loaded component
        // of the whole list (nested components included) with exactly that
        // name (§3.3.2).
        let mut components: Vec<Option<Element>> = vec![None; prefab.components.len()];
        let special = ["upgrade", "itemstats", "previousswapstate"];
        // Unmatched elements (DLC or plugin components) are skipped silently
        // like the original does, but kept for the save
        // (`misc-item-components.md` §7).
        let mut unknown_components = Vec::new();
        let mut last_matched = None;
        for child in &el.children {
            if special.iter().any(|s| child.is(s)) {
                continue;
            }
            if let Some(slot) = prefab
                .components
                .iter()
                .enumerate()
                .find(|(i, c)| c.name == child.name && components[*i].is_none())
                .map(|(i, _)| i)
            {
                components[slot] = Some(if use_prefab_values {
                    instance_values_only(child)
                } else {
                    child.clone()
                });
                last_matched = Some(slot);
            } else {
                unknown_components.push(crate::entities::UnknownComponent {
                    after: last_matched,
                    element: child.clone(),
                });
            }
        }
        // Stored upgrades (`upgrades.md` §7.6): applied into the component
        // elements before anything reads them.
        let upgraded = crate::upgrades::load_item(
            self.prefabs,
            prefab,
            el,
            &mut components,
            Some(self.upgrade_sub),
            &mut self.issues,
        );
        let upgraded_root = |name: &str| {
            upgraded
                .root
                .iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| values::parse_f32(v).ok())
        };
        let health_multiplier = upgraded_root("healthmultiplier")
            .unwrap_or_else(|| attr_f32(el, "healthmultiplier", 1.0))
            .max(0.0);
        let component = |i: usize| components.get(i).and_then(Option::as_ref);
        let lights = prefab
            .lights
            .iter()
            .enumerate()
            .map(|(li, def)| {
                let el = component(def.component);
                let base_color = {
                    let mut c = def.color;
                    // Prefab upgrades may change the colour of old subs.
                    for up in &prefab.upgrades {
                        if let (Some(target), Some(v)) = (
                            up.attr("gameversion").and_then(parse_version),
                            up.attr("lightcolor"),
                        ) && self.version < target
                        {
                            c = color::parse_color_or_white(v);
                        }
                    }
                    c
                };
                LightState {
                    light: li,
                    range: el.map_or(def.range, |e| {
                        attr_f32(e, "range", def.range).clamp(0.0, 4096.0)
                    }),
                    color: el.map_or(base_color, |e| attr_color(e, "lightcolor", base_color)),
                    is_on: el.map_or(def.is_on, |e| attr_bool(e, "ison", def.is_on)),
                    cast_shadows: el.map_or(def.cast_shadows, |e| {
                        attr_bool(e, "castshadows", def.cast_shadows)
                    }),
                    draw_behind_subs: el.map_or(def.draw_behind_subs, |e| {
                        attr_bool(e, "drawbehindsubs", def.draw_behind_subs)
                    }),
                }
            })
            .collect();
        let door_open = prefab
            .door
            .as_ref()
            .and_then(|d| component(d.component))
            .is_some_and(|e| attr_bool(e, "isopen", false));
        let holdable = prefab
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("holdable"));
        let attached = prefab.attachable
            && holdable
                .and_then(component)
                .map_or(prefab.attached_by_default, |e| {
                    attr_bool(e, "attached", false)
                });
        // Every container's `contained` (item-containers.md §10.2).
        let contained: Vec<Vec<Vec<i64>>> = prefab
            .inventory
            .containers
            .iter()
            .map(|c| {
                component(c.component)
                    .and_then(|e| e.attr("contained"))
                    .map(crate::sim::inventory::load::parse_contained)
                    .unwrap_or_default()
            })
            .collect();
        let wire_nodes = prefab
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("wire"))
            .and_then(component)
            .and_then(|e| e.attr("nodes"))
            .map(parse_nodes)
            .unwrap_or_default();
        for (i, c) in prefab.components.iter().enumerate() {
            if c.name.eq_ignore_ascii_case("connectionpanel")
                && let Some(e) = component(i)
            {
                for conn in &e.children {
                    for link in conn.children_named("link") {
                        if let Some(w) = link.attr("w").and_then(|v| v.trim().parse::<i64>().ok()) {
                            self.wire_refs.push(w);
                        }
                    }
                }
            }
        }
        for (i, c) in prefab.components.iter().enumerate() {
            if c.name.eq_ignore_ascii_case("connectionpanel")
                && let Some(list) = component(i).and_then(|e| e.attr("disconnectedwires"))
            {
                let ids: Vec<i64> = list
                    .split(',')
                    .filter_map(|v| v.trim().parse::<i64>().ok())
                    .collect();
                if !ids.is_empty() {
                    self.raw_hanging.push((self.entities.len(), ids));
                }
            }
        }
        let (connections, raw_links) = connection_records(prefab, &components);
        if !raw_links.is_empty() {
            self.raw_connections.push((self.entities.len(), raw_links));
        }
        let tags = match el.attr("tags") {
            Some(list) => values::identifier_list(list).map(str::to_owned).collect(),
            None => prefab.tags.clone(),
        };
        let rotation_limits = prefab.turret.as_ref().map(|t| {
            prefab
                .components
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case("turret"))
                .and_then(component)
                .map_or(t.rotation_limits, |e| {
                    attr_vec2(e, "rotationlimits", t.rotation_limits)
                })
        });
        let item = Item {
            prefab: index,
            flipped: [
                attr_bool(el, "flippedx", false) && prefab.can_flip[0],
                attr_bool(el, "flippedy", false) && prefab.can_flip[1],
            ],
            rotation,
            sprite_color: attr_color(el, "spritecolor", prefab.sprite_color),
            condition,
            max_repair_condition_multiplier: attr_f32(el, "maxrepairconditionmultiplier", 1.0)
                .max(0.0),
            health_multiplier,
            invulnerable_to_damage: attr_bool(el, "invulnerabletodamage", false),
            impact: ["impacttolerance", "impactdamage", "impactdamageprobability"]
                .map(|n| values::parse_f32(el.attr(n)?.trim()).ok()),
            components,
            unknown_components,
            item_stats: el.children.iter().find(|c| c.is("itemstats")).cloned(),
            contained: Vec::new(),
            containers: Vec::new(),
            container: None,
            wire_nodes,
            wire_links: 0,
            disconnected_wires: Vec::new(),
            connections,
            tags,
            lights,
            door_open,
            attached,
            rotation_limits,
            non_interactable: attr_bool(el, "noninteractable", false),
            non_player_team_interactable: attr_bool(el, "nonplayerteaminteractable", false),
            display_side_by_side: attr_bool(el, "displaysidebysidewhenlinked", false),
            ignored: attr_bool(el, "orderedtobeignored", false),
            to_deconstruct: attr_bool(el, "markedfordeconstruction", false),
            upgrades: upgraded.entries,
            upgraded_properties: upgraded
                .root
                .into_iter()
                .filter(|(n, _)| n != "healthmultiplier")
                .collect(),
        };
        self.push(
            MapEntity {
                id,
                rect,
                layer,
                hidden_in_game: hidden,
                disabled,
                sprite_depth: depth.map(|d| d.clamp(0.001, 0.9)),
                scale,
                links: Vec::new(),
                kind: EntityKind::Item(Box::new(item)),
            },
            link_ids,
            contained,
        );
        Ok(Some(()))
    }

    fn legacy_rect(el: &Element) -> Option<Rect> {
        if let Some(r) = el.attr("rect") {
            return Rect::parse(r);
        }
        let get = |n: &str| el.attr(n).and_then(|v| v.trim().parse::<i32>().ok());
        Some(Rect {
            x: get("x")?,
            y: get("y")?,
            w: get("width")?,
            h: get("height")?,
        })
    }

    fn hull(&mut self, ids: &mut EntityIds, el: &Element) -> Result<Option<()>, LoadError> {
        let Some(rect) = Self::legacy_rect(el) else {
            self.issues
                .push("error while loading entity of the type Hull".to_owned());
            return Ok(None);
        };
        let link_ids = el
            .attr("linked")
            .and_then(|v| strict_ids(v).ok())
            .unwrap_or_default();
        let id = self.take_id(ids, el)?;
        let decals: Vec<Element> = el
            .children
            .iter()
            .filter(|c| c.is("decal"))
            .cloned()
            .collect();
        if !decals.is_empty() {
            self.hull_decals.push((id, decals));
        }
        let volume = (rect.w as f32 * rect.h as f32).max(0.0);
        let water = attr_f32(el, "water", 0.0);
        let water = if water.is_finite() {
            water.clamp(0.0, volume * 1.05)
        } else {
            0.0
        };
        // §3.4 items 7-8: absent oxygen means a full room.
        let oxygen = attr_f32(el, "oxygen", volume);
        let oxygen = if oxygen.is_finite() {
            oxygen.clamp(0.0, volume)
        } else {
            volume
        };
        let room_name = el.attr("roomname").unwrap_or("").to_owned();
        let lower = room_name.to_lowercase();
        let is_wet_room = attr_bool(el, "iswetroom", false)
            || ["ballast", "bilge", "airlock", "dockingport"]
                .iter()
                .any(|w| lower.contains(w));
        let (layer, hidden, disabled, depth) = Self::common(el);
        self.push(
            MapEntity {
                id,
                rect,
                layer,
                hidden_in_game: hidden,
                disabled,
                sprite_depth: depth,
                scale: 1.0,
                links: Vec::new(),
                kind: EntityKind::Hull(Hull {
                    water,
                    oxygen,
                    is_wet_room,
                    room_name,
                    ambient_light: attr_color(el, "ambientlight", [0; 4]),
                    ballast_flora: el
                        .children
                        .iter()
                        .find(|c| c.is("ballastflorabehavior"))
                        .map(|c| Box::new(self.saved_flora(c))),
                    paint: el.attr("backgroundsections").unwrap_or("").to_owned(),
                }),
            },
            link_ids,
            Vec::new(),
        );
        Ok(Some(()))
    }

    /// A hull's flora element with the runtime ids of the item ids it
    /// names (`ballast-flora.md` §18.3).
    fn saved_flora(&self, el: &Element) -> crate::entities::SavedFlora {
        let mut ids = Vec::new();
        for c in &el.children {
            let raw = if c.is("branch") {
                c.attr("claimed")
            } else if c.is("claimedtarget") {
                c.attr("id")
            } else {
                None
            };
            if let Some(v) = raw.and_then(|v| v.trim().parse::<i64>().ok())
                && !ids.iter().any(|(k, _)| *k == v)
            {
                ids.push((v, self.remap.get(v)));
            }
        }
        crate::entities::SavedFlora {
            element: el.clone(),
            ids,
        }
    }

    fn gap(&mut self, ids: &mut EntityIds, el: &Element) -> Result<Option<()>, LoadError> {
        let Some(rect) = Self::legacy_rect(el) else {
            self.issues
                .push("error while loading entity of the type Gap".to_owned());
            return Ok(None);
        };
        let id = self.take_id(ids, el)?;
        // Matches original behaviour: only the exact value `true` counts.
        let horizontal = match el.attr("horizontal") {
            Some(v) => v == "true",
            None => rect.h > rect.w,
        };
        let (layer, hidden, disabled, _) = Self::common(el);
        self.push(
            MapEntity {
                id,
                rect,
                layer,
                hidden_in_game: hidden,
                disabled,
                sprite_depth: None,
                scale: 1.0,
                links: Vec::new(),
                kind: EntityKind::Gap(Gap {
                    horizontal,
                    open: 1.0,
                }),
            },
            Vec::new(),
            Vec::new(),
        );
        Ok(Some(()))
    }

    fn waypoint(&mut self, ids: &mut EntityIds, el: &Element) -> Result<Option<()>, LoadError> {
        let get = |n: &str| el.attr(n).and_then(|v| v.trim().parse::<i32>().ok());
        let (Some(x), Some(y)) = (get("x"), get("y")) else {
            self.issues
                .push("error while loading entity of the type WayPoint".to_owned());
            return Ok(None);
        };
        let id = self.take_id(ids, el)?;
        let (layer, _, disabled, _) = Self::common(el);
        // `linkedtoN` (waypoint links, `ai-pathfinding.md` §2.1) are kept
        // as the entity's links; `ladders` and `gap` are remapped in
        // `resolve_references`.
        let raw_ref = |n: &str| el.attr(n).and_then(|v| values::parse_i32(v.trim()).ok());
        let mut links = Vec::new();
        for i in 0.. {
            let Some(v) = el.attr(&format!("linkedto{i}")) else {
                break;
            };
            if let Ok(v) = values::parse_i32(v.trim()) {
                links.push(i64::from(v));
            }
        }
        self.waypoint_refs.push((
            self.entities.len(),
            raw_ref("ladders").map(i64::from),
            raw_ref("gap").map(i64::from),
        ));
        self.push(
            MapEntity {
                id,
                rect: Rect { x, y, w: 16, h: 16 },
                layer,
                hidden_in_game: true,
                disabled,
                sprite_depth: None,
                scale: 1.0,
                links: Vec::new(),
                kind: EntityKind::WayPoint(WayPoint {
                    spawn: el.attr("spawn").unwrap_or("Path").to_owned(),
                    job: el
                        .attr("job")
                        .map(str::trim)
                        .filter(|j| !j.is_empty())
                        .map(str::to_owned),
                    id_card_tags: el
                        .attr("idcardtags")
                        .map(|v| {
                            v.split(',')
                                .map(|t| t.trim().to_lowercase())
                                .filter(|t| !t.is_empty())
                                .collect()
                        })
                        .unwrap_or_default(),
                    id_card_desc: el.attr("idcarddesc").unwrap_or("").to_owned(),
                    tags: values::identifier_list(el.attr("tags").unwrap_or(""))
                        .map(str::to_owned)
                        .collect(),
                    ladder: None,
                    gap: None,
                    exit_point_size: attr_vec2(el, "exitpointsize", [0.0, 0.0]),
                }),
            },
            links,
            Vec::new(),
        );
        Ok(Some(()))
    }

    fn linked_sub(&mut self, ids: &mut EntityIds, el: &'a Element) -> Result<(), LoadError> {
        let id = self.remap.next_after_max();
        let id = ids.take(id)?;
        let pos = attr_vec2(el, "pos", [0.0; 2]);
        let pos = [pos[0].trunc(), pos[1].trunc()];
        // `linkedto` is remapped by the parent (§3.7); bad lists are empty.
        let linked_to = el
            .attr("linkedto")
            .map(strict_ids)
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(|raw| self.remap.get(raw))
            .filter(|id| !id.is_null())
            .collect();
        let original_linked_to = el
            .attr("originallinkedto")
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|raw| self.remap.get(raw))
            .filter(|id| !id.is_null());
        let original_my_port = el
            .attr("originalmyport")
            .and_then(|v| v.trim().parse::<i64>().ok());
        self.linked_elements.push((self.entities.len(), el));
        self.push(
            MapEntity {
                id,
                rect: Rect {
                    x: pos[0] as i32,
                    y: pos[1] as i32,
                    w: 0,
                    h: 0,
                },
                layer: String::new(),
                hidden_in_game: true,
                disabled: false,
                sprite_depth: None,
                scale: 1.0,
                links: Vec::new(),
                kind: EntityKind::LinkedSub(LinkedSubPlaceholder {
                    pos,
                    child: None,
                    linked_to,
                    original_linked_to,
                    original_my_port,
                }),
            },
            Vec::new(),
            Vec::new(),
        );
        Ok(())
    }
}

/// The prefab's connection panel connections with the saved links matched
/// by index among `input`/`output` elements (§3.3.3, `power.md` §2.1).
/// Returns the records (without wires) and the raw links per connection.
fn connection_records(
    prefab: &ItemPrefab,
    components: &[Option<Element>],
) -> (Vec<ConnectionRecord>, RawLinks) {
    let Some(panel) = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("connectionpanel"))
    else {
        return (Vec::new(), Vec::new());
    };
    let is_connection = |c: &&Element| c.is("input") || c.is("output");
    let saved: Vec<&Element> = components
        .get(panel)
        .and_then(Option::as_ref)
        .map(|e| e.children.iter().filter(is_connection).collect())
        .unwrap_or_default();
    let mut records = Vec::new();
    let mut raw = Vec::new();
    let mut any_link = false;
    for (k, def) in prefab.components[panel]
        .element
        .children
        .iter()
        .filter(is_connection)
        .enumerate()
    {
        let output = def.is("output");
        let name = def
            .attr("name")
            .unwrap_or(if output { "output" } else { "input" })
            .to_owned();
        let power = match def.attr("ispower") {
            Some(v) => values::parse_bool(v).unwrap_or(false),
            None => matches!(name.as_str(), "power_in" | "power" | "power_out"),
        };
        let links: Vec<&Element> = saved
            .get(k)
            .map(|s| s.children_named("link").collect())
            .unwrap_or_default();
        let max_wires = def
            .attr("maxwires")
            .and_then(|v| values::parse_i32(v).ok())
            .map_or(5, |n| usize::try_from(n).unwrap_or(0))
            .max(links.len());
        let parsed: Vec<(i64, Option<u8>)> = links
            .iter()
            .filter_map(|l| {
                let w = l.attr("w").and_then(|v| v.trim().parse::<i64>().ok())?;
                let end = l
                    .attr("i")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .and_then(|i| u8::try_from(i).ok())
                    .filter(|i| *i < 2);
                Some((w, end))
            })
            .collect();
        any_link |= !parsed.is_empty();
        raw.push(parsed);
        records.push(ConnectionRecord {
            name,
            output,
            power,
            max_wires,
            wires: Vec::new(),
        });
    }
    if !any_link {
        raw.clear();
    }
    (records, raw)
}

/// Wire nodes: `x;y;x;y;…`, bad numbers 0, an odd trailing value ignored.
fn parse_nodes(value: &str) -> Vec<[f32; 2]> {
    let numbers: Vec<f32> = value
        .split(';')
        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
        .collect();
    numbers.as_chunks::<2>().0.to_vec()
}

/// How many of these entities' components are wearables.
// Matches original behaviour: a wearable picks its look when it is made, with a draw from the synced
// stream, also when there is nothing to choose from. Whatever is loaded while a level is generated
// moves the stream on by this much.
pub fn wearable_draws(entities: &[MapEntity], prefabs: &MapPrefabs) -> usize {
    { entities.iter() }
        .filter_map(|e| match &e.kind {
            EntityKind::Item(i) => prefabs.items.get(i.prefab),
            _ => None,
        })
        .map(|p| p.wearables.len())
        .sum()
}

/// Draws what [`wearable_draws`] counts for the submarines from number `first` on: those a call of
/// [`World::load_submarine`] has just loaded.
pub fn draw_wearables(world: &World, first: usize, prefabs: &MapPrefabs, rng: &mut impl GameRng) {
    let loaded = world.submarines.iter().skip(first);
    let count: usize = loaded.map(|s| wearable_draws(&s.entities, prefabs)).sum();
    for _ in 0..count {
        rng.next_double();
    }
}

impl World {
    /// An empty world (nothing loaded).
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads a submarine from its root element and places its origin at
    /// `position`. Returns the index of the loaded sub; linked subs are
    /// loaded after it (§5).
    pub fn load_submarine(
        &mut self,
        root: &Element,
        prefabs: &MapPrefabs,
        position: [f32; 2],
    ) -> Result<usize, LoadError> {
        self.load(root, prefabs, position, None, None)
    }

    fn load(
        &mut self,
        root: &Element,
        prefabs: &MapPrefabs,
        position: [f32; 2],
        parent: Option<usize>,
        own_port: Option<i64>,
    ) -> Result<usize, LoadError> {
        let version = match root.attr("gameversion") {
            Some(v) => parse_version(v).ok_or_else(|| LoadError::Version(v.to_owned()))?,
            None => [0; 4],
        };
        let sub_id = self.ids.take_submarine()?;
        let offset = self.ids.next_offset();
        let remap = match IdRemap::new(root.children.iter().map(file_id), offset) {
            Ok(r) => r,
            Err(e) => {
                self.ids.free(sub_id);
                return Err(e.into());
            }
        };
        let mut loader =
            match load_entity_list(&mut self.ids, root, prefabs, remap, offset, version, true) {
                Ok(l) => l,
                Err(e) => {
                    self.ids.free(sub_id);
                    return Err(e);
                }
            };
        let name = root.attr("name").unwrap_or("").to_owned();
        let sub_type = root.attr("type").unwrap_or("Player").to_owned();
        hide_layers(root, &mut loader.entities);
        let index = self.submarines.len();
        let linked: Vec<(usize, Element)> = loader
            .linked_elements
            .iter()
            .map(|(i, e)| (*i, (*e).clone()))
            .collect();
        let flag = |name: &str| {
            root.attr(name)
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or(false)
        };
        let initial_supplies_spawned = flag("initialsuppliesspawned");
        let manually_outfitted = flag("ismanuallyoutfitted");
        // `originalmyport` goes through this sub's own remap (§3.7).
        let own_port = own_port
            .map(|raw| loader.remap.get(raw))
            .filter(|id| !id.is_null());
        self.submarines.push(Submarine {
            id: sub_id,
            name,
            sub_type,
            initial_supplies_spawned,
            manually_outfitted,
            hull_decals: std::mem::take(&mut loader.hull_decals),
            game_version: version,
            containers: std::mem::take(&mut loader.container_report),
            entities: loader.entities,
            position,
            issues: loader.issues,
            parent,
            docked_at_load: own_port.map(|p| (EntityId::NULL, p)),
            left_here: false,
            id_offset: offset,
            context: crate::upgrades::SubContext::from_root(root),
        });
        // Linked subs load after the parent's post-load steps (§4.5).
        for (entity_index, element) in linked {
            let EntityKind::LinkedSub(placeholder) =
                self.submarines[index].entities[entity_index].kind.clone()
            else {
                continue;
            };
            // A campaign leaves some behind (§3.7 step 2): the placeholder
            // stays, and the save writer keeps its element.
            let rules = self.linked_rules.clone();
            let restored = rules.restore
                || element
                    .attr("purchasedlostshuttle")
                    .is_some_and(|v| values::parse_bool(v).unwrap_or(false));
            let elsewhere = element
                .attr("location")
                .filter(|l| !l.trim().is_empty())
                .is_some_and(|l| rules.level_seed.as_ref().is_some_and(|s| s != l));
            if elsewhere && !restored {
                continue;
            }
            let (pos, mut linked_to, my_port) = (
                placeholder.pos,
                placeholder.linked_to,
                placeholder.original_my_port,
            );
            if restored {
                linked_to.extend(placeholder.original_linked_to);
            }
            let has_hull = element.children.iter().any(|c| c.is("hull"));
            if element.children.is_empty() || !has_hull {
                self.submarines[index]
                    .issues
                    .push("failed to load a linked submarine (empty or without hulls)".to_owned());
                continue;
            }
            // §3.7 step 4: where it was left, or beside its parent.
            let left_at = Some(attr_vec2(&element, "worldpos", [0.0; 2]))
                .filter(|p| *p != [0.0; 2])
                .map(|[x, y]| [rules.mirrored_width.map_or(x, |w| w - x), y]);
            let world_pos = left_at.unwrap_or([position[0] + pos[0], position[1] + pos[1]]);
            match self.load(&element, prefabs, world_pos, Some(index), my_port) {
                Ok(child) => {
                    if let EntityKind::LinkedSub(p) =
                        &mut self.submarines[index].entities[entity_index].kind
                    {
                        p.child = Some(child);
                    }
                    // Docking placement (§3.7 step 4, docking-port.md §2.4).
                    crate::sim::docking::placement::place_linked(
                        self, index, child, &linked_to, prefabs,
                    );
                    let sub = &mut self.submarines[child];
                    let docked = sub.docked_at_load.is_some();
                    sub.left_here = left_at.is_some() && !docked;
                    let beside = attr_vec2(&element, "posrelativetomainsub", [0.0; 2]);
                    if left_at.is_none() && sub.position == world_pos && beside != [0.0; 2] {
                        sub.position = [position[0] + beside[0], position[1] + beside[1]];
                    }
                    if rules.restore && docked {
                        make_whole(sub);
                    }
                }
                Err(e) => self.submarines[index]
                    .issues
                    .push(format!("linked submarine failed to load: {e}")),
            }
        }
        Ok(index)
    }
}

/// Creates the entities of one entity list (a sub root, an outpost module
/// or hallway) with `remap` at `offset`, then resolves the references
/// among them (§1.3, §3, §6.1–§6.3). With `recenter`, the list is moved to
/// its hull box centre first (§5 step 7). An error aborts the list after
/// freeing the ids it took.
pub(crate) fn load_entity_list<'a>(
    ids: &mut EntityIds,
    root: &'a Element,
    prefabs: &'a MapPrefabs,
    remap: IdRemap,
    offset: u16,
    version: Version,
    recenter_list: bool,
) -> Result<EntityList<'a>, LoadError> {
    let mut loader = Loader {
        prefabs,
        version,
        remap,
        offset,
        issues: Vec::new(),
        entities: Vec::new(),
        links: Vec::new(),
        contained: Vec::new(),
        container_report: ContainerLoadReport::default(),
        wire_refs: Vec::new(),
        raw_connections: Vec::new(),
        raw_hanging: Vec::new(),
        linked_elements: Vec::new(),
        waypoint_refs: Vec::new(),
        upgrade_sub: crate::upgrades::SubContext::from_root(root),
        hull_decals: Vec::new(),
        sources: Vec::new(),
        current: 0,
    };
    // Vent conversion (§3.3.1): not needed for drawing; reported only.
    for (index, child) in root.children.iter().enumerate() {
        loader.current = index;
        let result = match child.name.to_ascii_lowercase().as_str() {
            "structure" => loader.structure(ids, child),
            "item" => loader.item(ids, child),
            "hull" => loader.hull(ids, child),
            "gap" => loader.gap(ids, child),
            "waypoint" => loader.waypoint(ids, child),
            "linkedsubmarine" => loader.linked_sub(ids, child).map(|()| Some(())),
            other => {
                loader
                    .issues
                    .push(format!("could not find a entity of the type \"{other}\""));
                Ok(None)
            }
        };
        match result {
            Ok(_) => {}
            Err(LoadError::Ids(IdError::Taken(id))) => {
                loader
                    .issues
                    .push(format!("ID {id} is taken; element skipped"));
            }
            Err(e) => {
                for entity in &loader.entities {
                    ids.free(entity.id);
                }
                return Err(e);
            }
        }
    }
    if recenter_list {
        recenter(&mut loader.entities);
    }
    resolve_references(&mut loader);
    Ok(EntityList {
        entities: loader.entities,
        issues: loader.issues,
        container_report: loader.container_report,
        hull_decals: loader.hull_decals,
        linked_elements: loader.linked_elements,
        remap: loader.remap,
        sources: loader.sources,
    })
}

/// The entities one entity list created ([`load_entity_list`]).
pub(crate) struct EntityList<'a> {
    /// Entities in creation order.
    pub entities: Vec<MapEntity>,
    /// Errors and warnings.
    pub issues: Vec<String>,
    /// What happened to the saved container contents.
    pub container_report: ContainerLoadReport,
    /// Saved decals per hull.
    pub hull_decals: Vec<(EntityId, Vec<Element>)>,
    /// Inline element of each linked sub placeholder, by entity index.
    pub linked_elements: Vec<(usize, &'a Element)>,
    /// The remap the list used.
    pub remap: IdRemap,
    /// Index of each entity's element among the root's children.
    pub sources: Vec<usize>,
}

/// Moves every entity so the snapped centre of the hulls' bounding box is
/// the origin (§5 step 7).
pub(crate) fn recenter(entities: &mut [MapEntity]) {
    let hulls: Vec<Rect> = entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .map(|e| e.rect)
        .collect();
    if hulls.is_empty() {
        return;
    }
    let left = hulls.iter().map(|r| r.x).min().unwrap_or(0);
    let right = hulls.iter().map(|r| r.x + r.w).max().unwrap_or(0);
    let top = hulls.iter().map(|r| r.y).max().unwrap_or(0);
    let bottom = hulls.iter().map(|r| r.bottom()).min().unwrap_or(0);
    let snap = |v: f32| ((v / 16.0).trunc() * 16.0) as i32;
    let cx = snap((left + right) as f32 / 2.0);
    let cy = snap((top + bottom) as f32 / 2.0);
    if cx == 0 && cy == 0 {
        return;
    }
    for e in entities {
        e.rect.x -= cx;
        e.rect.y -= cy;
        if let EntityKind::Item(item) = &mut e.kind {
            for n in &mut item.wire_nodes {
                n[0] -= cx as f32;
                n[1] -= cy as f32;
            }
        }
        if let EntityKind::LinkedSub(p) = &mut e.kind {
            p.pos[0] -= cx as f32;
            p.pos[1] -= cy as f32;
        }
    }
}

/// Resolves links and container contents, counts wire links and opens
/// gaps linked to doors (§6.1–§6.3).
fn resolve_references(loader: &mut Loader<'_>) {
    let by_id: HashMap<EntityId, usize> = loader
        .entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, i))
        .collect();
    let remap = &loader.remap;
    for (i, raw) in loader.links.iter().enumerate() {
        let links: Vec<EntityId> = raw
            .iter()
            .map(|id| remap.get(*id))
            .filter(|id| by_id.contains_key(id))
            .collect();
        loader.entities[i].links = links;
    }
    // Waypoint ladder and gap references (`ai-pathfinding.md` §2.2).
    for &(i, ladder, gap) in &loader.waypoint_refs {
        let resolve = |raw: Option<i64>| {
            raw.map(|r| remap.get(r))
                .filter(|id| by_id.contains_key(id))
        };
        let (ladder, gap) = (resolve(ladder), resolve(gap));
        if let Some(EntityKind::WayPoint(w)) = loader.entities.get_mut(i).map(|e| &mut e.kind) {
            w.ladder = ladder;
            w.gap = gap;
        }
    }
    // Container contents with the container rules (item-containers.md
    // §10.2): ids are remapped; the rules decide what ends up inside.
    let raw: Vec<Vec<Vec<Vec<EntityId>>>> = loader
        .contained
        .iter()
        .map(|containers| {
            containers
                .iter()
                .map(|slots| {
                    slots
                        .iter()
                        .map(|stack| stack.iter().map(|id| remap.get(*id)).collect())
                        .collect()
                })
                .collect()
        })
        .collect();
    loader.container_report = crate::sim::inventory::load::fill_records(
        &mut loader.entities,
        &raw,
        loader.prefabs,
        loader.version,
    );
    for raw in &loader.wire_refs {
        if let Some(&j) = by_id.get(&remap.get(*raw))
            && let EntityKind::Item(item) = &mut loader.entities[j].kind
        {
            item.wire_links = item.wire_links.saturating_add(1);
        }
    }
    // Connection links: remapped, kept only when the target is a wire item.
    for (i, raw) in &loader.raw_connections {
        let resolved: Vec<Vec<WireLink>> = raw
            .iter()
            .map(|links| {
                links
                    .iter()
                    .filter_map(|&(w, end)| {
                        let wire = remap.get(w);
                        let &j = by_id.get(&wire)?;
                        match &loader.entities[j].kind {
                            EntityKind::Item(it)
                                if loader.prefabs.items[it.prefab].wire.is_some() =>
                            {
                                Some(WireLink { wire, end })
                            }
                            _ => None,
                        }
                    })
                    .collect()
            })
            .collect();
        if let EntityKind::Item(item) = &mut loader.entities[*i].kind {
            for (record, wires) in item.connections.iter_mut().zip(resolved) {
                record.wires = wires;
            }
        }
    }
    // Hanging wires of connection panels (`signals.md` §12.1).
    for (i, raw) in &loader.raw_hanging {
        let wires: Vec<EntityId> = raw
            .iter()
            .map(|&w| remap.get(w.max(0)))
            .filter(|w| {
                by_id.get(w).is_some_and(|&j| {
                    matches!(&loader.entities[j].kind,
                        EntityKind::Item(it) if loader.prefabs.items[it.prefab].wire.is_some())
                })
            })
            .collect();
        if let EntityKind::Item(item) = &mut loader.entities[*i].kind {
            item.disconnected_wires = wires;
        }
    }
    // Doors set the open state of their first linked gap.
    let mut gap_state: Vec<(usize, f32)> = Vec::new();
    for e in &loader.entities {
        if let EntityKind::Item(item) = &e.kind
            && loader.prefabs.items[item.prefab].door.is_some()
            && let Some(&g) = e
                .links
                .iter()
                .filter_map(|id| by_id.get(id))
                .find(|&&g| matches!(loader.entities[g].kind, EntityKind::Gap(_)))
        {
            let open = if item.door_open || item.condition <= 0.0 {
                1.0
            } else {
                0.0
            };
            gap_state.push((g, open));
        }
    }
    for (g, open) in gap_state {
        if let EntityKind::Gap(gap) = &mut loader.entities[g].kind {
            gap.open = open;
        }
    }
}

/// Disables entities on layers hidden by default (§6.5).
pub(crate) fn hide_layers(root: &Element, entities: &mut [MapEntity]) {
    let Some(list) = root.attr("layerhiddenbydefault") else {
        return;
    };
    let hidden: Vec<String> = values::identifier_list(list)
        .map(str::to_ascii_lowercase)
        .collect();
    for e in entities {
        if !e.layer.is_empty() && hidden.contains(&e.layer.to_ascii_lowercase()) {
            e.disabled = true;
        }
    }
}

/// The record of an item element that stands on its own: in a character's
/// inventory (`save-format.md` §5.9.4) or on the way to another submarine.
/// Read like an item of a submarine, but its references to other entities
/// lead nowhere. `version` is that of the document it comes from.
pub fn lone_item_record(
    prefabs: &MapPrefabs,
    el: &Element,
    version: Version,
    issues: &mut Vec<String>,
) -> Option<Item> {
    let mut ids = EntityIds::new();
    let mut loader = Loader {
        prefabs,
        version,
        remap: IdRemap::discarding(),
        offset: 1,
        issues: Vec::new(),
        entities: Vec::new(),
        links: Vec::new(),
        contained: Vec::new(),
        container_report: ContainerLoadReport::default(),
        wire_refs: Vec::new(),
        raw_connections: Vec::new(),
        raw_hanging: Vec::new(),
        linked_elements: Vec::new(),
        waypoint_refs: Vec::new(),
        upgrade_sub: crate::upgrades::SubContext::default(),
        hull_decals: Vec::new(),
        sources: Vec::new(),
        current: 0,
    };
    let read = loader.item(&mut ids, el);
    issues.append(&mut loader.issues);
    if let Err(e) = read {
        issues.push(e.to_string());
    }
    match loader.entities.pop()?.kind {
        EntityKind::Item(item) => Some(*item),
        _ => None,
    }
}

/// The record of an item created after loading: prefab values, full
/// condition, its panel's connections without wires (`circuit-box.md`
/// §5.1, `wiring.md` §7.2 for runtime wires).
pub(crate) fn default_item_record(prefab_index: usize, prefab: &ItemPrefab) -> Item {
    let (connections, _) = connection_records(prefab, &[]);
    Item {
        prefab: prefab_index,
        flipped: [false; 2],
        rotation: 0.0,
        sprite_color: prefab.sprite_color,
        condition: 100.0,
        max_repair_condition_multiplier: 1.0,
        health_multiplier: 1.0,
        invulnerable_to_damage: false,
        impact: [None; 3],
        components: vec![None; prefab.components.len()],
        unknown_components: Vec::new(),
        item_stats: None,
        contained: Vec::new(),
        containers: Vec::new(),
        container: None,
        wire_nodes: Vec::new(),
        wire_links: 0,
        disconnected_wires: Vec::new(),
        connections,
        tags: prefab.tags.clone(),
        // Prefab values (`light-component.md` §2.1).
        lights: prefab
            .lights
            .iter()
            .enumerate()
            .map(|(li, def)| LightState {
                light: li,
                range: def.range,
                color: def.color,
                is_on: def.is_on,
                cast_shadows: def.cast_shadows,
                draw_behind_subs: def.draw_behind_subs,
            })
            .collect(),
        door_open: false,
        attached: false,
        rotation_limits: None,
        non_interactable: false,
        non_player_team_interactable: false,
        display_side_by_side: false,
        ignored: false,
        to_deconstruct: false,
        upgrades: Vec::new(),
        upgraded_properties: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn prefabs() -> MapPrefabs {
        let items = Document::parse(
            r#"<Items>
              <Item identifier="lamp"><Sprite texture="l.png" sourcerect="0,0,16,16" depth="0.8"/><LightComponent range="200" ison="true"/></Item>
              <Item identifier="crate"><Sprite texture="c.png" sourcerect="0,0,32,32"/><ItemContainer hideitems="false"/></Item>
              <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,10,100"/><Door/></Item>
              <Item identifier="mask"><Sprite texture="m.png" sourcerect="0,0,16,16"/><Wearable slots="Any,Head"/></Item>
            </Items>"#,
        )
        .unwrap();
        let structures = Document::parse(
            r#"<prefabs><wall identifier="wall" body="true"><Sprite texture="w.png" sourcerect="0,0,64,64" depth="0.1"/></wall></prefabs>"#,
        )
        .unwrap();
        // Leak the documents for the test's lifetime.
        let items: &'static Document = Box::leak(Box::new(items));
        let structures: &'static Document = Box::leak(Box::new(structures));
        MapPrefabs::build(&[
            PrefabFile {
                root: &items.root,
                priority: 0,
                package: "Vanilla",
                folder: String::new(),
                resolve: &none,
                kind: PrefabKind::Item,
            },
            PrefabFile {
                root: &structures.root,
                priority: 0,
                package: "Vanilla",
                folder: String::new(),
                resolve: &none,
                kind: PrefabKind::Structure,
            },
        ])
    }

    const SUB: &str = r#"<Submarine name="T" gameversion="1.15.40.0">
        <Hull ID="5" rect="-96,64,192,128" water="100000"/>
        <Structure ID="9" name="w" identifier="wall" rect="-96,64,192,16" SpriteDepth="0.1"/>
        <Item ID="7" name="" identifier="crate" rect="0,0,32,32"><ItemContainer contained="8,,"/></Item>
        <Item ID="8" name="" identifier="lamp" rect="0,0,16,16"/>
        <Item ID="12" name="" identifier="door" rect="40,0,10,100" linked="14"><Door IsOpen="False"/></Item>
        <Gap ID="14" rect="40,0,10,100" horizontal="True"/>
        <Item ID="15" name="" identifier="missing" rect="0,0,1,1"/>
        <Spawnpoint ID="20"/>
        <WayPoint ID="21" x="0" y="0" spawn="Human"/>
    </Submarine>"#;

    #[test]
    fn loads_with_remapped_ids_and_references() {
        let prefabs = prefabs();
        let doc = Document::parse(SUB).unwrap();
        let mut world = World::new();
        let index = world.load_submarine(&doc.root, &prefabs, [0.0; 2]).unwrap();
        let sub = &world.submarines[index];
        assert_eq!(sub.id, EntityId(65_532));
        let ids: Vec<u16> = sub.entities.iter().map(|e| e.id.0).collect();
        // File ids 5,7,8,9,12,14,15,20,21 → 1..9 in order; 15 (missing
        // prefab) and 20 (unknown element) leave holes.
        assert_eq!(ids, vec![1, 4, 2, 3, 5, 6, 9]);
        assert_eq!(sub.issues.len(), 2, "{:?}", sub.issues);
        let EntityKind::Item(crate_item) = &sub.entities[2].kind else {
            panic!()
        };
        assert_eq!(crate_item.contained[0], vec![EntityId(3)]);
        let EntityKind::Item(lamp) = &sub.entities[3].kind else {
            panic!()
        };
        assert_eq!(lamp.container, Some(EntityId(2)));
        assert!(lamp.lights[0].is_on && lamp.lights[0].range == 200.0);
        let EntityKind::Gap(gap) = &sub.entities[5].kind else {
            panic!()
        };
        // `True` is not `true`; the door is closed.
        assert!(!gap.horizontal);
        assert_eq!(gap.open, 0.0);
        let EntityKind::Hull(hull) = &sub.entities[0].kind else {
            panic!()
        };
        // Water is clamped to 1.05 × the volume.
        assert_eq!(hull.water, 192.0 * 128.0 * 1.05);
        // A second sub starts after the first one's largest id.
        let second = world.load_submarine(&doc.root, &prefabs, [0.0; 2]).unwrap();
        assert_eq!(world.submarines[second].id, EntityId(65_531));
        assert_eq!(world.submarines[second].entities[0].id, EntityId(10));
    }

    #[test]
    fn duplicate_ids_abort_and_recentring() {
        let prefabs = prefabs();
        let dup = Document::parse(
            r#"<Submarine><Hull ID="1" rect="0,0,1,1"/><Gap ID="1" rect="0,0,1,1"/></Submarine>"#,
        )
        .unwrap();
        let mut world = World::new();
        assert!(world.load_submarine(&dup.root, &prefabs, [0.0; 2]).is_err());
        assert!(world.ids.is_empty());
        // Hull box centred at (40, 25) moves by (−32, −16).
        let off =
            Document::parse(r#"<Submarine><Hull ID="1" rect="0,50,80,50"/></Submarine>"#).unwrap();
        let i = world.load_submarine(&off.root, &prefabs, [0.0; 2]).unwrap();
        assert_eq!(
            world.submarines[i].entities[0].rect,
            Rect {
                x: -32,
                y: 34,
                w: 80,
                h: 50
            }
        );
    }

    #[test]
    fn structure_rotation_is_wrapped_in_radians() {
        // wall-damage.md §6.3 step 3: the setter converts, then wraps in
        // f32 radians, so 225° does not become the −135° case.
        let prefabs = prefabs();
        let doc = Document::parse(
            r#"<Submarine><Hull ID="1" rect="0,50,80,50"/>
              <Structure ID="2" name="w" identifier="wall" rect="0,50,64,64" Rotation="225"/>
              <Structure ID="3" name="w" identifier="wall" rect="0,50,64,64" Rotation="315"/></Submarine>"#,
        )
        .unwrap();
        let mut world = World::new();
        let i = world.load_submarine(&doc.root, &prefabs, [0.0; 2]).unwrap();
        let rotations: Vec<f32> = world.submarines[i]
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Structure(s) => {
                    Some(crate::sim::walls::rotation_from_degrees(s.rotation))
                }
                _ => None,
            })
            .collect();
        let rad = crate::sim::walls::deg_to_rad;
        let tau = std::f32::consts::TAU;
        assert_eq!(rotations, vec![rad(225.0) - tau, rad(315.0) - tau]);
        assert_ne!(rotations[0], rad(-135.0));
    }

    /// `level-ruins-wrecks.md` §3.6: what is worn makes a synced draw when it is loaded.
    #[test]
    fn wearables_move_the_synced_stream_on() {
        use abyssal_core::random::MtRandom;
        let prefabs = prefabs();
        let worn = Document::parse(
            r#"<Submarine name="W" gameversion="1.15.40.0">
                <Hull ID="1" rect="-96,64,192,128"/>
                <Item ID="2" name="" identifier="mask" rect="0,0,16,16"/>
                <Item ID="3" name="" identifier="lamp" rect="0,0,16,16"/>
                <Item ID="4" name="" identifier="mask" rect="20,0,16,16"/>
            </Submarine>"#,
        )
        .unwrap();
        let mut world = World::new();
        world
            .load_submarine(&worn.root, &prefabs, [0.0; 2])
            .unwrap();
        let first = world.submarines.len();
        let plain = Document::parse(SUB).unwrap();
        world
            .load_submarine(&plain.root, &prefabs, [0.0; 2])
            .unwrap();
        // After `skipped` draws the streams go on alike.
        let after = |from: usize, skipped: usize| {
            let (mut a, mut b) = (MtRandom::from_u32(7), MtRandom::from_u32(7));
            draw_wearables(&world, from, &prefabs, &mut a);
            for _ in 0..skipped {
                b.next_double();
            }
            a.next_int() == b.next_int()
        };
        assert!(after(0, 2), "both masks");
        assert!(after(first, 0), "only what was loaded last");
    }

    #[test]
    fn versions_and_rects() {
        assert_eq!(parse_version("1.15.40.0"), Some([1, 15, 40, 0]));
        assert_eq!(parse_version("1.2"), Some([1, 2, 0, 0]));
        assert_eq!(parse_version("abc"), None);
        assert_eq!(
            Rect::parse("8.5,2,3,4"),
            Some(Rect {
                x: 0,
                y: 2,
                w: 3,
                h: 4
            })
        );
        assert_eq!(Rect::parse("1"), None);
        assert_eq!(wrap_degrees(270.0), -90.0);
        assert_eq!(wrap_degrees(-180.0), 180.0);
        assert_eq!(parse_nodes("1;2;3;x;5"), vec![[1.0, 2.0], [3.0, 0.0]]);
    }
}
