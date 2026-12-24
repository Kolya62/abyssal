// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What an outpost has of each resource.
//! Rules: `docs/specs/home-harbor/02-resources.md` §1–§5, §7.

use abyssal_content::home_harbor::economy::{
    Change, Condition, Conditions, Indicator, Kind, Limits, MissionTrigger, Operand, Operator,
    PriceChange, Source, Subject,
};
use abyssal_content::home_harbor::{HomeHarbor, Resource};
use abyssal_content::status_effects::conditional::{CompareOp, LogicOp};
use abyssal_core::collections::HashMap;
use abyssal_core::random::{MtRandom, string_to_int};
use abyssal_xml::Element;

use super::log::{Entry, Log, Reason, element};

/// Amounts closer than this are the same.
const SAME: f32 = 0.0001;
/// Resources that count others that count others…: deeper than this the
/// data goes round in a circle.
const DEEPEST: u32 = 32;

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= SAME
}

fn is(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// How many live in an outpost; −1: nobody has counted yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Population {
    /// As it should be; the player's outpost: its inhabitants.
    pub base: i32,
    /// As the outpost was made.
    pub initial: i32,
    /// Killed and not replaced yet (somebody else's outpost).
    pub killed: i32,
}

impl Population {
    /// Who lives there now.
    pub fn current(self) -> i32 {
        if self.base <= 0 {
            self.base
        } else {
            (self.base - self.killed).max(0)
        }
    }
}

/// What resources need to know of the outpost they are in.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Index on the map.
    pub index: usize,
    /// Location type.
    pub location_type: String,
    /// Biome.
    pub biome: String,
    /// Faction.
    pub faction: Option<String>,
    /// The outpost is the player's.
    pub player_owned: bool,
    /// Who lives there. [`Stock::set`] can change the base population.
    pub population: Population,
    /// Devices by their index in the item catalog; `None`: nobody has looked.
    pub facilities: Option<HashMap<usize, i32>>,
    /// Missions on offer by tag (lower case).
    pub missions: HashMap<String, i32>,
}

/// A change of a calculated resource for some world steps.
#[derive(Debug, Clone, PartialEq)]
struct Effect {
    op: Operator,
    value: f32,
    duration: i32,
    timer: i32,
}

/// A resource of an outpost.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Held {
    /// Index into [`HomeHarbor::resources`].
    pub(super) def: usize,
    pub(super) limits: Limits,
    hidden: bool,
    /// The amount, for the kinds that keep or measure one.
    own: f32,
    /// How much of an item resource each item stands for.
    pub(super) items: Vec<(String, f32)>,
    effects: Vec<Effect>,
    /// Which of its indicators were on at the last look.
    on: Vec<bool>,
    /// The element it was loaded from without what stands above, if that
    /// left more than its name: hardly ever, and a campaign has 10,000.
    source: Option<Element>,
}

/// The resources of one outpost, in the order of the save.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stock {
    pub(super) held: Vec<Held>,
    /// Saved resources that no package defines: written back as they were.
    unknown: Vec<Element>,
    /// What happened to them.
    pub log: Log,
    /// Which items come and go (the unsynced stream of the original).
    pub(super) dice: Dice,
}

/// A small random stream.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Dice(u64);

impl Dice {
    /// From 0 to below 1.
    pub(super) fn roll(&mut self) -> f32 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u32 << 24) as f32
    }

    /// Picks by weight; the last one with a weight when rounding leaves
    /// something over.
    pub(super) fn pick(&mut self, weights: &[f32]) -> Option<usize> {
        let mut at = self.roll() * weights.iter().sum::<f32>();
        let mut last = None;
        for (i, &w) in weights.iter().enumerate() {
            if w > 0.0 {
                last = Some(i);
            }
            if at <= w {
                return Some(i);
            }
            at -= w;
        }
        last
    }
}

/// Sends a mission: gets the resource's index in the data and the trigger.
pub type SendMission<'a> = dyn FnMut(&mut Stock, &mut Place, usize, &MissionTrigger) + 'a;

