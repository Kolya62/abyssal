// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Traitors in a [`ServerSession`]: when one appears, who is accused, and how it ends.
//!
//! Rules: `docs/specs/net-traitors.md`.

use std::sync::Arc;

use abyssal_content::events::EventPrefab;
use abyssal_content::events::actions::EventState;
use abyssal_sim::sim::events::traitors::MissionTraits;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::reputation;
use abyssal_world::map::LevelType;
use abyssal_world::round::{BuiltRound, RoundContent};

use super::{Phase, ServerSession};
use crate::bitstream::BitWriter;
use crate::chat::{ChatMessageType, ChatMode, ClientChatMessage};
use crate::headers::ServerPacketHeader;
use crate::round_messages::TraitorResults;
use crate::server_log::LogKind;
use crate::server_round::NewCrew;
use crate::server_settings::Setting;
use crate::traitors::{Candidate, Choice, Identity, Rules, accused, helpers};
use crate::transport::Datagram;

fn number(state: EventState) -> u8 {
    match state {
        EventState::Incomplete => 0,
        EventState::Completed => 1,
        EventState::Failed => 2,
    }
}

fn event_of(content: &RoundContent, name: &str) -> Option<Arc<EventPrefab>> {
    content.events.as_ref()?.prefab(name).cloned()
}

impl<S: Datagram> ServerSession<S> {
    /// Whether this server has traitors at all.
    pub(super) fn traitors_on(&self) -> bool {
        self.settings.number(Setting::TraitorProbability) > 0.0
    }

    /// A round begins.
    pub(super) fn begin_traitors(&mut self, round: &BuiltRound) {
        let campaign = round.session.as_ref().and_then(|s| s.campaign());
        if let Some(campaign) = campaign {
            let before = campaign.traitors.as_ref().map(|t| &t.element);
            self.traitors.load(before);
        }
        let probability = self.settings.number(Setting::TraitorProbability);
        self.traitors.begin(probability, &mut self.rng);
    }

    fn candidate(&self, k: usize) -> Candidate {
        let who = self.who(k);
        Candidate {
            client: self.clients[k].id,
            who: Identity {
                account: who.account,
                address: who.address,
            },
        }
    }

    /// The clients that could become traitors now, and how many have a character at all.
    fn candidates(&self, sim: &Simulation) -> (Vec<Candidate>, i32) {
        let Phase::Round(running) = &self.phase else {
            return (Vec::new(), 0);
        };
        let mut able = Vec::new();
        let mut players = 0;
        for (k, client) in self.clients.iter().enumerate() {
            let character = running.round.character(client.id);
            let Some(character) = character.filter(|c| sim.has_entity(*c)) else {
                continue;
            };
            players += 1;
            let busy =
                { self.traitors.active.iter() }.any(|a| a.choice.traitor.client == client.id);
            let fit = !sim.is_incapacitated(character);
            if fit && !busy {
                able.push(self.candidate(k));
            }
        }
        (able, players)
    }

    /// Call after every tick of a round.
    pub(super) fn step_traitors(&mut self, round: &mut BuiltRound, dt: f32) {
        let Phase::Round(running) = &self.phase else {
            return;
        };
        let content = Arc::clone(running.round.content());
        let character = self
            .accused(&round.sim)
            .and_then(|id| running.round.character(id));
        round.sim.set_accused(character);
        for line in round.sim.take_event_log_lines() {
            self.note(LogKind::Traitors, &line);
        }
        let main = round
            .sim
            .physics()
            .submarine_world_position(round.info.main_sub);
        // In an outpost there is no way to go.
        let way = { round.campaign.level.data.as_ref() }
            .filter(|d| d.level_type != LevelType::Outpost)
            .map(|d| d.size[0] as f32);
        let half_way = way.is_some_and(|w| main.is_some_and(|p| p[0] > w / 2.0));
        if let Some(event) = self.traitors.wanted.take() {
            let event = Some(event).filter(|e| !e.is_empty());
            if !self.force_traitor(round, event.as_deref()) {
                let what = event.unwrap_or_default();
                self.note(
                    LogKind::Traitors,
                    &format!("No traitor event \"{what}\", or nobody for it."),
                );
            }
        }
        if self.traitors.is_due(half_way, dt, &mut self.rng)
            && let Some(choice) = self.choose_traitor(round, &content)
        {
            self.start_traitor(round, choice);
        }
        self.tell_traitors(&round.sim);
        self.tell_the_dead(&round.sim);
    }

