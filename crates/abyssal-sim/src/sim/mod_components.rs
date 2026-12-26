// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item components that mods bring: they take their turn and hear signals among the item's other
//! components. What they are is the mods' business ([`ModHost::component`]).
//! Rules: `docs/specs/plugins.md` §4; ADR 0040.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_core::collections::{HashMap, HashSet};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::items::{self, RuntimePrefabs};
use super::scripting::{Mods, Moment};
use super::signals::Signal;
use super::{EntityOrder, ItemCondition, ItemRef};

/// The component elements the game itself has a class for, in small letters. Mods cannot take their names.
const OWN: &[&str] = &[
    "addercomponent",
    "andcomponent",
    "arithmeticcomponent",
    "booleanoperatorcomponent",
    "buttonterminal",
    "circuitbox",
    "colorcomponent",
    "concatcomponent",
    "connectionpanel",
    "connectionselectorcomponent",
    "controller",
    "custominterface",
    "deconstructor",
    "delaycomponent",
    "demultiplexercomponent",
    "dividecomponent",
    "dockingport",
    "door",
    "electricaldischarger",
    "engine",
    "entityspawnercomponent",
    "equalscomponent",
    "exponentiationcomponent",
    "fabricator",
    "functioncomponent",
    "geneticmaterial",
    "greatercomponent",
    "growable",
    "holdable",
    "idcard",
    "inheritconditionfromlinkedwall",
    "itemcomponent",
    "itemcontainer",
    "itemlabel",
    "ladder",
    "levelresource",
    "lightcomponent",
    "linkedcontrollercharactercomponent",
    "meleeweapon",
    "memorycomponent",
    "minimap",
    "modulocomponent",
    "motionsensor",
    "multiplexercomponent",
    "multiplycomponent",
    "nametag",
    "notcomponent",
    "orcomponent",
    "oscillatorcomponent",
    "outpostterminal",
    "oxygendetector",
    "oxygengenerator",
    "pickable",
    "planter",
    "powercontainer",
    "powerdistributor",
    "powered",
    "powertransfer",
    "projectile",
    "propulsion",
    "pump",
    "quality",
    "rangedweapon",
    "reactor",
    "regexfindcomponent",
    "relaycomponent",
    "remotecontroller",
    "repairable",
    "repairtool",
    "rope",
    "scanner",
    "selectivecollidercomponent",
    "signalcheckcomponent",
    "smokedetector",
    "sonar",
    "sonartransducer",
    "sprayer",
    "statushud",
    "steering",
    "stringcomponent",
    "subtractcomponent",
    "swappableprosthetic",
    "terminal",
    "throwable",
    "triggercomponent",
    "trigonometricfunctioncomponent",
    "turret",
    "turretammo",
    "vent",
    "waterdetector",
    "wearable",
    "wificomponent",
    "wire",
    "xorcomponent",
];

fn is_own(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    OWN.binary_search(&name.as_str()).is_ok()
}

/// The components of an item the game has no class for: their places among the prefab's components,
/// and what was saved of them.
#[derive(Component, Debug, Clone, Default)]
pub struct Unclaimed(pub Vec<(usize, Option<Element>)>);

/// How a component of a mod stands (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stand {
    /// `IsActive`.
    pub active: bool,
    /// `UpdateWhenInactive`.
    pub always: bool,
    /// `UpdateWhenBroken`.
    pub when_broken: bool,
}

/// The kinds of components mods have registered, and those that exist.
#[derive(Resource, Debug, Default)]
pub struct ModComponents {
    /// In small letters.
    kinds: HashSet<String>,
    stands: HashMap<(Entity, usize), Stand>,
    /// The places of those that take power among the devices of the net.
    powered: HashMap<(Entity, usize), usize>,
    /// What is to be kept of each, as it was when it was asked last.
    kept: HashMap<(Entity, usize), Element>,
    /// All of them in the order they came, and who is asked next.
    order: Vec<(Entity, usize)>,
    next: usize,
}

/// Notes the components of a new item the game does not know.
pub(crate) fn note(
    world: &mut World,
    entity: Entity,
    prefab: &ItemPrefab,
    saved: &[Option<Element>],
) {
    let unknown: Vec<_> = { prefab.components.iter().enumerate() }
        .filter(|(_, c)| !is_own(&c.name))
        .map(|(k, _)| (k, saved.get(k).cloned().flatten()))
        .collect();
    if !unknown.is_empty() {
        world.entity_mut(entity).insert(Unclaimed(unknown));
        make(world, entity);
    }
}

