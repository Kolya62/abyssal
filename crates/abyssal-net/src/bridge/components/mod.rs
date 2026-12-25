// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item components: their state for the clients, and what a client may ask for.
//!
//! Rules: `docs/specs/net-entity-events.md` §9, §13, `docs/specs/net-client-simulation.md`.
//!
//! **Server.** About ten times a second: take [`Simulation::take_net_actions`] and send the state of
//! each ([`action_state`]); then ask the [`Told`] of every component for its news. A client's request
//! goes through [`apply_component_request`] and is answered by telling the state again.
//!
//! **Client.** Applies what comes with [`apply_component_state`]. Of the item its player works with
//! it compares [`component_request`] with what the server has ([`settable`] of the last state) and
//! sends the difference; the player's actions become requests with [`action_request`].

mod apply;
mod read;
mod request;
mod rules;
mod serve;
mod terminal;

use abyssal_sim::sim::net::NetAction;
use abyssal_sim::sim::net::items::Stuck;
use abyssal_sim::{EntityId, Simulation};

use crate::codec::Quant;
use crate::item_events::{
    AttachState, ComponentKind, ComponentState, HoldableState, InterfaceValue, LinkChange,
    ProjectileLaunch, ProjectileState, TurretState,
};

pub use apply::apply_component_state;
pub use request::{
    AttachRequest, ComponentRequest, FabricatorRequest, GeneratorRequest, Hashes, InterfaceWish,
    PanelRequest, PlanterRequest, PumpRequest, ReactorRequest, RepairRequest,
    SingularityReactorRequest, SteeringRequest, SteeringWish, TurretPanelRequest, action_request,
    component_request, request_against, request_differs, settable,
};
pub use rules::{
    CORRECTION_DELAY, Told, Urgency, differs, holds_back, min_interval, quiet_time,
    refresh_interval, urgency,
};
pub use serve::apply_component_request;
pub use terminal::past_lines;

/// The state of the component `index` of `item` as the server tells it now; `None` if the component
/// has nothing to say (or the item is gone). Of a state with several parts it is the first.
#[must_use]
pub fn component_state(
    sim: &Simulation,
    item: EntityId,
    index: usize,
    kind: &ComponentKind,
) -> Option<ComponentState> {
    component_state_part(sim, item, index, kind, 0)
}

/// One part of a component's state (`net-client-simulation.md` §1).
#[must_use]
pub fn component_state_part(
    sim: &Simulation,
    item: EntityId,
    index: usize,
    kind: &ComponentKind,
    part: usize,
) -> Option<ComponentState> {
    if *kind == ComponentKind::Silent {
        return None;
    }
    let entity = sim.net_entity(item)?;
    read::Reader {
        sim,
        item,
        entity,
        index,
    }
    .state(kind, part)
}

/// How many parts the state of a component has now, at least one.
#[must_use]
pub fn component_parts(sim: &Simulation, item: EntityId, kind: &ComponentKind) -> usize {
    sim.net_entity(item)
        .map_or(1, |entity| read::parts(sim, entity, kind))
}

