// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A round on the server: the players' inputs and requests go into the simulation, what happens
//! there goes to the clients.
//!
//! Rules: ADR 0033, `docs/specs/net-character-control.md` §7, `docs/specs/net-replication.md`,
//! `docs/specs/net-client-simulation.md` §1.

mod sides;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use abyssal_content::jobs::Team;
use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_core::random::MtRandom;
use abyssal_sim::sim::characters::anim::MovementInput;
use abyssal_sim::sim::crew::orders::Order;
use abyssal_sim::sim::info::Arrival;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::net::Entity;
use abyssal_sim::sim::net::characters::NetKeys;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::orders::OrderReader;
use abyssal_world::round::RoundContent;

use crate::bitstream::{BitReader, BitWriter};
use crate::body_sync::write_body_position;
use crate::bridge::components::{ComponentRequest, apply_component_request, component_parts};
use crate::bridge::properties::serve_property;
use crate::bridge::status::status_state;
use crate::character_events::StatusState;
use crate::error::{NetError, NetResult};
use crate::event_dispatch::Layout;
use crate::event_queue::{
    ClientEvent, ClientEventBuffer, EventPeer, EventSegment, EventTimes, ServerEvents,
};
use crate::headers::{ClientNetSegment, DisconnectReason, ServerNetSegment};
use crate::ids::is_newer;
use crate::ingame::{compose_character_position, cursor_from_wire, input_flags};
use crate::item_events::InventorySlots;
use crate::map_events::{HullEvent, RespawnChoice, paint_of};
use crate::netstruct::to_bytes;
use crate::property_change::PropertyChange;
use crate::replication::{
    CharacterInputSegment, ClientCharacterInput, EntityEvent, EntityEventBatch,
    EntityPositionHeader, SpectatingPos,
};
use crate::segment_table::SegmentTableWriter;
use crate::server_crew::Player;
use crate::server_missions::ServerMissions;
use crate::server_watch::{Key, Watch};
pub use sides::Side;

/// The most bytes of an update that positions may fill.
const POSITION_BYTES: usize = 1070;
/// Less than a step of the paint's strength on the wire.
const PAINT_STEP: f32 = 0.004;
/// The most packets of events in one update.
const EVENT_PACKETS: usize = 4;
/// Seconds between two looks for changes.
const WATCH_INTERVAL: f64 = 0.1;
/// The most inputs of a player that wait; past it only the newest half stays.
const MAX_INPUTS: usize = 60;
/// Seconds without an input until the player's keys count as released.
const INPUT_TIMEOUT: f64 = 0.5;
/// Distances (px) from which on characters are told less often, and the longest interval (s).
const CHARACTER_RANGE: [f32; 2] = [1000.0, 10_000.0];
/// Characters farther away than this (px) are not told at all.
const CHARACTER_LIMIT: f32 = 20_000.0;
/// Seconds between two reports of a character's health at the most and at the least.
const STATUS_INTERVALS: [f64; 2] = [0.25, 2.0];
/// How close (px) the submarine has to come to a level's end without an outpost.
const EXIT_DISTANCE: f32 = 8000.0;

/// One client's place in the round.
#[derive(Debug, Default)]
struct Peer {
    in_round: bool,
    events: EventPeer,
    requests: ClientEventBuffer,
    character: Option<EntityId>,
    /// What that is in the simulation: the id of a body that is gone can belong to another.
    body: Option<Entity>,
    /// Only watches: gets no character.
    spectator: bool,
    looks_at: Option<[f32; 2]>,
    /// Oldest first, with their numbers.
    inputs: VecDeque<(u16, ClientCharacterInput)>,
    last_input: u16,
    processed: u16,
    last_input_at: f64,
    keys: Option<NetKeys>,
    sent: HashMap<u16, f64>,
    pending: VecDeque<u16>,
    /// Since when the character has nobody to control it.
    left_at: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
struct ItemPace {
    interval: f64,
    at: f64,
}

/// Where the round leads to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Destination {
    /// The outpost at the end of the level.
    pub outpost: Option<usize>,
    /// The end of the level (px).
    pub exit: Option<[f32; 2]>,
}

/// A crew that has just appeared.
#[derive(Debug, Clone, Default)]
pub struct NewCrew {
    /// The clients that have got a character.
    pub players: Vec<(u8, Arrival)>,
    /// Those nobody plays.
    pub bots: Vec<EntityId>,
}

/// Who is to come back into the round now ([`ServerRound::dispatch`]).
#[derive(Debug, Clone, Default)]
pub struct Relief {
    /// Whose crew they are.
    pub team: Team,
    /// The players.
    pub waiting: Vec<(u8, Player)>,
    /// The bots that are dead.
    pub bots: Vec<EntityId>,
}

/// The round of a server.
#[derive(Debug)]
pub struct ServerRound {
    content: Arc<RoundContent>,
    watch: Watch,
    events: ServerEvents<Key>,
    peers: HashMap<u8, Peer>,
    /// The crew members nobody plays.
    bots: Vec<EntityId>,
    main_sub: usize,
    destination: Destination,
    next_watch: f64,
    started: Option<f64>,
    now: f64,
    paces: HashMap<u16, ItemPace>,
    /// The health each character was last told with, and when.
    told_health: HashMap<u16, (Option<StatusState>, f64)>,
    /// The teams: one, or two that fight each other.
    sides: Vec<Side>,
    rng: MtRandom,
    /// Seconds a character without its player lives on.
    pub kill_disconnected: f64,
    /// The missions and the events.
    pub missions: ServerMissions,
    /// What the ids of the campaign's save became in this round.
    saved_ids: Option<OrderReader>,
    /// Players may link radios to the chat.
    pub link_radios: bool,
    /// It is one of a campaign: dead bots stay dead, and shuttles bring no scooters.
    campaign: bool,
}

