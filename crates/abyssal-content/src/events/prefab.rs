// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event prefabs and the kind-specific data of each event kind.
//! Rules: `docs/specs/events.md` §2.2–§2.3, §9.1–§9.2, §10.1, §10.9,
//! §10.10.

use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::Issues;
use super::actions::{ActionDef, Group, parse_group};
use super::traitor::TraitorDef;
use crate::prefabs::attrs::{bool_or, color_or, f32_or, i32_or, str_or};

/// One event prefab (standalone or inline in a set).
#[derive(Debug, Clone)]
pub struct EventPrefab {
    /// Identifier.
    pub identifier: String,
    /// `name` attribute (text tag), empty when absent.
    pub name: String,
    /// `tags`, lower-cased.
    pub tags: Vec<String>,
    /// `biome`.
    pub biome: String,
    /// `faction`.
    pub faction: String,
    /// `commonness`.
    pub commonness: f32,
    /// `probability` / `spawnprobability`, clamped to [0, 1].
    pub probability: f32,
    /// `triggereventcooldown` (default by element name, §2.3).
    pub trigger_cooldown: bool,
    /// `RequiredLayer`.
    pub required_layer: String,
    /// `RequiredSpawnPointTag`.
    pub required_spawn_point_tag: String,
    /// `unlockpathevent`.
    pub unlock_path_event: bool,
    /// `unlockpathtooltip`.
    pub unlock_path_tooltip: String,
    /// `unlockpathreputation`.
    pub unlock_path_reputation: i32,
    /// `DifficultyIconCount`.
    pub difficulty_icon_count: i32,
    /// Whether an `<icon>` child exists.
    pub has_icon: bool,
    /// The `<icon>` child.
    pub icon: Option<Arc<Element>>,
    /// The icon colour (`color` of the `<icon>` child).
    pub icon_color: [u8; 4],
    /// Standalone (from `EventPrefabs`) or inline in a set.
    pub standalone: bool,
    /// The element name as written.
    pub element_name: String,
    /// Kind-specific data.
    pub kind: EventKind,
}

/// What an event prefab creates.
#[derive(Debug, Clone)]
pub enum EventKind {
    /// `ScriptedEvent`.
    Scripted(Arc<ScriptedDef>),
    /// `TraitorEvent` (multiplayer only; a scripted event).
    Traitor(Arc<TraitorDef>),
    /// `MonsterEvent`.
    Monster(MonsterDef),
    /// `ArtifactEvent` (`itemidentifier`).
    Artifact {
        /// Item prefab identifier.
        item: String,
    },
    /// `MalfunctionEvent`.
    Malfunction {
        /// `minitemamount`.
        min_items: i32,
        /// `maxitemamount`.
        max_items: i32,
        /// `decreaseconditionamount`.
        decrease: f32,
        /// `duration`.
        duration: f32,
        /// `itemidentifiers`.
        items: Vec<String>,
    },
    /// Any other element name: instances cannot be created (§2.2).
    Unknown,
}

/// A scripted event's actions and requirements (§9.1–§9.2).
#[derive(Debug, Clone, Default)]
pub struct ScriptedDef {
    /// Top-level actions in order.
    pub actions: Group,
    /// The `OnRoundEndAction` (last one wins).
    pub on_round_end: Option<Arc<ActionDef>>,
    /// The number of top-level actions before it (`event-actions.md` §8.2).
    pub before_round_end: usize,
    /// `requireddestinationtypes`.
    pub required_destination_types: Vec<String>,
    /// `requirebeaconstation`.
    pub require_beacon_station: bool,
    /// `RequiredDestinationFaction`.
    pub required_destination_faction: String,
}

/// Monster event attributes (§10.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MonsterDef {
    /// Species identifier (`characterfile`).
    pub species: String,
    /// `minamount`.
    pub min_amount: i32,
    /// `maxamount` (raised to the minimum).
    pub max_amount: i32,
    /// `maxamountperlevel` (`i32::MAX` = unlimited).
    pub max_amount_per_level: i32,
    /// `spawntype` flags (`PositionType`).
    pub spawn_type: u32,
    /// `spawnpointtag`.
    pub spawn_point_tag: String,
    /// `spawndistance`.
    pub spawn_distance: f32,
    /// `offset`.
    pub offset: f32,
    /// `scatter`, clamped to [0, 10000].
    pub scatter: f32,
    /// `delaybetweenspawns`.
    pub delay_between_spawns: f32,
    /// `resettime`.
    pub reset_time: f32,
    /// `playdeadprobability`.
    pub play_dead_probability: Option<f32>,
}

