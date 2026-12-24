// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What only the campaign map screen reads: the drawing parameters and
//! sprites of the map generation parameters, the icons, portraits and
//! description keys of the location types, and the submarine tiers biomes
//! sell.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §1, §6.2;
//! `docs/specs/campaign-ui/03-upgrades-shipyard.md` §8.2 (tiers).

use std::path::PathBuf;

use abyssal_xml::Element;

use crate::events::{EventContent, EventPrefab};
use crate::prefabs::attrs::{bool_or, color_or, f32_or, i32_or};
use crate::prefabs::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite};

/// A grid of frames in one sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSheet {
    /// The whole sheet.
    pub sprite: SpriteDef,
    /// Columns.
    pub columns: i32,
    /// Rows.
    pub rows: i32,
    /// Frames missing at the end.
    pub empty: i32,
}

impl FrameSheet {
    /// Number of frames.
    pub fn frames(&self) -> i32 {
        (self.columns * self.rows - self.empty).max(1)
    }
}

/// The radiation front's look (§5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct RadiationLook {
    /// `radiationareacolor`.
    pub area_color: [u8; 4],
    /// `radiationbordertint`.
    pub border_tint: [u8; 4],
    /// `animationspeed`: how fast a step's increase is shown.
    pub animation_speed: f32,
    /// `borderanimationspeed` in frames per second.
    pub border_animation_speed: f32,
    /// `radiationdamagemultipliedperpixeldistance`.
    pub multiplied_per_distance: f32,
}

/// The drawing parameters (§1 **P**).
#[derive(Debug, Clone, PartialEq)]
pub struct MapLook {
    /// `MinZoom` and `MaxZoom`.
    pub zoom: [f32; 2],
    /// `MapTileScale`.
    pub tile_scale: f32,
    /// `MapTileColor`.
    pub tile_color: [u8; 4],
    /// `LocationIconSize`.
    pub icon_size: f32,
    /// `MapPixelsPerKilometer`.
    pub pixels_per_km: f32,
    /// `LocationConnectionWidth`.
    pub connection_width: f32,
    /// `IndicatorColor`.
    pub indicator_color: [u8; 4],
    /// `ConnectionColor` (passed connections).
    pub connection_color: [u8; 4],
    /// `HighlightedConnectionColor`.
    pub highlighted_color: [u8; 4],
    /// `UnvisitedConnectionColor`.
    pub unvisited_color: [u8; 4],
    /// `ShowLocations`.
    pub show_locations: bool,
    /// `<MapTile>` sprites per biome identifier, biomes in file order.
    pub tiles: Vec<(String, Vec<SpriteDef>)>,
    /// `<ConnectionSprite>`.
    pub connection: Option<SpriteDef>,
    /// `<PassedConnectionSprite>`.
    pub passed_connection: Option<SpriteDef>,
    /// `<FogOfWarSprite>`.
    pub fog: Option<SpriteDef>,
    /// `<CurrentLocationIndicator>`.
    pub current_indicator: Option<SpriteDef>,
    /// `<SelectedLocationIndicator>`.
    pub selected_indicator: Option<SpriteDef>,
    /// `<MissionIcon>`.
    pub mission_icon: Option<SpriteDef>,
    /// `<TypeChangeIcon>`.
    pub type_change_icon: Option<SpriteDef>,
    /// `<DecorativeGraphSprite>`.
    pub graph: Option<FrameSheet>,
    /// `<RadiationParams>`.
    pub radiation: Option<RadiationLook>,
}

impl Default for MapLook {
    fn default() -> Self {
        // Matches original behaviour: the defaults of §1.
        const GRAY: [u8; 4] = [150, 150, 150, 255];
        Self {
            zoom: [0.75, 1.5],
            tile_scale: 1.0,
            tile_color: [255; 4],
            icon_size: 15.0,
            pixels_per_km: 1000.0,
            connection_width: 5.0,
            indicator_color: [220, 220, 100, 255],
            connection_color: GRAY,
            highlighted_color: GRAY,
            unvisited_color: GRAY,
            show_locations: true,
            tiles: Vec::new(),
            connection: None,
            passed_connection: None,
            fog: None,
            current_indicator: None,
            selected_indicator: None,
            mission_icon: None,
            type_change_icon: None,
            graph: None,
            radiation: None,
        }
    }
}

