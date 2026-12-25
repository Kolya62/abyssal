// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Dying in a multiplayer campaign, as the server sees it: who comes back during the round and what it
//! costs them, permanent death, and going on as one of the crew's bots.
//!
//! Rules: `docs/specs/net-campaign.md` §7.4, §7.5, §14.3; `docs/specs/net-respawn.md` §2.1.

use std::collections::HashMap;

use super::campaign_people::CrewNews;
use super::campaign_requests::Wish;
use super::*;
use crate::campaign::crew::{BotTakeover, SpawnChoice};
use crate::codec::read_wire;
use crate::map_events::RespawnChoice;
use abyssal_sim::sim::net::death::Fate;
use abyssal_world::campaign::death::{self, Entrance, Losses};
use abyssal_world::campaign::money::on_behalf_of;
use abyssal_world::campaign::players;
use abyssal_world::campaign::takeover::{self, Stand};
use abyssal_world::services::hiring::replace;
use abyssal_world::session::multiplayer::write_character;

impl<S: Datagram> ServerSession<S> {
    pub(super) fn permadeath(&self) -> bool {
        self.settings.is(Setting::RespawnMode, "Permadeath")
    }

    fn ironman(&self) -> bool {
        self.permadeath() && self.settings.on(Setting::IronmanMode)
    }

    /// What dying costs here.
    pub(super) fn losses(&self) -> Losses {
        let percent = |s| self.settings.number(s);
        Losses {
            skills: percent(Setting::SkillLossPercentageOnDeath),
            at_once: percent(Setting::SkillLossPercentageOnImmediateRespawn),
        }
    }

    /// Seconds a character without its player lives on.
    pub(super) fn patience(&self) -> f64 {
        f64::from(self.settings.number(if self.permadeath() {
            Setting::DespawnDisconnectedPermadeathTime
        } else {
            Setting::KillDisconnectedTime
        }))
    }

    /// Reads a client's answer to the question after death (`ReadyToSpawn`).
    pub(super) fn read_spawn_choice(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        let choice: SpawnChoice = read_wire(r)?;
        let campaign = self.campaign_round();
        let allowed = self.settings.on(Setting::AllowSpectating) || self.clients[k].owner;
        self.set_watching(k, choice.spectate && allowed);
        self.clients[k].waits = campaign.then_some(choice.wait);
        Ok(())
    }

    /// Reads whom a client wants to go on as (`Takeoverbot`).
    pub(super) fn read_takeover(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        let BotTakeover { info } = read_wire(r)?;
        self.wish(k, Wish::GoOnAs(info));
        Ok(())
    }

    fn set_watching(&mut self, k: usize, watches: bool) {
        let client = &mut self.clients[k];
        client.spectate = watches;
        let id = client.id;
        if let Phase::Round(running) = &mut self.phase {
            running.round.set_spectator(id, watches);
        }
    }

    /// How a client who has no living character comes into the round of the campaign, and whether they
    /// have to wait for the next one.
    pub(super) fn prospects(&self, built: &BuiltRound, k: usize, player: &mut Player) {
        let entrance = death::entrance(built, &self.who(k));
        player.waits = match entrance {
            Entrance::New | Entrance::Fresh | Entrance::Chosen => false,
            Entrance::AfterDeath => self.permadeath() || self.clients[k].waits != Some(false),
            Entrance::No => true,
        };
        player.aboard = entrance == Entrance::Fresh;
    }

    /// What the state of the respawns says to each client.
    pub(super) fn choices(&self, built: &BuiltRound) -> HashMap<u8, RespawnChoice> {
        let mut choices = HashMap::new();
        for (k, client) in self.clients.iter().enumerate() {
            let entrance = death::entrance(built, &self.who(k));
            // Whoever is dead for good has something to decide too, unless they only watch.
            let died = match entrance {
                Entrance::AfterDeath => true,
                Entrance::No => {
                    { built.session.as_ref() }.is_some_and(|s| players::is_gone(s, &self.who(k)))
                }
                _ => false,
            };
            let pending = client.in_game && !client.spectate && client.waits.is_none() && died;
            let bot_chosen = entrance == Entrance::Chosen;
            if pending || bot_chosen {
                choices.insert(
                    client.id,
                    RespawnChoice {
                        pending,
                        bot_chosen,
                    },
                );
            }
        }
        choices
    }

    /// Those who come back pay for it.
    pub(super) fn charge(&mut self, built: &mut BuiltRound, returning: &[(u8, Player)]) {
        let Some(content) = self.content.clone() else {
            return;
        };
        let losses = self.losses();
        for (id, _) in returning {
            if let Some(k) = self.clients.iter().position(|c| c.id == *id) {
                death::pay(&content, built, &self.who(k), losses);
                self.clients[k].waits = None;
            }
        }
    }

    /// Looks who has died since the last tick.
    pub(super) fn step_deaths(&mut self, round: &mut BuiltRound, content: &RoundContent) {
        let here: Vec<_> = (0..self.clients.len()).map(|k| self.who(k)).collect();
        let forever = self.permadeath();
        for dead in death::watch(content, round, &here, forever) {
            let Some(k) = here.iter().position(|w| *w == dead.who) else {
                continue;
            };
            self.clients[k].waits = None;
            if !dead.forever {
                continue;
            }
            self.log(&format!(
                "The character of {} is lost for good.",
                dead.who.name
            ));
            self.set_watching(k, true);
            self.people_know();
            if self.ironman() {
                self.save_character(round, &dead.who);
            }
        }
        self.reunite(round);
    }

