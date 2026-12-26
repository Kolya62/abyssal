// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What item components in C# ask about their items: connections, wires and power
//! (`docs/specs/plugins.md` §4).

use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::mod_components::{self, Stand, Unclaimed};
use abyssal_sim::sim::power::{ConnId, PowerNet};
use abyssal_sim::sim::scripting::{self, Target};
use abyssal_sim::sim::signals::{self, Signal};
use abyssal_sim::sim::{EntityIndex, ItemRef};
use bevy_ecs::prelude::{Entity, World};

use super::asked::{Given, property};
use super::element;
use super::wire::{Value, list};

/// The element of a component and what was saved of it, as text.
pub(super) fn element(
    world: &World,
    item: Entity,
    component: usize,
) -> Option<(String, Option<String>)> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    let own = &prefabs.0.get(prefab)?.components.get(component)?.element;
    let saved = world.get::<Unclaimed>(item).and_then(|u| {
        let mine = u.0.iter().find(|(k, _)| *k == component)?;
        mine.1.as_ref().map(element::text)
    });
    Some((element::text(own), saved))
}

/// The item at a place of the power net.
pub(super) fn item_at(world: &World, place: Option<usize>) -> Option<Entity> {
    let net = world.get_resource::<PowerNet>()?;
    net.items().get(place?).map(|i| i.entity)
}

/// Where an item is in the power net.
fn place(world: &World, item: Entity) -> Option<usize> {
    let id = scripting::id_of(world, item)?;
    world.get_resource::<PowerNet>()?.item_index(id)
}

/// The connection of an item at this place of its panel.
fn connection(world: &World, v: &Given<'_>, item: usize, index: usize) -> Option<ConnId> {
    let net = world.get_resource::<PowerNet>()?;
    let place = place(world, v.entity(world, item)?)?;
    net.items()
        .get(place)?
        .connections
        .get(v.index(index)?)
        .copied()
}

fn component(world: &World, v: &Given<'_>) -> Option<(Entity, usize)> {
    match v.thing(world, 0)? {
        Target::Component(e, k) => Some((e, usize::from(k))),
        _ => None,
    }
}

/// A property of one of the game's own components: what the simulation has, else what content says, as text.
fn property_of(world: &World, item: Entity, k: usize, name: &str) -> Option<Value> {
    let live = scripting::read(world, Target::Component(item, u16::try_from(k).ok()?), name);
    if let Some(value) = live {
        return Some(property(value));
    }
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    let prefab = prefabs.0.get(world.get::<ItemRef>(item)?.prefab)?;
    prefab
        .components
        .get(k)?
        .element
        .attr(name)
        .map(Value::from)
}

fn look(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    if what == "component.get" {
        let (item, k) = component(world, v)?;
        return property_of(world, item, k, v.text(1));
    }
    let net = world.get_resource::<PowerNet>()?;
    match what {
        // (name, output, power) of each, in the order of the panel.
        "connections" => {
            let item = net.items().get(place(world, v.entity(world, 0)?)?)?;
            let all =
                { item.connections.iter() }.filter_map(|c| net.connections().get(c.0 as usize));
            Some(
                all.map(|c| list![c.name.as_str(), c.is_output, c.is_power])
                    .collect(),
            )
        }
        "connection.wires" => {
            let index = world.get_resource::<EntityIndex>()?;
            let wires = net.wires_on(connection(world, v, 0, 1)?).into_iter();
            let wires = wires.filter_map(|w| index.get(w));
            Some(wires.map(|w| Target::Item(w).into()).collect())
        }
        // (item, place in its panel) of the other end.
        "wire.other" => {
            let from = connection(world, v, 1, 2)?;
            let ends = net.wire_ends(v.id(world, 0)?)?;
            let other = if ends[0] == Some(from) {
                ends[1]
            } else {
                ends[0]
            }?;
            let other = net.connections().get(other.0 as usize)?;
            let item = net.items().get(other.item)?.entity;
            Some(list![Target::Item(item), other.index])
        }
        "powered.voltage" => {
            let (item, k) = component(world, v)?;
            Some(mod_components::voltage(world, item, k).into())
        }
        "battery" => {
            let item = net.items().get(place(world, v.entity(world, 0)?)?)?;
            let battery = { item.devices.iter() }
                .filter_map(|&d| net.devices().get(d))
                .find_map(|d| d.battery())?;
            Some(match v.text(1) {
                "charge" => battery.charge().into(),
                "capacity" => battery.effective_capacity().into(),
                _ => battery.max_output.into(),
            })
        }
        _ => None,
    }
}

/// Answers a question of a component, or does what it wants. `None`: it is none of these.
pub(super) fn answer(world: &mut World, what: &str, v: &Given<'_>) -> Option<Value> {
    let done = Some(Value::Nothing);
    match what {
        "component.stand" => {
            let (item, k) = component(world, v)?;
            let [active, always, when_broken] = [1, 2, 3].map(|i| v.get(i).is_true());
            let stand = Stand {
                active,
                always,
                when_broken,
            };
            mod_components::set_stand(world, item, k, stand);
            done
        }
        "powered.new" => {
            let (item, k) = component(world, v)?;
            mod_components::take_power(world, item, k);
            done
        }
        "powered.consumption" => {
            let (item, k) = component(world, v)?;
            mod_components::set_consumption(world, item, k, v.number(1));
            done
        }
        "battery.set" => {
            let place = place(world, v.entity(world, 0)?)?;
            let mut net = world.get_resource_mut::<PowerNet>()?;
            let devices = net.items().get(place)?.devices.clone();
            for d in devices {
                if let Some(battery) =
                    { net.devices_mut().get_mut(d) }.and_then(|d| d.battery_mut())
                {
                    battery.set_charge(v.number(1));
                }
            }
            done
        }
        _ => look(world, what, v),
    }
}

/// Passes a signal on: (item, connection, value, sender, source, power, strength, steps).
pub(super) fn send(world: &mut World, v: &Given<'_>) -> bool {
    let Some(from) = v.entity(world, 0).and_then(|e| place(world, e)) else {
        return false;
    };
    let named = { world.get_resource::<PowerNet>() }
        .and_then(|net| net.item_connection_named(from, v.text(1)));
    if named.is_none() {
        return false;
    }
    let mut signal = Signal::from_sender(v.text(2), v.entity(world, 3));
    signal.source = v.entity(world, 4).and_then(|e| place(world, e));
    (signal.power, signal.strength) = (v.number(5), v.number(6));
    signal.step = v.number(7) as i32;
    signals::send_named(world, from, v.text(1), signal);
    true
}
