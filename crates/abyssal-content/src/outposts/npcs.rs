// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! NPC sets and human prefabs (`NPCSets` content), and the NPC collections
//! of outpost parameters with their per-append unstable priority sort.
//!
//! Rules: `docs/specs/outpost-generation.md` §2.4, §2.4.1.

use std::sync::Arc;

use abyssal_core::dotnet_sort::introsort_by;
use abyssal_xml::{Element, values};

use super::modules::id_eq;

/// The idle behaviour of an NPC (`behavior`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NpcBehavior {
    /// `Passive`.
    #[default]
    Passive,
    /// `StayInHull`.
    StayInHull,
    /// `Patrol`.
    Patrol,
}

/// An `item` element of an item set (recursive).
#[derive(Debug, Clone, PartialEq)]
pub struct NpcItem {
    /// `identifier`.
    pub identifier: String,
    /// `amount` (default 1).
    pub amount: i32,
    /// `equip`.
    pub equip: bool,
    /// `infinite`.
    pub infinite: bool,
    /// `tags` (ID cards).
    pub tags: Vec<String>,
    /// Child items.
    pub children: Vec<NpcItem>,
}

/// An `itemset` of a human prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSet {
    /// `commonness`.
    pub commonness: f32,
    /// The items.
    pub items: Vec<NpcItem>,
}

/// A human prefab: one NPC entry (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct HumanPrefab {
    /// `identifier`.
    pub identifier: String,
    /// The NPC set it came from (empty for inline entries).
    pub npc_set: String,
    /// `job` (`any` = a random job).
    pub job: String,
    /// `commonness`.
    pub commonness: f32,
    /// `healthmultiplier`.
    pub health_multiplier: f32,
    /// `healthmultiplierinmultiplayer`.
    pub health_multiplier_in_multiplayer: f32,
    /// `aimspeed`.
    pub aim_speed: f32,
    /// `aimaccuracy`.
    pub aim_accuracy: f32,
    /// `skillmultiplier`.
    pub skill_multiplier: f32,
    /// `experiencepoints`.
    pub experience_points: i32,
    /// `basesalary`.
    pub base_salary: i32,
    /// `salarymultiplier`.
    pub salary_multiplier: f32,
    /// `tags` (split at commas, not trimmed).
    pub tags: Vec<String>,
    /// `moduleflags`.
    pub module_flags: Vec<String>,
    /// `spawnpointtags`.
    pub spawn_point_tags: Vec<String>,
    /// `requirespawnpointtag`.
    pub require_spawn_point_tag: bool,
    /// `campaigninteractiontype` as written (`None` default).
    pub campaign_interaction_type: String,
    /// `storeidentifier` entries (`;`-separated, trimmed); default the NPC
    /// identifier (§18.6).
    pub store_identifiers: Vec<String>,
    /// `behavior`.
    pub behavior: NpcBehavior,
    /// `hearing`.
    pub hearing: f32,
    /// `reportrange`.
    pub report_range: f32,
    /// `findweaponsrange`.
    pub find_weapons_range: f32,
    /// `preferredoutpostmoduletypes`.
    pub preferred_outpost_module_types: Vec<String>,
    /// `faction`.
    pub faction: String,
    /// `group`.
    pub group: String,
    /// `allowdraggingindefinitely`.
    pub allow_dragging_indefinitely: bool,
    /// `itemset` children.
    pub item_sets: Vec<ItemSet>,
    /// `character` children (custom infos).
    pub characters: Vec<(f32, Element)>,
}

