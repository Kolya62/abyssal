// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Workstations, machines and plants of an outpost while nobody is there:
//! what they make in a world step.
//! Rules: `docs/specs/home-harbor/02-resources.md` §9.

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::economy::Kind;
use abyssal_content::home_harbor::generators::{GeneratorDef, Origin, Product, Recipe};
use abyssal_content::home_harbor::makers::{MakerDef, Work};
use abyssal_core::collections::HashMap;
use abyssal_sim::sim::makers::MakerView;
use abyssal_xml::Element;
use abyssal_xml::format::float_s;

use super::Outpost;
use super::log::{Entry, Reason, element};
use super::stock::{Place, Stock};

/// Where the ranchers work.
const RANCHERS: &str = "ranchersworkstation";

/// How much less each group of generators makes in this step (0–1).
pub type Less = HashMap<String, f32>;

/// A generator as an outpost remembers it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Generator {
    /// What it makes.
    pub def: GeneratorDef,
    /// Tells it apart; inhabitants are assigned to it by this.
    pub id: i32,
    /// It works.
    pub active: bool,
    /// The skill its yield depends on; empty: none.
    pub skill: String,
    /// The mean level of that skill of those who work there.
    pub skill_level: f32,
    /// A text of its own for the log.
    pub log_text: String,
    /// Recipes the player switched on or off, by hash.
    pub switched: Vec<(u32, bool)>,
    /// Its component decides what it makes (plants, creatures).
    set_by_component: bool,
    /// The animals of a pen; only known in the round.
    pub animals: bool,
    source: Option<Element>,
}

/// Where a recipe takes from and adds to, and the items it takes.
type Taken = (usize, usize, Vec<(usize, f32)>);

impl Generator {
    /// Reads a saved generator. `find` looks up its definition, so that a
    /// newer version of the content counts; without one the save's own does.
    pub fn load(
        el: &Element,
        find: &dyn Fn(&Origin) -> Option<Element>,
        errors: &mut Vec<String>,
    ) -> Self {
        let text = |name: &str| el.attr(name).unwrap_or("").trim().to_owned();
        let truth = |name: &str| text(name).eq_ignore_ascii_case("true");
        let hashes = |name: &str, on: bool| -> Vec<(u32, bool)> {
            let all = text(name);
            let all = all.split(',').filter_map(|h| h.trim().parse().ok());
            all.map(|h| (h, on)).collect()
        };
        let current = find(&Origin::read(el));
        let mut def = GeneratorDef::read(current.as_ref().unwrap_or(el), errors);
        // This one is the instance's, not the definition's.
        def.most = text("maximumrecipespertick").parse().unwrap_or(-1.0);
        let set_by_component = truth("producedresourcessetbycomponent");
        if set_by_component && current.is_some() {
            let saved = el.children.iter().filter(|e| e.is("producedresource"));
            for (product, e) in def.products.iter_mut().zip(saved) {
                let saved = Product::read(e, errors);
                if saved.resource.eq_ignore_ascii_case(&product.resource) {
                    product.amount.flat = saved.amount.flat;
                    product.upcoming = saved.upcoming;
                    product.items = saved.items;
                }
            }
        }
        let mut switched = hashes("enabledconversions", true);
        switched.extend(hashes("disabledconversions", false));
        Self {
            def,
            id: text("uniqueid").parse().unwrap_or(0),
            active: truth("isactive"),
            skill: text("skillidentifier"),
            skill_level: text("assignedskilllevel").parse().unwrap_or(0.0),
            log_text: text("logtexttag"),
            switched,
            set_by_component,
            animals: false,
            source: Some(el.clone()),
        }
    }

    /// One of the round's outpost.
    pub fn of(m: &MakerView) -> Self {
        let d = &m.def;
        let mut def = d.generator.clone();
        if let Some(amounts) = &m.amounts {
            let bears = match &d.work {
                Work::Plant { bears, .. } => bears.as_slice(),
                _ => &[],
            };
            for (p, amounts) in def.products.iter_mut().zip(amounts) {
                if let Some((now, later)) = amounts.split_first() {
                    p.amount.flat = *now;
                    p.upcoming = later.to_vec();
                }
                p.items = bears.to_vec();
            }
        }
        let station = d.station();
        let mut out = Self {
            def,
            id: m.id,
            active: m.active,
            skill: station.map_or_else(String::new, |s| s.skill.clone()),
            skill_level: m.skill,
            log_text: d.log_text.clone(),
            switched: m.switched.clone(),
            set_by_component: m.amounts.is_some(),
            animals: matches!(d.work, Work::Animals(_)),
            source: None,
        };
        out.source = Some(out.element(d));
        out
    }