impl MapLook {
    /// Reads the parameter element; unreadable sprites are reported and
    /// left out.
    pub fn parse(el: &Element, resolve: &Resolve<'_>, errors: &mut Vec<String>) -> Self {
        let d = Self::default();
        let mut out = Self {
            zoom: [
                f32_or(el, "minzoom", d.zoom[0]),
                f32_or(el, "maxzoom", d.zoom[1]),
            ],
            tile_scale: f32_or(el, "maptilescale", d.tile_scale),
            tile_color: color_or(el, "maptilecolor", d.tile_color),
            icon_size: f32_or(el, "locationiconsize", d.icon_size),
            pixels_per_km: f32_or(el, "mappixelsperkilometer", d.pixels_per_km),
            connection_width: f32_or(el, "locationconnectionwidth", d.connection_width),
            indicator_color: color_or(el, "indicatorcolor", d.indicator_color),
            connection_color: color_or(el, "connectioncolor", d.connection_color),
            highlighted_color: color_or(el, "highlightedconnectioncolor", d.highlighted_color),
            unvisited_color: color_or(el, "unvisitedconnectioncolor", d.unvisited_color),
            show_locations: bool_or(el, "showlocations", d.show_locations),
            ..d
        };
        for c in &el.children {
            let mut sprite = || sprite(c, resolve, errors);
            match c.name.to_ascii_lowercase().as_str() {
                "connectionsprite" => out.connection = sprite(),
                "passedconnectionsprite" => out.passed_connection = sprite(),
                "fogofwarsprite" => out.fog = sprite(),
                "currentlocationindicator" | "locationindicator" => {
                    out.current_indicator = sprite();
                }
                "selectedlocationindicator" => out.selected_indicator = sprite(),
                "missionicon" => out.mission_icon = sprite(),
                "typechangeicon" => out.type_change_icon = sprite(),
                "decorativegraphsprite" => {
                    out.graph = sprite().map(|sprite| FrameSheet {
                        sprite,
                        columns: i32_or(c, "columns", 1).max(1),
                        rows: i32_or(c, "rows", 1).max(1),
                        empty: i32_or(c, "emptyframes", 0).max(0),
                    });
                }
                "maptile" => {
                    let biome = c.attr("biome").unwrap_or("").trim().to_owned();
                    if let Some(s) = sprite() {
                        match out
                            .tiles
                            .iter_mut()
                            .find(|(b, _)| b.eq_ignore_ascii_case(&biome))
                        {
                            Some((_, list)) => list.push(s),
                            None => out.tiles.push((biome, vec![s])),
                        }
                    }
                }
                "radiationparams" => {
                    out.radiation = Some(RadiationLook {
                        area_color: color_or(c, "radiationareacolor", [139, 0, 0, 85]),
                        border_tint: color_or(c, "radiationbordertint", [255, 0, 0, 255]),
                        animation_speed: f32_or(c, "animationspeed", 3.0),
                        border_animation_speed: f32_or(c, "borderanimationspeed", 16.66),
                        multiplied_per_distance: f32_or(
                            c,
                            "radiationdamagemultipliedperpixeldistance",
                            250.0,
                        ),
                    });
                }
                _ => {}
            }
        }
        out
    }
}

fn sprite(el: &Element, resolve: &Resolve<'_>, errors: &mut Vec<String>) -> Option<SpriteDef> {
    let ctx = TextureContext {
        folder: "",
        resolve,
    };
    match parse_sprite(el, ctx, false) {
        Ok(s) if s.texture.is_some() => Some(s),
        Ok(s) => {
            errors.push(format!(
                "<{}>: cannot find the texture \"{}\"",
                el.name, s.texture_raw
            ));
            None
        }
        Err(e) => {
            errors.push(e);
            None
        }
    }
}

/// What the screen shows of a location type.
#[derive(Debug, Clone, PartialEq)]
pub struct LocationTypeLook {
    /// `identifier`, else the element name.
    pub identifier: String,
    /// `<Symbol>`.
    pub symbol: Option<SpriteDef>,
    /// The symbol's `color`.
    pub symbol_color: [u8; 4],
    /// `<RadiationSymbol>`.
    pub radiation_symbol: Option<SpriteDef>,
    /// `<Portrait>` sprites whose file exists.
    pub portraits: Vec<SpriteDef>,
    /// `ShowOffScreenIndicator`.
    pub off_screen_indicator: bool,
    /// `ForceLocationTypeDescription` (a location type identifier).
    pub force_description: Option<String>,
    /// `DescriptionInRadiation`: the text key shown when this type replaces
    /// another one in radiation.
    pub description_in_radiation: String,
    /// `SubmarineTierLocationType`, else the identifier.
    pub sub_tier_type: String,
}

