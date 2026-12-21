// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Light components: the active state inherited from a parent component,
//! the static-light check, the per-tick brightness (fade toward the
//! voltage, low-voltage and EMP zaps) and where the item is (hidden in a
//! container, in an inventory slot, held, worn), so the client knows each
//! tick whether a light source is enabled and how bright it is.
//!
//! Rules: `docs/specs/light-component.md` §4 (on/off, parents, static,
//! conditionals, broken), §5 (per-tick update, visibility), §12 (EMP),
//! §13 (zap sound). The light's on/off (`IsOn`) is its powered
//! component's active flag in the [`PowerNet`]; its colour lives in the
//! signal part (`signals::logic::LightInputs`).

use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Component, Entity, World};

use super::inventory::Inventories;
use super::power::PowerNet;
use super::{GameId, ItemCondition, Unsynced};
use crate::EntityId;

/// One tick in seconds.
const STEP: f32 = super::clock::STEP as f32;
// Matches original behaviour: zap chance per update and brightness easing
// factor (`light-component.md` §5.1 step 9).
const ZAP_CHANCE: f32 = 0.05;
const FADE: f32 = 0.1;
// Matches original behaviour: an EMP flickers the first light for
// min(strength × factor × 10, 10) s (§12).
const EMP_FLICKER_SCALE: f32 = 10.0;
const EMP_FLICKER_MAX: f32 = 10.0;

/// The per-tick state of one light component.
#[derive(Debug, Clone, PartialEq)]
pub struct LightState {
    /// Prefab component index.
    pub component: usize,
    /// Index among the prefab's lights (`ItemPrefab::lights`).
    pub light: usize,
    /// Its powered component in the [`PowerNet`].
    pub device: Option<usize>,
    /// The parent component whose active flag it inherits (§4.2), when
    /// `InheritParentIsActive` is true.
    pub parent: Option<usize>,
    /// Smoothed brightness `b` (0…1, not saved).
    pub brightness: f32,
    /// EMP flicker timer (s).
    pub flicker_timer: f32,
    /// The light source is enabled after this tick's visibility rules
    /// (§5.1 steps 5 and 7).
    pub visible: bool,
    /// Static light (§4.3): full brightness, not updated per tick until a
    /// switch.
    pub is_static: bool,
    /// A zap blanked the light this tick and should be heard (§13).
    pub zapped: bool,
}

/// The light components of an item, in component order.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct ItemLights(pub Vec<LightState>);

/// What the client needs to draw one light (`light-component.md` §8–§9).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightView {
    /// Item.
    pub item: EntityId,
    /// Prefab component index.
    pub component: usize,
    /// Index among the prefab's lights.
    pub light: usize,
    /// The light source is enabled: on, item not broken, visible.
    pub enabled: bool,
    /// Brightness `b` (the colour multiplier, §8.1).
    pub brightness: f32,
    /// Current colour (`LightColor`, changed by `set_color`).
    pub color: [u8; 4],
}

