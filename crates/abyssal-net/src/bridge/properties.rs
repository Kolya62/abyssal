// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Changed properties of items between the simulation and the wire.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Properties").

use abyssal_sim::{EntityId, Simulation};

use crate::property_change::PropertyChange;

/// A client's player wants to change a property of an item: whoever gets at the item may, if it can
/// be changed during a round. `links`: the server allows linking radios to the chat.
pub fn serve_property(
    sim: &mut Simulation,
    who: Option<EntityId>,
    item: EntityId,
    change: &PropertyChange,
    links: bool,
) {
    let (place, value) = match change {
        PropertyChange::Known { place, value } => (*place, value),
        PropertyChange::Unknown { name, .. } => {
            tracing::debug!("nobody can change {name:?} of {} during a round", item.0);
            return;
        }
    };
    let allowed =
        who.is_some_and(|who| sim.net_may_edit(who, item)) && sim.net_editable(item, place, links);
    if !allowed {
        tracing::debug!("a client may not change {} of {}", place.1.name, item.0);
    } else if !sim.net_set_property(item, place, value) {
        tracing::debug!("{} of {} does nothing here", place.1.name, item.0);
    }
    // Everybody hears what it is now, also whoever was refused.
    sim.net_tell_property(item, place);
}

/// The server tells a property of an item.
pub fn apply_property(sim: &mut Simulation, item: EntityId, change: &PropertyChange) {
    match change {
        PropertyChange::Known { place, value } => {
            if !sim.as_told(|sim| sim.net_set_property(item, *place, value)) {
                tracing::debug!("{} of {} does nothing here", place.1.name, item.0);
            }
        }
        PropertyChange::Unknown { name, .. } => {
            tracing::debug!("the property {name:?} of {} is unknown here", item.0);
        }
    }
}