/// The unsynced random stream: 0 to 1.
pub type Chance<'a> = dyn FnMut() -> f32 + 'a;

impl Stock {
    /// The resources of an outpost nobody has been to. `name` and `position`
    /// of the location seed the amounts, so they are the same every time.
    pub fn new(data: &HomeHarbor, place: &mut Place, name: &str, position: [f32; 2]) -> Self {
        let mut out = Self::default();
        out.add_missing(data, place);
        let seed = string_to_int(&format!("{name}{},{}", position[0], position[1]));
        let mut rng = MtRandom::new(seed).unwrap_or_else(|_| MtRandom::from_u32(0));
        out.dice = Dice(seed as u64);
        for i in out.by_name(data) {
            let [low, high] = out.held[i].limits.default;
            if [low, high] == [0.0; 2] || out.is_readonly(data, i) {
                continue;
            }
            let (low, high) = (low as i32, high as i32);
            let amount = rng.next_range(low, high.max(low)) as f32;
            out.set_at(data, place, i, amount);
        }
        out
    }

    /// Reads the saved `ResourceManager` element.
    pub fn load(data: &HomeHarbor, place: &Place, el: &Element, errors: &mut Vec<String>) -> Self {
        let mut out = Self {
            dice: Dice(el.children.len() as u64),
            ..Self::default()
        };
        for e in &el.children {
            let id = e.attr("identifier").unwrap_or("").trim();
            let Some(def) = data.resources.iter().position(|r| is(&r.identifier, id)) else {
                errors.push(format!("saved outpost resources: no resource \"{id}\""));
                out.unknown.push(e.clone());
                continue;
            };
            let mut held = Held::new(data, def, place);
            held.read(data, &data.resources[def], e);
            out.held.push(held);
        }
        out.add_missing(data, place);
        out
    }

