// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Job prefabs (`Jobs` files), skill prefabs, skill settings, name tables,
//! personality traits and the character info record built from them.
//!
//! Rules: docs/specs/character-info.md §3 (jobs), §4.1 (skill prefabs and
//! their sort), §4.4 (skill settings), §5 (creating an info), §5.3 (names),
//! §5.5 (personality), §5.6 (salary), §5.9 (identity hash). Prefab
//! collection rules (`<Override>`, duplicates, `<Clear>`):
//! docs/specs/content-packages.md §5.2; numeric ids:
//! docs/specs/xml-reading.md §4.8.
//!
//! Everything here is plain data: the simulation attaches infos to
//! characters, rolls them on its own streams and applies skill gain with
//! the character's stats (`abyssal-sim`'s `info` module).

mod build;
pub mod info;
pub mod names;
pub mod settings;
pub mod sort;
pub mod traits;

#[cfg(test)]
mod tests;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_core::random::{GameRng, range_i32};
use abyssal_xml::{Element, color, values};

pub use build::{CrewContent, build_from_reports};
pub use info::{CharacterInfo, InfoIdCounter, Job, Skill, Team};
pub use names::NameTable;
pub use settings::SkillSettings;
pub use traits::{PersonalityTrait, PersonalityTraits};

/// The numeric 32-bit id of a prefab identifier (`xml-reading.md` §4.8):
/// MD5 over the lower-cased UTF-8 bytes, folded by rotating left 5 bits and
/// XOR-ing each digest byte in. Collisions are handled by the collection.
pub fn numeric_id(identifier: &str) -> u32 {
    let digest = crate::hash::Md5Hash::of(identifier.to_lowercase().as_bytes());
    digest
        .0
        .iter()
        .fold(0u32, |v, &b| v.rotate_left(5) ^ u32::from(b))
}

/// Assigns numeric ids in load order: an id already taken by another
/// identifier is incremented until free (with a warning, §4.8).
pub(crate) fn assign_numeric_ids<'a>(identifiers: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut taken: HashMap<u32, String> = HashMap::default();
    let mut out = Vec::new();
    for id in identifiers {
        let mut n = numeric_id(id);
        while let Some(other) = taken.get(&n) {
            if other.eq_ignore_ascii_case(id) {
                break;
            }
            tracing::warn!(
                "numeric id {n} of \"{id}\" is taken by \"{other}\"; using the next one"
            );
            n = n.wrapping_add(1);
        }
        taken.insert(n, id.to_owned());
        out.push(n);
    }
    out
}

/// AI idle behaviour of a job (`idlebehavior`, hook).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IdleBehavior {
    /// `Patrol`.
    Patrol,
    /// `Passive` (default).
    #[default]
    Passive,
    /// `StayInHull`.
    StayInHull,
    /// `Active`.
    Active,
}

impl IdleBehavior {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "patrol" => Self::Patrol,
            "passive" => Self::Passive,
            "stayinhull" => Self::StayInHull,
            "active" => Self::Active,
            _ => return None,
        })
    }
}

/// The `gamemode` of a job item (§3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JobGameMode {
    /// In every mode.
    #[default]
    Any,
    /// Only in PvP modes.
    PvP,
    /// Only outside PvP modes.
    PvE,
}

impl JobGameMode {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "any" => Self::Any,
            "pvp" => Self::PvP,
            "pve" => Self::PvE,
            _ => return None,
        })
    }
}

/// A skill prefab: one child of a job's `<Skills>` (§4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SkillPrefab {
    /// `identifier` as written (compared ignoring case).
    pub identifier: String,
    /// `level`: initial level range outside PvP.
    pub level: [f32; 2],
    /// `pvplevel`: initial level range in PvP (default `level`).
    pub pvp_level: [f32; 2],
    /// `pricemultiplier` (default 15).
    pub price_multiplier: f32,
    /// `primary`.
    pub primary: bool,
}

/// Default skill price multiplier (§4.1).
// Matches original behaviour: skill prefab price multiplier default 15.
pub const DEFAULT_SKILL_PRICE_MULTIPLIER: f32 = 15.0;