impl ServerRound {
    /// The round a server has built; `watch` has seen the part every client builds itself.
    #[must_use]
    pub fn new(
        content: Arc<RoundContent>,
        watch: Watch,
        main_sub: usize,
        destination: Destination,
        times: EventTimes,
        sides: Vec<Side>,
        seed: u32,
    ) -> Self {
        Self {
            content,
            watch,
            events: ServerEvents::new(times),
            peers: HashMap::new(),
            bots: Vec::new(),
            main_sub,
            destination,
            next_watch: 0.0,
            started: None,
            now: 0.0,
            paces: HashMap::new(),
            told_health: HashMap::new(),
            sides,
            rng: MtRandom::from_u32(seed),
            kill_disconnected: 120.0,
            missions: ServerMissions::default(),
            saved_ids: None,
            link_radios: true,
            campaign: false,
        }
    }

    /// The round has these missions.
    #[must_use]
    pub fn with_missions(self, missions: ServerMissions) -> Self {
        Self { missions, ..self }
    }

    /// The round has a crew nobody plays already. `saved_ids`: what the ids of the campaign's save
    /// became.
    #[must_use]
    pub fn with_crew(self, bots: Vec<EntityId>, saved_ids: Option<OrderReader>) -> Self {
        Self {
            bots,
            saved_ids,
            ..self
        }
    }

    /// The round is one of a campaign.
    #[must_use]
    pub fn in_campaign(self) -> Self {
        Self {
            campaign: true,
            ..self
        }
    }

    /// The content the round is made of.
    #[must_use]
    pub fn content(&self) -> &Arc<RoundContent> {
        &self.content
    }

