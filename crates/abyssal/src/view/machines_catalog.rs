// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The catalog in the hands of the controlled character: what its window
//! shows, and what is bought there.
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §1, §5.

use std::sync::Arc;

use abyssal_content::home_harbor::catalogs::FurnishingCatalog;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::collections::HashMap;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::Color;

use abyssal_ui::hud::inventory::{HudTexts, Icon};
use abyssal_ui::hud::machines::{CatalogMaterial, CatalogModel, PanelKind, Shelf, Ware, WareState};
use abyssal_world::home_harbor::catalogs::{self, Stand};
use abyssal_world::round::RoundView;
use abyssal_world::services::refit;

use super::MachineView;
use crate::view::inventory::{description, item_name};

/// Matches original behaviour: how often the window looks at what the crew
/// has (s).
const LOOK_EVERY: f32 = 1.0;

/// The items that will do as a material.
type Fitting = Vec<(Option<Icon>, Color, String)>;

/// The categories and the offers of a catalog.
type Goods = (Arc<Vec<Shelf>>, Arc<Vec<Ware>>);

/// What is known about the catalog in hand.
#[derive(Default)]
pub(super) struct CatalogDesk {
    /// Categories and offers by the catalog's prefab.
    goods: HashMap<usize, Goods>,
    /// What changes about the offers of this catalog.
    states: Option<(EntityId, Arc<Vec<WareState>>)>,
    rest: f32,
    /// The catalog and the offer that the player wants to buy.
    wanted: Option<(EntityId, usize)>,
}

impl CatalogDesk {
    /// The player buys something.
    pub(super) fn buy(&mut self, catalog: EntityId, offer: usize) {
        self.wanted = Some((catalog, offer));
    }
}

/// How many there are and may be, a line for each limit.
fn limits(t: &dyn HudTexts, s: &Stand) -> String {
    let Some(f) = &s.here else {
        return String::new();
    };
    let line = |key: &str, (now, most): (i32, i32)| {
        let text = t.text(key).unwrap_or_default();
        let text = text.replace("[current]", &now.to_string());
        text.replace("[max]", &most.to_string())
    };
    let mut out = Vec::new();
    if f.sub.1 >= 0 {
        let key = if f.outpost {
            "catalog.outpostlimit"
        } else {
            "catalog.submarinelimit"
        };
        out.push(line(key, f.sub));
    }
    // Only when it says more than the limit of the outpost.
    let stricter = |most: i32| most >= 0 && (f.sub.1 < 0 || most < f.sub.1);
    if let Some(m) = f.module.filter(|m| stricter(m.1)) {
        out.push(line("catalog.modulelimit", m));
    }
    if let Some(h) = f.hull.filter(|h| h.1 >= 0) {
        out.push(line("catalog.hulllimit", h));
    }
    out.join("\n")
}