    /// Its element as the original writes it: values that are not the
    /// ordinary ones, then what it makes and needs.
    fn element(&self, d: &MakerDef) -> Element {
        let yes = |b: bool| if b { "True".to_owned() } else { String::new() };
        let most = self.def.most;
        let mut attributes = vec![
            ("UniqueId", self.id.to_string()),
            ("IsActive", yes(self.active)),
            (
                "ProducedResourcesSetByComponent",
                yes(self.set_by_component),
            ),
            ("IsWorkstation", yes(d.station().is_some())),
            ("ShowOnInterfaceIdentifier", d.shown_on.clone()),
            (
                "MaximumRecipesPerTick",
                if most == -1.0 {
                    String::new()
                } else {
                    float_s(most)
                },
            ),
            ("SkillIdentifier", self.skill.clone()),
            ("ItemPrefabIdentifier", d.origin.item.clone()),
            ("ItemComponentName", d.origin.component.clone()),
            ("ItemComponentIndex", d.origin.index.to_string()),
            ("LogTextTag", d.log_text.clone()),
        ];
        attributes.retain(|(_, v)| !v.is_empty());
        let written = d.element.iter().flat_map(|e| &e.children);
        let mut products = self.def.products.iter();
        let mut children = Vec::new();
        for c in written.filter(|e| !e.is("convertitem")) {
            let mut e = c.clone();
            // Written even when the definition leaves them out.
            let ensure = |e: &mut Element, name: &str, value: &str| {
                if e.attr(name).is_none() {
                    e.attributes.push((name.to_owned(), value.to_owned()));
                }
            };
            if c.is("producedresource") {
                ensure(&mut e, "amount", "0");
                for item in &mut e.children {
                    ensure(item, "weight", "1");
                }
            }
            if c.is("producedresource")
                && self.set_by_component
                && let Some(p) = products.next()
            {
                e.children = { p.items.iter() }
                    .map(|(item, weight)| {
                        let of = [("item", item.clone()), ("weight", float_s(*weight))];
                        element("ItemResourceItem", of.to_vec())
                    })
                    .collect();
            }
            children.push(e);
        }
        let mut out = element("ResourceGenerator", attributes);
        out.children = children;
        out
    }

    /// The `ResourceGenerator` element with what a step or the player can
    /// change; the rest stays as it was read.
    pub fn save(&self) -> Element {
        let mut out = self
            .source
            .clone()
            .unwrap_or_else(|| element("ResourceGenerator", Vec::new()));
        let mut set = |name: &str, value: Option<String>| {
            let at = out
                .attributes
                .iter()
                .position(|(k, _)| k.eq_ignore_ascii_case(name));
            match (at, value) {
                (Some(k), Some(v)) => out.attributes[k].1 = v,
                (Some(k), None) => {
                    out.attributes.remove(k);
                }
                (None, Some(v)) => out.attributes.push((name.to_owned(), v)),
                (None, None) => {}
            }
        };
        let level = self.skill_level;
        set("IsActive", self.active.then(|| "True".to_owned()));
        set("AssignedSkillLevel", (level != 0.0).then(|| float_s(level)));
        for (name, on) in [("EnabledConversions", true), ("DisabledConversions", false)] {
            let hashes = self.switched.iter().filter(|s| s.1 == on);
            let hashes: Vec<String> = hashes.map(|s| s.0.to_string()).collect();
            set(name, Some(hashes.join(",")));
        }
        if self.set_by_component {
            let saved = out.children.iter_mut().filter(|e| e.is("producedresource"));
            for (e, p) in saved.zip(&self.def.products) {
                let upcoming: Vec<String> = p.upcoming.iter().map(|x| float_s(*x)).collect();
                e.attributes
                    .retain(|(k, _)| !k.eq_ignore_ascii_case("upcomingamountsschedule"));
                if !upcoming.is_empty() {
                    let name = "UpcomingAmountsSchedule".to_owned();
                    e.attributes.push((name, upcoming.join(",")));
                }
                let amount = e.attributes.iter_mut();
                if let Some(a) = { amount }.find(|a| a.0.eq_ignore_ascii_case("amount")) {
                    a.1 = float_s(p.amount.flat);
                }
            }
        }
        out
    }

