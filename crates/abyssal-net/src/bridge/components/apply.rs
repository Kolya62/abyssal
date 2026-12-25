// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client does with the state of a component that the server told.
//!
//! Rules: `docs/specs/net-client-simulation.md`, "Item components" §3.

use std::f32::consts::TAU;

use abyssal_content::home_harbor::catalogs::{Limits, PlacingRules};
use abyssal_sim::sim::Destination;
use abyssal_sim::sim::ballast_flora::Foliage as SimFoliage;
use abyssal_sim::sim::fabricators::FabState;
use abyssal_sim::sim::gardening::{Plant, Planter};
use abyssal_sim::sim::makers::NetMaker;
use abyssal_sim::sim::net::ProjectileShot;
use abyssal_sim::sim::net::items::{RopeEnd, Stuck, StuckTo, ToldVine};
use abyssal_sim::sim::net::machines::{ToldDoor, ToldFabricator, ToldRepair};
use abyssal_sim::sim::net::panels::{ElementChange, PanelWires};
use abyssal_sim::sim::power::Role;
use abyssal_sim::sim::repair::RepairAction;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::sim::weapons::Weapon;
use abyssal_sim::{EntityId, Simulation};

use super::super::circuit_box::apply_box_news;
use super::read::{NODES, SEA_SALT, catalog_work_of_wire};
use crate::item_events::*;

/// Matches original behaviour: the projectile id that says a turret shot without one.
pub(super) const NO_PROJECTILE: u16 = u16::MAX;

/// The entity of an id on the wire; 0 is nobody.
pub(super) fn from_wire(id: u16) -> Option<EntityId> {
    (id != 0).then_some(EntityId(id))
}

pub(super) fn action_from_wire(action: i32) -> RepairAction {
    match action {
        1 => RepairAction::Repair,
        2 => RepairAction::Sabotage,
        3 => RepairAction::Tinker,
        _ => RepairAction::None,
    }
}

pub(super) fn wires_from_wire(connections: &[Vec<u16>], hanging: &[u16]) -> PanelWires {
    let ids = |v: &[u16]| v.iter().filter_map(|&w| from_wire(w)).collect();
    PanelWires {
        connections: connections.iter().map(|c| ids(c)).collect(),
        hanging: ids(hanging),
    }
}

/// Applies the state a server told (see the module documentation). Items and components that do
/// not exist here are ignored.
pub fn apply_component_state(
    sim: &mut Simulation,
    item: EntityId,
    index: usize,
    state: &ComponentState,
) {
    if sim.net_entity(item).is_none() {
        tracing::debug!("a state for item {}, which is not here", item.0);
        return;
    }
    sim.as_told(|sim| {
        Teller { sim, item, index }.apply(state);
    });
}

struct Teller<'a> {
    sim: &'a mut Simulation,
    item: EntityId,
    index: usize,
}

