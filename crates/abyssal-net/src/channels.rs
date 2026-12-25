// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lidgren's per-channel reliability: selective-repeat ARQ for the reliable-ordered channel, a
//! flow-controlled window for the unreliable channel, and the shared sequence-number helpers.
//! Ported from Lidgren.Network (MIT, `THIRD_PARTY_NOTICES.md`): `NetReliableSenderChannel`,
//! `NetUnreliableSenderChannel`, `NetReliableOrderedReceiver`, `NetUnreliableUnorderedReceiver`,
//! `NetBitVector`, `NetUtility`.
//!
//! Rules: `docs/specs/net-lidgren.md` ("Channels and reliability"). The wire framing is in
//! [`crate::lidgren`]; a channel turns an application payload into [`RawMessage`]s with sequence
//! numbers and decides what to (re)send and what to acknowledge.

use std::collections::VecDeque;

use crate::lidgren::{FragmentHeader, MessageType, RawMessage};

/// Sequence numbers per channel (`NetConstants.NumSequenceNumbers`).
pub const NUM_SEQUENCE_NUMBERS: i32 = 1024;
/// Reliable-ordered window (`NetConstants.ReliableOrderedWindowSize`).
pub const RELIABLE_ORDERED_WINDOW_SIZE: usize = 64;
/// Unreliable window (`NetConstants.UnreliableWindowSize`).
pub const UNRELIABLE_WINDOW_SIZE: usize = 128;

/// Lidgren's signed distance from `expected` to `nr`, wrapped into `[-512, 512)`
/// (`NetUtility.RelativeSequenceNumber`).
#[must_use]
pub fn relative_sequence_number(nr: i32, expected: i32) -> i32 {
    (nr - expected + NUM_SEQUENCE_NUMBERS + (NUM_SEQUENCE_NUMBERS / 2)) % NUM_SEQUENCE_NUMBERS
        - (NUM_SEQUENCE_NUMBERS / 2)
}

/// A fixed-size vector of booleans (`NetBitVector`), used for the acked/received windows.
#[derive(Debug, Clone)]
struct BitVector {
    bits: Vec<bool>,
}

impl BitVector {
    fn new(capacity: usize) -> Self {
        Self {
            bits: vec![false; capacity],
        }
    }

    fn get(&self, index: i32) -> bool {
        self.bits[index as usize]
    }

    fn set(&mut self, index: i32, value: bool) {
        self.bits[index as usize] = value;
    }

    fn clear(&mut self) {
        self.bits.iter_mut().for_each(|b| *b = false);
    }
}

/// An application payload queued for sending: its bit length and bytes. The message type and
/// sequence number are assigned by the sender channel.
#[derive(Debug, Clone)]
pub struct Outgoing {
    /// Bit length of the payload.
    pub bits: u32,
    /// Payload bytes (`bytes_to_hold_bits(bits)` of them).
    pub payload: Vec<u8>,
    /// It is a piece of a larger message.
    pub fragment: Option<FragmentHeader>,
}

/// A message a receiver lets through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Released {
    /// Bit length of the payload.
    pub bits: u32,
    /// Payload bytes.
    pub payload: Vec<u8>,
    /// It is a piece of a larger message.
    pub fragment: Option<FragmentHeader>,
}

impl Released {
    fn of(msg: RawMessage) -> Self {
        Self {
            bits: msg.payload_bits,
            payload: msg.payload,
            fragment: msg.fragment,
        }
    }
}

#[derive(Debug, Clone)]
struct Stored {
    msg: RawMessage,
    num_sent: u32,
    last_sent: f64,
}

/// The reliable-ordered sender channel (selective-repeat ARQ).
#[derive(Debug)]
pub struct ReliableSender {
    message_type: MessageType,
    window_size: usize,
    window_start: i32,
    send_start: i32,
    received_acks: BitVector,
    stored: Vec<Option<Stored>>,
    queued: VecDeque<Outgoing>,
    resend_delay: f64,
    /// Fast-resends collected while parsing an ack (drained by [`ReliableSender::take_fast_resends`]).
    pending_resends: Vec<RawMessage>,
}

impl ReliableSender {
    /// A new reliable sender for `message_type`, with the given resend delay in seconds.
    #[must_use]
    pub fn new(message_type: MessageType, resend_delay: f64) -> Self {
        let window_size = RELIABLE_ORDERED_WINDOW_SIZE;
        Self {
            message_type,
            window_size,
            window_start: 0,
            send_start: 0,
            received_acks: BitVector::new(NUM_SEQUENCE_NUMBERS as usize),
            stored: (0..window_size).map(|_| None).collect(),
            queued: VecDeque::new(),
            resend_delay,
            pending_resends: Vec::new(),
        }
    }

