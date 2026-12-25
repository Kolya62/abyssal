// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `<map>` element of the campaign save: loading and writing.
//!
//! Rules: `docs/specs/campaign-map.md` §13, `docs/specs/save-format.md`
//! §5.11 and §12.2–§12.6. Every record keeps its source element with the
//! known children cut out (holes): unknown attributes and unknown children
//! are written back unchanged (stores: `crate::store`, missions:
//! `super::missions`), and an attribute whose value did not change keeps
//! its source text.

use abyssal_core::GameVersion;
use abyssal_core::random::{MtRandom, range_f32, value};
use abyssal_xml::format::{bool_s, bool_x, float_s, float_x, parse_float_any};
use abyssal_xml::lossless::RawNode;
use abyssal_xml::{RawElement, values};

use super::MapError;
use super::content::{LevelType, MapContent, id_eq};
use super::generate::{
    GenerationMode, before_end_location, crack_lines, end_location_setup, rebuild_location_level,
};
use super::level_data::{lerp, reseed};
use super::model::{
    CampaignMap, Connection, KilledCharacter, LevelData, Location, PendingTypeChange, Radiation,
    TakenItem,
};
use super::names::{MapTexts, display_name};
use super::rules::{ChangeTypeOptions, change_type, random_faction};

/// The game version the writer stamps (`save-format.md` §12.6).
pub const TARGET_VERSION: GameVersion = abyssal_core::TARGET_GAME_VERSION;

/// Campaign inputs of loading.
#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// Campaign setting `RadiationEnabled`.
    pub radiation_enabled: bool,
    /// Client builds make crack-line draws (§13.5 step 10).
    pub mode: GenerationMode,
    /// Level difficulty multiplier.
    pub level_difficulty_multiplier: f32,
}

/// A loaded map and the synced stream as loading left it.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The map.
    pub map: CampaignMap,
    /// The synced stream after loading.
    pub synced: MtRandom,
    /// The connections' crack lines (client mode; empty otherwise).
    pub crack_lines: Vec<super::drawing::CrackLine>,
    /// Problems reported while loading (also logged).
    pub issues: Vec<String>,
}

#[derive(Default)]
struct Issues(Vec<String>);

impl Issues {
    fn warn(&mut self, m: impl Into<String>) {
        let m = m.into();
        tracing::warn!("map load: {m}");
        self.0.push(m);
    }

    fn error(&mut self, m: impl Into<String>) {
        let m = m.into();
        tracing::error!("map load: {m}");
        self.0.push(m);
    }
}

// ---- reading helpers -------------------------------------------------------------------------

pub(super) fn int(el: &RawElement, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

fn float(el: &RawElement, name: &str, default: f32) -> f32 {
    el.attr(name).and_then(parse_float_any).unwrap_or(default)
}

pub(super) fn boolean(el: &RawElement, name: &str, default: bool) -> bool {
    el.attr(name)
        .map_or(default, |v| values::parse_bool(v).unwrap_or(false))
}

fn opt_str(el: &RawElement, name: &str) -> Option<String> {
    el.attr(name)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn int_list(text: &str) -> Vec<i32> {
    values::identifier_list(text)
        .filter_map(|s| values::parse_i32(s).ok())
        .collect()
}

fn id_list(text: &str) -> Vec<String> {
    values::identifier_list(text).map(str::to_owned).collect()
}

/// Cuts the children `known` selects out of `el`, leaving holes; returns them.
pub(crate) fn cut(el: &mut RawElement, known: impl Fn(&RawElement) -> bool) -> Vec<RawElement> {
    let slots: Vec<usize> = el
        .elements()
        .filter(|(_, e)| known(e))
        .map(|(i, _)| i)
        .collect();
    slots
        .into_iter()
        .filter_map(|i| el.take_element(i))
        .collect()
}

// ---- loading ---------------------------------------------------------------------------------

/// Resolves a faction identifier (unknown → none).
fn faction(content: &MapContent, el: &RawElement, name: &str) -> Option<String> {
    let id = opt_str(el, name)?;
    content.faction(&id).map(|f| f.identifier.clone())
}

fn read_level(el: &RawElement, content: &MapContent, issues: &mut Issues) -> LevelData {
    let mut source = el.clone();
    let finished_el = cut(&mut source, |e| e.is("finishedevents"));
    let level_type = match el.attr("type") {
        None => LevelType::LocationConnection,
        Some(t) => LevelType::parse(t).unwrap_or_else(|| {
            issues.error(format!("invalid level type {t:?}"));
            LevelType::LocationConnection
        }),
    };
    let params_text = el.attr("generationparams").unwrap_or("").to_owned();
    let params = match content.level_params_by_id(&params_text) {
        Some(p) => Some(p),
        None => {
            if !content.level.params.is_empty() {
                issues.error(format!(
                    "unknown level generation parameters {params_text:?}"
                ));
            }
            content
                .level
                .params
                .iter()
                .find(|p| p.level_type == level_type)
                .or(content.level.params.first())
                .map(|p| &**p)
        }
    };
    let generation_params = params.map_or(params_text, |p| p.identifier.clone());
    let biome_text = el.attr("biome").unwrap_or("").to_owned();
    let biome = match content.biome(&biome_text) {
        Some(b) => b.identifier.clone(),
        None => {
            if content.level.biomes.is_empty() {
                biome_text
            } else {
                issues.error(format!("unknown biome {biome_text:?}"));
                content.level.biomes[0].identifier.clone()
            }
        }
    };
    let size = el
        .attr("size")
        .and_then(|s| values::parse_vec2(s).ok())
        .map_or([1000, 1000], |v| [v[0] as i32, v[1] as i32]);
    let hunting = boolean(el, "hashuntinggrounds", false);
    let finished_events = read_finished(&finished_el);
    LevelData {
        seed: el.attr("seed").unwrap_or("").to_owned(),
        level_type,
        difficulty: float(el, "difficulty", 0.0),
        biome,
        generation_params,
        size,
        initial_depth: el
            .attr("initialdepth")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(params.map_or(0, |p| p.initial_depth_min)),
        has_beacon_station: boolean(el, "hasbeaconstation", false),
        is_beacon_active: boolean(el, "isbeaconactive", false),
        has_hunting_grounds: hunting,
        originally_had_hunting_grounds: boolean(el, "originallyhadhuntinggrounds", hunting),
        forced_outpost_params: None,
        event_history: el.attr("eventhistory").map(id_list).unwrap_or_default(),
        non_repeatable_events: el
            .attr("nonrepeatableevents")
            .map(id_list)
            .unwrap_or_default(),
        finished_events,
        exhausted_event_sets: el
            .attr("exhaustedeventsets")
            .map(id_list)
            .unwrap_or_default(),
        events_exhausted: boolean(el, "eventsexhausted", false),
        finished_source: finished_el.into_iter().next(),
        source: Some(source),
    }
}

/// Finished events from `FinishedEvents` elements: (set, count ≥ 1); the
/// set is an attribute of the entry or of its first child.
fn read_finished(elements: &[RawElement]) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    for f in elements {
        for (_, e) in f.elements() {
            let set = e.attr("set").map(str::to_owned).or_else(|| {
                e.elements()
                    .next()
                    .and_then(|(_, c)| c.attr("set").map(str::to_owned))
            });
            if let Some(set) = set {
                out.push((set, int(e, "count", 1).max(1)));
            }
        }
    }
    out
}

/// Reads the changing properties (§13.5).
fn read_changing(loc: &mut Location, el: &RawElement, content: &MapContent, issues: &mut Issues) {
    loc.price_multiplier = float(el, "pricemultiplier", 1.0).clamp(0.1, 10.0);
    loc.mechanical_price_multiplier = float(el, "mechanicalpricemultiplier", 1.0).clamp(0.1, 10.0);
    loc.turns_in_radiation = int(el, "turnsinradiation", 0);
    loc.world_steps_since_visited = int(el, "worldstepssincevisited", 0);
    loc.times_visited = int(el, "timesvisited", 0);
    loc.initial_population = int(el, "initialpopulation", -1);
    loc.base_population = int(el, "basepopulation", -1);
    loc.faction = faction(content, el, "faction");
    loc.secondary_faction = faction(content, el, "secondaryfaction");
    loc.original_faction = faction(content, el, "originalfaction");
    loc.previous_faction = faction(content, el, "previousfaction");
    loc.taken_items.clear();
    if let Some(text) = el.attr("takenitems") {
        for entry in text.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let parts: Vec<&str> = entry.split(';').collect();
            let parsed = match parts.as_slice() {
                [id, orig, cont, module] => (|| {
                    Some(TakenItem {
                        identifier: (*id).to_owned(),
                        original_id: orig.trim().parse().ok()?,
                        container_index: values::parse_i32(cont).ok()?,
                        module_index: module.trim().parse().ok()?,
                    })
                })(),
                _ => None,
            };
            match parsed {
                Some(t) => loc.taken_items.push(t),
                None => issues.error(format!("invalid taken item {entry:?}")),
            }
        }
    }
}

