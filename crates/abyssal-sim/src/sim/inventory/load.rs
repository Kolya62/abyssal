// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Container contents at map load: the saved `contained` lists are put into
//! their slots with the container rules, so the loaded records (drawing,
//! physics) and the simulation agree on what is inside.
//! Rules: `docs/specs/item-containers.md` §10.2, `docs/specs/inventory.md`
//! §4.4, `docs/specs/submarine-format.md` §6.3.

use std::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::inventory::{ContainerUpgrade, InventoryDef, ItemContainerDef};
use abyssal_xml::Element;

use super::{Facts, InvId, Inventories, PutOptions};
use crate::submarine::{Version, parse_version};
use crate::{EntityId, EntityKind, MapEntity};

/// What happened to the saved container contents of one submarine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerLoadReport {
    /// Container inventories created.
    pub containers: usize,
    /// Ids listed in `contained` attributes that resolve to items.
    pub listed: usize,
    /// Items inside a container after loading.
    pub inserted: usize,
    /// Items listed at a slot index beyond the capacity (legacy saves):
    /// never inserted, they stay where the file put them (§10.2).
    pub legacy_slots: usize,
    /// Puts the container rules refused.
    pub refused: usize,
    /// Listed ids that are not items of the submarine.
    pub missing: usize,
    /// Description of each refusal.
    pub refusals: Vec<String>,
}

/// Facts read from loaded records.
pub struct RecordFacts<'a> {
    prefabs: &'a MapPrefabs,
    items: HashMap<EntityId, &'a MapEntity>,
}

impl<'a> RecordFacts<'a> {
    /// Facts over the item entities of `entities`.
    pub fn new(prefabs: &'a MapPrefabs, entities: impl IntoIterator<Item = &'a MapEntity>) -> Self {
        let items = entities
            .into_iter()
            .filter(|e| matches!(e.kind, EntityKind::Item(_)))
            .map(|e| (e.id, e))
            .collect();
        Self { prefabs, items }
    }

    fn item(&self, id: EntityId) -> Option<(&'a MapEntity, &'a crate::entities::Item)> {
        let e = *self.items.get(&id)?;
        match &e.kind {
            EntityKind::Item(i) => Some((e, i)),
            _ => None,
        }
    }

    /// Is `id` a known item?
    pub fn is_item(&self, id: EntityId) -> bool {
        self.items.contains_key(&id)
    }
}

impl Facts for RecordFacts<'_> {
    fn def(&self, item: EntityId) -> Option<&InventoryDef> {
        let (_, i) = self.item(item)?;
        self.prefabs.items.get(i.prefab).map(|p| &p.inventory)
    }

    fn tags(&self, item: EntityId) -> &[String] {
        self.item(item).map_or(&[], |(_, i)| i.tags.as_slice())
    }

    fn condition(&self, item: EntityId) -> f32 {
        let Some((_, i)) = self.item(item) else {
            return 0.0;
        };
        i.condition / 100.0 * self.max_condition(item)
    }

    fn max_condition(&self, item: EntityId) -> f32 {
        let Some((_, i)) = self.item(item) else {
            return 100.0;
        };
        self.def(item).map_or(100.0, |d| d.max_condition) * i.max_repair_condition_multiplier
    }

    fn loose_body(&self, item: EntityId) -> bool {
        let Some((e, i)) = self.item(item) else {
            return false;
        };
        let wire = self
            .prefabs
            .items
            .get(i.prefab)
            .is_some_and(|p| p.wire.is_some())
            && i.wire_links > 0;
        !(e.disabled || i.attached || wire)
    }
}

/// The legacy upgrades of a container that apply to a submarine saved by
/// `version` (`submarine-format.md` §8.3; campaign-save-only upgrades never
/// apply to submarine files).
pub fn upgrades_for(def: &ItemContainerDef, version: Version) -> Vec<&ContainerUpgrade> {
    def.upgrades
        .iter()
        .filter(|u| !u.campaign_only && parse_version(&u.game_version).is_some_and(|x| version < x))
        .collect()
}

/// Creates the container inventories of one item; `components` are its
/// saved component elements (`ExtraStackSize`, `AlwaysContainedItemsSpawned`).
pub fn create_containers(
    store: &mut Inventories,
    item: EntityId,
    def: &InventoryDef,
    components: &[Option<Element>],
    version: Version,
) -> Vec<InvId> {
    def.containers
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let saved = components.get(c.component).and_then(Option::as_ref);
            let extra = saved
                .and_then(|e| e.attr("extrastacksize"))
                .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
                .unwrap_or(c.extra_stack_size);
            let inv = store.create_container(item, k, c, &upgrades_for(c, version), extra);
            // Saved, editable instance values (§2.1).
            if let Some(saved) = saved
                && let Some(state) = store.inv_mut(inv).container_mut()
            {
                if let Some(v) = saved
                    .attr("autofill")
                    .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
                {
                    state.autofill = v;
                }
                if let Some(v) = saved.attr("containablerestrictions") {
                    state.containable_restrictions = abyssal_xml::values::identifier_list(v)
                        .map(str::to_lowercase)
                        .collect();
                }
            }
            if c.spawn_with_id_once
                && saved
                    .and_then(|e| e.attr("alwayscontaineditemsspawned"))
                    .is_some_and(abyssal_xml::values::parse_serialized_bool)
                && let Some(state) = store.inv_mut(inv).container_mut()
            {
                state.spawned = true;
            }
            inv
        })
        .collect()
}

