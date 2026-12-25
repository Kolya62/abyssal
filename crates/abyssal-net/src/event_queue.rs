// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The reliable streams of entity events: numbering, acknowledging, resending and catching up a
//! client that joins a running round.
//!
//! Rules: `docs/specs/net-replication.md` ("The event queues").
//!
//! Packets with events are sent unreliably; each side repeats everything after the last number the
//! other side has acknowledged. An event is stored as a *key* that says what changed, not how: the
//! body is written when it is sent, so a repeated or late event carries the newest state, and a
//! change that is already waiting is not queued twice.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

use crate::headers::DisconnectReason;
use crate::ids::{is_newer, is_valid_ack};
use crate::replication::{
    EntityEvent, EntityEventBatch, EntityEventInitialSegment, NULL_ENTITY_ID,
};

/// The most bytes one packet of events holds, everything included.
const MAX_BATCH_BYTES: usize = 1024;
/// A client sends an unacknowledged event again after this many seconds.
const CLIENT_RESEND: f64 = 0.2;
/// A server waits at most this long before it repeats an event.
const MAX_SERVER_RESEND: f64 = 0.5;
/// How many events of clients wait for their characters at most; past it the oldest half goes.
const MAX_BUFFERED: usize = 512;

/// The times the server's event queue works with, from the server settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventTimes {
    /// Seconds between the server's updates.
    pub update_interval: f64,
    /// A client must have caught up with a running round after this many seconds, at least.
    pub mid_round_sync: f64,
    /// At the start of a round nothing is forgotten and nobody is kicked for this long.
    pub round_start: f64,
    /// How long an event everybody has is kept.
    pub removal: f64,
    /// A client is kicked if it waits for an event this much older than what others have.
    pub old_received: f64,
    /// A client is kicked if it waits for an event of this age.
    pub old: f64,
}

impl Default for EventTimes {
    fn default() -> Self {
        Self {
            update_interval: 1.0 / 20.0,
            mid_round_sync: 30.0,
            round_start: 120.0,
            removal: 15.0,
            old_received: 20.0,
            old: 40.0,
        }
    }
}

#[derive(Debug, Clone)]
struct Queued<K> {
    id: u16,
    key: K,
    created: f64,
    sent: bool,
}

/// What the server knows about one client's place in the two event streams.
#[derive(Debug, Clone, Default)]
pub struct EventPeer {
    /// The last event the client has acknowledged.
    received: u16,
    /// The last event of the client's own stream the server has taken.
    taken: u16,
    last_sent: HashMap<u16, f64>,
    catch_up: Option<CatchUp>,
}

#[derive(Debug, Clone, Copy)]
struct CatchUp {
    count: u16,
    first_new: u16,
    deadline: f64,
}

impl EventPeer {
    /// The last event of the client's own stream the server has taken (sent back in `SyncIds`).
    #[must_use]
    pub fn taken(&self) -> u16 {
        self.taken
    }

    /// The last event the client has acknowledged.
    #[must_use]
    pub fn received(&self) -> u16 {
        self.received
    }

    /// Whether the client is still being told what happened before it joined.
    #[must_use]
    pub fn catching_up(&self) -> bool {
        self.catch_up.is_some()
    }
}

/// A segment of events to send to a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventSegment {
    /// New events.
    New(EntityEventBatch),
    /// What happened before the client joined.
    Initial(EntityEventInitialSegment),
}

/// The server's queue.
#[derive(Debug, Clone)]
pub struct ServerEvents<K> {
    times: EventTimes,
    events: VecDeque<Queued<K>>,
    /// Every different thing that has happened this round, for clients that join later.
    unique: Vec<Queued<K>>,
    known: HashSet<K>,
    last_id: u16,
    /// The newest event that every client in the round has.
    everybody_has: u16,
}

impl<K: Clone + Eq + Hash> ServerEvents<K> {
    /// An empty queue.
    #[must_use]
    pub fn new(times: EventTimes) -> Self {
        Self {
            times,
            events: VecDeque::new(),
            unique: Vec::new(),
            known: HashSet::new(),
            last_id: 0,
            everybody_has: 0,
        }
    }

