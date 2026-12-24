// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the management window tells about an outpost: the resources it
//! shows, what the next world step will do to them, and what is wrong.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §2.

use abyssal_content::home_harbor::economy::{Kind, Operand};
use abyssal_content::home_harbor::{HomeHarbor, Resource, SoftMax};

use super::Outpost;
use super::generators::herds_outgrow;
use super::log::Entry;
use super::stock::{Place, Stock};
use crate::map::{CampaignMap, MapContent};
use crate::session::GameSession;

/// How much a resource loses and gains in a world step, both 0 or more.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Forecast {
    /// It loses.
    pub down: f32,
    /// It gains.
    pub up: f32,
}

impl Forecast {
    fn add(&mut self, change: f32) {
        if change > 0.0 {
            self.up += change;
        } else {
            self.down -= change;
        }
    }

    /// Both together.
    pub fn sum(self) -> f32 {
        self.up - self.down
    }
}

/// A resource as windows show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown<'a> {
    /// The resource whose parts count.
    pub tracked: &'a Resource,
    /// The one that is shown for it.
    pub resource: &'a Resource,
    /// How much there is; below 0: unknown.
    pub amount: f32,
    /// The most there can be.
    pub most: Option<f32>,
    /// What the last world step changed.
    pub last: Forecast,
}

/// The text for an amount: a key, or empty when the number itself is it.
pub fn amount_key(r: &Resource, amount: f32) -> &str {
    if amount < 0.0 {
        return "Unknown";
    }
    let text = r.amount_texts.iter().find(|(from, _)| amount >= *from);
    text.map(|(_, t)| t.as_str())
        .or(r.default_amount_text.as_deref())
        .unwrap_or("")
}

impl Stock {
    /// A resource and all it consists of.
    fn parts(&self, data: &HomeHarbor, i: usize, out: &mut Vec<usize>, depth: u32) {
        out.push(i);
        let def = self.def(data, i);
        if !def.consists_of_parts || depth > 16 {
            return;
        }
        let names: Vec<&String> = match &def.behavior.kind {
            Kind::Combined { parts, .. } => parts.iter().map(|p| &p.resource).collect(),
            Kind::Variable(setters) => { setters.iter().flat_map(|s| &s.steps) }
                .filter_map(|(_, o)| match o {
                    Operand::Resource(id) => Some(id),
                    Operand::Number(_) => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        for id in names {
            if let Some(k) = self.find(data, id) {
                self.parts(data, k, out, depth + 1);
            }
        }
    }

    /// The lines of the newest step of the log about a resource.
    fn last_change(&self, data: &HomeHarbor, i: usize) -> Forecast {
        let mut parts = Vec::new();
        self.parts(data, i, &mut parts, 0);
        let mut out = Forecast::default();
        let lines = self.log.steps().first().map_or(&[][..], |(_, l)| l);
        let of = |e: &&Entry| {
            let named = |p: &usize| {
                self.def(data, *p)
                    .identifier
                    .eq_ignore_ascii_case(&e.resource)
            };
            parts.iter().any(named)
        };
        for e in lines.iter().filter(of) {
            out.add(e.change);
        }
        out
    }
}

impl Outpost {
    fn known<'a>(
        &'a self,
        map: &CampaignMap,
        content: &MapContent,
        index: usize,
    ) -> Option<(&'a Stock, Place)> {
        let loc = map.locations.get(index)?;
        Some((self.stock.as_ref()?, self.place(content, loc, index)))
    }

    /// How much there is of a resource; below 0: unknown, or not there.
    pub fn amount_of(
        &self,
        map: &CampaignMap,
        content: &MapContent,
        index: usize,
        id: &str,
    ) -> f32 {
        let known = self.known(map, content, index);
        known.map_or(-1.0, |(s, p)| s.shown_amount(&content.home_harbor, &p, id))
    }

    /// The resources the windows list, in their order.
    pub fn listed<'a>(
        &self,
        map: &CampaignMap,
        content: &'a MapContent,
        index: usize,
    ) -> Vec<Shown<'a>> {
        let data = &content.home_harbor;
        let Some((stock, place)) = self.known(map, content, index) else {
            return Vec::new();
        };
        let mut all: Vec<usize> = (0..stock.held.len()).collect();
        all.sort_by_key(|&i| stock.def(data, i).menu_order);
        let shown = all.into_iter().filter_map(|i| {
            let tracked = stock.def(data, i);
            if !tracked.shown {
                return None;
            }
            let k = if tracked.shown_as.is_empty() {
                i
            } else {
                stock.find(data, &tracked.shown_as)?
            };
            (!stock.is_hidden(k)).then(|| Shown {
                tracked,
                resource: stock.def(data, k),
                amount: stock.shown_amount(data, &place, &stock.def(data, k).identifier),
                most: Some(stock.held[k].limits.max).filter(|m| *m < f32::MAX),
                last: stock.last_change(data, stock.told_as(data, i, 0).unwrap_or(i)),
            })
        });
        shown.collect()
    }

