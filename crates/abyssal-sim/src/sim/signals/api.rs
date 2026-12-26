// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The simulation's signal entry points: injecting signals between ticks,
//! user actions on signal panels, and read-only access for tools and
//! tests.

use super::logic::{self, Logic, LogicParts};
use super::{SentSignal, Signal, SignalBus, SignalStats, send_named};
use crate::EntityId;
use crate::sim::net::{NetAction, actions};
use crate::sim::power::PowerNet;
use crate::sim::{EntityIndex, Simulation, items};

impl Simulation {
    fn power_item(&self, id: EntityId) -> Option<usize> {
        self.world.resource::<PowerNet>().item_index(id)
    }

    /// Sends a fresh signal from item `id`'s connection `connection`, as
    /// if one of its components sent it (`signals.md` §5.1). Returns false
    /// when the item has no such connection.
    pub fn send_signal(&mut self, id: EntityId, connection: &str, value: &str) -> bool {
        let Some(item) = self.power_item(id) else {
            return false;
        };
        if self
            .world
            .resource::<PowerNet>()
            .item_connection_named(item, connection)
            .is_none()
        {
            return false;
        }
        send_named(&mut self.world, item, connection, Signal::new(value));
        true
    }

    /// Delivers a signal into item `id`'s connection `connection`, as if a
    /// wire brought it (`signals.md` §7). Returns false when the item has no
    /// such connection.
    pub fn deliver_signal(&mut self, id: EntityId, connection: &str, value: &str) -> bool {
        let Some(item) = self.power_item(id) else {
            return false;
        };
        let Some(conn) = self
            .world
            .resource::<PowerNet>()
            .item_connection_named(item, connection)
        else {
            return false;
        };
        items::deliver(&mut self.world, item, conn, &Signal::new(value), false);
        true
    }

    /// Records every connection walk from now on (`None` stops recording).
    pub fn set_signal_log(&mut self, on: bool) {
        self.world.resource_mut::<SignalBus>().log = on.then(Vec::new);
    }

