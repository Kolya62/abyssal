// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A round on a client: what the server says goes into the simulation, what the player does goes to
//! the server.
//!
//! Rules: ADR 0033, `docs/specs/net-character-control.md` §7, `docs/specs/net-client-simulation.md`.
//!
//! The own character moves at once, without waiting for the server. Every tick's input has a number,
//! and the server says with each position which input it had come to; the difference to where the
//! character was here at that input is the error to correct.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use abyssal_content::missions::MissionClass;
use abyssal_sim::sim::net::characters::NetKeys;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::map_news::{self, MapNews};
use abyssal_world::missions::told;
use abyssal_world::round::exchange::{Exchange, Exchanges};
use abyssal_world::round::{BuiltRound, RoundContent, RoundView};

use crate::bitstream::{BitReader, BitWriter};
use crate::body_sync::apply_body_position;
use crate::bridge::components::apply_component_state;
use crate::bridge::events::{Applier, Consequence};
use crate::bridge::missions::take_update;
use crate::bridge::spawns::SubIds;
use crate::bridge::status::apply_status;
use crate::character_events::StatusState;
use crate::client_requests::{Ask, Requests, Said};
use crate::entity_spawner::{ItemPlacement, SpawnerEvent};
use crate::error::NetResult;
use crate::event_dispatch::{EntityEventBody, Layout, Layouts};
use crate::event_messages::EventMessage;
use crate::event_queue::{ClientEvents, EventSegment};
use crate::finalize_tail::ActiveOrder;
use crate::headers::{ClientNetSegment, ServerNetSegment};
use crate::ids::is_newer;
use crate::ingame::{cursor_angle_to_wire, input_flags, route_character_control};
use crate::item_events::ItemEvent;
use crate::mission_messages::MissionUpdate;
use crate::replication::{
    CharacterInputSegment, CharacterInputState, CharacterPositionBody, ClientCharacterInput,
    EntityEvent, EntityEventBatch, EntityEventInitialSegment, EntityPositionUpdate,
    PhysicsBodyState, SpectatingPos,
};
use crate::respawn::{ClientRespawn, RespawnNote};
use crate::segment_table::SegmentTableWriter;

/// The most inputs in one update: a second's worth.
const MAX_INPUTS: usize = 60;
/// The most remembered places of the own character.
const MAX_PLACES: usize = 120;
/// An error (m) up to this is left alone.
const TOLERANCE: f32 = 0.01;
/// An error (m) from this on puts the own character where the server has it.
const LOST: f32 = 0.5;
/// Metres of a pixel.
const PX: f32 = 0.01;
/// So many answers of the server in a row may tell the own character's place in another space.
const MAX_APART: u32 = 10;
/// Seconds without news of a character until it stands still, and until it disappears.
const SILENCE: [f64; 2] = [2.0, 3.5];

/// Where the own character was when an input was given.
#[derive(Debug, Clone, Copy)]
struct Place {
    id: u16,
    position: [f32; 2],
}

/// How far the space of every submarine is from the open sea (m): a place aboard is told in the
/// submarine's own space.
fn space_gaps(sim: &Simulation) -> Vec<[f32; 2]> {
    let scene = sim.physics();
    let gap = |i: usize| {
        let (at, own) = (
            scene.submarine_world_position(i)?,
            scene.hidden_position(i)?,
        );
        Some([0, 1].map(|k| (at[k] - own[k]) * PX))
    };
    (0..scene.submarine_count()).filter_map(gap).collect()
}

