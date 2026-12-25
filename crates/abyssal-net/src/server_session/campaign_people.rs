// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew's bots of a multiplayer campaign on the server: hiring, firing, renaming, the reserve
//! bench, and what the clients are told of all that.
//!
//! Rules: `docs/specs/net-campaign.md` §7.

use super::*;
use crate::bridge::crew as bridge;
use crate::campaign::crew::{CrewRequest, Renamed, ReserveToggle};
use crate::codec::write_wire;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_world::campaign::money::on_behalf_of;
use abyssal_world::campaign::players;
use abyssal_world::round::RoundView;
use abyssal_world::services::hiring::{self, Named, bench};

/// Seconds between two looks at who can be hired.
const LOOK_INTERVAL: f64 = 1.0;

/// What the clients know of the bots and the candidates.
#[derive(Debug, Default)]
pub(super) struct CrewWatch {
    /// Who can be hired, by info id, since the first look of the round.
    candidates: Option<Vec<u16>>,
    next_look: f64,
    /// The clients who have been told.
    clients: Vec<u8>,
}

/// What a message about the crew says besides how it is.
#[derive(Debug, Clone, Default)]
pub(super) struct CrewNews {
    /// It comes by itself: nobody is to be congratulated.
    pub(super) quiet: bool,
    renamed: Option<Renamed>,
    fired: Option<u16>,
}

impl CrewNews {
    /// Nobody is to be congratulated.
    pub(super) fn quiet() -> Self {
        Self {
            quiet: true,
            ..Self::default()
        }
    }
}

fn on_offer(view: &RoundView<'_>) -> Vec<u16> {
    let offer = hiring::offer(view).into_iter();
    offer
        .flat_map(|o| &o.available)
        .map(|c| c.info.id)
        .collect()
}

impl<S: Datagram> ServerSession<S> {
    /// Tells everybody of the crew.
    pub(super) fn tell_crew(
        &mut self,
        round: &mut BuiltRound,
        content: &RoundContent,
        news: CrewNews,
    ) {
        let all: Vec<usize> = (0..self.clients.len()).collect();
        self.tell_crew_to(&all, round, content, news);
    }

    fn tell_crew_to(
        &mut self,
        whom: &[usize],
        round: &mut BuiltRound,
        content: &RoundContent,
        news: CrewNews,
    ) {
        let mut view = round.view();
        hiring::number(&mut view);
        let mut state = bridge::state_of(&view, content);
        state.notify = !news.quiet;
        state.renamed = news.renamed;
        state.fired = news.fired;
        self.desk.crew.candidates = Some(on_offer(&view));
        for &k in whom {
            self.send(k, ServerPacketHeader::Crew, |w| write_wire(&state, w));
        }
    }

    /// Makes the candidates of the place, and tells of the crew whoever has just come, and everybody
    /// when others can be hired. Call after every tick.
    pub(super) fn step_crew(&mut self, round: &mut BuiltRound, content: &RoundContent) {
        if self.now < self.desk.crew.next_look {
            return;
        }
        self.desk.crew.next_look = self.now + LOOK_INTERVAL;
        let mut view = round.view();
        hiring::prepare(&mut view, content);
        let now = on_offer(&view);
        let changed = { self.desk.crew.candidates.as_ref() }.is_some_and(|known| *known != now);
        self.desk.crew.candidates = Some(now);
        let here: Vec<u8> = { self.clients.iter().filter(|c| c.in_game) }
            .map(|c| c.id)
            .collect();
        let knew = std::mem::replace(&mut self.desk.crew.clients, here.clone());
        let new = |id: u8| here.contains(&id) && (changed || !knew.contains(&id));
        let whom: Vec<usize> = { 0..self.clients.len() }
            .filter(|&k| new(self.clients[k].id))
            .collect();
        if !whom.is_empty() {
            let quiet = changed;
            let news = CrewNews {
                quiet,
                ..CrewNews::default()
            };
            self.tell_crew_to(&whom, round, content, news);
        }
    }

    /// Carries out what a client wants of the crew (§7.1), and answers everybody.
    pub(super) fn serve_crew(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        request: &CrewRequest,
        content: &Arc<RoundContent>,
    ) {
        let hires = self.may_manage_in(&round.sim, k, permission::MANAGE_HIRES);
        let near = self.at_desk(&round.sim, k, InteractionType::Crew);
        let actor = self.actor(&round.sim, k);
        let name = self.clients[k].name.clone();
        let mut news = CrewNews::default();

        if let Some(id) = request.fire.filter(|_| hires && near) {
            let who = self.member_name(round, content, id);
            if hiring::fire(&mut round.view(), id) {
                self.log(&format!("{name} fires {who}."));
                news.fired = Some(id);
            }
        }
        if let Some(wish) = &request.rename {
            let new = hiring::clean_name(&wish.name);
            let own = actor.character.filter(|c| {
                let info = round.sim.character_info(*c);
                info.is_some_and(|i| i.id == wish.info)
            });
            let done = if own.is_some() {
                players::rename(round, &self.who(k), &new)
            } else {
                let who = if wish.in_crew {
                    Named::Crew(wish.info)
                } else {
                    Named::Pending(wish.info)
                };
                hires && near && hiring::rename(&mut round.view(), who, &new)
            };
            if done {
                self.log(&format!("{name} renames somebody to {new}."));
                if let Some(character) = own {
                    self.people_know();
                    if let Phase::Round(running) = &mut self.phase {
                        running.round.renamed(character);
                    }
                }
                news.renamed = wish.in_crew.then_some(Renamed {
                    info: wish.info,
                    name: new,
                });
            } else {
                let why = format!("Tried to rename an invalid character ({})", wish.info);
                let id = self.clients[k].id;
                self.answer(id, vec![Err(why)]);
            }
        }
        // Unlike the original the server looks at the permission here too.
        if hires && near {
            let mut view = round.view();
            if request.hire {
                let hired = on_behalf_of(&mut view, actor, |view| hiring::validate(view, content));
                if hired.count() > 0 {
                    self.log(&format!("{name} hires {}.", hired.count()));
                }
            }
            if let Some(list) = &request.pending {
                hiring::set_pending(&mut view, &bridge::pending_of(list));
            }
        }
        self.tell_crew(round, content, news);
    }

    fn member_name(&self, round: &mut BuiltRound, content: &RoundContent, id: u16) -> String {
        let members = hiring::members(&round.view(), content).into_iter();
        { members }
            .find(|m| m.info.id == id)
            .map_or_else(|| "nobody".to_owned(), |m| m.info.name)
    }

    /// Moves a bot between active service and the reserve bench for a client (§7.3).
    pub(super) fn serve_bench(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        wish: ReserveToggle,
        content: &RoundContent,
    ) {
        if !self.may_manage_in(&round.sim, k, permission::MANAGE_HIRES) {
            return;
        }
        if bench::toggle(&mut round.view(), wish.info) {
            let who = self.member_name(round, content, wish.info);
            let name = &self.clients[k].name;
            let text = format!("{name} moves {who} between active service and the reserve bench.");
            self.log(&text);
        }
        self.tell_crew(round, content, CrewNews::default());
    }

    /// Something about a player's character has changed that the campaign tells them.
    pub(super) fn people_know(&mut self) {
        if let Some(campaign) = &mut self.desk.current {
            campaign.people_changed();
        }
    }
}