/// Reads a `contained` attribute (§10.1): slots split by `,`, stacks by
/// `;`; entries that are not integers are skipped.
pub fn parse_contained(value: &str) -> Vec<Vec<i64>> {
    value
        .split(',')
        .map(|slot| {
            slot.split(';')
                .filter_map(|s| s.trim().parse::<i64>().ok())
                .collect()
        })
        .collect()
}

/// Puts saved contents into one container (§10.2): slot indices beyond the
/// capacity are the legacy case (not inserted); everything else goes
/// through put-at-slot without swapping or combining, ignoring condition.
pub fn restore_container(
    store: &mut Inventories,
    f: &RecordFacts<'_>,
    inv: InvId,
    slots: &[Vec<EntityId>],
    report: &mut ContainerLoadReport,
) {
    let capacity = store.inv(inv).slots.len();
    let opts = PutOptions {
        ignore_condition: true,
        ..PutOptions::plain(None)
    };
    for (slot, ids) in slots.iter().enumerate() {
        for &id in ids {
            if !f.is_item(id) {
                report.missing += 1;
                continue;
            }
            report.listed += 1;
            if slot >= capacity {
                report.legacy_slots += 1;
                continue;
            }
            if !store.put_at(f, id, inv, slot, opts) {
                report.refused += 1;
                let owner = store.inv(inv).owner_item().map_or(0, |o| o.0);
                let what = |i: EntityId| f.def(i).map_or("?", |d| d.identifier.as_str()).to_owned();
                report.refusals.push(format!(
                    "{} ({}) refused at slot {slot} of {} ({})",
                    what(id),
                    id.0,
                    what(EntityId(owner)),
                    owner
                ));
            }
        }
    }
}

/// Fills the containers of one loaded submarine's records: `raw[i][k]` are
/// the remapped saved slots of container k of entity i. Writes the result
/// back: `Item::containers`, `Item::contained` (first container) and
/// `Item::container`.
pub fn fill_records(
    entities: &mut [MapEntity],
    raw: &[Vec<Vec<Vec<EntityId>>>],
    prefabs: &MapPrefabs,
    version: Version,
) -> ContainerLoadReport {
    let mut report = ContainerLoadReport::default();
    let mut store = Inventories {
        restoring: true,
        ..Inventories::default()
    };
    let mut created: Vec<(usize, Vec<InvId>)> = Vec::new();
    {
        let f = RecordFacts::new(prefabs, entities.iter());
        for (i, e) in entities.iter().enumerate() {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            if prefab.inventory.containers.is_empty() {
                continue;
            }
            let invs = create_containers(
                &mut store,
                e.id,
                &prefab.inventory,
                &item.components,
                version,
            );
            report.containers += invs.len();
            created.push((i, invs));
        }
        for (i, invs) in &created {
            for (k, &inv) in invs.iter().enumerate() {
                if let Some(slots) = raw.get(*i).and_then(|c| c.get(k)) {
                    restore_container(&mut store, &f, inv, slots, &mut report);
                }
            }
        }
    }
    let parents: HashMap<EntityId, EntityId> = store
        .links
        .iter()
        .filter_map(|(&item, link)| {
            let p = link.parent?;
            Some((item, store.inv(p).owner_item()?))
        })
        .collect();
    report.inserted = parents.len();
    for (i, invs) in created {
        if let EntityKind::Item(item) = &mut entities[i].kind {
            item.containers = invs
                .iter()
                .map(|&inv| store.inv(inv).slots.clone())
                .collect();
            item.contained = item.containers.first().cloned().unwrap_or_default();
        }
    }
    for e in entities.iter_mut() {
        if let EntityKind::Item(item) = &mut e.kind {
            item.container = parents.get(&e.id).copied();
        }
    }
    report
}

/// Builds the simulation's inventories from loaded records: every
/// container is created in item order, then the (already checked) saved
/// contents are restored with the restoring state on.
pub fn build_store(records: &crate::World, prefabs: &MapPrefabs) -> Inventories {
    let mut store = Inventories {
        restoring: true,
        ..Inventories::default()
    };
    let f = RecordFacts::new(
        prefabs,
        records.submarines.iter().flat_map(|s| s.entities.iter()),
    );
    let mut created: Vec<(&crate::entities::Item, Vec<InvId>)> = Vec::new();
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            if prefab.inventory.containers.is_empty() {
                continue;
            }
            let invs = create_containers(
                &mut store,
                e.id,
                &prefab.inventory,
                &item.components,
                sub.game_version,
            );
            created.push((item, invs));
        }
    }
    let mut report = ContainerLoadReport::default();
    for (item, invs) in created {
        for (k, &inv) in invs.iter().enumerate() {
            if let Some(slots) = item.containers.get(k) {
                restore_container(&mut store, &f, inv, slots, &mut report);
            }
        }
    }
    for r in &report.refusals {
        tracing::warn!("container contents changed after loading: {r}");
    }
    store.restoring = false;
    store
}
