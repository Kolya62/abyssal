// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the DLC keeps of each location on the map: whose the outpost is, its
//! resources, its generators and its log.
//! Rules: `docs/specs/home-harbor/01-data-and-saves.md` §7,
//! `02-resources.md` §5.

use std::cell::RefCell;

use abyssal_core::collections::HashMap;
use abyssal_core::random::{MtRandom, value};
use abyssal_xml::format::{bool_x, float_x};
use abyssal_xml::{Element, RawElement, values};

use super::animals::{self, Creatures};
use super::building::{self, Building};
use super::dwellers::{self, Dwellers};
use super::generators::{Generator, Less};
use super::log::{Entry, Log, Reason};
use super::orders::{self, Orders};
use super::sending::{Campaign, Hostile, Sender};
use super::stock::{Place, Population, Stock};
use crate::map::content::OutpostTeam;
use crate::map::model::KilledCharacter;
use crate::map::save::{Out, cut};
use crate::map::{CampaignMap, Location, MapContent};

/// The element in a save.
pub(crate) const ELEMENT: &str = "PersistentOutpostData";

/// The DLC's data of a location.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outpost {
    /// The outpost is the player's.
    pub player_owned: bool,
    /// The faction it was taken from; empty: it was not conquered.
    pub conquered_from: String,
    /// The end of a map shortcut.
    pub has_shortcut: bool,
    /// The location type before the player had it.
    pub original_type: String,
    /// Wealth from what the player bought during this visit.
    pub pending_wealth: f32,
    /// Marks in the outpost's own wallet.
    pub wallet: i32,
    /// The world step of the last visit.
    pub last_visit: i32,
    /// World steps since the visit before this one.
    pub steps_away: i32,
    /// Its resources; none where nobody trades.
    pub stock: Option<Stock>,
    /// The location type the resources were made for.
    made_for: String,
    /// Its devices (index into the item catalog) and their number; `None`:
    /// nobody has looked.
    pub devices: Option<HashMap<usize, i32>>,
    /// Its generators.
    pub generators: Vec<Generator>,
    /// Goods that found no room in the outpost the player is at.
    pub(super) no_room: super::stocking::NoRoom,
    /// The player was there in the round that has just ended.
    pub just_left: bool,
    /// The people of the player's outpost.
    pub dwellers: Dwellers,
    /// Pets, farm animals and whatever else lives there.
    pub creatures: Creatures,
    /// Modules that are to come and to go.
    pub orders: Orders,
    /// How the player's outpost is built.
    pub building: Option<Building>,
    /// The element it was loaded from, without what stands above.
    source: Option<RawElement>,
}

/// Whether outposts of this type have resources.
fn has_stock(content: &MapContent, location_type: &str) -> bool {
    let of_type = content.location_type(location_type);
    of_type.is_some_and(|t| t.has_outpost && t.outpost_team != OutpostTeam::None && t.has_resources)
}

pub(super) fn raw(el: &Element) -> RawElement {
    let mut out = RawElement::new(&el.name);
    for (name, value) in &el.attributes {
        out.set_attr(name, value.as_str());
    }
    for child in &el.children {
        out.push(raw(child));
    }
    out
}

impl Outpost {
    fn new(content: &MapContent, loc: &mut Location, index: usize) -> Self {
        let mut out = Self::default();
        out.make_stock(content, loc, index);
        out
    }

    /// Resources as nobody has touched them yet.
    fn make_stock(&mut self, content: &MapContent, loc: &mut Location, index: usize) {
        let log = self.stock.take().map(|s| s.log);
        self.made_for.clone_from(&loc.location_type);
        if has_stock(content, &loc.location_type) {
            let mut place = self.place(content, loc, index);
            let data = &content.home_harbor;
            let mut stock = Stock::new(data, &mut place, &loc.name_identifier, loc.position);
            stock.log = log.unwrap_or_default();
            self.stock = Some(stock);
            self.keep_place(loc, &place);
        }
    }