fn read_location(
    (index, el): (usize, &RawElement),
    content: &MapContent,
    texts: &dyn MapTexts,
    issues: &mut Issues,
) -> (Location, bool) {
    let mut source = el.clone();
    let level_el = cut(&mut source, |e| e.is("level"));
    let pending_el = cut(&mut source, |e| e.name() == "pendinglocationtypechange");
    let killed_el = cut(&mut source, |e| e.is("killedcharacter"));
    let store_el = cut(&mut source, |e| e.is("store"));
    let lifetime_el = cut(&mut source, |e| e.is("lifetimestock"));
    // Only the first `missions` child is read; the missions are created once
    // the whole map is loaded.
    let missions_slot = source
        .elements()
        .find(|(_, e)| e.is("missions"))
        .map(|(i, _)| i);
    let missions_el = missions_slot.and_then(|i| source.take_element(i));
    let type_text = el.attr("type").unwrap_or("").trim().to_owned();
    let was_lair = type_text.eq_ignore_ascii_case("lair");
    let ty = content
        .location_type(&type_text)
        .or_else(|| {
            was_lair
                .then(|| content.location_type("abandoned"))
                .flatten()
        })
        .or_else(|| content.location_type("none"))
        .or(content.location_types.first());
    if ty.is_none_or(|t| !id_eq(&t.identifier, &type_text)) {
        issues.error(format!("unknown location type {type_text:?}"));
    }
    let type_id = ty.map_or(type_text.clone(), |t| t.identifier.clone());
    let mut loc = Location::new(&type_id, [0.0, 0.0]);
    loc.original_type = opt_str(el, "originaltype")
        .map(|o| {
            content
                .location_type(&o)
                .map_or(o, |t| t.identifier.clone())
        })
        .unwrap_or_else(|| type_id.clone());
    match opt_str(el, "nameidentifier") {
        Some(id) => {
            loc.name_identifier = id;
            loc.name_format_index = int(el, "nameformatindex", 0);
            loc.display_name =
                display_name(ty, &loc.name_identifier, None, loc.name_format_index, texts);
        }
        None => {
            let display = el.attr("name").unwrap_or("").to_owned();
            let raw = opt_str(el, "rawname")
                .or_else(|| opt_str(el, "basename"))
                .unwrap_or_else(|| display.clone());
            loc.name_identifier = raw.clone();
            loc.raw_name = Some(raw);
            loc.display_name = display;
        }
    }
    read_changing(&mut loc, el, content, issues);
    loc.position = el
        .attr("position")
        .and_then(|p| values::parse_vec2(p).ok())
        .unwrap_or([0.0, 0.0]);
    loc.is_gate_between_biomes = boolean(el, "isgatebetweenbiomes", false);
    loc.biome = match opt_str(el, "biome") {
        Some(b) => match content.biome(&b) {
            Some(def) => Some(def.identifier.clone()),
            None if content.level.biomes.is_empty() => Some(b),
            None => {
                issues.error(format!("unknown biome {b:?}"));
                None
            }
        },
        None => None,
    };
    loc.time_since_last_type_change = int(el, "timesincelasttypechange", 0);
    loc.type_change_cooldown = int(el, "locationtypechangecooldown", 0);
    loc.last_type_change_message = opt_str(el, "lasttypechangemessage");
    if let Some(p) = pending_el.first() {
        let timer = int(p, "timer", 0);
        let rules = ty.map_or(0, |t| t.change_rule_modifiers.len());
        match p.attr("index").map(|i| values::parse_i32(i).unwrap_or(-1)) {
            Some(i) => match usize::try_from(i).ok().filter(|i| *i < rules) {
                Some(index) => {
                    loc.pending_type_change = Some(PendingTypeChange::Rule { index, timer })
                }
                None => issues.warn(format!("pending type change rule {i} out of range")),
            },
            None => match opt_str(p, "missionidentifier") {
                Some(identifier) => {
                    loc.pending_type_change =
                        Some(PendingTypeChange::Mission { identifier, timer });
                }
                None => issues.warn("pending type change without a rule or mission"),
            },
        }
    }
    for k in &killed_el {
        loc.killed_characters.push(KilledCharacter {
            id: k.attr("id").unwrap_or("").to_owned(),
            world_steps_since_killed: int(k, "worldstepssincekilled", 0),
        });
    }
    if let Some(list) = el.attr("killedcharacters") {
        for id in values::identifier_list(list) {
            loc.killed_characters.push(KilledCharacter {
                id: id.to_owned(),
                world_steps_since_killed: 0,
            });
        }
    }
    // Proximity timers: the state pass refills every modifier of every rule
    // from `changetimer<i>-<j>` (default 0), §13.5 step 11 (quirk).
    if let Some(ty) = ty {
        for (i, n) in ty.change_rule_modifiers.iter().enumerate() {
            for j in 0..*n {
                loc.proximity_timers
                    .push(((i, j), int(el, &format!("changetimer{i}-{j}"), 0)));
            }
        }
    }
    loc.level = level_el.first().map(|l| read_level(l, content, issues));
    // Stores (`store.md` §11); the location's own legacy
    // `StepsSinceSpecialsUpdated` stays an unknown attribute.
    let legacy_steps = el
        .attr("stepssincespecialsupdated")
        .map(|v| values::parse_i32(v).unwrap_or(0));
    let mut store_issues = Vec::new();
    loc.stores = crate::store::read_location_stores(
        &store_el,
        &lifetime_el,
        ty.map_or(5000, |t| t.store.initial_balance),
        legacy_steps,
        &mut store_issues,
    );
    for m in store_issues {
        issues.error(m);
    }
    loc.missions = super::missions::LocationMissions::from_source(missions_el);
    loc.portrait_id = abyssal_core::random::string_to_int(&loc.name_identifier);
    // Without the DLC its data stays an unknown child.
    if !content.home_harbor.resources.is_empty() {
        use crate::home_harbor::outpost::{ELEMENT, Outpost};
        let mut errors = Vec::new();
        if let Some(e) = cut(&mut source, |e| e.is(ELEMENT)).into_iter().next() {
            let outpost = Outpost::read(content, &mut loc, index, e, &mut errors);
            loc.outpost = Some(Box::new(outpost));
        }
        for e in errors {
            issues.error(e);
        }
    }
    loc.source = Some(source);
    (loc, was_lair)
}