/// Builds the light states of an item after its power and signal parts
/// exist (item load and runtime spawns). Children take their parent's
/// active flag (§4.1 "item load"); the static check runs (§4.3).
pub(crate) fn build(
    world: &mut World,
    entity: Entity,
    prefab: &abyssal_content::prefabs::ItemPrefab,
    item: &crate::entities::Item,
    has_body: bool,
) {
    if prefab.lights.is_empty() {
        return;
    }
    let Some(id) = world.get::<GameId>(entity).map(|g| g.0) else {
        return;
    };
    let conditioned: Vec<usize> = world
        .get::<super::items::ActiveConditionals>(entity)
        .map(|c| c.0.iter().map(|(k, _, _)| *k).collect())
        .unwrap_or_default();
    let mut lights = ItemLights::default();
    for (n, def) in prefab.lights.iter().enumerate() {
        let k = def.component;
        let saved = item.components.get(k).and_then(Option::as_ref);
        let element = prefab.components.get(k).map(|c| &c.element);
        let inherits = saved
            .and_then(|e| e.attr("inheritparentisactive"))
            .or_else(|| element.and_then(|e| e.attr("inheritparentisactive")))
            .is_none_or(abyssal_xml::values::parse_serialized_bool);
        let device = {
            let net = world.resource::<PowerNet>();
            net.item_index(id).and_then(|i| {
                net.items()[i]
                    .devices
                    .iter()
                    .copied()
                    .find(|&d| net.devices()[d].component == k)
            })
        };
        let on_active = element.is_some_and(|el| {
            el.children.iter().any(|c| {
                c.is("statuseffect")
                    && c.attr("type")
                        .is_some_and(|t| t.eq_ignore_ascii_case("onactive"))
            })
        });
        let consumption = device.map_or(def.power_consumption, |d| {
            world.resource::<PowerNet>().devices()[d].power_consumption
        });
        let turret = prefab.turret.as_ref().map(|t| t.component);
        let is_static = !has_body
            && consumption <= 0.0
            && def.parent.is_none()
            && turret.is_none()
            && !on_active
            && !conditioned.contains(&k);
        lights.0.push(LightState {
            component: k,
            light: n,
            device,
            parent: def.parent.filter(|_| inherits),
            brightness: 0.0,
            flicker_timer: 0.0,
            visible: true,
            is_static,
            zapped: false,
        });
    }
    world.entity_mut(entity).insert(lights);
    // §4.1: children take the parent's active flag at load.
    let pairs: Vec<(usize, usize)> = world
        .get::<ItemLights>(entity)
        .map(|l| {
            l.0.iter()
                .filter_map(|s| s.parent.map(|p| (s.component, p)))
                .collect()
        })
        .unwrap_or_default();
    for (child, parent) in pairs {
        if let Some(on) = parent_active(world, entity, parent, Some(prefab)) {
            set_on(world, entity, child, on);
        }
    }
    // §4.3: a static light that is on is fully bright from load.
    let statics: Vec<usize> = world
        .get::<ItemLights>(entity)
        .map(|l| {
            l.0.iter()
                .enumerate()
                .filter(|(_, s)| s.is_static)
                .map(|(i, _)| i)
                .collect()
        })
        .unwrap_or_default();
    for i in statics {
        let on = device_on(world, entity, i);
        if let Some(mut l) = world.get_mut::<ItemLights>(entity)
            && let Some(s) = l.0.get_mut(i)
        {
            if on {
                s.brightness = 1.0;
            } else {
                s.is_static = false;
            }
        }
    }
}

/// The active flag of a parent component, wherever it is modelled.
fn parent_active(
    world: &World,
    e: Entity,
    parent: usize,
    prefab: Option<&abyssal_content::prefabs::ItemPrefab>,
) -> Option<bool> {
    // The holdable family is inactive from construction until an equip
    // (`holdable.md` §4.1), also before the weapon state exists.
    if let Some(on) = super::weapons::hold::component_active(world, e, parent) {
        return Some(on);
    }
    // At load the runtime prefab list does not exist yet: the caller
    // passes the prefab.
    let runtime = world.get::<super::ItemRef>(e).and_then(|r| {
        world
            .get_resource::<super::items::RuntimePrefabs>()?
            .0
            .get(r.prefab)
            .cloned()
    });
    let prefab = prefab.or(runtime.as_deref());
    // A turret is always active (`turrets.md` §1: its update runs every
    // tick).
    if prefab
        .as_ref()
        .and_then(|p| p.turret.as_ref())
        .is_some_and(|t| t.component == parent)
    {
        return Some(true);
    }
    let name = prefab.and_then(|p| {
        p.components
            .get(parent)
            .map(|c| c.name.to_ascii_lowercase())
    });
    if name.is_some_and(|n| matches!(n.as_str(), "holdable" | "meleeweapon" | "throwable")) {
        return Some(false);
    }
    super::misc_items::component_active(world, e, parent)
}

fn device_on(world: &World, e: Entity, index: usize) -> bool {
    let Some(d) = world
        .get::<ItemLights>(e)
        .and_then(|l| l.0.get(index))
        .and_then(|s| s.device)
    else {
        return false;
    };
    world
        .resource::<PowerNet>()
        .devices()
        .get(d)
        .is_some_and(|d| d.is_active())
}

/// Switches light component `k` (its `IsOn` and active flag, §4.1).
fn set_on(world: &mut World, e: Entity, k: usize, on: bool) {
    let Some(d) = world
        .get::<ItemLights>(e)
        .and_then(|l| l.0.iter().find(|s| s.component == k))
        .and_then(|s| s.device)
    else {
        return;
    };
    if let Some(dev) = world.resource_mut::<PowerNet>().devices_mut().get_mut(d) {
        dev.set_active(on);
    }
}