impl Teller<'_> {
    fn apply(&mut self, state: &ComponentState) {
        use ComponentState as S;
        let (item, index) = (self.item, self.index);
        let sim = &mut *self.sim;
        match state {
            S::Pickable(picker) => sim.told_picker(item, index, from_wire(*picker)),
            S::Holdable(s) => {
                sim.told_picker(item, index, from_wire(s.picker));
                if let Some(a) = &s.attach {
                    sim.told_attachment(
                        item,
                        index,
                        a.attached,
                        a.position,
                        from_wire(a.submarine),
                        from_wire(a.attacher),
                    );
                }
            }
            S::Wearable(s) => {
                sim.told_variant(item, s.variant);
                sim.told_picker(item, index, from_wire(s.picker));
            }
            S::Door(s) => {
                sim.told_picker(item, index, from_wire(s.picker));
                let door = ToldDoor {
                    open: s.open,
                    broken: s.broken,
                    forced: s.forced,
                    stuck: s.stuck,
                    jammed: s.jammed,
                    weld: s.weld.0,
                    user: from_wire(s.last_user),
                };
                sim.told_door(item, door);
            }
            S::Planter(s) => self.planter(s),
            S::DockingPort(s) => {
                let to = s.as_ref().map(|d| (EntityId(d.target), d.locked));
                sim.told_docking(item, to);
            }
            S::GeneticMaterial(s) => sim.told_gene(item, s.tainted, s.effect),
            S::Growable(s) => self.plant(s),
            S::LevelResource(timer) => sim.told_cutting(item, *timer),
            S::Scanner(timer) => sim.told_scan(item, *timer),
            S::ItemLabel(text) => sim.told_label(item, index, text),
            S::LightComponent(on) => sim.told_light(item, index, *on),
            S::RelayComponent(on) => sim.told_relay(item, index, *on),
            S::Controller(s) => sim.told_controller(item, index, s.state, from_wire(s.user)),
            S::Deconstructor(s) => {
                sim.told_deconstructor(item, s.active, from_wire(s.user), s.progress);
            }
            S::Engine(s) => {
                let user = from_wire(s.user).and_then(|u| sim.net_entity(u));
                if let Some(mut e) = sim.engine_mut(item) {
                    e.target_force = s.target_force.0 as f32 * 10.0;
                    if user.is_some() {
                        e.user = user;
                    }
                }
            }
            S::Fabricator(s) => {
                let told = ToldFabricator {
                    state: match s.state {
                        1 => FabState::Active,
                        2 => FabState::Paused,
                        _ => FabState::Stopped,
                    },
                    amount: s.amount.0,
                    remaining: s.remaining.0,
                    time_left: s.time_left,
                    recipe: (s.recipe != 0).then_some(s.recipe),
                    user: from_wire(s.user),
                    used_up: s.used_up.clone(),
                };
                sim.told_fabricator(item, told);
            }
            S::Pump(s) => {
                sim.power_mut().set_active(item, index, s.active);
                if let Some(mut p) = sim.pump_mut(item) {
                    p.set_flow(s.flow.0 as f32 * 10.0);
                    p.hijacked = s.hijacked;
                    p.disabled = s.disabled;
                    p.target_level = s.target_level;
                }
            }
            S::Reactor(s) => {
                if let Some(mut r) = sim.reactor_mut(item) {
                    r.auto_temp = s.auto_temp;
                    r.power_on = s.power_on;
                    r.set_temperature(s.temperature.0);
                    r.target_fission_rate = s.fission.0;
                    r.target_turbine_output = s.turbine.0;
                    r.skill = s.success.0;
                    r.set_boost(s.boost.0);
                }
            }
            S::SingularityReactor(s) => self.singularity_reactor(s),
            S::Steering(s) => {
                if s.docking_clicked {
                    sim.press_docking_button(item, from_wire(s.user));
                }
                steer(sim, item, &s.mode);
                let user = from_wire(s.user).and_then(|u| sim.net_entity(u));
                if let Some(mut st) = sim.steering_mut(item) {
                    st.user = user;
                }
            }
            S::Sonar(s) => set_sonar(sim, item, s.as_ref()),
            S::PowerContainer(s) => {
                if let Some(d) = sim.power_mut().device_of_mut(item, index)
                    && let Role::Battery(b) = &mut d.role
                {
                    let most = b.max_recharge_speed();
                    b.set_recharge_speed(s.recharge.0 as f32 / 10.0 * most);
                    let capacity = b.effective_capacity();
                    b.set_charge(s.charge.0 * capacity);
                    b.last_sent_charge = b.charge();
                }
            }
            S::PowerDistributor(s) => set_group(sim, item, index, s),
            S::Projectile(s) => {
                if let Some(s) = s {
                    self.flight(s);
                }
            }
            S::PropelledProjectile(s) => {
                if let Some(s) = &s.flight {
                    self.flight(s);
                }
                self.propulsion(&s.propulsion);
            }
            S::Repairable(s) => {
                let told = ToldRepair {
                    deterioration_timer: s.deterioration_timer,
                    forced_timer: s.force_deterioration_timer,
                    tinkering_duration: s.tinkering_duration,
                    tinkering_strength: s.tinkering_strength,
                    tinkering_powers_devices: s.tinkering_powers_devices,
                    fixer: from_wire(s.fixer),
                    action: action_from_wire(s.action.0),
                };
                sim.told_repair(item, index, told);
            }
            S::Rope(ends) => {
                let ends = ends.as_ref().map(|r| {
                    let near = from_wire(r.source).map(|s| match r.limb {
                        0 => RopeEnd::Item(s),
                        limb => RopeEnd::Limb(s, usize::from(limb)),
                    });
                    (from_wire(r.target), near)
                });
                sim.told_rope(item, ends);
            }
            S::ButtonTerminal(button) => {
                if let Ok(b) = usize::try_from(*button) {
                    sim.net_press_terminal(item, index, b, None, true);
                }
            }
            S::ConnectionPanel(s) => {
                let wires = wires_from_wire(&s.connections, &s.disconnected);
                sim.told_panel(item, from_wire(s.user), &wires);
            }
            S::ConnectionSelector(k) => {
                sim.net_change_logic(item, index, |l| {
                    if let Logic::Selector(s) = l {
                        s.set_selection(*k);
                    }
                });
            }
            S::CustomInterface(values) => {
                for (element, value) in values.iter().enumerate() {
                    let change = match value {
                        InterfaceValue::Text(t) => ElementChange::Text(t.clone()),
                        InterfaceValue::TickBox(on) => ElementChange::TickBox(*on),
                        InterfaceValue::Button { user, pressed } if *pressed => {
                            ElementChange::Press(from_wire(*user))
                        }
                        InterfaceValue::Button { .. } => continue,
                    };
                    sim.net_change_element(item, index, element, &change);
                }
            }
            S::MemoryComponent(value) => {
                sim.net_change_logic(item, index, |l| {
                    if let Logic::Memory(m) = l {
                        m.value.clone_from(value);
                    }
                });
            }
            S::Terminal(text) => {
                sim.net_enter_text(item, index, text);
            }
            S::WifiComponent(s) => set_wifi(sim, item, index, s),
            S::Wire(s) => {
                let first = usize::try_from(s.part.0).unwrap_or(0) * NODES;
                sim.told_nodes(item, first, &s.nodes);
            }
            S::TriggerComponent(v) => sim.told_fluctuation(item, index, v.0),
            S::ElectricalDischarger(user) => sim.told_discharge(item, index, from_wire(*user)),
            S::LinkedController(who) => sim.told_occupant(item, from_wire(*who)),
            S::Turret(s) => self.turret(s),
            S::ResourceGenerator(s) => {
                let to = NetMaker {
                    id: s.unique_id,
                    active: s.active,
                    enabled: s.enabled.clone(),
                    disabled: s.disabled.clone(),
                };
                sim.set_net_maker(item, index, &to);
            }
            S::InfestableVent(s) => sim.told_nest(item, s.infested, s.progress),
            S::LaunchButton(s) => {
                if s.launched && !sim.launched(item, index) {
                    sim.launch(item, index, EntityId(0));
                }
            }
            S::LinkTool(s) => sim.told_link(EntityId(s.first), EntityId(s.second), !s.unlink),
            S::Singularity(s) => {
                let drift = s.escaped.map(|[time, x, y]| (time, [x, y]));
                sim.told_singularity(item, s.strength.0, drift);
            }
            S::TurretControlPanel(s) => {
                sim.told_gun_panel(item, index, Some(s.rotation), s.firing);
            }
            S::CircuitBox(news) => apply_box_news(sim, item, news),
            S::ItemCatalog(bytes) => {
                // A purchase says nothing that the blueprint does not say itself.
                if let Some(work) = catalog_work_of_wire(bytes) {
                    sim.net_set_catalog_work(item, index, work);
                }
            }
            S::ItemCatalogBlueprint(b) => {
                let [outpost, submarine, module, hull] = b.limits;
                let rules = PlacingRules {
                    most: Limits {
                        outpost,
                        submarine,
                        module,
                        hull,
                    },
                    on_floor: b.attaches_to_floor,
                    in_doorways: b.inside_doors,
                    depth_editing: b.depth_editing,
                    flipping: b.flipping,
                    // Matches original behaviour: the usual depths; they are not told.
                    depths: [0.6, 0.9],
                    depth: None,
                    not_over: { b.not_over.split(',') }
                        .filter(|t| !t.trim().is_empty())
                        .map(str::to_lowercase)
                        .collect(),
                };
                sim.net_set_blueprint(item, &b.item, rules);
            }
            // `net-client-simulation.md`, "Left out".
            S::LineDrawer(_) | S::SwappableProsthetic(_) => {
                tracing::debug!("item {}: a state of component {index} is not used", item.0);
            }
        }
    }

    fn planter(&mut self, s: &PlanterState) {
        let picker = from_wire(s.picker);
        self.sim
            .told_planter_work(self.item, self.index, picker, s.pick_completed);
        self.sim.edit_planter(self.item, |p: &mut Planter| {
            p.set_water(s.water.0 * p.def.max_water);
            p.set_fertilizer(s.fertilizer.0 * p.def.fertilizer_capacity);
            p.set_salinity(s.salinity.0 * SEA_SALT);
            p.set_target_water(s.target_water.0);
        });
    }

    fn plant(&mut self, s: &GrowableState) {
        let Some(ranges) = self.sim.plant(self.item).map(|p: &Plant| {
            let p = &p.props;
            [
                [p.min_flower_rotation, p.max_flower_rotation],
                [p.min_leaf_rotation, p.max_leaf_rotation],
            ]
        }) else {
            return;
        };
        let foliage = |f: &Foliage, [low, high]: [f32; 2]| SimFoliage {
            variant: f.variant.0,
            rotation: low + f.rotation.0 * (high - low),
            scale: f.scale.0,
        };
        let vines: Vec<ToldVine> = { s.chunk.iter() }
            .flat_map(|c| &c.vines)
            .map(|v| ToldVine {
                kind: v.sides.0.clamp(0, 15) as u8,
                flower: foliage(&v.flower, ranges[0]),
                leaf: foliage(&v.leaf, ranges[1]),
                tile: [v.x as i8, v.y as i8],
            })
            .collect();
        let told = s.chunk.as_ref().and_then(|c| {
            let first = usize::try_from(c.offset).ok()?;
            Some((first, c.grow_immediately, vines.as_slice()))
        });
        self.sim.told_plant(self.item, s.health.0, told);
    }

    fn singularity_reactor(&mut self, s: &SingularityReactorState) {
        let held = from_wire(s.singularity).and_then(|h| self.sim.net_entity(h));
        // Who works the field sees the error of their own curve.
        let own = self.sim.controlled().and_then(|c| self.sim.interaction(c));
        let works = own.is_some_and(|i| i.selected == Some(self.item));
        let Some(mut r) = self.sim.reactor_mut(self.item) else {
            return;
        };
        r.auto_temp = s.auto;
        r.power_on = s.power_on;
        r.target_fission_rate = s.feeding.0;
        r.set_target_containment(s.containment.0);
        r.skill = s.success.0;
        if let Some(x) = r.singular.as_deref_mut() {
            x.field.own = [s.amplitude.0, s.offset.0];
            x.field.wanted = [s.target_amplitude.0, s.target_offset.0];
            if !works || s.auto {
                x.field.error = s.match_error.0;
            }
            x.held = held;
        }
    }

    fn flight(&mut self, s: &ProjectileState) {
        if let Some(l) = &s.launch {
            let shot = ProjectileShot {
                item: self.item,
                component: self.index,
                user: from_wire(l.user),
                position: l.position,
                rotation: l.rotation,
                spread: l.spread_counter,
                submarine: from_wire(l.submarine),
            };
            self.sim.told_projectile_shot(&shot);
        }
        let stuck = s.stuck.as_ref().map(|s| Stuck {
            submarine: from_wire(s.submarine),
            hull: from_wire(s.hull),
            position: s.position,
            axis: s.axis,
            to: match s.target {
                // 255 is what a wall without parts says.
                StickTarget::Structure(id, 255) => StuckTo::Wall(EntityId(id), 0),
                StickTarget::Structure(id, body) => StuckTo::Wall(EntityId(id), body.into()),
                StickTarget::Limb(id, limb) => StuckTo::Limb(EntityId(id), limb.into()),
                StickTarget::Character(id) => StuckTo::Character(EntityId(id)),
                StickTarget::Item(id) => StuckTo::Item(EntityId(id)),
                StickTarget::Submarine(id) => StuckTo::Submarine(EntityId(id)),
                StickTarget::LevelWall(_) | StickTarget::Unknown => StuckTo::Other,
            },
        });
        self.sim.told_stuck(self.item, stuck);
    }

    fn propulsion(&mut self, p: &Propulsion) {
        let launcher = match p {
            Propulsion::Tracking(t) => from_wire(*t).and_then(|t| self.sim.net_entity(t)),
            Propulsion::Oscillation(_) => None,
        };
        let Some(e) = self.sim.net_entity(self.item) else {
            return;
        };
        let mut weapon = self.sim.world_mut().get_mut::<Weapon>(e);
        let Some(s) = weapon.as_mut().and_then(|w| w.projectile.as_mut()) else {
            return;
        };
        match p {
            Propulsion::Tracking(_) => s.launcher = launcher,
            Propulsion::Oscillation(t) if t.is_finite() => s.phase = *t,
            Propulsion::Oscillation(_) => {}
        }
    }

    fn turret(&mut self, s: &TurretState) {
        let Some(limits) = turret_limits(self.sim, self.item) else {
            return;
        };
        let rotation = limits[0] + s.rotation.0 * (limits[1] - limits[0]);
        match s.projectile {
            0 => self.sim.told_aim(self.item, rotation),
            NO_PROJECTILE => self.sim.told_shot(self.item, None, rotation),
            id => self.sim.told_shot(self.item, Some(EntityId(id)), rotation),
        }
    }
}