    fn saved(&self, name: &str) -> &str {
        let el = self.source.as_ref();
        el.and_then(|e| e.attr(name)).unwrap_or("").trim()
    }

    /// People can be assigned to it.
    pub fn is_station(&self) -> bool {
        self.saved("isworkstation").eq_ignore_ascii_case("true")
    }

    /// The item it is.
    pub fn item(&self) -> &str {
        self.saved("itemprefabidentifier")
    }

    /// The indicator of the management window it switches on; empty: none.
    pub fn shown_on(&self) -> &str {
        self.saved("showoninterfaceidentifier")
    }

    /// Whether a recipe is on.
    pub fn is_on(&self, recipe: &Recipe) -> bool {
        let switched = self.switched.iter().find(|s| s.0 == recipe.hash);
        switched.map_or(recipe.on, |s| s.1)
    }

    /// How much of a product it makes: by the skill of who works there, and
    /// by how much there is of something else.
    fn amount(&self, data: &HomeHarbor, stock: &Stock, place: &Place, p: &Product) -> f32 {
        let mut amount = p.amount.at(self.skill_level);
        if let Some((by, times)) = &p.scaled_by {
            amount *= stock.amount(data, place, by) * times;
        }
        p.cap.map_or(amount, |cap| amount.min(cap))
    }

    /// One world step. Returns the research points it makes.
    pub fn step(
        &mut self,
        data: &HomeHarbor,
        stock: &mut Stock,
        place: &mut Place,
        less: &mut Less,
        step: i32,
    ) -> i32 {
        if !self.active {
            return 0;
        }
        for p in &mut self.def.products {
            if !p.upcoming.is_empty() {
                p.amount.flat = p.upcoming.remove(0);
            }
        }
        if !stock.hold(data, place, &self.def.needs, 0) {
            return 0;
        }
        let group = self.def.less_for.as_ref().map(|(g, _)| g.to_lowercase());
        let share = 1.0 - group.as_ref().and_then(|g| less.get(g)).unwrap_or(&0.0);
        let mut done = 0;
        let mut enough = |made: f32| {
            if self.def.most > 0.0 && made.abs() > 0.0001 {
                done += 1;
            }
            self.def.most > 0.0 && done as f32 >= self.def.most
        };
        for recipe in &self.def.recipes {
            if self.is_on(recipe)
                && let Some(made) = self.cook(data, stock, place, recipe, step)
                && enough(made)
            {
                return 0;
            }
        }
        let (mut points, mut made_any) = (0, false);
        for product in &self.def.products {
            let Some(made) = self.make(data, stock, place, product, share, step, &mut points)
            else {
                continue;
            };
            made_any = true;
            if enough(made) {
                break;
            }
        }
        if made_any && let (Some(group), Some((_, by))) = (group, &self.def.less_for) {
            let now = less.entry(group).or_insert(0.0);
            *now = (*now + by).min(1.0);
        }
        points
    }

    /// The resources a recipe takes from and adds to and the items it would
    /// take; `None` when something is missing.
    pub(super) fn ingredients(
        &self,
        data: &HomeHarbor,
        stock: &Stock,
        recipe: &Recipe,
    ) -> Option<Taken> {
        let is_items = |i: &usize| matches!(stock.def(data, *i).behavior.kind, Kind::Items(_));
        let from = stock.find(data, &recipe.from).filter(is_items)?;
        let to = if recipe.to.is_empty() {
            from
        } else {
            stock.find(data, &recipe.to).filter(is_items)?
        };
        let enough = recipe
            .needs
            .iter()
            .all(|(item, op, n)| op.numbers(stock.items_at(data, from, item), *n));
        if !enough {
            return None;
        }
        // Set aside first: two ingredients may ask for the same item.
        let mut aside: Vec<(usize, f32)> = Vec::new();
        for i in &recipe.uses {
            let mut missing = i.amount.at(self.skill_level);
            for &item in data.items.named(&i.item) {
                if missing <= 0.0 {
                    break;
                }
                let taken = aside.iter().find(|a| a.0 == item).map_or(0.0, |a| a.1);
                let have = stock.items_at(data, from, data.items.identifier(item)) - taken;
                let take = have.min(missing);
                if take <= 0.0 {
                    continue;
                }
                match aside.iter_mut().find(|a| a.0 == item) {
                    Some(a) => a.1 += take,
                    None => aside.push((item, take)),
                }
                missing -= take;
            }
            if missing > 0.0 {
                return None;
            }
        }
        Some((from, to, aside))
    }

