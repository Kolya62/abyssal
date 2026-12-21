// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `LevelObjectPrefabs` content: the level object prefabs with the data
//! their placement needs (attributes, sprites and their sizes, child
//! objects, triggers and their override slots, bodies). Trigger runtime
//! data and the client presentation (lights, emitters, sounds,
//! deformations) stay as elements for the later runtime spec work.
//!
//! Rules: `docs/specs/level-objects.md` §2 (data), §3.1 (trigger element
//! attributes read here: position and body size).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use abyssal_xml::{Element, values};

use crate::prefabs::recipes::identifier_hash;
use crate::prefabs::sprite::{Resolve, TextureContext, parse_sprite};

/// Spawn position flags (§2.7).
pub mod spawn_pos {
    /// None.
    pub const NONE: u32 = 0;
    /// A main path wall.
    pub const MAIN_PATH_WALL: u32 = 1;
    /// A side path wall.
    pub const SIDE_PATH_WALL: u32 = 2;
    /// A cave wall.
    pub const CAVE_WALL: u32 = 4;
    /// A nest wall.
    pub const NEST_WALL: u32 = 8;
    /// A ruin wall.
    pub const RUIN_WALL: u32 = 16;
    /// The sea floor.
    pub const SEA_FLOOR: u32 = 32;
    /// A main path point.
    pub const MAIN_PATH: u32 = 64;
    /// The level start.
    pub const LEVEL_START: u32 = 128;
    /// The level end.
    pub const LEVEL_END: u32 = 256;
    /// An outpost wall.
    pub const OUTPOST_WALL: u32 = 512;
    /// `Wall` = main path, side path and cave walls.
    pub const WALL: u32 = MAIN_PATH_WALL | SIDE_PATH_WALL | CAVE_WALL;
}

/// Alignment flags (§2.7).
pub mod alignment {
    /// Centre x.
    pub const CENTER_X: u32 = 1;
    /// Left.
    pub const LEFT: u32 = 2;
    /// Right.
    pub const RIGHT: u32 = 4;
    /// Centre y.
    pub const CENTER_Y: u32 = 8;
    /// Top.
    pub const TOP: u32 = 16;
    /// Bottom.
    pub const BOTTOM: u32 = 32;
    /// Every flag.
    pub const ANY: u32 = 63;
}

fn spawn_pos_name(n: &str) -> Option<u32> {
    use spawn_pos::*;
    Some(match n {
        "None" => NONE,
        "MainPathWall" => MAIN_PATH_WALL,
        "SidePathWall" => SIDE_PATH_WALL,
        "CaveWall" => CAVE_WALL,
        "NestWall" => NEST_WALL,
        "RuinWall" => RUIN_WALL,
        "SeaFloor" => SEA_FLOOR,
        "MainPath" => MAIN_PATH,
        "LevelStart" => LEVEL_START,
        "LevelEnd" => LEVEL_END,
        "OutpostWall" => OUTPOST_WALL,
        "Wall" => WALL,
        _ => return None,
    })
}

fn alignment_name(n: &str) -> Option<u32> {
    use alignment::*;
    Some(match n {
        "CenterX" => CENTER_X,
        "Left" => LEFT,
        "Right" => RIGHT,
        "CenterY" => CENTER_Y,
        "Top" => TOP,
        "Bottom" => BOTTOM,
        "TopLeft" => TOP | LEFT,
        "TopCenter" => TOP | CENTER_X,
        "TopRight" => TOP | RIGHT,
        "CenterLeft" => CENTER_Y | LEFT,
        "Center" => CENTER_X | CENTER_Y,
        "CenterRight" => CENTER_Y | RIGHT,
        "BottomLeft" => BOTTOM | LEFT,
        "BottomCenter" => BOTTOM | CENTER_X,
        "BottomRight" => BOTTOM | RIGHT,
        "Any" => ANY,
        _ => return None,
    })
}

/// .NET flag-enum parsing: case-sensitive names separated by commas
/// (white space around them allowed) or a number.
pub fn parse_flags(v: &str, name: fn(&str) -> Option<u32>) -> Option<u32> {
    let mut out = 0u32;
    for part in v.split(',') {
        let part = part.trim();
        if let Ok(n) = part.parse::<u32>() {
            out |= n;
        } else {
            out |= name(part)?;
        }
    }
    Some(out)
}