    fn choose_traitor(&mut self, round: &BuiltRound, content: &RoundContent) -> Option<Choice> {
        let missions: Vec<MissionTraits> = { round.campaign.missions.list.iter() }
            .map(|m| &m.mission.prefab)
            .map(|p| MissionTraits {
                identifier: p.identifier.clone(),
                tags: p.tags.clone(),
                kind: p.mission_type.clone(),
            })
            .collect();
        let campaign = round.session.as_ref().and_then(|s| s.campaign());
        let reputation = |faction: &str| {
            let mut factions = content.map.factions.iter();
            let def = factions.find(|f| f.identifier.eq_ignore_ascii_case(faction))?;
            Some(reputation::value(campaign?, def))
        };
        let suitable = round.sim.suitable_traitor_events(&missions, &reputation);
        let (candidates, players) = self.candidates(&round.sim);
        let rules = Rules {
            danger: self.settings.int(Setting::TraitorDangerLevel),
            min_players: usize::try_from(self.settings.int(Setting::TraitorsMinPlayerCount))
                .unwrap_or(1),
            players,
            campaign: campaign.is_some(),
        };
        let all = |name: &str| event_of(content, name);
        self.traitors
            .choose(&suitable, &candidates, rules, &all, &mut self.rng)
    }

    fn start_traitor(&mut self, round: &mut BuiltRound, choice: Choice) {
        let Phase::Round(running) = &self.phase else {
            return;
        };
        let character = |c: &Candidate| running.round.character(c.client);
        let Some(main) = character(&choice.traitor) else {
            return;
        };
        let others: Vec<EntityId> = choice.helpers.iter().filter_map(character).collect();
        let name = |c: &Candidate| {
            let client = self.clients.iter().find(|o| o.id == c.client);
            client.map(|c| c.name.clone()).unwrap_or_default()
        };
        let who = name(&choice.traitor);
        let event = choice.event.identifier.clone();
        let started = round.sim.start_traitor_event(&event, (main, &who), &others);
        if let Err(e) = started {
            tracing::error!("traitor event: {e}");
            return;
        }
        let mut line = format!("{who} was selected as a traitor. Selected event: {event}");
        if !choice.helpers.is_empty() {
            let names: Vec<String> = choice.helpers.iter().map(name).collect();
            line.push_str(&format!(", secondary traitors: {}", names.join(", ")));
        }
        self.note(LogKind::Traitors, &line);
        let id = choice.traitor.client;
        self.traitors.begun(choice);
        self.traitor_message(id, EventState::Incomplete, &event);
    }

    /// Begins an event now, for whoever is chosen (a console command). `None`: any, as soon as
    /// somebody can be chosen.
    pub fn force_traitor(&mut self, round: &mut BuiltRound, event: Option<&str>) -> bool {
        let Some(event) = event else {
            self.traitors.hurry();
            return true;
        };
        let Phase::Round(running) = &self.phase else {
            return false;
        };
        let event = event_of(running.round.content(), event).filter(|e| e.traitor().is_some());
        let (candidates, _) = self.candidates(&round.sim);
        let (Some(event), Some(traitor)) =
            (event, self.traitors.somebody(&candidates, &mut self.rng))
        else {
            return false;
        };
        let helpers = helpers(&event, &traitor, &candidates, &mut self.rng);
        self.start_traitor(
            round,
            Choice {
                event,
                traitor,
                helpers,
            },
        );
        true
    }

    /// A guard of a server with traitors has a book about them.
    pub(super) fn equip_guards(
        &self,
        sim: &mut Simulation,
        content: &RoundContent,
        crew: &NewCrew,
    ) {
        const GUARD: &str = "securityofficer";
        const BOOK: &str = "traitorguidelinesforsecurity";
        if !self.traitors_on() {
            return;
        }
        let mut items = content.prefabs.items.iter();
        let has = |tags: &[String]| tags.iter().any(|t| t.eq_ignore_ascii_case(BOOK));
        let Some(book) = items.find(|p| has(&p.tags)).map(|p| p.identifier.clone()) else {
            return;
        };
        let players = crew.players.iter().map(|(_, a)| a.id);
        for character in players.chain(crew.bots.iter().copied()) {
            let job = sim.character_info(character).and_then(|i| i.job.as_ref());
            if job.is_some_and(|j| j.identifier().eq_ignore_ascii_case(GUARD))
                && sim.spawn_item_in_inventory(character, &book).is_none()
            {
                tracing::debug!("no room for {book}");
            }
        }
    }

