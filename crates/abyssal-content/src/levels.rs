// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level generation entries (`LevelGenerationParameters` files): the part
//! the client draws with — identifier, biomes, colours, background
//! sprites, water particles and the level wall sprites — and the wall
//! sprites of the cave parameter sets (`CaveGenerationParameters` files).
//! Rules: `docs/specs/world-rendering.md` §3.5, ADR 0017;
//! `docs/specs/level-generation.md` §19.1 (wall textures).
//!
//! The generation parameters themselves are read by `abyssal-world`
//! (`level::params`).

use abyssal_core::collections::HashMap;
use std::path::PathBuf;

use abyssal_xml::{Element, color, values};

use crate::prefabs::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite};
use crate::round_sound::{RoundSound, parse_round_sound};

/// Default `AmbientLightColor` (`world-rendering.md` §3.5).
pub const DEFAULT_AMBIENT: [u8; 4] = [27, 30, 36, 255];
/// Default `BackgroundColor`.
pub const DEFAULT_BACKGROUND: [u8; 4] = [20, 40, 50, 255];
/// Default `BackgroundTextureColor`.
pub const DEFAULT_BACKGROUND_TEXTURE: [u8; 4] = [20, 40, 50, 255];
/// Default `WaterParticleColor`.
pub const DEFAULT_WATER_PARTICLE_COLOR: [u8; 4] = [255, 255, 255, 255];
/// Smallest `WaterParticleScale` (`level-rendering.md` §2.1).
const MIN_WATER_PARTICLE_SCALE: f32 = 0.01;
/// Default `WaterParticleVelocity`.
pub const DEFAULT_WATER_PARTICLE_VELOCITY: [f32; 2] = [0.0, 10.0];

/// One level generation entry.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelParams {
    /// `identifier` (lower-case; the element name when missing).
    pub identifier: String,
    /// `biomes`, lower-case, split at commas (`any` kept as written).
    pub biomes: Vec<String>,
    /// `AmbientLightColor`.
    pub ambient: [u8; 4],
    /// `BackgroundColor`.
    pub background_color: [u8; 4],
    /// `BackgroundTextureColor`.
    pub background_texture_color: [u8; 4],
    /// `WaterParticleColor`.
    pub water_particle_color: [u8; 4],
    /// `WaterParticleScale`.
    pub water_particle_scale: f32,
    /// `WaterParticleVelocity` (px/s, Y up as written).
    pub water_particle_velocity: [f32; 2],
    /// `<Background>` sprite.
    pub background: Option<SpriteDef>,
    /// `<BackgroundTop>` sprite.
    pub background_top: Option<SpriteDef>,
    /// `<WaterParticles>` sprite.
    pub water_particles: Option<SpriteDef>,
    /// `<Wall>` sprite (level wall texture, §19.1).
    pub wall: Option<SpriteDef>,
    /// `<WallEdge>` sprite (level wall edge texture).
    pub wall_edge: Option<SpriteDef>,
    /// `<DestructibleWall>` sprite (ice chunks and spires,
    /// `level-rendering.md` §7.4).
    pub destructible_wall: Option<SpriteDef>,
    /// `<DestructibleWallEdge>` sprite.
    pub destructible_wall_edge: Option<SpriteDef>,
    /// `<WallDestroyed>` sprite (the damage overlay).
    pub wall_destroyed: Option<SpriteDef>,
    /// `FlashInterval` (min, max seconds; no flashes unless max > 0,
    /// `level-rendering.md` §10).
    pub flash_interval: [f32; 2],
    /// `FlashColor`.
    pub flash_color: [u8; 4],
    /// `<FlashSound>`.
    pub flash_sound: Option<RoundSound>,
    /// `PlayNoiseLoopInOutpostLevel`: the biome's noise loop also plays at
    /// an outpost (`world-audio.md` §14.2).
    pub noise_loop_in_outpost: bool,
}

/// The wall sprites of one cave parameter set (`level-generation.md`
/// §19.1: a cave batch uses them when the cave defines them).
#[derive(Debug, Clone, PartialEq)]
pub struct CaveWallSprites {
    /// `identifier` (lower-case).
    pub identifier: String,
    /// `<Wall>`.
    pub wall: Option<SpriteDef>,
    /// `<WallEdge>`.
    pub wall_edge: Option<SpriteDef>,
}

impl LevelParams {
    /// True for end-zone entries (`biomes` contains `endzone`), which the
    /// level-less view's random pick skips (§3.5).
    pub fn is_end_zone(&self) -> bool {
        self.biomes.iter().any(|b| b == "endzone")
    }