/// The way between two places that may be told in different spaces. Where a character comes aboard,
/// goes out, or stands between two rooms, server and client change the space some ticks apart, and
/// the same place looks hundreds of metres off.
fn same_space(error: [f32; 2], gaps: &[[f32; 2]]) -> [f32; 2] {
    let length = |v: [f32; 2]| v[0].hypot(v[1]);
    if length(error) <= LOST {
        return error;
    }
    let sea = [0.0; 2];
    let spaces = || std::iter::once(&sea).chain(gaps);
    let ways = spaces()
        .flat_map(|from| spaces().map(move |to| [0, 1].map(|k| error[k] - from[k] + to[k])));
    // Only what makes it the same place counts; else it is as far as it looks.
    ways.filter(|w| length(*w) <= LOST)
        .min_by(|a, b| length(*a).total_cmp(&length(*b)))
        .unwrap_or(error)
}

/// How a round goes, for logs and tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoundStats {
    /// Events carried out.
    pub events: u32,
    /// Events that could not be read or belong to nothing.
    pub bad_events: u32,
    /// Items that were made before what they are in. An original client leaves them lying about.
    pub homeless: u32,
    /// Position updates of items and submarines.
    pub bodies: u32,
    /// Position updates of characters.
    pub characters: u32,
    /// Position updates of unknown entities.
    pub unknown: u32,
    /// Corrections of the own character.
    pub corrections: u32,
    /// The last of them: where the server has it from where this client had it.
    pub last_correction: [f32; 2],
    /// The largest of them (m).
    pub worst_correction: f32,
    /// Messages about missions.
    pub missions: u32,
    /// Messages of scripted events.
    pub event_actions: u32,
}

/// A client's round.
#[derive(Debug)]
pub struct ClientRound {
    content: Arc<RoundContent>,
    layouts: Layouts,
    applier: Applier,
    /// This client's number: a character that appears with it is this client's.
    me: u8,
    events: ClientEvents<Ask>,
    requests: Requests,
    taken: u16,
    own: Option<EntityId>,
    input_id: u16,
    inputs: VecDeque<ClientCharacterInput>,
    places: VecDeque<Place>,
    heard: HashMap<u16, f64>,
    /// What a spectator looks at.
    pub spectating: Option<[f32; 2]>,
    /// The classes of the round's missions.
    missions: Vec<Option<MissionClass>>,
    /// What the server has said of them since the last tick.
    mission_news: Vec<MissionUpdate>,
    map_news: Vec<MapNews>,
    /// How many answers in a row have told the own character's place in another space.
    apart: u32,
    now: f64,
    sending_time: f32,
    round_time: f32,
    /// Seconds until the round ends, 0 if it does not.
    ends_in: f32,
    respawn: ClientRespawn,
    /// Orders that held for the whole crew when this client joined.
    orders: Vec<ActiveOrder>,
    /// Items the server will exchange, which this round still has.
    awaited: Vec<EntityId>,
    /// Items it has exchanged, which this round has not had at all. Their numbers mean them until the
    /// server says so.
    exchanged: HashSet<u16>,
    stats: RoundStats,
}

impl ClientRound {
    /// The round a client has built; `shuttle` is the submarine players come back in.
    #[must_use]
    pub fn new(content: Arc<RoundContent>, round: &BuiltRound, shuttle: Option<usize>) -> Self {
        let subs = &round.records.submarines;
        Self {
            layouts: Layouts::of_round(&content, round),
            applier: Applier::new(SubIds(subs.iter().map(|s| s.id.0).collect())),
            content,
            me: 0,
            events: ClientEvents::default(),
            requests: Requests::default(),
            taken: 0,
            own: None,
            input_id: 0,
            inputs: VecDeque::new(),
            places: VecDeque::new(),
            heard: HashMap::new(),
            spectating: None,
            missions: { round.campaign.missions.list.iter() }
                .map(|m| m.mission.prefab.class)
                .collect(),
            mission_news: Vec::new(),
            map_news: Vec::new(),
            apart: 0,
            now: 0.0,
            sending_time: 0.0,
            round_time: 0.0,
            ends_in: 0.0,
            respawn: ClientRespawn::new(round, shuttle),
            orders: Vec::new(),
            awaited: Vec::new(),
            exchanged: HashSet::new(),
            stats: RoundStats::default(),
        }
    }