    /// The names of a resource and of all it consists of.
    pub fn parts_of<'a>(&self, content: &'a MapContent, id: &str) -> Vec<&'a str> {
        let data = &content.home_harbor;
        let Some(stock) = &self.stock else {
            return Vec::new();
        };
        let mut parts = Vec::new();
        if let Some(i) = stock.find(data, id) {
            stock.parts(data, i, &mut parts, 0);
        }
        let named = parts.into_iter().map(|i| stock.def(data, i));
        named.map(|r| r.identifier.as_str()).collect()
    }

    /// The resource a change of `id` is told as.
    pub fn told_as(&self, content: &MapContent, id: &str) -> Option<String> {
        self.stock.as_ref()?.told(&content.home_harbor, id)
    }

    /// Items per unit of a resource; `None`: it is none of items.
    pub fn items_per_unit(&self, content: &MapContent, id: &str) -> Option<f32> {
        let data = &content.home_harbor;
        let stock = self.stock.as_ref()?;
        let (_, worth) = stock.item_rules(data, stock.find(data, id)?)?;
        Some(1.0 / worth)
    }

    /// Whether windows leave a resource out.
    pub fn is_hidden(&self, content: &MapContent, id: &str) -> bool {
        let stock = self.stock.as_ref();
        let found = stock.and_then(|s| Some((s, s.find(&content.home_harbor, id)?)));
        found.is_none_or(|(s, i)| s.is_hidden(i))
    }

    /// Whether an item (index in the catalog) counts for a resource.
    pub fn counts_for(&self, content: &MapContent, item: usize, id: &str) -> bool {
        let data = &content.home_harbor;
        let Some(stock) = &self.stock else {
            return false;
        };
        let Some(i) = stock.find(data, id) else {
            return false;
        };
        match &stock.def(data, i).behavior.kind {
            Kind::Items(rules) => {
                let generated = rules.generated.iter().map(|g| &g.items);
                let mut all = generated.chain(&rules.allowed);
                all.any(|s| data.items.matches(item, s))
            }
            Kind::Facility(tags) => {
                let mut named = tags.iter().map(|(t, _)| data.items.named(t));
                named.any(|all| all.contains(&item))
            }
            _ => false,
        }
    }

    /// How often a recipe can be used with what the outpost has.
    pub fn uses_left(
        &self,
        content: &MapContent,
        g: &super::Generator,
        r: &abyssal_content::home_harbor::generators::Recipe,
    ) -> i32 {
        let data = &content.home_harbor;
        let from = self
            .stock
            .as_ref()
            .and_then(|s| Some((s, s.find(data, &r.from)?)));
        let Some((stock, i)) = from else {
            return 0;
        };
        let each = r.uses.iter().filter_map(|u| {
            let one = u.amount.at(g.skill_level);
            (one > 0.0).then(|| (stock.items_at(data, i, &u.item) / one).floor() as i32)
        });
        each.min().unwrap_or(0)
    }

    /// What the generators before this one of its group leave of its yield.
    pub fn share_of(&self, g: &super::Generator) -> f32 {
        let Some((group, _)) = &g.def.less_for else {
            return 1.0;
        };
        let before = self.generators.iter().take_while(|o| o.id != g.id);
        let taken = before.filter(|o| o.active && !o.def.products.is_empty());
        let same = taken.filter_map(|o| o.def.less_for.as_ref());
        let sum: f32 = { same }
            .filter(|(name, _)| name.eq_ignore_ascii_case(group))
            .map(|(_, by)| by)
            .sum();
        1.0 - sum.min(1.0)
    }

    /// What the last world step changed of a resource.
    pub fn last_change(&self, content: &MapContent, id: &str) -> Forecast {
        let data = &content.home_harbor;
        let found = self
            .stock
            .as_ref()
            .and_then(|s| Some((s, s.find(data, id)?)));
        found.map_or_else(Forecast::default, |(s, i)| s.last_change(data, i))
    }

    /// What the next world step is going to change of a resource, as far as
    /// can be told: chances and seldom changes are left out.
    pub fn forecast(
        &self,
        map: &CampaignMap,
        content: &MapContent,
        index: usize,
        id: &str,
    ) -> Forecast {
        let data = &content.home_harbor;
        let mut out = Forecast::default();
        let Some((stock, place)) = self.known(map, content, index) else {
            return out;
        };
        let Some(main) = stock.find(data, id) else {
            return out;
        };
        let mut parts = Vec::new();
        stock.parts(data, main, &mut parts, 0);
        for i in parts {
            let def = stock.def(data, i);
            let is = |name: &str| name.eq_ignore_ascii_case(&def.identifier);
            let mut less: Vec<(String, f32)> = Vec::new();
            for g in &self.generators {
                let group = g
                    .def
                    .less_for
                    .as_ref()
                    .map(|(name, by)| (name.to_lowercase(), *by));
                let before = |name: &str| {
                    let found = less.iter().find(|(n, _)| n == name);
                    found.map_or(0.0, |(_, by)| *by)
                };
                let share = 1.0 - group.as_ref().map_or(0.0, |(name, _)| before(name));
                let made_here = |p: &&abyssal_content::home_harbor::generators::Product| {
                    let here = |b: &String| b.eq_ignore_ascii_case(&place.biome);
                    let names = p.items.iter().map(|x| x.0.as_str());
                    (p.biomes.is_empty() || p.biomes.iter().any(here))
                        && stock.find(data, &p.resource).is_some()
                        && p.max_items
                            .is_none_or(|most| stock.count_items(data, names) < most)
                };
                if g.active {
                    for p in g.def.products.iter().filter(made_here) {
                        if !is(&p.resource) {
                            continue;
                        }
                        let mut amount = p.amount.at(g.skill_level);
                        if let Some((by, times)) = &p.scaled_by {
                            amount *= stock.amount(data, &place, by) * times;
                        }
                        out.add(p.cap.map_or(amount, |cap| amount.min(cap)) * share);
                    }
                    for r in g.def.recipes.iter().filter(|r| g.is_on(r)) {
                        if g.ingredients(data, stock, r).is_none() {
                            continue;
                        }
                        let all =
                            |list: &[abyssal_content::home_harbor::generators::Ingredient]| {
                                let each = list.iter().map(|i| i.amount.at(g.skill_level));
                                each.sum::<f32>()
                            };
                        if is(&r.from) {
                            out.down += all(&r.uses);
                        }
                        if is(&r.to) {
                            out.up += all(&r.makes);
                        }
                    }
                }
                if let Some((name, by)) = group
                    && g.active
                    && g.def.products.iter().any(|p| made_here(&p))
                {
                    match less.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, now)) => *now = (*now + by).min(1.0),
                        None => less.push((name, by.min(1.0))),
                    }
                }
            }
            if matches!(def.behavior.kind, Kind::ResearchPoints) {
                // Every outpost of the player works on the same.
                let others = map
                    .locations
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| *k != index);
                let others = others.filter_map(|(_, l)| l.outpost.as_ref());
                for g in others
                    .filter(|o| o.player_owned)
                    .flat_map(|o| &o.generators)
                {
                    let products = g
                        .def
                        .products
                        .iter()
                        .filter(|p| g.active && is(&p.resource));
                    out.up += products.map(|p| p.amount.flat).sum::<f32>();
                }
            }
            let mut base = stock.amount_at(data, &place, i, 0);
            for change in &def.behavior.changes {
                let not_here = |t: &String| t.eq_ignore_ascii_case(&place.location_type);
                if change.probability < 1.0
                    || change.not_at.iter().any(not_here)
                    || !stock.hold(data, &place, &change.conditions, 0)
                {
                    continue;
                }
                let mut after = stock.changed(data, &place, change, base, 0);
                out.add(after - base);
                if change.interval > 1 {
                    after /= change.interval as f32;
                }
                base = after;
            }
        }
        out
    }
}

