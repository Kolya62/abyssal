// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Disembark perks: what the teams of a multiplayer lobby can choose for the start of a round.
//!
//! Rules: `docs/specs/campaign-ui/06-disembark-perks.md` §2, `docs/specs/net-pvp.md` §5.

use std::sync::Arc;

use abyssal_xml::{Element, values};

use crate::prefab_files::{PrefabSource, Shape, active};
use crate::prefabs::recipes::identifier_hash;

/// One thing a perk does.
#[derive(Debug, Clone, PartialEq)]
pub enum PerkEffect {
    /// Everybody of the crew can choose this many more talents.
    TalentPoints(i32),
    /// Items lie where the crew begins.
    Items(PerkItems),
    /// The first item of the submarine of one kind becomes one of another.
    Swap {
        /// The kind that is there.
        target: String,
        /// The kind that takes its place.
        replacement: String,
    },
    /// The submarine has this module.
    Upgrade {
        /// The module.
        module: String,
        /// The category it is bought in.
        category: String,
        /// Its level.
        level: i32,
    },
}

/// The items a perk brings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerkItems {
    /// The kind; empty: any with the tag.
    pub identifier: String,
    /// The tag.
    pub tag: String,
    /// At least this many.
    pub min_amount: i32,
    /// This many for everybody of the crew.
    pub per_player: f32,
    /// Containers with this tag or identifier are filled first.
    pub priority_container: String,
}

impl PerkItems {
    /// How many there are for a crew of this size.
    #[must_use]
    pub fn amount(&self, crew: usize) -> i32 {
        ((self.per_player * crew as f32).ceil() as i32).max(self.min_amount)
    }
}

/// A perk.
#[derive(Debug, Clone, PartialEq)]
pub struct Perk {
    /// Its identifier.
    pub identifier: String,
    /// Its number in messages.
    pub numeric_id: u32,
    /// The points it costs.
    pub cost: i32,
    /// What it is listed under.
    pub category: String,
    /// Its place among those of the same category and cost.
    pub sort_key: i32,
    /// The perk that has to be chosen first.
    pub prerequisite: Option<String>,
    /// The perks that cannot be chosen with it.
    pub exclusive: Vec<String>,
    /// What it does, in this order.
    pub effects: Vec<PerkEffect>,
}

impl Perk {
    fn read(el: &Element, identifier: String, errors: &mut Vec<String>) -> Self {
        let mut effects = Vec::new();
        for child in &el.children {
            let mut whole = |name: &str| {
                let value = child.attr(name)?;
                let read = values::parse_i32(value);
                let mut bad = |e| errors.push(format!("perk \"{identifier}\": {name}: {e}"));
                read.map_err(|e| bad(e.to_string())).ok()
            };
            let text = |name: &str| child.attr(name).unwrap_or("").trim().to_owned();
            if child.is("givetalentpointperk") {
                effects.push(PerkEffect::TalentPoints(whole("amount").unwrap_or(0)));
            } else if child.is("spawnitemperk") {
                let min_amount = whole("minamount").unwrap_or(0);
                let per_player = child.attr("perplayer").map_or(Ok(0.0), values::parse_f32);
                effects.push(PerkEffect::Items(PerkItems {
                    identifier: text("identifier"),
                    tag: text("tag"),
                    min_amount,
                    per_player: per_player.unwrap_or_else(|e| {
                        errors.push(format!("perk \"{identifier}\": perplayer: {e}"));
                        0.0
                    }),
                    priority_container: text("prioritycontainertag"),
                }));
            } else if child.is("subitemswapperk") {
                effects.push(PerkEffect::Swap {
                    target: text("targetitem"),
                    replacement: text("replacementitem"),
                });
            } else if child.is("upgradesubmarineperk") {
                effects.push(PerkEffect::Upgrade {
                    module: text("upgradeidentifier"),
                    category: text("categoryidentifier"),
                    level: whole("level").unwrap_or(0),
                });
            } else {
                errors.push(format!(
                    "perk \"{identifier}\": nobody knows what <{}> does",
                    child.name
                ));
            }
        }
        let mut whole = |name: &str| {
            let read = el.attr(name).map_or(Ok(0), values::parse_i32);
            read.unwrap_or_else(|e| {
                errors.push(format!("perk \"{identifier}\": {name}: {e}"));
                0
            })
        };
        let (cost, sort_key) = (whole("cost"), whole("sortkey"));
        let given = |name: &str| {
            let value = el.attr(name).map(str::trim);
            value.filter(|v| !v.is_empty()).map(str::to_owned)
        };
        let exclusive = el.attr("mutuallyexclusiveperks").unwrap_or("");
        Self {
            numeric_id: identifier_hash(&identifier),
            cost,
            category: given("sortcategory").unwrap_or_else(|| identifier.clone()),
            sort_key,
            prerequisite: given("prerequisite"),
            exclusive: values::identifier_list(exclusive)
                .map(str::to_owned)
                .collect(),
            effects,
            identifier,
        }
    }
}