    /// Queues an event unless the same one is still waiting to be sent for the first time.
    ///
    /// `round_time` is how long the round has run, `anybody` whether a client is in the round.
    pub fn create(&mut self, key: K, now: f64, round_time: f64, anybody: bool) {
        if round_time > self.times.round_start {
            let oldest = now - self.times.removal;
            let everybody = self.everybody_has;
            self.events
                .retain(|e| e.created >= oldest || (anybody && !is_newer(everybody, e.id)));
        }
        if self.events.iter().rev().any(|e| !e.sent && e.key == key) {
            return;
        }
        self.last_id = self.last_id.wrapping_add(1);
        self.events.push_back(Queued {
            id: self.last_id,
            key: key.clone(),
            created: now,
            sent: false,
        });
        if self.known.insert(key.clone()) {
            self.unique.push(Queued {
                id: u16::try_from(self.unique.len() + 1).unwrap_or(u16::MAX),
                key,
                created: now,
                sent: false,
            });
        }
    }

    /// Prepares a client that enters the round: if it has missed something, it is told first about
    /// everything that has happened.
    pub fn enter(&self, peer: &mut EventPeer, now: f64) {
        let complete = match (self.events.front(), self.unique.first()) {
            (_, None) => true,
            (Some(e), Some(u)) => e.id == u.id,
            (None, Some(_)) => false,
        };
        peer.catch_up = (!complete).then(|| {
            let count = self.unique.len();
            let needed = (count / 10) as f64 * self.times.update_interval;
            CatchUp {
                count: u16::try_from(count).unwrap_or(u16::MAX),
                first_new: self.last_id.wrapping_add(1),
                deadline: now + needed.max(self.times.mid_round_sync),
            }
        });
    }

    /// Takes the acknowledgement of a client's `SyncIds`. Returns true if the client has just
    /// finished catching up.
    pub fn acknowledge(&self, peer: &mut EventPeer, received: u16) -> bool {
        let mut received = received;
        let mut finished = false;
        let mut latest = self.events.back().map_or(0, |e| e.id);
        if let Some(c) = peer.catch_up {
            if received >= c.count {
                peer.catch_up = None;
                peer.last_sent.clear();
                received = c.first_new.wrapping_sub(1);
                peer.received = received;
                finished = true;
            } else {
                latest = c.count - 1;
            }
        }
        if is_valid_ack(received, peer.received, latest) {
            if let Some(c) = &mut peer.catch_up {
                // Somebody who keeps receiving gets more time.
                c.deadline += f64::from(received.wrapping_sub(peer.received)) * 0.01;
            }
            peer.received = received;
            peer.last_sent.retain(|&id, _| is_newer(id, received));
        }
        finished
    }

    /// The next packet of events for a client, or `None` if there is nothing (new) to tell.
    ///
    /// `body` writes an event's body for this client now, with the entity it is about; `None` means
    /// the entity is gone, and an empty event takes its number.
    pub fn next_packet(
        &mut self,
        peer: &mut EventPeer,
        now: f64,
        header_bytes: usize,
        body: &mut dyn FnMut(&K) -> Option<EntityEvent>,
    ) -> Option<EventSegment> {
        let catch_up = peer.catch_up;
        let (list, end): (&mut [Queued<K>], usize) = match catch_up {
            Some(c) => {
                let end = usize::from(c.count).min(self.unique.len());
                (&mut self.unique, end)
            }
            None => {
                let end = self.events.len();
                (self.events.make_contiguous(), end)
            }
        };
        let first_missing = list[..end]
            .iter()
            .rposition(|e| !is_newer(e.id, peer.received))
            .map_or(0, |i| i + 1);
        let wait = (self.times.update_interval * 2.0).clamp(0.01, MAX_SERVER_RESEND);
        let start = (first_missing..end).find(|&i| {
            peer.last_sent
                .get(&list[i].id)
                .is_none_or(|&at| at <= now - wait)
        })?;
        let batch = pack(
            list[start..end].iter_mut().map(|e| {
                e.sent = true;
                (e.id, body(&e.key))
            }),
            header_bytes,
        )?;
        for i in 0..batch.events.len() {
            peer.last_sent.insert(batch.event_id(i), now);
        }
        // `pack` may have looked at one event more than fits; it goes out with the next packet.
        if let Some(e) = list.get_mut(start + batch.events.len()) {
            e.sent = peer.last_sent.contains_key(&e.id);
        }
        Some(match catch_up {
            Some(c) => EventSegment::Initial(EntityEventInitialSegment {
                unreceived_count: c.count,
                first_new_id: c.first_new,
                batch,
            }),
            None => EventSegment::New(batch),
        })
    }