/// A sprite's size in texels and its origin (§4.8 bounds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteSize {
    /// Width and height (source rectangle, else the texture size; 0 when
    /// the texture could not be read).
    pub size: [f32; 2],
    /// Pivot relative to the size (0–1).
    pub origin: [f32; 2],
    /// The sprite has its own body element.
    pub has_body: bool,
}

/// A `childobject` entry (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ChildObject {
    /// Allowed prefab identifiers (case-sensitive text).
    pub names: Vec<String>,
    /// Minimum count.
    pub min_count: i32,
    /// Maximum count (at least the minimum).
    pub max_count: i32,
}

/// A trigger element of a prefab (§3.1; the rest of its data is read by
/// the runtime).
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerDef {
    /// The element.
    pub element: Element,
    /// `position`.
    pub position: [f32; 2],
    /// The parent trigger (nested triggers).
    pub parent: Option<usize>,
}

/// One level object prefab (§2).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // fields are the data-format attributes of §2.2
pub struct LevelObjectPrefab {
    /// Identifier (else the element name).
    pub identifier: String,
    /// Numeric id (`xml-reading.md` §4.8).
    pub numeric_id: u32,
    pub min_size: f32,
    pub max_size: f32,
    pub alignment: u32,
    pub spawn_pos: u32,
    pub max_count: i32,
    pub depth_range: [f32; 2],
    pub fade_out_depth: f32,
    pub clustering_amount: f32,
    pub clustering_group: f32,
    pub random_offset: [f32; 2],
    pub align_with_surface: bool,
    pub allow_at_start: bool,
    pub allow_at_end: bool,
    pub min_surface_width: f32,
    /// Radians.
    pub random_rotation: [f32; 2],
    /// Radians.
    pub swing_amount: f32,
    pub swing_frequency: f32,
    pub scale_oscillation: [f32; 2],
    pub scale_oscillation_frequency: f32,
    pub commonness: f32,
    pub sonar_disruption: f32,
    pub take_level_wall_damage: bool,
    pub hide_when_broken: bool,
    pub health: f32,
    pub sprite_color: [u8; 4],
    /// `overridecommonness`: (level type key as written, value); the first
    /// per key wins.
    pub override_commonness: Vec<(String, f32)>,
    /// Sprites.
    pub sprites: Vec<SpriteSize>,
    /// The deformable sprite.
    pub deformable_sprite: Option<SpriteSize>,
    /// Child objects.
    pub child_objects: Vec<ChildObject>,
    /// Triggers (parents before children).
    pub triggers: Vec<TriggerDef>,
    /// One override slot per trigger.
    pub overrides: Vec<Option<Box<LevelObjectPrefab>>>,
    /// The prefab's body element.
    pub body: Option<Element>,
    /// The trigger the body element was declared in (−1 = top level).
    pub body_trigger_index: i32,
}

impl LevelObjectPrefab {
    fn defaults(identifier: String) -> Self {
        use alignment::{BOTTOM, LEFT, RIGHT, TOP};
        Self {
            identifier,
            numeric_id: 0,
            min_size: 1.0,
            max_size: 1.0,
            alignment: TOP | BOTTOM | LEFT | RIGHT,
            spawn_pos: spawn_pos::WALL,
            max_count: 10_000,
            depth_range: [0.0, 1.0],
            fade_out_depth: 3000.0,
            clustering_amount: 0.0,
            clustering_group: 0.0,
            random_offset: [0.0, 0.0],
            align_with_surface: false,
            allow_at_start: true,
            allow_at_end: true,
            min_surface_width: 0.0,
            random_rotation: [0.0, 0.0],
            swing_amount: 0.0,
            swing_frequency: 0.0,
            scale_oscillation: [0.0, 0.0],
            scale_oscillation_frequency: 0.0,
            commonness: 1.0,
            sonar_disruption: 0.0,
            take_level_wall_damage: false,
            hide_when_broken: false,
            health: 100.0,
            sprite_color: [255; 4],
            override_commonness: Vec::new(),
            sprites: Vec::new(),
            deformable_sprite: None,
            child_objects: Vec::new(),
            triggers: Vec::new(),
            overrides: Vec::new(),
            body: None,
            body_trigger_index: -1,
        }
    }

    /// The commonness override for a key (identifiers compare ignoring
    /// case).
    pub fn override_for(&self, key: &str) -> Option<f32> {
        self.override_commonness
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
    }

