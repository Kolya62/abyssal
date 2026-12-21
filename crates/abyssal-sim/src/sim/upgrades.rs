// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The stored upgrades of items and walls while the simulation runs: kept
//! for saving (`<Upgrade>` elements) and for the campaign upgrade store.
//!
//! Rules: `docs/specs/upgrades.md` §9 (saving), §13 (phase-5 hooks). The
//! upgrades were applied to the records while the submarine loaded
//! ([`crate::upgrades`], §7, §12); nothing here runs per tick (§15).
//!
//! Phase-5 hooks not implemented yet: the store (prices, resource costs,
//! pending upgrades, round-start application, the sanity check, item
//! swaps), the `maxupgrades` console command, the disembark perk and the
//! talent ability that add levels. They need the property setters of a
//! running simulation; `upgrades.md` §13 has their rules.

use bevy_ecs::prelude::{Component, World};

use super::Simulation;
use super::components::EntityIndex;
use crate::upgrades::UpgradeEntry;
use crate::{EntityId, EntityKind};
use abyssal_xml::Element;

/// An item's or wall's stored upgrades, in document order.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct EntityUpgrades(pub Vec<UpgradeEntry>);

/// Attaches the records' stored upgrades to their entities.
pub fn build(world: &mut World, records: &crate::World) {
    for sub in &records.submarines {
        for e in &sub.entities {
            let list = match &e.kind {
                EntityKind::Item(i) => &i.upgrades,
                EntityKind::Structure(s) => &s.upgrades,
                _ => continue,
            };
            if list.is_empty() {
                continue;
            }
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            if let Ok(mut m) = world.get_entity_mut(entity) {
                m.insert(EntityUpgrades(list.clone()));
            }
        }
    }
}

impl Simulation {
    /// The stored upgrades of an item or wall (empty for none).
    pub fn upgrades_of(&self, id: EntityId) -> &[UpgradeEntry] {
        self.world()
            .resource::<EntityIndex>()
            .get(id)
            .and_then(|e| self.world().get::<EntityUpgrades>(e))
            .map_or(&[], |u| u.0.as_slice())
    }

    /// The `<Upgrade>` elements to write after an entity's component or
    /// section elements (§9), in list order.
    pub fn save_upgrades(&self, id: EntityId) -> Vec<Element> {
        self.upgrades_of(id)
            .iter()
            .map(UpgradeEntry::to_element)
            .collect()
    }
}