    /// Turns items into others if all are there; returns how much was made.
    fn cook(
        &self,
        data: &HomeHarbor,
        stock: &mut Stock,
        place: &Place,
        recipe: &Recipe,
        step: i32,
    ) -> Option<f32> {
        let (from, to, aside) = self.ingredients(data, stock, recipe)?;
        let told = stock.told_as(data, to, 0).unwrap_or(to);
        let before = stock.amount_at(data, place, told, 0);
        for (item, amount) in aside {
            stock.change_some(data, from, &[item], -amount);
        }
        let mut made = 0.0;
        for i in &recipe.makes {
            let amount = i.amount.at(self.skill_level);
            stock.change_items(data, to, &i.item, amount);
            made += amount;
        }
        self.tell(
            data,
            stock,
            place,
            (told, before),
            "WorkstationGeneration",
            step,
        );
        Some(made)
    }

    /// Adds a product; returns how much, or `None` if it is not made here.
    #[allow(clippy::too_many_arguments)]
    fn make(
        &self,
        data: &HomeHarbor,
        stock: &mut Stock,
        place: &mut Place,
        product: &Product,
        share: f32,
        step: i32,
        points: &mut i32,
    ) -> Option<f32> {
        let biomes = &product.biomes;
        let here = |b: &String| b.eq_ignore_ascii_case(&place.biome);
        if !biomes.is_empty() && !biomes.iter().any(here) {
            return None;
        }
        let i = stock.find(data, &product.resource)?;
        let names = product.items.iter().map(|x| x.0.as_str());
        if let Some(most) = product.max_items
            && stock.count_items(data, names) >= most
        {
            return None;
        }
        let amount = self.amount(data, stock, place, product) * share;
        let told = stock.told_as(data, i, 0).unwrap_or(i);
        let before = stock.amount_at(data, place, told, 0);
        let mut reason = "WorkstationGeneration";
        match &stock.def(data, i).behavior.kind {
            Kind::Items(_) if !product.items.is_empty() => {
                let weights: Vec<f32> = product.items.iter().map(|x| x.1).collect();
                let mut left = amount;
                while left > 0.0 {
                    let k = stock.dice.pick(&weights)?;
                    stock.change_items(data, i, &product.items[k].0, left.min(1.0));
                    left -= 1.0;
                }
            }
            Kind::ResearchPoints => {
                // Only the player's outposts do research for the player.
                if place.player_owned {
                    *points += amount as i32;
                    reason = "ResearchGeneration";
                }
            }
            _ => {
                let now = stock.amount_at(data, place, i, 0);
                stock.set_at(data, place, i, now + amount);
            }
        }
        self.tell(data, stock, place, (told, before), reason, step);
        Some(amount)
    }

    fn tell(
        &self,
        data: &HomeHarbor,
        stock: &mut Stock,
        place: &Place,
        (i, before): (usize, f32),
        reason: &str,
        step: i32,
    ) {
        if stock.is_hidden(i) {
            return;
        }
        let entry = Entry {
            reason: if self.log_text.is_empty() {
                Reason::General(reason.to_owned())
            } else {
                Reason::Text(self.log_text.clone())
            },
            resource: stock.def(data, i).identifier.clone(),
            change: stock.amount_at(data, place, i, 0) - before,
            location: Some(place.index),
            related: None,
        };
        stock.log.add(step, entry);
    }
}

/// The pens take more of something than the ranchers make of it.
pub fn herds_outgrow(data: &HomeHarbor, o: &Outpost, place: &Place) -> bool {
    let Some(stock) = &o.stock else {
        return false;
    };
    let mut eaten: HashMap<String, f32> = HashMap::default();
    let on = || o.generators.iter().filter(|g| g.active);
    for g in on().filter(|g| g.animals) {
        for p in g.def.products.iter().filter(|p| p.amount.flat < 0.0) {
            *eaten.entry(p.resource.to_lowercase()).or_default() -= p.amount.flat;
        }
    }
    for g in on().filter(|g| g.item().eq_ignore_ascii_case(RANCHERS)) {
        for p in &g.def.products {
            if let Some(left) = eaten.get_mut(&p.resource.to_lowercase()) {
                *left -= g.amount(data, stock, place, p);
            }
        }
    }
    eaten.values().any(|left| *left > 0.0)
}