    /// The resources sorted by identifier. The original compares capital
    /// letters (it runs without a language's rules), so `_` comes after them.
    pub(super) fn by_name(&self, data: &HomeHarbor) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.held.len()).collect();
        order.sort_by_cached_key(|&i| self.def(data, i).identifier.to_uppercase());
        order
    }

    fn add_missing(&mut self, data: &HomeHarbor, place: &Place) {
        for (def, r) in data.resources.iter().enumerate() {
            if self.held.iter().all(|h| h.def != def)
                && r.applies_to(&place.location_type, place.faction.as_deref())
            {
                self.held.push(Held::new(data, def, place));
            }
        }
    }

    /// The `ResourceManager` element.
    pub fn save(&self, data: &HomeHarbor) -> Element {
        let mut out = element("ResourceManager", Vec::new());
        out.children = self
            .held
            .iter()
            .map(|h| h.save(&data.resources[h.def]))
            .chain(self.unknown.iter().cloned())
            .collect();
        out
    }

    pub(super) fn def<'a>(&self, data: &'a HomeHarbor, i: usize) -> &'a Resource {
        &data.resources[self.held[i].def]
    }

    pub(super) fn find(&self, data: &HomeHarbor, id: &str) -> Option<usize> {
        (0..self.held.len()).find(|&i| is(&self.def(data, i).identifier, id))
    }

    pub(super) fn is_hidden(&self, i: usize) -> bool {
        self.held[i].hidden
    }

    /// Whether the outpost has a resource of this name.
    pub fn has(&self, data: &HomeHarbor, id: &str) -> bool {
        self.find(data, id).is_some()
    }

    fn is_readonly(&self, data: &HomeHarbor, i: usize) -> bool {
        let def = self.def(data, i);
        def.readonly || def.behavior.kind.is_derived()
    }

    /// How much there is of a resource, or what counts as that while nobody
    /// knows; 0 for one the outpost does not have.
    pub fn amount(&self, data: &HomeHarbor, place: &Place, id: &str) -> f32 {
        self.amount_in(data, place, id, 0)
    }

    /// How much a window shows; below 0: unknown.
    pub fn shown_amount(&self, data: &HomeHarbor, place: &Place, id: &str) -> f32 {
        self.find(data, id)
            .map_or(-1.0, |i| self.true_amount(data, place, i, 0))
    }

    fn amount_in(&self, data: &HomeHarbor, place: &Place, id: &str, depth: u32) -> f32 {
        let Some(i) = self.find(data, id) else {
            tracing::debug!("no resource \"{id}\" at a {}", place.location_type);
            return 0.0;
        };
        self.amount_at(data, place, i, depth)
    }

    pub(super) fn amount_at(&self, data: &HomeHarbor, place: &Place, i: usize, depth: u32) -> f32 {
        let amount = self.true_amount(data, place, i, depth);
        let simulated = self.held[i].limits.simulated;
        if amount < 0.0 && simulated >= 0.0 {
            simulated
        } else {
            amount
        }
    }

    fn true_amount(&self, data: &HomeHarbor, place: &Place, i: usize, depth: u32) -> f32 {
        let held = &self.held[i];
        if held.limits.fixed >= 0.0 {
            return held.limits.fixed;
        }
        let def = self.def(data, i);
        if depth > DEEPEST {
            tracing::error!("resource \"{}\" depends on itself", def.identifier);
            return 0.0;
        }
        match &def.behavior.kind {
            Kind::Simple | Kind::People { .. } | Kind::Lighting => held.own,
            Kind::Items(_) => held.items.iter().fold(0.0, |sum, i| sum + i.1),
            Kind::Furnished { .. } => held.own,
            Kind::ResearchPoints => 0.0,
            Kind::Linked(what) => match what.to_ascii_lowercase().as_str() {
                "currentpopulation" => place.population.current() as f32,
                "initialpopulation" => place.population.initial as f32,
                "basepopulation" => place.population.base as f32,
                _ => 0.0,
            },
            Kind::Missions(tag) => {
                let count = place.missions.get(&tag.to_lowercase());
                count.copied().unwrap_or(0) as f32
            }
            Kind::Facility(tags) => {
                let Some(there) = &place.facilities else {
                    return -1.0;
                };
                let count = |tag: &str| -> i32 {
                    let named = data.items.named(tag).iter();
                    named.filter_map(|i| there.get(i)).sum()
                };
                let each = tags.iter().map(|(t, each)| count(t) as f32 * each);
                each.fold(0.0, |sum, x| sum + x).max(held.limits.min)
            }
            Kind::Combined { parts, .. } => parts
                .iter()
                .filter(|p| {
                    p.location_type.is_empty() || is(&p.location_type, &place.location_type)
                })
                .map(|p| self.amount_in(data, place, &p.resource, depth + 1))
                .fold(0.0, |sum, a| sum + a),
            Kind::Variable(setters) => {
                let mut amount = 0.0;
                for setter in setters {
                    if self.hold(data, place, &setter.conditions, depth + 1) {
                        amount = self.changed(data, place, setter, amount, depth + 1);
                    }
                }
                for e in &held.effects {
                    // The smaller and the larger of both do nothing here.
                    if !matches!(e.op, Operator::Min | Operator::Max) {
                        amount = e.op.apply(amount, e.value);
                    }
                }
                amount.min(held.limits.max).max(held.limits.min)
            }
        }
    }

    /// What a change makes of an amount: never below 0, and an unknown one
    /// stays unknown.
    pub(super) fn changed(
        &self,
        data: &HomeHarbor,
        place: &Place,
        change: &Change,
        amount: f32,
        depth: u32,
    ) -> f32 {
        if amount < 0.0 {
            return amount;
        }
        let steps = change.steps.iter();
        steps
            .fold(amount, |a, (op, operand)| {
                op.apply(a, self.value(data, place, operand, depth))
            })
            .max(0.0)
    }

    fn value(&self, data: &HomeHarbor, place: &Place, operand: &Operand, depth: u32) -> f32 {
        match operand {
            Operand::Number(n) => *n,
            Operand::Resource(id) => self.amount_in(data, place, id, depth),
        }
    }

    pub(super) fn hold(
        &self,
        data: &HomeHarbor,
        place: &Place,
        c: &Conditions,
        depth: u32,
    ) -> bool {
        let mut each = c.list.iter().map(|c| self.holds(data, place, c, depth));
        c.list.is_empty()
            || match c.op {
                LogicOp::And => each.all(|x| x),
                LogicOp::Or => each.any(|x| x),
            }
    }

    fn holds(&self, data: &HomeHarbor, place: &Place, c: &Condition, depth: u32) -> bool {
        self.holds_with(data, place, c, (self, place), depth)
    }

    /// Whether a condition holds between this outpost and the destination of
    /// a mission.
    pub fn holds_between(
        &self,
        data: &HomeHarbor,
        place: &Place,
        c: &Condition,
        there: (&Self, &Place),
    ) -> bool {
        self.holds_with(data, place, c, there, 0)
    }

    fn holds_with(
        &self,
        data: &HomeHarbor,
        place: &Place,
        c: &Condition,
        there: (&Self, &Place),
        depth: u32,
    ) -> bool {
        let here = (self, place);
        let of = if c.of_destination { there } else { here };
        let with = if c.with_destination { there } else { here };
        match &c.subject {
            Subject::Indicator(id) => (c.op == CompareOp::Equals) == with.0.is_on(data, id),
            Subject::Amount {
                resource,
                with: operand,
            } => {
                // A resource that is not there compares with nothing.
                let Some(i) = of.0.find(data, resource) else {
                    return false;
                };
                if let Operand::Resource(id) = operand
                    && !with.0.has(data, id)
                {
                    return false;
                }
                c.op.numbers(
                    of.0.amount_at(data, of.1, i, depth),
                    with.0.value(data, with.1, operand, depth),
                )
            }
        }
    }

    /// Whether a status indicator was on at the last look.
    pub fn is_on(&self, data: &HomeHarbor, id: &str) -> bool {
        self.indicators(data)
            .any(|(indicator, on)| on && is(&indicator.identifier, id))
    }

    /// Every status indicator, and whether it was on at the last look.
    pub fn indicators<'a>(
        &'a self,
        data: &'a HomeHarbor,
    ) -> impl Iterator<Item = (&'a Indicator, bool)> {
        self.held.iter().flat_map(|h| {
            let all = &data.resources[h.def].behavior.indicators;
            all.iter().zip(h.on.iter().copied())
        })
    }

    /// Looks again which status indicators are on. Some depend on others:
    /// after greater changes look twice.
    pub fn look(&mut self, data: &HomeHarbor, place: &Place) {
        for i in 0..self.held.len() {
            self.look_at(data, place, i);
        }
    }

    fn look_at(&mut self, data: &HomeHarbor, place: &Place, i: usize) {
        for (k, indicator) in self.def(data, i).behavior.indicators.iter().enumerate() {
            let types = &indicator.location_types;
            let here = types.is_empty() || types.iter().any(|t| is(t, &place.location_type));
            self.held[i].on[k] = here && self.hold(data, place, &indicator.conditions, 0);
        }
    }

    /// Sets a resource. A true amount that is still unknown stays so.
    pub fn set(&mut self, data: &HomeHarbor, place: &mut Place, id: &str, amount: f32) {
        let Some(i) = self.find(data, id) else {
            tracing::warn!("no resource \"{id}\" at a {}", place.location_type);
            return;
        };
        if self.is_readonly(data, i) {
            tracing::warn!("resource \"{id}\" cannot be set");
            return;
        }
        self.set_at(data, place, i, amount);
        self.look_at(data, place, i);
    }

    /// Adds to a resource; returns what did not fit.
    pub fn add(&mut self, data: &HomeHarbor, place: &mut Place, id: &str, amount: f32) -> f32 {
        match self.find(data, id) {
            Some(i) if !self.is_readonly(data, i) => self.add_at(data, place, i, amount),
            _ => amount,
        }
    }

    fn add_at(&mut self, data: &HomeHarbor, place: &mut Place, i: usize, amount: f32) -> f32 {
        let wanted = self.amount_at(data, place, i, 0) + amount;
        self.set_at(data, place, i, wanted);
        let missing = wanted - self.amount_at(data, place, i, 0);
        if missing.abs() <= SAME { 0.0 } else { missing }
    }

    pub(super) fn set_at(&mut self, data: &HomeHarbor, place: &mut Place, i: usize, amount: f32) {
        // What stands in for an unknown amount must not become the true one.
        let limits = &self.held[i].limits;
        if limits.simulated >= 0.0 && self.true_amount(data, place, i, 0) < 0.0 {
            return;
        }
        // Beyond a limit it may stay, but not go further.
        let now = self.amount_at(data, place, i, 0);
        let amount = amount.min(limits.max.max(now)).max(limits.min.min(now));
        if self.is_readonly(data, i) {
            return;
        }
        match &self.def(data, i).behavior.kind {
            Kind::Simple => self.held[i].own = amount,
            Kind::Items(rules) => self.set_items(data, place, i, rules, amount),
            Kind::Linked(what) if is(what, "BasePopulation") => {
                place.population.base = amount.round_ties_even() as i32;
            }
            Kind::Linked(what) if is(what, "InitialPopulation") => {
                place.population.initial = amount.round_ties_even() as i32;
            }
            Kind::Combined { .. } => self.set_sum(data, place, i, amount),
            _ => {}
        }
    }

    /// Spreads a change of a sum over its parts. What does not fit into one
    /// goes to the others in the next round.
    fn set_sum(&mut self, data: &HomeHarbor, place: &mut Place, i: usize, amount: f32) {
        const ROUNDS: usize = 100;
        let Kind::Combined { parts, in_order } = &self.def(data, i).behavior.kind else {
            return;
        };
        let now = self.true_amount(data, place, i, 0);
        if same(amount, now) {
            return;
        }
        let parts: Vec<(usize, f32, bool)> = parts
            .iter()
            .filter(|p| p.location_type.is_empty() || is(&p.location_type, &place.location_type))
            .filter_map(|p| Some((self.find(data, &p.resource)?, p.ratio, p.grows)))
            .filter(|p| !self.is_readonly(data, p.0))
            .collect();
        if *in_order && amount < now {
            let mut left = now - amount;
            for &(p, _, _) in &parts {
                if left <= SAME {
                    break;
                }
                if self.amount_at(data, place, p, 0) > self.held[p].limits.min {
                    left = -self.add_at(data, place, p, -left);
                    self.settle(data, place, p);
                }
            }
        }
        for _ in 0..ROUNDS {
            let left = amount - self.true_amount(data, place, i, 0);
            if same(left, 0.0) {
                return;
            }
            let takes_part = |s: &Self, place: &Place, (p, _, grows): (usize, f32, bool)| {
                let have = s.amount_at(data, place, p, 0);
                let limits = &s.held[p].limits;
                if left > 0.0 {
                    grows && have < limits.max
                } else {
                    have > 0.0 && have > limits.min
                }
            };
            let all: f32 = parts
                .iter()
                .filter(|p| takes_part(self, place, **p))
                .map(|p| p.1)
                .sum();
            if all <= 0.0 {
                break;
            }
            for &part in &parts {
                if takes_part(self, place, part) {
                    self.add_at(data, place, part.0, left * (part.1 / all));
                    self.settle(data, place, part.0);
                }
            }
        }
        let left = amount - self.true_amount(data, place, i, 0);
        if left.abs() > 0.01 {
            let id = &self.def(data, i).identifier;
            tracing::debug!("the parts of \"{id}\" cannot take {left} more");
        }
    }

    /// Next to nothing is nothing.
    fn settle(&mut self, data: &HomeHarbor, place: &mut Place, i: usize) {
        if same(self.amount_at(data, place, i, 0), 0.0) {
            self.set_at(data, place, i, 0.0);
        }
    }

    /// The amount somebody counted in the outpost: people, light, furniture.
    pub fn measure(&mut self, data: &HomeHarbor, id: &str, amount: f32) {
        if let Some(i) = self.find(data, id)
            && matches!(
                self.def(data, i).behavior.kind,
                Kind::People { .. } | Kind::Lighting | Kind::Furnished { .. }
            )
        {
            self.held[i].own = amount;
        }
    }

    /// Changes a calculated resource for some world steps; false for
    /// another kind.
    pub fn add_effect(
        &mut self,
        data: &HomeHarbor,
        place: &Place,
        id: &str,
        (op, value): (Operator, f32),
        duration: i32,
    ) -> bool {
        let Some(i) = self.find(data, id) else {
            return false;
        };
        if !matches!(self.def(data, i).behavior.kind, Kind::Variable(_)) {
            return false;
        }
        self.held[i].effects.push(Effect {
            op,
            value,
            duration,
            timer: 0,
        });
        self.look_at(data, place, i);
        true
    }

    /// The resource whose change the log tells when `id` changes.
    pub(super) fn told(&self, data: &HomeHarbor, id: &str) -> Option<String> {
        let i = self.find(data, id)?;
        let told = self.told_as(data, i, 0).unwrap_or(i);
        Some(self.def(data, told).identifier.clone())
    }

    /// The resource a change of `i` is told as: a hidden one counts as the
    /// sum it is part of.
    pub(super) fn told_as(&self, data: &HomeHarbor, i: usize, depth: u32) -> Option<usize> {
        let log_as = &self.held[i].limits.log_as;
        if !log_as.is_empty()
            && let Some(other) = self.find(data, log_as)
        {
            return Some(other);
        }
        if !self.held[i].hidden {
            return Some(i);
        }
        let id = &self.def(data, i).identifier;
        let sum = (0..self.held.len()).find(|&s| {
            s != i
                && matches!(&self.def(data, s).behavior.kind, Kind::Combined { parts, .. }
                    if parts.iter().any(|p| is(&p.resource, id)))
        })?;
        (depth < DEEPEST)
            .then(|| self.told_as(data, sum, depth + 1))
            .flatten()
    }

    /// Applies a change if its time, chance and conditions allow it.
    fn apply(
        &mut self,
        data: &HomeHarbor,
        place: &mut Place,
        i: usize,
        change: &Change,
        step: i32,
        chance: &mut Chance<'_>,
    ) {
        if (change.interval > 0 && step % change.interval != 0)
            || change.not_at.iter().any(|t| is(t, &place.location_type))
            || chance() > change.probability
            || !self.hold(data, place, &change.conditions, 0)
        {
            return;
        }
        let before = self.amount_at(data, place, i, 0);
        let after = self.changed(data, place, change, before, 0);
        self.set_at(data, place, i, after);
        let by = self.amount_at(data, place, i, 0) - before;
        for ((id, ratio), sign) in [(&change.add_to, 1.0), (&change.take_from, -1.0)] {
            if let Some(other) = (!id.is_empty()).then(|| self.find(data, id)).flatten() {
                let now = self.amount_at(data, place, other, 0);
                self.set_at(data, place, other, now + sign * by * ratio);
            }
        }
    }

    /// Applies a change of a mission and logs it as `reason` says unless the
    /// change has a text of its own. `with` is the other end of the way.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_for_mission(
        &mut self,
        data: &HomeHarbor,
        place: &mut Place,
        id: &str,
        change: &Change,
        with: Option<usize>,
        step: i32,
        chance: &mut Chance<'_>,
    ) {
        let Some(i) = self.find(data, id) else {
            tracing::warn!("no resource \"{id}\" at a {}", place.location_type);
            return;
        };
        let told = self.told_as(data, i, 0).unwrap_or(i);
        let before = self.amount_at(data, place, told, 0);
        self.apply(data, place, i, change, step, chance);
        self.tell(data, place, (told, before), change, "CargoPaid", with, step);
    }

    #[allow(clippy::too_many_arguments)]
    fn tell(
        &mut self,
        data: &HomeHarbor,
        place: &Place,
        (i, before): (usize, f32),
        change: &Change,
        reason: &str,
        location: Option<usize>,
        step: i32,
    ) {
        if !change.logged[usize::from(!place.player_owned)] || self.held[i].hidden {
            return;
        }
        let related = &change.related;
        let related = (!related.is_empty() && self.has(data, related))
            .then(|| (related.clone(), self.amount(data, place, related)));
        let entry = Entry {
            reason: if change.log_text.is_empty() {
                Reason::General(reason.to_owned())
            } else {
                Reason::Text(change.log_text.clone())
            },
            resource: self.def(data, i).identifier.clone(),
            change: self.amount_at(data, place, i, 0) - before,
            location,
            related,
        };
        self.log.add(step, entry);
    }

    /// The world goes on by one step: every resource in turn sends its
    /// missions, looks at its indicators and changes.
    pub fn world_step(
        &mut self,
        data: &HomeHarbor,
        place: &mut Place,
        step: i32,
        chance: &mut Chance<'_>,
        send: &mut SendMission<'_>,
    ) {
        self.dice = Dice(u64::from(chance().to_bits()) ^ self.dice.0);
        for i in 0..self.held.len() {
            let def = self.held[i].def;
            let behavior = &data.resources[def].behavior;
            for trigger in &behavior.missions {
                if chance() <= trigger.probability {
                    send(self, place, def, trigger);
                }
            }
            self.look_at(data, place, i);
            let told = self.told_as(data, i, 0).unwrap_or(i);
            for change in &behavior.changes {
                let before = self.amount_at(data, place, told, 0);
                self.apply(data, place, i, change, step, chance);
                let reason = match change.source {
                    Source::Natural => "NaturalGeneration",
                    Source::SoftCap => "NaturalGenerationSoftCap",
                    Source::Related => "NaturalGenerationWithRelated",
                };
                self.tell(data, place, (told, before), change, reason, None, step);
            }
            for e in &mut self.held[i].effects {
                e.timer += 1;
            }
            self.held[i].effects.retain(|e| e.timer < e.duration);
        }
    }

    /// The tax an outpost of the player pays in this step: a mark for each
    /// unit of wealth and ten inhabitants, of at most 200 units.
    pub fn collect_tax(&mut self, data: &HomeHarbor, place: &Place, step: i32) -> i32 {
        const TAXED: f32 = 200.0;
        const INHABITANTS: f32 = 10.0;
        let [wealth, people] = ["wealth", "currentpopulation"];
        if !place.player_owned || !self.has(data, wealth) || !self.has(data, people) {
            return 0;
        }
        let taxed = self.amount(data, place, wealth).min(TAXED);
        let tax = taxed * (self.amount(data, place, people) / INHABITANTS);
        let tax = tax.floor() as i32;
        if tax <= 0 {
            return 0;
        }
        let entry = Entry {
            reason: Reason::Text("economylog.taxation".to_owned()),
            resource: wealth.to_owned(),
            change: tax as f32,
            location: None,
            related: None,
        };
        self.log.add(step, entry);
        tax
    }

    /// How the outpost's state changes prices, by the last look at its
    /// status indicators.
    pub fn market(&self, data: &HomeHarbor) -> Vec<PriceChange> {
        let on = self.indicators(data).filter(|(_, on)| *on);
        on.flat_map(|(i, _)| i.prices.iter().cloned()).collect()
    }
}

