// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Technologies, their trees and how far a campaign's research is.
//! Rules: `docs/specs/home-harbor/01-data-and-saves.md` §4, §5, §7.

use abyssal_core::collections::HashSet;
use abyssal_xml::Element;

use super::{HomeHarbor, TextOrKey, list, text};
use crate::prefab_files::Candidate;
use crate::prefabs::attrs::{bool_or, color_or, i32_or, vec2_or};
use crate::status_effects::conditional::LogicOp;

/// Technologies that must be finished first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prerequisite {
    /// All of them, or one.
    pub op: LogicOp,
    /// Technologies.
    pub technologies: Vec<String>,
}

impl Prerequisite {
    /// Whether it holds when `finished` tells what is finished.
    pub fn holds(&self, finished: impl Fn(&str) -> bool) -> bool {
        let mut each = self.technologies.iter().map(|t| finished(t));
        match self.op {
            LogicOp::And => each.all(|x| x),
            LogicOp::Or => each.any(|x| x),
        }
    }
}

/// A technology.
#[derive(Debug, Clone, PartialEq)]
pub struct Technology {
    /// `identifier`.
    pub identifier: String,
    /// Used when the text `TechnologyName.<identifier>` is missing.
    pub name: String,
    /// Likewise for `TechnologyDescription.<identifier>`.
    pub description: String,
    /// Research points it takes.
    pub cost: i32,
    /// Finished from the start.
    pub from_start: bool,
    /// `tier`.
    pub tier: String,
    /// `category`.
    pub category: String,
    /// Campaign metadata that must be true; empty: none.
    pub metadata: String,
    /// What the window calls that, and its tooltip.
    pub metadata_texts: [TextOrKey; 2],
    /// Shown as unknown until then.
    pub hidden_until_metadata: bool,
    /// All must hold.
    pub prerequisites: Vec<Prerequisite>,
    /// `Unlock` elements: lines of text, built like talent descriptions.
    pub unlock_texts: Vec<Element>,
}

impl Technology {
    pub(super) fn read(c: &Candidate<'_>, errors: &mut Vec<(usize, String)>) -> Self {
        let el = c.element;
        let children = |name: &'static str| el.children.iter().filter(move |e| e.is(name));
        let out = Self {
            identifier: c.identifier.clone(),
            name: text(el, "name"),
            description: text(el, "description"),
            cost: i32_or(el, "cost", 1),
            from_start: bool_or(el, "unlockedbydefault", false),
            tier: text(el, "tier"),
            category: text(el, "category"),
            metadata: text(el, "metadatarequirement"),
            metadata_texts: ["metadatarequirementname", "metadatarequirementtooltip"]
                .map(|a| text(el, a)),
            hidden_until_metadata: bool_or(el, "hiddenuntilmetadatarequirementmet", false),
            prerequisites: children("prerequisite")
                .map(|e| Prerequisite {
                    op: if text(e, "comparison").eq_ignore_ascii_case("or") {
                        LogicOp::Or
                    } else {
                        LogicOp::And
                    },
                    technologies: list(e, "identifiers"),
                })
                .collect(),
            unlock_texts: children("unlock").cloned().collect(),
        };
        for (what, value) in [("tier", &out.tier), ("category", &out.category)] {
            if value.is_empty() {
                let e = format!("technology \"{}\" has no {what}", out.identifier);
                errors.push((c.priority, e));
            }
        }
        if out.hidden_until_metadata && out.metadata.is_empty() {
            tracing::warn!(
                "technology \"{}\" is hidden until its metadata requirement is met, but has none",
                out.identifier
            );
        }
        out
    }
}

/// A row, a column or a line of a [`TechnologyTree`] with its colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Tier {
    /// `identifier`.
    pub identifier: String,
    /// `color`.
    pub color: [u8; 4],
    /// What says how to unlock it.
    pub unlock_text: TextOrKey,
    /// The technologies of each row.
    pub rows: Vec<Vec<String>>,
}

/// A category of technologies.
#[derive(Debug, Clone, PartialEq)]
pub struct Category {
    /// `identifier`.
    pub identifier: String,
    /// `color`.
    pub color: [u8; 4],
    /// `Portrait`, a sprite.
    pub portrait: Option<Element>,
}

/// How the line from one technology to another is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct FineTune {
    /// `from->to`.
    pub line: String,
    /// Moved by this (scaled pixels).
    pub offset: [f32; 2],
    /// Of equally short ways the right one.
    pub prefer_right: bool,
}

/// How the window arranges technologies.
#[derive(Debug, Clone, PartialEq)]
pub struct TechnologyTree {
    /// `identifier`.
    pub identifier: String,
    /// Categories in file order.
    pub categories: Vec<Category>,
    /// Tiers in file order.
    pub tiers: Vec<Tier>,
    /// Technologies in one box with one line.
    pub groups: Vec<Vec<String>>,
    /// Lines drawn differently.
    pub lines: Vec<FineTune>,
}

