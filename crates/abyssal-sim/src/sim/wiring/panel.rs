// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Connection panel rules: locks and permissions, selecting the panel, the
//! held wire a panel offers, the shock roll, and what releasing a dragged
//! wire end does.
//! Rules: `docs/specs/wiring.md` §3, §4, §5.5, §6.

use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, World};

use super::rules::{self, connected_ends, end_item_of, wire_ends};
use super::{PanelState, WireState, WiringEvent, WiringEvents, WiringSettings, entity, limits};
use crate::EntityId;
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::inventory::Inventories;
use crate::sim::power::{ConnId, PowerNet, PoweredKind, Role};
use crate::sim::{GameId, Physics, SubIndex, Unsynced};

/// What a release did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseOutcome {
    /// The wiring changed.
    Changed,
    /// Nothing changed (refused or no effect).
    Unchanged,
    /// The shock roll failed; nothing changed.
    Shocked,
}

fn settings(world: &World) -> WiringSettings {
    world
        .get_resource::<WiringSettings>()
        .copied()
        .unwrap_or_default()
}

/// The panel always allows rewiring (§3.2): no submarine, or a wreck,
/// beacon station, AI-controlled or ruin submarine. Submarine types are not
/// modelled beyond the player sub yet: false.
fn always_allows(_world: &World, _item: EntityId) -> bool {
    false
}

/// *Rewiring allowed* (§3.2).
pub fn rewiring_allowed(world: &World, item: EntityId) -> bool {
    let s = settings(world);
    !s.multiplayer || s.allow_rewiring || always_allows(world, item)
}

/// Effective panel lock (§3.1).
pub fn panel_locked(world: &World, item: EntityId) -> bool {
    entity(world, item)
        .and_then(|e| world.get::<PanelState>(e))
        .is_some_and(PanelState::effectively_locked)
}

/// Effective wire lock (§3.3).
pub fn wire_locked(world: &World, wire: EntityId) -> bool {
    let s = settings(world);
    if s.multiplayer && !s.allow_rewiring {
        return false;
    }
    let own = entity(world, wire)
        .and_then(|e| world.get::<WireState>(e))
        .is_some_and(|w| w.locked);
    own || wire_ends(world, wire)
        .iter()
        .any(|c| end_item_of(world, *c).is_some_and(|i| panel_locked(world, i)))
}

/// The wire item is disabled (§3.5).
pub fn wire_disabled(world: &World, wire: EntityId) -> bool {
    entity(world, wire).is_some_and(|e| world.get::<crate::sim::Disabled>(e).is_some())
}

/// May the wire be dragged on this panel (§6.1)?
pub fn can_drag(world: &World, item: EntityId, wire: EntityId) -> bool {
    if settings(world).editor {
        return true;
    }
    rewiring_allowed(world, item)
        && !wire_locked(world, wire)
        && !wire_disabled(world, wire)
        && !panel_locked(world, item)
}

/// Selecting the panel (§3.6, §4): refused for a dynamic body outside a
/// circuit box; otherwise the character becomes the user.
pub(crate) fn select(world: &mut World, character: Entity, item: Entity) -> bool {
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return false;
    };
    let in_box = world
        .get_resource::<Inventories>()
        .and_then(|s| s.container_of(id))
        .and_then(|c| entity(world, c))
        .is_some_and(|c| world.get::<super::circuit_box::CircuitBox>(c).is_some());
    let dynamic = world
        .get_resource::<Physics>()
        .is_some_and(|p| p.0.dynamic_items().any(|d| d == id));
    if dynamic && !in_box {
        return false;
    }
    if let Some(mut p) = world.get_mut::<PanelState>(item) {
        p.user = Some(character);
    }
    tracing::debug!("connection panel of {} opened", id.0);
    true
}

/// The held wire this panel offers (§5.5): the last held item with a wire,
/// unless its single connected end is on another submarine.
pub fn held_wire(world: &World, character: Entity, item: EntityId) -> Option<EntityId> {
    if !settings(world).editor && (!rewiring_allowed(world, item) || panel_locked(world, item)) {
        return None;
    }
    let cid = world.get::<GameId>(character)?.0;
    let held = world.get_resource::<Inventories>()?.held_items(cid);
    let wire = held
        .into_iter()
        .rev()
        .find(|&h| entity(world, h).is_some_and(|e| world.get::<WireState>(e).is_some()))?;
    let panel_sub = entity(world, item).and_then(|e| world.get::<SubIndex>(e).map(|s| s.0));
    let ends = wire_ends(world, wire);
    let connected = ends.iter().find_map(|c| end_item_of(world, *c));
    if let Some(other) = connected {
        let other_sub = entity(world, other).and_then(|e| world.get::<SubIndex>(e).map(|s| s.0));
        if other_sub != panel_sub {
            return None;
        }
    }
    Some(wire)
}