    /// How old the oldest event is that a client has not acknowledged (0 if it has all).
    #[must_use]
    pub fn seconds_behind(&self, peer: &EventPeer, now: f64) -> f64 {
        self.events
            .iter()
            .find(|e| is_newer(e.id, peer.received))
            .map_or(0.0, |e| now - e.created)
    }

    /// Notes what everybody has and finds the clients that can no longer catch up. `peers` are the
    /// clients in the round; the owner of the server is never kicked.
    pub fn check<'a, C: Copy>(
        &mut self,
        peers: impl Iterator<Item = (C, bool, &'a EventPeer)>,
        now: f64,
        round_time: f64,
    ) -> Vec<(C, DisconnectReason)> {
        let peers: Vec<_> = peers.collect();
        let mut kicked: Vec<(C, DisconnectReason)> = peers
            .iter()
            .filter(|(_, owner, p)| !owner && p.catch_up.is_some_and(|c| now > c.deadline))
            .map(|(c, ..)| (*c, DisconnectReason::SyncTimeout))
            .collect();
        let ready: Vec<_> = peers.iter().filter(|p| !p.2.catching_up()).collect();
        let Some(first) = ready.first() else {
            return kicked;
        };
        let (mut least, mut most) = (first.2.received, first.2.received);
        for (_, _, p) in &ready {
            if is_newer(least, p.received) {
                least = p.received;
            }
            if is_newer(p.received, most) {
                most = p.received;
            }
        }
        for c in peers.iter().filter_map(|p| p.2.catch_up) {
            if is_newer(least, c.first_new) {
                least = c.first_new.wrapping_sub(1);
            }
        }
        self.everybody_has = least;
        let next = least.wrapping_add(1);
        let newest = self
            .events
            .iter()
            .find(|e| e.id == most)
            .map_or(now, |e| e.created);
        if round_time > self.times.round_start
            && let Some(e) = self.events.iter().find(|e| e.id == next)
            && (newest - e.created > self.times.old_received || now - e.created > self.times.old)
        {
            for (c, owner, p) in ready.iter().copied() {
                if !owner && is_newer(next, p.received) {
                    kicked.push((*c, DisconnectReason::ExcessiveDesyncOldEvent));
                }
            }
        }
        if let Some(front) = self.events.front() {
            for (c, owner, p) in ready.iter().copied() {
                if !owner && is_newer(front.id, p.received.wrapping_add(1)) {
                    kicked.push((*c, DisconnectReason::ExcessiveDesyncRemovedEvent));
                }
            }
        }
        kicked
    }

    /// The number of the newest event.
    #[must_use]
    pub fn last_id(&self) -> u16 {
        self.last_id
    }

    /// How many events are queued.
    #[must_use]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Whether nothing is queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

/// Puts events into one batch until it is full. The numbers must be consecutive.
fn pack(
    events: impl Iterator<Item = (u16, Option<EntityEvent>)>,
    header_bytes: usize,
) -> Option<EntityEventBatch> {
    let mut first_event_id = None;
    let mut packed = Vec::new();
    let mut size = header_bytes;
    for (id, event) in events {
        let event = event.unwrap_or(EntityEvent {
            entity_id: NULL_ENTITY_ID,
            type_hash: 0,
            body: Vec::new(),
        });
        let first = *first_event_id.get_or_insert(id);
        size += 6 + event.body.len() + if event.body.len() > 127 { 2 } else { 1 };
        if first != id && size > MAX_BATCH_BYTES || packed.len() == usize::from(u8::MAX) {
            break;
        }
        packed.push(event);
    }
    first_event_id.map(|first_event_id| EntityEventBatch {
        first_event_id,
        events: packed,
    })
}

/// An event of a client that the server has taken but not carried out yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientEvent {
    /// The entity it is about.
    pub entity_id: u16,
    /// The content package's hash (0 = the game's own).
    pub type_hash: u32,
    /// The number of the client's input it belongs to: the server carries it out only once it has
    /// processed that input.
    pub input_id: u16,
    /// The body.
    pub body: Vec<u8>,
}