impl Held {
    fn new(data: &HomeHarbor, def: usize, place: &Place) -> Self {
        let r = &data.resources[def];
        let (limits, hidden) = r
            .behavior
            .at(&place.location_type, place.faction.as_deref());
        Self {
            def,
            limits,
            hidden: hidden.unwrap_or(r.hidden),
            own: match r.behavior.kind {
                Kind::People { .. } | Kind::Lighting => -1.0,
                _ => 0.0,
            },
            items: Vec::new(),
            effects: Vec::new(),
            on: vec![false; r.behavior.indicators.len()],
            source: None,
        }
    }

    /// The attribute the amount is saved in, and the value that is not
    /// written.
    fn saved_as(kind: &Kind) -> Option<(&'static str, f32)> {
        match kind {
            Kind::Simple => Some(("Amount", 0.0)),
            Kind::Lighting => Some(("CalculatedAmount", -1.0)),
            Kind::Furnished { .. } => Some(("CalculatedAmount", 0.0)),
            _ => None,
        }
    }

    fn read(&mut self, data: &HomeHarbor, r: &Resource, el: &Element) {
        let number = |e: &Element, name: &str| e.attr(name)?.trim().parse::<f32>().ok();
        if let Some((name, _)) = Self::saved_as(&r.behavior.kind)
            && let Some(amount) = number(el, name)
        {
            // An amount of its own keeps to the limits of the definition,
            // which the exceptions of this place change only afterwards.
            let limits = r.behavior.limits();
            self.own = if matches!(r.behavior.kind, Kind::Simple) {
                amount.min(limits.max.max(0.0)).max(limits.min.min(0.0))
            } else {
                amount
            };
        }
        let effects = el.children.iter().filter(|e| e.is("TemporaryEffect"));
        self.effects = effects
            .map(|e| Effect {
                op: Operator::parse(e.attr("op").unwrap_or("").trim()).unwrap_or(Operator::Add),
                value: number(e, "value").unwrap_or(0.0),
                duration: number(e, "duration").unwrap_or(0.0) as i32,
                timer: number(e, "timer").unwrap_or(0.0) as i32,
            })
            .collect();
        if let Kind::Items(rules) = &r.behavior.kind {
            for e in el.children.iter().filter(|e| e.is("AccumulatedItem")) {
                let id = e.attr("identifier").unwrap_or("").trim();
                let there = data.items.named(id).iter();
                let known = there
                    .copied()
                    .any(|item| !rules.is_limited() || rules.includes(&data.items, item));
                // One that no longer belongs here goes.
                if known {
                    super::items::add(&mut self.items, id, number(e, "amount").unwrap_or(1.0));
                }
            }
        }
        self.source = Self::unread(r, el);
    }