/// A job item of an item set (§3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct JobItem {
    /// `identifier`.
    pub identifier: String,
    /// `identifierteam2` (empty = none).
    pub identifier_team2: String,
    /// `showpreview` (default true).
    pub show_preview: bool,
    /// `gamemode` (default: the parent's, else `Any`).
    pub game_mode: JobGameMode,
    /// `amount` (default 1).
    pub amount: i32,
    /// `equip`.
    pub equip: bool,
    /// `outfit`.
    pub outfit: bool,
    /// `infinite`.
    pub infinite: bool,
    /// Index of the parent job item in the set, for child items.
    pub parent: Option<usize>,
}

impl JobItem {
    /// The effective identifier for a character on team 2 or not, in a PvP
    /// mode or not (§3.4); `None` when nothing is created.
    pub fn effective_identifier(&self, team2: bool, pvp: bool) -> Option<&str> {
        match (self.game_mode, pvp) {
            (JobGameMode::PvP, false) | (JobGameMode::PvE, true) => return None,
            _ => {}
        }
        if team2 && !self.identifier_team2.is_empty() {
            Some(&self.identifier_team2)
        } else {
            Some(&self.identifier)
        }
    }
}

/// An `<ItemSet>`: the items of one job variant, depth-first (a parent
/// before its children).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemSet {
    /// Items in document order.
    pub items: Vec<JobItem>,
}

/// An `<AutonomousObjectives>` child (AI hook).
#[derive(Debug, Clone, PartialEq)]
pub struct AutonomousObjective {
    /// `identifier` (legacy `aitag`).
    pub identifier: String,
    /// `option`.
    pub option: String,
    /// `prioritymodifier` (default 1, negative → 0).
    pub priority_modifier: f32,
    /// `ignoreatoutpost`.
    pub ignore_at_outpost: bool,
    /// `ignoreatnonoutpost`.
    pub ignore_at_non_outpost: bool,
}

/// A job prefab (§3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct JobPrefab {
    /// `identifier` as written (compared ignoring case).
    pub identifier: String,
    /// Numeric id (`xml-reading.md` §4.8).
    pub numeric_id: u32,
    /// Package index (priority) of the defining file.
    pub package: usize,
    /// Defined inside `<Override>`.
    pub is_override: bool,
    /// `uicolor` (default white).
    pub ui_color: [u8; 4],
    /// `idlebehavior`.
    pub idle_behavior: IdleBehavior,
    /// `onlyjobspecificdialog`.
    pub only_job_specific_dialog: bool,
    /// `initialcount`.
    pub initial_count: i32,
    /// `campaignsetupuiorder` (default 10).
    pub campaign_setup_ui_order: i32,
    /// `allowalways`.
    pub allow_always: bool,
    /// `maxnumber` (default 100).
    pub max_number: i32,
    /// `minnumber`.
    pub min_number: i32,
    /// `minkarma`.
    pub min_karma: f32,
    /// `pricemultiplier` (default 1).
    pub price_multiplier: f32,
    /// `vitalitymodifier`.
    pub vitality_modifier: f32,
    /// `hiddenjob`.
    pub hidden: bool,
    /// Item sets (variants) in document order.
    pub item_sets: Vec<ItemSet>,
    /// Skill prefabs, sorted (§4.1).
    pub skills: Vec<SkillPrefab>,
    /// Autonomous objectives (AI hook).
    pub autonomous_objectives: Vec<AutonomousObjective>,
    /// Appropriate orders / objectives (hook).
    pub appropriate_orders: Vec<String>,
    /// The `<JobIcon>` sprite element (UI hook).
    pub icon: Option<Element>,
    /// The `<JobIconSmall>` sprite element (UI hook).
    pub icon_small: Option<Element>,
}