    /// Whoever comes back is no traitor any more, though the task goes on.
    pub(super) fn traitors_return(&mut self, back: &[(u8, crate::server_crew::Player)]) {
        for (id, _) in back {
            let was = { self.traitors.active.iter() }.any(|a| a.choice.traitor.client == *id);
            if let Some(k) = self
                .clients
                .iter()
                .position(|c| c.id == *id)
                .filter(|_| was)
            {
                self.tell(
                    k,
                    ChatMessageType::ServerMessageBox,
                    "TraitorRespawnMessage~",
                );
            }
        }
    }

    /// Tells those whom a traitor has killed.
    fn tell_the_dead(&mut self, sim: &Simulation) {
        let Phase::Round(running) = &self.phase else {
            return;
        };
        let mut told = Vec::new();
        for (k, client) in self.clients.iter().enumerate() {
            let Some(character) = running.round.character(client.id) else {
                continue;
            };
            let killer = { sim.character_health(character) }
                .filter(|h| h.dead)
                .and_then(|h| h.cause_of_death.as_ref()?.killer);
            let by_traitor = killer.is_some_and(|by| by != character && sim.is_traitor(by));
            if by_traitor && !self.traitors.victims.contains(&character) {
                told.push((k, character));
            }
        }
        for (k, character) in told {
            self.traitors.victims.push(character);
            let kind = ChatMessageType::ServerMessageBoxInGame;
            self.tell(k, kind, "KilledByTraitorNotification~");
        }
    }

    /// Tells the traitors how their tasks stand.
    fn tell_traitors(&mut self, sim: &Simulation) {
        if self.traitors.active.is_empty() {
            return;
        }
        let mut news = Vec::new();
        for now in sim.traitor_events() {
            let mut active = self.traitors.active.iter_mut();
            let of = active.find(|a| a.choice.event.identifier == now.event);
            if let Some(a) = of.filter(|a| a.told != now.state) {
                a.told = now.state;
                news.push((a.choice.traitor.client, now.state, now.event));
            }
        }
        for (client, state, event) in news {
            self.traitor_message(client, state, &event);
        }
    }

    /// The traitors and their tasks, for the console.
    pub(super) fn traitor_lines(&self) -> Vec<String> {
        let name = |c: &Candidate| {
            let client = self.clients.iter().find(|o| o.id == c.client);
            client.map_or("?", |c| c.name.as_str())
        };
        if self.traitors.active.is_empty() {
            return vec!["There are no traitors.".to_owned()];
        }
        { self.traitors.active.iter() }
            .map(|a| {
                let choice = &a.choice;
                let who = name(&choice.traitor);
                let mut line = format!("- {} ({:?}): {who}", choice.event.identifier, a.told);
                for helper in &choice.helpers {
                    line.push_str(", ");
                    line.push_str(name(helper));
                }
                line
            })
            .collect()
    }

    fn traitor_message(&mut self, client: u8, state: EventState, event: &str) {
        if let Some(k) = self.clients.iter().position(|c| c.id == client) {
            self.send(
                k,
                ServerPacketHeader::TraitorMessage,
                |w: &mut BitWriter| {
                    w.write_byte(number(state));
                    w.write_string(event);
                },
            );
        }
    }

    /// Client `k` accuses somebody, or (0) nobody.
    pub(super) fn accuse(&mut self, k: usize, whom: i32, sim: Option<&mut Simulation>) {
        let Phase::Round(running) = &self.phase else {
            return;
        };
        if !self.clients[k].in_game || running.round.character(self.clients[k].id).is_none() {
            return;
        }
        let whom = u8::try_from(whom).ok().filter(|w| *w != 0);
        let whom = whom.filter(|w| self.clients.iter().any(|c| c.id == *w));
        self.clients[k].votes.traitor = whom;
        let character = whom.and_then(|w| running.round.character(w));
        let content = Arc::clone(running.round.content());
        let (Some(character), Some(sim)) = (character, sim) else {
            return;
        };
        let name = sim.character_info(character).map(|i| i.name.clone());
        let words = content.texts.lookup("traitor.blamebutton.dialog");
        let (Some(name), Some(words)) = (name, words) else {
            return;
        };
        let text = words.replace("[name]", &name);
        if self.passes_filter(k, &text, 1.0) {
            let message = ClientChatMessage {
                net_state_id: 0,
                kind: ChatMessageType::Radio,
                mode: ChatMode::Radio,
                text,
                order: None,
            };
            self.relay(k, &message, Some(sim));
        }
    }