    /// The clients whose characters these are.
    #[must_use]
    pub fn clients_of(&self, characters: &[EntityId]) -> Vec<u8> {
        { self.peers.iter() }
            .filter(|(_, p)| p.character.is_some_and(|c| characters.contains(&c)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Who plays whom: the character and the client's number.
    #[must_use]
    pub fn actors(&self) -> Vec<(EntityId, u8)> {
        { self.peers.iter() }
            .filter_map(|(id, p)| Some((p.character?, *id)))
            .collect()
    }

    /// The team a client plays in: its respawns are the ones it is told of first.
    pub fn set_team(&mut self, client: u8, team: Team) {
        self.watch.set_team(client, team);
    }

    /// Tells the simulation who the players are: missions and events look at all of them.
    fn name_players(&self, sim: &mut Simulation) {
        let mut players: Vec<EntityId> = self.peers.values().filter_map(|p| p.character).collect();
        players.sort_unstable();
        sim.set_client_characters(players);
    }

    /// Takes a new crew into the round: the players' characters in the players' order, then bots.
    fn receive_crew(
        &mut self,
        sim: &mut Simulation,
        players: &[(u8, Player)],
        crew: Vec<Option<Arrival>>,
    ) -> NewCrew {
        let mut crew = crew.into_iter();
        let mut new = NewCrew::default();
        for ((client, _), arrival) in players.iter().zip(crew.by_ref()) {
            if let Some(arrival) = arrival {
                self.hand_over(sim, *client, arrival.id);
                new.players.push((*client, arrival));
            }
        }
        new.bots = crew.flatten().map(|b| b.id).collect();
        self.bots.extend(&new.bots);
        self.name_players(sim);
        new
    }

    /// What the ids of the campaign's save became in this round.
    #[must_use]
    pub fn saved_ids(&self) -> Option<&OrderReader> {
        self.saved_ids.as_ref()
    }

    /// Gives a new character to a client.
    fn hand_over(&mut self, sim: &mut Simulation, client: u8, character: EntityId) {
        sim.set_character_input(character, Some(MovementInput::default()));
        // Clients take everybody of the crew's team into their crew list by themselves; so the server
        // has to have them in its own, or it would tell the clients that they have left.
        sim.add_to_crew(character);
        // It must not come to harm while its player is still loading.
        sim.set_character_enabled(character, false);
        self.watch.set_owner(sim, character, Some(client));
        let now = self.now;
        let peer = self.peers.entry(client).or_default();
        peer.character = Some(character);
        peer.body = sim.net_entity(character);
        peer.inputs.clear();
        (peer.last_input, peer.processed) = (0, 0);
        peer.last_input_at = now;
        peer.keys = None;
        peer.left_at = None;
    }

    /// The character of a client.
    #[must_use]
    pub fn character(&self, client: u8) -> Option<EntityId> {
        self.peers.get(&client)?.character
    }

    /// What the giver of an order says, in the server's language.
    #[must_use]
    pub fn order_line(
        &self,
        sim: &Simulation,
        order: &Order,
        recipient: Option<EntityId>,
        giver: EntityId,
    ) -> String {
        let target = order.target_entity().and_then(|t| sim.net_item(t));
        let target = target.and_then(|t| self.content.prefabs.items.get(t.prefab));
        let texts = &self.content.texts.current;
        let text = |key: &str| texts.get(key).map(abyssal_l10n::unescape);
        let target = target.map_or("", |p| p.name.as_str());
        sim.order_line(order, recipient, giver, target, &text)
    }

    /// What a client without a living character looks at (px), if it has told.
    #[must_use]
    pub fn looks_at(&self, client: u8) -> Option<[f32; 2]> {
        self.peers.get(&client)?.looks_at
    }

    /// Whether a client is in the round.
    #[must_use]
    pub fn has(&self, client: u8) -> bool {
        self.peers.get(&client).is_some_and(|p| p.in_round)
    }

    /// Whether a client is still being told what happened before it came.
    #[must_use]
    pub fn catching_up(&self, client: u8) -> bool {
        self.peers
            .get(&client)
            .is_some_and(|p| p.events.catching_up())
    }

    /// How long the round has run (s).
    #[must_use]
    pub fn duration(&self) -> f64 {
        self.started.map_or(0.0, |s| self.now - s)
    }

    /// How many events are waiting for somebody.
    #[must_use]
    pub fn queued_events(&self) -> usize {
        self.events.len()
    }

    /// A client enters the round. `synced`: it says that it has missed nothing.
    pub fn enter(&mut self, client: u8, spectator: bool, synced: bool, now: f64) {
        let peer = self.peers.entry(client).or_default();
        if peer.in_round {
            return;
        }
        peer.in_round = true;
        peer.spectator = spectator;
        peer.events = EventPeer::default();
        peer.requests.clear();
        if !synced {
            self.events.enter(&mut peer.events, now);
        }
        peer.left_at = None;
    }

    /// A client leaves the round. Its character stays for a while.
    pub fn leave(&mut self, client: u8, now: f64) {
        if let Some(peer) = self.peers.get_mut(&client) {
            peer.in_round = false;
            peer.left_at = Some(now);
            peer.inputs.clear();
        }
    }

    /// A client that has a character of its own already in the round, or goes on as somebody else,
    /// controls this one from now on. `renames`: they may give it another name.
    pub fn put_in_control(
        &mut self,
        sim: &mut Simulation,
        client: u8,
        character: EntityId,
        renames: bool,
    ) {
        let previous = self.character(client).filter(|c| *c != character);
        if let Some(old) = previous {
            sim.set_character_input(old, None);
            self.watch.set_owner(sim, old, None);
        }
        // Whoever had it before has left or is about to.
        for (id, peer) in &mut self.peers {
            if *id != client && peer.character == Some(character) {
                peer.character = None;
            }
        }
        self.peers
            .retain(|_, p| p.in_round || p.character.is_some());
        self.bots.retain(|b| *b != character);
        self.hand_over(sim, client, character);
        self.watch.set_renamable(character, renames);
        if let Some(peer) = self.peers.get_mut(&client) {
            peer.spectator = false;
        }
        self.name_players(sim);
        if self.watch.since(character.0).is_none() {
            // Nobody knows it yet; whose it is comes with it.
            return;
        }
        let previous = previous.map_or(0, |c| c.0);
        let mut key = Key::Control(character.0, Some(client), previous);
        self.watch.bind(&mut key);
        self.events.create(key, self.now, self.duration(), true);
    }

    /// Takes a client's character away; it stays in the round and nobody plays it.
    pub fn take_character(&mut self, sim: &mut Simulation, client: u8) {
        let Some(peer) = self.peers.get_mut(&client) else {
            return;
        };
        let Some(character) = peer.character.take() else {
            return;
        };
        peer.inputs.clear();
        sim.set_character_input(character, None);
        self.watch.set_owner(sim, character, None);
        self.name_players(sim);
        if self.watch.since(character.0).is_some() {
            let mut key = Key::Control(character.0, None, 0);
            self.watch.bind(&mut key);
            self.events.create(key, self.now, self.duration(), true);
        }
    }

    /// The player of this character has used the chance to give it another name.
    pub fn renamed(&mut self, character: EntityId) {
        self.watch.set_renamable(character, false);
    }

    /// Whether a client only watches.
    pub fn set_spectator(&mut self, client: u8, watches: bool) {
        if let Some(peer) = self.peers.get_mut(&client) {
            peer.spectator = watches;
        }
    }

    /// What the state of the respawns says to each client alone.
    pub fn set_choices(&mut self, choices: HashMap<u8, RespawnChoice>) {
        self.watch.set_choices(choices);
    }

    /// Everybody is told the state of the respawns once more.
    pub fn tell_respawns(&mut self) {
        for side in &mut self.sides {
            side.respawn.tell_again();
        }
    }

    /// Takes what a client has received (its `SyncIds`).
    pub fn acknowledge(&mut self, client: u8, received: u16) {
        let finished = self
            .peers
            .get_mut(&client)
            .is_some_and(|p| self.events.acknowledge(&mut p.events, received));
        if finished {
            // The respawn state is no event of the past.
            self.tell_respawns();
            self.watch.caught_up();
        }
    }

    /// The last event of a client that was taken.
    #[must_use]
    pub fn taken(&self, client: u8) -> u16 {
        self.peers.get(&client).map_or(0, |p| p.events.taken())
    }

    /// Reads a segment of a client's update.
    pub fn read_segment(
        &mut self,
        client: u8,
        kind: ClientNetSegment,
        r: &mut BitReader,
        sim: &mut Simulation,
        now: f64,
    ) -> NetResult<()> {
        let Some(peer) = self.peers.get_mut(&client) else {
            return Ok(());
        };
        match kind {
            ClientNetSegment::CharacterInput => {
                let segment = CharacterInputSegment::read(r)?;
                let Some(character) = peer.character else {
                    return Ok(());
                };
                sim.set_character_enabled(character, true);
                peer.take_inputs(&segment, now);
            }
            ClientNetSegment::EntityState => {
                let batch = EntityEventBatch::read(r)?;
                peer.requests.take(&mut peer.events, batch);
            }
            ClientNetSegment::SpectatingPos => {
                let at = SpectatingPos::read(r)?.position;
                peer.looks_at = at.iter().all(|v| v.is_finite()).then_some(at);
            }
            other => {
                return Err(NetError::Malformed(format!("{other:?} is not of a round")));
            }
        }
        Ok(())
    }

    /// Call right before every tick of the simulation: the players' next inputs.
    pub fn before_tick(&mut self, sim: &mut Simulation, now: f64) {
        self.now = now;
        self.started.get_or_insert(now);
        let clients: Vec<u8> = self.peers.keys().copied().collect();
        for client in clients {
            self.next_input(sim, client, now);
            self.serve_requests(sim, client);
        }
    }

    fn next_input(&mut self, sim: &mut Simulation, client: u8, now: f64) {
        let Some(peer) = self.peers.get_mut(&client) else {
            return;
        };
        let Some(character) = peer.character else {
            return;
        };
        let Some(health) = sim.character_health(character) else {
            // It is gone; the player waits for a new one.
            peer.character = None;
            peer.keys = None;
            return;
        };
        if health.dead {
            peer.inputs.clear();
            peer.processed = peer.last_input;
            sim.set_character_input(character, Some(MovementInput::default()));
            return;
        }
        let Some((id, input)) = peer.inputs.pop_front() else {
            // Nothing has come: a hiccup, or the player is gone.
            if now - peer.last_input_at > INPUT_TIMEOUT
                && let Some(keys) = peer.keys.take()
            {
                let still = NetKeys {
                    cursor: keys.cursor,
                    ..NetKeys::default()
                };
                sim.net_set_keys(character, &still);
            }
            sim.set_character_frozen(character, true);
            return;
        };
        sim.set_character_frozen(character, false);
        peer.processed = id;
        let from = sim.character_aim_reference(character);
        let keys = keys_of(&input, from, peer.keys.as_ref());
        sim.net_set_keys(character, &keys);
        // Talking to somebody a scripted event has given something to say.
        if keys.actions.use_key.hit
            && let Some(focus) = keys.focus
            && sim.can_interact_with_character(character, focus)
        {
            sim.event_interact(focus, character);
        }
        peer.keys = Some(keys);
        // Somebody who only stands may catch up at once.
        let idle = input.states & !input_flags::FACING_LEFT == 0;
        let at_rest = sim
            .net_pose(character)
            .is_some_and(|p| p.velocity[0].abs() < 0.005 && p.velocity[1].abs() < 0.2);
        while idle
            && at_rest
            && peer.inputs.len() > 5
            && peer
                .inputs
                .front()
                .is_some_and(|i| i.1.states == input.states)
        {
            if let Some((id, _)) = peer.inputs.pop_front() {
                peer.processed = id;
            }
        }
    }

    fn serve_requests(&mut self, sim: &mut Simulation, client: u8) {
        let Some(peer) = self.peers.get_mut(&client) else {
            return;
        };
        let acts = peer
            .character
            .is_some_and(|c| sim.character_health(c).is_some_and(|h| !h.dead));
        let due = peer.requests.due(acts.then_some(peer.processed));
        let character = peer.character.filter(|_| acts);
        for event in due {
            if let Err(e) = self.serve(sim, character, &event) {
                tracing::debug!("a request of client {client} for {}: {e}", event.entity_id);
            }
        }
    }

    fn serve(
        &mut self,
        sim: &mut Simulation,
        who: Option<EntityId>,
        event: &ClientEvent,
    ) -> NetResult<()> {
        let id = event.entity_id;
        let mut r = BitReader::new(&event.body);
        match self.watch.layouts.get(id) {
            Some(Layout::Item(layout)) => {
                let layout = Arc::clone(layout);
                match r.read_ranged_i32(0, ITEM_EVENT_MAX)? {
                    // A component's state.
                    0 => {
                        let index = layout.read_component(&mut r)?;
                        let Some(kind) = layout.components.get(index) else {
                            return Ok(());
                        };
                        let parts = component_parts(sim, EntityId(id), kind);
                        let parts = i32::try_from(parts).unwrap_or(1);
                        let request = ComponentRequest::read(kind, parts, &mut r)?;
                        apply_component_request(sim, who, EntityId(id), index, &request);
                        self.watch.forget_component(id, index);
                    }
                    // The contents of a container.
                    1 => {
                        let index = layout.read_component(&mut r)?;
                        self.move_items(sim, who, id, index, &mut r)?;
                    }
                    // Treatment with an item.
                    2 => {
                        let target = EntityId(r.read_u16()?);
                        let limb = usize::from(r.read_byte()?);
                        let item = EntityId(id);
                        // Only somebody who is held, or oneself, can be treated.
                        let reachable = who.is_some_and(|w| {
                            let held = sim
                                .character_net_state(w)
                                .and_then(|s| s.selected_character);
                            (w == target || held == Some(target))
                                && sim.can_interact_with(w, item).is_some()
                        });
                        if reachable
                            && let Err(e) = sim.apply_treatment(who, target, item, Some(limb))
                        {
                            tracing::debug!("the treatment with {id} was refused: {e:?}");
                        }
                    }
                    // A property by its name.
                    3 => {
                        let change = PropertyChange::read_wish(&layout, &mut r)?;
                        serve_property(sim, who, EntityId(id), &change, self.link_radios);
                    }
                    other => tracing::debug!("a client's item event {other} for {id}"),
                }
            }
            Some(Layout::Character(_)) => {
                match r.read_ranged_i32(0, CHARACTER_EVENT_MAX)? {
                    0 => self.move_items(sim, who, id, 0, &mut r)?,
                    // A player who is down gives in.
                    2 => {
                        if who == Some(EntityId(id))
                            && sim
                                .character(EntityId(id))
                                .is_some_and(|(c, _)| c.incapacitated)
                        {
                            sim.give_in(EntityId(id));
                        }
                    }
                    // First aid.
                    3 => {
                        let on = r.read_bool()?;
                        if who == Some(EntityId(id)) {
                            sim.set_cpr(EntityId(id), on);
                        }
                    }
                    // The player spends talent points on their own character.
                    11 => {
                        let known = &self.content.crew.talents.talents;
                        let mut wanted = Vec::new();
                        for _ in 0..r.read_u16()? {
                            let number = r.read_u32()?;
                            let talent = known
                                .iter()
                                .find(|t| identifier_hash(&t.identifier) == number);
                            wanted.extend(talent.map(|t| t.identifier.clone()));
                        }
                        if who == Some(EntityId(id)) {
                            sim.net_choose_talents(EntityId(id), &wanted);
                        }
                    }
                    // Or takes them back.
                    18 => {
                        if who == Some(EntityId(id)) {
                            sim.reset_talents(EntityId(id));
                        }
                    }
                    other => tracing::debug!("a client's character event {other} for {id}"),
                }
            }
            Some(&Layout::Hull(count)) => self.stain(sim, who, id, count, &mut r)?,
            _ => tracing::debug!("a client's event for {id}, which takes none"),
        }
        Ok(())
    }

    /// A player has painted or cleaned a room's wall.
    fn stain(
        &mut self,
        sim: &mut Simulation,
        who: Option<EntityId>,
        id: u16,
        count: usize,
        r: &mut BitReader,
    ) -> NetResult<()> {
        let hull = EntityId(id);
        // The body of a decal is another one than the server's.
        let start = r.bit_position();
        let decal = r.read_ranged_i32(0, HullEvent::LAST_KIND)? == 1;
        if decal {
            let index = usize::from(r.read_byte()?);
            let alpha = r.read_ranged_f32(0.0, 1.0, 8)?;
            if let Some(who) = who {
                sim.net_fade_decal(who, hull, index, alpha);
            }
            return Ok(());
        }
        r.set_bit_position(start);
        let HullEvent::Sections { sector, paint } = HullEvent::read(count, r)? else {
            tracing::debug!("a client's event for the room {id}");
            return Ok(());
        };
        let Some(who) = who else {
            return Ok(());
        };
        let (first, paint) = paint_of(sector, &paint);
        // What did not change is no wish.
        let now = sim.net_paint(hull, first, paint.len());
        let mut any = false;
        for (i, (wish, now)) in paint.iter().zip(now).enumerate() {
            let same = wish.color == now.color && (wish.strength - now.strength).abs() < PAINT_STEP;
            if !same {
                sim.net_spray(who, hull, first + i, *wish);
                any = true;
            }
        }
        if any {
            // Also to the painter, who may have been refused.
            let sector = usize::try_from(sector).unwrap_or(0);
            let duration = self.duration();
            let key = Key::Paint(id, sector);
            self.events.create(key, self.now, duration, true);
        }
        Ok(())
    }

    fn move_items(
        &mut self,
        sim: &mut Simulation,
        who: Option<EntityId>,
        owner: u16,
        component: usize,
        r: &mut BitReader,
    ) -> NetResult<()> {
        let wanted = InventorySlots::read(r)?;
        let slots: Vec<Vec<EntityId>> = wanted
            .slots
            .iter()
            .map(|s| s.0.iter().copied().map(EntityId).collect())
            .collect();
        self.watch.forget_slots(owner, component);
        let inventory = sim.net_inventory(EntityId(owner), component);
        let (Some(who), Some(inventory)) = (who, inventory) else {
            return Ok(());
        };
        let from = sim.net_request_slots(who, inventory, usize::from(wanted.start), &slots);
        for other in from {
            if let Some((owner, component)) = sim.net_inventory_owner(other) {
                self.watch.forget_slots(owner.0, component);
            }
        }
        Ok(())
    }

    /// Whether it is time for [`Self::update`] and [`Self::tell`]. Ask at least as often as updates
    /// are sent.
    pub fn is_due(&mut self, now: f64) -> bool {
        self.now = now;
        let due = now >= self.next_watch;
        if due {
            self.next_watch = now + WATCH_INTERVAL;
        }
        due
    }

    /// Lets abandoned characters die. Returns who is to come back now: call [`Self::dispatch`] for
    /// them before [`Self::tell`], because a new character may take the number of the old one, and
    /// the clients have to hear of both at once.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        now: f64,
        players: &[(u8, Player)],
    ) -> Vec<Relief> {
        for peer in self.peers.values_mut() {
            if { peer.character }.is_some_and(|c| sim.net_entity(c) != peer.body) {
                peer.character = None;
            }
        }
        self.abandoned(sim, now);
        self.respawn(sim, now, players)
    }

    /// Looks for changes to tell the clients.
    pub fn tell(&mut self, sim: &mut Simulation, now: f64) {
        self.pace_items(sim, now);
        let mut news = Vec::new();
        self.watch.news(sim, now, &mut news);
        let (duration, anybody) = (self.duration(), self.peers.values().any(|p| p.in_round));
        for key in news {
            self.events.create(key, now, duration, anybody);
        }
    }

    /// Characters whose players are gone.
    fn abandoned(&mut self, sim: &mut Simulation, now: f64) {
        for peer in self.peers.values_mut() {
            let (Some(left), Some(character)) = (peer.left_at, peer.character) else {
                continue;
            };
            let Some(health) = sim.character_health(character) else {
                peer.character = None;
                continue;
            };
            if health.dead {
                continue;
            }
            sim.set_character_stun(character, 1.0, false);
            if now - left > self.kill_disconnected {
                sim.net_kill(
                    character,
                    abyssal_sim::sim::characters::health::CauseOfDeath {
                        kind: abyssal_sim::sim::characters::health::CauseOfDeathType::Disconnected,
                        affliction: None,
                        killer: None,
                    },
                );
            }
        }
        self.peers
            .retain(|_, p| p.in_round || p.character.is_some());
    }

    /// How often each loose item is worth a position.
    fn pace_items(&mut self, sim: &Simulation, now: f64) {
        let scene = sim.physics();
        let mut here = std::collections::HashSet::new();
        for id in scene.dynamic_items() {
            let Some(body) = scene.body(id).and_then(|h| scene.solver().body(h)) else {
                continue;
            };
            if !body.is_enabled() {
                continue;
            }
            let v = body.linear_velocity();
            let speed = v.x.hypot(v.y);
            let most = match speed {
                s if s > 10.0 => 0.1,
                s if s > 1.0 => 0.25,
                s if s > 0.05 => 1.0,
                _ => 30.0,
            };
            here.insert(id.0);
            let pace = self.paces.entry(id.0).or_insert(ItemPace {
                interval: 0.0,
                at: now,
            });
            pace.interval = (pace.interval + now - pace.at).min(most);
            pace.at = now;
        }
        self.paces.retain(|id, _| here.contains(id));
    }

    /// Clients that cannot catch up any more.
    pub fn check_clients(&mut self, owner: Option<u8>, now: f64) -> Vec<(u8, DisconnectReason)> {
        let duration = self.duration();
        let peers = self
            .peers
            .iter()
            .filter(|(_, p)| p.in_round)
            .map(|(id, p)| (*id, owner == Some(*id), &p.events));
        self.events.check(peers, now, duration)
    }

    /// Writes positions into an update until it is full.
    pub fn write_positions(
        &mut self,
        client: u8,
        w: &mut BitWriter,
        table: &mut SegmentTableWriter<ServerNetSegment>,
        sim: &Simulation,
        now: f64,
    ) {
        let Some(peer) = self.peers.get(&client) else {
            return;
        };
        if peer.events.catching_up() {
            return;
        }
        let eye = peer
            .looks_at
            .filter(|_| !peer.character.is_some_and(|c| sim.character_alive(c)))
            .or_else(|| sim.npc_position(peer.character?));
        let Some(eye) = eye else {
            return;
        };
        let mut wanted: Vec<u16> = Vec::new();
        let distance = |at: [f32; 2]| (at[0] - eye[0]).hypot(at[1] - eye[1]);
        let due =
            |id: u16, interval: f64| peer.sent.get(&id).is_none_or(|&at| now - at >= interval);
        for id in sim.character_ids() {
            let Some((c, _)) = sim.character(id) else {
                continue;
            };
            if !c.enabled {
                continue;
            }
            let Some(d) = sim.npc_position(id).map(distance) else {
                continue;
            };
            if d > CHARACTER_LIMIT {
                continue;
            }
            let [near, far] = CHARACTER_RANGE;
            let mut interval = f64::from(((d - near) / (far - near)).clamp(0.0, 1.0));
            if !c.alive {
                interval = (interval * 2.0).max(0.1);
            }
            if due(id.0, interval) {
                wanted.push(id.0);
            }
        }
        let scene = sim.physics();
        for (index, id) in scene.submarine_ids().enumerate() {
            // A docked group moves as one: the one with the smallest id speaks for it.
            let smaller = |other: usize| scene.submarine_ids().nth(other).is_some_and(|o| o < id);
            if sim.docked_to(index).into_iter().any(smaller) {
                continue;
            }
            let moves = scene
                .submarine_body_by_id(id)
                .and_then(|h| scene.solver().body(h))
                .is_some_and(|b| b.body_type() == abyssal_physics::BodyType::Dynamic);
            if moves {
                wanted.push(id.0);
            }
        }
        for (&id, pace) in &self.paces {
            let Some(d) = sim.item_world_position(EntityId(id)).map(distance) else {
                continue;
            };
            let interval = match d {
                d if d > 20_000.0 => continue,
                d if d > 10_000.0 => pace.interval * 10.0,
                d if d > 1000.0 => pace.interval * 2.0,
                _ => pace.interval,
            };
            if due(id, interval) {
                wanted.push(id);
            }
        }
        let Some(peer) = self.peers.get_mut(&client) else {
            return;
        };
        for id in wanted {
            if !peer.pending.contains(&id) {
                peer.pending.push_back(id);
            }
        }
        // What has only just appeared the client may not have been told of yet.
        let behind = self.events.seconds_behind(&peer.events, now);
        while let Some(&id) = peer.pending.front() {
            if behind > 0.0
                && self
                    .watch
                    .since(id)
                    .is_some_and(|at| at > now - behind - 1e-6)
            {
                peer.pending.pop_front();
                continue;
            }
            let own = peer.character == Some(EntityId(id));
            let ack = own.then_some(peer.processed);
            let Some(body) = position_body(sim, &self.watch, &mut self.told_health, id, ack, now)
            else {
                peer.pending.pop_front();
                continue;
            };
            if w.len_bytes() + body.len() + 3 > POSITION_BYTES {
                break;
            }
            table.start_new_segment(w, ServerNetSegment::EntityPosition);
            w.write_pad_bits();
            w.write_var_u32(u32::try_from(body.len()).unwrap_or(0));
            w.write_bytes(&body);
            w.write_pad_bits();
            peer.sent.insert(id, now);
            peer.pending.pop_front();
        }
    }

    /// The packets of events for a client now, each as a segment to write.
    pub fn event_packets(
        &mut self,
        client: u8,
        sim: &Simulation,
        now: f64,
        header_bytes: usize,
    ) -> Vec<EventSegment> {
        let Some(peer) = self.peers.get_mut(&client).filter(|p| p.in_round) else {
            return Vec::new();
        };
        let (watch, events) = (&self.watch, &mut self.events);
        let newest = events.last_id();
        let to = (client, peer.events.catching_up());
        let mut body = |key: &Key| -> Option<EntityEvent> { watch.body(sim, key, to, newest) };
        (0..EVENT_PACKETS)
            .map_while(|_| events.next_packet(&mut peer.events, now, header_bytes, &mut body))
            .collect()
    }

    /// Whether the whole crew is dead or down, and whether somebody is only down.
    #[must_use]
    pub fn crew_down(&self, sim: &Simulation) -> (bool, bool) {
        let mut somebody_down = false;
        let mut all = true;
        for peer in self.peers.values().filter(|p| p.in_round && !p.spectator) {
            let Some(character) = peer.character else {
                continue;
            };
            let dead = sim.character_health(character).is_none_or(|h| h.dead);
            let down = sim
                .character(character)
                .is_none_or(|(c, _)| c.incapacitated);
            all &= dead || down;
            somebody_down |= !dead && down;
        }
        (all, somebody_down)
    }

    /// Whether the crew has come to the end of the level: the submarine is docked there, or more of
    /// the players are in the outpost than not; without an outpost the submarine has to get close.
    #[must_use]
    pub fn at_destination(&self, sim: &Simulation) -> bool {
        let Some(outpost) = self.destination.outpost else {
            let position = sim.physics().submarine_world_position(self.main_sub);
            return match (self.destination.exit, position) {
                (Some(exit), Some(at)) => (exit[0] - at[0]).hypot(exit[1] - at[1]) < EXIT_DISTANCE,
                _ => false,
            };
        };
        if sim.docked_to(self.main_sub).contains(&outpost) {
            return true;
        }
        let (mut inside, mut outside) = (0, 0);
        for peer in self.peers.values() {
            let Some((c, body)) = peer.character.and_then(|c| sim.character(c)) else {
                continue;
            };
            if c.alive && !c.incapacitated {
                if body.sub == Some(outpost) {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
        inside > outside
    }

    /// Whether the round goes on although the whole crew is down.
    #[must_use]
    pub fn goes_on_without_crew(&self) -> bool {
        self.sides.iter().any(|s| s.respawn.keeps_round())
    }
}

/// The wire numbers of the last event types (`net-entity-events.md` §4, §5).
const ITEM_EVENT_MAX: i32 = crate::item_events::LAST_EVENT_TYPE;
const CHARACTER_EVENT_MAX: i32 = crate::character_events::LAST_EVENT_TYPE;

impl Peer {
    fn take_inputs(&mut self, segment: &CharacterInputSegment, now: f64) {
        let newest = segment.last_network_update_id;
        // The segment has the newest first.
        for (i, input) in segment.inputs.iter().take(MAX_INPUTS).enumerate().rev() {
            let id = newest.wrapping_sub(u16::try_from(i).unwrap_or(0));
            if is_newer(id, self.last_input) {
                self.inputs.push_back((id, *input));
                self.last_input_at = now;
            }
        }
        let gap = newest.wrapping_sub(self.last_input);
        if is_newer(newest, self.last_input) {
            self.last_input = newest;
        } else if gap.min(self.last_input.wrapping_sub(newest)) > 500 {
            // The numbers have nothing to do with each other: begin anew.
            self.last_input = newest;
            self.processed = newest;
            self.inputs.clear();
        }
        if self.inputs.len() > MAX_INPUTS {
            let surplus = self.inputs.len() - MAX_INPUTS / 2;
            self.inputs.drain(..surplus);
        }
    }
}

/// The keys an input stands for.
fn keys_of(
    input: &ClientCharacterInput,
    aim_from: Option<[f32; 2]>,
    before: Option<&NetKeys>,
) -> NetKeys {
    use input_flags as f;
    let on = |flag: u16| input.states & flag != 0;
    let key = |flag: u16, was: bool| KeyState {
        held: on(flag),
        hit: on(flag) && !was,
    };
    let hit = |flag: u16| KeyState {
        held: on(flag),
        hit: on(flag),
    };
    let was = before.map(|k| k.actions).unwrap_or_default();
    NetKeys {
        movement: MovementInput {
            left: on(f::LEFT),
            right: on(f::RIGHT),
            up: on(f::UP),
            down: on(f::DOWN),
            run: on(f::RUN),
            crouch: on(f::CROUCH),
            ragdoll: on(f::RAGDOLL),
        },
        actions: InteractionInput {
            select: hit(f::SELECT),
            deselect: hit(f::DESELECT),
            health: hit(f::HEALTH),
            grab: hit(f::GRAB),
            use_key: key(f::USE, was.use_key.held),
            aim: key(f::AIM, was.aim.held),
            shoot: key(f::SHOOT, was.shoot.held),
            attack: key(f::ATTACK, was.attack.held),
            ..InteractionInput::default()
        },
        cursor: aim_from.map(|from| cursor_from_wire(input.aim, from)),
        focus: input.interact.filter(|&i| i != 0).map(EntityId),
    }
}

/// The body of a position update of one entity, header included; `None` if it has no position.
fn position_body(
    sim: &Simulation,
    watch: &Watch,
    told_health: &mut HashMap<u16, (Option<StatusState>, f64)>,
    id: u16,
    ack: Option<u16>,
    now: f64,
) -> Option<Vec<u8>> {
    let entity = EntityId(id);
    if let Some(Layout::Character(layout)) = watch.layouts.get(id) {
        let mut body = compose_character_position(sim, id, ack)?;
        let status = status_state(sim, id);
        let told = told_health.entry(id).or_insert((None, f64::NEG_INFINITY));
        let since = now - told.1;
        let due = since >= STATUS_INTERVALS[1]
            || since >= STATUS_INTERVALS[0] && told.0 != status
            // Everybody gets it who is told within the same update.
            || since < 1e-6;
        body.has_status = due && status.is_some();
        let mut w = BitWriter::new();
        w.write_bytes(&to_bytes(&EntityPositionHeader {
            is_item: false,
            prefab_uint_id: 0,
            entity_id: id,
        }));
        body.write(&mut w);
        if let Some(status) = status.filter(|_| due) {
            if let Err(e) = status.write(layout.limb_healths, &mut w) {
                tracing::debug!("the health of {id}: {e}");
            }
            // The mood of a creature is not told.
            w.write_bool(false);
            *told = (Some(status), now);
        }
        return Some(w.finish());
    }
    let scene = sim.physics();
    let is_item = matches!(watch.layouts.get(id), Some(Layout::Item(_)));
    let handle = scene
        .body(entity)
        .or_else(|| scene.submarine_body_by_id(entity))?;
    let body = scene.solver().body(handle)?;
    let mut w = BitWriter::new();
    w.write_bytes(&to_bytes(&EntityPositionHeader {
        is_item,
        prefab_uint_id: if is_item {
            watch.prefab_id(sim, id)?
        } else {
            0
        },
        entity_id: id,
    }));
    write_body_position(body, &mut w);
    Some(w.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(states: u16) -> ClientCharacterInput {
        ClientCharacterInput {
            states,
            aim: 0,
            interact: None,
        }
    }

    fn segment(newest: u16, states: &[u16]) -> CharacterInputSegment {
        CharacterInputSegment {
            last_network_update_id: newest,
            inputs: states.iter().map(|&s| input(s)).collect(),
        }
    }

    #[test]
    fn repeated_inputs_are_taken_once_and_in_order() {
        let mut peer = Peer::default();
        peer.take_inputs(&segment(3, &[3, 2, 1]), 0.0);
        peer.take_inputs(&segment(5, &[5, 4, 3, 2]), 0.1);
        peer.take_inputs(&segment(4, &[4, 3]), 0.2);
        let got: Vec<(u16, u16)> = peer.inputs.iter().map(|(i, s)| (*i, s.states)).collect();
        assert_eq!(got, [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5)]);
        assert_eq!(peer.last_input, 5);
        // Too many: the oldest are dropped.
        let many = [1u16; 60];
        peer.take_inputs(&segment(65, &many), 0.3);
        assert_eq!(peer.inputs.len(), 30);
        assert_eq!(peer.inputs.back().map(|i| i.0), Some(65));
    }

    #[test]
    fn a_held_key_is_hit_once() {
        let first = keys_of(&input(input_flags::USE | input_flags::LEFT), None, None);
        assert!(first.actions.use_key.hit && first.movement.left);
        let second = keys_of(&input(input_flags::USE), None, Some(&first));
        assert!(!second.actions.use_key.hit && second.actions.use_key.held);
        assert!(!second.movement.left);
    }
}