/// What an alert is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    /// Resources.
    Resources,
    /// People and what they need.
    Dwellers,
    /// Research.
    Research,
}

/// Something that is wrong with an outpost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// What it is about.
    pub about: About,
    /// The key of its text, after `outpostoverview.`.
    pub key: &'static str,
    /// The workstation (item identifier) it names.
    pub station: Option<String>,
}

/// What is wrong with the outpost at `index`. `staffed`: the workstations
/// where somebody works, when the player is there and its people walk about.
pub fn alerts(
    session: &GameSession,
    content: &MapContent,
    index: usize,
    staffed: Option<&[i32]>,
) -> Vec<Alert> {
    let map = &session.map;
    let data = &content.home_harbor;
    let mut out = Vec::new();
    let outpost = map.locations.get(index).and_then(|l| l.outpost.as_ref());
    let Some(o) = outpost.filter(|o| o.stock.is_some()) else {
        return out;
    };
    let mut tell = |about, key| {
        out.push(Alert {
            about,
            key,
            station: None,
        });
    };
    let amount = |id: &str| o.amount_of(map, content, index, id);
    let has = |id: &str| o.stock.as_ref().is_some_and(|s| s.has(data, id));
    let next = |id: &str| o.forecast(map, content, index, id);
    let losing = |id: &str| {
        let f = next(id);
        f.down > f.up
    };
    let devices = |tag: &str| {
        let there = o.devices.as_ref();
        let named = data.items.named(tag).iter();
        there.map(|d| named.filter_map(|i| d.get(i)).sum::<i32>())
    };
    if devices("outpostmanagement").is_some_and(|n| n <= 0) {
        tell(About::Dwellers, "noadminterminal");
    }
    if has("reactorfuel") && has("ethanol") {
        if losing("reactorfuel") || losing("ethanol") {
            tell(About::Resources, "fuellow");
        }
        if amount("reactorfuel") <= 0.0 && amount("ethanol") <= 0.0 {
            tell(About::Resources, "fuelzero");
        }
    }
    if has("food") {
        if amount("food") <= 0.0 {
            tell(About::Resources, "foodzero");
        }
        if losing("food") {
            tell(About::Resources, "foodconsumptionexceedsproduction");
        }
    }
    if has("researchpoints") && next("researchpoints").up == 0.0 {
        tell(About::Research, "noresearchpointgeneration");
    }
    if has("bunks") && has("currentpopulation") {
        let (people, bunks) = (amount("currentpopulation"), amount("bunks"));
        if (people - bunks).abs() < 0.0001 {
            tell(About::Dwellers, "bunksfull");
        } else if people > bunks {
            tell(About::Dwellers, "exceededbunks");
        }
    }
    let there = |id: &str| has(id) && amount(id) >= 1.0;
    if !there("oxygengenerator") && !there("oxygenplant") {
        if there("oxygendispenser") {
            tell(About::Dwellers, "onlyoxygendispensers");
        } else {
            tell(About::Dwellers, "nooxygensource");
        }
    }
    if let (Some(_), Some(l)) = (staffed, map.locations.get(index))
        && herds_outgrow(data, o, &o.place(content, l, index))
    {
        tell(About::Dwellers, "ranchingfoodconsumptionexceedsproduction");
    }
    let progress = session.home_harbor.as_ref();
    let idle = progress.is_some_and(|p| {
        let known = |t: &str| p.has_begun(data, t);
        let of_a_tree = |t: &abyssal_content::home_harbor::research::Technology| {
            data.trees.iter().any(|tree| tree.shows(t))
        };
        p.active().is_none() && { data.technologies.iter() }
            .any(|t| of_a_tree(t) && !known(&t.identifier))
    });
    if idle {
        tell(About::Research, "noresearchselected");
    }
    for g in o.generators.iter().filter(|g| g.id != 0 && g.is_station()) {
        let somebody = match staffed {
            Some(ids) => ids.contains(&g.id),
            None => o.dwellers.list.iter().any(|d| d.station == g.id),
        };
        if !somebody {
            out.push(Alert {
                about: About::Dwellers,
                key: "unassignedworkstation",
                station: Some(g.item().to_owned()),
            });
        }
    }
    out
}