impl MachineView {
    /// Buys what the player asked for, and looks from time to time at what
    /// the crew has for the offers of the catalog in hand.
    pub fn follow_catalog(&mut self, view: &mut RoundView<'_>, dt: f32) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        if let Some((catalog, offer)) = self.catalog.wanted.take() {
            if let Err(why) = catalogs::buy(view, &content, catalog, offer) {
                tracing::warn!("nothing is bought: {why:?}");
            }
            self.catalog.rest = 0.0;
        }
        let held = view.sim.controlled().and_then(|me| {
            let held = view.sim.inventories()?.held_items(me);
            { held.into_iter() }.find_map(|i| Some((i, view.sim.catalog(i)?)))
        });
        let Some((item, c)) = held else {
            self.catalog.states = None;
            return;
        };
        self.catalog.rest -= dt;
        let known = self.catalog.states.as_ref().is_some_and(|s| s.0 == item);
        if known && self.catalog.rest > 0.0 {
            return;
        }
        self.catalog.rest = LOOK_EVERY;
        let stand = catalogs::stand(view, &content, &c);
        let states: Vec<WareState> = { stand.iter() }
            .map(|s| WareState {
                known: s.known,
                affordable: s.affordable,
                has: s.has.clone(),
                limits: limits(&self.texts, s),
            })
            .collect();
        let same = known && self.catalog.states.as_ref().is_some_and(|s| *s.1 == states);
        if !same {
            self.catalog.states = Some((item, Arc::new(states)));
        }
    }

    /// The window of a catalog.
    pub(super) fn catalog_model(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        item: EntityId,
        prefab: usize,
    ) -> Option<PanelKind> {
        let c = sim.catalog(item)?;
        let own = prefabs.items.get(prefab)?;
        if !self.catalog.goods.contains_key(&prefab) {
            let goods = self.goods(prefabs, &c);
            self.catalog.goods.insert(prefab, goods);
        }
        let (shelves, wares) = self.catalog.goods.get(&prefab)?.clone();
        let states = self.catalog.states.as_ref();
        let states = states.filter(|s| s.0 == item).map(|s| Arc::clone(&s.1));
        // Away from a campaign nothing has to be paid for.
        let states = states.unwrap_or_else(|| {
            let free = wares.iter().map(|w| WareState {
                known: true,
                affordable: true,
                has: w.materials.iter().map(|m| m.needed).collect(),
                limits: String::new(),
            });
            Arc::new(free.collect())
        });
        Some(PanelKind::Catalog(Box::new(CatalogModel {
            title: item_name(own, &self.texts),
            shelves,
            wares,
            states,
        })))
    }

    fn goods(&mut self, prefabs: &MapPrefabs, c: &FurnishingCatalog) -> Goods {
        let shelves = c.categories.iter().map(|id| {
            let name = self.texts.text(&format!("catalog.{id}"));
            Shelf {
                id: id.clone(),
                name: name.unwrap_or_else(|| id.clone()),
            }
        });
        let shelves: Vec<Shelf> = shelves.collect();
        let mut fitting: HashMap<Vec<String>, Fitting> = HashMap::default();
        let mut wares = Vec::with_capacity(c.offers.len());
        for o in &c.offers {
            let Some(p) = { prefabs.item(&o.item) }.and_then(|i| prefabs.items.get(i)) else {
                // The numbers of the offers must stay.
                wares.push(Ware {
                    shelf: usize::MAX,
                    ..Ware::default()
                });
                continue;
            };
            let mut materials = Vec::new();
            for cost in &o.costs {
                if !fitting.contains_key(&cost.items) {
                    let is =
                        |p: &&Arc<ItemPrefab>| refit::is_material(prefabs, cost, &p.identifier);
                    let all: Vec<&Arc<ItemPrefab>> = prefabs.items.iter().filter(is).collect();
                    let mut found = Vec::new();
                    for p in all {
                        let (icon, color) = self.item_icon(p);
                        found.push((icon, color, item_name(p, &self.texts)));
                    }
                    fitting.insert(cost.items.clone(), found);
                }
                materials.push(CatalogMaterial {
                    items: fitting[&cost.items].clone(),
                    needed: cost.amount,
                });
            }
            let price = self.texts.text("currencyformat").unwrap_or_default();
            let amount = abyssal_ui::screens::new_game::group_thousands(i64::from(o.price));
            let (icon, color) = self.item_icon(p);
            wares.push(Ware {
                shelf: o.category,
                name: item_name(p, &self.texts),
                about: description(p, &self.texts),
                icon: icon.map(|i| (i, color)),
                price: if o.price > 0 {
                    price.replace("[credits]", &amount)
                } else {
                    String::new()
                },
                materials,
                technology: self.technology(&o.technology),
            });
        }
        (Arc::new(shelves), Arc::new(wares))
    }

    /// The name of a technology; empty for none.
    fn technology(&self, id: &str) -> String {
        if id.is_empty() {
            return String::new();
        }
        let name = self.texts.text(&format!("TechnologyName.{id}"));
        name.unwrap_or_else(|| id.to_owned())
    }
}