    /// Parses one entry element. Sprite problems are pushed to `errors`
    /// and leave the sprite out.
    pub fn parse(el: &Element, ctx: TextureContext<'_>, errors: &mut Vec<String>) -> Self {
        let identifier = el
            .attr("identifier")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&el.name)
            .to_lowercase();
        let biomes = el
            .attr("biomes")
            .unwrap_or("")
            .split(',')
            .map(|b| b.trim().to_lowercase())
            .filter(|b| !b.is_empty())
            .collect();
        let colour = |name: &str, default: [u8; 4]| {
            el.attr(name)
                .map(color::parse_color_or_white)
                .unwrap_or(default)
        };
        let mut sprite = |name: &str| {
            let child = el
                .children
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))?;
            match parse_sprite(child, ctx, false) {
                Ok(s) => {
                    if s.texture.is_none() {
                        errors.push(format!(
                            "{identifier}: <{name}> texture {} not found",
                            s.texture_raw
                        ));
                    }
                    Some(s)
                }
                Err(e) => {
                    errors.push(format!("{identifier}: {e}"));
                    None
                }
            }
        };
        let background = sprite("Background");
        let background_top = sprite("BackgroundTop");
        let water_particles = sprite("WaterParticles");
        let wall = sprite("Wall");
        let wall_edge = sprite("WallEdge");
        let destructible_wall = sprite("DestructibleWall");
        let destructible_wall_edge = sprite("DestructibleWallEdge");
        let wall_destroyed = sprite("WallDestroyed");
        let flash_sound = el
            .children
            .iter()
            .find(|c| c.is("flashsound"))
            .and_then(|c| parse_round_sound(c, ctx.resolve, errors));
        Self {
            biomes,
            ambient: colour("ambientlightcolor", DEFAULT_AMBIENT),
            background_color: colour("backgroundcolor", DEFAULT_BACKGROUND),
            background_texture_color: colour("backgroundtexturecolor", DEFAULT_BACKGROUND_TEXTURE),
            water_particle_color: colour("waterparticlecolor", DEFAULT_WATER_PARTICLE_COLOR),
            water_particle_scale: el
                .attr("waterparticlescale")
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or(1.0)
                .max(MIN_WATER_PARTICLE_SCALE),
            water_particle_velocity: el
                .attr("waterparticlevelocity")
                .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
                .unwrap_or(DEFAULT_WATER_PARTICLE_VELOCITY),
            background,
            background_top,
            water_particles,
            wall,
            wall_edge,
            destructible_wall,
            destructible_wall_edge,
            wall_destroyed,
            flash_interval: el
                .attr("flashinterval")
                .and_then(|v| values::parse_vec2(v).ok())
                .unwrap_or([0.0; 2]),
            flash_color: colour("flashcolor", [0; 4]),
            flash_sound,
            noise_loop_in_outpost: el
                .attr("playnoiseloopinoutpostlevel")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true")),
            identifier,
        }
    }
}

/// The first child element named `name` as a sprite (problems reported).
fn child_sprite(
    el: &Element,
    name: &str,
    owner: &str,
    ctx: TextureContext<'_>,
    errors: &mut Vec<String>,
) -> Option<SpriteDef> {
    let child = el
        .children
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))?;
    match parse_sprite(child, ctx, false) {
        Ok(s) => {
            if s.texture.is_none() {
                errors.push(format!(
                    "{owner}: <{name}> texture {} not found",
                    s.texture_raw
                ));
            }
            Some(s)
        }
        Err(e) => {
            errors.push(format!("{owner}: {e}"));
            None
        }
    }
}

/// All loaded level generation entries.
#[derive(Debug, Clone, Default)]
pub struct LevelParamsSet {
    /// Entries in load order (highest priority package first, then file
    /// order); one per identifier.
    pub entries: Vec<LevelParams>,
    /// Problems: (package priority, message).
    pub errors: Vec<(usize, String)>,
    /// Wall sprites of the cave parameter sets (later files override
    /// earlier ones with the same identifier).
    pub caves: Vec<CaveWallSprites>,
}

/// One `LevelGenerationParameters` file to build from.
pub struct LevelParamsFile<'a> {
    /// The file's root element.
    pub root: &'a Element,
    /// Package priority (0 = highest).
    pub priority: usize,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