impl LocationTypeLook {
    /// Reads a location type element.
    pub fn parse(el: &Element, resolve: &Resolve<'_>, errors: &mut Vec<String>) -> Self {
        let text = |name: &str| {
            el.attr(name)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let identifier = identifier(el);
        let mut out = Self {
            symbol: None,
            symbol_color: [255; 4],
            radiation_symbol: None,
            portraits: Vec::new(),
            off_screen_indicator: bool_or(el, "showoffscreenindicator", false),
            force_description: text("forcelocationtypedescription"),
            description_in_radiation: el.attr("descriptioninradiation").map_or_else(
                || "locationdescription.abandonedirradiated".to_owned(),
                |v| v.trim().to_owned(),
            ),
            sub_tier_type: text("submarinetierlocationtype").unwrap_or_else(|| identifier.clone()),
            identifier,
        };
        for c in &el.children {
            if c.is("symbol") {
                out.symbol = sprite(c, resolve, errors);
                out.symbol_color = color_or(c, "color", [255; 4]);
            } else if c.is("radiationsymbol") {
                out.radiation_symbol = sprite(c, resolve, errors);
            } else if c.is("portrait") {
                out.portraits.extend(sprite(c, resolve, errors));
            }
        }
        out
    }

    /// The portrait of a location's portrait id (`campaign-map.md` §7).
    pub fn portrait(&self, id: i32) -> Option<&SpriteDef> {
        let n = u32::try_from(self.portraits.len())
            .ok()
            .filter(|n| *n > 0)?;
        self.portraits.get((id.unsigned_abs() % n) as usize)
    }
}

fn identifier(el: &Element) -> String {
    el.attr("identifier")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&el.name)
        .to_owned()
}

/// The submarine classes with their own tier rules (`submarineclass.*`).
pub const SUB_CLASSES: [&str; 3] = ["Scout", "Attack", "Transport"];

/// The highest tier of any submarine.
const HIGHEST_TIER: i32 = 3;

/// An `<Override>` of a biome's `<Submarines>`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TierOverride {
    location_type: Option<String>,
    class: Option<String>,
    max: i32,
}

/// The submarine tiers a biome's shipyards sell (`<Submarines>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubTiers {
    biome: String,
    max: i32,
    overrides: Vec<TierOverride>,
}

impl SubTiers {
    fn parse(biome: &Element) -> Option<Self> {
        let el = biome.children.iter().find(|c| c.is("submarines"))?;
        let id = |c: &Element, name: &str| {
            c.attr(name)
                .map(str::trim)
                .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("undefined"))
                .map(str::to_owned)
        };
        let max = i32_or(el, "maxtier", 0);
        Some(Self {
            biome: identifier(biome),
            max,
            overrides: el
                .children
                .iter()
                .filter(|c| c.is("override"))
                .map(|c| TierOverride {
                    location_type: id(c, "locationtype"),
                    class: id(c, "class"),
                    max: i32_or(c, "maxtier", 0),
                })
                .collect(),
        })
    }

    fn highest(&self, location_type: &str, class: Option<&str>) -> i32 {
        let same = |a: &Option<String>, b: Option<&str>| match (a, b) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => true,
            _ => false,
        };
        let find = |t: Option<&str>, c: Option<&str>| {
            self.overrides
                .iter()
                .find(|o| same(&o.location_type, t) && same(&o.class, c))
        };
        find(Some(location_type), class)
            .or_else(|| find(Some(location_type), None))
            .or_else(|| find(None, class))
            .map_or(self.max, |o| o.max)
    }
}

/// Everything the map screen reads from content.
#[derive(Debug, Clone, Default)]
pub struct CampaignMapContent {
    /// The active map parameters.
    pub look: MapLook,
    /// Location types in load order.
    pub types: Vec<LocationTypeLook>,
    /// Tier rules of the biomes that have them.
    pub tiers: Vec<SubTiers>,
    /// Content errors.
    pub errors: Vec<String>,
}

/// A content file with the resolver of its package.
#[derive(Clone, Copy)]
pub struct MapSource<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Resolves content paths of the owning package.
    pub resolve: &'a Resolve<'a>,
}