    /// What [`Self::save`] could not write by itself.
    fn unread(r: &Resource, el: &Element) -> Option<Element> {
        let items = matches!(r.behavior.kind, Kind::Items(_));
        let read = |e: &Element| e.is("TemporaryEffect") || (items && e.is("AccumulatedItem"));
        let mut attributes = el.attributes.clone();
        // It is written last where there was none.
        if let Some((name, _)) = Self::saved_as(&r.behavior.kind)
            && attributes.last().is_some_and(|(k, _)| is(k, name))
        {
            attributes.pop();
        }
        let named = matches!(&attributes[..], [(k, v)] if k == "identifier" && *v == r.identifier);
        if named && el.name == r.kind && el.children.iter().all(read) {
            return None;
        }
        Some(Element {
            name: el.name.clone(),
            attributes,
            children: el.children.iter().filter(|e| !read(e)).cloned().collect(),
            ..Element::default()
        })
    }

    fn save(&self, r: &Resource) -> Element {
        let mut out = self
            .source
            .clone()
            .unwrap_or_else(|| element(&r.kind, vec![("identifier", r.identifier.clone())]));
        if let Some((name, unsaid)) = Self::saved_as(&r.behavior.kind) {
            let at = out.attributes.iter().position(|(k, _)| is(k, name));
            match (at, self.own == unsaid) {
                (Some(k), true) => {
                    out.attributes.remove(k);
                }
                (Some(k), false) => out.attributes[k].1 = self.own.to_string(),
                (None, true) => {}
                (None, false) => out.attributes.push((name.to_owned(), self.own.to_string())),
            }
        }
        if matches!(r.behavior.kind, Kind::Items(_)) {
            out.children.retain(|e| !e.is("AccumulatedItem"));
            out.children.extend(self.items.iter().map(|(id, amount)| {
                let attributes = vec![("identifier", id.clone()), ("amount", amount.to_string())];
                element("AccumulatedItem", attributes)
            }));
        }
        out.children.retain(|e| !e.is("TemporaryEffect"));
        out.children.extend(self.effects.iter().map(|e| {
            let attributes = vec![
                ("value", e.value.to_string()),
                ("timer", e.timer.to_string()),
                ("duration", e.duration.to_string()),
                ("op", e.op.name().to_owned()),
            ];
            element("TemporaryEffect", attributes)
        }));
        out
    }
}
