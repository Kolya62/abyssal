// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The state of a component as the server tells it now.
//!
//! Rules: `docs/specs/net-entity-events.md` §9.

use std::f32::consts::TAU;

use abyssal_sim::sim::docking::DockingPort;
use abyssal_sim::sim::fabricators::{DeconstructorState as Deconstructing, FabState};
use abyssal_sim::sim::gardening::{Plant, Planter};
use abyssal_sim::sim::interaction::ItemInteract;
use abyssal_sim::sim::level_items::LevelResource;
use abyssal_sim::sim::machines::{
    EngineState as Engine, PumpState as Pump, ReactorState as Reactor,
};
use abyssal_sim::sim::machines::{SonarState as Sonar, SteeringState as Steering};
use abyssal_sim::sim::misc_items::MiscKind;
use abyssal_sim::sim::misc_items::furnishing::Blueprint;
use abyssal_sim::sim::net::items::{RopeEnd, Stuck, StuckTo};
use abyssal_sim::sim::net::{Component, Entity};
use abyssal_sim::sim::power::{Device, Role};
use abyssal_sim::sim::repair::{ItemRepair, RepairAction};
use abyssal_sim::sim::ropes::Rope;
use abyssal_sim::sim::scanner::Scanner;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::sim::signals::panels::ElementKind;
use abyssal_sim::sim::weapons::Weapon;
use abyssal_sim::sim::wiring::WireState;
use abyssal_sim::sim::{DoorState as Door, fabricators::FabricatorState as Fabricating};
use abyssal_sim::{EntityId, Simulation};

use crate::codec::{Int, Quant};
use crate::item_events::*;

/// Nodes of a wire in one event.
pub(super) const NODES: usize = 30;
/// Vines of a plant in one event.
pub(super) const VINES: usize = 32;
/// Matches original behaviour: the salinity of sea water, the full scale of a planter's.
pub(super) const SEA_SALT: f32 = 3.5;

/// The id on the wire: 0 for nobody and nothing.
pub(super) fn wire_id(id: Option<EntityId>) -> u16 {
    id.map_or(0, |i| i.0)
}