/// Events of one client, waiting for its character's inputs.
#[derive(Debug, Clone, Default)]
pub struct ClientEventBuffer {
    waiting: VecDeque<ClientEvent>,
}

impl ClientEventBuffer {
    /// Takes the new events of a client's packet and moves its acknowledged number on. An event
    /// with a body too short for its input number is dropped.
    pub fn take(&mut self, peer: &mut EventPeer, batch: EntityEventBatch) {
        let first = batch.first_event_id;
        for (i, event) in batch.events.into_iter().enumerate() {
            let id = first.wrapping_add(i as u16);
            if id != peer.taken.wrapping_add(1) {
                continue;
            }
            peer.taken = id;
            if event.entity_id == NULL_ENTITY_ID {
                continue;
            }
            let [low, high, body @ ..] = event.body.as_slice() else {
                tracing::debug!("a client's event for {} is too short", event.entity_id);
                continue;
            };
            if self.waiting.len() > MAX_BUFFERED {
                self.waiting.drain(..MAX_BUFFERED / 2);
            }
            self.waiting.push_back(ClientEvent {
                entity_id: event.entity_id,
                type_hash: event.type_hash,
                input_id: u16::from_le_bytes([*low, *high]),
                body: body.to_vec(),
            });
        }
    }

    /// The events whose turn has come: `processed` is the last input the server has carried out;
    /// `None` if the character cannot act, which waits for nothing.
    pub fn due(&mut self, processed: Option<u16>) -> Vec<ClientEvent> {
        let (due, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|e| processed.is_none_or(|p| !is_newer(e.input_id, p)));
        self.waiting = waiting;
        let due: VecDeque<ClientEvent> = due;
        due.into()
    }

    /// Drops everything.
    pub fn clear(&mut self) {
        self.waiting.clear();
    }
}

/// The client's queue: what it asks the server for, and its place in the server's stream.
#[derive(Debug, Clone)]
pub struct ClientEvents<K> {
    events: VecDeque<Queued<(K, u16)>>,
    last_id: u16,
    last_sent: HashMap<u16, f64>,
    received: u16,
    first_new: Option<u16>,
    synced: bool,
}

impl<K> Default for ClientEvents<K> {
    fn default() -> Self {
        Self {
            events: VecDeque::new(),
            last_id: 0,
            last_sent: HashMap::new(),
            received: 0,
            first_new: None,
            synced: false,
        }
    }
}

impl<K: Clone + Eq> ClientEvents<K> {
    /// Queues an event; `input_id` is the number of the newest input of the own character.
    pub fn create(&mut self, key: K, input_id: u16, now: f64) {
        if self.events.iter().any(|e| !e.sent && e.key.0 == key) {
            return;
        }
        self.last_id = self.last_id.wrapping_add(1);
        self.events.push_back(Queued {
            id: self.last_id,
            key: (key, input_id),
            created: now,
            sent: false,
        });
    }

    /// The events to send now. `taken` is the last of them the server has taken; `body` as in
    /// [`ServerEvents::next_packet`], without the input number.
    pub fn next_packet(
        &mut self,
        taken: u16,
        now: f64,
        header_bytes: usize,
        body: &mut dyn FnMut(&K) -> Option<EntityEvent>,
    ) -> Option<EntityEventBatch> {
        while self.events.front().is_some_and(|e| !is_newer(e.id, taken)) {
            if let Some(e) = self.events.pop_front() {
                self.last_sent.remove(&e.id);
            }
        }
        let start = self.events.iter().position(|e| {
            self.last_sent
                .get(&e.id)
                .is_none_or(|&at| at <= now - CLIENT_RESEND)
        })?;
        let batch = pack(
            self.events.iter_mut().skip(start).map(|e| {
                let event = body(&e.key.0).map(|mut event| {
                    let mut bytes = e.key.1.to_le_bytes().to_vec();
                    bytes.append(&mut event.body);
                    event.body = bytes;
                    event
                });
                (e.id, event)
            }),
            header_bytes,
        )?;
        for i in 0..batch.events.len() {
            self.last_sent.insert(batch.event_id(i), now);
            if let Some(e) = self.events.get_mut(start + i) {
                e.sent = true;
            }
        }
        Some(batch)
    }