    /// Takes the recorded walks.
    pub fn take_signal_log(&mut self) -> Vec<SentSignal> {
        self.world
            .resource_mut::<SignalBus>()
            .log
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Signal counters since the start.
    pub fn signal_stats(&self) -> SignalStats {
        self.world.resource::<SignalBus>().stats
    }

    /// The signal components of item `id`.
    pub fn signal_components(&self, id: EntityId) -> Option<&LogicParts> {
        let e = self.world.resource::<EntityIndex>().get(id)?;
        self.world.get::<LogicParts>(e)
    }

    /// Light component `n` (among the item's lights) of item `id`: on and
    /// colour.
    pub fn light(&self, id: EntityId, n: usize) -> Option<(bool, [u8; 4])> {
        let parts = self.signal_components(id)?;
        let light = parts
            .0
            .iter()
            .filter_map(|s| match &s.kind {
                Logic::Light(l) => Some(l),
                _ => None,
            })
            .nth(n)?;
        let net = self.world.resource::<PowerNet>();
        let on = light
            .device
            .and_then(|d| net.devices().get(d))
            .is_some_and(|d| d.is_active());
        Some((on, light.color))
    }

    /// Runs a panel action on the first signal component of item `id` that
    /// takes it and sends what it produces. Returns false when nothing
    /// took it.
    fn panel_action(
        &mut self,
        id: EntityId,
        mut act: impl FnMut(&mut Logic) -> Option<logic::Outs>,
    ) -> bool {
        // Carried devices have no connections; their panels work anyway.
        let item = self.power_item(id);
        let Some(e) = self.world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let outs = {
            let Some(mut parts) = self.world.get_mut::<LogicParts>(e) else {
                return false;
            };
            parts.0.iter_mut().find_map(|s| {
                let outs = act(&mut s.kind)?;
                if let Logic::Controller(c) = &s.kind
                    && c.is_toggle
                {
                    s.active = true;
                }
                Some(outs)
            })
        };
        match outs {
            Some(outs) => {
                if let Some(item) = item {
                    logic::send_outs(&mut self.world, item, outs);
                }
                true
            }
            None => false,
        }
    }

    /// A character (or nobody) presses the controller (button or switch) of
    /// item `id` (`signal-components.md` §25.4).
    pub fn press_controller(&mut self, id: EntityId) -> bool {
        let out_of_power = self.signal_components(id).is_some_and(|parts| {
            let net = self.world.resource::<PowerNet>();
            parts.0.iter().any(|s| match &s.kind {
                Logic::Controller(c) => c.out_of_power(net),
                _ => false,
            })
        });
        self.panel_action(id, |k| match k {
            Logic::Controller(c) => Some(c.press(None, out_of_power)),
            _ => None,
        })
    }

    /// Notes what a player did at the first component of item `id` that `is`
    /// accepts; true when only the server may do it.
    fn note_panel(
        &mut self,
        id: EntityId,
        is: impl Fn(&Logic) -> bool,
        action: impl FnOnce(usize) -> NetAction,
    ) -> bool {
        let asks = actions::asks(&self.world);
        if !asks && !actions::tells(&self.world) {
            return false;
        }
        let parts = self.signal_components(id);
        let component = parts.and_then(|p| Some(p.0.iter().find(|s| is(&s.kind))?.component));
        if let Some(component) = component {
            actions::note(&mut self.world, action(component));
        }
        asks
    }

    /// A player enters text on the terminal of item `id` (§25.1).
    pub fn enter_terminal_text(&mut self, id: EntityId, text: &str) -> bool {
        let asked = self.note_panel(
            id,
            |k| matches!(k, Logic::Terminal(_)),
            |component| NetAction::TerminalText {
                item: id,
                component,
                text: text.to_owned(),
            },
        );
        if asked {
            return true;
        }
        self.panel_action(id, |k| match k {
            Logic::Terminal(t) => Some(t.enter(text)),
            _ => None,
        })
    }

    /// Presses button `button` of the button terminal of item `id` (§25.2).
    pub fn press_terminal_button(&mut self, id: EntityId, button: usize) -> bool {
        let asked = self.note_panel(
            id,
            |k| matches!(k, Logic::ButtonTerminal(_)),
            |component| NetAction::ButtonTerminal {
                item: id,
                component,
                button,
            },
        );
        if asked {
            return true;
        }
        let sender = crate::sim::events::world::controlled(&self.world);
        let mut sent = false;
        let taken = self.panel_action(id, |k| match k {
            Logic::ButtonTerminal(t) => {
                let outs = t.press(button, sender);
                sent = !outs.is_empty();
                Some(outs)
            }
            _ => None,
        });
        if let Some(e) = { self.world.resource::<EntityIndex>().get(id) }.filter(|_| sent) {
            crate::sim::feats::terminal_pressed(&mut self.world, e, sender);
        }
        taken
    }

    /// Sets tick box element `element` of the custom interface of item
    /// `id` (§25.3); a continuous tick box then sends its signal each
    /// update.
    pub fn set_interface_tick_box(&mut self, id: EntityId, element: usize, state: bool) -> bool {
        self.panel_action(id, |k| match k {
            Logic::CustomInterface(c) => {
                c.set_tick_box(element, state);
                Some(logic::Outs::default())
            }
            _ => None,
        })
    }

    /// Presses button element `element` of the custom interface of item
    /// `id` (§25.3).
    pub fn press_interface_button(&mut self, id: EntityId, element: usize) -> bool {
        let user = self.controlled();
        let asked = self.note_panel(
            id,
            |k| matches!(k, Logic::CustomInterface(_)),
            |component| NetAction::InterfaceButton {
                item: id,
                component,
                element,
                user,
            },
        );
        if asked {
            return true;
        }
        let pressed = self.panel_action(id, |k| match k {
            Logic::CustomInterface(c) => Some(c.press(element, None)),
            _ => None,
        });
        if pressed && let Some(e) = self.world.resource::<EntityIndex>().get(id) {
            super::interface_effects::pressed(&mut self.world, e, element);
        }
        pressed
    }
}
