// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The money characters carry: the dead in wrecks, and the players of a multiplayer campaign, who
//! also have a salary. Alone the player's money is the bank's.
//!
//! Rules: `docs/specs/net-campaign.md` §6; `docs/specs/level-ruins-wrecks.md` §6 step 5.9.

use bevy_ecs::prelude::{Component, Entity, World};

use super::campaign::{CampaignEvent, push_event};
use super::characters::Character;
use super::events::{CampaignRequest, Payee};
use super::weapons::entity_of;
use super::{Simulation, net};
use crate::EntityId;

// Matches original behaviour: the bounds of a wallet.
/// The most money anybody can have.
pub const MAX_MONEY: i32 = i32::MAX / 2;
/// The highest salary (percent).
pub const MAX_SALARY: i32 = 100;

/// Somebody's money and their share of rewards.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Purse {
    /// Money.
    pub money: i32,
    /// The share of a mission's reward they get, in percent.
    pub salary: i32,
}

impl Purse {
    fn within_bounds(self) -> Self {
        Self {
            money: self.money.clamp(0, MAX_MONEY),
            salary: self.salary.clamp(0, MAX_SALARY),
        }
    }
}

/// What a character carries.
#[must_use]
pub fn of(world: &World, e: Entity) -> Purse {
    world.get::<Purse>(e).copied().unwrap_or_default()
}

/// A player takes hold of a body: its money is theirs or the bank's.
pub(crate) fn loot(world: &mut World, looter: Entity, body: Entity) {
    if net::is_client(world)
        || !super::ai::reactions::is_player(world, looter)
        || world.get::<Character>(body).is_none_or(|c| c.alive)
    {
        return;
    }
    let Some(mut purse) = world.get_mut::<Purse>(body) else {
        return;
    };
    let amount = std::mem::take(&mut purse.money);
    let id = |e| world.get::<super::GameId>(e).map(|g| g.0);
    if let Some((who, body)) = id(looter).zip(id(body)).filter(|_| amount > 0) {
        let request = CampaignRequest::Money {
            amount,
            payee: Payee::Looter { who, body },
        };
        push_event(world, CampaignEvent::Request(request));
    }
}

impl Simulation {
    /// The money and salary of a character.
    #[must_use]
    pub fn purse(&self, id: EntityId) -> Purse {
        entity_of(self.world(), id).map_or_else(Purse::default, |e| of(self.world(), e))
    }

    /// Sets the money and salary of a character. False if there is no such character.
    pub fn set_purse(&mut self, id: EntityId, purse: Purse) -> bool {
        let world = self.world_mut();
        let found = entity_of(world, id).filter(|e| world.get::<Character>(*e).is_some());
        if let Some(e) = found {
            world.entity_mut(e).insert(purse.within_bounds());
        }
        found.is_some()
    }

    /// Gives a character money, or takes it. False if there is no such character.
    pub fn add_money(&mut self, id: EntityId, amount: i32) -> bool {
        let mut purse = self.purse(id);
        purse.money = purse.money.saturating_add(amount);
        self.set_purse(id, purse)
    }
}
