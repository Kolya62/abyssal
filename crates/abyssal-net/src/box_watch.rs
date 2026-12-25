// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds what has changed in the server's circuit boxes.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Circuit boxes").
//!
//! A part of [`crate::server_watch::Watch`]. Most of what is said of a circuit box only makes sense
//! to somebody who has heard everything before it: a node is moved *by* so much. So those who come
//! late are not told the steps but, once they have caught up, all that is in the box.

use std::collections::{BTreeSet, HashMap};

use abyssal_sim::sim::net::Entity;
use abyssal_sim::sim::wiring::circuit_box::net::BoxSelection;
use abyssal_sim::sim::wiring::circuit_box::{CircuitBox, IoNode, limits};
use abyssal_sim::{EntityId, Simulation};

use crate::bridge::circuit_box::changes;
use crate::circuit_box::BoxNews;

/// Something new about a circuit box: the item, the component and what.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxItemNews {
    /// A step.
    Step(u16, usize, BoxNews),
    /// Everything has to be told.
    All(u16),
    /// Somebody has selected something else.
    Selection(u16),
}

/// What the clients have been told of circuit boxes.
#[derive(Debug, Default)]
pub struct BoxWatch {
    told: HashMap<u16, (Option<Entity>, CircuitBox, BoxSelection)>,
    /// The boxes that are not as they were when the round began.
    changed: BTreeSet<u16>,
    again: bool,
}

/// The box is as every new one is.
fn untouched(bx: &CircuitBox) -> bool {
    let nodes = [
        (&bx.input_node, limits::INPUT_NODE),
        (&bx.output_node, limits::OUTPUT_NODE),
    ];
    let still =
        |(node, at): &(&IoNode, [f32; 2])| node.position == *at && node.overrides.is_empty();
    bx.components.is_empty()
        && bx.wires.is_empty()
        && bx.labels.is_empty()
        && nodes.iter().all(still)
}

impl BoxWatch {
    /// Somebody has caught up with the round: they do not know the boxes yet.
    pub fn tell_again(&mut self) {
        self.again = true;
    }

    /// Finds the news; nothing is told if `quiet`.
    pub fn news(&mut self, sim: &Simulation, quiet: bool, out: &mut Vec<BoxItemNews>) {
        let before = out.len();
        let boxes = sim.circuit_boxes();
        // An id can have gone to another box.
        self.told.retain(|item, (entity, ..)| {
            let id = EntityId(*item);
            boxes.iter().any(|(b, _)| *b == id) && *entity == sim.net_entity(id)
        });
        for (id, now) in boxes {
            let item = id.0;
            let selected = sim.circuit_box_selection(id);
            let Some((_, told, selection)) = self.told.get_mut(&item) else {
                let entity = sim.net_entity(id);
                self.told.insert(item, (entity, now.clone(), selected));
                // It has come with something in it.
                if !quiet && !untouched(now) {
                    self.changed.insert(item);
                    out.push(BoxItemNews::All(item));
                }
                continue;
            };
            if told != now {
                let steps = changes(sim, told, now);
                let step = |news| BoxItemNews::Step(item, now.component, news);
                out.extend(steps.into_iter().map(step));
                told.clone_from(now);
                self.changed.insert(item);
            }
            if *selection != selected {
                *selection = selected;
                self.changed.insert(item);
                out.push(BoxItemNews::Selection(item));
            }
        }
        if quiet {
            out.truncate(before);
        }
        if std::mem::take(&mut self.again) {
            let told = &self.told;
            self.changed.retain(|item| told.contains_key(item));
            for &item in &self.changed {
                out.push(BoxItemNews::All(item));
                out.push(BoxItemNews::Selection(item));
            }
        }
    }

    /// The circuit box component of an item, and the box.
    #[must_use]
    pub fn now(sim: &Simulation, item: u16) -> Option<(usize, &CircuitBox)> {
        let bx = sim.circuit_box(EntityId(item))?;
        Some((bx.component, bx))
    }
}
