// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What somebody says when they give an order.
//!
//! Rules: `docs/specs/ai-human.md` §12.2 (chat text). In single player the giver's own machine
//! finds the words, in multiplayer the server does, in its language.

use super::orders::{Order, OrderTarget};
use crate::EntityId;
use crate::sim::Simulation;

impl Simulation {
    /// The words of an order, empty if there are none. `text` looks up a game text.
    #[must_use]
    pub fn order_line(
        &self,
        order: &Order,
        recipient: Option<EntityId>,
        giver: EntityId,
        target_name: &str,
        text: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        let p = &order.prefab;
        let (wanted, otherwise) = if p.is_dismissal() {
            let dismissed = order.option.split('.').next().unwrap_or_default();
            let any = "OrderDialog.dismissed";
            (
                (!dismissed.is_empty()).then(|| format!("{any}.{dismissed}")),
                any.to_owned(),
            )
        } else {
            let to_self = recipient == Some(giver) && !p.target_all_characters;
            let base = if to_self {
                "OrderDialogSelf"
            } else {
                "OrderDialog"
            };
            let plain = format!("{base}.{}", p.identifier);
            (
                (!order.option.is_empty()).then(|| format!("{plain}.{}", order.option)),
                plain,
            )
        };
        let Some(line) = wanted.and_then(|k| text(&k)).or_else(|| text(&otherwise)) else {
            return String::new();
        };
        let name = recipient
            .and_then(|r| self.member_state(r))
            .map(|m| m.name)
            .unwrap_or_default();
        let room = match (&order.target, p.target_all_characters) {
            (OrderTarget::Entity(room), true) => Some(*room),
            _ => self.member_state(giver).and_then(|m| m.hull),
        };
        let room = room
            .and_then(|h| self.room_name_key(h))
            .filter(|k| !k.is_empty())
            .map(|k| text(k).unwrap_or_else(|| k.to_owned()))
            .unwrap_or_default();
        line.replace("[name]", &name)
            .replace("[roomname]", &room)
            .replace("[target]", target_name)
    }
}
