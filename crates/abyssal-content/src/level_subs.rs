// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine files a level places besides outposts (wrecks, beacon
//! stations) and what belongs to them: the wreck AI configurations and the
//! corpses.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §4.1, §5.1, §6, §7.1;
//! `docs/specs/submarine-format.md` §1.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_core::collections::HashMap;

use abyssal_xml::{Element, values};

use crate::afflictions::uint_identifier;
use crate::outposts::modules::{SubFile, id_eq, sort_by_numeric_id};
use crate::outposts::npcs::HumanPrefab;
use crate::prefab_files::{Shape, active, sources};
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};

/// Where a submarine rests in the level (`Placement`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// On the ground.
    #[default]
    Bottom,
    /// Under the ceiling.
    Top,
}

/// A wreck or beacon station file.
#[derive(Debug, Clone)]
pub struct LevelSubFile {
    /// The file.
    pub file: SubFile,
    /// `minleveldifficulty`.
    pub min_difficulty: f32,
    /// `maxleveldifficulty`.
    pub max_difficulty: f32,
    /// `missiontags`.
    pub mission_tags: Vec<String>,
    /// The wreck holds a Thalamus (`wreckcontainsthalamus`).
    pub thalamus: bool,
    /// `placement` (beacon stations).
    pub placement: Placement,
    /// `allowdamagedwalls`.
    pub allow_damaged_walls: bool,
    /// `allowdamageddevices`.
    pub allow_damaged_devices: bool,
    /// `allowdisconnectedwires`.
    pub allow_disconnected_wires: bool,
}

impl LevelSubFile {
    /// Reads the info attributes of the file's root.
    pub fn new(file: SubFile) -> Self {
        let root = file.root();
        Self::read(file, &root)
    }

    fn read(file: SubFile, root: &Element) -> Self {
        let thalamus = match str_or(root, "wreckcontainsthalamus")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "yes" => true,
            "no" => false,
            _ => root.children.iter().filter(|c| c.is("item")).any(|c| {
                values::identifier_list(str_or(c, "tags"))
                    .any(|t| t.eq_ignore_ascii_case("thalamus"))
            }),
        };
        Self {
            min_difficulty: f32_or(root, "minleveldifficulty", 0.0),
            max_difficulty: f32_or(root, "maxleveldifficulty", 100.0),
            mission_tags: values::identifier_list(str_or(root, "missiontags"))
                .map(str::to_owned)
                .collect(),
            thalamus,
            placement: if str_or(root, "placement").trim().eq_ignore_ascii_case("top") {
                Placement::Top
            } else {
                Placement::Bottom
            },
            allow_damaged_walls: bool_or(root, "allowdamagedwalls", true),
            allow_damaged_devices: bool_or(root, "allowdamageddevices", true),
            allow_disconnected_wires: bool_or(root, "allowdisconnectedwires", true),
            file,
        }
    }

    /// It may appear at random in a level of this difficulty (§4.1 step 5,
    /// §7.1 step 6).
    pub fn placeable(&self, difficulty: f32) -> bool {
        difficulty >= self.min_difficulty
            && difficulty <= self.max_difficulty
            && self.mission_tags.is_empty()
    }
}

/// A submarine with an AI crew (`EnemySubmarine`, `missions.md` §7.9).
#[derive(Debug, Clone)]
pub struct EnemySubFile {
    /// The file.
    pub file: SubFile,
    /// `reward` of a mission without one.
    pub reward: f32,
    /// `preferreddifficulty`.
    pub preferred_difficulty: f32,
    /// `commonness`; 0 = only missions that name the file use it.
    pub commonness: f32,
    /// `missiontags`.
    pub mission_tags: Vec<String>,
}

impl EnemySubFile {
    /// Reads the info attributes of the file's root.
    pub fn new(file: SubFile) -> Self {
        let root = file.root();
        Self::read(file, &root)
    }

    fn read(file: SubFile, root: &Element) -> Self {
        Self {
            reward: f32_or(root, "reward", 4000.0),
            preferred_difficulty: f32_or(root, "preferreddifficulty", 50.0),
            commonness: f32_or(root, "commonness", 100.0),
            mission_tags: values::identifier_list(str_or(root, "missiontags"))
                .map(str::to_owned)
                .collect(),
            file,
        }
    }
}