fn radiation_from(el: &RawElement, content: &MapContent) -> Radiation {
    let mut source = el.clone();
    source.drop_holes();
    Radiation {
        amount: float(
            el,
            "amount",
            content
                .params
                .radiation
                .as_ref()
                .map_or(0.0, |r| r.starting_radiation),
        ),
        enabled: boolean(el, "enabled", true),
        critical_threshold: content
            .params
            .radiation
            .as_ref()
            .map_or(10, |r| r.critical_radiation_threshold),
        source: Some(source),
    }
}

/// Loads the `<map>` element (§13.5).
pub fn load(
    el: &RawElement,
    content: &MapContent,
    texts: &dyn MapTexts,
    opts: &LoadOptions,
    unsynced: &mut MtRandom,
) -> Result<Loaded, MapError> {
    let mut issues = Issues::default();
    // Step 1.
    let seed = el.attr("seed").unwrap_or("a").to_owned();
    let mut synced = MtRandom::from_u32(0);
    reseed(&mut synced, &seed)?;
    let width = int(el, "width", content.params.width);
    let height = int(el, "height", content.params.height);
    let mut source = el.clone();
    let known = cut(&mut source, |e| {
        e.is("location")
            || e.is("connection")
            || e.is("radiation")
            || e.is("discovered")
            || e.is("visited")
    });
    // Step 2.
    let mut slots: Vec<Option<Location>> = Vec::new();
    let mut any_lair = false;
    let mut radiation = None;
    for child in &known {
        if child.is("location") {
            let i = usize::try_from(int(child, "i", 0)).unwrap_or(0);
            if slots.len() <= i {
                slots.resize(i + 1, None);
            }
            let (loc, lair) = read_location((i, child), content, texts, &mut issues);
            any_lair |= lair;
            slots[i] = Some(loc);
        } else if child.is("radiation") {
            let mut r = radiation_from(child, content);
            r.enabled = opts.radiation_enabled;
            radiation = Some(r);
        }
    }
    let mut locations = Vec::with_capacity(slots.len());
    for (i, s) in slots.into_iter().enumerate() {
        locations.push(s.ok_or_else(|| MapError::Load(format!("location {i} is missing")))?);
    }
    // Step 3.
    let mut connections: Vec<Connection> = Vec::new();
    for child in known.iter().filter(|c| c.is("connection")) {
        let ends = child.attr("locations").map_or(vec![0, 1], int_list);
        let [a, b] = match ends.as_slice() {
            [a, b] => [*a, *b],
            _ => {
                return Err(MapError::Load(
                    "connection without two locations".to_owned(),
                ));
            }
        };
        if a == b {
            issues.warn("connection between a location and itself skipped");
            continue;
        }
        let (Ok(a), Ok(b)) = (usize::try_from(a), usize::try_from(b)) else {
            return Err(MapError::Load(format!("connection to location {a},{b}")));
        };
        if a >= locations.len() || b >= locations.len() {
            return Err(MapError::Load(format!(
                "connection to missing location {a},{b}"
            )));
        }
        let mut csource = child.clone();
        let level_el = cut(&mut csource, |e| e.name() == "Level");
        let Some(level_el) = level_el.first() else {
            return Err(MapError::Load(
                "connection without a Level element".to_owned(),
            ));
        };
        let (pa, pb) = (locations[a].position, locations[b].position);
        let length = ((pa[0] - pb[0]) * (pa[0] - pb[0]) + (pa[1] - pb[1]) * (pa[1] - pb[1])).sqrt();
        let difficulty = float(child, "difficulty", 0.0);
        let biome = opt_str(child, "biome")
            .and_then(|b| {
                content.biome(&b).map(|d| d.identifier.clone()).or(content
                    .level
                    .biomes
                    .is_empty()
                    .then_some(b))
            })
            .or_else(|| content.level.biomes.first().map(|b| b.identifier.clone()));
        let mut level = read_level(level_el, content, &mut issues);
        level.difficulty = difficulty;
        let c = connections.len();
        locations[a].connections.push(c);
        locations[b].connections.push(c);
        connections.push(Connection {
            locations: [a, b],
            length,
            biome,
            difficulty,
            level: Some(level),
            passed: boolean(child, "passed", false),
            locked: boolean(child, "locked", false),
            source: Some(csource),
        });
    }
    let mut map = CampaignMap {
        seed: seed.clone(),
        width,
        height,
        locations,
        connections,
        start_location: None,
        end_locations: Vec::new(),
        current_location: None,
        selected_location: None,
        selected_connection: None,
        current_location_connection: el
            .attr("currentlocationconnection")
            .and_then(|v| values::parse_i32(v).ok()),
        world_step_count: 0,
        discovered: Vec::new(),
        visited: Vec::new(),
        visited_remotely: Vec::new(),
        furthest_discovered: None,
        order_tracking_unknown: false,
        radiation,
        loaded_version: el.attr("version").map(str::to_owned),
        discovered_source: None,
        visited_source: None,
        source: Some(source),
    };
    // Step 4.
    let mut dedicated = MtRandom::new(abyssal_core::random::string_to_int(&seed))
        .map_err(|_| MapError::Seed(seed.clone()))?;
    if map.locations.iter().any(|l| l.biome.is_none()) {
        assign_missing_biomes(&mut map, content, &mut dedicated)?;
    }
    // Step 5.
    let n = map.locations.len();
    map.start_location = usize::try_from(int(el, "startlocation", -1))
        .ok()
        .filter(|i| *i < n);
    if map.start_location.is_none() {
        issues.warn("invalid start location; using the leftmost outpost");
        let mut best: Option<usize> = None;
        for (i, l) in map.locations.iter().enumerate() {
            let outpost = content
                .location_type(&l.location_type)
                .is_some_and(|t| t.has_outpost);
            if outpost && best.is_none_or(|b| l.position[0] < map.locations[b].position[0]) {
                best = Some(i);
            }
        }
        map.start_location = best;
    }
    let end_text = el
        .attr("endlocation")
        .or_else(|| el.attr("endlocations"))
        .unwrap_or("");
    for i in int_list(end_text) {
        match usize::try_from(i).ok().filter(|i| *i < n) {
            Some(i) => map.end_locations.push(i),
            None => issues.warn(format!("invalid end location {i}")),
        }
    }
    if map.end_locations.is_empty() && n > 0 {
        issues.warn("no end locations; using the rightmost location");
        let mut best = 0;
        for (i, l) in map.locations.iter().enumerate() {
            if l.position[0] > map.locations[best].position[0] {
                best = i;
            }
        }
        map.end_locations.push(best);
    }
    // Step 6.
    add_missing_end_locations(&mut map, content, &mut synced, &mut dedicated, &mut issues)?;
    // Step 7.
    if any_lair
        && !map
            .connections
            .iter()
            .any(|c| c.level.as_ref().is_some_and(|l| l.has_hunting_grounds))
    {
        let max_p = content.params.max_hunting_grounds_probability;
        for c in &mut map.connections {
            let chance = c.difficulty / 100.0 * max_p;
            let hunting = range_f32(unsynced, 0.0, 1.0) < chance;
            if let Some(level) = &mut c.level {
                level.has_hunting_grounds = hunting;
                level.originally_had_hunting_grounds = hunting;
            }
        }
    }
    // Step 8.
    if !map.end_locations.is_empty() {
        end_location_setup(&mut map, content, texts, &mut synced, unsynced)?;
    }
    // Step 9.
    for l in &map.locations {
        map.width = map.width.max((l.position[0] + 10.0) as i32);
        map.height = map.height.max((l.position[1] + 10.0) as i32);
    }
    // Step 10.
    let crack_lines = match opts.mode {
        GenerationMode::Client => crack_lines(&map, content, &mut synced),
        _ => Vec::new(),
    };
    // Step 11.
    load_state(
        &mut map,
        el,
        &known,
        content,
        texts,
        &mut synced,
        unsynced,
        &mut issues,
    )?;
    Ok(Loaded {
        map,
        synced,
        crack_lines,
        issues: issues.0,
    })
}

