// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Circuit boxes as the network layer sees them: what a player asks for, how a client's box
//! follows the server's, and who has selected what.
//!
//! Rules: `docs/specs/circuit-box.md` §2.7, §3, `docs/specs/net-client-simulation.md`
//! ("Circuit boxes").

use bevy_ecs::prelude::{Component, World};

use super::load::{apply_overrides, connect_backing};
use super::{CircuitBox, End, IoKind, box_entity, rebuild_links};
use crate::EntityId;
use crate::sim::net::{NetAction, actions};
use crate::sim::wiring::{WiringLibrary, rules};
use crate::sim::{EntityOrder, GameId, Simulation};

/// What a player does to a circuit box.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxRequest {
    /// Places a component of a prefab.
    AddComponent {
        /// The prefab.
        prefab: usize,
        /// Where.
        position: [f32; 2],
    },
    /// Removes components.
    RemoveComponents(Vec<u16>),
    /// Moves nodes.
    Move {
        /// The components.
        components: Vec<u16>,
        /// The input and output nodes.
        nodes: Vec<IoKind>,
        /// The labels.
        labels: Vec<u16>,
        /// How far.
        amount: [f32; 2],
    },
    /// Makes a wire.
    AddWire {
        /// One end.
        a: End,
        /// The other end.
        b: End,
        /// The identifier of the wire's prefab.
        prefab: String,
    },
    /// Removes wires.
    RemoveWires(Vec<u16>),
    /// Adds a label.
    AddLabel {
        /// Where.
        position: [f32; 2],
        /// Its colour.
        color: [u8; 4],
    },
    /// Writes on a label.
    EditLabel {
        /// Which.
        label: u16,
        /// Its colour.
        color: [u8; 3],
        /// Its header.
        header: String,
        /// Its text.
        body: String,
    },
    /// Resizes a label.
    ResizeLabel {
        /// Which.
        label: u16,
        /// Its centre.
        position: [f32; 2],
        /// Its size.
        size: [f32; 2],
    },
    /// Removes labels.
    RemoveLabels(Vec<u16>),
    /// Renames the pins of the input or the output node.
    RenamePins {
        /// Which node.
        node: IoKind,
        /// The connections and their new names.
        names: Vec<(String, String)>,
    },
    /// Selects these and nothing else.
    Select(BoxItems),
}

/// Things in a circuit box.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoxItems {
    /// Components.
    pub components: Vec<u16>,
    /// The input and output nodes.
    pub nodes: Vec<IoKind>,
    /// Labels.
    pub labels: Vec<u16>,
    /// Wires.
    pub wires: Vec<u16>,
}

/// What is selected in a circuit box, and by whom (§2.7). A thing is selected by one character.
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct BoxSelection {
    /// Components.
    pub components: Vec<(u16, EntityId)>,
    /// The input and output nodes.
    pub nodes: Vec<(IoKind, EntityId)>,
    /// Labels.
    pub labels: Vec<(u16, EntityId)>,
    /// Wires.
    pub wires: Vec<(u16, EntityId)>,
}

fn select<T: Copy + PartialEq>(list: &mut Vec<(T, EntityId)>, who: EntityId, items: &[T]) {
    list.retain(|(i, by)| *by != who && !items.contains(i));
    list.extend(items.iter().map(|&i| (i, who)));
}

impl BoxSelection {
    /// `who` selects these instead of what they had selected.
    fn select(&mut self, who: EntityId, items: &BoxItems) {
        select(&mut self.components, who, &items.components);
        select(&mut self.nodes, who, &items.nodes);
        select(&mut self.labels, who, &items.labels);
        select(&mut self.wires, who, &items.wires);
    }

    /// Forgets what is not in the box any more.
    fn within(mut self, bx: &CircuitBox) -> Self {
        self.components
            .retain(|(i, _)| bx.component_by_id(*i).is_some());
        self.labels
            .retain(|(i, _)| bx.labels.iter().any(|l| l.id == *i));
        self.wires
            .retain(|(i, _)| bx.wires.iter().any(|w| w.id == *i));
        self
    }
}

/// On a client: asks the server for a change instead of making it.
pub(super) fn asks(world: &mut World, item: EntityId, bx: &CircuitBox, wish: BoxRequest) -> bool {
    if !actions::asks(world) {
        return false;
    }
    let request = NetAction::CircuitBox {
        item,
        component: bx.component,
        request: Box::new(wish),
    };
    actions::note(world, request);
    true
}

impl Simulation {
    /// Every circuit box.
    #[must_use]
    pub fn circuit_boxes(&self) -> Vec<(EntityId, &CircuitBox)> {
        let world = self.world();
        let items = world.resource::<EntityOrder>().items.iter();
        let one = |&e| Some((world.get::<GameId>(e)?.0, world.get::<CircuitBox>(e)?));
        items.filter_map(one).collect()
    }

    /// Makes a circuit box what the server has: `bx` is a changed copy of the one that is here. Its
    /// new wires are connected; the items of wires and components that are gone the server removes.
    pub fn net_put_circuit_box(&mut self, item: EntityId, bx: CircuitBox) {
        let world = self.world_mut();
        let Some(e) = box_entity(world, item) else {
            return;
        };
        let before = world.get::<CircuitBox>(e).map(|b| b.wires.clone());
        let before = before.unwrap_or_default();
        for wire in before.iter().filter(|w| !bx.wires.contains(w)) {
            if let Some(backing) = wire.backing {
                rules::clear(world, backing);
            }
        }
        for wire in bx.wires.iter().filter(|w| !before.contains(w)) {
            if let Some(backing) = wire.backing {
                connect_backing(world, &bx, item, wire, backing);
            }
        }
        apply_overrides(world, item, &bx);
        if let Some(mut b) = world.get_mut::<CircuitBox>(e) {
            *b = bx;
        }
        rebuild_links(world);
    }