    /// Sets the resend delay (updated from the measured round-trip time).
    pub fn set_resend_delay(&mut self, delay: f64) {
        self.resend_delay = delay;
    }

    fn allowed_sends(&self) -> i32 {
        self.window_size as i32
            - ((self.send_start + NUM_SEQUENCE_NUMBERS) - self.window_start) % NUM_SEQUENCE_NUMBERS
    }

    /// Queues `msg` for reliable sending.
    pub fn enqueue(&mut self, msg: Outgoing) {
        self.queued.push_back(msg);
    }

    /// Whether any queued or unacked messages remain.
    #[must_use]
    pub fn needs_to_send(&self) -> bool {
        !self.queued.is_empty() || self.stored.iter().any(Option::is_some)
    }

    /// Clears all state (on disconnect).
    pub fn reset(&mut self) {
        self.received_acks.clear();
        self.stored.iter_mut().for_each(|s| *s = None);
        self.queued.clear();
        self.pending_resends.clear();
        self.window_start = 0;
        self.send_start = 0;
    }

    /// Pushes messages to (re)send into `out`.
    pub fn send_queued(&mut self, now: f64, out: &mut Vec<RawMessage>) {
        // Resends: retransmit stored messages whose resend delay elapsed.
        for stored in self.stored.iter_mut().flatten() {
            if stored.last_sent > 0.0 && (now - stored.last_sent) > self.resend_delay {
                out.push(stored.msg.clone());
                stored.last_sent = now;
                stored.num_sent += 1;
            }
        }

        let mut num = self.allowed_sends();
        if num < 1 {
            return;
        }
        while num > 0 {
            let Some(msg) = self.queued.pop_front() else {
                break;
            };
            self.execute_send(now, msg, out);
            num -= 1;
        }
    }

    fn execute_send(&mut self, now: f64, msg: Outgoing, out: &mut Vec<RawMessage>) {
        let seq = self.send_start;
        self.send_start = (self.send_start + 1) % NUM_SEQUENCE_NUMBERS;

        let raw = RawMessage {
            message_type: self.message_type,
            sequence_number: seq as u16,
            fragment: msg.fragment,
            payload_bits: msg.bits,
            payload: msg.payload,
        };
        out.push(raw.clone());

        let store_index = (seq as usize) % self.window_size;
        self.stored[store_index] = Some(Stored {
            msg: raw,
            num_sent: 1,
            last_sent: now,
        });
    }

    fn destore(&mut self, index: usize) {
        self.stored[index] = None;
    }

    /// Handles an incoming acknowledgement for sequence number `seq`.
    pub fn receive_acknowledge(&mut self, now: f64, seq: i32) {
        let relate = relative_sequence_number(seq, self.window_start);

        if relate < 0 {
            return; // late / duplicate ack
        }

        if relate == 0 {
            // Right on time: destore and advance the window, using any early acks already held.
            self.received_acks.set(self.window_start, false);
            self.destore((self.window_start as usize) % self.window_size);
            self.window_start = (self.window_start + 1) % NUM_SEQUENCE_NUMBERS;

            while self.received_acks.get(self.window_start) {
                self.received_acks.set(self.window_start, false);
                self.destore((self.window_start as usize) % self.window_size);
                self.window_start = (self.window_start + 1) % NUM_SEQUENCE_NUMBERS;
            }
            return;
        }

        // Early ack: mark it (if we have actually sent it), then fast-resend the gap.
        let send_relate = relative_sequence_number(seq, self.send_start);
        if send_relate <= 0 {
            self.received_acks.set(seq, true);
        } else {
            // Ack for a message not yet sent: ignore.
            return;
        }

        let mut rnr = seq;
        loop {
            rnr -= 1;
            if rnr < 0 {
                rnr = NUM_SEQUENCE_NUMBERS - 1;
            }
            if !self.received_acks.get(rnr) {
                let slot = (rnr as usize) % self.window_size;
                if let Some(stored) = &mut self.stored[slot]
                    && stored.num_sent == 1
                    && now - stored.last_sent >= self.resend_delay * 0.35
                {
                    stored.last_sent = now;
                    stored.num_sent += 1;
                    // Buffered, not sent straight to the wire: the heartbeat parses acks before
                    // flushing sends, then drains these via `take_fast_resends`.
                    self.pending_resends.push(stored.msg.clone());
                }
            }
            if rnr == self.window_start {
                break;
            }
        }
    }

    /// Drains fast-resends queued by [`ReliableSender::receive_acknowledge`] into `out`.
    pub fn take_fast_resends(&mut self, out: &mut Vec<RawMessage>) {
        out.append(&mut self.pending_resends);
    }
}

/// The unreliable sender channel (flow-controlled window, no resends).
#[derive(Debug)]
pub struct UnreliableSender {
    message_type: MessageType,
    window_size: usize,
    window_start: i32,
    send_start: i32,
    received_acks: BitVector,
    queued: VecDeque<Outgoing>,
}