/// §4.16 steps 2–3 for old saves without location biomes (§13.5 step 4).
fn assign_missing_biomes(
    map: &mut CampaignMap,
    content: &MapContent,
    g: &mut MtRandom,
) -> Result<(), MapError> {
    let zw = content.params.zone_width();
    let by_id = content.biomes_by_identifier();
    for k in 1..=content.params.difficulty_zones {
        let boundary = k as f32 * zw;
        let allowed: Vec<usize> = by_id
            .iter()
            .copied()
            .filter(|i| content.level.biomes[*i].allowed_zones.contains(&k))
            .collect();
        for l in &mut map.locations {
            if l.biome.is_some() || l.position[0] >= boundary {
                continue;
            }
            if allowed.is_empty() {
                return Err(MapError::Load(format!("no biome allowed in zone {k}")));
            }
            let n = i32::try_from(allowed.len()).unwrap_or(i32::MAX);
            let pick = usize::try_from(g.next_int() % n).unwrap_or(0);
            l.biome = Some(content.level.biomes[allowed[pick]].identifier.clone());
        }
    }
    for i in 0..map.connections.len() {
        if map.connections[i].biome.is_some() {
            continue;
        }
        let [a, b] = map.connections[i].locations;
        let right = if map.locations[a].position[0] > map.locations[b].position[0] {
            a
        } else {
            b
        };
        map.connections[i].biome = map.locations[right].biome.clone();
    }
    Ok(())
}