fn f(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

fn i(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

fn b(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

fn comma_untrimmed(el: &Element, name: &str) -> Vec<String> {
    el.attr(name)
        .map(|v| {
            v.split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads an `item` entry with its child items.
pub fn parse_item(el: &Element) -> NpcItem {
    NpcItem {
        identifier: el.attr("identifier").unwrap_or("").trim().to_owned(),
        amount: i(el, "amount", 1),
        equip: b(el, "equip", false),
        infinite: b(el, "infinite", false),
        tags: comma_untrimmed(el, "tags"),
        children: el.children_named("item").map(parse_item).collect(),
    }
}

impl HumanPrefab {
    /// Reads an NPC entry; `npc_set` is the owning set's identifier.
    pub fn parse(el: &Element, npc_set: &str) -> Self {
        let identifier = el.attr("identifier").unwrap_or("").trim().to_owned();
        let behavior = match el
            .attr("behavior")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "stayinhull" => NpcBehavior::StayInHull,
            "patrol" => NpcBehavior::Patrol,
            _ => NpcBehavior::Passive,
        };
        let store_identifiers: Vec<String> = el
            .attr("storeidentifier")
            .map(|v| {
                v.split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec![identifier.clone()]);
        Self {
            npc_set: npc_set.to_owned(),
            job: el
                .attr("job")
                .map(str::trim)
                .filter(|j| !j.is_empty())
                .unwrap_or("any")
                .to_owned(),
            commonness: f(el, "commonness", 1.0),
            health_multiplier: f(el, "healthmultiplier", 1.0),
            health_multiplier_in_multiplayer: f(el, "healthmultiplierinmultiplayer", 1.0),
            aim_speed: f(el, "aimspeed", 1.0),
            aim_accuracy: f(el, "aimaccuracy", 1.0),
            skill_multiplier: f(el, "skillmultiplier", 1.0),
            experience_points: i(el, "experiencepoints", 0),
            base_salary: i(el, "basesalary", 0),
            salary_multiplier: f(el, "salarymultiplier", 1.0),
            tags: comma_untrimmed(el, "tags"),
            module_flags: comma_untrimmed(el, "moduleflags"),
            spawn_point_tags: comma_untrimmed(el, "spawnpointtags"),
            require_spawn_point_tag: b(el, "requirespawnpointtag", false),
            campaign_interaction_type: el
                .attr("campaigninteractiontype")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("None")
                .to_owned(),
            store_identifiers,
            behavior,
            hearing: f(el, "hearing", 1.0),
            report_range: f(el, "reportrange", f32::INFINITY),
            find_weapons_range: f(el, "findweaponsrange", f32::INFINITY),
            preferred_outpost_module_types: el
                .attr("preferredoutpostmoduletypes")
                .map(|v| values::identifier_list(v).map(str::to_owned).collect())
                .unwrap_or_default(),
            faction: el.attr("faction").unwrap_or("").trim().to_owned(),
            group: el.attr("group").unwrap_or("").trim().to_owned(),
            allow_dragging_indefinitely: b(el, "allowdraggingindefinitely", false),
            item_sets: el
                .children_named("itemset")
                .map(|s| ItemSet {
                    commonness: f(s, "commonness", 1.0),
                    items: s.children_named("item").map(parse_item).collect(),
                })
                .collect(),
            characters: el
                .children_named("character")
                .map(|c| (f(c, "commonness", 1.0), c.clone()))
                .collect(),
            identifier,
        }
    }

    /// True if the prefab has a campaign interaction (not `None`).
    pub fn has_interaction(&self) -> bool {
        !self.campaign_interaction_type.eq_ignore_ascii_case("none")
    }
}

/// One NPC set.
#[derive(Debug, Clone, PartialEq)]
pub struct NpcSet {
    /// `identifier`.
    pub identifier: String,
    /// Entries in file order.
    pub npcs: Vec<Arc<HumanPrefab>>,
}

/// Every NPC set in collection (load) order.
#[derive(Debug, Clone, Default)]
pub struct NpcSets {
    /// The sets.
    pub sets: Vec<NpcSet>,
}

impl NpcSets {
    /// Adds the sets of one `NPCSets` file root.
    pub fn add_file(&mut self, root: &Element) {
        let mut walk = |el: &Element| {
            for set in el.children_named("npcset") {
                let id = set.attr("identifier").unwrap_or("").trim().to_owned();
                let npcs = set
                    .children_named("npc")
                    .map(|n| Arc::new(HumanPrefab::parse(n, &id)))
                    .collect();
                self.sets.push(NpcSet {
                    identifier: id,
                    npcs,
                });
            }
        };
        walk(root);
        for o in root.children_named("override") {
            walk(o);
        }
    }

    /// Lookup by (set, NPC id): the first NPC with that identifier among
    /// all sets with that identifier, in collection order (§2.4).
    pub fn find(&self, set: &str, npc: &str) -> Option<&Arc<HumanPrefab>> {
        self.sets
            .iter()
            .filter(|s| id_eq(&s.identifier, set))
            .find_map(|s| s.npcs.iter().find(|n| id_eq(&n.identifier, npc)))
    }
}

/// Which of the location's factions an NPC entry needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FactionType {
    /// Primary or secondary.
    #[default]
    Either,
    /// The primary faction.
    Primary,
    /// The secondary faction.
    Secondary,
}

/// What an NPC collection entry refers to.
#[derive(Debug, Clone, PartialEq)]
pub enum NpcRef {
    /// `from` + `identifier`: an NPC of a set.
    Set {
        /// NPC set identifier.
        set: String,
        /// NPC identifier.
        npc: String,
    },
    /// An inline human prefab.
    Inline(Arc<HumanPrefab>),
}

/// One entry of an NPC collection (§2.1 `npcs`).
#[derive(Debug, Clone, PartialEq)]
pub struct NpcEntry {
    /// The NPC.
    pub npc: NpcRef,
    /// `faction` (empty = any).
    pub faction: String,
    /// `factiontype`.
    pub faction_type: FactionType,
    /// `spawnpriority`.
    pub spawn_priority: i32,
    /// Position in the `npcs` element (for tests and dumps).
    pub file_index: usize,
}

impl NpcEntry {
    /// Reads one child of an `npcs` element.
    pub fn parse(el: &Element, file_index: usize) -> Self {
        let npc = match el.attr("from") {
            Some(set) => NpcRef::Set {
                set: set.trim().to_owned(),
                npc: el.attr("identifier").unwrap_or("").trim().to_owned(),
            },
            None => NpcRef::Inline(Arc::new(HumanPrefab::parse(el, ""))),
        };
        let faction_type = match el
            .attr("factiontype")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "primary" => FactionType::Primary,
            "secondary" => FactionType::Secondary,
            _ => FactionType::Either,
        };
        Self {
            npc,
            faction: el.attr("faction").unwrap_or("").trim().to_owned(),
            faction_type,
            spawn_priority: i(el, "spawnpriority", 0),
            file_index,
        }
    }

    /// The human prefab of the entry; `None` when a set reference does not
    /// resolve (the caller reports it).
    pub fn resolve(&self, sets: &NpcSets) -> Option<Arc<HumanPrefab>> {
        match &self.npc {
            NpcRef::Inline(p) => Some(Arc::clone(p)),
            NpcRef::Set { set, npc } => sets.find(set, npc).cloned(),
        }
    }
}

/// Builds an NPC collection from an `npcs` element: entries appended in
/// file order, the list re-sorted after every append by spawn priority,
/// highest first, with the .NET introsort (§2.4.1).
pub fn read_collection(el: &Element) -> Vec<NpcEntry> {
    let mut out: Vec<NpcEntry> = Vec::new();
    for (k, child) in el.children.iter().enumerate() {
        out.push(NpcEntry::parse(child, k));
        introsort_by(&mut out, |a, b| {
            (i64::from(b.spawn_priority) - i64::from(a.spawn_priority)).signum() as i32
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn sets_lookup_and_collection_order() {
        let doc = Document::parse(
            r#"<npcsets>
              <npcset identifier="s"><npc identifier="a" job="mechanic" spawnpointtags="x,y" storeidentifier="m1; m2"/></npcset>
              <npcset identifier="s"><npc identifier="a" job="captain"/><npc identifier="b"/></npcset>
            </npcsets>"#,
        )
        .unwrap();
        let mut sets = NpcSets::default();
        sets.add_file(&doc.root);
        assert_eq!(sets.find("S", "a").unwrap().job, "mechanic");
        assert_eq!(sets.find("s", "b").unwrap().job, "any");
        assert_eq!(
            sets.find("s", "a").unwrap().store_identifiers,
            vec!["m1", "m2"]
        );
        assert!(sets.find("t", "a").is_none());
        let npcs = Document::parse(
            r#"<npcs><npc from="s" identifier="a"/><npc from="s" identifier="b"/><npc identifier="c" spawnpriority="10" factiontype="Primary"/></npcs>"#,
        )
        .unwrap();
        let c = read_collection(&npcs.root);
        let order: Vec<usize> = c.iter().map(|e| e.file_index).collect();
        assert_eq!(order, vec![2, 1, 0]);
        assert_eq!(c[0].faction_type, FactionType::Primary);
    }
}