impl UnreliableSender {
    /// A new unreliable sender for `message_type`.
    #[must_use]
    pub fn new(message_type: MessageType) -> Self {
        let window_size = UNRELIABLE_WINDOW_SIZE;
        Self {
            message_type,
            window_size,
            window_start: 0,
            send_start: 0,
            received_acks: BitVector::new(NUM_SEQUENCE_NUMBERS as usize),
            queued: VecDeque::new(),
        }
    }

    fn allowed_sends(&self) -> i32 {
        self.window_size as i32
            - ((self.send_start + NUM_SEQUENCE_NUMBERS) - self.window_start)
                % self.window_size as i32
    }

    /// Queues `msg`; drops it if the window is already full (unreliable: no backpressure).
    pub fn enqueue(&mut self, msg: Outgoing) {
        let queue_len = self.queued.len() as i32 + 1;
        if queue_len > self.allowed_sends() {
            return; // drop
        }
        self.queued.push_back(msg);
    }

    /// Clears all state (on disconnect).
    pub fn reset(&mut self) {
        self.received_acks.clear();
        self.queued.clear();
        self.window_start = 0;
        self.send_start = 0;
    }

    /// Pushes queued messages to send into `out`.
    pub fn send_queued(&mut self, out: &mut Vec<RawMessage>) {
        let mut num = self.allowed_sends();
        if num < 1 {
            return;
        }
        while num > 0 {
            let Some(msg) = self.queued.pop_front() else {
                break;
            };
            let seq = self.send_start;
            self.send_start = (self.send_start + 1) % NUM_SEQUENCE_NUMBERS;
            out.push(RawMessage {
                message_type: self.message_type,
                sequence_number: seq as u16,
                fragment: msg.fragment,
                payload_bits: msg.bits,
                payload: msg.payload,
            });
            num -= 1;
        }
    }

    /// Advances the window on an incoming ack.
    pub fn receive_acknowledge(&mut self, seq: i32) {
        let relate = relative_sequence_number(seq, self.window_start);
        if relate < 0 {
            return;
        }
        if relate == 0 {
            self.received_acks.set(self.window_start, false);
            self.window_start = (self.window_start + 1) % NUM_SEQUENCE_NUMBERS;
            return;
        }
        self.received_acks.set(seq, true);
        while self.window_start != seq {
            self.received_acks.set(self.window_start, false);
            self.window_start = (self.window_start + 1) % NUM_SEQUENCE_NUMBERS;
        }
    }
}

/// The reliable-ordered receiver channel: releases payloads strictly in order, withholding early
/// arrivals, and acks everything.
#[derive(Debug)]
pub struct ReliableOrderedReceiver {
    window_size: usize,
    window_start: i32,
    early_received: BitVector,
    withheld: Vec<Option<Released>>,
}

impl ReliableOrderedReceiver {
    /// A new reliable-ordered receiver.
    #[must_use]
    pub fn new() -> Self {
        let window_size = RELIABLE_ORDERED_WINDOW_SIZE;
        Self {
            window_size,
            window_start: 0,
            early_received: BitVector::new(window_size),
            withheld: (0..window_size).map(|_| None).collect(),
        }
    }

    fn advance_window(&mut self) {
        self.early_received
            .set(self.window_start % self.window_size as i32, false);
        self.window_start = (self.window_start + 1) % NUM_SEQUENCE_NUMBERS;
    }

    /// Receives a message. Appends the ack `(message_type, seq)` to `acks` and any now-in-order
    /// payloads (with their bit lengths) to `released`.
    pub fn receive(
        &mut self,
        msg: RawMessage,
        acks: &mut VecDeque<(u8, u16)>,
        released: &mut Vec<Released>,
    ) {
        let seq = i32::from(msg.sequence_number);
        let relate = relative_sequence_number(seq, self.window_start);

        // Ack no matter what.
        acks.push_back((msg.message_type.0, msg.sequence_number));

        if relate == 0 {
            self.advance_window();
            released.push(Released::of(msg));

            // Release any withheld messages that are now in order.
            let mut next = (seq + 1) % NUM_SEQUENCE_NUMBERS;
            while self.early_received.get(next % self.window_size as i32) {
                let slot = (next % self.window_size as i32) as usize;
                released.extend(self.withheld[slot].take());
                self.advance_window();
                next = (next + 1) % NUM_SEQUENCE_NUMBERS;
            }
            return;
        }

        if relate < 0 {
            return; // duplicate
        }
        if relate > self.window_size as i32 {
            return; // too early
        }

        let slot = (seq % self.window_size as i32) as usize;
        self.early_received.set(seq % self.window_size as i32, true);
        self.withheld[slot] = Some(Released::of(msg));
    }
}

