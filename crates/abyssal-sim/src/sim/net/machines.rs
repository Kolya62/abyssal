// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reading and setting the state of item components as the network sees it, where the public API
//! has nothing suitable: doors, controllers, machines, docking ports.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Item components").
//!
//! The `told_…` functions make a change that a server has told of: they do not ask whether it is
//! allowed, and they let the player see and hear what goes with it.

use abyssal_content::status_effects::ActionType;
use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::docking::{self, DockingPort};
use crate::sim::doors::{self, DoorState};
use crate::sim::fabricators::{self, FabState, FabricatorState};
use crate::sim::interaction::{self, InteractionEvent, Interactor};
use crate::sim::lights::{self, ItemLights};
use crate::sim::power::PowerNet;
use crate::sim::repair::{self, ItemRepair, RepairAction};
use crate::sim::weapons::{self, Weapon};
use crate::sim::{Character, EntityIndex, EntityOrder, GameId, Physics, Simulation};

/// What a server tells about a door.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToldDoor {
    /// Open.
    pub open: bool,
    /// Broken.
    pub broken: bool,
    /// It was forced with a crowbar.
    pub forced: bool,
    /// Welded shut.
    pub stuck: bool,
    /// Jammed.
    pub jammed: bool,
    /// How far it is welded (0–100).
    pub weld: f32,
    /// Who used it last.
    pub user: Option<EntityId>,
}

/// What a server tells about work on a device.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToldRepair {
    /// Seconds until it starts to wear.
    pub deterioration_timer: f32,
    /// Seconds of forced wear left.
    pub forced_timer: f32,
    /// How long the tinkering lasts (s).
    pub tinkering_duration: f32,
    /// How strong it is.
    pub tinkering_strength: f32,
    /// It powers the device.
    pub tinkering_powers_devices: bool,
    /// Who works on it.
    pub fixer: Option<EntityId>,
    /// What they do.
    pub action: RepairAction,
}

/// What a server tells about a fabricator.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToldFabricator {
    /// Its state.
    pub state: FabState,
    /// The size of the batch.
    pub amount: i32,
    /// What is left of it.
    pub remaining: i32,
    /// Seconds until the next item is ready.
    pub time_left: f32,
    /// The recipe's hash.
    pub recipe: Option<u32>,
    /// Who started it.
    pub user: Option<EntityId>,
    /// Recipes whose limit is used up.
    pub used_up: Vec<u32>,
}

/// The entity with an id.
pub(super) fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// The entity of an optional id.
pub(super) fn entity_of(world: &World, id: Option<EntityId>) -> Option<Entity> {
    entity(world, id?)
}

/// The character with an id, unless it is gone.
pub(super) fn character(world: &World, id: Option<EntityId>) -> Option<Entity> {
    entity_of(world, id).filter(|&e| world.get::<Character>(e).is_some_and(|c| !c.removed))
}

impl Simulation {
    /// The entity with an id.
    #[must_use]
    pub fn net_entity(&self, id: EntityId) -> Option<Entity> {
        entity(self.world(), id)
    }

    /// The id of an entity.
    #[must_use]
    pub fn net_id(&self, e: Entity) -> Option<EntityId> {
        self.world().get::<GameId>(e).map(|g| g.0)
    }

    /// The id of a character that still exists.
    #[must_use]
    pub fn net_character_id(&self, e: Entity) -> Option<EntityId> {
        let c = self.world().get::<Character>(e)?;
        (!c.removed).then_some(c.id)
    }

    /// The id of a submarine.
    #[must_use]
    pub fn net_submarine_id(&self, index: usize) -> Option<EntityId> {
        self.physics().submarine_ids().nth(index)
    }

    /// The submarine with an id.
    #[must_use]
    pub fn net_submarine(&self, id: EntityId) -> Option<usize> {
        self.physics().submarine_ids().position(|s| s == id)
    }

    /// The character that is busy picking component `component` of an item.
    #[must_use]
    pub fn net_picker(&self, item: Entity, component: usize) -> Option<EntityId> {
        let world = self.world();
        let order = world.get_resource::<EntityOrder>()?;
        let picks = |&&c: &&Entity| {
            let pick = world.get::<Interactor>(c).and_then(|i| i.picking);
            pick.is_some_and(|p| p.item == item && p.component == component)
        };
        let who = order.characters.iter().find(picks)?;
        self.net_character_id(*who)
    }