/// `value` as a fraction of `low..=high`.
pub(super) fn fraction(value: f32, low: f32, high: f32) -> f32 {
    if high > low {
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A percentage in tenths, as the original cuts it off.
fn tenths(percent: f32) -> i32 {
    (percent / 10.0) as i32
}

/// One component of one item.
pub(super) struct Reader<'a> {
    pub sim: &'a Simulation,
    pub item: EntityId,
    pub entity: Entity,
    pub index: usize,
}

impl Reader<'_> {
    fn get<T: Component>(&self) -> Option<&T> {
        self.sim.world().get::<T>(self.entity)
    }

    fn character(&self, e: Option<Entity>) -> u16 {
        wire_id(e.and_then(|e| self.sim.net_character_id(e)))
    }

    fn picker(&self) -> u16 {
        wire_id(self.sim.net_picker(self.entity, self.index))
    }

    fn device(&self) -> Option<&Device> {
        self.sim.power().device_of(self.item, self.index)
    }

    fn logic(&self) -> Option<&Logic> {
        self.sim.net_logic(self.entity, self.index)
    }

    fn misc(&self) -> Option<&MiscKind> {
        self.sim.net_misc(self.entity, self.index)
    }

    /// The state, or one part of it (`net-client-simulation.md` §1).
    pub fn state(&self, kind: &ComponentKind, part: usize) -> Option<ComponentState> {
        use ComponentKind as K;
        use ComponentState as S;
        Some(match kind {
            K::Pickable => S::Pickable(self.picker()),
            K::Holdable => S::Holdable(self.holdable()),
            K::Wearable => S::Wearable(WearableState {
                variant: self.sim.net_variant(self.entity),
                picker: self.picker(),
            }),
            K::Door => S::Door(self.door()?),
            K::Planter => S::Planter(self.planter()?),
            K::DockingPort => S::DockingPort(self.docking()?),
            K::GeneticMaterial => {
                let (tainted, effect) = self.sim.net_gene(self.entity)?;
                S::GeneticMaterial(GeneticState { tainted, effect })
            }
            K::Growable { .. } => S::Growable(self.plant(part)?),
            K::LevelResource => S::LevelResource(self.get::<LevelResource>()?.timer),
            K::ItemLabel => match self.misc()? {
                MiscKind::Label(l) => S::ItemLabel(l.text.clone()),
                _ => return None,
            },
            K::LightComponent => S::LightComponent(self.sim.net_light(self.entity, self.index)?),
            K::Controller => S::Controller(self.controller()?),
            K::Deconstructor => {
                let d = self.get::<Deconstructing>()?;
                S::Deconstructor(DeconstructorState {
                    user: self.character(d.user),
                    active: d.active,
                    progress: d.timer,
                })
            }
            K::Engine => {
                let e = self.get::<Engine>()?;
                S::Engine(EngineState {
                    target_force: Int(tenths(e.target_force)),
                    user: self.character(e.user),
                })
            }
            K::Fabricator => S::Fabricator(self.fabricator()?),
            K::Pump => {
                let p = self.get::<Pump>()?;
                S::Pump(PumpState {
                    flow: Int(tenths(p.flow_percentage)),
                    active: self.device().is_some_and(Device::is_active),
                    hijacked: p.hijacked,
                    disabled: p.disabled,
                    target_level: p.target_level,
                })
            }
            K::Reactor => S::Reactor(self.reactor()?),
            K::SingularityReactor => S::SingularityReactor(self.singularity_reactor()?),
            K::Steering => S::Steering(self.steering()?),
            K::Sonar => S::Sonar(self.sonar()?),
            K::PowerContainer => S::PowerContainer(self.battery()?),
            K::PowerDistributor { .. } => S::PowerDistributor(self.distributor(part)?),
            K::RelayComponent => match &self.device()?.role {
                Role::Relay(_, r) => S::RelayComponent(r.is_on),
                _ => return None,
            },
            K::Projectile => {
                let stuck = self.sim.net_stuck(self.entity)?;
                S::Projectile(Some(ProjectileState {
                    launch: None,
                    stuck: stuck.map(stuck_to_wire),
                }))
            }
            K::PropelledProjectile => {
                let p = self.get::<Weapon>()?.projectile.as_ref()?;
                if !p.active {
                    return None;
                }
                S::PropelledProjectile(PropelledState {
                    flight: None,
                    propulsion: Propulsion::Oscillation(p.phase),
                })
            }
            K::Repairable => S::Repairable(self.repair()?),
            K::Rope => {
                let r = self.get::<Rope>()?;
                let (target, source) = self.sim.net_rope(r);
                let (source, limb) = match source {
                    Some(RopeEnd::Limb(id, limb)) => (id.0, u8::try_from(limb).unwrap_or(0)),
                    Some(RopeEnd::Item(id)) => (id.0, 0),
                    None => (0, 0),
                };
                S::Rope((!r.snapped).then_some(RopeEnds {
                    target: wire_id(target),
                    source,
                    limb,
                }))
            }
            K::Scanner => S::Scanner(self.get::<Scanner>()?.timer),
            K::ConnectionPanel => {
                let user = self
                    .get::<abyssal_sim::sim::wiring::PanelState>()
                    .and_then(|p| p.user);
                S::ConnectionPanel(panel_to_wire(
                    self.character(user),
                    &self.sim.net_panel(self.item)?,
                ))
            }
            K::ConnectionSelector => match self.logic()? {
                Logic::Selector(s) => S::ConnectionSelector(s.selected.clamp(0, 255)),
                _ => return None,
            },
            K::CustomInterface(_) => S::CustomInterface(self.interface()?),
            K::MemoryComponent => match self.logic()? {
                Logic::Memory(m) => S::MemoryComponent(m.value.clone()),
                _ => return None,
            },
            K::WifiComponent => S::WifiComponent(self.wifi()?),
            K::Wire => {
                let w = self.get::<WireState>()?;
                let nodes = { w.nodes.iter() }.skip(part * NODES).take(NODES);
                S::Wire(WireNodes {
                    part: Int(i32::try_from(part).ok()?),
                    nodes: nodes.copied().collect(),
                })
            }
            K::TriggerComponent => match self.misc()? {
                MiscKind::Trigger(t) => S::TriggerComponent(Quant(t.fluctuation)),
                _ => return None,
            },
            K::LinkedController => {
                self.get::<abyssal_sim::sim::occupant::Occupant>()?;
                S::LinkedController(wire_id(self.sim.occupant(self.item)))
            }
            K::Turret => {
                let t = self.get::<Weapon>()?.turret.as_ref()?;
                S::Turret(TurretState {
                    projectile: 0,
                    rotation: Quant(turn_fraction(t.target, t.limits)),
                })
            }
            K::ResourceGenerator => {
                let m = self.sim.net_maker(self.entity, self.index)?;
                S::ResourceGenerator(GeneratorState {
                    unique_id: m.id,
                    active: m.active,
                    enabled: m.enabled,
                    disabled: m.disabled,
                })
            }
            K::InfestableVent => match self.misc()? {
                MiscKind::Nest(n) => S::InfestableVent(VentState {
                    infested: n.infested,
                    progress: n.progress,
                }),
                _ => return None,
            },
            K::LaunchButton => {
                let launched = self.sim.launched(self.item, self.index);
                S::LaunchButton(LaunchButtonState {
                    // The interface keeps the lid; who launched has opened it.
                    lid_open: launched,
                    launched,
                })
            }
            K::Singularity => match self.misc()? {
                MiscKind::Singularity(s) => {
                    let (time, [x, y]) = s.drift();
                    S::Singularity(SingularityState {
                        strength: Quant(s.strength()),
                        escaped: (!s.held()).then_some([time, x, y]),
                    })
                }
                _ => return None,
            },
            K::TurretControlPanel => match self.misc()? {
                MiscKind::GunPanel(p) => S::TurretControlPanel(TurretPanelState {
                    rotation: p.rotation,
                    firing: p.firing(),
                }),
                _ => return None,
            },
            K::ItemCatalogBlueprint => S::ItemCatalogBlueprint(self.blueprint()?),
            // Told as actions, or left out (`net-client-simulation.md` §2, "Left out").
            K::Silent
            | K::Terminal
            | K::ButtonTerminal { .. }
            | K::ElectricalDischarger
            | K::LinkTool
            | K::LineDrawer
            | K::CircuitBox
            | K::SwappableProsthetic => return None,
            K::ItemCatalog => {
                let work = self.sim.net_catalog_work(self.item, self.index)?;
                S::ItemCatalog(catalog_work_to_wire(work))
            }
        })
    }

    fn holdable(&self) -> HoldableState {
        let attach = self.sim.net_attachable(self.entity).then(|| {
            let sub = self.get::<abyssal_sim::sim::SubIndex>().map(|s| s.0);
            AttachState {
                attached: self.sim.net_attached(self.entity),
                position: self.sim.net_position(self.item).unwrap_or_default(),
                submarine: wire_id(sub.and_then(|s| self.sim.net_submarine_id(s))),
                attacher: 0,
            }
        });
        HoldableState {
            picker: self.picker(),
            attach,
        }
    }

    fn door(&self) -> Option<DoorState> {
        let d = self.get::<Door>()?;
        Some(DoorState {
            picker: self.picker(),
            open: d.open,
            broken: d.broken,
            forced: false,
            stuck: d.is_stuck,
            jammed: d.jammed,
            weld: Quant(d.stuck),
            last_user: self.character(d.last_user),
        })
    }

    fn planter(&self) -> Option<PlanterState> {
        let p = self.get::<Planter>()?;
        Some(PlanterState {
            picker: self.picker(),
            pick_completed: p.last_work_done,
            water: Quant(fraction(p.water(), 0.0, p.def.max_water)),
            fertilizer: Quant(fraction(p.fertilizer(), 0.0, p.def.fertilizer_capacity)),
            salinity: Quant(fraction(p.salinity(), 0.0, SEA_SALT)),
            target_water: Quant(p.target_water()),
        })
    }

    fn docking(&self) -> Option<Option<DockedTo>> {
        self.get::<DockingPort>()?;
        let docked = self.sim.net_docked(self.entity);
        Some(docked.map(|(target, locked)| DockedTo {
            target: target.0,
            locked,
        }))
    }

    fn plant(&self, part: usize) -> Option<GrowableState> {
        let p = self.get::<Plant>()?;
        let props = &p.props;
        let size = props.tile_size.max(1) as f32;
        let first = part * VINES;
        let foliage =
            |f: &abyssal_sim::sim::ballast_flora::Foliage, [low, high]: [f32; 2]| Foliage {
                variant: Int(f.variant),
                rotation: Quant(fraction(f.rotation, low, high)),
                scale: Quant(f.scale),
            };
        let tile = |v: f32| (v / size).round().clamp(-128.0, 127.0) as i8 as u8;
        let vines: Vec<VineState> = { p.vines.iter() }
            .skip(first)
            .take(VINES)
            .map(|v| VineState {
                sides: Int(i32::from(v.tile)),
                flower: foliage(
                    &v.flower,
                    [props.min_flower_rotation, props.max_flower_rotation],
                ),
                leaf: foliage(&v.leaf, [props.min_leaf_rotation, props.max_leaf_rotation]),
                x: tile(v.position[0]),
                y: tile(v.position[1]),
            })
            .collect();
        let grown = |v: &abyssal_sim::sim::gardening::vines::Vine| {
            v.step >= abyssal_sim::sim::gardening::vines::GROWN
        };
        let chunk = (!vines.is_empty()).then(|| VineChunk {
            offset: i32::try_from(first).unwrap_or(0),
            grow_immediately: { p.vines.iter() }.skip(first).take(VINES).all(grown),
            vines,
        });
        Some(GrowableState {
            health: Quant(p.vitality()),
            chunk,
        })
    }

    fn controller(&self) -> Option<ControllerState> {
        let Logic::Controller(c) = self.logic()? else {
            return None;
        };
        let runtime = self.get::<ItemInteract>();
        let user = runtime.and_then(|i| i.controller(self.index)?.user);
        Some(ControllerState {
            state: c.state,
            user: self.character(user),
        })
    }

    fn fabricator(&self) -> Option<FabricatorState> {
        let f = self.get::<Fabricating>()?;
        let used_up = { f.limit_order.iter() }
            .copied()
            .filter(|h| f.limits.get(h).is_some_and(|&n| n <= 0))
            .collect();
        Some(FabricatorState {
            state: match f.state {
                FabState::Stopped => 0,
                FabState::Active => 1,
                FabState::Paused => 2,
            },
            amount: Int(f.amount_to_fabricate),
            remaining: Int(f.amount_remaining),
            time_left: f.time_until_ready,
            recipe: f.recipe.unwrap_or(0),
            user: self.character(f.user),
            used_up,
        })
    }

    fn reactor(&self) -> Option<ReactorState> {
        let r = self.get::<Reactor>()?;
        Some(ReactorState {
            auto_temp: r.auto_temp,
            power_on: r.power_on,
            temperature: Quant(r.temperature()),
            fission: Quant(r.target_fission_rate),
            turbine: Quant(r.target_turbine_output),
            success: Quant(r.skill),
            boost: Quant(r.boost()),
        })
    }

    fn singularity_reactor(&self) -> Option<SingularityReactorState> {
        let r = self.get::<Reactor>()?;
        let s = r.singular.as_deref()?;
        Some(SingularityReactorState {
            auto: r.auto_temp,
            power_on: r.power_on,
            singularity: wire_id(s.held.and_then(|h| self.sim.net_id(h))),
            feeding: Quant(r.target_fission_rate),
            containment: Quant(r.target_containment()),
            amplitude: Quant(s.field.own[0]),
            offset: Quant(s.field.own[1]),
            target_amplitude: Quant(s.field.wanted[0]),
            target_offset: Quant(s.field.wanted[1]),
            success: Quant(r.skill),
            match_error: Quant(s.field.error),
        })
    }

    fn steering(&self) -> Option<SteeringState> {
        let s = self.get::<Steering>()?;
        let mode = if !s.autopilot() {
            SteeringMode::Manual {
                input: s.steering_input(),
                target_velocity: s.target_velocity(),
                adjust_speed: s.adjust_speed,
            }
        } else if let Some(at) = s.position {
            SteeringMode::Maintain(at)
        } else {
            SteeringMode::Destination {
                to_start: s.level_start_selected(),
            }
        };
        Some(SteeringState {
            docking_clicked: false,
            user: self.character(s.user),
            mode,
        })
    }

    fn sonar(&self) -> Option<Option<SonarState>> {
        let s = self.get::<Sonar>()?;
        let turn = s.direction[1].atan2(s.direction[0]).rem_euclid(TAU) / TAU;
        Some(s.active.then_some(SonarState {
            zoom: Quant(s.zoom()),
            ping_direction: s.directional.then_some(Quant(turn)),
            mineral_scanner: s.use_mineral_scanner,
        }))
    }

    fn battery(&self) -> Option<BatteryState> {
        let Role::Battery(b) = &self.device()?.role else {
            return None;
        };
        let share = b.recharge_speed() / b.max_recharge_speed();
        Some(BatteryState {
            // A hair more, so that 7 × 0.1 is still seven tenths.
            recharge: Int((share * 10.0 + 1e-3) as i32),
            charge: Quant(fraction(b.charge(), 0.0, b.effective_capacity())),
        })
    }

    fn distributor(&self, part: usize) -> Option<DistributorState> {
        let Role::Distributor(_, d) = &self.device()?.role else {
            return None;
        };
        let g = d.groups.get(part / 2)?;
        let change = if part.is_multiple_of(2) {
            DistributorChange::Name(g.name.clone().unwrap_or_default())
        } else {
            DistributorChange::Ratio((g.ratio() * 20.0).round_ties_even() as i32)
        };
        Some(DistributorState {
            group: i32::try_from(part / 2).ok()?,
            change,
        })
    }

    fn repair(&self) -> Option<RepairableState> {
        let u = self.get::<ItemRepair>()?.unit(self.index)?;
        let fixer = self.character(u.fixer);
        Some(RepairableState {
            deterioration_timer: u.deterioration_timer,
            force_deterioration_timer: u.forced_timer,
            tinkering_duration: u.tinkering_duration,
            tinkering_strength: u.tinkering_strength,
            tinkering_powers_devices: u.tinkering_powers_devices,
            fixer,
            action: action_to_wire(u.action),
        })
    }

    fn interface(&self) -> Option<Vec<InterfaceValue>> {
        let Logic::CustomInterface(c) = self.logic()? else {
            return None;
        };
        let value = |e: &abyssal_sim::sim::signals::panels::UiElement| match e.kind {
            ElementKind::Button => InterfaceValue::Button {
                user: 0,
                pressed: false,
            },
            ElementKind::TickBox => InterfaceValue::TickBox(e.state),
            ElementKind::TextBox | ElementKind::NumberInput => {
                InterfaceValue::Text(e.signal.clone())
            }
        };
        Some(c.elements.iter().map(value).collect())
    }

    fn wifi(&self) -> Option<WifiState> {
        let w = match self.logic() {
            Some(Logic::Wifi(w)) => w,
            // A radio that somebody carries.
            _ => &self.get::<abyssal_sim::sim::crew::RuntimeWifi>()?.0,
        };
        Some(WifiState {
            channel: Int(w.channel),
            memory: w.channel_memory.map(Int),
        })
    }

    fn blueprint(&self) -> Option<BlueprintState> {
        let b = self.get::<Blueprint>()?;
        let r = &b.rules;
        let most = &r.most;
        Some(BlueprintState {
            item: b.places.1.clone(),
            limits: [most.outpost, most.submarine, most.module, most.hull],
            attaches_to_floor: r.on_floor,
            inside_doors: r.in_doorways,
            depth_editing: r.depth_editing,
            flipping: r.flipping,
            not_over: r.not_over.join(","),
        })
    }
}