impl JobPrefab {
    /// A job with this identifier and every attribute at its default, no
    /// skills and no item sets (tests and debug tools).
    pub fn new(identifier: &str) -> Self {
        Self {
            identifier: identifier.to_owned(),
            numeric_id: numeric_id(identifier),
            package: 0,
            is_override: false,
            ui_color: [255; 4],
            idle_behavior: IdleBehavior::Passive,
            only_job_specific_dialog: false,
            initial_count: 0,
            campaign_setup_ui_order: 10,
            allow_always: false,
            max_number: 100,
            min_number: 0,
            min_karma: 0.0,
            price_multiplier: 1.0,
            vitality_modifier: 0.0,
            hidden: false,
            item_sets: Vec::new(),
            skills: Vec::new(),
            autonomous_objectives: Vec::new(),
            appropriate_orders: Vec::new(),
            icon: None,
            icon_small: None,
        }
    }

    /// Number of item sets (the job's variant count).
    pub fn variant_count(&self) -> usize {
        self.item_sets.len()
    }

    /// The primary skill: the first sorted skill with `primary="true"`.
    pub fn primary_skill(&self) -> Option<&SkillPrefab> {
        self.skills.iter().find(|s| s.primary)
    }

    /// The skill prefab with this identifier.
    pub fn skill(&self, identifier: &str) -> Option<&SkillPrefab> {
        self.skills
            .iter()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
    }

    /// Reads one job element. Content errors go to `errors`.
    pub fn read(
        el: &Element,
        package: usize,
        is_override: bool,
        errors: &mut Vec<String>,
    ) -> Option<Self> {
        let identifier = el.attr("identifier").unwrap_or("").trim().to_owned();
        if identifier.is_empty() {
            errors.push(format!(
                "job prefab <{}> (line {}) has no identifier",
                el.name, el.line
            ));
            return None;
        }
        let mut a = Attrs {
            el,
            errors,
            what: &identifier,
        };
        let ui_color = el.attr("uicolor").map_or([255; 4], |v| {
            color::parse_color(v, &|_| None).unwrap_or_else(|e| {
                a.errors.push(format!("job \"{identifier}\": uicolor: {e}"));
                [255; 4]
            })
        });
        let idle_behavior = match el.attr("idlebehavior") {
            None => IdleBehavior::Passive,
            Some(v) => IdleBehavior::parse(v).unwrap_or_else(|| {
                a.errors
                    .push(format!("job \"{identifier}\": invalid idlebehavior {v:?}"));
                IdleBehavior::Passive
            }),
        };
        let mut job = Self {
            numeric_id: 0,
            package,
            is_override,
            ui_color,
            idle_behavior,
            only_job_specific_dialog: a.bool("onlyjobspecificdialog", false),
            initial_count: a.int("initialcount", 0),
            campaign_setup_ui_order: a.int("campaignsetupuiorder", 10),
            allow_always: a.bool("allowalways", false),
            max_number: a.int("maxnumber", 100),
            min_number: a.int("minnumber", 0),
            min_karma: a.float("minkarma", 0.0),
            price_multiplier: a.float("pricemultiplier", 1.0),
            vitality_modifier: a.float("vitalitymodifier", 0.0),
            hidden: a.bool("hiddenjob", false),
            item_sets: Vec::new(),
            skills: Vec::new(),
            autonomous_objectives: Vec::new(),
            appropriate_orders: Vec::new(),
            icon: None,
            icon_small: None,
            identifier: identifier.clone(),
        };
        for child in &el.children {
            match child.name.to_ascii_lowercase().as_str() {
                "itemset" => {
                    let mut set = ItemSet::default();
                    read_items(child, None, JobGameMode::Any, &mut set, &identifier, errors);
                    job.item_sets.push(set);
                }
                "skills" => {
                    for s in &child.children {
                        job.skills.push(read_skill(s, &identifier, errors));
                    }
                }
                "autonomousobjectives" => {
                    for o in &child.children {
                        let mut a = Attrs {
                            el: o,
                            errors,
                            what: &identifier,
                        };
                        let id = o
                            .attr("identifier")
                            .or_else(|| o.attr("aitag"))
                            .unwrap_or("")
                            .trim()
                            .to_owned();
                        job.autonomous_objectives.push(AutonomousObjective {
                            identifier: id,
                            option: o.attr("option").unwrap_or("").trim().to_owned(),
                            priority_modifier: a.float("prioritymodifier", 1.0).max(0.0),
                            ignore_at_outpost: a.bool("ignoreatoutpost", false),
                            ignore_at_non_outpost: a.bool("ignoreatnonoutpost", false),
                        });
                    }
                }
                "appropriateorders" | "appropriateobjectives" => {
                    job.appropriate_orders.extend(
                        child
                            .children
                            .iter()
                            .map(|o| o.attr("identifier").unwrap_or("").trim().to_owned()),
                    );
                }
                "jobicon" => job.icon = child.children.first().cloned(),
                "jobiconsmall" => job.icon_small = child.children.first().cloned(),
                _ => {}
            }
        }
        sort::sort_skills(&mut job.skills);
        Some(job)
    }
}