/// How full the bar of a resource is on the map, from 0 to 1.
pub fn fullness(
    o: &Outpost,
    map: &CampaignMap,
    content: &MapContent,
    index: usize,
    s: &Shown<'_>,
) -> f32 {
    if s.amount < 0.0 {
        return 0.0;
    }
    let most = s
        .most
        .or_else(|| soft_max(o, map, content, index, s.resource));
    let most = most.unwrap_or_else(|| {
        // Matches original behaviour: guessed from the steps of its texts.
        let mut steps: Vec<f32> = { s.resource.amount_texts.iter() }
            .map(|(n, _)| *n)
            .collect();
        steps.sort_by(f32::total_cmp);
        match (steps.first(), steps.last()) {
            (Some(first), Some(last)) if steps.len() > 1 => {
                last + (first - last) / steps.len() as f32
            }
            _ => 100.0,
        }
    });
    if most == 0.0 {
        return 0.0;
    }
    (s.amount / most).clamp(0.0, 1.0)
}

/// How much of a resource its tooltip's bar shows as full.
pub fn soft_max(
    o: &Outpost,
    map: &CampaignMap,
    content: &MapContent,
    index: usize,
    r: &Resource,
) -> Option<f32> {
    Some(match r.soft_max.as_ref()? {
        SoftMax::Amount(n) => *n,
        SoftMax::Resource(id) => o.amount_of(map, content, index, id),
    })
}