/// A parent component's active flag changed: every light that inherits it
/// follows at once (§4.2).
pub(crate) fn parent_changed(world: &mut World, e: Entity, parent: usize, on: bool) {
    let children: Vec<usize> = world
        .get::<ItemLights>(e)
        .map(|l| {
            l.0.iter()
                .filter(|s| s.parent == Some(parent))
                .map(|s| s.component)
                .collect()
        })
        .unwrap_or_default();
    for k in children {
        set_on(world, e, k, on);
    }
}

/// Whether component `k`'s `<IsActive>` conditionals may run: a light whose
/// inherited parent is inactive is not evaluated (§4.2).
pub(crate) fn conditionals_allowed(world: &World, e: Entity, k: usize) -> bool {
    let Some(parent) = world
        .get::<ItemLights>(e)
        .and_then(|l| l.0.iter().find(|s| s.component == k))
        .and_then(|s| s.parent)
    else {
        return true;
    };
    parent_active(world, e, parent, None) != Some(false)
}

/// "Visible in an inventory" (§5.2) and the two facts step 5 uses:
/// (in a container item, V, root owner character).
fn visibility(world: &World, id: EntityId) -> (bool, bool, Option<EntityId>) {
    let Some(store) = world.get_resource::<Inventories>() else {
        return (false, true, None);
    };
    let in_container = store
        .parent(id)
        .and_then(|inv| store.get(inv))
        .is_some_and(|i| i.owner_item().is_some());
    let owner = store
        .owning_character_inventory(id)
        .and_then(|inv| store.get(inv))
        .and_then(|i| i.owner_character());
    if owner.is_some() {
        // Rule 1: the outermost container must be an active holdable.
        let root_active = store.root_container(id).is_some_and(|root| {
            world
                .get_resource::<super::EntityIndex>()
                .and_then(|i| i.get(root))
                .and_then(|re| {
                    world
                        .get::<super::weapons::Weapon>(re)
                        .map(|w| w.hold.active)
                })
                .unwrap_or(false)
        });
        if !root_active {
            return (in_container, false, owner);
        }
    }
    // Rule 2: no container up the chain hides its items.
    let mut current = id;
    for _ in 0..64 {
        let Some(inv) = store.parent(current).and_then(|p| store.get(p)) else {
            break;
        };
        if inv.container().is_some_and(|c| c.def.hide_items) {
            return (in_container, false, owner);
        }
        match inv.owner_item() {
            Some(next) => current = next,
            None => break,
        }
    }
    (in_container, true, owner)
}

/// The item's body is enabled (§5.1 step 7): held or worn by its active
/// holdable (placed this tick), or loose outside every inventory. Items in
/// inventories have no enabled body otherwise.
fn body_enabled(world: &World, e: Entity, id: EntityId) -> bool {
    if world
        .get::<super::weapons::Weapon>(e)
        .is_some_and(|w| w.hold.active && w.hold.pose.is_some())
    {
        return true;
    }
    let in_inventory = world
        .get_resource::<Inventories>()
        .is_some_and(|s| s.parent(id).is_some());
    !in_inventory
}

