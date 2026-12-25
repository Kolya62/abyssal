// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Things that happen in one moment and leave no state behind that the network layer could
//! compare: a pressed button, a line typed on a terminal, a shot.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Item components"),
//! `docs/specs/net-entity-events.md` §13.
//!
//! On a client these are the wishes of its player: where the server decides alone, the action is
//! only noted here and nothing else happens. On a server they are news for the clients. In single
//! player nothing is noted.

use bevy_ecs::prelude::{Resource, World};

use super::{NetRole, must_wait};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::enemy::told::NetAttack;
use crate::sim::crew::orders::Order;
use crate::sim::repair::RepairAction;
use crate::sim::wiring::circuit_box::net::BoxRequest;

/// More than this many waiting actions means that nobody takes them.
const MOST_WAITING: usize = 4096;

/// What somebody does at a planter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanterWork {
    /// Uproots a plant, or plants the seed in hand.
    Uproot,
    /// Plants this seed.
    Plant(EntityId),
    /// Empties it.
    Empty,
}

/// A momentary action; `component` is the index among the components of the item's prefab.
#[derive(Debug, Clone, PartialEq)]
pub enum NetAction {
    /// An item is used to treat somebody.
    Treatment {
        /// The item.
        item: EntityId,
        /// The patient.
        target: EntityId,
        /// The limb.
        limb: Option<usize>,
    },
    /// Somebody begins or stops giving first aid.
    Cpr {
        /// Who.
        character: EntityId,
        /// Begins.
        on: bool,
    },
    /// The player says something.
    Say {
        /// The words.
        text: String,
        /// Over the radio.
        radio: bool,
    },
    /// The player gives an order.
    Order {
        /// Who gets it; `None`: the whole crew.
        recipient: Option<EntityId>,
        /// The order.
        order: Order,
        /// It is given, not only moved in the list.
        is_new: bool,
    },
    /// The player spends talent points.
    Talents {
        /// Whose.
        character: EntityId,
        /// Everything the character shall have then.
        talents: Vec<String>,
    },
    /// The player takes the talents back.
    ResetTalents {
        /// Whose.
        character: EntityId,
    },
    /// The player's sprayer has changed the wall of a room.
    Stained {
        /// The room.
        hull: EntityId,
        /// The sections of its wall.
        sections: Vec<usize>,
        /// The decals that were cleaned, by their place in the room's list.
        decals: Vec<usize>,
    },
    /// A property of an item was changed by its name.
    Property {
        /// The item.
        item: EntityId,
        /// The component; `None`: the item itself.
        component: Option<usize>,
        /// Its name as it is written.
        property: &'static str,
    },
    /// Server: an item was put up mirrored or not.
    Mirrored {
        /// The item.
        item: EntityId,
    },
    /// Somebody who is down gives in.
    GiveIn {
        /// Who.
        character: EntityId,
    },
    /// A line was typed on a terminal.
    TerminalText {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// The line.
        text: String,
    },
    /// A button of a button terminal was pressed.
    ButtonTerminal {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// Which button.
        button: usize,
    },
    /// A button of a custom interface was pressed.
    InterfaceButton {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// Which element.
        element: usize,
        /// Who pressed it.
        user: Option<EntityId>,
    },
    /// The docking button of a navigation terminal was pressed.
    DockingButton {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// Who pressed it.
        user: Option<EntityId>,
    },
    /// Client: start a fabricator, or stop it.
    Fabricate {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// The recipe's hash; `None`: stop.
        recipe: Option<u32>,
        /// How many.
        amount: i32,
    },
    /// Client: switch a deconstructor.
    Deconstruct {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// On.
        active: bool,
    },
    /// Client: change a circuit box.
    CircuitBox {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// How.
        request: Box<BoxRequest>,
    },
    /// Client: work on a device.
    Repair {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// How.
        action: RepairAction,
    },
    /// Client: the quick-time press while repairing.
    RepairBoost {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// In time.
        success: bool,
    },
    /// Client: the wires of a panel were changed.
    Rewired {
        /// The panel's item.
        item: EntityId,
    },
    /// Client: a node was put on or taken off a wire by hand.
    WireNodes {
        /// The wire.
        item: EntityId,
    },
    /// Client: work at a planter.
    Planter {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// What.
        work: PlanterWork,
    },
    /// Client: put the item in hand on a wall.
    Attach {
        /// The item.
        item: EntityId,
        /// Where (sim units, in the coordinates of the user's submarine).
        position: [f32; 2],
    },
    /// Two devices were linked or unlinked with a link tool (Home & Harbor).
    Link {
        /// The first device.
        first: EntityId,
        /// The second device.
        second: EntityId,
        /// The link is removed.
        unlink: bool,
        /// Who did it.
        user: EntityId,
    },
    /// Client: press a launch button (Home & Harbor).
    Launch {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
    },
    /// Server: a door was opened or closed with a crowbar.
    DoorForced {
        /// The door.
        item: EntityId,
    },
    /// Server: an item was put on a wall by a character.
    Attached {
        /// The item.
        item: EntityId,
        /// Who.
        by: EntityId,
    },
    /// Server: a turret fired.
    TurretShot {
        /// The turret.
        item: EntityId,
        /// The component.
        component: usize,
        /// What it fired, if that is an item.
        projectile: Option<EntityId>,
        /// Where the shot went (rad).
        rotation: f32,
    },
    /// Server: a hand weapon shot a projectile.
    ProjectileShot(ProjectileShot),
    /// Server: an electrical discharger began to charge.
    Discharging {
        /// The item.
        item: EntityId,
        /// The component.
        component: usize,
        /// Who uses it.
        user: Option<EntityId>,
    },
    /// Server: a creature begins an attack, or hits.
    Attack(NetAttack),
    /// Server: an editor layer of a submarine was shown or hidden.
    LayerSwitched {
        /// The submarine, by its place in the list.
        submarine: usize,
        /// The layer.
        layer: String,
        /// It is shown.
        on: bool,
    },
    /// Server: a shot took power from a battery.
    BatteryTapped {
        /// The battery.
        item: EntityId,
        /// The component.
        component: usize,
    },
}