    /// Commonness in a level (§2.6): parameter set identifier, its old
    /// identifier, the biome, else `commonness`.
    pub fn level_commonness(&self, params: &str, old_params: Option<&str>, biome: &str) -> f32 {
        self.override_for(params)
            .or_else(|| old_params.and_then(|o| self.override_for(o)))
            .or_else(|| self.override_for(biome))
            .unwrap_or(self.commonness)
    }

    /// Commonness in a cave (§2.6): the cave override, else 0 (cave loop)
    /// or `commonness` (nest loop).
    pub fn cave_commonness(&self, cave: &str, fallback: bool) -> f32 {
        self.override_for(cave)
            .unwrap_or(if fallback { self.commonness } else { 0.0 })
    }
}

/// Width and height of a PNG file from its header (0 when unreadable).
fn png_size(path: &Path) -> Option<[f32; 2]> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 24];
    f.read_exact(&mut head).ok()?;
    if &head[1..4] != b"PNG" {
        return None;
    }
    let w = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
    let h = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
    Some([w as f32, h as f32])
}

fn sprite_size(
    el: &Element,
    ctx: TextureContext<'_>,
    errors: &mut Vec<String>,
) -> Option<SpriteSize> {
    match parse_sprite(el, ctx, false) {
        Ok(s) => {
            let size = if s.uses_whole_texture() {
                s.texture
                    .as_deref()
                    .and_then(png_size)
                    .unwrap_or([0.0, 0.0])
            } else {
                s.source_size()
            };
            let has_body = el.children.iter().any(|c| {
                matches!(
                    c.name.as_str(),
                    "PhysicsBody" | "Body" | "physicsbody" | "body"
                )
            });
            Some(SpriteSize {
                size,
                origin: s.origin,
                has_body,
            })
        }
        Err(e) => {
            errors.push(e);
            None
        }
    }
}

fn f32_or(el: &Element, n: &str, d: f32) -> f32 {
    el.attr(n)
        .and_then(|v| values::parse_f32(v).ok())
        .unwrap_or(d)
}

fn vec2_or(el: &Element, n: &str, d: [f32; 2]) -> [f32; 2] {
    el.attr(n)
        .and_then(|v| values::parse_vec2(v).ok())
        .unwrap_or(d)
}

fn bool_or(el: &Element, n: &str, d: bool) -> bool {
    el.attr(n)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(d)
}

struct Walk<'c> {
    ctx: TextureContext<'c>,
    errors: Vec<String>,
}

