// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A round that begins with other items than its submarine has: the server exchanges some for a
//! perk and says so in its first events.
//!
//! Rules: `docs/specs/net-pvp.md` §5.1. The client enters the round, but only listens. When it has
//! heard of every exchange it expects, its owner builds the round again with them, and only then
//! does what has been heard count.

use abyssal_sim::EntityId;
use abyssal_world::round::exchange::Exchange;

use super::{ClientSession, Phase, SessionEvent};
use crate::bitstream::{BitReader, BitWriter};
use crate::error::NetResult;
use crate::event_queue::{ClientEvents, EventSegment};
use crate::headers::{ClientNetSegment, DeliveryMethod, ServerNetSegment, ServerPacketHeader};
use crate::replication::{ClientIngameSyncIds, EntityEventBatch, EntityEventInitialSegment};
use crate::round_messages::{RoundFinalize, StartGame};
use crate::segment_table::read_segment_table;
use crate::transport::Datagram;
use crate::update::{ClientUpdate, ServerUpdate, read_server_update, write_client_update};

/// Seconds a client waits for the server's word on the exchanges.
const PATIENCE: f64 = 15.0;

/// What a client knows of the exchanges of a round.
#[derive(Debug, Default)]
pub(super) struct Exchanging {
    /// What the round was built from.
    built_from: Option<Box<StartGame>>,
    listener: Option<Listener>,
}

/// A client that is in the round and only listens.
#[derive(Debug)]
struct Listener {
    awaited: Vec<EntityId>,
    told: Vec<Exchange>,
    events: ClientEvents<()>,
    /// Until when it waits.
    until: Option<f64>,
    /// The round is being built again.
    building: bool,
}

impl Exchanging {
    /// The round is built, from this.
    pub fn built(&mut self, start: Option<Box<StartGame>>) {
        self.built_from = start;
    }

    /// The round is over, or it runs.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The client is in the round without having one.
    pub fn listens(&self) -> bool {
        self.listener.is_some()
    }
}

impl<S: Datagram> ClientSession<S> {
    /// The round is the server's but for what the server has exchanged. True: that has to be heard
    /// first.
    pub(super) fn listen_for_exchanges(&mut self, finalize: &RoundFinalize) -> bool {
        let awaited = self.round.as_ref().map(|r| r.awaited().to_vec());
        let awaited = awaited.unwrap_or_default();
        let Some(start) = self.exchanging.built_from.as_mut() else {
            return false;
        };
        if awaited.is_empty() {
            return false;
        }
        start.finalize = Some(finalize.clone());
        self.exchanging.listener = Some(Listener {
            awaited,
            told: Vec::new(),
            events: ClientEvents::default(),
            until: None,
            building: false,
        });
        true
    }

    /// Looks for exchanges in a message that is kept for later.
    pub(super) fn overhear(&mut self, payload: &[u8]) {
        if payload.first() != Some(&ServerPacketHeader::UpdateIngame.to_u8()) {
            return;
        }
        if let Err(e) = self.overhear_events(payload) {
            tracing::warn!("a broken update of the round: {e}");
        }
    }

    fn overhear_events(&mut self, payload: &[u8]) -> NetResult<()> {
        let (Some(listener), Some(round)) = (&mut self.exchanging.listener, &self.round) else {
            return Ok(());
        };
        let mut r = BitReader::new(payload);
        let ServerUpdate::Ingame { .. } = read_server_update(&mut r)? else {
            return Ok(());
        };
        for entry in read_segment_table::<ServerNetSegment>(&mut r)? {
            r.set_bit_position(entry.start_bit);
            let segment = match entry.id {
                ServerNetSegment::EntityEvent => EventSegment::New(EntityEventBatch::read(&mut r)?),
                ServerNetSegment::EntityEventInitial => {
                    EventSegment::Initial(EntityEventInitialSegment::read(&mut r)?)
                }
                _ => continue,
            };
            let events = listener.events.take(segment);
            let new = events.iter().filter_map(|e| round.exchange_in(e));
            listener.told.extend(new);
        }
        let knows = |id: &EntityId| listener.told.iter().any(|e| e.old == *id);
        if !listener.building && listener.awaited.iter().all(knows) {
            self.build_with_exchanges();
        }
        Ok(())
    }

    /// Goes on without what the server does not tell.
    pub(super) fn follow_exchanges(&mut self, now: f64) {
        let Some(listener) = &mut self.exchanging.listener else {
            return;
        };
        let until = *listener.until.get_or_insert(now + PATIENCE);
        if listener.building || now < until {
            return;
        }
        tracing::warn!(
            "the server says nothing about {:?}, which a perk exchanges",
            listener.awaited
        );
        if listener.told.is_empty() {
            self.enter_round();
        } else {
            self.build_with_exchanges();
        }
    }

    fn build_with_exchanges(&mut self) {
        let (Some(listener), Some(start)) = (
            &mut self.exchanging.listener,
            self.exchanging.built_from.clone(),
        ) else {
            return;
        };
        listener.building = true;
        let start = Box::new(StartGame {
            exchanges: Some(listener.told.clone()),
            ..*start
        });
        tracing::info!("{} items are exchanged for perks", listener.told.len());
        self.phase = Phase::Loading;
        self.start = Some(start.clone());
        self.events.push_back(SessionEvent::BuildRound(start));
    }

    /// Says what has been heard of the round, and nothing else.
    pub(super) fn send_listening_update(&mut self) {
        let campaign = self.campaign_sync();
        let Some(listener) = &self.exchanging.listener else {
            return;
        };
        let mut w = BitWriter::new();
        let update = ClientUpdate::Ingame {
            mid_round_syncing_done: listener.events.synced(),
        };
        let mut table = write_client_update(&mut w, update);
        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        ClientIngameSyncIds {
            chat_last_id: self.chat_received,
            entity_event_last_received_id: listener.events.received(),
            last_client_list_update_id: self.client_list_id,
            campaign,
        }
        .write(&mut w);
        table.finish(&mut w);
        self.peer
            .send(&w.finish(), DeliveryMethod::Unreliable, false);
    }
}
