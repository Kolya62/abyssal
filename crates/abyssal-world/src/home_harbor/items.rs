// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which items the amount of a resource stands for. Amounts of items are
//! told in units of the resource: one item is 1 ÷ its `itemratio`.
//! Rules: `docs/specs/home-harbor/02-resources.md` §8.

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::economy::Kind;
use abyssal_content::home_harbor::items::{Generated, ItemRules};

use super::stock::{Place, Stock};

/// Less than this is nothing.
pub(super) const NOTHING: f32 = 0.001;
const ROUNDS: usize = 100;

/// Adds to the amount of an item.
pub(super) fn add(items: &mut Vec<(String, f32)>, id: &str, amount: f32) {
    match items.iter_mut().find(|i| i.0.eq_ignore_ascii_case(id)) {
        Some(item) => item.1 += amount,
        None => items.push((id.to_owned(), amount)),
    }
}

fn of(items: &[(String, f32)], id: &str) -> f32 {
    let found = items.iter().find(|i| i.0.eq_ignore_ascii_case(id));
    found.map_or(0.0, |i| i.1)
}

fn between(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Stock {
    /// The rules of an item resource, and how much one item is worth.
    pub(super) fn item_rules<'a>(
        &self,
        data: &'a HomeHarbor,
        i: usize,
    ) -> Option<(&'a ItemRules, f32)> {
        match &self.def(data, i).behavior.kind {
            Kind::Items(rules) => Some((rules, 1.0 / self.held[i].limits.item_ratio)),
            _ => None,
        }
    }

    /// How much of resource `i` the items with this identifier or tag are.
    pub(super) fn items_at(&self, data: &HomeHarbor, i: usize, name: &str) -> f32 {
        let items = &self.held[i].items;
        let others = data
            .items
            .named(name)
            .iter()
            .map(|&k| data.items.identifier(k));
        let others = others.filter(|id| !id.eq_ignore_ascii_case(name));
        of(items, name) + others.map(|id| of(items, id)).sum::<f32>()
    }

    /// How many items with one of these names there are, in whichever
    /// resource counts most of them.
    pub fn count_items<'a>(
        &self,
        data: &HomeHarbor,
        names: impl Iterator<Item = &'a str> + Clone,
    ) -> f32 {
        (0..self.held.len())
            .filter_map(|i| {
                let (_, worth) = self.item_rules(data, i)?;
                let amount: f32 = names.clone().map(|n| self.items_at(data, i, n)).sum();
                Some(amount / worth)
            })
            .fold(0.0, f32::max)
    }

    /// The items an item resource stands for, with their number.
    pub fn items<'a>(
        &'a self,
        data: &HomeHarbor,
        id: &str,
    ) -> impl Iterator<Item = (&'a str, f32)> + use<'a> {
        let i = self.find(data, id);
        let held = i.map(|i| &self.held[i]);
        held.into_iter().flat_map(|h| {
            let ratio = h.limits.item_ratio;
            // Used up in another resource, an item stays here with nothing.
            let there = h.items.iter().filter(|x| x.1 >= NOTHING);
            there.map(move |(id, a)| (id.as_str(), a * ratio))
        })
    }

    /// Changes the amount of an item resource by items that come and go.
    pub(super) fn set_items(
        &mut self,
        data: &HomeHarbor,
        place: &Place,
        i: usize,
        rules: &ItemRules,
        amount: f32,
    ) {
        let worth = 1.0 / self.held[i].limits.item_ratio;
        let sum = |s: &Self| s.held[i].items.iter().map(|x| x.1).sum::<f32>();
        let by = amount - sum(self);
        if by.abs() <= 0.0001 {
            return;
        }
        let grows = by > 0.0;
        let candidates: Vec<&Generated> = rules
            .generated
            .iter()
            .filter(|g| amount >= g.threshold && fits(g, place))
            .collect();
        let ratios: f32 = candidates.iter().map(|g| g.ratio).sum();
        if ratios > 0.0 {
            // One item after the other, so that a small change does not
            // leave a bit of everything.
            let mut left = by.abs();
            let gradual = {
                let limits = &self.held[i].limits;
                limits.deplete && limits.deplete_gradually
            };
            for _ in 0..(left / worth).max(1.0).ceil() as usize {
                let begun = |g: &&&Generated| {
                    let part = self.items_at(data, i, &g.items.item).rem_euclid(worth);
                    part > NOTHING && part < worth - NOTHING
                };
                let some_begun = gradual && !grows && candidates.iter().any(|g| begun(&g));
                let now: Vec<&Generated> = candidates
                    .iter()
                    .filter(|g| !some_begun || begun(g))
                    .copied()
                    .collect();
                let total = self.amount_at(data, place, i, 0);
                let weights: Vec<f32> = now
                    .iter()
                    .map(|g| {
                        let have = self.items_at(data, i, &g.items.item);
                        // What is begun is finished first.
                        let part = have.floor().rem_euclid(worth) / worth;
                        let weight = g.ratio * between(0.1, 1.0, part);
                        let most = if place.player_owned {
                            i32::MAX
                        } else {
                            g.max_count
                        };
                        let wanted = (total / ratios * g.ratio).min(most as f32);
                        if wanted <= 0.0 {
                            return weight;
                        }
                        let full = (have / wanted).clamp(0.0, 1.0);
                        weight
                            * if grows {
                                between(1.0, 0.01, full)
                            } else {
                                between(0.01, 1.0, full)
                            }
                    })
                    .collect();
                let Some(k) = self.dice.pick(&weights) else {
                    break;
                };
                let name = &now[k].items.item;
                let mut change = worth.min(left);
                if grows {
                    self.change_items(data, i, name, change);
                } else {
                    change = change.min(self.items_at(data, i, name));
                    self.change_items(data, i, name, -change);
                }
                left -= change;
            }
        }
        // Items that count but never appear go in proportion.
        for _ in 0..ROUNDS {
            let total = sum(self);
            let excess = total - amount;
            if excess <= NOTHING || total <= NOTHING {
                break;
            }
            for (id, have) in self.held[i].items.clone() {
                if have > 0.0 {
                    self.change_items(data, i, &id, -excess * have / total);
                }
            }
        }
        self.held[i].items.retain(|x| x.1 >= NOTHING);
    }

    /// Adds items with an identifier or tag to an item resource, or takes
    /// them away; nothing if the resource does not take them.
    pub(super) fn change_items(&mut self, data: &HomeHarbor, i: usize, name: &str, by: f32) {
        let Some((rules, _)) = self.item_rules(data, i) else {
            return;
        };
        let takes = |k: &usize| !rules.is_limited() || rules.includes(&data.items, *k);
        // An item with exactly this name comes alone, not with its likes.
        let exact = data.items.exact(name).filter(|k| by > 0.0 && takes(k));
        let items: Vec<usize> = match exact {
            Some(k) => vec![k],
            None => {
                let named = data.items.named(name).iter().copied();
                named.filter(takes).collect()
            }
        };
        self.change_some(data, i, &items, by);
    }

    /// As [`Stock::change_items`], with items that are known.
    pub(super) fn change_some(&mut self, data: &HomeHarbor, i: usize, items: &[usize], by: f32) {
        if by.abs() <= 0.0001 {
            return;
        }
        let Some((_, worth)) = self.item_rules(data, i) else {
            return;
        };
        match items {
            [] => {
                let id = &self.def(data, i).identifier;
                tracing::warn!("resource \"{id}\" does not take these items");
                return;
            }
            [one] => {
                self.change_one(data, i, *one, by);
                return;
            }
            _ => {}
        }
        let mut left = self.finish_begun(data, i, items, by, worth);
        for _ in 0..ROUNDS.max((left.abs() / worth).ceil() as usize) {
            if left.abs() <= NOTHING {
                break;
            }
            let (item, change) = if left > 0.0 {
                let k = (self.dice.roll() * items.len() as f32) as usize;
                (items[k.min(items.len() - 1)], left.min(worth))
            } else {
                // The one with the least of its last item left.
                let have = |k: usize| of(&self.held[i].items, data.items.identifier(k));
                let there = items.iter().copied().filter(|&k| have(k) > 0.0);
                let least = there.min_by(|&a, &b| {
                    let part = |k| have(k).rem_euclid(worth);
                    part(a).total_cmp(&part(b))
                });
                let Some(k) = least else {
                    break;
                };
                (k, left.max(-have(k)))
            };
            self.change_one(data, i, item, change);
            left -= change;
        }
        self.held[i].items.retain(|x| x.1 >= NOTHING);
    }

    /// Fills up or uses up items that are begun; returns what is left.
    fn finish_begun(
        &mut self,
        data: &HomeHarbor,
        i: usize,
        items: &[usize],
        mut left: f32,
        worth: f32,
    ) -> f32 {
        let grows = left > 0.0;
        let mut begun: Vec<(usize, f32)> = items
            .iter()
            .filter_map(|&k| {
                let have = of(&self.held[i].items, data.items.identifier(k));
                let part = have.floor().rem_euclid(worth);
                let needs = if grows { worth - part } else { part };
                (part > 0.0001 && worth - part > NOTHING).then_some((k, needs))
            })
            .collect();
        begun.sort_by(|a, b| {
            if grows {
                b.1.total_cmp(&a.1)
            } else {
                a.1.total_cmp(&b.1)
            }
        });
        for (k, needs) in begun {
            let change = if grows {
                left.min(needs)
            } else {
                left.max(-needs)
            };
            self.change_one(data, i, k, change);
            left -= change;
            if left.abs() <= NOTHING {
                break;
            }
        }
        left
    }

    /// Changes one item; every resource that counts it follows.
    fn change_one(&mut self, data: &HomeHarbor, i: usize, item: usize, by: f32) {
        let id = data.items.identifier(item);
        let now = (of(&self.held[i].items, id) + by).max(0.0);
        let number = now * self.held[i].limits.item_ratio;
        for k in 0..self.held.len() {
            let Some((rules, worth)) = self.item_rules(data, k) else {
                continue;
            };
            let items = &mut self.held[k].items;
            match items.iter_mut().find(|x| x.0.eq_ignore_ascii_case(id)) {
                Some(there) => there.1 = if k == i { now } else { number * worth },
                None if k == i => items.push((id.to_owned(), now)),
                None if now > 0.0 && rules.includes(&data.items, item) => {
                    items.push((id.to_owned(), number * worth));
                }
                None => {}
            }
        }
    }
}

/// Whether items appear at a place.
pub(super) fn fits(g: &Generated, place: &Place) -> bool {
    let faction = place.faction.as_deref().unwrap_or("None");
    let among = |list: &[String]| list.iter().any(|f| f.eq_ignore_ascii_case(faction));
    (g.factions.is_empty() || among(&g.factions))
        && !among(&g.not_factions)
        && (g.biome.is_empty() || g.biome.eq_ignore_ascii_case(&place.biome))
}