impl Walk<'_> {
    /// Reads the attributes of §2.2 (default-then-attribute order).
    fn attributes(&mut self, p: &mut LevelObjectPrefab, el: &Element) {
        let deg = std::f32::consts::PI / 180.0;
        for (name, v) in &el.attributes {
            match name.to_ascii_lowercase().as_str() {
                "minsize" => p.min_size = values::parse_f32(v).unwrap_or(p.min_size),
                "maxsize" => p.max_size = values::parse_f32(v).unwrap_or(p.max_size),
                "alignment" => match parse_flags(v, alignment_name) {
                    Some(a) => p.alignment = a,
                    None => self
                        .errors
                        .push(format!("{}: invalid alignment {v:?}", p.identifier)),
                },
                "spawnpos" => match parse_flags(v, spawn_pos_name) {
                    Some(s) => p.spawn_pos = s,
                    None => self
                        .errors
                        .push(format!("{}: invalid spawnpos {v:?}", p.identifier)),
                },
                "maxcount" => p.max_count = values::parse_i32(v).unwrap_or(p.max_count),
                "depthrange" => p.depth_range = values::parse_vec2(v).unwrap_or(p.depth_range),
                "fadeoutdepth" => {
                    p.fade_out_depth = values::parse_f32(v).unwrap_or(p.fade_out_depth)
                }
                "clusteringamount" => {
                    p.clustering_amount = values::parse_f32(v).unwrap_or(p.clustering_amount);
                }
                "clusteringgroup" => {
                    p.clustering_group = values::parse_f32(v).unwrap_or(p.clustering_group);
                }
                "randomoffset" => {
                    p.random_offset = values::parse_vec2(v).unwrap_or(p.random_offset)
                }
                "alignwithsurface" => p.align_with_surface = bool_or(el, name, false),
                "allowatstart" => p.allow_at_start = bool_or(el, name, true),
                "allowatend" => p.allow_at_end = bool_or(el, name, true),
                "minsurfacewidth" => {
                    p.min_surface_width = values::parse_f32(v).unwrap_or(p.min_surface_width);
                }
                "randomrotation" => {
                    let r = values::parse_vec2(v).unwrap_or([0.0, 0.0]);
                    p.random_rotation = [r[0] * deg, r[1] * deg];
                }
                "swingamount" => p.swing_amount = values::parse_f32(v).unwrap_or(0.0) * deg,
                "swingfrequency" => p.swing_frequency = values::parse_f32(v).unwrap_or(0.0),
                "scaleoscillation" => {
                    p.scale_oscillation = values::parse_vec2(v).unwrap_or([0.0, 0.0]);
                }
                "scaleoscillationfrequency" => {
                    p.scale_oscillation_frequency = values::parse_f32(v).unwrap_or(0.0);
                }
                "commonness" => p.commonness = values::parse_f32(v).unwrap_or(p.commonness),
                "sonardisruption" => p.sonar_disruption = values::parse_f32(v).unwrap_or(0.0),
                "takelevelwalldamage" => p.take_level_wall_damage = bool_or(el, name, false),
                "hidewhenbroken" => p.hide_when_broken = bool_or(el, name, false),
                "health" => p.health = values::parse_f32(v).unwrap_or(p.health),
                "spritecolor" => p.sprite_color = abyssal_xml::color::parse_color_or_white(v),
                _ => {}
            }
        }
    }

    /// The first walk (sprites) over `el`'s children.
    fn sprites(&mut self, p: &mut LevelObjectPrefab, el: &Element) {
        for c in &el.children {
            if c.is("sprite") {
                if let Some(s) = sprite_size(c, self.ctx, &mut self.errors) {
                    p.sprites.push(s);
                }
            } else if c.is("deformablesprite")
                && let Some(s) = sprite_size(c, self.ctx, &mut self.errors)
            {
                p.deformable_sprite = Some(s);
            }
        }
    }

    /// The second walk over `el`'s children with the current trigger.
    fn second(
        &mut self,
        p: &mut LevelObjectPrefab,
        el: &Element,
        trigger: i32,
        base_id: &str,
        overrides: &mut usize,
    ) {
        for c in &el.children {
            if c.is("overridecommonness") {
                let key = c.attr("leveltype").unwrap_or("").trim().to_owned();
                let value = f32_or(c, "commonness", 1.0);
                if !p
                    .override_commonness
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case(&key))
                {
                    p.override_commonness.push((key, value));
                }
            } else if c.is("leveltrigger") || c.is("trigger") {
                let index = p.triggers.len();
                p.overrides.push(None);
                p.triggers.push(TriggerDef {
                    element: c.clone(),
                    position: vec2_or(c, "position", [0.0, 0.0]),
                    parent: usize::try_from(trigger).ok(),
                });
                self.sprites(p, c);
                self.second(p, c, index as i32, base_id, overrides);
            } else if c.is("childobject") {
                let names = c
                    .attr("names")
                    .map(|v| {
                        v.split(',')
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let min_count = c
                    .attr("mincount")
                    .and_then(|v| values::parse_i32(v).ok())
                    .unwrap_or(1);
                let max_count = c
                    .attr("maxcount")
                    .and_then(|v| values::parse_i32(v).ok())
                    .unwrap_or(1);
                p.child_objects.push(ChildObject {
                    names,
                    min_count,
                    max_count: max_count.max(min_count),
                });
            } else if c.is("overrideproperties") {
                let id = format!("{base_id}-{}", *overrides);
                *overrides += 1;
                let mut o = self.prefab(c, id);
                if o.sprites.is_empty() && o.deformable_sprite.is_none() {
                    o.sprites = p.sprites.clone();
                    o.deformable_sprite = p.deformable_sprite;
                }
                match p.overrides.last_mut() {
                    Some(slot) => *slot = Some(Box::new(o)),
                    None => self.errors.push(format!(
                        "{base_id}: <overrideproperties> before any trigger (the original throws)"
                    )),
                }
            } else if c.is("body") || c.is("physicsbody") {
                p.body = Some(c.clone());
                p.body_trigger_index = trigger;
            }
        }
    }

    fn prefab(&mut self, el: &Element, identifier: String) -> LevelObjectPrefab {
        let mut p = LevelObjectPrefab::defaults(identifier.clone());
        self.attributes(&mut p, el);
        self.sprites(&mut p, el);
        let mut overrides = 0;
        self.second(&mut p, el, -1, &identifier, &mut overrides);
        if el.attr("minsurfacewidth").is_none() {
            let mut w = 0.0f32;
            if let Some(s) = p.sprites.first() {
                w = s.size[0] * p.max_size * 0.8;
            }
            if let Some(d) = &p.deformable_sprite {
                w = w.max(d.size[0] * p.max_size * 0.8);
            }
            p.min_surface_width = w;
        }
        p
    }
}