    /// Somebody picks the item, or nobody does any more. A timed pick of a character that is
    /// known here already goes on as it is.
    pub fn told_picker(&mut self, item: EntityId, component: usize, picker: Option<EntityId>) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let Some(who) = character(world, picker) else {
            stop_picks(world, e, component);
            return;
        };
        let runs = world
            .get::<Interactor>(who)
            .and_then(|i| i.picking)
            .is_some_and(|p| p.item == e && p.component == component);
        if runs {
            return;
        }
        let time = world
            .get::<interaction::ItemInteract>(e)
            .and_then(|i| i.components.get(component))
            .map_or(0.0, |c| c.picking_time);
        interaction::picking::start(world, who, e, component, time);
    }

    /// The state of a door.
    pub fn told_door(&mut self, item: EntityId, t: ToldDoor) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let user = character(world, t.user);
        let Some(mut door) = world.get_mut::<DoorState>(e) else {
            return;
        };
        let changed = door.open != t.open;
        let silent = door.broken;
        door.open = t.open;
        door.stuck = t.weld;
        if door.last_user != user {
            door.last_user = user;
            door.cooldown_timer = door.toggle_cooldown;
        }
        door.is_stuck = t.stuck;
        door.jammed = t.jammed;
        if t.stuck {
            door.amount = 0.0;
        }
        doors::set_broken(world, e, t.broken);
        if !changed {
            return;
        }
        if silent {
            // A broken door makes no sound, but its effects run.
            let action = if t.open {
                ActionType::OnOpen
            } else {
                ActionType::OnClose
            };
            interaction::apply_effects(world, e, None, action, None, 1.0, false);
            return;
        }
        interaction::picking::cancel_item(world, e);
        interaction::emit(
            world,
            InteractionEvent::DoorToggled {
                item: e,
                open: t.open,
                forced: t.forced,
            },
        );
    }

    /// The state and the user of a controller.
    pub fn told_controller(
        &mut self,
        item: EntityId,
        component: usize,
        state: bool,
        user: Option<EntityId>,
    ) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            let user = character(world, user);
            interaction::controller::told(world, e, component, state, user);
        }
    }

    /// Whether a light is switched on.
    #[must_use]
    pub fn net_light(&self, item: Entity, component: usize) -> Option<bool> {
        let lights = self.world().get::<ItemLights>(item)?;
        let light = lights.0.iter().find(|l| l.component == component)?;
        let device = self.power().devices().get(light.device?)?;
        Some(device.is_active())
    }

    /// Switches a light.
    pub fn told_light(&mut self, item: EntityId, component: usize, on: bool) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            lights::set_on(world, e, component, on);
        }
    }

    /// A player has made a reactor hotter, or switched it on: what comes of it is their doing.
    pub fn blame_for_reactor(&mut self, item: EntityId, who: EntityId) {
        if let Some(mut r) = self.reactor_mut(item) {
            r.blame = Some(who);
        }
    }

    /// Who operates a reactor, and with what success.
    pub fn net_operate_reactor(&mut self, item: EntityId, user: EntityId) {
        let world = self.world();
        let (Some(e), Some(u)) = (entity(world, item), entity(world, user)) else {
            return;
        };
        let success = crate::sim::machines::devices::reactor_success(world, e, u);
        if let Some(mut r) = self.reactor_mut(item) {
            r.set_last_user(Some((success, true)));
        }
    }

    /// Work on a device.
    pub fn told_repair(&mut self, item: EntityId, component: usize, t: ToldRepair) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let fixer = character(world, t.fixer);
        let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
            return;
        };
        let Some(u) = r.units.iter_mut().find(|u| u.def.component == component) else {
            return;
        };
        u.deterioration_timer = t.deterioration_timer;
        u.forced_timer = t.forced_timer;
        u.tinkering_duration = t.tinkering_duration;
        u.tinkering_strength = t.tinkering_strength;
        u.tinkering_powers_devices = t.tinkering_powers_devices;
        u.action = t.action;
        let before = std::mem::replace(&mut u.fixer, fixer);
        match fixer {
            Some(f) => repair::raise_limit(world, e, component, f),
            None => {
                if let Some(mut u) = world.get_mut::<ItemRepair>(e)
                    && let Some(u) = u.units.iter_mut().find(|u| u.def.component == component)
                {
                    u.repair_item = None;
                }
            }
        }
        if let Some(b) = before.filter(|_| before != fixer) {
            crate::sim::characters::use_item::stop_use_item(world, b);
        }
    }

    /// The work of a fabricator.
    pub fn told_fabricator(&mut self, item: EntityId, t: ToldFabricator) {
        let own = self.controlled();
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let user = character(world, t.user);
        let Some(mut f) = world.get_mut::<FabricatorState>(e) else {
            return;
        };
        for &hash in &t.used_up {
            if f.limits.insert(hash, 0).is_none() {
                f.limit_order.push(hash);
            }
        }
        // The player may be setting the amount right now.
        if (t.user.is_some() && t.user != own) || t.state != FabState::Stopped {
            f.amount_to_fabricate = t.amount;
        }
        f.amount_remaining = t.remaining;
        let running = f.recipe;
        match t.recipe.filter(|_| t.state != FabState::Stopped) {
            None => fabricators::run::cancel(world, e),
            Some(hash) => {
                if running != Some(hash) {
                    fabricators::run::start(world, e, hash, user);
                    if let Some(mut f) = world.get_mut::<FabricatorState>(e) {
                        f.time_until_ready = t.time_left;
                    }
                }
                if let Some(mut f) = world.get_mut::<FabricatorState>(e)
                    && f.recipe.is_some()
                {
                    f.state = t.state;
                }
            }
        }
    }

    /// The work of a deconstructor.
    pub fn told_deconstructor(
        &mut self,
        item: EntityId,
        active: bool,
        user: Option<EntityId>,
        progress: f32,
    ) {
        self.as_told(|sim| sim.set_deconstructor_active(item, active, user));
        let world = self.world_mut();
        if let Some(e) = entity(world, item)
            && let Some(mut d) = world.get_mut::<fabricators::DeconstructorState>(e)
        {
            d.timer = progress;
        }
    }

    /// What a docking port is docked to, and whether the two are locked.
    #[must_use]
    pub fn net_docked(&self, port: Entity) -> Option<(EntityId, bool)> {
        let world = self.world();
        let p = world.get::<DockingPort>(port)?;
        let partner = p.partner.filter(|_| p.docked)?;
        let other = world.get::<DockingPort>(partner);
        let locked = p.welded() || other.is_some_and(DockingPort::welded);
        Some((self.net_id(partner)?, locked))
    }

    /// A docking port is docked to another, or to none.
    pub fn told_docking(&mut self, item: EntityId, to: Option<(EntityId, bool)>) {
        let now = self.net_entity(item).and_then(|e| self.net_docked(e));
        let world = self.world_mut();
        let Some(p) = entity(world, item).filter(|&e| world.get::<DockingPort>(e).is_some()) else {
            return;
        };
        let Some((target, locked)) = to else {
            if world
                .get::<DockingPort>(p)
                .is_some_and(|x| x.partner.is_some())
            {
                docking::undock(world, p, true);
            }
            return;
        };
        let Some(q) = entity(world, target).filter(|&e| world.get::<DockingPort>(e).is_some())
        else {
            tracing::warn!("docking port {}: no port {} to dock to", item.0, target.0);
            return;
        };
        if now.map(|n| n.0) != Some(target) {
            docking::dock(world, p, q);
        }
        if locked && !now.is_some_and(|n| n == (target, true)) {
            // The one with the joint does it.
            let joint = |e: Entity| {
                world
                    .get::<DockingPort>(e)
                    .is_some_and(|x| x.joint.is_some())
            };
            let by = if joint(q) { q } else { p };
            docking::lock(world, by, true, true);
        }
    }

    /// A turret points there.
    pub fn told_aim(&mut self, item: EntityId, rotation: f32) {
        let own = self.controlled();
        let world = self.world_mut();
        let own = entity_of(world, own);
        let Some(e) = entity(world, item) else {
            return;
        };
        // The player at the turret knows better than the server where they aim.
        if let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(t) = &mut w.turret
            && (own.is_none() || t.user != own)
        {
            t.target = rotation;
        }
    }

    /// A turret fired.
    pub fn told_shot(&mut self, item: EntityId, projectile: Option<EntityId>, rotation: f32) {
        self.told_aim(item, rotation);
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let shot = match projectile {
            None => None,
            Some(id) => match entity(world, id) {
                Some(p) => Some(p),
                None => {
                    tracing::warn!("turret {}: no projectile {} to fire", item.0, id.0);
                    return;
                }
            },
        };
        weapons::turret::fire(world, e, shot, rotation);
    }

    /// The electrical discharger component `component` begins to charge.
    pub fn told_discharge(&mut self, item: EntityId, component: usize, user: Option<EntityId>) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            let user = character(world, user);
            crate::sim::misc_items::discharger::charge(world, e, component, user);
        }
    }

    /// A relay is switched.
    pub fn told_relay(&mut self, item: EntityId, component: usize, on: bool) {
        let mut net = self.world_mut().resource_mut::<PowerNet>();
        if let Some(d) = net.device_of_mut(item, component)
            && let crate::sim::power::Role::Relay(_, r) = &mut d.role
        {
            r.is_on = on;
            if !on {
                d.curr_consumption = 0.0;
            }
        }
    }

    /// Where the body of an item is, or would be: sim units, in the coordinates of its submarine.
    #[must_use]
    pub fn net_position(&self, item: EntityId) -> Option<[f32; 2]> {
        let world = self.world();
        let e = entity(world, item)?;
        let physics = &world.get_resource::<Physics>()?.0;
        if let Some(b) = physics.body(item).and_then(|b| physics.solver().body(b)) {
            let p = b.position();
            return Some([p.x, p.y]);
        }
        let at = weapons::item_world_position(world, e);
        let sub = world.get::<crate::sim::SubIndex>(e).map(|s| s.0);
        let p = weapons::to_space(world, sub, at);
        Some([p.x, p.y])
    }
}

/// Ends every timed pick of a component.
pub(super) fn stop_picks(world: &mut World, item: Entity, component: usize) {
    let characters = world
        .get_resource::<EntityOrder>()
        .map_or_else(Vec::new, |o| o.characters.clone());
    for c in characters {
        let picks = world
            .get::<Interactor>(c)
            .and_then(|i| i.picking)
            .is_some_and(|p| p.item == item && p.component == component);
        if picks {
            interaction::picking::cancel(world, c);
        }
    }
}