/// A `WreckAIConfig` (§5.1): a kind of Thalamus.
#[derive(Debug, Clone, PartialEq)]
pub struct WreckAiConfig {
    /// `entity`: the identifier and the tag of what belongs to it.
    pub entity: String,
    /// Numeric id.
    pub numeric_id: u32,
    /// `defensiveagent` species.
    pub defensive_agent: String,
    /// `offensiveagent` species.
    pub offensive_agent: String,
    /// `brain` tag.
    pub brain: String,
    /// `spawner` tag.
    pub spawner: String,
    /// `brainroombackground` tag.
    pub background: String,
    /// `agentspawndelay` (s).
    pub spawn_delay: f32,
    /// `agentspawndelayrandomfactor`.
    pub spawn_delay_random: f32,
    /// `agentspawndelaydifficultymultiplier`.
    pub delay_difficulty: f32,
    /// `agentspawncountdifficultymultiplier`.
    pub count_difficulty: f32,
    /// `minagentsperbrainroom`.
    pub min_per_brain_room: i32,
    /// `maxagentsperroom`.
    pub max_per_room: i32,
    /// `minagentsoutside`, `maxagentsoutside`.
    pub outside: [i32; 2],
    /// `minagentsinside`, `maxagentsinside`.
    pub inside: [i32; 2],
    /// `maxagentcount`.
    pub max_count: i32,
    /// `minwaterlevel` (percent).
    pub min_water: f32,
    /// `killagentswhenentitydies`.
    pub kill_agents: bool,
    /// `deadentitycolormultiplier`.
    pub dead_color: f32,
    /// `deadentitycolorfadeouttime` (s).
    pub dead_fade: f32,
    /// `forbiddenammunition`.
    pub forbidden_ammunition: Vec<String>,
}

impl WreckAiConfig {
    /// Reads a configuration element.
    pub fn parse(el: &Element) -> Self {
        let text = |n: &str| str_or(el, n).trim().to_owned();
        let entity = Some(text("entity"))
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| text("identifier"));
        Self {
            numeric_id: uint_identifier(&entity),
            entity,
            defensive_agent: text("defensiveagent"),
            offensive_agent: text("offensiveagent"),
            brain: text("brain"),
            spawner: text("spawner"),
            background: text("brainroombackground"),
            spawn_delay: f32_or(el, "agentspawndelay", 60.0),
            spawn_delay_random: f32_or(el, "agentspawndelayrandomfactor", 0.5),
            delay_difficulty: f32_or(el, "agentspawndelaydifficultymultiplier", 1.0),
            count_difficulty: f32_or(el, "agentspawncountdifficultymultiplier", 1.0),
            min_per_brain_room: i32_or(el, "minagentsperbrainroom", 0),
            max_per_room: i32_or(el, "maxagentsperroom", 3),
            outside: [
                i32_or(el, "minagentsoutside", 2),
                i32_or(el, "maxagentsoutside", 5),
            ],
            inside: [
                i32_or(el, "minagentsinside", 3),
                i32_or(el, "maxagentsinside", 10),
            ],
            max_count: i32_or(el, "maxagentcount", 15),
            min_water: f32_or(el, "minwaterlevel", 100.0),
            kill_agents: bool_or(el, "killagentswhenentitydies", true),
            dead_color: f32_or(el, "deadentitycolormultiplier", 1.0),
            dead_fade: f32_or(el, "deadentitycolorfadeouttime", 1.0),
            forbidden_ammunition: values::identifier_list(str_or(el, "forbiddenammunition"))
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Whether an entity prefab belongs to this Thalamus: its subcategory
    /// is `thalamus` or it has the entity's tag.
    pub fn owns(&self, subcategory: &str, tags: &[String]) -> bool {
        is_thalamus(subcategory) || tags.iter().any(|t| id_eq(t, &self.entity))
    }
}

/// The subcategory is `Thalamus`.
pub fn is_thalamus(subcategory: &str) -> bool {
    subcategory.eq_ignore_ascii_case("thalamus")
}

/// The subcategory of a map entity prefab from its attributes: a category
/// `Thalamus` is an old name of the subcategory of that name
/// (`map-entity-prefabs.md` §2, "category").
pub fn subcategory<'a>(category: Option<&'a str>, subcategory: Option<&'a str>) -> &'a str {
    match category.map(str::trim) {
        Some(c) if is_thalamus(c) => c,
        _ => subcategory.map_or("", str::trim),
    }
}

/// A corpse prefab (§6): a human prefab with money, for wrecks.
#[derive(Debug, Clone, PartialEq)]
pub struct CorpsePrefab {
    /// The human (job, commonness, item sets).
    pub human: Arc<HumanPrefab>,
    /// Numeric id.
    pub numeric_id: u32,
    /// `spawnposition` is a wreck (the default).
    pub in_wrecks: bool,
    /// `minmoney`, `maxmoney`.
    pub money: [i32; 2],
}

impl CorpsePrefab {
    /// Reads a corpse element.
    pub fn parse(el: &Element) -> Self {
        let human = HumanPrefab::parse(el, "");
        let position = str_or(el, "spawnposition").trim();
        Self {
            numeric_id: uint_identifier(&human.identifier),
            human: Arc::new(human),
            in_wrecks: position.is_empty() || position.eq_ignore_ascii_case("wreck"),
            money: [i32_or(el, "minmoney", 0), i32_or(el, "maxmoney", 0)],
        }
    }
}

/// Wrecks, beacon stations and their inhabitants, each list sorted by
/// numeric id.
#[derive(Debug, Clone, Default)]
pub struct LevelSubs {
    /// `Wreck` files.
    pub wrecks: Vec<LevelSubFile>,
    /// `BeaconStation` files.
    pub beacons: Vec<LevelSubFile>,
    /// `EnemySubmarine` files in the order of the saved submarines ([`LevelSubs::saved_key`]).
    pub enemies: Vec<EnemySubFile>,
    /// Wreck AI configurations.
    pub wreck_ai: Vec<Arc<WreckAiConfig>>,
    /// Corpse prefabs.
    pub corpses: Vec<CorpsePrefab>,
    /// Content errors, with the package priority.
    pub errors: Vec<(usize, String)>,
    /// The folder the paths of the core package begin in.
    install_root: Option<PathBuf>,
}

impl LevelSubs {
    /// What the list of all submarines a machine knows is sorted by.
    // Matches original behaviour: their paths as the game writes them (relative to the install, if
    // they are in it), compared by code units. Missions draw from this order (`missions.md` §6.9).
    #[must_use]
    pub fn saved_key(&self, file: &SubFile) -> Vec<u16> {
        let root = self.install_root.as_deref();
        let path = root.and_then(|r| file.path.strip_prefix(r).ok());
        let path = path.unwrap_or(&file.path).to_string_lossy();
        path.replace('\\', "/").encode_utf16().collect()
    }