/// The turning range of a turret (rad).
pub(super) fn turret_limits(sim: &Simulation, item: EntityId) -> Option<[f32; 2]> {
    let w = sim.world().get::<Weapon>(sim.net_entity(item)?)?;
    Some(w.turret.as_ref()?.limits)
}

/// Sets how a navigation terminal steers.
pub(super) fn steer(sim: &mut Simulation, item: EntityId, mode: &SteeringMode) {
    let Some(mut s) = sim.steering_mut(item) else {
        return;
    };
    match mode {
        SteeringMode::Manual {
            input,
            target_velocity,
            adjust_speed,
        } => {
            s.set_autopilot(false);
            s.set_steering_input(*input);
            s.set_target_velocity(*target_velocity);
            s.adjust_speed = *adjust_speed;
        }
        SteeringMode::Maintain(at) => {
            if at.iter().all(|v| v.is_finite()) {
                s.hold(*at);
            }
        }
        SteeringMode::Destination { to_start } => {
            s.set_level_destination(if *to_start {
                Destination::LevelStart
            } else {
                Destination::LevelEnd
            });
        }
    }
    s.refresh_pending = false;
}

/// Sets a sonar; `None`: it is passive.
pub(super) fn set_sonar(sim: &mut Simulation, item: EntityId, state: Option<&SonarState>) {
    let Some(mut s) = sim.sonar_mut(item) else {
        return;
    };
    s.active = state.is_some();
    let Some(to) = state else {
        return;
    };
    s.set_zoom(to.zoom.0);
    s.directional = to.ping_direction.is_some();
    if let Some(turn) = to.ping_direction {
        let (y, x) = (turn.0 * TAU).sin_cos();
        s.direction = [x, y];
    }
    s.use_mineral_scanner = to.mineral_scanner;
}