/// `PositionType` flag values (§10.1).
pub const POSITION_TYPES: [(&str, u32); 9] = [
    ("mainpath", 1),
    ("sidepath", 2),
    ("cave", 4),
    ("ruin", 8),
    ("wreck", 16),
    ("beaconstation", 32),
    ("abyss", 64),
    ("abysscave", 128),
    ("outpost", 256),
];

fn position_types(value: &str) -> u32 {
    let mut flags = 0;
    for part in value.split(',') {
        let p = part.trim().to_ascii_lowercase();
        if let Some((_, v)) = POSITION_TYPES.iter().find(|(n, _)| *n == p) {
            flags |= v;
        } else if let Ok(n) = p.parse::<u32>() {
            flags |= n;
        }
    }
    flags
}

impl EventPrefab {
    /// Parses an event prefab element.
    pub fn parse(el: &Element, identifier: &str, standalone: bool, issues: &mut Issues) -> Self {
        let lower = el.name.to_ascii_lowercase();
        let probability = el
            .attr("probability")
            .or_else(|| el.attr("spawnprobability"))
            .and_then(|v| values::parse_f32(v.trim()).ok())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        // Exactly `ScriptedEvent` defaults to false (§2.3).
        let trigger_cooldown = bool_or(el, "triggereventcooldown", lower != "scriptedevent");
        let icon = el.child("icon");
        let kind = match lower.as_str() {
            "scriptedevent" => EventKind::Scripted(Arc::new(parse_scripted(el, issues))),
            "traitorevent" => {
                let actions = Arc::new(parse_scripted(el, issues));
                let def = TraitorDef::parse(el, identifier, actions, issues);
                EventKind::Traitor(Arc::new(def))
            }
            "monsterevent" => EventKind::Monster(parse_monster(el, identifier, issues)),
            "artifactevent" => {
                let mut item = str_or(el, "itemidentifier").trim().to_owned();
                if item.is_empty() {
                    let name = str_or(el, "itemname").trim();
                    if !name.is_empty() {
                        issues.error(format!(
                            "artifact event \"{identifier}\": use itemidentifier instead of itemname"
                        ));
                        item = name.to_owned();
                    }
                }
                EventKind::Artifact { item }
            }
            "malfunctionevent" => {
                let min = i32_or(el, "minitemamount", 1);
                EventKind::Malfunction {
                    min_items: min,
                    max_items: i32_or(el, "maxitemamount", min),
                    decrease: f32_or(el, "decreaseconditionamount", 0.0),
                    duration: f32_or(el, "duration", 0.0),
                    items: values::identifier_list(str_or(el, "itemidentifiers"))
                        .map(str::to_owned)
                        .collect(),
                }
            }
            _ => {
                issues.error(format!(
                    "event \"{identifier}\": could not find an event class \"{}\"",
                    el.name
                ));
                EventKind::Unknown
            }
        };
        Self {
            identifier: identifier.to_owned(),
            name: str_or(el, "name").to_owned(),
            tags: values::identifier_list(str_or(el, "tags"))
                .map(str::to_lowercase)
                .collect(),
            biome: str_or(el, "biome").trim().to_owned(),
            faction: str_or(el, "faction").trim().to_owned(),
            commonness: f32_or(el, "commonness", 1.0),
            probability,
            trigger_cooldown,
            required_layer: str_or(el, "requiredlayer").trim().to_owned(),
            required_spawn_point_tag: str_or(el, "requiredspawnpointtag").trim().to_owned(),
            unlock_path_event: bool_or(el, "unlockpathevent", false),
            unlock_path_tooltip: el
                .attr("unlockpathtooltip")
                .unwrap_or("lockedpathtooltip")
                .to_owned(),
            unlock_path_reputation: i32_or(el, "unlockpathreputation", 0),
            difficulty_icon_count: i32_or(el, "difficultyiconcount", -1),
            has_icon: icon.is_some(),
            icon: icon.cloned().map(Arc::new),
            icon_color: icon.map_or([0; 4], |i| color_or(i, "color", [245, 105, 105, 255])),
            standalone,
            element_name: el.name.clone(),
            kind,
        }
    }