/// How a hand weapon shot a projectile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectileShot {
    /// The projectile.
    pub item: EntityId,
    /// The component.
    pub component: usize,
    /// The shooter.
    pub user: Option<EntityId>,
    /// Where from (sim units, in the space of `submarine`).
    pub position: [f32; 2],
    /// The direction before the spread (rad).
    pub rotation: f32,
    /// The counter that picked the spread.
    pub spread: u8,
    /// The submarine it was shot in.
    pub submarine: Option<EntityId>,
}

/// The actions that wait for the network layer.
#[derive(Resource, Debug, Default)]
pub struct NetActions(Vec<NetAction>);

/// Whether an action of the player is only asked for: this is a client, and it is not the server
/// that makes the change.
pub(crate) fn asks(world: &World) -> bool {
    must_wait(world)
}

/// Whether clients want to hear of actions.
pub(crate) fn tells(world: &World) -> bool {
    world
        .get_resource::<NetRole>()
        .is_some_and(|r| *r == NetRole::Server)
}

/// Notes an action for the network layer.
pub(crate) fn note(world: &mut World, action: NetAction) {
    let mut actions = world.get_resource_or_insert_with(NetActions::default);
    if actions.0.len() >= MOST_WAITING {
        tracing::warn!("nobody takes the network actions; the oldest are dropped");
        actions.0.drain(..MOST_WAITING / 2);
    }
    actions.0.push(action);
}

impl Simulation {
    /// Tells the clients of a button that a client's request pressed.
    pub fn note_press(&mut self, item: EntityId, component: usize, button: usize) {
        let pressed = NetAction::ButtonTerminal {
            item,
            component,
            button,
        };
        note(self.world_mut(), pressed);
    }

    /// Tells the clients of a line that a client's request entered.
    pub fn note_line(&mut self, item: EntityId, component: usize, text: &str) {
        let typed = NetAction::TerminalText {
            item,
            component,
            text: text.to_owned(),
        };
        note(self.world_mut(), typed);
    }

    /// Tells the clients of a button of a custom interface that a client's request pressed.
    pub fn note_element(&mut self, item: EntityId, component: usize, element: usize, by: EntityId) {
        let pressed = NetAction::InterfaceButton {
            item,
            component,
            element,
            user: Some(by),
        };
        note(self.world_mut(), pressed);
    }

    /// The actions noted since the last call, in order (see [`NetAction`]).
    pub fn take_net_actions(&mut self) -> Vec<NetAction> {
        self.world_mut()
            .get_resource_mut::<NetActions>()
            .map(|mut a| std::mem::take(&mut a.0))
            .unwrap_or_default()
    }
}