/// §13.5 step 6: missing end locations.
fn add_missing_end_locations(
    map: &mut CampaignMap,
    content: &MapContent,
    synced: &mut MtRandom,
    g: &mut MtRandom,
    issues: &mut Issues,
) -> Result<(), MapError> {
    let Some(end_biome) = content.end_biome() else {
        return Ok(());
    };
    let wanted =
        usize::try_from(content.level.biomes[end_biome].end_biome_location_count).unwrap_or(1);
    let have = map.end_locations.len();
    if have >= wanted || have == 0 {
        return Ok(());
    }
    let missing = wanted - have;
    issues.warn(format!("{missing} end location(s) missing; creating them"));
    let first = map.locations[map.end_locations[0]].clone();
    for k in 0..missing {
        let t = lerp(0.2, 0.8, k as f32 / missing as f32);
        let x = lerp(first.position[0], map.width as f32, t);
        let d = value(g);
        let y = map.height as f32 * lerp(0.2, 1.0, d);
        let mut loc = Location::new(&first.location_type, [x, y]);
        loc.original_type = first.location_type.clone();
        loc.name_identifier = first.name_identifier.clone();
        loc.raw_name = first.raw_name.clone();
        loc.name_format_index = first.name_format_index;
        loc.display_name = first.display_name.clone();
        loc.biome = Some(content.level.biomes[end_biome].identifier.clone());
        map.locations.push(loc);
        let idx = map.locations.len() - 1;
        rebuild_location_level(map, content, synced, idx, 100.0)?;
        map.end_locations.push(idx);
    }
    Ok(())
}

/// §10.3 "Set location".
fn set_location(map: &mut CampaignMap, index: i32) {
    let Ok(i) = usize::try_from(index) else {
        map.current_location = None;
        return;
    };
    if i >= map.locations.len() {
        map.current_location = None;
        return;
    }
    let old = map.current_location;
    map.current_location = Some(i);
    map.discover(i);
    if let Some(o) = old
        && o != i
        && let Some(c) = map.connection_between(o, i)
    {
        map.connections[c].passed = true;
    }
}