/// The number of the event "somebody takes something back" of a catalog.
const TAKES_BACK: u8 = 1;
/// The number of the event "it has been taken back".
const TAKEN_BACK: u8 = 2;

/// What is taken back with a catalog and who does it, as its event has it.
fn catalog_work_to_wire(work: Option<(EntityId, EntityId)>) -> Vec<u8> {
    let (target, user) = work.map_or((0, 0), |(target, user)| (target.0, user.0));
    let mut bytes = vec![TAKES_BACK];
    bytes.extend(target.to_le_bytes());
    bytes.extend(user.to_le_bytes());
    bytes
}

/// The same back; the outer `None`: the event is about something else.
pub(super) fn catalog_work_of_wire(bytes: &[u8]) -> Option<Option<(EntityId, EntityId)>> {
    match *bytes {
        [TAKES_BACK, a, b, c, d, ..] => {
            let (target, user) = (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]));
            let both = target != 0 && user != 0;
            Some(both.then_some((EntityId(target), EntityId(user))))
        }
        [TAKEN_BACK, ..] => Some(None),
        _ => None,
    }
}

/// A repair action on the wire. Tinkering is 3, which the two bits still hold.
pub(super) fn action_to_wire(action: RepairAction) -> Int<0, 3> {
    Int(action as i32)
}

