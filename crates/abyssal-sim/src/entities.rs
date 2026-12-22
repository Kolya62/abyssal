// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Map entity records as loaded from a submarine file.
//! Rules: `docs/specs/submarine-format.md` §3.

use abyssal_xml::Element;

use crate::EntityId;

/// A map entity rectangle in sub-local display units: `(x, y)` is the
/// top-left corner with Y up, so the entity covers `x … x+w`, `y−h … y`
/// (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge (Y up).
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// Parses `x,y,w,h` with plain integer components (a bad component is
    /// 0); fewer than 2 components give `None` (§2.1).
    pub fn parse(value: &str) -> Option<Self> {
        let parts: Vec<i32> = value
            .split(',')
            .map(|c| c.trim().parse::<i32>().unwrap_or(0))
            .collect();
        if parts.len() < 2 {
            return None;
        }
        let get = |i: usize| parts.get(i).copied().unwrap_or(0);
        Some(Self {
            x: get(0),
            y: get(1),
            w: get(2),
            h: get(3),
        })
    }

    /// The centre (real division).
    pub fn center(&self) -> [f32; 2] {
        [
            self.x as f32 + self.w as f32 / 2.0,
            self.y as f32 - self.h as f32 / 2.0,
        ]
    }

    /// Bottom edge.
    pub fn bottom(&self) -> i32 {
        self.y - self.h
    }

    /// True if the point lies inside (edges included).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x as f32
            && p[0] <= (self.x + self.w) as f32
            && p[1] <= self.y as f32
            && p[1] >= self.bottom() as f32
    }
}

/// A structure instance (§3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Structure {
    /// Index into the structure prefabs.
    pub prefab: usize,
    /// Instance flips.
    pub flipped: [bool; 2],
    /// `Rotation` attribute in degrees as written in the file. The stored
    /// rotation of the original (radians, wrapped in f32) is
    /// [`crate::sim::walls::rotation_from_degrees`] of this value.
    pub rotation: f32,
    /// Sprite colour.
    pub sprite_color: [u8; 4],
    /// Texture scale.
    pub texture_scale: [f32; 2],
    /// Texture offset.
    pub texture_offset: [f32; 2],
    /// Casts shadows.
    pub cast_shadow: bool,
    /// Draws a drop shadow.
    pub use_drop_shadow: bool,
    /// Drop shadow offset (`0,0` = automatic).
    pub drop_shadow_offset: [f32; 2],
    /// Damage per wall section index, raw as saved (`wall-damage.md`
    /// §10.1: no clamp, indices not checked yet).
    pub sections: Vec<(i32, f32)>,
    /// Sections the crew was ordered to ignore.
    pub ignored_sections: Vec<usize>,
    /// `MaxHealth` (default 100 when absent, not the prefab health:
    /// `wall-damage.md` §3.4).
    pub max_health: f32,
    /// `Indestructible`, falling back to the prefab's flag when absent
    /// (`wall-damage.md` §2).
    pub indestructible: bool,
    /// `DisableCollision`: no body, no damage (`wall-damage.md` §2).
    pub disable_collision: bool,
    /// `CrushDepth` (default 3500, never below it; `upgrades.md` §8).
    pub crush_depth: f32,
    /// Stored upgrades in document order (`upgrades.md` §7, §9).
    pub upgrades: Vec<crate::upgrades::UpgradeEntry>,
}

/// State of a light component (§3.3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LightState {
    /// Index among the prefab's lights.
    pub light: usize,
    /// Range.
    pub range: f32,
    /// Colour.
    pub color: [u8; 4],
    /// On.
    pub is_on: bool,
    /// Casts shadows.
    pub cast_shadows: bool,
    /// Background light.
    pub draw_behind_subs: bool,
}

/// One end of a wire attached to a connection (§3.3.3 `ConnectionPanel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireLink {
    /// Runtime id of the wire item.
    pub wire: EntityId,
    /// Which end of the wire (0 or 1); `None` = the wire picks a free end.
    pub end: Option<u8>,
}

/// A connection of an item's connection panel (§3.3.3, `power.md` §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionRecord {
    /// Name from the prefab (`output` / `input` when absent).
    pub name: String,
    /// An `output` element (otherwise an input).
    pub output: bool,
    /// Carries power (`ispower`, else the name is `power_in`, `power` or
    /// `power_out`, case-sensitive).
    pub power: bool,
    /// Maximum wire count: prefab `maxwires` (default 5), raised to the
    /// saved link count.
    pub max_wires: usize,
    /// Saved wire links in file order, wires that exist only.
    pub wires: Vec<WireLink>,
}