/// §13.5 step 11: the state part (also used for multiplayer updates).
#[allow(clippy::too_many_arguments)]
fn load_state(
    map: &mut CampaignMap,
    el: &RawElement,
    known: &[RawElement],
    content: &MapContent,
    texts: &dyn MapTexts,
    synced: &mut MtRandom,
    unsynced: &mut MtRandom,
    issues: &mut Issues,
) -> Result<(), MapError> {
    set_location(map, int(el, "currentlocation", 0));
    map.world_step_count = int(el, "worldstepcount", 0);
    let version = el.attr("version").unwrap_or("");
    let parsed: GameVersion = version
        .parse()
        .map_err(|_| MapError::Load(format!("incompatible map version {version:?}")))?;
    map.discovered.clear();
    map.visited.clear();
    map.visited_remotely.clear();
    let n = map.locations.len();
    for child in known {
        if child.is("location") {
            let Some(i) = usize::try_from(int(child, "i", -1)).ok().filter(|i| *i < n) else {
                continue;
            };
            if boolean(child, "discovered", false) {
                map.discover(i);
                map.visit(i, false, false, false);
                map.order_tracking_unknown = true;
            }
        } else if child.is("connection") {
            // `passed` and `locked` were read with the connection.
        } else if child.is("radiation") {
            let r = radiation_from(child, content);
            map.radiation = Some(r);
        } else if child.is("discovered") {
            map.discovered_source = Some(child.clone());
            if let Some(ix) = child.attr("indices") {
                for i in int_list(ix) {
                    if let Some(i) = usize::try_from(i).ok().filter(|i| *i < n) {
                        map.discover(i);
                    }
                }
            }
            let tracked = child.attr("trackedvisitedemptylocations").is_some();
            for (_, l) in child.elements().filter(|(_, e)| e.is("location")) {
                if let Some(i) = usize::try_from(int(l, "i", -1)).ok().filter(|i| *i < n) {
                    map.discover(i);
                    map.order_tracking_unknown = true;
                    let outpost = map.locations[i].has_outpost(content, map.radiation.as_ref());
                    if !tracked && !outpost {
                        map.visit(i, false, false, false);
                    }
                }
            }
        } else if child.is("visited") {
            map.visited_source = Some(child.clone());
            if let Some(ix) = child.attr("indices") {
                for i in int_list(ix) {
                    if let Some(i) = usize::try_from(i).ok().filter(|i| *i < n) {
                        map.visit(i, false, false, false);
                    }
                }
            }
            if let Some(ix) = child.attr("visitedremotelyindices") {
                for i in int_list(ix) {
                    if let Some(i) = usize::try_from(i).ok().filter(|i| *i < n)
                        && map.visited.contains(&i)
                        && !map.visited_remotely.contains(&i)
                    {
                        map.visited_remotely.push(i);
                    }
                }
            }
            for (_, l) in child.elements().filter(|(_, e)| e.is("location")) {
                if let Some(i) = usize::try_from(int(l, "i", -1)).ok().filter(|i| *i < n) {
                    map.visit(i, false, false, false);
                }
            }
        }
    }
    super::missions::instantiate_loaded(map, content, &mut |m| issues.warn(m));
    // Pre-1.0 saves without factions.
    if parsed < GameVersion::new(1, 0, 0, 0) && map.locations.iter().all(|l| l.faction.is_none()) {
        reseed(synced, &map.seed)?;
        for i in 0..n {
            let friendly = content
                .location_type(&map.locations[i].location_type)
                .is_some_and(|t| t.friendly_outpost());
            if !friendly {
                continue;
            }
            map.locations[i].faction = random_faction(content, synced, false);
            if Some(i) != map.start_location {
                map.locations[i].secondary_faction = random_faction(content, synced, true);
            }
        }
    }
    let current = map.current_location;
    match (map.current_location_connection, current) {
        (Some(c), Some(cur)) if c >= 0 => {
            if let Some(c) = usize::try_from(c)
                .ok()
                .filter(|c| *c < map.connections.len())
            {
                map.connections[c].locked = false;
                map.selected_connection = Some(c);
                map.selected_location = Some(map.connections[c].other(cur));
            }
        }
        (_, Some(cur)) => {
            let outpost_type = content
                .location_type(&map.locations[cur].location_type)
                .is_some_and(|t| t.has_outpost);
            if !outpost_type && map.selected_location.is_none() {
                issues.warn("the current location has no outpost; selecting a neighbour");
                if let Some(&c) = map.locations[cur].connections.first() {
                    map.selected_connection = Some(c);
                    map.selected_location = Some(map.connections[c].other(cur));
                }
            }
        }
        _ => {}
    }
    if let Some(b) = before_end_location(map, content) {
        if let Some(ti) = content.location_type_index("none") {
            let radiated = map.locations[b].is_critically_radiated(map.radiation.as_ref());
            change_type(
                content,
                texts,
                &mut map.locations[b],
                ti,
                ChangeTypeOptions {
                    create_stores: false,
                    unlock_missions: true,
                    critically_radiated: radiated,
                },
                unsynced,
            );
        }
        map.locations[b].forbid_type_changes = true;
    }
    super::missions::settle(map, content, unsynced);
    crate::home_harbor::outpost::settle(map, content);
    Ok(())
}

// ---- writing ---------------------------------------------------------------------------------

/// Attribute writer that keeps the source text of unchanged values.
pub(crate) struct Out {
    pub(crate) el: RawElement,
}

impl Out {
    pub(crate) fn new(source: Option<&RawElement>, name: &str) -> Self {
        Self {
            el: source.cloned().unwrap_or_else(|| RawElement::new(name)),
        }
    }

    pub(crate) fn str(&mut self, name: &str, v: &str) {
        self.el.set_attr(name, v);
    }

    pub(crate) fn int(&mut self, name: &str, v: i64) {
        let same = self
            .el
            .attr(name)
            .and_then(|s| values::parse_i32(s).ok())
            .is_some_and(|s| i64::from(s) == v);
        if !same {
            self.el.set_attr(name, v.to_string());
        }
    }

    pub(crate) fn float(&mut self, name: &str, v: f32, fmt: fn(f32) -> String) {
        let same = self
            .el
            .attr(name)
            .and_then(parse_float_any)
            .is_some_and(|s| s.to_bits() == v.to_bits() || (s.is_nan() && v.is_nan()));
        if !same {
            self.el.set_attr(name, fmt(v));
        }
    }

    pub(crate) fn boolean(&mut self, name: &str, v: bool, fmt: fn(bool) -> &'static str) {
        let same = self
            .el
            .attr(name)
            .and_then(|s| values::parse_bool(s).ok())
            .is_some_and(|s| s == v);
        if !same {
            self.el.set_attr(name, fmt(v));
        }
    }

    pub(crate) fn ints(&mut self, name: &str, v: &[i64]) {
        let same = self.el.attr(name).is_some_and(|s| {
            int_list(s)
                .iter()
                .map(|i| i64::from(*i))
                .eq(v.iter().copied())
        });
        if !same {
            let text: Vec<String> = v.iter().map(i64::to_string).collect();
            self.el.set_attr(name, text.join(","));
        }
    }

    pub(crate) fn vec2(&mut self, name: &str, v: [f32; 2]) {
        let same = self
            .el
            .attr(name)
            .and_then(|s| values::parse_vec2(s).ok())
            .is_some_and(|s| s[0].to_bits() == v[0].to_bits() && s[1].to_bits() == v[1].to_bits());
        if !same {
            self.el
                .set_attr(name, format!("{},{}", float_s(v[0]), float_s(v[1])));
        }
    }

    pub(crate) fn list(&mut self, name: &str, v: &[String]) {
        let same = self
            .el
            .attr(name)
            .is_some_and(|s| values::identifier_list(s).eq(v.iter().map(String::as_str)));
        if !same {
            self.el.set_attr(name, v.join(","));
        }
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.el.remove_attr(name);
    }