/// A turret's direction as a fraction of its turning range.
pub(super) fn turn_fraction(rotation: f32, [low, high]: [f32; 2]) -> f32 {
    let mut r = rotation;
    if !r.is_finite() {
        return 0.0;
    }
    if r < low {
        r += ((low - r) / TAU).ceil() * TAU;
    }
    if r > high {
        r -= ((r - high) / TAU).ceil() * TAU;
    }
    fraction(r, low, high)
}

pub(super) fn panel_to_wire(
    user: u16,
    wires: &abyssal_sim::sim::net::panels::PanelWires,
) -> PanelState {
    let ids = |w: &Vec<EntityId>| w.iter().map(|i| i.0).collect::<Vec<u16>>();
    PanelState {
        user,
        connections: wires.connections.iter().map(ids).collect(),
        disconnected: ids(&wires.hanging),
    }
}

pub(super) fn stuck_to_wire(s: Stuck) -> ProjectileStuck {
    let part = |i: usize| u8::try_from(i).unwrap_or(0);
    ProjectileStuck {
        submarine: wire_id(s.submarine),
        hull: wire_id(s.hull),
        position: s.position,
        axis: s.axis,
        target: match s.to {
            StuckTo::Wall(id, body) => StickTarget::Structure(id.0, part(body)),
            StuckTo::Limb(id, limb) => StickTarget::Limb(id.0, part(limb)),
            StuckTo::Character(id) => StickTarget::Character(id.0),
            StuckTo::Item(id) => StickTarget::Item(id.0),
            StuckTo::Submarine(id) => StickTarget::Submarine(id.0),
            StuckTo::Other => StickTarget::Unknown,
        },
    }
}

/// How many parts the state of a component has.
pub(super) fn parts(sim: &Simulation, entity: Entity, kind: &ComponentKind) -> usize {
    let world = sim.world();
    match kind {
        ComponentKind::Wire => {
            let nodes = world.get::<WireState>(entity).map_or(0, |w| w.nodes.len());
            nodes.div_ceil(NODES).max(1)
        }
        ComponentKind::Growable { .. } => {
            let vines = world.get::<Plant>(entity).map_or(0, |p| p.vines.len());
            vines.div_ceil(VINES).max(1)
        }
        ComponentKind::PowerDistributor { groups } => {
            usize::try_from(*groups).unwrap_or(0).max(1) * 2
        }
        _ => 1,
    }
}