    /// Reads the saved element of a location.
    pub(crate) fn read(
        content: &MapContent,
        loc: &mut Location,
        index: usize,
        mut el: RawElement,
        errors: &mut Vec<String>,
    ) -> Self {
        let data = &content.home_harbor;
        let stock = cut(&mut el, |e| e.is("ResourceManager"));
        let generators = cut(&mut el, |e| e.is("ResourceGenerator"));
        let devices = cut(&mut el, |e| e.is("OutpostFacilityManager"));
        let logs = cut(&mut el, |e| e.is("Logs"));
        let built = cut(&mut el, |e| e.is(building::ELEMENT));
        let ordered = cut(&mut el, |e| e.is(orders::ELEMENT));
        let people = cut(&mut el, |e| e.is(dwellers::ELEMENT));
        let beasts = cut(&mut el, |e| e.is(animals::ELEMENT));
        let text = |name: &str| el.attr(name).unwrap_or("").trim().to_owned();
        let truth = |name: &str| values::parse_bool(&text(name)).unwrap_or(false);
        let int = |name: &str| values::parse_i32(&text(name)).unwrap_or(0);
        let mut out = Self {
            player_owned: truth("isplayerowned"),
            conquered_from: text("conqueredfromfaction"),
            has_shortcut: truth("hasshortcut"),
            original_type: text("originallocationtype"),
            pending_wealth: text("pendingwealthgaintolog").parse().unwrap_or(0.0),
            wallet: int("outpostwalletbalance").max(0),
            last_visit: int("worldsteponlastvisit"),
            steps_away: 0,
            just_left: false,
            stock: None,
            made_for: loc.location_type.clone(),
            devices: devices.first().map(|e| {
                let mut found = HashMap::default();
                for (_, item) in e.elements() {
                    let id = item.attr("identifier").unwrap_or("").trim();
                    let count = item.attr("count").and_then(|c| c.trim().parse().ok());
                    if let Some(i) = data.items.exact(id) {
                        found.insert(i, count.unwrap_or(0));
                    }
                }
                found
            }),
            generators: generators
                .iter()
                .map(|e| {
                    let find = |o: &_| content.generator(o);
                    Generator::load(&e.to_element(), &find, errors)
                })
                .collect(),
            orders: Orders::read(&el, &ordered),
            dwellers: people
                .into_iter()
                .next()
                .map_or_else(Dwellers::default, |e| Dwellers::read(e, errors)),
            creatures: { beasts.into_iter().next() }
                .map_or_else(Creatures::default, |e| Creatures::read(e, errors)),
            building: built.into_iter().next().map(Building::new),
            source: Some(el),
            no_room: Vec::new(),
        };
        // Matches original behaviour: an old version of the DLC could make a
        // stand-in for an unknown population the true one.
        if !out.player_owned && loc.initial_population < 0 && loc.base_population >= 0 {
            loc.base_population = -1;
        }
        if let Some(e) = stock.first() {
            let place = out.place(content, loc, index);
            let mut stock = Stock::load(data, &place, &e.to_element(), errors);
            if let Some(logs) = logs.first() {
                stock.log = Log::load(&logs.to_element());
            }
            out.stock = Some(stock);
        }
        out
    }

    /// The element for the save.
    pub(crate) fn write(&self, content: &MapContent) -> RawElement {
        let data = &content.home_harbor;
        let mut o = Out::new(self.source.as_ref(), ELEMENT);
        let boolean = |o: &mut Out, name: &str, v: bool| {
            if v {
                o.boolean(name, true, bool_x);
            } else {
                o.remove(name);
            }
        };
        boolean(&mut o, "IsPlayerOwned", self.player_owned);
        boolean(&mut o, "HasShortcut", self.has_shortcut);
        for (name, v) in [
            ("ConqueredFromFaction", &self.conquered_from),
            ("OriginalLocationType", &self.original_type),
        ] {
            if v.is_empty() {
                o.remove(name);
            } else {
                o.str(name, v);
            }
        }
        for (name, v) in [
            ("OutpostWalletBalance", self.wallet),
            ("WorldStepOnLastVisit", self.last_visit),
        ] {
            if v == 0 {
                o.remove(name);
            } else {
                o.int(name, i64::from(v));
            }
        }
        if self.pending_wealth == 0.0 {
            o.remove("PendingWealthGainToLog");
        } else {
            o.float("PendingWealthGainToLog", self.pending_wealth, float_x);
        }
        let (name, gone) = self.orders.removals_text();
        if o.el.attr(name) != Some(gone.as_str()) {
            o.str(name, &gone);
        }
        let mut fresh = self.orders.write();
        let built = self.building.as_ref().filter(|_| self.player_owned);
        fresh.extend(built.and_then(Building::element));
        if self.player_owned {
            fresh.push(self.dwellers.write());
        }
        fresh.extend(self.creatures.write());
        if let Some(stock) = &self.stock {
            fresh.push(raw(&stock.save(data)));
        }
        fresh.extend(self.generators.iter().map(|g| raw(&g.save())));
        if let Some(devices) = &self.devices {
            let mut all = RawElement::new("OutpostFacilityManager");
            let mut devices: Vec<_> = devices.iter().collect();
            devices.sort_unstable();
            for (item, count) in devices {
                let mut e = RawElement::new("ItemPrefab");
                e.set_attr("identifier", data.items.identifier(*item));
                e.set_attr("count", count.to_string());
                all.push(e);
            }
            fresh.push(all);
        }
        let log = self.stock.as_ref().map(|s| s.log.save());
        fresh.push(log.map_or_else(|| RawElement::new("Logs"), |l| raw(&l)));
        o.children(fresh, false);
        o.el
    }