    /// Fills the holes with `fresh` children in order; extra children go
    /// after the last filled hole, or at the start (`at_start`) or the end.
    pub(crate) fn children(&mut self, fresh: Vec<RawElement>, at_start: bool) {
        let holes: Vec<usize> = self
            .el
            .children()
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(&c.node, RawNode::Element(e) if e.is_hole()))
            .map(|(i, _)| i)
            .collect();
        let mut fresh = fresh.into_iter();
        let mut last = None;
        for h in holes {
            let Some(f) = fresh.next() else { break };
            self.el.fill(h, f);
            last = Some(h);
        }
        let pos = match last {
            Some(h) => h + 1,
            None if at_start => 0,
            None => self.el.children().len(),
        };
        for (k, f) in fresh.enumerate() {
            self.el.insert(pos + k, f);
        }
        self.el.drop_holes();
    }
}

fn write_level(level: &LevelData) -> RawElement {
    let mut o = Out::new(level.source.as_ref(), "Level");
    o.str("seed", &level.seed);
    o.str("biome", &level.biome);
    o.str("type", level.level_type.as_str());
    o.float("difficulty", level.difficulty, float_s);
    o.ints(
        "size",
        &[i64::from(level.size[0]), i64::from(level.size[1])],
    );
    o.str("generationparams", &level.generation_params);
    o.int("initialdepth", i64::from(level.initial_depth));
    o.list("exhaustedEventSets", &level.exhausted_event_sets);
    o.remove("eventsexhausted");
    if level.has_beacon_station {
        o.boolean("hasbeaconstation", true, bool_s);
        o.boolean("isbeaconactive", level.is_beacon_active, bool_s);
    } else {
        o.remove("hasbeaconstation");
        o.remove("isbeaconactive");
    }
    if level.has_hunting_grounds {
        o.boolean("hashuntinggrounds", true, bool_x);
    } else {
        o.remove("hashuntinggrounds");
    }
    if level.has_hunting_grounds || level.originally_had_hunting_grounds {
        o.boolean(
            "originallyhadhuntinggrounds",
            level.originally_had_hunting_grounds,
            bool_x,
        );
    } else {
        o.remove("originallyhadhuntinggrounds");
    }
    let mut fresh = Vec::new();
    if level.level_type == LevelType::Outpost {
        if level.event_history.is_empty() {
            o.remove("eventhistory");
        } else {
            o.list("eventhistory", &level.event_history);
        }
        if level.non_repeatable_events.is_empty() {
            o.remove("nonrepeatableevents");
        } else {
            o.list("nonrepeatableevents", &level.non_repeatable_events);
        }
        let kept = level
            .finished_source
            .as_ref()
            .filter(|src| read_finished(std::slice::from_ref(*src)) == level.finished_events);
        if let Some(src) = kept {
            fresh.push(src.clone());
        } else if !level.finished_events.is_empty() {
            let mut f = RawElement::new("FinishedEvents");
            for (set, count) in &level.finished_events {
                let mut e = RawElement::new("FinishedEvents");
                e.set_attr("set", set.as_str());
                e.set_attr("count", count.to_string());
                f.push(e);
            }
            fresh.push(f);
        }
    } else {
        o.remove("eventhistory");
        o.remove("nonrepeatableevents");
    }
    // An unchanged FinishedEvents element keeps its source form.
    o.children(fresh, false);
    o.el
}

fn write_location(loc: &Location, index: usize, content: &MapContent) -> RawElement {
    let mut o = Out::new(loc.source.as_ref(), "location");
    o.str("type", &loc.location_type);
    o.str("originaltype", &loc.original_type);
    o.str("name", &loc.display_name);
    o.str("biome", loc.biome.as_deref().unwrap_or(""));
    o.vec2("position", loc.position);
    o.float("PriceMultiplier", loc.price_multiplier, float_x);
    o.boolean("IsGateBetweenBiomes", loc.is_gate_between_biomes, bool_x);
    o.float(
        "MechanicalPriceMultiplier",
        loc.mechanical_price_multiplier,
        float_x,
    );
    o.int(
        "TimeSinceLastTypeChange",
        i64::from(loc.time_since_last_type_change),
    );
    o.str(
        "LastTypeChangeMessage",
        loc.last_type_change_message.as_deref().unwrap_or(""),
    );
    o.int("turnsinradiation", i64::from(loc.turns_in_radiation));
    o.int(
        "WorldStepsSinceVisited",
        i64::from(loc.world_steps_since_visited),
    );
    o.int("TimesVisited", i64::from(loc.times_visited));
    if loc.initial_population >= 0 {
        o.int("InitialPopulation", i64::from(loc.initial_population));
    } else {
        o.remove("InitialPopulation");
    }
    if loc.base_population >= 0 {
        o.int("BasePopulation", i64::from(loc.base_population));
    } else {
        o.remove("BasePopulation");
    }
    match &loc.raw_name {
        Some(raw) => {
            o.remove("nameIdentifier");
            o.remove("nameFormatIndex");
            o.str("rawName", raw);
        }
        None => {
            o.remove("rawName");
            o.str("nameIdentifier", &loc.name_identifier);
            o.int("nameFormatIndex", i64::from(loc.name_format_index));
        }
    }
    for (name, v) in [
        ("Faction", &loc.faction),
        ("SecondaryFaction", &loc.secondary_faction),
        ("OriginalFaction", &loc.original_faction),
        ("PreviousFaction", &loc.previous_faction),
    ] {
        match v {
            Some(f) => o.str(name, f),
            None => o.remove(name),
        }
    }
    let timer_names: Vec<String> = loc
        .proximity_timers
        .iter()
        .map(|((i, j), _)| format!("proximitytimer{i}-{j}"))
        .collect();
    o.el.retain_attrs(|a| {
        let n = a.name.to_ascii_lowercase();
        !n.starts_with("proximitytimer") || timer_names.contains(&n)
    });
    for (((_, _), v), name) in loc.proximity_timers.iter().zip(&timer_names) {
        o.int(name, i64::from(*v));
    }
    if loc.type_change_cooldown > 0 {
        o.int(
            "locationtypechangecooldown",
            i64::from(loc.type_change_cooldown),
        );
    } else {
        o.remove("locationtypechangecooldown");
    }
    if loc.taken_items.is_empty() {
        o.remove("takenitems");
    } else {
        let text: Vec<String> = loc
            .taken_items
            .iter()
            .map(|t| {
                format!(
                    "{};{};{};{}",
                    t.identifier, t.original_id, t.container_index, t.module_index
                )
            })
            .collect();
        o.str("takenitems", &text.join(","));
    }
    o.int("i", index as i64);
    for legacy in ["discovered", "killedcharacters", "basename"] {
        o.remove(legacy);
    }
    o.el.retain_attrs(|a| !a.name.to_ascii_lowercase().starts_with("changetimer"));
    let mut fresh = Vec::new();
    if let Some(level) = &loc.level {
        fresh.push(write_level(level));
    }
    match &loc.pending_type_change {
        Some(PendingTypeChange::Rule { index, timer }) => {
            let mut e = RawElement::new("pendinglocationtypechange");
            e.set_attr("timer", timer.to_string());
            e.set_attr("index", index.to_string());
            fresh.push(e);
        }
        Some(PendingTypeChange::Mission { identifier, timer }) => {
            let mut e = RawElement::new("pendinglocationtypechange");
            e.set_attr("timer", timer.to_string());
            e.set_attr("missionidentifier", identifier.as_str());
            fresh.push(e);
        }
        None => {}
    }
    for k in &loc.killed_characters {
        let mut e = RawElement::new("KilledCharacter");
        e.set_attr("id", k.id.as_str());
        e.set_attr(
            "WorldStepsSinceKilled",
            k.world_steps_since_killed.to_string(),
        );
        fresh.push(e);
    }
    fresh.extend(crate::store::write_location_stores(&loc.stores));
    fresh.extend(super::missions::write(&loc.missions, index));
    fresh.extend(loc.outpost.iter().map(|o| o.write(content)));
    o.children(fresh, true);
    o.el
}