/// An item instance (§3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Index into the item prefabs.
    pub prefab: usize,
    /// Instance flips.
    pub flipped: [bool; 2],
    /// Rotation in degrees.
    pub rotation: f32,
    /// Sprite colour.
    pub sprite_color: [u8; 4],
    /// Condition in percent of the max condition.
    pub condition: f32,
    /// `MaxRepairConditionMultiplier` (item attribute, ≥ 0, default 1):
    /// part of the max condition (`signal-components.md` §25.5).
    pub max_repair_condition_multiplier: f32,
    /// `HealthMultiplier` (item attribute, ≥ 0, default 1): part of the max
    /// condition (`repair.md` §1.1).
    pub health_multiplier: f32,
    /// `InvulnerableToDamage` (`repair.md` §1.1).
    pub invulnerable_to_damage: bool,
    /// `ImpactTolerance`, `ImpactDamage` and `ImpactDamageProbability` of
    /// this item (`repair.md` §5.6; `None` = prefab values).
    pub impact: [Option<f32>; 3],
    /// Component elements from the file, aligned with the prefab's
    /// components (`None` = prefab values).
    pub components: Vec<Option<Element>>,
    /// Component elements that match none of the prefab's components (DLC
    /// or plugin components), kept to be written back unchanged
    /// (`misc-item-components.md` §7).
    pub unknown_components: Vec<UnknownComponent>,
    /// `<itemstats>`: what talents gave the item
    /// (`talents/05-stats-and-effects.md` §5.4).
    pub item_stats: Option<Element>,
    /// Container slots (each a stack of items).
    pub contained: Vec<Vec<EntityId>>,
    /// Every container's slots after loading (`item-containers.md` §10.2);
    /// `contained` is the first one's.
    pub containers: Vec<Vec<Vec<EntityId>>>,
    /// The container this item is in.
    pub container: Option<EntityId>,
    /// Wire nodes (sub-local).
    pub wire_nodes: Vec<[f32; 2]>,
    /// How many connection panel links refer to this wire.
    pub wire_links: u8,
    /// Wires hanging on this item's connection panel (`disconnectedwires`,
    /// remapped; wire items only), `signals.md` §12.1.
    pub disconnected_wires: Vec<EntityId>,
    /// Connection panel connections aligned with the prefab's `input` /
    /// `output` elements (empty without a connection panel).
    pub connections: Vec<ConnectionRecord>,
    /// Tags: the instance `Tags` attribute, else the prefab's.
    pub tags: Vec<String>,
    /// Light component states.
    pub lights: Vec<LightState>,
    /// Door open (0 or 1).
    pub door_open: bool,
    /// Attached to a wall (holdables).
    pub attached: bool,
    /// Turret rotation limits in degrees.
    pub rotation_limits: Option<[f32; 2]>,
    /// `NonInteractable` (`interaction.md` §1.2).
    pub non_interactable: bool,
    /// `NonPlayerTeamInteractable`.
    pub non_player_team_interactable: bool,
    /// `DisplaySideBySideWhenLinked` (`interaction.md` §3.4 step 7).
    pub display_side_by_side: bool,
    /// `OrderedToBeIgnored`: the crew was ordered to leave it alone.
    pub ignored: bool,
    /// `markedfordeconstruction`.
    pub to_deconstruct: bool,
    /// Stored upgrades in document order (`upgrades.md` §7, §9); their
    /// results are already in `components` and `health_multiplier`.
    pub upgrades: Vec<crate::upgrades::UpgradeEntry>,
    /// Item-level properties set by upgrades that the record has no field
    /// for (lower-case name, text), e.g. `offsetonselectedmultiplier`.
    pub upgraded_properties: Vec<(String, String)>,
}

/// A component element of a saved item that matched no component of the
/// prefab (`misc-item-components.md` §7): kept as read.
#[derive(Debug, Clone, PartialEq)]
pub struct UnknownComponent {
    /// The prefab component whose element came last before it in the file
    /// (`None`: before every matched component element).
    pub after: Option<usize>,
    /// The element as read.
    pub element: Element,
}

impl Item {
    /// The component elements to write, in order: `known` (prefab
    /// component index, element) in component order, with every unknown
    /// element put back after the element it followed in the file
    /// (`misc-item-components.md` §7). An unknown element whose
    /// predecessor is not written goes after the last written one before
    /// that index.
    pub fn component_elements_for_save(&self, known: Vec<(usize, Element)>) -> Vec<Element> {
        let mut out = Vec::with_capacity(known.len() + self.unknown_components.len());
        let mut rest: Vec<&UnknownComponent> = self.unknown_components.iter().collect();
        let flush = |out: &mut Vec<Element>, rest: &mut Vec<&UnknownComponent>, below: usize| {
            rest.retain(|u| {
                if u.after.is_none_or(|a| a < below) {
                    out.push(u.element.clone());
                    false
                } else {
                    true
                }
            });
        };
        for (k, el) in known {
            flush(&mut out, &mut rest, k);
            out.push(el);
        }
        flush(&mut out, &mut rest, usize::MAX);
        out
    }
}