    /// What the resources need to know.
    pub(super) fn place(&self, content: &MapContent, loc: &Location, index: usize) -> Place {
        let killed = if self.player_owned || loc.base_population <= 0 {
            0
        } else {
            let replaced = content
                .location_type(&loc.location_type)
                .map_or(0, |t| t.replace_killed_characters_after);
            let recent = |k: &&KilledCharacter| k.world_steps_since_killed < replaced;
            loc.killed_characters.iter().filter(recent).count() as i32
        };
        let mut missions: HashMap<String, i32> = HashMap::default();
        for m in loc.missions.available() {
            for tag in &m.prefab.tags {
                *missions.entry(tag.to_lowercase()).or_default() += 1;
            }
        }
        Place {
            index,
            location_type: loc.location_type.clone(),
            biome: loc.biome.clone().unwrap_or_default(),
            faction: loc.faction.clone(),
            player_owned: self.player_owned,
            population: Population {
                base: (self.player_owned.then(|| self.dwellers.count()).flatten())
                    .unwrap_or(loc.base_population),
                initial: loc.initial_population,
                killed,
            },
            facilities: self.devices.clone(),
            missions,
        }
    }

    /// The resources and how much there is of each.
    pub fn amounts(
        &self,
        content: &MapContent,
        loc: &Location,
        index: usize,
    ) -> Vec<(String, f32)> {
        let place = self.place(content, loc, index);
        let data = &content.home_harbor;
        let all = data.resources.iter().map(|r| &r.identifier);
        self.stock.as_ref().map_or_else(Vec::new, |s| {
            all.filter(|id| s.has(data, id))
                .map(|id| (id.clone(), s.amount(data, &place, id)))
                .collect()
        })
    }

    /// There is so much of a resource now at the outpost of location `at`
    /// (tests and the console).
    pub fn set_amount(map: &mut CampaignMap, content: &MapContent, at: usize, id: &str, to: f32) {
        let Some(loc) = map.locations.get_mut(at) else {
            return;
        };
        let Some(mut o) = loc.outpost.take() else {
            return;
        };
        let mut place = o.place(content, loc, at);
        if let Some(stock) = &mut o.stock {
            stock.set(&content.home_harbor, &mut place, id, to);
        }
        o.keep_place(loc, &place);
        loc.outpost = Some(o);
    }

    /// Takes over what resources changed about the location.
    pub(super) fn keep_place(&mut self, loc: &mut Location, place: &Place) {
        if self.player_owned {
            let idle = self.dwellers.set_count(place.population.base);
            self.close_stations(&idle);
        }
        loc.base_population = place.population.base;
        loc.initial_population = place.population.initial;
    }

    /// Looks at the outpost's state and tells its stores. Some states follow
    /// from others, so it looks twice.
    pub(super) fn look(&mut self, content: &MapContent, loc: &mut Location, index: usize) {
        let place = self.place(content, loc, index);
        let data = &content.home_harbor;
        if let Some(stock) = &mut self.stock {
            stock.look(data, &place);
            stock.look(data, &place);
            loc.stores.set_market(stock.market(data));
        }
    }

    /// Something bought here makes the outpost a little richer.
    fn earn(&mut self, content: &MapContent, loc: &mut Location, index: usize, price: i32) {
        // Matches original behaviour: 100 marks are one unit of wealth.
        const MARKS: f32 = 100.0;
        const WEALTH: &str = "wealth";
        let mut place = self.place(content, loc, index);
        let data = &content.home_harbor;
        let Some(stock) = &mut self.stock else { return };
        if price != 0 && stock.has(data, WEALTH) {
            let gain = price as f32 / MARKS;
            stock.add(data, &mut place, WEALTH, gain);
            self.pending_wealth += gain;
            self.keep_place(loc, &place);
            self.look(content, loc, index);
        }
    }

    /// The player leaves: what was bought during the visit is one line of
    /// the log.
    pub(super) fn close_visit(&mut self, content: &MapContent, step: i32) {
        self.just_left = true;
        let gain = std::mem::take(&mut self.pending_wealth);
        if let Some(stock) = &mut self.stock
            && stock.has(&content.home_harbor, "wealth")
        {
            let entry = Entry {
                reason: Reason::Text("economylog.tradingwealthgain".to_owned()),
                resource: "wealth".to_owned(),
                change: gain,
                location: None,
                related: None,
            };
            stock.log.add(step, entry);
        }
    }
}