/// Makes the components of an item whose kinds mods have registered.
fn make(world: &mut World, entity: Entity) {
    let Some(mods) = world.get_resource::<ModComponents>() else {
        return;
    };
    let names = world.get::<ItemRef>(entity).and_then(|r| {
        let prefabs = world.get_resource::<RuntimePrefabs>()?;
        prefabs.0.get(r.prefab)
    });
    let (Some(prefab), Some(unclaimed)) = (names, world.get::<Unclaimed>(entity)) else {
        return;
    };
    let mine: Vec<usize> = { unclaimed.0.iter().map(|u| u.0) }
        .filter(|&k| {
            let name = prefab
                .components
                .get(k)
                .map(|c| c.name.to_ascii_lowercase());
            name.is_some_and(|n| mods.kinds.contains(&n)) && !mods.stands.contains_key(&(entity, k))
        })
        .collect();
    for &k in &mine {
        items::insert_mod_part(world, entity, k);
        let mut mods = world.resource_mut::<ModComponents>();
        mods.stands.insert((entity, k), Stand::default());
        mods.order.push((entity, k));
        tell(world, entity, k, Moment::Made);
    }
    if !mine.is_empty() {
        // The item is whole now.
        for &k in &mine {
            tell(world, entity, k, Moment::Loaded);
        }
    }
}

/// Mods have registered kinds of components: from now on their items have them.
pub fn register(world: &mut World, kinds: impl IntoIterator<Item = String>) {
    let kinds = { kinds.into_iter() }.map(|k| k.to_ascii_lowercase());
    let kinds: HashSet<String> = kinds.filter(|k| !is_own(k)).collect();
    if kinds.is_empty() {
        return;
    }
    let mut mods = world.get_resource_or_init::<ModComponents>();
    mods.kinds.extend(kinds);
    let items = { world.get_resource::<EntityOrder>() }.map(|o| o.items.clone());
    for item in items.unwrap_or_default() {
        make(world, item);
    }
}

/// The mods have ended: nobody answers for their components any more.
pub fn clear(world: &mut World) {
    let Some(mods) = world.remove_resource::<ModComponents>() else {
        return;
    };
    for (entity, _) in mods.stands.into_keys() {
        items::remove_mod_parts(world, entity);
    }
}

/// How a component stands; `None`: it is not one of a mod.
#[must_use]
pub fn stand(world: &World, item: Entity, component: usize) -> Option<Stand> {
    let mods = world.get_resource::<ModComponents>()?;
    mods.stands.get(&(item, component)).copied()
}

/// A mod says how its component stands.
pub fn set_stand(world: &mut World, item: Entity, component: usize, stand: Stand) {
    if let Some(mut mods) = world.get_resource_mut::<ModComponents>()
        && let Some(now) = mods.stands.get_mut(&(item, component))
    {
        *now = stand;
    }
    if let Some(at) = device(world, item, component)
        && let Some(mut net) = world.get_resource_mut::<super::PowerNet>()
        && let Some(device) = net.devices_mut().get_mut(at)
    {
        device.set_active(stand.active);
    }
}

/// A mod says that its component takes power (`power.md` §5).
pub fn take_power(world: &mut World, item: Entity, component: usize) {
    let element = world.get::<ItemRef>(item).and_then(|r| {
        let prefabs = world.get_resource::<RuntimePrefabs>()?;
        let c = prefabs.0.get(r.prefab)?.components.get(component)?;
        Some(c.element.clone())
    });
    let id = world.get::<super::GameId>(item).map(|g| g.0);
    let (Some(element), Some(id)) = (element, id) else {
        return;
    };
    let Some(mut net) = world.get_resource_mut::<super::PowerNet>() else {
        return;
    };
    let device = { net.item_index(id) }.and_then(|i| net.push_mod_device(i, component, &element));
    if let (Some(device), Some(mut mods)) = (device, world.get_resource_mut::<ModComponents>()) {
        mods.powered.insert((item, component), device);
    }
}

fn device(world: &World, item: Entity, component: usize) -> Option<usize> {
    let mods = world.get_resource::<ModComponents>()?;
    mods.powered.get(&(item, component)).copied()
}

/// The voltage a component of a mod sees; `None`: it takes no power.
#[must_use]
pub fn voltage(world: &World, item: Entity, component: usize) -> Option<f32> {
    let net = world.get_resource::<super::PowerNet>()?;
    let device = net.devices().get(device(world, item, component)?)?;
    Some(net.voltage(device))
}