/// The perks of the enabled packages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Perks {
    /// The perks.
    pub all: Vec<Arc<Perk>>,
    /// What is wrong with the files (the package's place, the problem).
    pub errors: Vec<(usize, String)>,
}

impl Perks {
    /// Reads the files.
    #[must_use]
    pub fn build(files: &[PrefabSource<'_>]) -> Self {
        let shape = Shape {
            plural: &["disembarkperks"],
            prefab: "disembarkperk",
            id_attr: "identifier",
        };
        let mut out = Self::default();
        for c in active(files, shape, &mut out.errors) {
            let mut errors = Vec::new();
            let perk = Perk::read(c.element, c.identifier, &mut errors);
            let place = c.priority;
            out.errors.extend(errors.into_iter().map(|e| (place, e)));
            out.all.push(Arc::new(perk));
        }
        out
    }

    /// The perks with these numbers, in the order of the numbers' list.
    #[must_use]
    pub fn of_numbers(&self, numbers: &[u32]) -> Vec<Arc<Perk>> {
        { numbers.iter() }
            .filter_map(|n| self.all.iter().find(|p| p.numeric_id == *n))
            .cloned()
            .collect()
    }
}

/// Reads the perks out of the load reports.
#[must_use]
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> Perks {
    let perks = Perks::build(&crate::prefab_files::sources(reports, "disembarkperk"));
    for (_, e) in &perks.errors {
        tracing::error!("disembark perks: {e}");
    }
    perks
}

#[cfg(test)]
mod tests {
    use abyssal_xml::Document;

    use super::*;

    #[test]
    fn perks_are_read_with_everything_they_do() {
        let doc = Document::parse(
            r#"<DisembarkPerks>
              <DisembarkPerk identifier="Kit" cost="2" sortcategory="Tools" sortkey="3"
                  prerequisite="base" mutuallyexclusiveperks="a, b">
                <SpawnItemPerk identifier="wrench" MinAmount="2" perplayer="0.5"
                    PriorityContainerTag="toolbox"/>
                <GiveTalentPointPerk amount="3"/>
                <SubItemSwapPerk targetitem="slot" replacementitem="gun"/>
                <UpgradeSubmarinePerk upgradeidentifier="wallhealth" categoryidentifier="walls"
                    level="4"/>
                <Nonsense/>
              </DisembarkPerk>
              <DisembarkPerk identifier="base"/>
            </DisembarkPerks>"#,
        )
        .expect("the document is well formed");
        let perks = Perks::build(&[PrefabSource {
            root: &doc.root,
            priority: 0,
        }]);
        assert_eq!(perks.errors.len(), 1, "{:?}", perks.errors);
        let kit = perks.all.iter().find(|p| p.identifier == "Kit").unwrap();
        assert_eq!((kit.cost, kit.sort_key, &*kit.category), (2, 3, "Tools"));
        assert_eq!(kit.prerequisite.as_deref(), Some("base"));
        assert_eq!(kit.exclusive, ["a", "b"]);
        assert_eq!(kit.effects.len(), 4);
        let PerkEffect::Items(items) = &kit.effects[0] else {
            panic!("{:?}", kit.effects[0]);
        };
        assert_eq!([1, 4, 5, 9].map(|n| items.amount(n)), [2, 2, 3, 5]);
        let base = perks.all.iter().find(|p| p.identifier == "base").unwrap();
        assert_eq!(base.category, "base");
        assert_eq!(perks.of_numbers(&[base.numeric_id, 1]).len(), 1);
    }
}