/// Gives a location new resources: its type has just changed.
pub(crate) fn renew(content: &MapContent, loc: &mut Location, index: usize) {
    if content.home_harbor.resources.is_empty() {
        return;
    }
    let mut outpost = loc.outpost.take().unwrap_or_default();
    outpost.make_stock(content, loc, index);
    loc.outpost = Some(outpost);
}

/// Gives every location its data, and new resources to one whose type has
/// changed. Without the DLC nothing happens.
pub fn settle(map: &mut CampaignMap, content: &MapContent) {
    if content.home_harbor.resources.is_empty() {
        return;
    }
    for (index, loc) in map.locations.iter_mut().enumerate() {
        match loc.outpost.take() {
            None => {
                let outpost = Outpost::new(content, loc, index);
                loc.outpost = Some(Box::new(outpost));
            }
            Some(mut outpost) => {
                if !outpost.made_for.eq_ignore_ascii_case(&loc.location_type) {
                    outpost.make_stock(content, loc, index);
                }
                loc.outpost = Some(outpost);
            }
        }
    }
}

/// Somebody paid `price` at the current location.
pub fn money_spent(map: &mut CampaignMap, content: &MapContent, price: i32) {
    let Some(index) = map.current_location else {
        return;
    };
    if let Some(loc) = map.locations.get_mut(index)
        && let Some(mut outpost) = loc.outpost.take()
    {
        outpost.earn(content, loc, index, price);
        loc.outpost = Some(outpost);
    }
}

/// The player leaves the current location.
pub fn leave(map: &mut CampaignMap, content: &MapContent) {
    let step = map.world_step_count;
    let here = map.current_location.and_then(|i| map.locations.get_mut(i));
    if let Some(outpost) = here.and_then(|l| l.outpost.as_mut()) {
        outpost.close_visit(content, step);
    }
}

/// The world goes on by one step for every outpost. Returns the research
/// points the player's outposts make.
pub fn world_step(
    map: &mut CampaignMap,
    content: &MapContent,
    hostile: &Hostile<'_>,
    unsynced: &mut MtRandom,
) -> i32 {
    settle(map, content);
    let campaign = Campaign {
        content,
        hostile,
        step: map.world_step_count,
    };
    let mut points = 0;
    for index in 0..map.locations.len() {
        let radiation = map.radiation.as_ref();
        let loc = &mut map.locations[index];
        let of_type = content.location_type(&loc.location_type);
        if !of_type.is_some_and(|t| t.has_outpost) || loc.is_critically_radiated(radiation) {
            continue;
        }
        if let Some(mut outpost) = loc.outpost.take() {
            points += step(map, &mut outpost, index, &campaign, unsynced);
            map.locations[index].outpost = Some(outpost);
        }
    }
    points
}

/// One world step of an outpost, which is off the map meanwhile; returns
/// research points.
fn step(
    map: &mut CampaignMap,
    outpost: &mut Outpost,
    index: usize,
    campaign: &Campaign<'_>,
    unsynced: &mut MtRandom,
) -> i32 {
    let (content, step) = (campaign.content, campaign.step);
    let data = &content.home_harbor;
    let mut place = outpost.place(content, &map.locations[index], index);
    let Some(stock) = &mut outpost.stock else {
        return 0;
    };
    let mut points = 0;
    if outpost.player_owned {
        let mut less = Less::default();
        let left = outpost.just_left;
        for g in &mut outpost.generators {
            if !g.skill.is_empty() {
                g.skill_level = outpost.dwellers.skill_at(g.id, &g.skill);
            }
        }
        for g in &mut outpost.generators {
            // The round has done its work already.
            if left && g.def.not_after_visit {
                continue;
            }
            points += g.step(data, stock, &mut place, &mut less, step);
        }
    }
    if outpost.player_owned {
        outpost.dwellers.step(&content.skills);
        outpost.orders.step();
    }
    let unsynced = RefCell::new(unsynced);
    stock.world_step(
        data,
        &mut place,
        step,
        &mut || value(&mut **unsynced.borrow_mut()),
        &mut |stock, place, def, trigger| {
            let mut sender = Sender {
                at: index,
                stock,
                place,
            };
            let of = data.resources[def].identifier.as_str();
            let rng = &mut unsynced.borrow_mut();
            campaign.send(map, trigger, &mut sender, Some(of), None, rng);
        },
    );
    let tax = stock.collect_tax(data, &place, step);
    outpost.wallet = outpost.wallet.saturating_add(tax);
    let loc = &mut map.locations[index];
    outpost.keep_place(loc, &place);
    outpost.look(content, loc, index);
    points
}