/// The per-tick update of light component `k` of item `e` (§5.1), run
/// right after its powered part in the item loop. Steps 1–2 (AI target,
/// `OnActive` effects) are done by the generic item loop.
pub(crate) fn update(world: &mut World, e: Entity, k: usize) {
    let Some(index) = world
        .get::<ItemLights>(e)
        .and_then(|l| l.0.iter().position(|s| s.component == k))
    else {
        return;
    };
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    if let Some(mut l) = world.get_mut::<ItemLights>(e)
        && let Some(s) = l.0.get_mut(index)
    {
        s.zapped = false;
    }
    let Some(d) = world.get::<ItemLights>(e).and_then(|l| l.0[index].device) else {
        return;
    };
    let (active, voltage, min_voltage, consumption) = {
        let net = world.resource::<PowerNet>();
        let Some(dev) = net.devices().get(d) else {
            return;
        };
        (
            dev.is_active(),
            net.voltage(dev),
            dev.min_voltage(),
            dev.power_consumption,
        )
    };
    // Step 3 / §4.1: an inactive light is off and not updated.
    if !active {
        if let Some(mut l) = world.get_mut::<ItemLights>(e) {
            l.0[index].is_static = false;
        }
        return;
    }
    // §4.5: the broken update keeps the light source off.
    if world
        .get::<ItemCondition>(e)
        .is_some_and(|c| c.value <= 0.0)
    {
        return;
    }
    // Step 5.
    // The owner's invisibility timer (§5.1 step 5) is a hook: no
    // invisibility affliction is modelled yet.
    let (in_container, v, owner) = visibility(world, id);
    let hidden = in_container && !v && owner.is_none();
    // Step 7.
    let body = body_enabled(world, e, id);
    let is_static = world
        .get::<ItemLights>(e)
        .is_some_and(|l| l.0[index].is_static);
    if hidden || (!body && !v) {
        if let Some(mut l) = world.get_mut::<ItemLights>(e) {
            let s = &mut l.0[index];
            s.visible = false;
            s.brightness = 0.0;
        }
        return;
    }
    if is_static {
        // §4.3: full brightness, no fade, zaps or EMP flicker.
        if let Some(mut l) = world.get_mut::<ItemLights>(e) {
            let s = &mut l.0[index];
            s.visible = true;
            s.brightness = 1.0;
        }
        return;
    }
    // Steps 8–9: both draws unsynced (`random.md` §3.1).
    let (r1, r2) = {
        let mut rng = world.resource_mut::<Unsynced>();
        let r1 = range_f32(&mut rng.0, 0.0, 1.0);
        let r2 = (r1 < ZAP_CHANCE).then(|| range_f32(&mut rng.0, 0.0, min_voltage));
        (r1, r2)
    };
    let Some(mut l) = world.get_mut::<ItemLights>(e) else {
        return;
    };
    let s = &mut l.0[index];
    s.flicker_timer -= STEP;
    s.visible = true;
    let zap = r2.is_some_and(|r2| r1 < ZAP_CHANCE && (voltage < r2 || s.flicker_timer > 0.0));
    if zap {
        s.zapped = voltage > 0.1;
        s.brightness = 0.0;
    } else {
        let target = if consumption <= 0.0 {
            1.0
        } else {
            voltage.min(1.0)
        };
        s.brightness += (target - s.brightness) * FADE;
    }
}

/// An EMP reached the item (§12): its first light flickers.
pub(crate) fn emp(world: &mut World, e: Entity, strength_factor: f32) {
    if let Some(mut l) = world.get_mut::<ItemLights>(e)
        && let Some(s) = l.0.first_mut()
    {
        s.flicker_timer = (strength_factor * EMP_FLICKER_SCALE).min(EMP_FLICKER_MAX);
    }
}

impl super::Simulation {
    /// Every light component of every item with its drawing state, in item
    /// list order (`light-component.md` §8–§9).
    pub fn item_lights(&self) -> Vec<LightView> {
        let world = self.world();
        let net = world.resource::<PowerNet>();
        let mut out = Vec::new();
        for &e in &world.resource::<super::EntityOrder>().items {
            let (Some(id), Some(lights)) = (world.get::<GameId>(e), world.get::<ItemLights>(e))
            else {
                continue;
            };
            let broken = world
                .get::<ItemCondition>(e)
                .is_some_and(|c| c.value <= 0.0);
            let parts = world.get::<super::signals::logic::LogicParts>(e);
            for s in &lights.0 {
                let on = s
                    .device
                    .and_then(|d| net.devices().get(d))
                    .is_some_and(|d| d.is_active());
                let color = parts
                    .and_then(|p| p.0.iter().find(|x| x.component == s.component))
                    .and_then(|x| match &x.kind {
                        super::signals::logic::Logic::Light(l) => Some(l.color),
                        _ => None,
                    })
                    .unwrap_or([255; 4]);
                out.push(LightView {
                    item: id.0,
                    component: s.component,
                    light: s.light,
                    enabled: on && !broken && s.visible,
                    brightness: s.brightness,
                    color,
                });
            }
        }
        out
    }

    /// Lights that zapped audibly this tick (`light-component.md` §13):
    /// item and component.
    pub fn light_zaps(&self) -> Vec<(EntityId, usize)> {
        let world = self.world();
        let mut out = Vec::new();
        for &e in &world.resource::<super::EntityOrder>().items {
            let (Some(id), Some(lights)) = (world.get::<GameId>(e), world.get::<ItemLights>(e))
            else {
                continue;
            };
            out.extend(
                lights
                    .0
                    .iter()
                    .filter(|s| s.zapped)
                    .map(|s| (id.0, s.component)),
            );
        }
        out
    }
}