    /// Takes a packet of the server's events and returns those to carry out now, in order.
    pub fn take(&mut self, segment: EventSegment) -> Vec<EntityEvent> {
        let batch = match segment {
            EventSegment::Initial(s) => {
                self.first_new = Some(s.first_new_id);
                s.batch
            }
            EventSegment::New(batch) => {
                self.synced = true;
                if let Some(first) = self.first_new.take() {
                    self.received = first.wrapping_sub(1);
                }
                batch
            }
        };
        let first = batch.first_event_id;
        let mut due = Vec::new();
        for (i, event) in batch.events.into_iter().enumerate() {
            let id = first.wrapping_add(i as u16);
            if id != self.received.wrapping_add(1) {
                continue;
            }
            self.received = id;
            if event.entity_id != NULL_ENTITY_ID {
                due.push(event);
            }
        }
        due
    }

    /// The last event of the server's stream this client has (sent in `SyncIds`).
    #[must_use]
    pub fn received(&self) -> u16 {
        self.received
    }

    /// Whether the client has caught up with the round (it has had a packet of new events).
    #[must_use]
    pub fn synced(&self) -> bool {
        self.synced
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(entity: u16) -> Option<EntityEvent> {
        Some(EntityEvent {
            entity_id: entity,
            type_hash: 0,
            body: vec![entity as u8; 3],
        })
    }

    fn server() -> ServerEvents<u16> {
        ServerEvents::new(EventTimes::default())
    }

    fn new_batch(s: Option<EventSegment>) -> EntityEventBatch {
        match s {
            Some(EventSegment::New(b)) => b,
            other => panic!("expected new events, got {other:?}"),
        }
    }

    #[test]
    fn events_are_repeated_until_the_client_has_them() {
        let mut s = server();
        let mut peer = EventPeer::default();
        let mut client = ClientEvents::<u16>::default();
        for entity in [5, 6, 5] {
            s.create(entity, 0.0, 1.0, true);
        }
        // The second 5 was still waiting: one event says it all.
        assert_eq!(s.len(), 2);
        let first = new_batch(s.next_packet(&mut peer, 0.0, 20, &mut |k| event(*k)));
        assert_eq!((first.first_event_id, first.events.len()), (1, 2));
        // Too early to repeat; then, unacknowledged, the same again.
        assert!(
            s.next_packet(&mut peer, 0.05, 20, &mut |k| event(*k))
                .is_none()
        );
        s.create(5, 0.1, 1.0, true);
        let again = new_batch(s.next_packet(&mut peer, 0.2, 20, &mut |k| event(*k)));
        assert_eq!((again.first_event_id, again.events.len()), (1, 3));
        assert_eq!(client.take(EventSegment::New(first)).len(), 2);
        let due = client.take(EventSegment::New(again));
        assert_eq!(due.len(), 1, "only the third is new");
        s.acknowledge(&mut peer, client.received());
        assert_eq!(peer.received(), 3);
        assert!(
            s.next_packet(&mut peer, 9.0, 20, &mut |k| event(*k))
                .is_none()
        );
        assert_eq!(s.seconds_behind(&peer, 9.0), 0.0);
    }

    #[test]
    fn a_full_packet_leaves_the_rest_for_the_next() {
        let mut s = server();
        let mut peer = EventPeer::default();
        for entity in 1..=5 {
            s.create(entity, 0.0, 1.0, true);
        }
        let mut big = |k: &u16| {
            Some(EntityEvent {
                entity_id: *k,
                type_hash: 0,
                body: vec![0; 400],
            })
        };
        let sizes: Vec<_> = std::iter::from_fn(|| s.next_packet(&mut peer, 0.0, 20, &mut big))
            .map(|p| {
                let b = new_batch(Some(p));
                (b.first_event_id, b.events.len())
            })
            .collect();
        assert_eq!(sizes, [(1, 2), (3, 2), (5, 1)]);
    }

    #[test]
    fn a_removed_entity_keeps_its_number() {
        let mut s = server();
        let mut peer = EventPeer::default();
        s.create(1, 0.0, 1.0, true);
        s.create(2, 0.0, 1.0, true);
        let batch =
            new_batch(s.next_packet(&mut peer, 0.0, 20, &mut |k| event(*k).filter(|_| *k != 1)));
        assert_eq!(batch.events[0].entity_id, NULL_ENTITY_ID);
        let mut client = ClientEvents::<u16>::default();
        let due = client.take(EventSegment::New(batch));
        assert_eq!(due.len(), 1);
        assert_eq!(client.received(), 2);
    }

    #[test]
    fn a_late_client_hears_every_different_event_and_then_the_new_ones() {
        let mut s = server();
        for i in 0..300u16 {
            s.create(i % 7 + 1, f64::from(i), f64::from(i), false);
            // Nobody is there, so sent and old events go.
            for e in &mut s.events {
                e.sent = true;
            }
        }
        assert!(s.len() < 30, "{}", s.len());
        let mut peer = EventPeer::default();
        let mut client = ClientEvents::<u16>::default();
        s.enter(&mut peer, 300.0);
        assert!(peer.catching_up());
        let mut seen = Vec::new();
        for i in 0..4 {
            let now = 300.0 + f64::from(i);
            if let Some(p) = s.next_packet(&mut peer, now, 20, &mut |k| event(*k)) {
                assert!(matches!(p, EventSegment::Initial(_)));
                seen.extend(client.take(p).iter().map(|e| e.entity_id));
            }
            if s.acknowledge(&mut peer, client.received()) {
                break;
            }
        }
        assert!(!peer.catching_up());
        seen.sort_unstable();
        assert_eq!(seen, [1, 2, 3, 4, 5, 6, 7]);
        assert!(!client.synced());
        s.create(3, 310.0, 310.0, true);
        let p = s
            .next_packet(&mut peer, 310.0, 20, &mut |k| event(*k))
            .expect("the new event");
        assert_eq!(client.take(p).len(), 1);
        assert!(client.synced());
        s.acknowledge(&mut peer, client.received());
        assert_eq!(peer.received(), 301);
    }

    #[test]
    fn a_client_that_cannot_catch_up_is_kicked() {
        let mut s = server();
        for i in 0..100u16 {
            s.create(i + 1, 200.0, 200.0, true);
        }
        let (slow, mut good) = (EventPeer::default(), EventPeer::default());
        s.next_packet(&mut good, 200.0, 20, &mut |k| event(*k));
        s.acknowledge(&mut good, 90);
        let peers = || [(1, false, &slow), (2, false, &good), (3, true, &slow)].into_iter();
        assert!(s.check(peers(), 201.0, 201.0).is_empty());
        assert_eq!(
            s.check(peers(), 241.0, 241.0),
            [(1, DisconnectReason::ExcessiveDesyncOldEvent)]
        );
    }

    #[test]
    fn a_clients_event_waits_for_the_input_it_belongs_to() {
        let mut client = ClientEvents::<u16>::default();
        let mut peer = EventPeer::default();
        let mut buffer = ClientEventBuffer::default();
        client.create(7, 10, 0.0);
        client.create(7, 10, 0.0);
        client.create(8, 12, 0.0);
        let batch = client
            .next_packet(0, 0.0, 20, &mut |k| event(*k))
            .expect("events");
        assert_eq!(batch.events.len(), 2);
        buffer.take(&mut peer, batch.clone());
        buffer.take(&mut peer, batch);
        assert_eq!(peer.taken(), 2);
        let due = buffer.due(Some(10));
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].entity_id, due[0].body.len()), (7, 3));
        assert_eq!(buffer.due(Some(12)).len(), 1);
        // The server has both: nothing is left to repeat.
        assert!(
            client
                .next_packet(peer.taken(), 5.0, 20, &mut |k| event(*k))
                .is_none()
        );
    }
}
