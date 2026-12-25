// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client's player decides after their character has died in a campaign: to wait, to come back at
//! once, to go on as a bot or with a new character.
//!
//! Rules: `docs/specs/net-campaign.md` §7.4, §7.5, §14.4, §14.5.

use super::*;
use crate::campaign::crew::{BotTakeover, SpawnChoice};
use crate::codec::write_wire;
use crate::server_settings::Setting;
use abyssal_world::campaign::round_state::Replacing;

impl<S: Datagram> ClientSession<S> {
    /// Answers the question after death: wait for the next round, or come back in this one and pay
    /// for it. Can be changed as long as the player is not back.
    pub fn answer_after_death(&mut self, wait: bool) {
        self.waits = Some(wait);
        let choice = SpawnChoice {
            spectate: self.me.spectate,
            wait,
        };
        self.send(ClientPacketHeader::ReadyToSpawn, |w| write_wire(&choice, w));
    }

    /// What the player has answered since their character died.
    #[must_use]
    pub fn waits(&self) -> Option<bool> {
        self.waits
    }

    /// Goes on as a bot or a candidate, after permanent death. The server answers by giving control of
    /// them, or with a line on the console.
    pub fn go_on_as(&mut self, info: u16) {
        let wish = BotTakeover { info };
        self.send(ClientPacketHeader::Takeoverbot, |w| write_wire(&wish, w));
    }

    /// Gives up the character this player has in the campaign and tells the server at once who comes
    /// instead ([`Self::set_choices`]).
    pub fn change_character(&mut self) {
        self.discard_character();
        let update = self.character_info();
        self.send(ClientPacketHeader::UpdateCharacterinfo, |w| update.write(w));
    }

    /// Whether the server lets nobody come back whose character has died, and whether not even as
    /// somebody else (ironman mode).
    #[must_use]
    pub fn permadeath(&self) -> [bool; 2] {
        let forever = self.lobby.settings.is(Setting::RespawnMode, "Permadeath");
        [
            forever,
            forever && self.lobby.settings.on(Setting::IronmanMode),
        ]
    }

    /// Whether the character this player has in the campaign is dead for good.
    #[must_use]
    pub fn dead_for_good(&self) -> bool {
        let own = self.campaign.as_ref().and_then(|c| c.own_character());
        own.is_some_and(|c| c.permanently_dead)
    }

    /// What a player can buy in the place of a character that is dead for good.
    pub(super) fn replacing(&self, sim: &Simulation) -> Option<Replacing> {
        let [forever, ironman] = self.permadeath();
        let percent = self.lobby.settings.number(Setting::ReplaceCostPercentage);
        let may = |what| self.may_manage_in(sim, what);
        (forever && !ironman && self.dead_for_good()).then(|| Replacing {
            percent,
            allowed: percent <= 0.0
                || may(permission::MANAGE_MONEY)
                || may(permission::MANAGE_HIRES),
        })
    }

    /// The player has a character again, or the round is over: nothing is left to be decided.
    pub(super) fn forget_death(&mut self) {
        self.waits = None;
    }
}