impl LevelParamsSet {
    /// Collects the entries of `files`. `<Biomes>` (biome definitions) is
    /// skipped; `<Override>` children replace entries of the same
    /// identifier from other packages; any other duplicate keeps the
    /// higher-priority entry and is reported.
    pub fn build(files: &[LevelParamsFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut index: HashMap<String, (usize, bool, usize)> = HashMap::default();
        for file in files {
            let ctx = TextureContext {
                folder: "",
                resolve: file.resolve,
            };
            let mut add = |el: &Element, is_override: bool, out: &mut Self| {
                let mut errors = Vec::new();
                let entry = LevelParams::parse(el, ctx, &mut errors);
                out.errors
                    .extend(errors.into_iter().map(|e| (file.priority, e)));
                match index.get(&entry.identifier).copied() {
                    None => {
                        index.insert(
                            entry.identifier.clone(),
                            (out.entries.len(), is_override, file.priority),
                        );
                        out.entries.push(entry);
                    }
                    Some((slot, existing_override, existing_priority)) => {
                        if is_override && (!existing_override || file.priority < existing_priority)
                        {
                            index.insert(entry.identifier.clone(), (slot, true, file.priority));
                            out.entries[slot] = entry;
                        } else if !is_override && !existing_override {
                            out.errors.push((
                                file.priority,
                                format!(
                                    "level generation parameters \"{}\" defined twice; try overriding",
                                    entry.identifier
                                ),
                            ));
                        }
                    }
                }
            };
            for el in &file.root.children {
                if el.name.eq_ignore_ascii_case("biomes") {
                    continue;
                }
                if el.name.eq_ignore_ascii_case("override") {
                    for inner in &el.children {
                        if !inner.name.eq_ignore_ascii_case("biomes") {
                            add(inner, true, &mut out);
                        }
                    }
                    continue;
                }
                add(el, false, &mut out);
            }
        }
        out
    }

    /// Adds the wall sprites of a `CaveGenerationParameters` file: like
    /// the entries, a set already loaded (from a higher-priority package)
    /// is kept unless the new one is inside `<Override>`.
    pub fn add_caves(&mut self, file: &LevelParamsFile<'_>) {
        let ctx = TextureContext {
            folder: "",
            resolve: file.resolve,
        };
        let mut elements: Vec<(&Element, bool)> = Vec::new();
        for el in &file.root.children {
            if el.name.eq_ignore_ascii_case("override") {
                elements.extend(el.children.iter().map(|c| (c, true)));
            } else {
                elements.push((el, false));
            }
        }
        for (el, is_override) in elements {
            let identifier = el
                .attr("identifier")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&el.name)
                .to_lowercase();
            let existing = self.caves.iter().position(|c| c.identifier == identifier);
            if existing.is_some() && !is_override {
                continue;
            }
            let mut errors = Vec::new();
            let sprites = CaveWallSprites {
                wall: child_sprite(el, "Wall", &identifier, ctx, &mut errors),
                wall_edge: child_sprite(el, "WallEdge", &identifier, ctx, &mut errors),
                identifier,
            };
            self.errors
                .extend(errors.into_iter().map(|e| (file.priority, e)));
            match existing {
                Some(i) => self.caves[i] = sprites,
                None => self.caves.push(sprites),
            }
        }
    }

    /// The wall sprites of a cave parameter set (letter case ignored).
    pub fn cave(&self, identifier: &str) -> Option<&CaveWallSprites> {
        self.caves
            .iter()
            .find(|c| c.identifier.eq_ignore_ascii_case(identifier.trim()))
    }

    /// The entry with this identifier (letter case ignored).
    pub fn get(&self, identifier: &str) -> Option<&LevelParams> {
        self.entries
            .iter()
            .find(|e| e.identifier.eq_ignore_ascii_case(identifier.trim()))
    }

    /// Candidates of the level-less view's random pick (§3.5): every entry
    /// that is not an end-zone entry, ordered by identifier hash.
    pub fn test_mode_candidates(&self) -> Vec<&LevelParams> {
        let mut list: Vec<&LevelParams> =
            self.entries.iter().filter(|e| !e.is_end_zone()).collect();
        list.sort_by_key(|e| {
            (
                abyssal_core::random::identifier_to_int(&e.identifier),
                e.identifier.clone(),
            )
        });
        list
    }
}