/// Attribute reader that reports invalid values (the default is kept, as
/// the attribute helpers do; `xml-reading.md` §4).
struct Attrs<'a> {
    el: &'a Element,
    errors: &'a mut Vec<String>,
    what: &'a str,
}

impl Attrs<'_> {
    fn report(&mut self, name: &str, value: &str, kind: &str) {
        self.errors.push(format!(
            "job \"{}\": <{}> line {}: invalid {kind} {name}={value:?}",
            self.what, self.el.name, self.el.line
        ));
    }

    fn bool(&mut self, name: &str, default: bool) -> bool {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_bool(v).unwrap_or_else(|_| {
                self.report(name, v, "bool");
                default
            }),
        }
    }

    fn int(&mut self, name: &str, default: i32) -> i32 {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_i32(v).unwrap_or_else(|_| {
                self.report(name, v, "int");
                default
            }),
        }
    }

    fn float(&mut self, name: &str, default: f32) -> f32 {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_f32(v).unwrap_or_else(|_| {
                self.report(name, v, "float");
                default
            }),
        }
    }
}

/// A skill level range (§4.1): with a comma a 2-vector, else one float
/// (v, v); anything else the default.
fn parse_range(value: &str) -> Option<[f32; 2]> {
    if value.contains(',') {
        values::parse_vec2(value).ok()
    } else {
        // The permissive "any" number style has no trailing `f`.
        if value.trim().ends_with(['f', 'F']) {
            return None;
        }
        values::parse_f32(value).ok().map(|v| [v, v])
    }
}

fn read_skill(el: &Element, job: &str, errors: &mut Vec<String>) -> SkillPrefab {
    let range = |name: &str, default: [f32; 2], errors: &mut Vec<String>| match el.attr(name) {
        None => default,
        Some(v) => parse_range(v).unwrap_or_else(|| {
            errors.push(format!(
                "job \"{job}\": skill line {}: invalid {name} {v:?}",
                el.line
            ));
            default
        }),
    };
    let level = range("level", [0.0; 2], errors);
    let pvp_level = range("pvplevel", level, errors);
    let mut a = Attrs {
        el,
        errors,
        what: job,
    };
    SkillPrefab {
        identifier: el.attr("identifier").unwrap_or("").trim().to_owned(),
        level,
        pvp_level,
        price_multiplier: a.float("pricemultiplier", DEFAULT_SKILL_PRICE_MULTIPLIER),
        primary: a.bool("primary", false),
    }
}

/// Reads the `<Item>` children of `el` into `set` (§3.3).
fn read_items(
    el: &Element,
    parent: Option<usize>,
    parent_mode: JobGameMode,
    set: &mut ItemSet,
    job: &str,
    errors: &mut Vec<String>,
) {
    for child in el.children.iter().filter(|c| c.is("item")) {
        if child.attr("name").is_some() {
            errors.push(format!(
                "job \"{job}\": item line {}: use identifiers instead of names; the item and its children are skipped",
                child.line
            ));
            continue;
        }
        let identifier = child.attr("identifier").unwrap_or("").trim().to_owned();
        if identifier.is_empty() {
            errors.push(format!(
                "job \"{job}\": item line {} has no identifier",
                child.line
            ));
            // The children are read as root items.
            read_items(child, None, JobGameMode::Any, set, job, errors);
            continue;
        }
        let game_mode = match child.attr("gamemode") {
            None => parent_mode,
            Some(v) => JobGameMode::parse(v).unwrap_or_else(|| {
                errors.push(format!(
                    "job \"{job}\": item line {}: invalid gamemode {v:?}",
                    child.line
                ));
                parent_mode
            }),
        };
        let mut a = Attrs {
            el: child,
            errors,
            what: job,
        };
        let item = JobItem {
            identifier,
            identifier_team2: child
                .attr("identifierteam2")
                .unwrap_or("")
                .trim()
                .to_owned(),
            show_preview: a.bool("showpreview", true),
            game_mode,
            amount: a.int("amount", 1),
            equip: a.bool("equip", false),
            outfit: a.bool("outfit", false),
            infinite: a.bool("infinite", false),
            parent,
        };
        let index = set.items.len();
        set.items.push(item);
        read_items(child, Some(index), game_mode, set, job, errors);
    }
}

