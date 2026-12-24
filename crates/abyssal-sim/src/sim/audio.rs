// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Read-only item state for the client's world sounds: where an item is,
//! its condition, whether a component is active and the component
//! properties `<Sound volumeproperty=…>` reads. Nothing here changes the
//! simulation; all channel state lives in the client.
//! Rules: `docs/specs/world-audio.md` §5.4 (volume properties), §6.2
//! (active components), §6.7 (component specifics).

use bevy_ecs::prelude::{DetectChanges, Entity, World};

use super::components::NO_SUB;
use super::doors::DoorState;
use super::machines::{EngineState, OxygenGeneratorState, PumpState, ReactorState, VentState};
use super::power::{PowerNet, Role};
use super::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, Simulation, SubIndex};
use crate::EntityId;

/// Where an item is and how damaged it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemAudio {
    /// Submarine index.
    pub sub: usize,
    /// World position (px, Y up): the moving body's origin for items with
    /// a dynamic body, else the centre of the item's rect.
    pub position: [f32; 2],
    /// Condition and maximum condition.
    pub condition: (f32, f32),
}

impl ItemAudio {
    /// Condition in percent of the maximum.
    pub fn condition_percent(&self) -> f32 {
        let (value, max) = self.condition;
        if max > 0.0 { value / max * 100.0 } else { 0.0 }
    }
}

/// Power state of a powered component (`world-audio.md` §6.7 power-on
/// sound).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComponentPower {
    /// Voltage as the component sees it.
    pub voltage: f32,
    /// Min voltage as read (0 without consumption).
    pub min_voltage: f32,
    /// `PowerConsumption` (maximum draw, kW).
    pub power_consumption: f32,
    /// Current draw (kW; negative = providing).
    pub current_consumption: f32,
}

/// A door's state for its sounds and for the muffle path rule
/// (`world-audio.md` §4.5, §6.7 Door).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorAudio {
    /// Open flag (target state).
    pub open: bool,
    /// Open amount 0…1.
    pub amount: f32,
    /// Broken.
    pub broken: bool,
    /// Game id of the door's gap.
    pub gap: Option<EntityId>,
}

/// Which items there are ([`Simulation::items_version`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemsVersion {
    changed: u32,
    count: usize,
    newest: Option<Entity>,
}

impl Simulation {
    /// A door item's state; `None` for items without a door.
    pub fn door_audio(&self, id: EntityId) -> Option<DoorAudio> {
        let e = self.entity_of(id)?;
        let d = self.world.get::<DoorState>(e)?;
        Some(DoorAudio {
            open: d.open,
            amount: d.amount,
            broken: d.broken,
            gap: d.gap.and_then(|g| self.world.get::<GameId>(g)).map(|g| g.0),
        })
    }

    /// Changes when an item came into the game or left it (and may change
    /// without either).
    pub fn items_version(&self) -> ItemsVersion {
        let order = self.world.get_resource_ref::<EntityOrder>();
        // Between two ticks the tick of a change stands still: the length
        // and the newest item tell the rest.
        order.map_or(ItemsVersion::default(), |o| ItemsVersion {
            changed: o.last_changed().get(),
            count: o.items.len(),
            newest: o.items.last().copied(),
        })
    }

    /// Every item with the index of its prefab, in creation order.
    pub fn item_kinds(&self) -> Vec<(EntityId, usize)> {
        let Some(order) = self.world.get_resource::<EntityOrder>() else {
            return Vec::new();
        };
        let kind = |&e: &Entity| {
            Some((
                self.world.get::<GameId>(e)?.0,
                self.world.get::<ItemRef>(e)?.prefab,
            ))
        };
        order.items.iter().filter_map(kind).collect()
    }

    fn entity_of(&self, id: EntityId) -> Option<Entity> {
        self.world.get_resource::<EntityIndex>()?.get(id)
    }

    /// An item's position and condition after the last tick.
    pub fn item_audio(&self, id: EntityId) -> Option<ItemAudio> {
        let e = self.entity_of(id)?;
        let r = self.world.get_entity(e).ok()?;
        let condition = r.get::<ItemCondition>()?;
        let sub = r.get::<SubIndex>().map_or(NO_SUB, |s| s.0);
        // A held item is where its holder is, also out in the water.
        let held = r.get::<super::weapons::Weapon>().and_then(|w| w.hold.pose);
        let sub = held.map_or(sub, |p| p.space.unwrap_or(NO_SUB));
        // Not where its free body is: that one stays, switched off, where
        // the item was picked up.
        let carried = self
            .physics()
            .body(id)
            .and_then(|b| self.physics().solver().body(b))
            .is_some_and(|b| !b.is_enabled());
        let position = match self.physics().item_transform(id).filter(|_| !carried) {
            Some(t) if held.is_none() => {
                let origin = self.physics().submarine_world_position(sub);
                let o = origin.unwrap_or([0.0; 2]);
                [o[0] + t.position[0], o[1] + t.position[1]]
            }
            _ => super::weapons::item_world_position(&self.world, e),
        };
        Some(ItemAudio {
            sub,
            position,
            condition: (condition.value, condition.max),
        })
    }

    /// `IsActive` of an item component (index among the prefab's
    /// components): the powered component's active flag, or the vent's own
    /// flag. Components the simulation does not model are inactive.
    pub fn component_active(&self, id: EntityId, component: usize) -> bool {
        if let Some(d) = self.power().device_of(id, component) {
            return d.is_active();
        }
        self.entity_of(id)
            .and_then(|e| self.world.get::<VentState>(e))
            .is_some_and(|v| v.component == component && v.active)
    }