    /// The scripted definition of a scripted or traitor event.
    pub fn scripted(&self) -> Option<&Arc<ScriptedDef>> {
        match &self.kind {
            EventKind::Scripted(d) => Some(d),
            EventKind::Traitor(d) => Some(&d.scripted),
            _ => None,
        }
    }

    /// The data of a traitor event.
    pub fn traitor(&self) -> Option<&Arc<TraitorDef>> {
        match &self.kind {
            EventKind::Traitor(d) => Some(d),
            _ => None,
        }
    }
}

fn parse_scripted(el: &Element, issues: &mut Issues) -> ScriptedDef {
    let id = str_or(el, "identifier");
    let traitor = el.is("traitorevent");
    let mut def = ScriptedDef {
        required_destination_types: values::identifier_list(str_or(el, "requireddestinationtypes"))
            .map(str::to_lowercase)
            .collect(),
        require_beacon_station: bool_or(el, "requirebeaconstation", false),
        required_destination_faction: str_or(el, "requireddestinationfaction").trim().to_owned(),
        ..ScriptedDef::default()
    };
    let indices = super::actions::descendant_indices(el);
    let mut kept: Vec<&Element> = Vec::new();
    for child in &el.children {
        if child.is("icon") {
            continue;
        }
        if child.is("onroundendaction") {
            let group = parse_group(child, &indices, issues);
            def.on_round_end = Some(Arc::new(ActionDef::on_round_end(child, group)));
            continue;
        }
        // Traitor events keep their own data elements out of the actions.
        if traitor && TRAITOR_DATA.iter().any(|n| child.is(n)) {
            continue;
        }
        kept.push(child);
    }
    def.actions = super::actions::parse_list(kept.into_iter(), &indices, issues);
    if def.actions.is_empty() {
        issues.error(format!(
            "scripted event \"{id}\" has no actions; the event will do nothing"
        ));
    }
    if let Some(end) = &def.on_round_end {
        def.before_round_end = def.actions.iter().filter(|a| a.index < end.index).count();
    }
    super::actions::validate_labels(&def, id, issues);
    def
}

/// Child elements of a traitor event that are data, not actions.
const TRAITOR_DATA: [&str; 3] = [
    "reputationrequirement",
    "missionrequirement",
    "levelrequirement",
];

fn parse_monster(el: &Element, identifier: &str, issues: &mut Issues) -> MonsterDef {
    let species = str_or(el, "characterfile").trim().to_owned();
    if species.is_empty() {
        issues.error(format!(
            "monster event \"{identifier}\": no characterfile (the event cannot be created)"
        ));
    }
    let amount = i32_or(el, "amount", 1);
    let min_amount = i32_or(el, "minamount", amount);
    let max_amount = i32_or(el, "maxamount", 1).max(min_amount);
    let mut spawn_type = el.attr("spawntype").map_or(1, position_types);
    if bool_or(el, "spawndeep", false) {
        spawn_type = 64;
    }
    MonsterDef {
        species,
        min_amount,
        max_amount,
        max_amount_per_level: i32_or(el, "maxamountperlevel", i32::MAX),
        spawn_type,
        spawn_point_tag: str_or(el, "spawnpointtag").to_owned(),
        spawn_distance: f32_or(el, "spawndistance", 0.0),
        offset: f32_or(el, "offset", 0.0),
        scatter: f32_or(el, "scatter", 500.0).clamp(0.0, 10000.0),
        delay_between_spawns: f32_or(el, "delaybetweenspawns", 0.1),
        reset_time: f32_or(el, "resettime", 0.0),
        play_dead_probability: el
            .attr("playdeadprobability")
            .and_then(|v| values::parse_f32(v.trim()).ok()),
    }
}