fn write_connection(c: &Connection, index: usize) -> RawElement {
    let mut o = Out::new(c.source.as_ref(), "connection");
    o.boolean("passed", c.passed, bool_x);
    o.boolean("locked", c.locked, bool_x);
    o.float("difficulty", c.difficulty, float_x);
    o.str("biome", c.biome.as_deref().unwrap_or(""));
    o.int("i", index as i64);
    o.ints("locations", &[c.locations[0] as i64, c.locations[1] as i64]);
    let fresh = c.level.as_ref().map(write_level).into_iter().collect();
    o.children(fresh, true);
    o.el
}

/// The version stamp to write: the higher of the target and the loaded one.
fn version_text(map: &CampaignMap) -> String {
    let loaded = map
        .loaded_version
        .as_deref()
        .and_then(|v| v.parse::<GameVersion>().ok());
    match loaded {
        Some(v) if v > TARGET_VERSION => map.loaded_version.clone().unwrap_or_default(),
        _ => TARGET_VERSION.to_string(),
    }
}

fn index_attr(v: Option<usize>) -> i64 {
    v.map_or(-1, |i| i as i64)
}

/// Writes the `<map>` element (§13.1–§13.6).
pub fn write(map: &CampaignMap, content: &MapContent) -> RawElement {
    let mut o = Out::new(map.source.as_ref(), "map");
    o.str("version", &version_text(map));
    o.int("currentlocation", index_attr(map.current_location));
    o.int("worldstepcount", i64::from(map.world_step_count));
    match map.current_location_connection {
        Some(c) => o.int("currentlocationconnection", i64::from(c)),
        None => o.remove("currentlocationconnection"),
    }
    o.int("width", i64::from(map.width));
    o.int("height", i64::from(map.height));
    o.int("selectedlocation", index_attr(map.selected_location));
    o.int("startlocation", index_attr(map.start_location));
    let ends: Vec<i64> = map.end_locations.iter().map(|i| *i as i64).collect();
    o.ints("endlocations", &ends);
    o.str("seed", &map.seed);
    // Legacy forms are migrated, not kept (save-format.md §12.5).
    o.remove("endlocation");
    let mut fresh: Vec<RawElement> = Vec::new();
    for (i, l) in map.locations.iter().enumerate() {
        fresh.push(write_location(l, i, content));
    }
    for (i, c) in map.connections.iter().enumerate() {
        fresh.push(write_connection(c, i));
    }
    if let Some(r) = &map.radiation {
        let mut ro = Out::new(r.source.as_ref(), "Radiation");
        ro.float("Amount", r.amount, float_s);
        ro.boolean("Enabled", r.enabled, bool_s);
        fresh.push(ro.el);
    }
    if !map.discovered.is_empty() {
        let mut d = Out::new(map.discovered_source.as_ref(), "discovered");
        d.el.retain_attrs(|a| !a.name.eq_ignore_ascii_case("location"));
        cut(&mut d.el, |e| e.is("location"));
        d.el.drop_holes();
        d.boolean("trackedvisitedemptylocations", true, bool_x);
        let v: Vec<i64> = map.discovered.iter().map(|i| *i as i64).collect();
        d.ints("indices", &v);
        fresh.push(d.el);
    }
    if !map.visited.is_empty() {
        let mut v = Out::new(map.visited_source.as_ref(), "visited");
        cut(&mut v.el, |e| e.is("location"));
        v.el.drop_holes();
        let ix: Vec<i64> = map.visited.iter().map(|i| *i as i64).collect();
        v.ints("indices", &ix);
        if map.visited_remotely.is_empty() {
            v.remove("visitedRemotelyIndices");
        } else {
            let r: Vec<i64> = map.visited_remotely.iter().map(|i| *i as i64).collect();
            v.ints("visitedRemotelyIndices", &r);
        }
        fresh.push(v.el);
    }
    o.children(fresh, false);
    o.el
}