/// *Check character success* (§6.7). Failure applies the panel's
/// `OnFailure` effects to the character.
pub fn shock_roll(world: &mut World, character: Entity, item: EntityId) -> bool {
    if settings(world).editor {
        return true;
    }
    let Some(ie) = entity(world, item) else {
        return true;
    };
    let Some((component, skills)) = world
        .get::<PanelState>(ie)
        .map(|p| (p.component, p.skills.clone()))
    else {
        return true;
    };
    {
        let net = world.resource::<PowerNet>();
        if let Some(index) = net.item_index(item) {
            let devices: Vec<usize> = net.items()[index].devices.clone();
            let get = |d: usize| net.devices().get(d);
            if devices.iter().filter_map(|&d| get(d)).any(|d| {
                d.kind() == PoweredKind::Reactor
                    && crate::sim::signals::logic::nearly_equal(d.curr_consumption, 0.0)
            }) {
                return true;
            }
            let container = devices
                .iter()
                .filter_map(|&d| get(d))
                .find_map(|d| match &d.role {
                    Role::Battery(b) => Some(b.charge()),
                    _ => None,
                });
            match container {
                Some(charge) if charge <= 0.0 => return true,
                Some(_) => {}
                None => {
                    if let Some(first) = devices.first().and_then(|&d| get(d))
                        && net.voltage(first) < limits::SHOCK_FREE_VOLTAGE
                    {
                        return true;
                    }
                }
            }
        }
    }
    let degree = if skills.is_empty() {
        1.0
    } else {
        let sum: f32 = skills
            .iter()
            .map(|(s, level)| crate::sim::info::skills::skill_level(world, character, s) - level)
            .sum();
        (sum / skills.len() as f32 + 100.0) / 200.0
    };
    let u = range_f32(
        &mut world.resource_mut::<Unsynced>().0,
        0.0,
        limits::SHOCK_DRAW,
    );
    if u < degree {
        return true;
    }
    let user = world.get::<GameId>(character).map(|g| g.0);
    let args = ApplyArgs {
        character: Some(character),
        user,
        ..ApplyArgs::new(1.0)
    };
    apply_component_effects(world, ie, component, ActionType::OnFailure, &args);
    if let Some(c) = user {
        world
            .resource_mut::<WiringEvents>()
            .0
            .push(WiringEvent::Shock { item, character: c });
    }
    false
}

fn rewired(world: &mut World, item: EntityId) {
    world
        .resource_mut::<WiringEvents>()
        .0
        .push(WiringEvent::Rewired { item });
}

/// The connection `index` (panel order) of item `item`.
fn conn(world: &World, item: EntityId, index: usize) -> Option<ConnId> {
    world.resource::<PowerNet>().connection_id(item, index)
}

/// Releasing a dragged wire on connector `index` of the panel of `item`
/// (§6.2).
pub fn release_on_connector(
    world: &mut World,
    character: Entity,
    item: EntityId,
    wire: EntityId,
    index: usize,
) -> ReleaseOutcome {
    if !settings(world).multiplayer && !shock_roll(world, character, item) {
        return ReleaseOutcome::Shocked;
    }
    let Some(c) = conn(world, item, index) else {
        return ReleaseOutcome::Unchanged;
    };
    let (count, full, holds) = {
        let net = world.resource::<PowerNet>();
        let ids = net.connection_wire_ids(c);
        (ids.len(), net.connection_full(c), ids.contains(&wire))
    };
    let max_player = entity(world, item)
        .and_then(|e| world.get::<PanelState>(e))
        .and_then(|p| p.connections.get(index))
        .map_or(usize::MAX, |d| d.max_player_wires);
    if count >= max_player || full || holds {
        return ReleaseOutcome::Unchanged;
    }
    let was_here = wire_ends(world, wire)
        .iter()
        .any(|e| end_item_of(world, *e) == Some(item));
    rules::remove_from_item(world, wire, item);
    let ok = rules::try_connect(world, wire, c, !was_here);
    if was_here || ok {
        rewired(world, item);
        ReleaseOutcome::Changed
    } else {
        ReleaseOutcome::Unchanged
    }
}

/// Releasing a dragged wire anywhere else (§6.3).
pub fn release_elsewhere(
    world: &mut World,
    character: Entity,
    item: EntityId,
    wire: EntityId,
) -> ReleaseOutcome {
    if !settings(world).multiplayer && !shock_roll(world, character, item) {
        return ReleaseOutcome::Shocked;
    }
    let here = wire_ends(world, wire)
        .iter()
        .any(|e| end_item_of(world, *e) == Some(item));
    if !here {
        return ReleaseOutcome::Unchanged;
    }
    rules::remove_from_item(world, wire, item);
    let in_inventory = world
        .get_resource::<Inventories>()
        .is_some_and(|s| s.parent(wire).is_some());
    if !in_inventory {
        if let Some(e) = entity(world, item)
            && let Some(mut p) = world.get_mut::<PanelState>(e)
            && !p.hanging.contains(&wire)
        {
            p.hanging.push(wire);
        }
    } else if connected_ends(world, wire) == 0 {
        rules::clear(world, wire);
    }
    rewired(world, item);
    ReleaseOutcome::Changed
}

/// May a dragged wire leave the panel into the inventory (§6.4)?
/// `connection` = the connection it is drawn on (`None` for hanging and
/// held wires).
pub fn can_take_off(
    world: &World,
    item: EntityId,
    wire: EntityId,
    connection: Option<usize>,
) -> bool {
    if settings(world).editor {
        return true;
    }
    let ends = wire_ends(world, wire);
    let free = ends.iter().filter(|e| e.is_none()).count();
    if free == 2 {
        return true;
    }
    let Some(index) = connection else {
        return false;
    };
    let Some(c) = conn(world, item, index) else {
        return false;
    };
    ends.contains(&Some(c)) && free == 1
}

/// The panel's user still qualifies (§4 steps 2–3).
pub(crate) fn user_valid(
    world: &World,
    user: Entity,
    panel_item: Entity,
    component: usize,
) -> bool {
    let selected = world
        .get::<crate::sim::interaction::Interactor>(user)
        .is_some_and(|s| s.selected == Some(panel_item) || s.secondary == Some(panel_item));
    let alive = world
        .get::<crate::sim::characters::Character>(user)
        .is_some_and(|c| c.alive && !c.removed);
    let items =
        crate::sim::interaction::reach::has_required_items(world, user, panel_item, component).0;
    if !(selected && alive && items) {
        tracing::debug!(
            "panel user check: selected {selected}, alive {alive}, required items {items}"
        );
    }
    selected && alive && items
}