impl Default for ReliableOrderedReceiver {
    fn default() -> Self {
        Self::new()
    }
}

/// The unreliable receiver channel: releases every payload and acks it (flow control on, as the
/// original's default `SuppressUnreliableUnorderedAcks = false`).
#[derive(Debug, Default)]
pub struct UnreliableReceiver;

impl UnreliableReceiver {
    /// Receives a message: acks it and releases its payload.
    pub fn receive(
        &mut self,
        msg: RawMessage,
        acks: &mut VecDeque<(u8, u16)>,
        released: &mut Vec<Released>,
    ) {
        acks.push_back((msg.message_type.0, msg.sequence_number));
        released.push(Released::of(msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outgoing(bytes: &[u8]) -> Outgoing {
        Outgoing {
            bits: (bytes.len() * 8) as u32,
            payload: bytes.to_vec(),
            fragment: None,
        }
    }

    #[test]
    fn relative_sequence_number_wraps() {
        assert_eq!(relative_sequence_number(5, 5), 0);
        assert_eq!(relative_sequence_number(6, 5), 1);
        assert_eq!(relative_sequence_number(4, 5), -1);
        // wrap-around near 1024
        assert_eq!(relative_sequence_number(0, 1023), 1);
        assert_eq!(relative_sequence_number(1023, 0), -1);
    }

    #[test]
    fn reliable_sender_assigns_sequential_numbers() {
        let mut s = ReliableSender::new(MessageType::user_reliable_ordered(0), 0.1);
        s.enqueue(outgoing(&[1]));
        s.enqueue(outgoing(&[2]));
        let mut out = Vec::new();
        s.send_queued(0.0, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].sequence_number, 0);
        assert_eq!(out[1].sequence_number, 1);
        assert_eq!(out[0].message_type, MessageType::user_reliable_ordered(0));
    }

    #[test]
    fn reliable_sender_resends_until_acked() {
        // Times are seconds on a monotonic clock that never starts exactly at 0 (Lidgren's
        // `last_sent > 0` guard treats a 0 timestamp as "not yet sent").
        let mut s = ReliableSender::new(MessageType::user_reliable_ordered(0), 0.1);
        s.enqueue(outgoing(&[1]));
        let mut out = Vec::new();
        s.send_queued(10.0, &mut out);
        assert_eq!(out.len(), 1);

        // Before the delay: no resend.
        out.clear();
        s.send_queued(10.05, &mut out);
        assert!(out.is_empty());

        // After the delay: resend.
        out.clear();
        s.send_queued(10.2, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sequence_number, 0);

        // Ack it: no more resends, window advances.
        s.receive_acknowledge(10.25, 0);
        s.take_fast_resends(&mut Vec::new());
        out.clear();
        s.send_queued(10.5, &mut out);
        assert!(out.is_empty());
        assert!(!s.needs_to_send());
    }

    #[test]
    fn reliable_receiver_reorders_and_acks() {
        let mut r = ReliableOrderedReceiver::new();
        let mut acks = VecDeque::new();
        let mut released = Vec::new();

        let msg = |seq: u16, b: u8| RawMessage {
            message_type: MessageType::user_reliable_ordered(0),
            sequence_number: seq,
            fragment: None,
            payload_bits: 8,
            payload: vec![b],
        };

        // Receive #1 before #0: withheld.
        r.receive(msg(1, 11), &mut acks, &mut released);
        assert!(released.is_empty());
        // Receive #0: releases #0 then the withheld #1.
        r.receive(msg(0, 10), &mut acks, &mut released);
        assert_eq!(released.len(), 2);
        assert_eq!(released[0].payload, vec![10]);
        assert_eq!(released[1].payload, vec![11]);
        // Both were acked (plus the first one).
        assert_eq!(acks.len(), 2);
    }

    #[test]
    fn reliable_receiver_drops_duplicates() {
        let mut r = ReliableOrderedReceiver::new();
        let mut acks = VecDeque::new();
        let mut released = Vec::new();
        let msg = |seq: u16| RawMessage {
            message_type: MessageType::user_reliable_ordered(0),
            sequence_number: seq,
            fragment: None,
            payload_bits: 8,
            payload: vec![seq as u8],
        };
        r.receive(msg(0), &mut acks, &mut released);
        r.receive(msg(0), &mut acks, &mut released); // duplicate
        assert_eq!(released.len(), 1);
        assert_eq!(acks.len(), 2); // duplicates are still acked
    }

    #[test]
    fn unreliable_sender_passes_messages_through() {
        let mut s = UnreliableSender::new(MessageType::USER_UNRELIABLE);
        s.enqueue(outgoing(&[1]));
        s.enqueue(outgoing(&[2]));
        let mut out = Vec::new();
        s.send_queued(&mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].message_type, MessageType::USER_UNRELIABLE);
    }
}