impl TechnologyTree {
    pub(super) fn read(c: &Candidate<'_>, errors: &mut Vec<(usize, String)>) -> Self {
        let mut out = Self {
            identifier: c.identifier.clone(),
            categories: Vec::new(),
            tiers: Vec::new(),
            groups: Vec::new(),
            lines: Vec::new(),
        };
        for el in &c.element.children {
            if el.is("group") {
                out.groups.push(list(el, "prefabs"));
                continue;
            }
            let identifier = text(el, "identifier");
            if identifier.is_empty() {
                let e = format!("technology tree: <{}> without an identifier", el.name);
                errors.push((c.priority, e));
                continue;
            }
            let color = color_or(el, "color", [255; 4]);
            if el.is("category") {
                out.categories.push(Category {
                    identifier,
                    color,
                    portrait: el.child("portrait").cloned(),
                });
            } else if el.is("tier") {
                let rows = el.children.iter().filter(|e| e.is("row"));
                out.tiers.push(Tier {
                    identifier,
                    color,
                    unlock_text: text(el, "unlocktext"),
                    rows: rows.map(|e| list(e, "prefabs")).collect(),
                });
            } else if el.is("finetune") {
                out.lines.push(FineTune {
                    line: identifier,
                    offset: vec2_or(el, "offset", [0.0; 2]),
                    prefer_right: bool_or(el, "preferright", false),
                });
            } else {
                let e = format!("technology tree: unknown element <{}>", el.name);
                errors.push((c.priority, e));
            }
        }
        out
    }

    /// Whether the tree shows a technology.
    pub fn shows(&self, t: &Technology) -> bool {
        self.categories
            .iter()
            .any(|c| c.identifier.eq_ignore_ascii_case(&t.category))
            && self
                .tiers
                .iter()
                .flat_map(|t| t.rows.iter().flatten())
                .any(|id| id.eq_ignore_ascii_case(&t.identifier))
    }
}

/// The recipes a technology unlocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeUnlock {
    /// `overrideidentifier`.
    pub identifier: String,
    /// The technology.
    pub technology: String,
    /// Items that can be made then.
    pub items: Vec<String>,
}

/// A technology begun or finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Research {
    /// The technology.
    pub technology: String,
    /// Points so far.
    pub progress: i32,
    /// Points it takes.
    pub cost: i32,
}

impl Research {
    /// All points are there.
    pub fn is_finished(&self) -> bool {
        self.progress >= self.cost
    }
}

/// What the rest of the game knows of a campaign when research asks.
pub trait ResearchFacts {
    /// A station that opens this tier works somewhere.
    fn tier_unlocked(&self, tier: &str) -> bool;
    /// A campaign metadata value is true.
    fn metadata(&self, key: &str) -> bool;
}