/// The state a server sends for a momentary action: the item, the component and the state. `None`
/// for actions that only a client asks for.
#[must_use]
pub fn action_state(
    sim: &Simulation,
    action: &NetAction,
) -> Option<(EntityId, usize, ComponentState)> {
    use ComponentState as S;
    let id = |e: &Option<EntityId>| e.map_or(0, |e| e.0);
    Some(match action {
        // These are no components' business.
        NetAction::Treatment { .. }
        | NetAction::Cpr { .. }
        | NetAction::Say { .. }
        | NetAction::Order { .. }
        | NetAction::Talents { .. }
        | NetAction::ResetTalents { .. }
        | NetAction::Stained { .. }
        | NetAction::GiveIn { .. }
        | NetAction::Property { .. }
        | NetAction::Mirrored { .. } => return None,
        NetAction::TerminalText {
            item,
            component,
            text,
        } => (*item, *component, S::Terminal(text.clone())),
        NetAction::ButtonTerminal {
            item,
            component,
            button,
        } => {
            let button = i32::try_from(*button).ok()?;
            (*item, *component, S::ButtonTerminal(button))
        }
        NetAction::InterfaceButton {
            item,
            component,
            element,
            user,
        } => {
            let kind = ComponentKind::CustomInterface(Vec::new());
            let S::CustomInterface(mut values) = component_state(sim, *item, *component, &kind)?
            else {
                return None;
            };
            if let Some(InterfaceValue::Button { user: by, pressed }) = values.get_mut(*element) {
                (*by, *pressed) = (id(user), true);
            }
            (*item, *component, S::CustomInterface(values))
        }
        NetAction::DockingButton {
            item,
            component,
            user,
        } => {
            let S::Steering(mut s) =
                component_state(sim, *item, *component, &ComponentKind::Steering)?
            else {
                return None;
            };
            s.docking_clicked = true;
            s.user = id(user);
            (*item, *component, S::Steering(s))
        }
        NetAction::DoorForced { item } => {
            let index = request::component_index(sim, *item, "door")?;
            let S::Door(mut d) = component_state(sim, *item, index, &ComponentKind::Door)? else {
                return None;
            };
            d.forced = true;
            (*item, index, S::Door(d))
        }
        NetAction::Attached { item, by } => {
            let index = sim.net_holdable(*item)?;
            let S::Holdable(h) = component_state(sim, *item, index, &ComponentKind::Holdable)?
            else {
                return None;
            };
            let attach = AttachState {
                attacher: by.0,
                ..h.attach?
            };
            let state = HoldableState {
                attach: Some(attach),
                ..h
            };
            (*item, index, S::Holdable(state))
        }
        NetAction::TurretShot {
            item,
            component,
            projectile,
            rotation,
        } => {
            let limits = apply::turret_limits(sim, *item)?;
            let shot = TurretState {
                projectile: projectile.map_or(apply::NO_PROJECTILE, |p| p.0),
                rotation: Quant(read::turn_fraction(*rotation, limits)),
            };
            (*item, *component, S::Turret(shot))
        }
        NetAction::ProjectileShot(shot) => {
            // It may have hit and stuck in the same moment.
            let stuck: Option<Stuck> = sim.net_stuck(sim.net_entity(shot.item)?)?;
            let launch = ProjectileLaunch {
                user: id(&shot.user),
                position: shot.position,
                rotation: shot.rotation,
                spread_counter: shot.spread,
                submarine: id(&shot.submarine),
            };
            let flight = ProjectileState {
                launch: Some(launch),
                stuck: stuck.map(read::stuck_to_wire),
            };
            (shot.item, shot.component, S::Projectile(Some(flight)))
        }
        NetAction::Discharging {
            item,
            component,
            user,
        } => (*item, *component, S::ElectricalDischarger(id(user))),
        NetAction::BatteryTapped { item, component } => {
            let kind = ComponentKind::PowerContainer;
            let state = component_state(sim, *item, *component, &kind)?;
            (*item, *component, state)
        }
        NetAction::Link {
            first,
            second,
            unlink,
            user,
        } => {
            let (tool, index) = sim.net_link_tool(*user)?;
            let change = LinkChange {
                first: first.0,
                second: second.0,
                unlink: *unlink,
            };
            (tool, index, S::LinkTool(change))
        }
        NetAction::Fabricate { .. }
        | NetAction::Deconstruct { .. }
        | NetAction::Repair { .. }
        | NetAction::RepairBoost { .. }
        | NetAction::Rewired { .. }
        | NetAction::WireNodes { .. }
        | NetAction::Planter { .. }
        | NetAction::Attach { .. }
        | NetAction::Launch { .. }
        | NetAction::CircuitBox { .. }
        // Told by the parts of the watch they belong to.
        | NetAction::Attack(_)
        | NetAction::LayerSwitched { .. } => return None,
    })
}