/// An item repair priority (`ItemRepairPriorities`, AI hook).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairPriority {
    /// `tag`.
    pub tag: String,
    /// `priority`.
    pub priority: f32,
}

/// One candidate job element of a file.
struct Candidate<'a> {
    element: &'a Element,
    package: usize,
    is_override: bool,
    identifier: String,
}

/// The job prefab collection.
#[derive(Debug, Clone, Default)]
pub struct JobPrefabs {
    /// Active job prefabs in load order.
    pub jobs: Vec<Arc<JobPrefab>>,
    /// Item repair priorities in load order (later files replace a tag).
    pub repair_priorities: Vec<RepairPriority>,
    /// Content errors: (package index, message).
    pub errors: Vec<(usize, String)>,
}

/// A `Jobs` content file.
#[derive(Debug, Clone, Copy)]
pub struct JobsFile<'a> {
    /// The root element.
    pub root: &'a Element,
    /// Package index (lower = higher priority).
    pub package: usize,
}

fn collect<'a>(
    el: &'a Element,
    package: usize,
    is_override: bool,
    out: &mut Vec<Candidate<'a>>,
    priorities: &mut Vec<RepairPriority>,
    clears: &mut bool,
    errors: &mut Vec<(usize, String)>,
) {
    for child in &el.children {
        if child.is("itemrepairpriorities") {
            for p in &child.children {
                let tag = p.attr("tag").unwrap_or("").trim().to_owned();
                let priority = p
                    .attr("priority")
                    .and_then(|v| values::parse_f32(v).ok())
                    .unwrap_or(-1.0);
                if priority < 0.0 {
                    errors.push((
                        package,
                        format!("item repair priority \"{tag}\": priority missing"),
                    ));
                }
                match priorities
                    .iter_mut()
                    .find(|r| r.tag.eq_ignore_ascii_case(&tag))
                {
                    Some(r) => r.priority = priority,
                    None => priorities.push(RepairPriority { tag, priority }),
                }
            }
        } else if child.is("override") {
            collect(child, package, true, out, priorities, clears, errors);
        } else if child.is("clear") {
            *clears = true;
        } else {
            let identifier = child.attr("identifier").unwrap_or("").trim().to_owned();
            if identifier.is_empty() {
                errors.push((
                    package,
                    format!(
                        "job prefab <{}> (line {}) has no identifier",
                        child.name, child.line
                    ),
                ));
                continue;
            }
            out.push(Candidate {
                element: child,
                package,
                is_override,
                identifier,
            });
        }
    }
}