/// A hull (§3.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Hull {
    /// Water volume (area units).
    pub water: f32,
    /// Oxygen volume (area units, 0 … volume).
    pub oxygen: f32,
    /// Wet room (`IsWetRoom`, forced for ballast, bilge, airlock and
    /// docking port rooms).
    pub is_wet_room: bool,
    /// Room name text key.
    pub room_name: String,
    /// Ambient light inside (default transparent → black).
    pub ambient_light: [u8; 4],
    /// The saved `<BallastFloraBehavior>` child (`ballast-flora.md` §18.3),
    /// loaded by the simulation; the first one when there are several.
    pub ballast_flora: Option<Box<SavedFlora>>,
    /// The saved `backgroundsections`: paint and dirt (`decals.md` §12).
    pub paint: String,
}

/// A hull's saved ballast flora element and the runtime ids of the item
/// ids it names (`ballast-flora.md` §18.3, `submarine-format.md` §4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SavedFlora {
    /// The element as saved.
    pub element: Element,
    /// File id → runtime id of every `claimed` and `ClaimedTarget id`.
    pub ids: Vec<(i64, EntityId)>,
}

impl Hull {
    /// Water surface height for a hull rect (bottom + volume ÷ width).
    pub fn surface(&self, rect: &Rect) -> f32 {
        if rect.w <= 0 {
            return rect.bottom() as f32;
        }
        rect.bottom() as f32 + self.water / rect.w as f32
    }
}

/// A gap (§3.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    /// An opening in a vertical wall (flow is horizontal).
    pub horizontal: bool,
    /// Open amount 0..1.
    pub open: f32,
}

/// A waypoint or spawn point (§3.6).
#[derive(Debug, Clone, PartialEq)]
pub struct WayPoint {
    /// `spawn` as written (`Path` for plain waypoints).
    pub spawn: String,
    /// `job`: the assigned job prefab identifier (`character-info.md` §7),
    /// resolved against the jobs when the crew spawns.
    pub job: Option<String>,
    /// `idcardtags`: trimmed, lower-cased, empty entries dropped.
    pub id_card_tags: Vec<String>,
    /// `idcarddesc`.
    pub id_card_desc: String,
    /// `tags` (identifiers).
    pub tags: Vec<String>,
    /// `ladders`: the ladder item the waypoint is on (remapped id).
    pub ladder: Option<EntityId>,
    /// `gap`: the gap (door or hatch) the waypoint passes (remapped id).
    pub gap: Option<EntityId>,
    /// `exitpointsize` (`round-flow.md` §7.4 exit point test; `0,0` = a
    /// point).
    pub exit_point_size: [f32; 2],
}

impl WayPoint {
    /// A path node (`spawn` = `Path`, `ai-pathfinding.md` §2.1); every
    /// other spawn type is a spawn point.
    pub fn is_path(&self) -> bool {
        self.spawn.trim().eq_ignore_ascii_case("path")
    }

    /// The spawn type is exactly `Human` (crew spawn points, §7.1): the
    /// flag list (case-sensitive names) names `Human` and nothing else.
    pub fn is_human_spawn(&self) -> bool {
        let mut parts = self
            .spawn
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty());
        parts.next() == Some("Human") && parts.all(|p| p == "Human")
    }
}

/// A linked submarine placeholder (§3.7).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedSubPlaceholder {
    /// Position in the parent's local space.
    pub pos: [f32; 2],
    /// Index of the loaded child submarine, once loaded.
    pub child: Option<usize>,
    /// `linkedto`, remapped by the parent (docking ports, ammo sources).
    pub linked_to: Vec<EntityId>,
    /// `originallinkedto`: the parent's docking port in the original file.
    pub original_linked_to: Option<EntityId>,
    /// `originalmyport` as written (remapped by the child's own remap).
    pub original_my_port: Option<i64>,
}

/// What an entity is.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityKind {
    /// A structure.
    Structure(Structure),
    /// An item.
    Item(Box<Item>),
    /// A hull.
    Hull(Hull),
    /// A gap.
    Gap(Gap),
    /// A waypoint.
    WayPoint(WayPoint),
    /// A linked sub placeholder.
    LinkedSub(LinkedSubPlaceholder),
}

/// One map entity.
#[derive(Debug, Clone, PartialEq)]
pub struct MapEntity {
    /// Runtime id.
    pub id: EntityId,
    /// Rectangle (sub-local, after recentring).
    pub rect: Rect,
    /// Editor layer.
    pub layer: String,
    /// Not drawn in game.
    pub hidden_in_game: bool,
    /// Disabled (invisible and inactive).
    pub disabled: bool,
    /// Draw depth override.
    pub sprite_depth: Option<f32>,
    /// Scale.
    pub scale: f32,
    /// Linked entities (resolved).
    pub links: Vec<EntityId>,
    /// The kind and its state.
    pub kind: EntityKind,
}

impl MapEntity {
    /// True if drawn in game (not hidden, not disabled).
    pub fn visible(&self) -> bool {
        !self.hidden_in_game && !self.disabled
    }
}
