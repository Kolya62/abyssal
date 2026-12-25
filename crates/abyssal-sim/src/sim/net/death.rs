// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server asks about a player's character that has died, and how the body goes when the player
//! comes back.
//!
//! Rules: `docs/specs/net-campaign.md` §14.3, `docs/specs/net-respawn.md` §4.

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::characters::drag::ability_flag;
use crate::sim::characters::health::CauseOfDeathType;
use crate::sim::creatures;

/// How a character is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// Alive.
    Alive,
    /// Dead only because its player was gone for too long.
    Abandoned,
    /// Dead.
    Dead,
    /// There is no such character any more.
    Gone,
}

impl Simulation {
    /// How a character is.
    #[must_use]
    pub fn fate(&self, character: EntityId) -> Fate {
        let health = self.character_health(character);
        if self.character_brief(character).is_none_or(|b| b.removed) {
            return Fate::Gone;
        }
        // Who has just died is told apart from the living only by their health.
        if self.character_alive(character) && health.is_none_or(|h| !h.dead) {
            return Fate::Alive;
        }
        let cause = health.and_then(|h| h.cause_of_death.as_ref());
        if cause.is_some_and(|c| c.kind == CauseOfDeathType::Disconnected) {
            Fate::Abandoned
        } else {
            Fate::Dead
        }
    }

    /// How much of an effect a character's talents let through: 1 all of it, 0 nothing.
    #[must_use]
    pub fn ability_resistance(&self, character: EntityId, id: &str) -> f32 {
        let Some(health) = self.character_health(character) else {
            return 1.0;
        };
        let resistances = health.ability_resistances.iter();
        resistances
            .filter(|(of, _, _)| of.eq_ignore_ascii_case(id))
            .map(|(_, _, factor)| *factor)
            .product::<f32>()
            .max(0.0)
    }

    /// Whether a character has an ability flag of a talent or an affliction. `flag` in lower case.
    #[must_use]
    pub fn has_ability_flag(&self, character: EntityId, flag: &str) -> bool {
        self.character_entity(character)
            .is_some_and(|e| ability_flag(self.world(), e, flag))
    }

    /// Brings somebody back to life who is dead only because their player was gone. False if they are
    /// not, or their wounds are too bad.
    pub fn revive_abandoned(&mut self, character: EntityId) -> bool {
        let health = self.character_health(character);
        let could_live = health.is_some_and(|h| h.vitality > 0.0);
        could_live
            && self.fate(character) == Fate::Abandoned
            && self.revive_character(character, false)
    }

    /// Puts what a dead body carries into a container beside it, as when it has lain long enough. The
    /// body itself can go then ([`Simulation::remove_character`]); the clients have to hear of the
    /// things first.
    pub fn pack_body(&mut self, character: EntityId) {
        creatures::pack(self, character);
    }

    /// Takes a dead body out of the round at once. What it carried stays there in a container.
    pub fn clear_body(&mut self, character: EntityId) {
        self.pack_body(character);
        self.remove_character(character);
    }
}