impl JobPrefabs {
    /// Builds the collection from the `Jobs` files of the enabled packages
    /// in load order.
    pub fn build(files: &[JobsFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut candidates = Vec::new();
        let mut clear_floor: Option<usize> = None;
        for f in files {
            let mut clears = false;
            // A root that is itself a job (or `Override`) is walked as a
            // one-element file.
            let wrapper;
            let root = if f.root.is("override") || f.root.attr("identifier").is_some() {
                wrapper = Element {
                    name: "Jobs".to_owned(),
                    attributes: Vec::new(),
                    children: vec![f.root.clone()],
                    text: None,
                    tail: None,
                    line: f.root.line,
                };
                &wrapper
            } else {
                f.root
            };
            let mut found = Vec::new();
            collect(
                root,
                f.package,
                false,
                &mut found,
                &mut out.repair_priorities,
                &mut clears,
                &mut out.errors,
            );
            // `found` borrows `wrapper`; read the jobs now.
            for c in found {
                candidates.push((
                    c.identifier.clone(),
                    c.package,
                    c.is_override,
                    c.element.clone(),
                ));
            }
            if clears {
                clear_floor = Some(clear_floor.map_or(f.package, |x| x.max(f.package)));
            }
        }
        // Active candidate per identifier (content-packages.md §5.2).
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, (String, usize, bool, Element)> = HashMap::default();
        let mut bases: abyssal_core::collections::HashSet<String> =
            abyssal_core::collections::HashSet::default();
        for c in candidates {
            if clear_floor.is_some_and(|floor| c.1 < floor) {
                continue;
            }
            let key = c.0.to_lowercase();
            if !c.2 && !bases.insert(key.clone()) {
                out.errors.push((
                    c.1,
                    format!(
                        "a job with the identifier \"{}\" already exists; try overriding",
                        c.0
                    ),
                ));
                continue;
            }
            match chosen.get(&key) {
                None => {
                    order.push(key.clone());
                    chosen.insert(key, c);
                }
                Some(existing) => {
                    if c.2 && (!existing.2 || c.1 < existing.1) {
                        chosen.insert(key, c);
                    }
                }
            }
        }
        let active: Vec<_> = order
            .into_iter()
            .filter_map(|k| chosen.remove(&k))
            .collect();
        let ids = assign_numeric_ids(active.iter().map(|c| c.0.as_str()));
        for ((_, package, is_override, el), numeric) in active.into_iter().zip(ids) {
            let mut errors = Vec::new();
            if let Some(mut job) = JobPrefab::read(&el, package, is_override, &mut errors) {
                job.numeric_id = numeric;
                out.jobs.push(Arc::new(job));
            }
            out.errors.extend(errors.into_iter().map(|e| (package, e)));
        }
        out
    }

    /// The job with this identifier (ignoring case).
    pub fn get(&self, identifier: &str) -> Option<&Arc<JobPrefab>> {
        self.jobs
            .iter()
            .find(|j| j.identifier.eq_ignore_ascii_case(identifier))
    }

    /// Jobs sorted by numeric id (random picks, `random.md` §3.4).
    pub fn by_numeric_id(&self) -> Vec<&Arc<JobPrefab>> {
        let mut v: Vec<_> = self.jobs.iter().collect();
        v.sort_by_key(|j| j.numeric_id);
        v
    }

    /// A random non-hidden job and a variant on `rng` (§3.6): one draw for
    /// the job, one for the variant (also without item sets). `None`
    /// without visible jobs (no draw).
    pub fn random_job(&self, rng: &mut impl GameRng) -> Option<(Arc<JobPrefab>, i32)> {
        let visible: Vec<_> = self
            .by_numeric_id()
            .into_iter()
            .filter(|j| !j.hidden)
            .collect();
        if visible.is_empty() {
            return None;
        }
        let i = range_i32(rng, 0, visible.len() as i32).clamp(0, visible.len() as i32 - 1);
        let job = visible[i as usize].clone();
        let variant = range_i32(rng, 0, job.variant_count() as i32);
        Some((job, variant))
    }

    /// The test-mode crew (§10.1): jobs sorted by identifier (ignoring
    /// case, stable), each `initialcount` times, with a variant drawn on
    /// `rng` per member.
    pub fn test_mode_crew(&self, rng: &mut impl GameRng) -> Vec<(Arc<JobPrefab>, i32)> {
        let mut jobs: Vec<&Arc<JobPrefab>> = self.jobs.iter().collect();
        jobs.sort_by_key(|j| j.identifier.to_lowercase());
        let mut out = Vec::new();
        for job in jobs {
            for _ in 0..job.initial_count.max(0) {
                let variant = range_i32(rng, 0, job.variant_count() as i32);
                out.push((job.clone(), variant));
            }
        }
        out
    }
}