    /// What perks exchange in this round.
    #[must_use]
    pub fn with_exchanges(self, exchanges: &Exchanges) -> Self {
        Self {
            awaited: exchanges.awaited.clone(),
            exchanged: exchanges.done.iter().map(|e| e.old.0).collect(),
            ..self
        }
    }

    /// The items the server will exchange and has not told yet.
    pub(crate) fn awaited(&self) -> &[EntityId] {
        &self.awaited
    }

    /// The exchange an event tells of.
    pub(crate) fn exchange_in(&self, event: &EntityEvent) -> Option<Exchange> {
        let mut r = BitReader::new(&event.body);
        let vanilla = event.type_hash == 0;
        match vanilla.then(|| self.layouts.read(event.entity_id, &mut r)) {
            Some(Ok(EntityEventBody::Item(ItemEvent::Swap { new_id, prefab }))) => Some(Exchange {
                old: EntityId(event.entity_id),
                new: EntityId(new_id),
                prefab,
            }),
            _ => None,
        }
    }

    /// The round has another team, which comes back in this submarine.
    #[must_use]
    pub fn with_rivals(self, round: &BuiltRound, shuttle: Option<usize>) -> Self {
        Self {
            respawn: self.respawn.with_rivals(round, shuttle),
            ..self
        }
    }

    /// The character this client controls.
    #[must_use]
    pub fn own(&self) -> Option<EntityId> {
        self.own
    }

    /// How long the round has run on the server.
    #[must_use]
    pub fn round_time(&self) -> f32 {
        self.round_time
    }

    /// What the player is told about coming back and the end of the round.
    #[must_use]
    pub fn respawn_note(&self, now: f64) -> Option<RespawnNote> {
        self.respawn.note(f64::from(self.ends_in), now)
    }

    /// How often the server has said that it waits for an answer to the question after death.
    #[must_use]
    pub fn questions(&self) -> u32 {
        self.respawn.questions()
    }

    /// Whether the respawn shuttle is about to leave.
    #[must_use]
    pub fn shuttle_leaving(&self) -> bool {
        self.respawn.leaving()
    }

    /// Seconds until the round is over, if it soon is.
    #[must_use]
    pub fn ends_in(&self) -> Option<f32> {
        (self.ends_in > 0.0).then_some(self.ends_in)
    }

    /// Whether to warn the player, once, that the shuttle they are in is about to leave.
    pub fn shuttle_warning(&mut self, sim: &Simulation, now: f64) -> bool {
        self.respawn.warns(sim, self.own, now)
    }

    /// How the round goes.
    #[must_use]
    pub fn stats(&self) -> &RoundStats {
        &self.stats
    }

    /// Whether the client has caught up with the round.
    #[must_use]
    pub fn synced(&self) -> bool {
        self.events.synced()
    }

    /// The newest event of the server the client has.
    #[must_use]
    pub fn received(&self) -> u16 {
        self.events.received()
    }

    /// Tells the round this client's number.
    pub(crate) fn set_session_id(&mut self, id: u8) {
        self.me = id;
    }

    /// An update of the server has arrived.
    pub(crate) fn heard(&mut self, sending_time: f32, [round_time, ends_in]: [f32; 2], now: f64) {
        self.sending_time = sending_time;
        (self.round_time, self.ends_in) = (round_time, ends_in);
        self.now = now;
    }

    pub(crate) fn events_taken(&mut self, id: u16) {
        self.taken = id;
    }