/// One `LevelObjectPrefabs` file.
#[derive(Clone, Copy)]
pub struct LevelObjectFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package priority (lower = higher).
    pub priority: usize,
    /// The package's resolver for texture paths.
    pub resolve: &'a Resolve<'a>,
}

/// The active level object prefabs.
#[derive(Debug, Clone, Default)]
pub struct LevelObjectPrefabs {
    /// Prefabs in first-definition order.
    pub prefabs: Vec<LevelObjectPrefab>,
    /// Content errors with the package priority.
    pub errors: Vec<(usize, String)>,
}

struct Candidate<'a> {
    el: &'a Element,
    priority: usize,
    is_override: bool,
    identifier: String,
    file: usize,
}

#[allow(clippy::too_many_arguments)] // the recursion's state
fn collect<'a>(
    el: &'a Element,
    file: usize,
    priority: usize,
    is_override: bool,
    top: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
    errors: &mut Vec<(usize, String)>,
) {
    if el.is("override") {
        for c in &el.children {
            collect(c, file, priority, true, false, out, clears, errors);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if top && el.is("levelobjects") {
        for c in &el.children {
            collect(c, file, priority, is_override, false, out, clears, errors);
        }
    } else {
        let identifier = match el
            .attr("identifier")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(i) => i.to_owned(),
            None => {
                errors.push((
                    priority,
                    format!(
                        "level object <{}> has no identifier; using the element name",
                        el.name
                    ),
                ));
                el.name.clone()
            }
        };
        out.push(Candidate {
            el,
            priority,
            is_override,
            identifier,
            file,
        });
    }
}

impl LevelObjectPrefabs {
    /// Builds the registry (`content-packages.md` §5.2 override rules).
    pub fn build(files: &[LevelObjectFile<'_>]) -> Self {
        let mut errors = Vec::new();
        let mut candidates = Vec::new();
        let mut floor: Option<usize> = None;
        for (i, f) in files.iter().enumerate() {
            let mut clears = false;
            collect(
                f.root,
                i,
                f.priority,
                false,
                true,
                &mut candidates,
                &mut clears,
                &mut errors,
            );
            if clears {
                floor = Some(floor.map_or(f.priority, |x| x.max(f.priority)));
            }
        }
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, Candidate<'_>> = HashMap::new();
        for c in candidates {
            if floor.is_some_and(|f| c.priority < f) {
                continue;
            }
            let key = c.identifier.to_lowercase();
            match chosen.get(&key) {
                None => {
                    order.push(key.clone());
                    chosen.insert(key, c);
                }
                Some(existing) => {
                    if c.is_override {
                        if !existing.is_override || c.priority < existing.priority {
                            chosen.insert(key, c);
                        }
                    } else if !existing.is_override {
                        errors.push((
                            c.priority,
                            format!(
                                "level object \"{}\" already exists; try overriding",
                                c.identifier
                            ),
                        ));
                    }
                }
            }
        }
        let mut prefabs = Vec::new();
        let mut used = std::collections::HashSet::new();
        for key in order {
            let Some(c) = chosen.remove(&key) else {
                continue;
            };
            let f = &files[c.file];
            let mut walk = Walk {
                ctx: TextureContext {
                    folder: "",
                    resolve: f.resolve,
                },
                errors: Vec::new(),
            };
            let mut p = walk.prefab(c.el, c.identifier.clone());
            let mut n = identifier_hash(&p.identifier);
            while !used.insert(n) {
                n = n.wrapping_add(1);
            }
            p.numeric_id = n;
            errors.extend(walk.errors.into_iter().map(|e| (f.priority, e)));
            prefabs.push(p);
        }
        Self { prefabs, errors }
    }

    /// Builds the registry from loaded packages.
    pub fn build_from_reports(
        selected: &[crate::ContentPackage],
        reports: &[crate::PackageLoadReport],
        installed: &[crate::ContentPackage],
        install_root: &Path,
        resolver: &abyssal_platform::CaseInsensitiveResolver,
    ) -> Self {
        type Resolver<'a> = Box<dyn Fn(&str) -> Option<PathBuf> + 'a>;
        let resolvers: Vec<Resolver<'_>> = selected
            .iter()
            .map(|owner| {
                let f: Resolver<'_> = Box::new(move |raw: &str| {
                    let wanted = crate::ContentPath::new(raw)
                        .resolve(owner, install_root, installed)
                        .ok()?;
                    resolver.resolve(&wanted).map(|r| r.path)
                });
                f
            })
            .collect();
        let mut files = Vec::new();
        for report in reports {
            for (entry, result) in &report.files {
                if !entry.kind.eq_ignore_ascii_case("levelobjectprefabs") {
                    continue;
                }
                let Ok(loaded) = result else { continue };
                let Some(doc) = &loaded.document else {
                    continue;
                };
                let Some(resolve) = resolvers.get(report.package) else {
                    continue;
                };
                files.push(LevelObjectFile {
                    root: &doc.root,
                    priority: report.package,
                    resolve: resolve.as_ref(),
                });
            }
        }
        Self::build(&files)
    }

    /// Prefab indices sorted by numeric id.
    pub fn by_numeric_id(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.prefabs.len()).collect();
        v.sort_by_key(|i| self.prefabs[*i].numeric_id);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    #[test]
    fn prefabs_attributes_sprites_triggers_and_overrides() {
        let doc = Document::parse(
            r#"<levelobjects>
              <rock identifier="rock" minsize="0.5" maxsize="2" spawnpos="MainPathWall, SidePathWall"
                    alignment="Bottom" randomrotation="0,90" commonness="3">
                <sprite texture="x.png" sourcerect="0,0,100,50"/>
                <overridecommonness leveltype="coldcaverns" commonness="7"/>
                <overridecommonness leveltype="ColdCaverns" commonness="9"/>
                <childobject names="a, b" mincount="2" maxcount="1"/>
                <trigger position="10,20" radius="5">
                  <overrideproperties><sprite texture="y.png" sourcerect="0,0,8,8"/></overrideproperties>
                  <trigger/>
                </trigger>
              </rock>
              <noid spawnpos="Wall" minsurfacewidth="0"/>
            </levelobjects>"#,
        )
        .unwrap();
        let reg = LevelObjectPrefabs::build(&[LevelObjectFile {
            root: &doc.root,
            priority: 0,
            resolve: &none,
        }]);
        assert_eq!(reg.prefabs.len(), 2);
        let p = &reg.prefabs[0];
        assert_eq!(
            p.spawn_pos,
            spawn_pos::MAIN_PATH_WALL | spawn_pos::SIDE_PATH_WALL
        );
        assert_eq!(p.alignment, alignment::BOTTOM);
        assert!((p.random_rotation[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Default min surface width: first sprite width × max size × 0.8.
        assert_eq!(p.min_surface_width, 100.0 * 2.0 * 0.8);
        assert_eq!(p.level_commonness("x", None, "COLDCAVERNS"), 7.0);
        assert_eq!(p.level_commonness("x", None, "y"), 3.0);
        assert_eq!(p.child_objects[0].names, vec!["a", "b"]);
        assert_eq!(p.child_objects[0].max_count, 2);
        assert_eq!(p.triggers.len(), 2);
        assert_eq!(p.triggers[1].parent, Some(0));
        assert_eq!(p.overrides.len(), 2);
        let o = p.overrides[0].as_ref().unwrap();
        assert_eq!(o.identifier, "rock-0");
        assert_eq!(o.sprites[0].size, [8.0, 8.0]);
        let q = &reg.prefabs[1];
        assert_eq!(q.identifier, "noid");
        assert_eq!(q.spawn_pos, spawn_pos::WALL);
        assert_eq!(q.min_surface_width, 0.0);
        assert!(reg.errors.iter().any(|(_, e)| e.contains("no identifier")));
        assert_eq!(parse_flags("Wall, RuinWall", spawn_pos_name), Some(23));
        assert_eq!(parse_flags("wall", spawn_pos_name), None);
        assert_eq!(
            parse_flags("TopLeft, BottomRight", alignment_name),
            Some(54)
        );
    }
}