    /// Whom enough of the crew accuse.
    fn accused(&self, sim: &Simulation) -> Option<u8> {
        let Phase::Round(running) = &self.phase else {
            return None;
        };
        let mut votes: Vec<(u8, usize)> = Vec::new();
        for client in &self.clients {
            // The dead have no say.
            let health =
                { running.round.character(client.id) }.and_then(|c| sim.character_health(c));
            let alive = health.is_some_and(|h| !h.dead);
            let Some(whom) = client.votes.traitor.filter(|_| alive) else {
                continue;
            };
            match votes.iter_mut().find(|(c, _)| *c == whom) {
                Some((_, n)) => *n += 1,
                None => votes.push((whom, 1)),
            }
        }
        let enough = { &self.settings }.number(Setting::MinPercentageOfPlayersForTraitorAccusation);
        accused(&votes, self.clients.len(), enough)
    }

    /// The round is over: how the traitor's task ended, and what a wrong accusation costs. Call
    /// after the events' own last actions, and before the campaign is saved.
    pub(super) fn end_traitors(&mut self, round: &mut BuiltRound) {
        self.results = None;
        let accused = self.accused(&round.sim);
        let states = round.sim.traitor_events();
        let state_of = |event: &str| {
            let state = states.iter().find(|s| s.event == event).map(|s| s.state);
            state.unwrap_or(EventState::Incomplete)
        };
        let mut lines = Vec::new();
        for a in &self.traitors.active {
            let (event, choice) = (&a.choice.event, &a.choice);
            let Some(def) = event.traitor() else {
                continue;
            };
            let helps = |id| def.helpers_count && choice.helpers.iter().any(|h| h.client == id);
            let right = accused.is_some_and(|id| id == choice.traitor.client || helps(id));
            let done = state_of(&event.identifier) == EventState::Completed;
            let penalty = if accused.is_some() && !right {
                def.penalty
            } else {
                0
            };
            let id = choice.traitor.client;
            let how = if done {
                "completed their traitor objective successfully."
            } else {
                "failed to complete their traitor objective."
            };
            lines.push(format!("{} {how}", self.name_in_log(id)));
            if right {
                let who = self.name_in_log(id);
                lines.push(format!(
                    "{who} was correctly identified as the traitor, and will not receive any rewards."
                ));
            }
            self.results = Some(TraitorResults {
                voted_session_id: accused.unwrap_or(0),
                voted_correctly: right,
                objective_successful: done,
                money_penalty: penalty,
                event: event.identifier.clone(),
            });
        }
        let caught = self.results.as_ref().is_some_and(|r| r.voted_correctly);
        let winners: Vec<u8> = { self.traitors.active.iter() }
            .filter(|a| !caught && state_of(&a.choice.event.identifier) == EventState::Completed)
            .flat_map(|a| a.choice.helpers.iter().chain([&a.choice.traitor]))
            .map(|c| c.client)
            .collect();
        for id in winners {
            if let Some(k) = self.clients.iter().position(|c| c.id == id) {
                self.honour(k, "traitorwin");
            }
        }
        self.traitors.end(|a| {
            if state_of(&a.choice.event.identifier) == EventState::Completed && !caught {
                EventState::Completed
            } else {
                EventState::Failed
            }
        });
        for line in lines {
            self.note(LogKind::Traitors, &line);
        }
        let session = round.session.as_mut();
        if let Some(campaign) = session.and_then(|s| s.campaign_mut()) {
            let penalty = self.results.as_ref().map_or(0, |r| r.money_penalty);
            // Taken only from who has it.
            if penalty > 0 && campaign.wallet.balance >= penalty {
                campaign.wallet.balance -= penalty;
            }
            if let Some(kept) = &mut campaign.traitors {
                self.traitors.save(&mut kept.element);
            }
        }
    }
}