    /// Carries out what the player of `who` asks for; the caller has checked that they are at the
    /// box.
    pub fn net_change_circuit_box(
        &mut self,
        who: EntityId,
        item: EntityId,
        request: &BoxRequest,
    ) -> Result<(), super::CircuitBoxError> {
        use BoxRequest as R;
        match request {
            R::AddComponent { prefab, position } => self
                .circuit_box_add_component(Some(who), item, *prefab, *position)
                .map(|_| ()),
            R::RemoveComponents(ids) => self.circuit_box_remove_components(Some(who), item, ids),
            R::Move {
                components,
                nodes,
                labels,
                amount,
            } => self.circuit_box_move(item, components, nodes, labels, *amount),
            R::AddWire { a, b, prefab } => self
                .circuit_box_add_wire(item, a.clone(), b.clone(), prefab)
                .map(|_| ()),
            R::RemoveWires(ids) => self.circuit_box_remove_wires(item, ids),
            R::AddLabel { position, color } => self
                .circuit_box_add_label(item, *position, *color)
                .map(|_| ()),
            R::EditLabel {
                label,
                color,
                header,
                body,
            } => self.circuit_box_edit_label(item, *label, *color, header, body),
            R::ResizeLabel {
                label,
                position,
                size,
            } => self.circuit_box_resize_label(item, *label, *position, *size),
            R::RemoveLabels(ids) => self.circuit_box_remove_labels(item, ids),
            R::RenamePins { node, names } => self.circuit_box_rename_pins(item, *node, names),
            R::Select(items) => {
                self.circuit_box_select(who, item, items);
                Ok(())
            }
        }
    }

    /// `who` selects these things and nothing else; on a client the server is asked.
    pub fn circuit_box_select(&mut self, who: EntityId, item: EntityId, items: &BoxItems) {
        let world = self.world_mut();
        let Some(e) = box_entity(world, item) else {
            return;
        };
        let Some(bx) = world.get::<CircuitBox>(e).cloned() else {
            return;
        };
        // A single player's interface knows it, and nobody else has to.
        if asks(world, item, &bx, BoxRequest::Select(items.clone())) || !actions::tells(world) {
            return;
        }
        let mut selection = world.get::<BoxSelection>(e).cloned().unwrap_or_default();
        selection.select(who, items);
        world.entity_mut(e).insert(selection.within(&bx));
    }

    /// What is selected in a circuit box.
    #[must_use]
    pub fn circuit_box_selection(&self, item: EntityId) -> BoxSelection {
        let world = self.world();
        let selection = || {
            let e = box_entity(world, item)?;
            let selection = world.get::<BoxSelection>(e)?.clone();
            Some(selection.within(world.get::<CircuitBox>(e)?))
        };
        selection().unwrap_or_default()
    }

    /// The server says what is selected in a circuit box.
    pub fn net_set_box_selection(&mut self, item: EntityId, selection: BoxSelection) {
        let world = self.world_mut();
        if let Some(e) = box_entity(world, item) {
            world.entity_mut(e).insert(selection);
        }
    }

    /// Nobody selects anything in a circuit box they have left.
    pub fn net_leave_circuit_boxes(&mut self) {
        let boxes = self.circuit_boxes().into_iter().map(|(id, _)| id);
        for item in boxes.collect::<Vec<_>>() {
            let old = self.circuit_box_selection(item);
            let gone = |who: &EntityId| {
                let state = self.character_net_state(*who);
                state.is_none_or(|s| s.selected_item != Some(item))
            };
            let mut new = old.clone();
            new.components.retain(|(_, who)| !gone(who));
            new.nodes.retain(|(_, who)| !gone(who));
            new.labels.retain(|(_, who)| !gone(who));
            new.wires.retain(|(_, who)| !gone(who));
            if new != old {
                self.net_set_box_selection(item, new);
            }
        }
    }

    /// The number both sides know the prefab of a component, a resource or a wire by.
    #[must_use]
    pub fn wiring_prefab_number(&self, identifier: &str) -> Option<u32> {
        let library = self.world().get_resource::<WiringLibrary>()?;
        let index = library.by_identifier.get(&identifier.to_lowercase())?;
        Some(library.prefabs.get(index)?.uint_id)
    }

    /// The number of a prefab by its place among all.
    #[must_use]
    pub fn wiring_prefab_number_of(&self, prefab: usize) -> Option<u32> {
        let library = self.world().get_resource::<WiringLibrary>()?;
        Some(library.prefabs.get(&prefab)?.uint_id)
    }

    /// The prefab with this number and its identifier.
    #[must_use]
    pub fn wiring_prefab_of_number(&self, number: u32) -> Option<(usize, String)> {
        let library = self.world().get_resource::<WiringLibrary>()?;
        let mut all = library.prefabs.iter();
        let (index, prefab) = all.find(|(_, p)| p.uint_id == number)?;
        Some((*index, prefab.identifier.clone()))
    }
}
