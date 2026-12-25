// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server does with what a client asks of a component.
//!
//! Rules: `docs/specs/net-entity-events.md` §13.1.

use abyssal_sim::sim::PumpState;
use abyssal_sim::sim::gardening::planter::Work;
use abyssal_sim::sim::makers::NetMaker;
use abyssal_sim::sim::net::panels::ElementChange;
use abyssal_sim::sim::power::Role;
use abyssal_sim::sim::repair::RepairAction;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, Simulation};

use super::super::circuit_box::serve_box_wish;
use super::apply::wires_from_wire;
use super::apply::{action_from_wire, from_wire, set_group, set_sonar, set_wifi, steer};
use super::request::*;
use crate::item_events::*;

/// The skill of navigation terminals.
const HELM: &str = "helm";

/// Does what a client asks of the component `index` of `item`, if its character `sender` may
/// (`net-entity-events.md` §13.1). Whatever comes of it, the client is owed the state: see
/// [`super::Told::forget`].
pub fn apply_component_request(
    sim: &mut Simulation,
    sender: Option<EntityId>,
    item: EntityId,
    index: usize,
    request: &ComponentRequest,
) {
    let Some(who) = sender.filter(|&w| {
        let c = sim.net_entity(w);
        c.and_then(|c| sim.net_character_id(c)).is_some()
    }) else {
        tracing::debug!("a request for item {} from nobody", item.0);
        return;
    };
    if sim.net_entity(item).is_none() {
        tracing::debug!("a request for item {}, which is not here", item.0);
        return;
    }
    Server {
        sim,
        who,
        item,
        index,
    }
    .serve(request);
}

struct Server<'a> {
    sim: &'a mut Simulation,
    who: EntityId,
    item: EntityId,
    index: usize,
}

