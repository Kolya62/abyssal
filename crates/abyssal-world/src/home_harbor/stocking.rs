// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The goods of an outpost while the player is there: what it has lies in
//! its cabinets, and what is taken or brought changes what it has.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §15.

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::items::{Generated, ItemRules};
use abyssal_core::random::{MtRandom, value};
use abyssal_sim::sim::supplies::stock::StockItem;
use abyssal_sim::{EntityId, Simulation};

use super::items::{NOTHING, fits};
use super::log::{Entry, Reason};
use super::stock::{Place, Stock};

/// Matches original behaviour: less than this is left of nothing that is
/// used up bit by bit.
const LEAST: f32 = 0.01;

/// Goods that found no room and are not there (resource, item, number).
/// They count as if they were.
pub(super) type NoRoom = Vec<(usize, usize, i32)>;

/// An outpost with its goods.
pub(super) struct Stockroom<'a> {
    pub data: &'a HomeHarbor,
    pub sim: &'a mut Simulation,
    /// The submarine of the outpost, and all that belong to it.
    pub sub: usize,
    pub parts: &'a [usize],
}

/// What a resource says about how many of an item there should be.
#[derive(Clone, Copy)]
struct Wanted {
    /// Other resources count the same items.
    others: bool,
    /// What the player brought does not have to fit the rules.
    free: bool,
}

impl Stock {
    fn rule_of<'a>(
        &self,
        place: &Place,
        rules: &'a ItemRules,
        is: impl Fn(&Generated) -> bool,
    ) -> Option<&'a Generated> {
        let all = || rules.generated.iter().filter(|g| is(g));
        all().find(|g| fits(g, place)).or_else(|| all().next())
    }

    /// How many items named `name` resource `i` wants, with parts of one
    /// where they are used up bit by bit.
    fn wanted(&self, data: &HomeHarbor, place: &Place, i: usize, name: &str, w: Wanted) -> f32 {
        let Some((rules, _)) = self.item_rules(data, i) else {
            return 0.0;
        };
        let held = &self.held[i];
        let whole = !(held.limits.deplete && held.limits.deplete_gradually);
        self.wanted_as(data, place, i, name, w, rules, whole)
    }

    #[allow(clippy::too_many_arguments)]
    fn wanted_as(
        &self,
        data: &HomeHarbor,
        place: &Place,
        i: usize,
        name: &str,
        w: Wanted,
        rules: &ItemRules,
        whole: bool,
    ) -> f32 {
        let held = &self.held[i];
        let own = held.items.iter().find(|x| x.0.eq_ignore_ascii_case(name));
        let mut n = own.map_or(0.0, |x| x.1) * held.limits.item_ratio;
        if whole {
            n = n.floor();
        }
        let named = |g: &Generated| g.items.item.eq_ignore_ascii_case(name);
        if let Some(g) = self.rule_of(place, rules, named)
            && !w.free
            && (fits(g, place) || !place.player_owned)
        {
            if self.amount_at(data, place, i, 0) < g.threshold {
                return 0.0;
            }
            if !place.player_owned {
                n = n.min(g.max_count as f32);
            }
        }
        if w.others {
            let mut elsewhere = 0.0;
            for &item in data.items.named(name) {
                let id = data.items.identifier(item);
                let most = (0..self.held.len())
                    .filter(|&k| k != i)
                    .filter(|&k| {
                        self.held[k]
                            .items
                            .iter()
                            .any(|x| x.0.eq_ignore_ascii_case(id))
                    })
                    .filter_map(|k| {
                        let (rules, _) = self.item_rules(data, k)?;
                        let w = Wanted { others: false, ..w };
                        Some(self.wanted_as(data, place, k, id, w, rules, whole))
                    })
                    .fold(0.0, f32::max);
                elsewhere += most;
            }
            n = n.max(elsewhere);
        }
        n
    }
}

/// Whether an item is of an item resource.
fn belongs(data: &HomeHarbor, rules: &ItemRules, item: usize) -> bool {
    rules.allowed.iter().any(|s| data.items.matches(item, s))
        || rules
            .generated
            .iter()
            .any(|g| data.items.matches(item, &g.items))
}

/// The item resources in the order in which they place their items.
fn in_order(data: &HomeHarbor, stock: &Stock) -> Vec<usize> {
    let mut all: Vec<usize> = (0..stock.held.len())
        .filter(|&i| stock.item_rules(data, i).is_some())
        .collect();
    all.sort_by_key(|&i| stock.def(data, i).spawn_order);
    all
}