/// Changes a group of a power distributor.
pub(super) fn set_group(
    sim: &mut Simulation,
    item: EntityId,
    index: usize,
    state: &DistributorState,
) {
    /// Matches original behaviour: a group's name has at most so many letters.
    const LONGEST_NAME: usize = 32;
    let mut net = sim.power_mut();
    let Some(Role::Distributor(_, d)) = net.device_of_mut(item, index).map(|d| &mut d.role) else {
        return;
    };
    let group = usize::try_from(state.group).ok();
    let Some(g) = group.and_then(|g| d.groups.get_mut(g)) else {
        return;
    };
    match &state.change {
        DistributorChange::Name(name) => {
            let name: String = name.chars().take(LONGEST_NAME).collect();
            g.name = (!name.is_empty()).then_some(name);
        }
        DistributorChange::Ratio(twentieths) => g.set_ratio(*twentieths as f32 / 20.0),
    }
}

/// Sets the channels of a radio.
pub(super) fn set_wifi(sim: &mut Simulation, item: EntityId, index: usize, state: &WifiState) {
    let wired = sim.net_change_logic(item, index, |l| {
        if let Logic::Wifi(w) = l {
            w.channel = state.channel.0;
            w.channel_memory = state.memory.map(|c| c.0);
        }
    });
    if wired.is_none() {
        // A radio that somebody carries.
        sim.set_radio_channel(item, state.channel.0);
        for (i, c) in state.memory.iter().enumerate() {
            sim.set_radio_preset(item, i, c.0);
        }
    }
}