impl Server<'_> {
    /// The character can interact with the item from where it is.
    fn access(&self, item: EntityId) -> bool {
        self.sim.can_interact_with(self.who, item).is_some()
    }

    fn serve(&mut self, request: &ComponentRequest) {
        use ComponentRequest as R;
        let (who, item, index) = (self.who, self.item, self.index);
        // These have rules of their own for who may.
        match request {
            R::CustomInterface(wishes) => return self.interface(wishes),
            R::ResourceGenerator(r) => return self.maker(r),
            R::LinkTool(l) => {
                if self.sim.net_link_tool(who).is_some_and(|t| t.0 == item) {
                    let (first, second) = (EntityId(l.first), EntityId(l.second));
                    self.sim.net_link(who, first, second, l.unlink);
                }
                return;
            }
            R::ConnectionPanel(p) => return self.rewire(p),
            _ => {}
        }
        if !self.access(item) {
            tracing::debug!("character {} is not at item {}", who.0, item.0);
            return;
        }
        let user = self.sim.net_entity(who);
        let sim = &mut *self.sim;
        match request {
            R::Holdable(a) => {
                sim.net_attach(item, who, a.position, a.sprite_depth, a.flipped);
            }
            R::Planter(work) => match work {
                PlanterRequest::Uproot => {
                    sim.start_planter_work(who, item, Work::PlantOrUproot);
                }
                PlanterRequest::Plant(seed) => {
                    let Some(seed) = from_wire(*seed) else {
                        return;
                    };
                    if self.access(seed)
                        && let Err(why) = self.sim.plant_seed(who, item, seed)
                    {
                        tracing::debug!("item {} cannot be planted: {why}", seed.0);
                    }
                }
                PlanterRequest::Settings(level) => sim.set_planter_target(item, level.0),
                PlanterRequest::Empty => {
                    sim.start_planter_work(who, item, Work::Empty);
                }
            },
            R::Deconstructor(on) => sim.set_deconstructor_active(item, *on, Some(who)),
            R::Engine(force) => {
                if let Some(mut e) = sim.engine_mut(item) {
                    e.last_received = None;
                    e.target_force = force.0 as f32 * 10.0;
                    e.user = user;
                }
            }
            R::Fabricator(f) => {
                if f.recipe == 0 {
                    sim.cancel_fabrication(item);
                    return;
                }
                let running = sim.fabricator_view(item).and_then(|v| v.recipe);
                if running != Some(f.recipe) {
                    sim.start_fabrication(item, f.recipe, Some(who), f.amount.0);
                }
            }
            R::Pump(p) => {
                let free = sim
                    .pump(item)
                    .is_some_and(|p: &PumpState| p.speed_lock <= 0.0);
                sim.power_mut().set_active(item, index, p.active);
                if let Some(mut pump) = sim.pump_mut(item) {
                    if free {
                        pump.target_level = None;
                    }
                    pump.set_flow(p.flow.0 as f32 * 10.0);
                }
            }
            R::Reactor(r) => {
                let hotter = sim.reactor(item).is_some_and(|s| {
                    (s.auto_temp && !r.auto_temp)
                        || r.turbine.0 < s.target_turbine_output
                        || r.fission.0 > s.target_fission_rate
                        || (r.power_on && !s.power_on)
                });
                if hotter {
                    sim.blame_for_reactor(item, who);
                }
                if let Some(mut s) = sim.reactor_mut(item) {
                    s.auto_temp = r.auto_temp;
                    s.power_on = r.power_on;
                    s.target_fission_rate = r.fission.0;
                    s.target_turbine_output = r.turbine.0;
                    // A fresh press only: the boost that a client still has fades here as well.
                    if s.boost().abs() < 22.5 {
                        s.set_boost(r.boost.0);
                    }
                }
                sim.net_operate_reactor(item, who);
            }
            R::SingularityReactor(r) => {
                if let Some(mut s) = sim.reactor_mut(item) {
                    s.auto_temp = r.auto;
                    s.power_on = r.power_on;
                    s.target_fission_rate = r.feeding.0;
                    s.set_target_containment(r.containment.0);
                    if let Some(x) = s.singular.as_deref_mut() {
                        x.field.own = [r.amplitude.0, r.offset.0];
                        x.field.error = r.match_error.0;
                    }
                }
                sim.net_operate_reactor(item, who);
            }
            R::Steering(s) => {
                if s.docking_clicked {
                    sim.press_docking_button(item, Some(who));
                }
                let skill = sim.skill_level(who, HELM);
                let velocity = sim.steering(item).map(|s| s.target_velocity());
                let mode = match s.mode {
                    SteeringWish::Manual(input) => SteeringMode::Manual {
                        input,
                        target_velocity: velocity.unwrap_or_default(),
                        adjust_speed: 0.2 + 0.8 * skill / 100.0,
                    },
                    SteeringWish::Maintain(at) => SteeringMode::Maintain(at),
                    SteeringWish::Destination { to_start } => {
                        SteeringMode::Destination { to_start }
                    }
                };
                steer(sim, item, &mode);
                if let Some(mut s) = sim.steering_mut(item) {
                    s.user = user;
                }
            }
            R::Sonar(s) => set_sonar(sim, item, s.as_ref()),
            R::PowerContainer(speed) => {
                if let Some(d) = sim.power_mut().device_of_mut(item, index)
                    && let Role::Battery(b) = &mut d.role
                {
                    let most = b.max_recharge_speed();
                    b.set_recharge_speed(speed.0 as f32 / 10.0 * most);
                }
            }
            R::PowerDistributor(d) => set_group(sim, item, index, d),
            R::Repairable(r) => self.repair(r),
            R::ButtonTerminal(button) => {
                let Ok(button) = usize::try_from(*button) else {
                    return;
                };
                if sim.net_press_terminal(item, index, button, Some(who), false) {
                    sim.note_press(item, index, button);
                }
            }
            R::Terminal(text) => {
                let readonly =
                    { sim.net_entity(item) }.is_none_or(|e| sim.net_terminal_readonly(e, index));
                if !readonly && sim.net_enter_text(item, index, text) {
                    sim.note_line(item, index, text);
                }
            }
            R::WifiComponent(w) => set_wifi(sim, item, index, w),
            R::Wire(count, last) => {
                sim.net_set_nodes(item, usize::from(*count), last.unwrap_or_default());
            }
            R::LaunchButton(launch) => {
                if *launch {
                    sim.launch(item, index, who);
                }
            }
            R::TurretControlPanel(p) => {
                let pressing = { sim.net_entity(item) }.is_some_and(|e| {
                    use abyssal_sim::sim::misc_items::MiscKind;
                    match sim.net_misc(e, index) {
                        // Only who presses the button lets go of it.
                        Some(MiscKind::GunPanel(g)) => g.firing() && g.user() != user,
                        _ => false,
                    }
                });
                let turned = p.turned.then_some(p.rotation);
                sim.told_gun_panel(item, index, turned, p.firing || pressing);
                if p.firing || !pressing {
                    sim.set_gun_panel_user(item, index, Some(who));
                }
            }
            R::CircuitBox(wish) => {
                let equipped = sim.net_has_tools(who, item, index);
                serve_box_wish(sim, who, item, wish, equipped);
            }
            // `net-client-simulation.md`, "Left out".
            R::DockingPort(_)
            | R::SwappableProsthetic(_)
            | R::LineDrawer(_)
            | R::ItemCatalog(_) => {
                tracing::debug!("item {}: a request that is not supported", item.0);
            }
            R::CustomInterface(_)
            | R::ResourceGenerator(_)
            | R::LinkTool(_)
            | R::ConnectionPanel(_) => {}
        }
    }

    fn repair(&mut self, r: &RepairRequest) {
        let (who, item, index) = (self.who, self.item, self.index);
        if !self.sim.net_has_tools(who, item, index) {
            return;
        }
        let action = action_from_wire(r.action.0);
        if action == RepairAction::None {
            if let Err(why) = self.sim.component_repair_boost(who, item, index, r.success) {
                tracing::debug!("item {}: no repair to speed up: {why}", item.0);
            }
            return;
        }
        let me = self.sim.net_entity(who);
        let unit = self.sim.item_repair(item).and_then(|u| u.unit(index));
        let same = unit.is_some_and(|u| u.fixer.is_some() && u.fixer == me && u.action == action);
        if !same && let Err(why) = self.sim.request_component_repair(who, item, index, action) {
            tracing::debug!("item {}: no repair: {why}", item.0);
        }
    }

    fn rewire(&mut self, p: &PanelRequest) {
        let (who, item) = (self.who, self.item);
        if !self.sim.net_rewiring_allowed(item) || !self.access(item) {
            return;
        }
        let wanted = wires_from_wire(&p.connections, &p.disconnected);
        let Some(now) = self.sim.net_panel(item) else {
            return;
        };
        let here =
            |w: &EntityId| now.hanging.contains(w) || now.connections.iter().any(|c| c.contains(w));
        // Wires that are new to the panel must be in reach.
        let foreign = { wanted.connections.iter().flatten() }
            .filter(|&w| !here(w))
            .any(|&w| self.sim.net_entity(w).is_some() && !self.access(w));
        if foreign || !self.sim.net_wiring_roll(who, item) {
            return;
        }
        self.sim.net_rewire(who, item, &wanted);
    }

    fn interface(&mut self, wishes: &[InterfaceWish]) {
        let (who, item, index) = (self.who, self.item, self.index);
        let Some(e) = self.sim.net_entity(item) else {
            return;
        };
        let flag = |name: &str| self.sim.net_component_flag(e, index, name);
        if !self.sim.net_interface_enabled(e, index)
            || (flag("disablewhenoperatedbyother") && self.sim.net_operated_by_other(e, Some(who)))
        {
            return;
        }
        let worn = flag("drawhudwhenequipped") && self.sim.net_carries(who, item);
        if !worn && !self.access(item) {
            return;
        }
        // One press at most, as from the interface.
        let mut pressed = None;
        for (element, wish) in wishes.iter().enumerate() {
            let change = match wish {
                InterfaceWish::Text(t) => {
                    if !self.fits(element, t) {
                        continue;
                    }
                    ElementChange::Text(t.clone())
                }
                InterfaceWish::TickBox(on) => ElementChange::TickBox(*on),
                InterfaceWish::Button(true) => {
                    pressed = Some(element);
                    ElementChange::Press(Some(who))
                }
                InterfaceWish::Button(false) => continue,
            };
            self.sim.net_change_element(item, index, element, &change);
        }
        if let Some(element) = pressed {
            self.sim.note_element(item, index, element, who);
        }
    }

    /// Number fields take numbers only.
    fn fits(&self, element: usize, text: &str) -> bool {
        use abyssal_sim::sim::signals::panels::ElementKind;
        let logic =
            { self.sim.net_entity(self.item) }.and_then(|e| self.sim.net_logic(e, self.index));
        let Some(Logic::CustomInterface(c)) = logic else {
            return false;
        };
        c.elements.get(element).is_some_and(|e| match e.kind {
            ElementKind::NumberInput => text.trim().parse::<f32>().is_ok_and(f32::is_finite),
            _ => true,
        })
    }

    fn maker(&mut self, r: &GeneratorRequest) {
        let Some(e) = self.sim.net_entity(self.item) else {
            return;
        };
        if let Some(now) = self.sim.net_maker(e, self.index) {
            let to = NetMaker {
                enabled: r.enabled.0.clone(),
                disabled: r.disabled.0.clone(),
                ..now
            };
            self.sim.set_net_maker(self.item, self.index, &to);
        }
    }
}
