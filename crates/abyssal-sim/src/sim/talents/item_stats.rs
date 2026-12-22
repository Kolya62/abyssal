// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Stats talents give to single items: faster pumps, larger batteries.
//! Rules: docs/specs/talents/05-stats-and-effects.md §5.

use abyssal_content::talents::program::GivenItemStat;
use abyssal_content::talents::stats::ItemStat;
use bevy_ecs::prelude::{Component, Entity, World};

use crate::EntityId;
use crate::sim::machines::{EngineState, PumpState, ReactorState};
use crate::sim::power::{PowerNet, Role};
use crate::sim::{EntityIndex, GameId, Simulation};

/// One value (§5.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemStatEntry {
    /// The stat.
    pub stat: ItemStat,
    /// Talent identifier.
    pub talent: String,
    /// The body that gave a value that adds up with those of others.
    pub giver: Option<EntityId>,
    /// Written to the save.
    pub save: bool,
    /// The value.
    pub value: f32,
}

/// The stats of an item, in the order they were given.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct ItemStats(pub Vec<ItemStatEntry>);

/// Gives an item a stat (§5.2): what does not stack keeps the higher value.
pub(crate) fn give(
    world: &mut World,
    item: Entity,
    given: &GivenItemStat,
    talent: &str,
    giver: Option<EntityId>,
) {
    let giver = giver.filter(|_| given.stackable);
    let save = given.save && !given.stackable;
    if world.get::<ItemStats>(item).is_none() {
        world.entity_mut(item).insert(ItemStats::default());
    }
    let Some(mut stats) = world.get_mut::<ItemStats>(item) else {
        return;
    };
    let same = stats.0.iter_mut().find(|s| {
        s.stat == given.stat
            && s.giver == giver
            && s.save == save
            && s.talent.eq_ignore_ascii_case(talent)
    });
    match same {
        Some(s) if !given.stackable && s.value > given.value => {}
        Some(s) => s.value = given.value,
        None => stats.0.push(ItemStatEntry {
            stat: given.stat,
            talent: talent.to_owned(),
            giver,
            save,
            value: given.value,
        }),
    }
    hand_over(world, item);
}

/// Hands the stats to the machines that need them every tick.
pub(crate) fn hand_over(world: &mut World, item: Entity) {
    let factor = |world: &World, s: ItemStat| multiplied(world, item, s, 1.0);
    let engine = [ItemStat::EngineMaxSpeed, ItemStat::EngineSpeed].map(|s| factor(world, s));
    let reactor =
        [ItemStat::ReactorMaxOutput, ItemStat::ReactorFuelConsumption].map(|s| factor(world, s));
    let pump = factor(world, ItemStat::PumpSpeed);
    let battery = factor(world, ItemStat::BatteryCapacity);
    if let Some(mut m) = world.get_mut::<EngineState>(item) {
        m.talents = engine;
    }
    if let Some(mut m) = world.get_mut::<ReactorState>(item) {
        m.talents = reactor;
    }
    if let Some(mut m) = world.get_mut::<PumpState>(item) {
        m.speed_multiplier = pump;
    }
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return;
    };
    if let Some(mut net) = world.get_resource_mut::<PowerNet>() {
        let own = net
            .item_index(id)
            .and_then(|i| Some(net.items().get(i)?.devices.clone()))
            .unwrap_or_default();
        for d in own {
            if let Some(Role::Battery(b)) = net.devices_mut().get_mut(d).map(|d| &mut d.role) {
                b.talent_capacity = battery;
            }
        }
    }
}

/// A value multiplied by an item's values of a stat, one after the other.
pub fn multiplied(world: &World, item: Entity, stat: ItemStat, value: f32) -> f32 {
    adjusted(world, item, stat, value, |a, b| a * b)
}

/// A value with an item's values of a stat added.
pub fn added(world: &World, item: Entity, stat: ItemStat, value: f32) -> f32 {
    adjusted(world, item, stat, value, |a, b| a + b)
}

fn adjusted(
    world: &World,
    item: Entity,
    stat: ItemStat,
    value: f32,
    f: fn(f32, f32) -> f32,
) -> f32 {
    world.get::<ItemStats>(item).map_or(value, |s| {
        s.0.iter()
            .filter(|s| s.stat == stat)
            .fold(value, |a, s| f(a, s.value))
    })
}

impl Simulation {
    /// The stats talents gave to an item.
    pub fn item_stats(&self, item: EntityId) -> &[ItemStatEntry] {
        self.world()
            .get_resource::<EntityIndex>()
            .and_then(|i| i.get(item))
            .and_then(|e| self.world().get::<ItemStats>(e))
            .map_or(&[], |s| s.0.as_slice())
    }

    /// Loads the saved stats of an item (`<itemstats>`, §5.4).
    pub fn load_item_stats(&mut self, item: EntityId, element: &abyssal_xml::Element) {
        let Some(e) = self
            .world()
            .get_resource::<EntityIndex>()
            .and_then(|i| i.get(item))
        else {
            return;
        };
        self.world_mut().entity_mut(e).insert(read(element));
        hand_over(self.world_mut(), e);
    }
}

/// Reads `<itemstats>` (§5.4): nothing in it adds up with the values of
/// other bodies any more.
pub(crate) fn read(element: &abyssal_xml::Element) -> ItemStats {
    let mut out = Vec::new();
    for c in &element.children {
        let stat = c.attr("type").and_then(ItemStat::parse_talent);
        let talent = c.attr("talent").unwrap_or("").trim();
        let value = c
            .attr("value")
            .and_then(|v| abyssal_xml::values::parse_f32(v).ok())
            .unwrap_or(0.0);
        match stat.filter(|s| *s != ItemStat::None && !talent.is_empty()) {
            Some(stat) => out.push(ItemStatEntry {
                stat,
                talent: talent.to_owned(),
                giver: None,
                save: true,
                value,
            }),
            None => tracing::error!("invalid <{}> in the item stats", c.name),
        }
    }
    ItemStats(out)
}