    /// Power state of a powered component.
    pub fn component_power(&self, id: EntityId, component: usize) -> Option<ComponentPower> {
        let net = self.power();
        let d = net.device_of(id, component)?;
        Some(ComponentPower {
            voltage: net.voltage(d),
            min_voltage: d.min_voltage(),
            power_consumption: d.power_consumption,
            current_consumption: d.curr_consumption,
        })
    }

    /// A component property by name (case ignored) as a float, for sound
    /// volume properties (`world-audio.md` §5.4). `None` when the component
    /// has no such property here (the sound is then silent). Vanilla names:
    /// `CurrFlow`, `CurrentVolume`, `CurrentBrokenVolume`, `FissionRate`,
    /// `Charge`, `PowerConsumption`, `RelativeVoltage`,
    /// `SmoothedTotalOxygenFlow`.
    pub fn component_property(&self, id: EntityId, component: usize, name: &str) -> Option<f32> {
        component_number(&self.world, self.entity_of(id)?, component, name)
    }
}

/// [`Simulation::component_property`] of an entity.
pub(crate) fn component_number(
    world: &World,
    e: Entity,
    component: usize,
    name: &str,
) -> Option<f32> {
    let r = world.get_entity(e).ok()?;
    let id = r.get::<GameId>()?.0;
    let net = world.get_resource::<PowerNet>()?;
    let device = net.device_of(id, component);
    let active = device.is_some_and(|d| d.is_active());
    let condition = r.get::<ItemCondition>().map_or(100.0, |c| {
        if c.max > 0.0 {
            c.value / c.max * 100.0
        } else {
            0.0
        }
    });
    let name = name.to_ascii_lowercase();
    let k = component as u16;
    if let Some(p) = r.get::<PumpState>().filter(|p| p.component == component) {
        return match name.as_str() {
            "currflow" => Some(p.curr_flow(active)),
            // pumps-vents-oxygen.md §3: 0 above 10 %, inactive or
            // disabled; else (1 − condition % / 10) × 100.
            "currentbrokenvolume" => Some(if condition > 10.0 || !active || p.disabled {
                0.0
            } else {
                (1.0 - condition / 10.0) * 100.0
            }),
            "flowpercentage" => Some(p.flow_percentage),
            _ => device_property(net, device, &name),
        };
    }
    if let Some(g) = r
        .get::<OxygenGeneratorState>()
        .filter(|g| g.component == component)
    {
        return match name.as_str() {
            "currflow" => Some(g.current_flow),
            _ => device_property(net, device, &name),
        };
    }
    if let Some(v) = r.get::<VentState>().filter(|v| v.component == component) {
        return match name.as_str() {
            "smoothedtotaloxygenflow" => Some(v.smoothed_flow),
            "oxygenflow" => Some(v.oxygen_flow),
            _ => device_property(net, device, &name),
        };
    }
    if let Some(s) = r.get::<EngineState>().filter(|s| s.component == component) {
        return match name.as_str() {
            // engine-steering.md §4: |f| / 100 × min(voltage, 1), or × 1
            // without a minimum voltage.
            "currentvolume" => {
                let voltage = match device {
                    Some(d) if d.min_voltage() > 0.0 => net.voltage(d).min(1.0),
                    _ => 1.0,
                };
                Some(s.force().abs() / 100.0 * voltage)
            }
            "currentbrokenvolume" => Some(if condition > 10.0 {
                0.0
            } else {
                s.target_force.abs() / 100.0 * (1.0 - condition / 10.0)
            }),
            "force" => Some(s.force()),
            _ => device_property(net, device, &name),
        };
    }
    if let Some(s) = r.get::<ReactorState>().filter(|s| s.component == component) {
        return match name.as_str() {
            "fissionrate" => Some(s.fission_rate()),
            "temperature" => Some(s.temperature()),
            "turbineoutput" => Some(s.turbine_output()),
            _ => device_property(net, device, &name).or_else(|| any_property(world, e, k, &name)),
        };
    }
    device_property(net, device, &name).or_else(|| any_property(world, e, k, &name))
}

/// A number that conditionals can read, too.
fn any_property(world: &World, e: Entity, component: u16, name: &str) -> Option<f32> {
    use super::effects::{Target, Value, props};
    match props::read(world, Target::Component(e, component), name)? {
        Value::Float(x) => Some(x),
        Value::Int(i) => Some(i as f32),
        _ => None,
    }
}

/// The part of its minimum voltage a device has, 0 to 1; 1 without a
/// minimum (`power.md` §5.2).
pub(crate) fn relative_voltage(net: &PowerNet, d: &super::power::Device) -> f32 {
    let min = d.stored_min_voltage();
    if min <= 0.0 {
        1.0
    } else {
        (net.voltage(d) / min).clamp(0.0, 1.0)
    }
}

/// Properties every powered component has (`name` in lower case).
fn device_property(
    net: &PowerNet,
    device: Option<&super::power::Device>,
    name: &str,
) -> Option<f32> {
    let d = device?;
    match name {
        "powerconsumption" => Some(d.power_consumption),
        "currpowerconsumption" => Some(d.curr_consumption),
        "voltage" => Some(net.voltage(d)),
        "relativevoltage" => Some(relative_voltage(net, d)),
        "minvoltage" => Some(d.min_voltage()),
        "charge" => match &d.role {
            Role::Battery(b) => Some(b.charge()),
            _ => None,
        },
        "chargepercentage" => match &d.role {
            Role::Battery(b) => {
                let capacity = b.effective_capacity();
                Some(if capacity > 0.0 {
                    b.charge() / capacity * 100.0
                } else {
                    0.0
                })
            }
            _ => None,
        },
        _ => None,
    }
}