/// How far a campaign's research is. What unlocks or locks recipes returns
/// their items: the caller tells the campaign.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResearchState {
    /// In the order they were begun.
    pub list: Vec<Research>,
    /// The technology points go to.
    pub active: Option<String>,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl ResearchState {
    /// A new campaign's, and the recipes known from the start.
    pub fn new(data: &HomeHarbor) -> (Self, Vec<String>) {
        let mut out = Self::default();
        let recipes = out.unlock_first(data);
        (out, recipes)
    }

    fn unlock_first(&mut self, data: &HomeHarbor) -> Vec<String> {
        let first = data.technologies.iter().filter(|t| t.from_start);
        first.flat_map(|t| self.unlock(data, t)).collect()
    }

    /// Reads the saved element, and returns the recipes unlocked by
    /// technologies that have since become known from the start.
    pub fn load(data: &HomeHarbor, el: &Element, errors: &mut Vec<String>) -> (Self, Vec<String>) {
        let mut out = Self::default();
        for e in el.children.iter().filter(|e| e.is("research")) {
            let id = text(e, "prefab");
            let Some(t) = data.technology(&id) else {
                errors.push(format!("saved research: no technology \"{id}\""));
                continue;
            };
            // A changed cost takes nothing away.
            let progress = if bool_or(e, "isfinished", false) {
                t.cost
            } else {
                i32_or(e, "progress", 0).clamp(0, t.cost.max(0))
            };
            out.list.push(Research {
                technology: t.identifier.clone(),
                progress,
                cost: t.cost,
            });
        }
        let recipes = out.unlock_first(data);
        let active = text(el, "activeresearch");
        out.active = out
            .list
            .iter()
            .find(|r| same(&r.technology, &active))
            .map(|r| r.technology.clone());
        (out, recipes)
    }

    /// The element for the save.
    pub fn save(&self) -> Element {
        let element = |name: &str, attributes: Vec<(&str, String)>| Element {
            name: name.to_owned(),
            attributes: attributes
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect(),
            ..Element::default()
        };
        let active = self.active.iter().map(|a| ("activeresearch", a.clone()));
        let mut out = element("ResearchManager", active.collect());
        out.children = self
            .list
            .iter()
            .map(|r| {
                element(
                    "Research",
                    vec![
                        ("prefab", r.technology.clone()),
                        ("progress", r.progress.to_string()),
                        ("isfinished", r.is_finished().to_string()),
                    ],
                )
            })
            .collect();
        out
    }

    /// Whether a technology is finished.
    pub fn is_finished(&self, technology: &str) -> bool {
        self.list
            .iter()
            .any(|r| same(&r.technology, technology) && r.is_finished())
    }

    /// Whether a technology was ever chosen or finished.
    pub fn has_begun(&self, technology: &str) -> bool {
        self.list.iter().any(|r| same(&r.technology, technology))
    }

    /// Finishes a technology at once; returns the recipes it unlocks.
    pub fn unlock(&mut self, data: &HomeHarbor, t: &Technology) -> Vec<String> {
        if self.is_finished(&t.identifier) {
            return Vec::new();
        }
        self.list.push(Research {
            technology: t.identifier.clone(),
            progress: t.cost,
            cost: t.cost,
        });
        recipes_of(data, &t.identifier)
    }

    /// Whether a technology may be researched now.
    pub fn is_open(&self, t: &Technology, facts: &dyn ResearchFacts) -> bool {
        facts.tier_unlocked(&t.tier)
            && (t.metadata.is_empty() || facts.metadata(&t.metadata))
            && t.prerequisites
                .iter()
                .all(|p| p.holds(|id| self.is_finished(id)))
    }

    /// Points go to this technology from now on.
    pub fn select(&mut self, t: &Technology) {
        if !self.list.iter().any(|r| same(&r.technology, &t.identifier)) {
            self.list.push(Research {
                technology: t.identifier.clone(),
                progress: 0,
                cost: t.cost,
            });
        }
        self.active = Some(t.identifier.clone());
    }

    /// Adds points to the active technology and returns the recipes it
    /// unlocks when that finishes it. Points beyond its cost, and all of
    /// them when nothing (or nothing that is still open) is active, are lost.
    pub fn add_points(
        &mut self,
        data: &HomeHarbor,
        points: i32,
        facts: &dyn ResearchFacts,
    ) -> Vec<String> {
        let Some(id) = self.active.clone() else {
            return Vec::new();
        };
        let open = data.technology(&id).is_some_and(|t| self.is_open(t, facts));
        let research = self.list.iter_mut().find(|r| same(&r.technology, &id));
        let Some(r) = research.filter(|_| open) else {
            self.active = None;
            return Vec::new();
        };
        let before = r.is_finished();
        r.progress = (r.progress + points.min(r.cost - r.progress)).clamp(0, r.cost.max(0));
        if !r.is_finished() {
            return Vec::new();
        }
        self.active = None;
        if before {
            return Vec::new();
        }
        recipes_of(data, &id)
    }

    /// Forgets the technologies that need campaign metadata, and those that
    /// no longer hold without them; returns the recipes that are lost.
    pub fn reset_metadata(&mut self, data: &HomeHarbor) -> Vec<String> {
        let mut forgotten: Vec<String> = Vec::new();
        let mut lost = Vec::new();
        loop {
            let mut changed = false;
            for id in self
                .list
                .iter()
                .map(|r| r.technology.clone())
                .collect::<Vec<_>>()
            {
                let Some(t) = data.technology(&id) else {
                    continue;
                };
                let depends = t.prerequisites.iter().any(|p| {
                    let named = |x: &String| forgotten.iter().any(|f| same(f, x));
                    p.technologies.iter().any(named) && !p.holds(|x| self.is_finished(x))
                });
                if t.metadata.is_empty() && !depends {
                    continue;
                }
                let finished = self.is_finished(&id);
                self.list.retain(|r| r.technology != id);
                if self.active.as_ref() == Some(&id) {
                    self.active = None;
                }
                if finished {
                    lost.extend(recipes_of(data, &id).into_iter().filter(|item| {
                        !data.recipes.iter().any(|r| {
                            !same(&r.technology, &id)
                                && r.items.iter().any(|x| same(x, item))
                                && self.is_finished(&r.technology)
                        })
                    }));
                }
                forgotten.push(id);
                changed = true;
            }
            if !changed {
                return lost;
            }
        }
    }
}

/// The items whose recipes a technology unlocks.
fn recipes_of(data: &HomeHarbor, technology: &str) -> Vec<String> {
    data.recipes
        .iter()
        .filter(|r| same(&r.technology, technology))
        .flat_map(|r| r.items.iter().cloned())
        .collect()
}

/// Whether the window keeps a technology secret: its own metadata is not
/// there yet, or a technology it builds on is secret.
pub fn is_secret(data: &HomeHarbor, t: &Technology, facts: &dyn ResearchFacts) -> bool {
    fn look(
        data: &HomeHarbor,
        t: &Technology,
        facts: &dyn ResearchFacts,
        seen: &mut HashSet<String>,
    ) -> bool {
        // Prerequisites may go round in a circle.
        if !seen.insert(t.identifier.to_lowercase()) {
            return false;
        }
        if t.hidden_until_metadata && !t.metadata.is_empty() && !facts.metadata(&t.metadata) {
            return true;
        }
        t.prerequisites
            .iter()
            .flat_map(|p| &p.technologies)
            .filter_map(|id| data.technology(id))
            .any(|t| look(data, t, facts, seen))
    }
    look(data, t, facts, &mut HashSet::default())
}
