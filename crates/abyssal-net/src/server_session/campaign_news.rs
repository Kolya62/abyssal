// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a round's events change on the map of a campaign, told to the clients at once: missions, open
//! paths, places, values; and recipes, which the crew learns in any round.
//!
//! Rules: `docs/specs/net-campaign.md` §10.

use super::*;
use crate::bridge::people::team_number;
use crate::campaign::crew::RecipeUnlocked;
use crate::codec::write_wire;
use abyssal_world::campaign::map_news::MapNews;
use abyssal_world::campaign::round_state::RoundNotice;

/// What has been told in this round.
#[derive(Debug, Default)]
pub(super) struct NewsDesk {
    /// Whoever comes later has to hear of it too.
    lasting: Vec<MapNews>,
    /// The clients who have heard of it.
    clients: Vec<u8>,
}

impl<S: Datagram> ServerSession<S> {
    /// Tells what has changed. Call after every tick of any round.
    pub(super) fn tell_map_news(&mut self, round: &mut BuiltRound) {
        let news = std::mem::take(&mut round.campaign.map_news);
        // Nobody sits at this machine to read the others.
        for notice in round.campaign.take_notices() {
            if let RoundNotice::Recipe { item } = notice {
                self.tell_recipe(item);
            }
        }
        let here: Vec<u8> = { self.clients.iter().filter(|c| c.in_game) }
            .map(|c| c.id)
            .collect();
        let knew = std::mem::replace(&mut self.map_news.clients, here.clone());
        for k in 0..self.clients.len() {
            let id = self.clients[k].id;
            if here.contains(&id) && !knew.contains(&id) {
                for n in self.map_news.lasting.clone() {
                    self.tell_map(k, n);
                }
            }
            for n in &news {
                self.tell_map(k, n.clone());
            }
        }
        // The rest is in the parts of the campaign, or in the next save.
        let lasts = |n: &MapNews| matches!(n, MapNews::Mission { .. } | MapNews::Path(_));
        self.map_news.lasting.extend(news.into_iter().filter(lasts));
    }

    fn tell_map(&mut self, k: usize, news: MapNews) {
        let message = EventMessage::Map(news);
        self.send(k, ServerPacketHeader::Eventaction, |w| message.write(w));
    }

    fn tell_recipe(&mut self, item: String) {
        // Recipes are found by the crew of a campaign, which is this team.
        let team = team_number(Team::Team1);
        let message = RecipeUnlocked { team, item };
        for k in 0..self.clients.len() {
            self.send(k, ServerPacketHeader::Unlockrecipe, |w| {
                write_wire(&message, w);
            });
        }
    }
}