impl Stockroom<'_> {
    fn goods(&self) -> Vec<StockItem> {
        self.sim.stock_items(self.parts)
    }

    /// The rank of goods for a resource: what is in a container that must
    /// not get empty goes last.
    fn rank(&self, rules: &ItemRules, item: &StockItem) -> u8 {
        let spare = data_named(self.data, &rules.spare);
        match item.container {
            Some(c) if spare.contains(&c) => 0,
            _ => item.rank,
        }
    }

    /// Makes the goods match what the outpost has. Returns what found no
    /// room.
    pub fn fill(&mut self, stock: &Stock, place: &Place, rng: &mut MtRandom) -> NoRoom {
        let data = self.data;
        let mut no_room = NoRoom::new();
        let mut goods = self.goods();
        let order = in_order(data, stock);
        for &i in &order {
            let Some((rules, _)) = stock.item_rules(data, i) else {
                continue;
            };
            if self.fill_one(stock, place, i, rules, &mut goods, &mut no_room, rng) {
                goods = self.goods();
            }
        }
        for &i in &order {
            if let Some((rules, _)) = stock.item_rules(data, i)
                && !rules.spare.is_empty()
            {
                self.fill_empty(stock, i, rules);
            }
        }
        no_room
    }

    /// One resource; true when items came or went.
    #[allow(clippy::too_many_arguments)]
    fn fill_one(
        &mut self,
        stock: &Stock,
        place: &Place,
        i: usize,
        rules: &ItemRules,
        goods: &mut Vec<StockItem>,
        no_room: &mut NoRoom,
        rng: &mut MtRandom,
    ) -> bool {
        let data = self.data;
        let held = &stock.held[i];
        let deplete = held.limits.deplete;
        let gradual = deplete && held.limits.deplete_gradually;
        let mut names: Vec<&str> = held.items.iter().map(|x| x.0.as_str()).collect();
        // Items there should be none of.
        let mut present: Vec<usize> = goods.iter().map(|g| g.prefab).collect();
        present.sort_unstable();
        present.dedup();
        for item in present {
            let covered = names.iter().any(|n| data_named(data, n).contains(&item));
            if !covered && belongs(data, rules, item) {
                names.push(data.items.identifier(item));
            }
        }
        let mut changed = false;
        let mut to_add: Vec<(i32, &str, f32, Option<&Generated>)> = Vec::new();
        for name in names {
            let of = data_named(data, name);
            let mut here: Vec<StockItem> = goods
                .iter()
                .filter(|g| of.contains(&g.prefab) && !(deplete && g.condition <= 0.0))
                .copied()
                .collect();
            here.sort_by_key(|g| std::cmp::Reverse(self.rank(rules, g)));
            let share = |g: &StockItem| g.condition.clamp(0.0, 1.0);
            let mut there = if gradual {
                here.iter().map(share).sum::<f32>()
            } else {
                here.len() as f32
            };
            let wanted = |free| stock.wanted(data, place, i, name, Wanted { others: true, free });
            let most = wanted(place.player_owned);
            if gradual && there > most + NOTHING {
                here.sort_by(|a, b| {
                    let rank = |g| std::cmp::Reverse(self.rank(rules, g));
                    rank(a).cmp(&rank(b)).then(share(a).total_cmp(&share(b)))
                });
                let mut left = there - most;
                for g in &here {
                    if left <= NOTHING {
                        break;
                    }
                    let now = share(g);
                    let mut new = now - now.min(left);
                    if new < LEAST {
                        new = 0.0;
                    }
                    self.set_condition(g.id, new, goods);
                    left -= now - new;
                    there -= now - new;
                }
            } else if !gradual {
                let too_many = (there - most.floor()).max(0.0) as usize;
                for g in here.iter().take(too_many) {
                    if deplete {
                        self.set_condition(g.id, 0.0, goods);
                    } else {
                        self.sim.take_stock_item(g.id, self.parts);
                        goods.retain(|x| x.id != g.id);
                        changed = true;
                    }
                }
            }
            if !held.items.iter().any(|x| x.0 == name) {
                continue;
            }
            let mut missing = (wanted(false) - there).max(0.0);
            let mut last = 1.0;
            if gradual {
                let mut part = missing - (missing + NOTHING).floor();
                if part >= LEAST {
                    // What is begun is topped up first, the fullest before.
                    let mut begun: Vec<StockItem> = goods
                        .iter()
                        .filter(|g| of.contains(&g.prefab) && g.condition > 0.0)
                        .filter(|g| share(g) < 1.0)
                        .copied()
                        .collect();
                    begun.sort_by(|a, b| share(b).total_cmp(&share(a)));
                    for g in begun {
                        if part <= NOTHING {
                            break;
                        }
                        let new = (share(&g) + part).min(1.0);
                        part -= new - share(&g);
                        self.set_condition(g.id, new, goods);
                    }
                }
                missing = (missing + NOTHING).floor();
                if part >= LEAST {
                    missing += 1.0;
                    last = part;
                }
            }
            if missing >= 1.0 {
                match data.items.exact(name) {
                    Some(item) => {
                        let is = |g: &Generated| data.items.matches(item, &g.items);
                        let rule = stock.rule_of(place, rules, is);
                        to_add.push((missing as i32, name, last, rule));
                    }
                    None => tracing::error!("goods \"{name}\" are no item"),
                }
            }
        }
        to_add.sort_by_key(|a| std::cmp::Reverse(a.3.map_or(0, |g| g.priority)));
        let mut new: Vec<EntityId> = Vec::new();
        for (n, name, last, rule) in to_add {
            changed = true;
            let items = self.sim.add_stock(self.sub, name, n);
            if last < 1.0
                && let Some(&id) = items.last()
            {
                self.set_condition(id, last, goods);
            }
            if let Some(g) = rule.filter(|g| g.condition != [1.0; 2] && !deplete) {
                let [a, b] = g.condition;
                for &id in &items {
                    let c = a.min(b) + (a - b).abs() * value(rng);
                    self.set_condition(id, c, goods);
                }
            }
            let keep = rule.is_none_or(|g| g.without_room);
            let (loose, mut put): (Vec<EntityId>, Vec<EntityId>) = items
                .into_iter()
                .partition(|&id| !keep && self.sim.is_loose(id));
            // Those that could not be made at all found no room either.
            let missing = n - put.len() as i32;
            for id in loose {
                self.sim.remove_item(id);
            }
            if missing > 0
                && let Some(item) = data.items.exact(name)
            {
                no_room.push((stock.held[i].def, item, missing));
            }
            new.append(&mut put);
        }
        // Tanks go into the suits and tools that came with them.
        for &id in &new {
            self.sim.nest_stock_item(id, &new);
        }
        changed
    }

    fn set_condition(&mut self, id: EntityId, share: f32, goods: &mut [StockItem]) {
        let max = self.sim.item_max_condition(id).unwrap_or(100.0);
        self.sim.set_item_condition(id, max * share);
        if let Some(g) = goods.iter_mut().find(|g| g.id == id) {
            g.condition = share;
        }
    }

    /// Puts something into containers that must not be empty.
    fn fill_empty(&mut self, stock: &Stock, i: usize, rules: &ItemRules) {
        let deplete = stock.held[i].limits.deplete;
        let spare = data_named(self.data, &rules.spare);
        let empty: Vec<EntityId> = self
            .goods()
            .iter()
            .filter(|g| spare.contains(&g.prefab) && self.sim.is_empty_container(g.id))
            .map(|g| g.id)
            .collect();
        for container in empty {
            let goods = self.goods();
            let fitting = goods.iter().filter(|g| {
                belongs(self.data, rules, g.prefab) && !(deplete && g.condition <= 0.0)
            });
            // The first of those that are put away worst.
            let best = fitting.rev().max_by_key(|g| self.rank(rules, g));
            if let Some(id) = best.map(|g| g.id) {
                self.sim.put_into(container, id);
            }
        }
    }

    /// Makes what the outpost has match its goods: the player took some, or
    /// brought others.
    pub fn count(&mut self, stock: &mut Stock, place: &Place, no_room: &NoRoom, log: Option<i32>) {
        let data = self.data;
        let goods = self.goods();
        for i in in_order(data, stock) {
            let Some((rules, worth)) = stock.item_rules(data, i) else {
                continue;
            };
            let limits = &stock.held[i].limits;
            let (ratio, deplete) = (limits.item_ratio, limits.deplete);
            let gradual = deplete && limits.deplete_gradually;
            let any = rules.allowed.is_empty() && rules.generated.is_empty();
            let mut now: Vec<(String, f32)> = stock.held[i]
                .items
                .iter()
                .map(|x| (x.0.clone(), 0.0))
                .collect();
            let kept = now.len();
            let mut add = |item: usize, n: f32| {
                let id = data.items.identifier(item);
                let known = now.iter_mut().find(|x| x.0.eq_ignore_ascii_case(id));
                match known {
                    Some(x) if any || belongs(data, rules, item) => x.1 += n * worth,
                    None if belongs(data, rules, item) => now.push((id.to_owned(), n * worth)),
                    _ => {}
                }
            };
            for g in goods.iter().filter(|g| !deplete || g.condition > 0.0) {
                add(g.prefab, if gradual { g.condition.min(1.0) } else { 1.0 });
            }
            for &(_, item, n) in no_room.iter().filter(|r| r.0 == stock.held[i].def) {
                add(item, n as f32);
            }
            let told = stock.told_as(data, i, 0).unwrap_or(i);
            let before = stock.amount_at(data, place, told, 0);
            for (k, (id, n)) in now.into_iter().enumerate() {
                let old = if k < kept {
                    stock.held[i].items[k].1
                } else {
                    0.0
                };
                let differs = if gradual {
                    (old - n).abs() > NOTHING
                } else {
                    (old * ratio).floor() as i32 != (n * ratio).floor() as i32
                };
                if !differs {
                    continue;
                }
                match stock.held[i].items.get_mut(k).filter(|_| k < kept) {
                    Some(x) => x.1 = n,
                    None => stock.held[i].items.push((id, n)),
                }
            }
            if let Some(step) = log {
                let entry = Entry {
                    reason: Reason::General("PlayerResourceTransfer".to_owned()),
                    resource: stock.def(data, told).identifier.clone(),
                    change: stock.amount_at(data, place, told, 0) - before,
                    location: Some(place.index),
                    related: None,
                };
                stock.log.add(step, entry);
            }
        }
    }
}

fn data_named<'a>(data: &'a HomeHarbor, name: &str) -> &'a [usize] {
    if name.is_empty() {
        &[]
    } else {
        data.items.named(name)
    }
}