/// Builds the set from the loaded package files (entries of type
/// `LevelGenerationParameters`), with each package's own resolver.
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> LevelParamsSet {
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
    let mut caves = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            let level = entry.kind.eq_ignore_ascii_case("levelgenerationparameters");
            let cave = entry.kind.eq_ignore_ascii_case("cavegenerationparameters");
            if !level && !cave {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let file = LevelParamsFile {
                root: &doc.root,
                priority: report.package,
                resolve: resolvers[report.package].as_ref(),
            };
            if level {
                files.push(file);
            } else {
                caves.push(file);
            }
        }
    }
    let mut set = LevelParamsSet::build(&files);
    for file in &caves {
        set.add_caves(file);
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn found(raw: &str) -> Option<PathBuf> {
        Some(PathBuf::from(raw))
    }

    fn build(docs: &[(&Document, usize)]) -> LevelParamsSet {
        let files: Vec<LevelParamsFile<'_>> = docs
            .iter()
            .map(|(d, p)| LevelParamsFile {
                root: &d.root,
                priority: *p,
                resolve: &found,
            })
            .collect();
        LevelParamsSet::build(&files)
    }

    const FILE: &str = r#"<LevelGenerationParameters>
        <Biomes><Biome identifier="cold"/></Biomes>
        <ColdBasic identifier="ColdBasic" biomes="cold" AmbientLightColor="4,6,8,255"
            backgroundcolor="0,0,5,255" BackgroundTextureColor="0,25,40,255"
            WaterParticleScale="2" waterparticlevelocity="0,25">
          <Background texture="Content/Map/Bg.png"/>
          <BackgroundTop texture="Content/Map/Bg2.png" premultiplyalpha="false"/>
          <WaterParticles texture="Content/Map/P.png"/>
        </ColdBasic>
        <Plain biomes="Any"/>
        <End identifier="endbasic" biomes="endzone, other"/>
    </LevelGenerationParameters>"#;

    #[test]
    fn reads_wall_sprites_and_cave_wall_sprites() {
        let doc = Document::parse(
            r#"<LevelGenerationParameters>
                <Cold identifier="cold"><Wall texture="W.png"/><WallEdge texture="E.png"/></Cold>
            </LevelGenerationParameters>"#,
        )
        .unwrap();
        let mut set = build(&[(&doc, 0)]);
        let cold = set.get("cold").unwrap();
        assert_eq!(cold.wall.as_ref().unwrap().texture_raw, "W.png");
        assert_eq!(cold.wall_edge.as_ref().unwrap().texture_raw, "E.png");
        let caves = Document::parse(
            r#"<CaveGenerationParameters>
                <Cave identifier="IceCave"><Wall texture="IW.png"/></Cave>
                <Cave identifier="icecave"><Wall texture="Dup.png"/></Cave>
                <Override><Cave identifier="crystal"><WallEdge texture="CE.png"/></Cave></Override>
            </CaveGenerationParameters>"#,
        )
        .unwrap();
        set.add_caves(&LevelParamsFile {
            root: &caves.root,
            priority: 0,
            resolve: &found,
        });
        let ice = set.cave("ICECAVE").unwrap();
        assert_eq!(ice.wall.as_ref().unwrap().texture_raw, "IW.png");
        assert!(ice.wall_edge.is_none());
        assert!(set.cave("crystal").unwrap().wall.is_none());
        assert_eq!(set.caves.len(), 2);
    }

    #[test]
    fn parses_colours_sprites_and_defaults() {
        let doc = Document::parse(FILE).unwrap();
        let set = build(&[(&doc, 0)]);
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        assert_eq!(set.entries.len(), 3);
        let cold = set.get("COLDBASIC").unwrap();
        assert_eq!(cold.identifier, "coldbasic");
        assert_eq!(cold.biomes, vec!["cold".to_owned()]);
        assert_eq!(cold.ambient, [4, 6, 8, 255]);
        assert_eq!(cold.background_color, [0, 0, 5, 255]);
        assert_eq!(cold.background_texture_color, [0, 25, 40, 255]);
        assert_eq!(cold.water_particle_scale, 2.0);
        assert_eq!(cold.water_particle_velocity, [0.0, 25.0]);
        assert_eq!(cold.water_particle_color, DEFAULT_WATER_PARTICLE_COLOR);
        assert!(cold.background.is_some() && cold.background_top.is_some());
        assert!(cold.water_particles.is_some());
        // Missing identifier: the element name; defaults everywhere.
        let plain = set.get("plain").unwrap();
        assert_eq!(plain.ambient, DEFAULT_AMBIENT);
        assert_eq!(plain.background_color, DEFAULT_BACKGROUND);
        assert_eq!(plain.background_texture_color, DEFAULT_BACKGROUND_TEXTURE);
        assert_eq!(
            plain.water_particle_velocity,
            DEFAULT_WATER_PARTICLE_VELOCITY
        );
        assert!(plain.background.is_none());
        assert!(set.get("endbasic").unwrap().is_end_zone());
    }

    #[test]
    fn candidates_skip_end_zone_entries() {
        let doc = Document::parse(FILE).unwrap();
        let set = build(&[(&doc, 0)]);
        let ids: Vec<&str> = set
            .test_mode_candidates()
            .iter()
            .map(|e| e.identifier.as_str())
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"coldbasic") && ids.contains(&"plain"));
    }

    #[test]
    fn overrides_replace_and_duplicates_are_reported() {
        let base = Document::parse(FILE).unwrap();
        let other = Document::parse(
            r#"<LevelGenerationParameters>
                <Override><ColdBasic identifier="coldbasic" backgroundcolor="1,2,3,255"/></Override>
                <Plain biomes="x"/>
            </LevelGenerationParameters>"#,
        )
        .unwrap();
        let set = build(&[(&base, 1), (&other, 0)]);
        assert_eq!(set.entries.len(), 3);
        assert_eq!(
            set.get("coldbasic").unwrap().background_color,
            [1, 2, 3, 255]
        );
        assert_eq!(set.errors.len(), 1, "{:?}", set.errors);
    }
}