impl CampaignMapContent {
    /// Builds the content from files in load order.
    pub fn build(
        params: &[MapSource<'_>],
        types: &[MapSource<'_>],
        levels: &[MapSource<'_>],
    ) -> Self {
        let mut out = Self::default();
        if let Some(s) = params.last() {
            let el = if s.root.is("override") {
                s.root.children.first().unwrap_or(s.root)
            } else {
                s.root
            };
            out.look = MapLook::parse(el, s.resolve, &mut out.errors);
        }
        for s in types {
            out.add_types(s.root, s.root.is("override"), s.resolve);
        }
        for s in levels {
            out.add_biomes(s.root, false);
        }
        for e in &out.errors {
            tracing::warn!("campaign map: {e}");
        }
        out
    }

    fn add_types(&mut self, el: &Element, is_override: bool, resolve: &Resolve<'_>) {
        for c in &el.children {
            if c.is("override") {
                self.add_types(c, true, resolve);
                continue;
            }
            let id = identifier(c);
            let old = self
                .types
                .iter()
                .position(|t| t.identifier.eq_ignore_ascii_case(&id));
            // A second base definition is reported by the map's own content.
            match old {
                Some(i) if is_override => {
                    self.types[i] = LocationTypeLook::parse(c, resolve, &mut self.errors);
                }
                Some(_) => {}
                None => {
                    let t = LocationTypeLook::parse(c, resolve, &mut self.errors);
                    self.types.push(t);
                }
            }
        }
    }

    fn add_biomes(&mut self, el: &Element, is_override: bool) {
        for c in &el.children {
            if c.is("override") || c.is("biomes") {
                self.add_biomes(c, is_override || c.is("override"));
            } else if c.is("biome")
                && let Some(t) = SubTiers::parse(c)
            {
                match self
                    .tiers
                    .iter()
                    .position(|o| o.biome.eq_ignore_ascii_case(&t.biome))
                {
                    Some(i) if is_override => self.tiers[i] = t,
                    Some(_) => {}
                    None => self.tiers.push(t),
                }
            }
        }
    }

    /// A location type's look.
    pub fn location_type(&self, id: &str) -> Option<&LocationTypeLook> {
        self.types
            .iter()
            .find(|t| t.identifier.eq_ignore_ascii_case(id))
    }

    /// The highest submarine tier a shipyard in `biome` sells at a location
    /// of the type `ty`, for a class or for all of them.
    pub fn highest_tier(&self, biome: Option<&str>, ty: &str, class: Option<&str>) -> i32 {
        let ty = self.location_type(ty).map_or(ty, |t| &t.sub_tier_type);
        biome
            .and_then(|b| self.tiers.iter().find(|t| t.biome.eq_ignore_ascii_case(b)))
            .map_or(HIGHEST_TIER, |t| t.highest(ty, class))
    }
}

/// The event that unlocks a locked connection of a biome (`events.md`
/// §11.4): the faction's own events count when it has any; one for the biome
/// comes before one for every biome.
pub fn unlock_path_event<'a>(
    events: &'a EventContent,
    biome: &str,
    faction: Option<&str>,
) -> Option<&'a EventPrefab> {
    let mut found: Vec<&EventPrefab> = events
        .prefabs
        .iter()
        .map(|p| &**p)
        .filter(|p| p.unlock_path_event)
        .collect();
    found.sort_by_key(|p| p.identifier.to_uppercase());
    let own = |p: &EventPrefab| faction.is_some_and(|f| p.faction.eq_ignore_ascii_case(f));
    if found.iter().any(|p| own(p)) {
        found.retain(|p| own(p));
    }
    let of = |b: &str| {
        found
            .iter()
            .find(|p| p.biome.eq_ignore_ascii_case(b))
            .copied()
    };
    of(biome).or_else(|| of(""))
}

/// Builds the content from the load reports of the enabled packages
/// (`selected[i]` is the package of the report with `package == i`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> CampaignMapContent {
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
    let files = |kind: &str| -> Vec<MapSource<'_>> {
        crate::prefab_files::sources(reports, kind)
            .into_iter()
            .filter_map(|s| {
                Some(MapSource {
                    root: s.root,
                    resolve: resolvers.get(s.priority)?.as_ref(),
                })
            })
            .collect()
    };
    CampaignMapContent::build(
        &files("mapgenerationparameters"),
        &files("locationtypes"),
        &files("levelgenerationparameters"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn found(raw: &str) -> Option<PathBuf> {
        (!raw.contains("missing")).then(|| PathBuf::from(raw))
    }

    const PARAMS: &str = r#"<MapGenerationParameters MINZOOM="1" MapTileColor="1,2,3,4" LocationIconSize="50">
      <MapTile texture="t.png" sourcerect="0,0,8,8" biome="A"/>
      <MapTile texture="t.png" sourcerect="8,0,8,8" biome="b"/>
      <MapTile texture="t.png" sourcerect="16,0,8,8" biome="a"/>
      <LocationIndicator texture="i.png"/>
      <MissionIcon texture="missing.png"/>
      <DecorativeGraphSprite texture="g.png" columns="4" rows="5" emptyframes="3"/>
      <RadiationParams animationspeed="2"/>
      <ZoneIndicator texture="z.png"/>
    </MapGenerationParameters>"#;

    const TYPES: &str = r#"<locationtypes>
      <Town><Symbol texture="s.png" color="9,8,7"/>
        <Portrait texture="p0.png"/><Portrait texture="missing.png"/><Portrait texture="p1.png"/></Town>
      <Other identifier="second" SubmarineTierLocationType="town" ShowOffScreenIndicator="true"/>
      <Override><Town DescriptionInRadiation="x.y"><Symbol texture="new.png"/></Town></Override>
    </locationtypes>"#;

    const LEVELS: &str = r#"<LevelGenerationParameters><Biomes>
      <Biome identifier="near"><Submarines maxtier="1">
        <Override locationtype="town" maxtier="2"/>
        <Override locationtype="camp" class="scout" maxtier="3"/>
        <Override class="attack" maxtier="2"/></Submarines></Biome>
      <Biome identifier="far"/></Biomes></LevelGenerationParameters>"#;

    fn content() -> CampaignMapContent {
        let docs = [PARAMS, TYPES, LEVELS].map(|x| Document::parse(x).unwrap());
        let s = |i: usize| MapSource {
            root: &docs[i].root,
            resolve: &found,
        };
        CampaignMapContent::build(&[s(0)], &[s(1)], &[s(2)])
    }

    #[test]
    fn parameters_have_defaults_and_group_tiles_by_biome() {
        let c = content();
        let l = &c.look;
        assert_eq!(l.zoom, [1.0, 1.5]);
        assert_eq!(l.tile_color, [1, 2, 3, 4]);
        assert_eq!(l.connection_width, 5.0);
        let tiles: Vec<(&str, usize)> =
            l.tiles.iter().map(|(b, t)| (b.as_str(), t.len())).collect();
        assert_eq!(tiles, [("A", 2), ("b", 1)]);
        assert!(l.current_indicator.is_some(), "the old element name");
        assert!(l.mission_icon.is_none(), "its file is missing");
        assert_eq!(l.graph.as_ref().map(FrameSheet::frames), Some(17));
        assert_eq!(l.radiation.as_ref().map(|r| r.animation_speed), Some(2.0));
        assert_eq!(c.errors.len(), 2, "{:?}", c.errors);
    }

    #[test]
    fn overridden_types_and_portraits() {
        let c = content();
        let t = c.location_type("town").unwrap();
        assert_eq!(t.symbol.as_ref().map(|s| &*s.texture_raw), Some("new.png"));
        assert_eq!(t.description_in_radiation, "x.y");
        assert!(t.portrait(3).is_none());
        let doc = Document::parse(TYPES).unwrap();
        let base = LocationTypeLook::parse(&doc.root.children[0], &found, &mut Vec::new());
        assert_eq!(base.symbol_color, [9, 8, 7, 255]);
        // The missing file does not count; negative ids are fine.
        assert_eq!(&*base.portrait(-3).unwrap().texture_raw, "p1.png");
        assert_eq!(&*base.portrait(i32::MIN).unwrap().texture_raw, "p0.png");
        assert!(c.location_type("second").unwrap().off_screen_indicator);
    }

    #[test]
    fn submarine_tiers() {
        let c = content();
        let t = |b: Option<&str>, ty: &str, class: Option<&str>| c.highest_tier(b, ty, class);
        assert_eq!(t(Some("near"), "town", None), 2);
        assert_eq!(t(Some("near"), "second", None), 2, "counts as a town");
        assert_eq!(t(Some("near"), "camp", None), 1);
        assert_eq!(t(Some("near"), "camp", Some("Scout")), 3);
        assert_eq!(t(Some("near"), "camp", Some("Attack")), 2);
        assert_eq!(t(Some("near"), "town", Some("Attack")), 2);
        assert_eq!(t(Some("far"), "town", None), 3, "no rule in the biome");
        assert_eq!(t(None, "town", None), 3);
    }
}