    /// Reads a segment about entities.
    pub(crate) fn read_segment(
        &mut self,
        kind: ServerNetSegment,
        r: &mut BitReader,
        sim: &mut Simulation,
    ) -> NetResult<()> {
        match kind {
            ServerNetSegment::EntityPosition => {
                let update = EntityPositionUpdate::read(r)?;
                self.position(sim, &update)
            }
            ServerNetSegment::EntityEvent => {
                let batch = EntityEventBatch::read(r)?;
                self.take_events(sim, EventSegment::New(batch));
                Ok(())
            }
            ServerNetSegment::EntityEventInitial => {
                let segment = EntityEventInitialSegment::read(r)?;
                self.take_events(sim, EventSegment::Initial(segment));
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Reads a `Mission` message; it counts from the next tick on.
    pub(crate) fn read_mission(&mut self, r: &mut BitReader) -> NetResult<()> {
        let class = |index: u8| self.missions.get(usize::from(index)).copied().flatten();
        let update = MissionUpdate::read(class, r)?;
        self.stats.missions += 1;
        self.mission_news.push(update);
        Ok(())
    }

    /// Reads an `Eventaction` message and shows what it says.
    pub(crate) fn read_event_action(
        &mut self,
        r: &mut BitReader,
        sim: &mut Simulation,
    ) -> NetResult<()> {
        let message = EventMessage::read(r)?;
        self.stats.event_actions += 1;
        match &message {
            EventMessage::News(news) => sim.told_event(news),
            // Taken over after the next tick, with the campaign.
            EventMessage::Map(news) => self.map_news.push(news.clone()),
        }
        Ok(())
    }

    /// Call right after every tick of the simulation: how the missions stand, as the server says,
    /// and what is shown of them.
    pub fn after_tick(&mut self, round: &mut RoundView<'_>, dt: f32) {
        for update in std::mem::take(&mut self.mission_news) {
            take_update(round, &self.content, &update);
        }
        // Without a campaign there is no map these could change.
        for news in std::mem::take(&mut self.map_news) {
            map_news::follow(round, &self.content, news);
        }
        told::update(round, &self.content, dt);
        // The dead control nobody; what they look at is up to them.
        let health = self.own.and_then(|own| round.sim.character_health(own));
        if health.is_some_and(|h| h.dead) {
            self.lose_control(round.sim);
        }
    }

    fn take_events(&mut self, sim: &mut Simulation, segment: EventSegment) {
        for event in self.events.take(segment) {
            self.event(sim, &event);
        }
        let received = if self.events.synced() {
            self.events.received()
        } else {
            // While catching up the numbers belong to another list.
            return;
        };
        self.fill_inventories(sim, received);
    }

    fn fill_inventories(&mut self, sim: &mut Simulation, received: u16) {
        let (requests, now) = (&self.requests, self.now);
        let held = |owner, component| requests.holds(owner, component, now);
        let filled = self.applier.fill_inventories(sim, received, &held);
        self.requests.filled(sim, &filled);
    }

    fn event(&mut self, sim: &mut Simulation, event: &EntityEvent) {
        let id = event.entity_id;
        if event.type_hash != 0 {
            tracing::debug!("an event of the package {:#x} for {id}", event.type_hash);
            return;
        }
        if self.exchanged.contains(&id) {
            // Whatever else was said of the old item, it is gone.
            if ItemEvent::is_swap(&event.body) {
                self.exchanged.remove(&id);
            }
            self.stats.events += 1;
            return;
        }
        let mut r = BitReader::new(&event.body);
        let body = match self.layouts.read(id, &mut r) {
            Ok(body) => body,
            Err(e) => {
                self.stats.bad_events += 1;
                tracing::warn!("event for {id}: {e}");
                return;
            }
        };
        self.stats.events += 1;
        if let EntityEventBody::Respawn(e) = &body {
            self.respawn.take_all(sim, e.own_team, &e.teams, self.now);
            return;
        }
        if let EntityEventBody::Spawner(e) = &body {
            self.layouts.follow(e);
            if let SpawnerEvent::SpawnItem(item) = e
                && let ItemPlacement::Inventory { inventory_id, .. } = item.placement
                && !sim.has_entity(EntityId(inventory_id))
            {
                self.stats.homeless += 1;
            }
            if let SpawnerEvent::Remove { entity_id } = e {
                self.heard.remove(entity_id);
                self.requests.forget(*entity_id);
                if self.own == Some(EntityId(*entity_id)) {
                    self.lose_control(sim);
                }
            }
        }
        if let EntityEventBody::Item(ItemEvent::Component { index, state }) = &body
            && let (Ok(index), Some(Layout::Item(layout))) =
                (usize::try_from(*index), self.layouts.get(id))
            && let Some(kind) = layout.components.get(index)
            && !self.requests.told(id, index, kind, state, self.now)
        {
            return;
        }
        let consequence = self.applier.apply(sim, &self.content, id, &body);
        if let EntityEventBody::Spawner(SpawnerEvent::SpawnCharacter(c)) = &body {
            let owner = c.person.as_ref().and_then(|p| p.owner);
            if self.me != 0 && owner == Some(self.me) {
                self.take_control(sim, EntityId(c.entity_id));
            }
        }
        if let Some(Consequence::Control {
            is_you, character, ..
        }) = consequence
        {
            let character = EntityId(character);
            if is_you {
                self.take_control(sim, character);
            } else if self.own == Some(character) {
                self.lose_control(sim);
            }
        }
    }

    fn take_control(&mut self, sim: &mut Simulation, character: EntityId) {
        if self.own == Some(character) {
            return;
        }
        self.lose_control(sim);
        tracing::info!("this client controls the character {}", character.0);
        self.own = Some(character);
        self.input_id = 0;
        self.inputs.clear();
        self.places.clear();
        sim.set_character_net_remote(character, false);
        sim.set_character_enabled(character, true);
        sim.set_character_input(character, Some(Default::default()));
        sim.set_controlled(Some(character));
    }

    fn lose_control(&mut self, sim: &mut Simulation) {
        if let Some(old) = self.own.take() {
            sim.set_character_input(old, None);
            sim.set_controlled(None);
        }
    }

    fn position(&mut self, sim: &mut Simulation, update: &EntityPositionUpdate) -> NetResult<()> {
        let id = update.header.entity_id;
        let mut r = BitReader::new(&update.body);
        if let Some(Layout::Character(layout)) = self.layouts.get(id) {
            let limb_healths = layout.limb_healths;
            let body = CharacterPositionBody::read(&mut r)?;
            let status = if body.has_status {
                Some(StatusState::read(limb_healths, &mut r)?)
            } else {
                None
            };
            self.stats.characters += 1;
            self.heard.insert(id, self.now);
            self.character_position(sim, id, &body);
            if let Some(status) = status {
                apply_status(sim, id, &status);
            }
            return Ok(());
        }
        let entity = EntityId(id);
        let scene = sim.physics();
        let handle = scene
            .body(entity)
            .or_else(|| scene.submarine_body_by_id(entity));
        let Some(handle) = handle else {
            self.stats.unknown += 1;
            tracing::debug!("a position of {id}, which has no body here");
            return Ok(());
        };
        let state = PhysicsBodyState::read(&mut r)?;
        self.stats.bodies += 1;
        if let Err(e) = apply_body_position(sim.net_solver(), handle, &state) {
            tracing::warn!("a position of {id}: {e}");
        }
        Ok(())
    }

    fn character_position(&mut self, sim: &mut Simulation, id: u16, body: &CharacterPositionBody) {
        let character = EntityId(id);
        let Some(pose) = sim.net_pose(character) else {
            return;
        };
        sim.set_character_enabled(character, true);
        let off = |from: [f32; 2]| {
            [
                body.sim_position[0] - from[0],
                body.sim_position[1] - from[1],
            ]
        };
        let length = |v: [f32; 2]| v[0].hypot(v[1]);
        if let CharacterInputState::Own { last_update_id } = body.input {
            if self.own != Some(character) {
                // The control event has not come yet.
                return;
            }
            if is_newer(last_update_id, self.input_id) {
                // Somebody else controlled it before: go on from there.
                self.input_id = last_update_id;
                self.inputs.clear();
                self.places.clear();
                sim.net_place(character, body.sim_position);
                return;
            }
            let Some(k) = self.places.iter().position(|p| p.id == last_update_id) else {
                return;
            };
            let far = off(self.places[k].position);
            let error = same_space(far, &space_gaps(sim));
            self.apart = if error == far { 0 } else { self.apart + 1 };
            // It does not find the way by itself: where the server has it counts.
            let error = if self.apart > MAX_APART { far } else { error };
            // What the server has come to is history; the rest is still to be judged, from the
            // corrected place on.
            self.places.drain(..k);
            for p in &mut self.places {
                p.position = [p.position[0] + error[0], p.position[1] + error[1]];
            }
            let size = length(error);
            if size > TOLERANCE {
                self.stats.corrections += 1;
                self.stats.last_correction = error;
                self.stats.worst_correction = self.stats.worst_correction.max(size);
            }
            if size > LOST {
                self.places.clear();
                sim.net_place(character, body.sim_position);
            } else if size > TOLERANCE {
                sim.net_shift(character, error);
            }
            return;
        }
        route_character_control(sim, id, body);
        let error = off(pose.position);
        if length(error).powi(2) > TOLERANCE {
            sim.net_shift(character, error);
        }
        let spin = body.collider_rotation.map(|(_, spin)| spin);
        sim.net_set_velocity(character, body.linear_velocity, spin);
    }

    /// Orders that already hold for the whole crew. They count once this client has caught up: what
    /// they are about may still have to come.
    pub fn set_orders(&mut self, orders: Vec<ActiveOrder>) {
        self.orders = orders;
    }

    /// Call right before every tick of the simulation: notes what the player does in it.
    pub fn before_tick(&mut self, sim: &mut Simulation, now: f64) {
        self.now = self.now.max(now);
        if self.events.synced() && !self.orders.is_empty() {
            // An order about something that is not there yet would be dropped at once.
            self.orders.retain(|order| {
                let holds = order.can_hold(sim);
                if holds {
                    order.apply(sim);
                }
                !holds
            });
        }
        self.watch_silence(sim);
        self.release(sim);
        // The server lets a player's character into the round with the first input it gets, so
        // there is nothing to wait for.
        let Some(own) = self.own else {
            return;
        };
        let (Some(pose), Some(keys)) = (sim.net_pose(own), sim.net_keys(own)) else {
            return;
        };
        self.places.push_back(Place {
            id: self.input_id,
            position: pose.position,
        });
        if self.places.len() > MAX_PLACES {
            self.places.pop_front();
        }
        let facing_right = sim.character(own).is_none_or(|(_, rd)| rd.dir > 0.0);
        let aim = match (keys.cursor, sim.character_aim_reference(own)) {
            (Some(cursor), Some(from)) => cursor_angle_to_wire(cursor, from),
            _ => 0,
        };
        self.inputs.push_front(ClientCharacterInput {
            states: states_of(&keys, facing_right),
            aim,
            interact: keys.focus.map(|f| f.0),
        });
        self.input_id = self.input_id.wrapping_add(1);
        self.inputs.truncate(MAX_INPUTS);
        if self.events.synced() {
            self.requests.collect(
                sim,
                &self.layouts,
                own,
                self.input_id,
                self.now,
                &mut self.events,
            );
        }
    }

    /// What the player has said since the last call.
    pub(crate) fn take_said(&mut self, sim: &mut Simulation) -> Vec<Said> {
        if self.own.is_none() {
            // Nobody looks at the actions of a spectator otherwise.
            for action in sim.take_net_actions() {
                // Everything else needs a character.
                let _other = self.requests.hear(sim, action);
            }
        }
        std::mem::take(&mut self.requests.said)
    }

    /// Carries out what the server has said about things the player was just changing.
    fn release(&mut self, sim: &mut Simulation) {
        for (item, index, state) in self.requests.released(self.now) {
            sim.as_told(|sim| apply_component_state(sim, EntityId(item), index, &state));
        }
        if self.events.synced() {
            let received = self.events.received();
            self.fill_inventories(sim, received);
        }
    }

    /// Characters the server says nothing about stop and then disappear: they are too far away.
    fn watch_silence(&mut self, sim: &mut Simulation) {
        for id in sim.character_ids() {
            if self.own == Some(id) {
                continue;
            }
            let since = *self.heard.entry(id.0).or_insert(self.now);
            let silent = self.now - since;
            if silent > SILENCE[1] {
                sim.set_character_enabled(id, false);
            } else {
                sim.set_character_frozen(id, silent > SILENCE[0]);
            }
        }
    }

    /// Writes the round's part of an update.
    pub(crate) fn write(
        &mut self,
        w: &mut BitWriter,
        table: &mut SegmentTableWriter<ClientNetSegment>,
        sim: &Simulation,
        now: f64,
    ) {
        let (requests, layouts) = (&mut self.requests, &self.layouts);
        let header = w.len_bytes() + 8;
        let mut body = |ask: &Ask| requests.body(sim, layouts, ask);
        if let Some(batch) = self.events.next_packet(self.taken, now, header, &mut body) {
            table.start_new_segment(w, ClientNetSegment::EntityState);
            batch.write(w);
        }
        if self.own.is_some() {
            table.start_new_segment(w, ClientNetSegment::CharacterInput);
            CharacterInputSegment {
                last_network_update_id: self.input_id,
                inputs: self.inputs.iter().copied().collect(),
            }
            .write(w);
        }
        if let Some(position) = self.spectating {
            table.start_new_segment(w, ClientNetSegment::SpectatingPos);
            SpectatingPos { position }.write(w);
        }
    }

    /// Whether the server has already processed the input `id` of this client.
    #[must_use]
    pub fn input_done(&self, id: u16) -> bool {
        self.places.front().is_none_or(|p| !is_newer(id, p.id))
    }
}

/// The keys as the wire has them.
fn states_of(keys: &NetKeys, facing_right: bool) -> u16 {
    use input_flags as f;
    let (m, a) = (&keys.movement, &keys.actions);
    [
        (m.left, f::LEFT),
        (m.right, f::RIGHT),
        (m.up, f::UP),
        (m.down, f::DOWN),
        (!facing_right, f::FACING_LEFT),
        (m.run, f::RUN),
        (m.crouch, f::CROUCH),
        (a.select.hit, f::SELECT),
        (a.use_key.held, f::USE),
        (a.aim.held, f::AIM),
        (a.attack.held, f::ATTACK),
        (m.ragdoll, f::RAGDOLL),
        (a.health.hit, f::HEALTH),
        (a.grab.hit, f::GRAB),
        (a.deselect.hit, f::DESELECT),
        (a.shoot.held, f::SHOOT),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .fold(0, |states, (_, flag)| states | flag)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `net-client-simulation.md`: the own character between two spaces.
    #[test]
    fn a_place_aboard_and_outside_is_the_same_place() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3;
        let gaps = [[794.0, -224.0], [600.0, -150.0]];
        // The server has it outside already, 10 cm further; or aboard still.
        assert!(near(same_space([794.1, -224.0], &gaps), [0.1, 0.0]));
        assert!(near(same_space([-794.0, 224.2], &gaps), [0.0, 0.2]));
        // From one submarine into another that is docked to it.
        assert!(near(same_space([194.0, -74.1], &gaps), [0.0, -0.1]));
        // What is far stays far, and what is near is not touched.
        assert_eq!(same_space([5.0, 5.0], &gaps), [5.0, 5.0]);
        assert_eq!(same_space([0.3, 0.0], &gaps), [0.3, 0.0]);
        assert_eq!(same_space([794.0, 0.0], &[]), [794.0, 0.0]);
    }
}