    /// These files in the order of the saved submarines.
    #[must_use]
    pub fn in_saved_order<'a>(&self, files: &'a [LevelSubFile]) -> Vec<&'a LevelSubFile> {
        let mut files: Vec<_> = files.iter().collect();
        files.sort_by_cached_key(|f| self.saved_key(&f.file));
        files
    }
}

/// The folder of the install, by a file of the core package.
fn install_root(reports: &[crate::PackageLoadReport]) -> Option<PathBuf> {
    { reports.iter().flat_map(|r| &r.files) }.find_map(|(entry, result)| {
        let raw = entry.path.raw().replace('\\', "/");
        let own = raw.to_lowercase().starts_with("content/");
        let path = &result.as_ref().ok().filter(|_| own)?.path;
        Some(path.ancestors().nth(raw.split('/').count())?.to_path_buf())
    })
}

/// Reads the level submarines from the load reports.
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> LevelSubs {
    let mut out = LevelSubs {
        install_root: install_root(reports),
        ..LevelSubs::default()
    };
    let read = |kind: &str| {
        let mut list = Vec::new();
        for report in reports {
            for (entry, result) in &report.files {
                if !entry.kind.eq_ignore_ascii_case(kind) {
                    continue;
                }
                let Ok(loaded) = result else { continue };
                if let Some(doc) = &loaded.document {
                    list.push(SubFile::of_report(loaded, report.package, &doc.root));
                }
            }
        }
        list
    };
    // The trees are here now; the files would have to read theirs again.
    let documents = reports.iter().flat_map(|r| &r.files);
    let roots: HashMap<&Path, &Element> = documents
        .filter_map(|(_, result)| {
            let loaded = result.as_ref().ok()?;
            Some((loaded.path.as_path(), &loaded.document.as_ref()?.root))
        })
        .collect();
    let root_of = |file: &SubFile| roots.get(file.path.as_path()).copied();
    let files = |kind: &str, errors: &mut Vec<(usize, String)>| {
        let mut list = read(kind);
        if let Some(e) = sort_by_numeric_id(&mut list) {
            errors.push((0, e));
        }
        list.into_iter()
            .map(|f| match root_of(&f) {
                Some(root) => LevelSubFile::read(f, root),
                None => LevelSubFile::new(f),
            })
            .collect::<Vec<LevelSubFile>>()
    };
    out.wrecks = files("wreck", &mut out.errors);
    out.beacons = files("beaconstation", &mut out.errors);
    out.enemies = read("enemysubmarine")
        .into_iter()
        .map(|f| match root_of(&f) {
            Some(root) => EnemySubFile::read(f, root),
            None => EnemySubFile::new(f),
        })
        .collect();
    let mut enemies = std::mem::take(&mut out.enemies);
    enemies.sort_by_cached_key(|f| out.saved_key(&f.file));
    out.enemies = enemies;
    let configs = sources(reports, "wreckaiconfig");
    out.wreck_ai = active(
        &configs,
        Shape {
            plural: &["wreckaiconfigs"],
            prefab: "wreckaiconfig",
            id_attr: "entity",
        },
        &mut out.errors,
    )
    .into_iter()
    .map(|c| Arc::new(WreckAiConfig::parse(c.element)))
    .collect();
    out.wreck_ai.sort_by_key(|c| c.numeric_id);
    let corpses = sources(reports, "corpses");
    out.corpses = active(
        &corpses,
        Shape {
            plural: &["corpses"],
            prefab: "corpse",
            id_attr: "identifier",
        },
        &mut out.errors,
    )
    .into_iter()
    .map(|c| CorpsePrefab::parse(c.element))
    .collect();
    out.corpses.sort_by_key(|c| c.numeric_id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn file(xml: &str) -> LevelSubFile {
        let doc = Document::parse(xml).expect("xml");
        LevelSubFile::new(SubFile::new("x/Old_Boat.sub".into(), 0, Arc::new(doc.root)))
    }

    #[test]
    fn saved_submarines_are_sorted_by_their_paths() {
        let subs = LevelSubs {
            install_root: Some("/games/b".into()),
            ..LevelSubs::default()
        };
        let root = Document::parse("<Submarine/>").expect("xml").root;
        let files: Vec<LevelSubFile> = [
            "/games/b/DLC/x/Content/a.sub",
            "/games/b/Content/Map/Humpback.sub",
            "/games/b/Content/Map/Dugong.sub",
            "/home/me/mods/1/z.sub",
        ]
        .map(|p| LevelSubFile::new(SubFile::new(p.into(), 0, Arc::new(root.clone()))))
        .into();
        let order = subs.in_saved_order(&files);
        let stems: Vec<&str> = order.iter().map(|f| f.file.stem.as_str()).collect();
        assert_eq!(stems, ["z", "Dugong", "Humpback", "a"]);
    }

    #[test]
    fn file_info_and_the_thalamus_guess() {
        let f = file(
            r#"<Submarine MinLevelDifficulty="20" MaxLevelDifficulty="40" Placement="Top"
                 AllowDamagedWalls="false"><Item tags="a,thalamus"/></Submarine>"#,
        );
        assert_eq!(f.file.stem, "Old_Boat");
        assert!(f.placeable(20.0) && f.placeable(40.0) && !f.placeable(40.5));
        assert_eq!(f.placement, Placement::Top);
        assert!(!f.allow_damaged_walls && f.allow_damaged_devices);
        assert!(f.thalamus, "guessed from the item");
        let f = file(
            r#"<Submarine WreckContainsThalamus="No" MissionTags="special"><Item tags="thalamus"/></Submarine>"#,
        );
        assert!(!f.thalamus && !f.placeable(50.0));
        assert!(!file("<Submarine/>").thalamus);
    }

    #[test]
    fn wreck_ai_and_corpses() {
        let el = Document::parse(
            r#"<WreckAIConfig Entity="blob" Brain="blobbrain" MinAgentsInside="7"
                 ForbiddenAmmunition="a, b"/>"#,
        )
        .expect("xml");
        let c = WreckAiConfig::parse(&el.root);
        assert_eq!((c.entity.as_str(), c.inside), ("blob", [7, 10]));
        assert_eq!(c.forbidden_ammunition, ["a", "b"]);
        assert!(c.owns("", &["Blob".to_owned()]) && c.owns("Thalamus", &[]));
        assert!(!c.owns("other", &["door".to_owned()]));
        let el = Document::parse(r#"<Corpse identifier="dead" job="captain" maxmoney="5"/>"#)
            .expect("xml");
        let c = CorpsePrefab::parse(&el.root);
        assert!(c.in_wrecks && c.money == [0, 5] && c.human.job == "captain");
    }
}