    /// The record of somebody who is dead for good is written at once: to load the save again does not
    /// help.
    fn save_character(&mut self, round: &BuiltRound, who: &players::Who) {
        let record = { round.session.as_ref() }.and_then(|s| players::record(s, who));
        self.desk.epitaphs.extend(record.cloned());
        if self.desk.saving.is_none() {
            self.write_epitaphs();
        }
    }

    /// Writes what [`Self::save_character`] has left for the time after a save. It is a small file, and
    /// happens once in the life of a character.
    pub(super) fn write_epitaphs(&mut self) {
        let records = std::mem::take(&mut self.desk.epitaphs);
        let Some(campaign) = &self.desk.current else {
            return;
        };
        let path = campaign.save_path().to_owned();
        for record in records {
            if let Err(why) = write_character(&path, &record) {
                let text = format!("The death of {} could not be written: {why}", record.name);
                self.log(&text);
            }
        }
    }

    /// Whoever comes back to the server while their character is still there gets it again.
    fn reunite(&mut self, round: &mut BuiltRound) {
        for k in 0..self.clients.len() {
            let client = &self.clients[k];
            let id = client.id;
            let Phase::Round(running) = &mut self.phase else {
                return;
            };
            let here = client.in_game && !client.spectate && !running.round.catching_up(id);
            let who = self.who(k);
            let Some(seat) = { round.campaign.seats.iter() }.find(|s| s.who == who) else {
                continue;
            };
            if seat.fate(&round.sim) == Fate::Gone {
                continue;
            }
            let character = seat.character;
            let left = seat.fallen.as_ref().is_some_and(|f| f.disconnected);
            let Phase::Round(running) = &mut self.phase else {
                return;
            };
            let has = running.round.character(id) == Some(character);
            if !here || (has && !left) {
                continue;
            }
            if left && !round.sim.revive_abandoned(character) {
                continue;
            }
            if !has && round.sim.character_alive(character) {
                running
                    .round
                    .put_in_control(&mut round.sim, id, character, false);
                self.log(&format!("{} has their character again.", who.name));
            }
        }
    }

    // ---- going on as a bot ----

    fn refuse(&mut self, k: usize, why: &str) {
        let (id, name) = (self.clients[k].id, self.clients[k].name.clone());
        self.log(&format!("{name} cannot go on as somebody else: {why}"));
        self.answer(id, vec![Err(why.to_owned())]);
    }

    /// A client whose character is dead for good goes on as a candidate or a bot (§7.4).
    pub(super) fn serve_takeover(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        id: u16,
        content: &RoundContent,
    ) {
        if self.ironman() {
            // Matches original behaviour: only the server's log knows.
            self.log(&format!("{} is dead for good.", self.clients[k].name));
            return;
        }
        let who = self.who(k);
        let gone = { round.session.as_ref() }.is_some_and(|s| players::is_gone(s, &who));
        if !self.permadeath() || !gone {
            self.refuse(k, "Your character is not dead for good.");
            return;
        }
        match takeover::find(round, id) {
            None => self.refuse(k, &format!("Could not find a bot with the id {id}.")),
            Some(Stand::Candidate) => {
                let percent = self.settings.number(Setting::ReplaceCostPercentage);
                let allowed = percent <= 0.0
                    || self.may_manage_in(&round.sim, k, permission::MANAGE_MONEY)
                    || self.may_manage_in(&round.sim, k, permission::MANAGE_HIRES);
                let actor = self.actor(&round.sim, k);
                let hired = allowed
                    && on_behalf_of(&mut round.view(), actor, |view| {
                        replace::hire(view, content, id, percent)
                    });
                if hired {
                    self.appear_as(round, k, id, content);
                    self.tell_crew(round, content, CrewNews::quiet());
                } else {
                    self.refuse(k, "Could not hire them.");
                }
            }
            Some(Stand::Away { bench }) if self.settings.on(Setting::UseRespawnShuttle) => {
                if bench && takeover::wait_for_shuttle(round, &who, id) {
                    self.log(&format!("{} comes back as a bot of the bench.", who.name));
                    self.set_watching(k, false);
                    self.clients[k].waits = Some(false);
                    self.people_know();
                }
            }
            Some(Stand::Away { .. }) => self.appear_as(round, k, id, content),
            Some(Stand::Here(bot)) => {
                if self.settings.on(Setting::AllowBotTakeoverOnPermadeath) {
                    self.control_bot(round, k, bot, content, false);
                } else {
                    self.refuse(k, "Taking control of bots is not allowed here.");
                }
            }
        }
    }

    /// Somebody of the crew list appears, and the client goes on as them.
    fn appear_as(&mut self, round: &mut BuiltRound, k: usize, id: u16, content: &RoundContent) {
        campaign_round::share_numbers(round, true);
        let arrival = takeover::appear(content, round, id);
        campaign_round::share_numbers(round, false);
        match arrival {
            Some(arrival) => self.control_bot(round, k, arrival.id, content, true),
            None => self.refuse(k, "There is no place for them to appear."),
        }
    }

    fn control_bot(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        bot: EntityId,
        content: &RoundContent,
        hired: bool,
    ) {
        if !takeover::go_on_as(content, round, &self.who(k), bot, hired) {
            self.refuse(k, "They do not belong to the crew.");
            return;
        }
        let client = &mut self.clients[k];
        (client.spectate, client.waits) = (false, None);
        let id = client.id;
        if let Phase::Round(running) = &mut self.phase {
            running.round.put_in_control(&mut round.sim, id, bot, true);
        }
        let name = round.sim.character_info(bot).map(|i| i.name.clone());
        let name = name.unwrap_or_default();
        self.log(&format!("{} goes on as {name}.", self.clients[k].name));
        self.list_id = self.list_id.wrapping_add(1);
        self.people_know();
    }
}