/// How much power a component of a mod wants while it is active.
pub fn set_consumption(world: &mut World, item: Entity, component: usize, power: f32) {
    if let Some(at) = device(world, item, component)
        && let Some(mut net) = world.get_resource_mut::<super::PowerNet>()
        && let Some(device) = net.devices_mut().get_mut(at)
    {
        device.apply_attribute("powerconsumption", &power.to_string());
    }
}

fn tell(world: &mut World, item: Entity, component: usize, moment: Moment<'_>) -> bool {
    let host = { world.get_resource::<Mods>() }.map(|m| m.0.clone());
    host.is_some_and(|host| host.component(world, item, component, moment))
}

/// Asks a component about something that somebody wants to do with it. `None`: it is not one of a mod.
pub(crate) fn asked(
    world: &mut World,
    item: Entity,
    component: usize,
    moment: Moment<'_>,
) -> Option<bool> {
    stand(world, item, component)?;
    Some(tell(world, item, component, moment))
}

/// Tells all components mods have on an item.
pub(crate) fn tell_all(world: &mut World, item: Entity, moment: Moment<'_>) {
    let Some(mods) = world.get_resource::<ModComponents>() else {
        return;
    };
    let mut mine: Vec<usize> = { mods.stands.keys() }
        .filter(|(e, _)| *e == item)
        .map(|(_, k)| *k)
        .collect();
    mine.sort_unstable();
    for k in mine {
        tell(world, item, k, moment);
    }
}

/// An item goes out of the round, and its components with it.
pub(crate) fn removed(world: &mut World, item: Entity) {
    if world.get::<Unclaimed>(item).is_none() {
        return;
    }
    tell_all(world, item, Moment::Removed);
    if let Some(mut mods) = world.get_resource_mut::<ModComponents>() {
        mods.stands.retain(|(e, _), _| *e != item);
        mods.powered.retain(|(e, _), _| *e != item);
        mods.kept.retain(|(e, _), _| *e != item);
        mods.order.retain(|(e, _)| *e != item);
    }
}

/// Saves read the world without calling mods. So each component is asked once a second what is to be kept of it:
/// a sixtieth of them in each call. The host calls this once a tick.
pub fn remember(world: &mut World) {
    let Some(mods) = world.get_resource::<ModComponents>() else {
        return;
    };
    let many = mods.order.len();
    let turn: Vec<_> = { mods.order.iter().cycle().skip(mods.next) }
        .take(many.div_ceil(60))
        .copied()
        .collect();
    let Some(host) = { world.get_resource::<Mods>() }.map(|m| m.0.clone()) else {
        return;
    };
    for (item, k) in &turn {
        if let Some(element) = host.saved(world, *item, *k)
            && let Some(mut mods) = world.get_resource_mut::<ModComponents>()
        {
            mods.kept.insert((*item, *k), element);
        }
    }
    if let Some(mut mods) = world.get_resource_mut::<ModComponents>() {
        mods.next = (mods.next + turn.len()) % many.max(1);
    }
}

/// What is to be kept of a component in a save.
#[must_use]
pub fn kept(world: &World, item: Entity, component: usize) -> Option<&Element> {
    let mods = world.get_resource::<ModComponents>()?;
    mods.kept.get(&(item, component))
}

/// The component's turn (§4.3).
pub(crate) fn update(world: &mut World, item: Entity, component: usize) {
    let Some(stand) = stand(world, item, component) else {
        return;
    };
    if !stand.active && !stand.always {
        return;
    }
    let broken = { world.get::<ItemCondition>(item) }.is_some_and(|c| c.value <= 0.0);
    let moment = if broken && !stand.when_broken {
        Moment::UpdateBroken
    } else {
        Moment::Update
    };
    tell(world, item, component, moment);
}

/// A signal has come to a connection of its item (§4.4).
pub(crate) fn signal(
    world: &mut World,
    item: Entity,
    component: usize,
    connection: &str,
    signal: &Signal,
) {
    if stand(world, item, component).is_some() {
        tell(world, item, component, Moment::Signal(connection, signal));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_own_names_are_sorted() {
        assert!(OWN.is_sorted(), "they are searched for by halves");
        assert!(is_own("MotionSensor") && is_own("Turret"));
        assert!(!is_own("SomethingOfAMod"));
    }
}
