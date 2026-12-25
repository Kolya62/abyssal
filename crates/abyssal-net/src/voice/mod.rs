// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat on the wire: the window of the last packets, the messages that carry it, the pace at
//! which a client sends it and the order in which a listener plays it.
//!
//! Rules: `docs/specs/net-voice.md` §1, §2, §4.1, §6.1. Nothing here knows a sound device or looks
//! into a packet; the server's side is in [`relay`].

pub mod relay;

use crate::bitstream::{BitReader, BitWriter};
use crate::error::NetResult;
use crate::headers::{ClientPacketHeader, ServerPacketHeader};
use crate::ids::is_newer;

/// How many packets a message carries.
pub const WINDOW: usize = 8;
/// Samples per second.
pub const RATE: u32 = 48_000;
/// Samples of one packet: 20 ms.
pub const FRAME: usize = 960;
/// The most bytes of a packet we make.
pub const MAX_PACKET: usize = 40;
/// Seconds between two messages of a speaker.
pub const SEND_INTERVAL: f64 = 0.02;
/// Seconds after which a speaker who has been silent may count from the beginning again.
const FORGET: f64 = 5.0;

/// The last [`WINDOW`] packets of a speaker (§2). An empty packet is a moment without voice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceWindow {
    /// The number of the newest packet.
    pub newest: u16,
    /// The speaker does not want to use the radio.
    pub local_only: bool,
    /// Oldest first.
    packets: [Vec<u8>; WINDOW],
}

impl VoiceWindow {
    /// Whether there is no voice in it.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.packets.iter().all(Vec::is_empty)
    }

    /// Adds a packet; an empty one for silence. Packets that a message cannot hold count as silence.
    pub fn push(&mut self, packet: &[u8]) {
        let packet = if packet.len() > usize::from(u8::MAX) {
            &[]
        } else {
            packet
        };
        // The number stands still while there is nothing but silence.
        if !self.is_silent() || !packet.is_empty() {
            self.newest = self.newest.wrapping_add(1);
        }
        self.packets.rotate_left(1);
        let last = &mut self.packets[WINDOW - 1];
        last.clear();
        last.extend_from_slice(packet);
    }

    /// The packet with a number, if the window (still) has it.
    #[must_use]
    pub fn packet(&self, number: u16) -> Option<&[u8]> {
        let age = usize::from(self.newest.wrapping_sub(number));
        let place = (WINDOW - 1).checked_sub(age)?;
        self.packets.get(place).map(Vec::as_slice)
    }

    /// The number of the oldest packet.
    #[must_use]
    pub fn oldest(&self) -> u16 {
        self.newest.wrapping_sub(WINDOW as u16 - 1)
    }

    /// Writes the window.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.newest);
        w.write_bool(self.local_only);
        w.write_pad_bits();
        for packet in &self.packets {
            // `push` and `read` keep every length within a byte.
            w.write_byte(packet.len() as u8);
            w.write_bytes(packet);
        }
    }

    /// Reads a window.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let newest = r.read_u16()?;
        let local_only = r.read_bool()?;
        r.read_pad_bits();
        let mut packets: [Vec<u8>; WINDOW] = Default::default();
        for packet in &mut packets {
            let len = usize::from(r.read_byte()?);
            *packet = r.read_bytes(len)?;
        }
        Ok(Self {
            newest,
            local_only,
            packets,
        })
    }
}

/// The newest window of a speaker as the other side has it: takes what comes in any order.
#[derive(Debug, Clone, Default)]
pub struct Heard {
    window: VoiceWindow,
    at: Option<f64>,
}

impl Heard {
    /// Takes a window that has arrived. False if it is not newer than what is known.
    pub fn take(&mut self, window: VoiceWindow, now: f64) -> bool {
        let newer = is_newer(window.newest, self.window.newest);
        // Somebody new begins with other numbers; the same one again is only a repetition.
        let forgotten = |at| now - at > FORGET && window.newest != self.window.newest;
        if self.at.is_some_and(|at| !newer && !forgotten(at)) {
            return false;
        }
        self.window = window;
        self.at = Some(now);
        true
    }

    /// The newest window.
    #[must_use]
    pub fn window(&self) -> &VoiceWindow {
        &self.window
    }

    /// When it was taken.
    #[must_use]
    pub fn at(&self) -> Option<f64> {
        self.at
    }
}

/// A client's message to the server (§2.1).
#[must_use]
pub fn client_message(session_id: u8, window: &VoiceWindow) -> Vec<u8> {
    let mut w = BitWriter::with_capacity(6 + WINDOW * (1 + MAX_PACKET));
    w.write_byte(ClientPacketHeader::Voice.to_u8());
    w.write_byte(session_id);
    window.write(&mut w);
    w.finish()
}

/// Reads a client's message after its header: who it says it is, and the window.
pub fn read_client_message(r: &mut BitReader) -> NetResult<(u8, VoiceWindow)> {
    Ok((r.read_byte()?, VoiceWindow::read(r)?))
}

pub use abyssal_sim::sim::crew::voice::Hearing;

/// What the server tells a client of somebody who speaks (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SpokenVoice {
    /// The speaker's session id.
    pub speaker: u8,
    /// How far away: 0 is near, 1 the end of the range.
    pub distance: f32,
    /// It came over the radio.
    pub radio: bool,
    /// The packets.
    pub window: VoiceWindow,
}

impl SpokenVoice {
    /// The whole message.
    #[must_use]
    pub fn message(speaker: u8, hearing: Hearing, window: &VoiceWindow) -> Vec<u8> {
        let mut w = BitWriter::with_capacity(8 + WINDOW * (1 + MAX_PACKET));
        w.write_byte(ServerPacketHeader::Voice.to_u8());
        w.write_byte(speaker);
        w.write_ranged_f32(hearing.distance.clamp(0.0, 1.0), 0.0, 1.0, 8);
        w.write_bool(hearing.radio);
        window.write(&mut w);
        w.finish()
    }

    /// Reads the message after its header.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            speaker: r.read_byte()?,
            distance: r.read_ranged_f32(0.0, 1.0, 8)?,
            radio: r.read_bool()?,
            window: VoiceWindow::read(r)?,
        })
    }
}

/// The voice of this player on its way to the server (§4.1).
#[derive(Debug, Clone, Default)]
pub struct VoiceSender {
    window: VoiceWindow,
    /// Something was added since the last message. Without a microphone nothing is, and the last
    /// words must not be said for ever.
    fresh: bool,
    next: f64,
}

impl VoiceSender {
    /// Adds the next 20 ms: a packet, or nothing for silence.
    pub fn push(&mut self, packet: &[u8], local_only: bool) {
        self.window.push(packet);
        self.window.local_only = local_only;
        self.fresh = true;
    }

    /// The window, if it is time to send it.
    pub fn due(&mut self, now: f64) -> Option<&VoiceWindow> {
        if now < self.next || !self.fresh || self.window.is_silent() {
            return None;
        }
        self.fresh = false;
        self.next = now + SEND_INTERVAL;
        Some(&self.window)
    }
}

/// Plays the packets of a speaker in their order (§6.1).
#[derive(Debug, Clone)]
pub struct VoiceReader {
    window: VoiceWindow,
    next: u16,
}

impl VoiceReader {
    /// Begins with the newest packet of the first window.
    #[must_use]
    pub fn new(window: VoiceWindow) -> Self {
        Self {
            next: window.newest,
            window,
        }
    }

    /// Takes a newer window.
    pub fn take(&mut self, window: VoiceWindow) {
        self.window = window;
    }

    /// The packet to play now. `None`: nothing yet, ask again later.
    pub fn next_packet(&mut self) -> Option<&[u8]> {
        let number = self.next;
        match self.window.packet(number) {
            Some(packet) if !packet.is_empty() => {
                self.next = number.wrapping_add(1);
                self.window.packet(number)
            }
            // Silence is waited out until it leaves the window: that is what gives late packets
            // their time.
            Some(_) => None,
            None => {
                if !is_newer(number, self.window.newest) {
                    self.next = self.window.oldest();
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speech(n: u8) -> Vec<u8> {
        vec![n; 3]
    }

    #[test]
    fn the_number_rises_with_voice_and_rests_in_silence() {
        let mut w = VoiceWindow::default();
        for _ in 0..20 {
            w.push(&[]);
        }
        assert_eq!((w.newest, w.is_silent()), (0, true));
        w.push(&speech(1));
        w.push(&speech(2));
        assert_eq!(w.newest, 2);
        for k in 1..=7 {
            w.push(&[]);
            assert_eq!(w.newest, 2 + k);
        }
        assert!(!w.is_silent(), "the last packet is still told");
        w.push(&[]);
        assert_eq!((w.newest, w.is_silent()), (10, true));
        w.push(&[]);
        assert_eq!(w.newest, 10);
    }

    #[test]
    fn packets_are_found_by_number_also_around_zero() {
        let mut w = VoiceWindow {
            newest: u16::MAX - 2,
            ..VoiceWindow::default()
        };
        for n in 0..8 {
            w.push(&speech(n));
        }
        assert_eq!(w.newest, 5);
        assert_eq!(w.oldest(), u16::MAX - 1);
        assert_eq!(w.packet(5), Some(&speech(7)[..]));
        assert_eq!(w.packet(u16::MAX), Some(&speech(1)[..]));
        assert_eq!(w.packet(6), None);
        assert_eq!(w.packet(u16::MAX - 2), None);
    }

    #[test]
    fn a_packet_too_long_for_the_wire_is_silence() {
        let mut w = VoiceWindow::default();
        w.push(&[1; 256]);
        assert!(w.is_silent());
        w.push(&[1; 255]);
        assert_eq!(w.packet(1).map(<[u8]>::len), Some(255));
    }

    /// Written by hand from §2.1.
    #[test]
    fn the_bytes_of_both_messages() {
        let mut w = VoiceWindow {
            newest: 0x0102,
            ..VoiceWindow::default()
        };
        w.push(&[0xAA, 0xBB]);
        w.push(&[0xCC]);
        w.local_only = true;
        assert_eq!(w.newest, 0x0104);
        let window = [0, 0, 0, 0, 0, 0, 2, 0xAA, 0xBB, 1, 0xCC];
        let mut expected = vec![6, 9, 0x04, 0x01, 0b1];
        expected.extend(window);
        assert_eq!(client_message(9, &w), expected);

        // Header, speaker, distance 0.5 → 127, then bit 24: radio, bits 25–40: the number, bit 41:
        // local only.
        let hearing = Hearing {
            distance: 0.5,
            radio: true,
        };
        let mut expected = vec![10, 9, 127, 0b0000_1001, 0b0000_0010, 0b10];
        expected.extend(window);
        let bytes = SpokenVoice::message(9, hearing, &w);
        assert_eq!(bytes, expected);

        let mut r = BitReader::new(&bytes);
        r.read_byte().unwrap();
        let read = SpokenVoice::read(&mut r).unwrap();
        assert_eq!((read.speaker, read.radio), (9, true));
        assert!((read.distance - 127.0 / 255.0).abs() < 1e-6);
        assert_eq!(read.window, w);
        assert_eq!(r.bits_remaining(), 0);
    }

    #[test]
    fn messages_round_trip_and_broken_ones_are_refused() {
        let mut w = VoiceWindow::default();
        for n in 0..11_u8 {
            w.push(&vec![n; usize::from(n) * 4]);
        }
        let bytes = client_message(200, &w);
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_byte().unwrap(), 6);
        assert_eq!(read_client_message(&mut r).unwrap(), (200, w));
        for len in 1..bytes.len() {
            let mut r = BitReader::new(&bytes[..len]);
            r.read_byte().unwrap();
            assert!(read_client_message(&mut r).is_err(), "{len} bytes");
        }
    }

    #[test]
    fn old_windows_are_passed_over_until_the_speaker_is_forgotten() {
        let at = |newest| VoiceWindow {
            newest,
            ..VoiceWindow::default()
        };
        let mut h = Heard::default();
        assert!(
            h.take(at(500), 1.0),
            "the first one counts whatever its number"
        );
        assert!(!h.take(at(500), 1.1));
        assert!(!h.take(at(499), 1.2));
        assert!(h.take(at(501), 1.3));
        assert_eq!(h.window().newest, 501);
        assert!(!h.take(at(3), 6.0));
        assert!(h.take(at(3), 6.4), "somebody new under the same number");
        assert!(!h.take(at(3), 60.0), "the same words again");
    }

    #[test]
    fn the_sender_keeps_its_pace_and_is_quiet_in_silence() {
        let mut s = VoiceSender::default();
        s.push(&[], false);
        assert!(s.due(1.0).is_none());
        s.push(&speech(1), true);
        assert!(s.due(1.0).is_some_and(|w| w.local_only));
        s.push(&speech(2), true);
        assert!(s.due(1.01).is_none(), "too soon");
        assert!(s.due(1.021).is_some());
        assert!(
            s.due(5.0).is_none(),
            "the microphone was closed in mid-word"
        );
        for _ in 0..8 {
            s.push(&[], false);
        }
        assert!(s.due(2.0).is_none());
    }

    /// Everything a reader plays while the windows come one packet apart.
    fn play(reader: &mut VoiceReader, w: &VoiceWindow) -> Vec<u8> {
        reader.take(w.clone());
        let mut out = Vec::new();
        // Finding its place costs the reader one turn.
        for _ in 0..=WINDOW {
            if let Some(p) = reader.next_packet() {
                out.push(p[0]);
            }
        }
        out
    }

    #[test]
    fn speech_after_a_pause_waits_for_late_packets() {
        let mut w = VoiceWindow::default();
        w.push(&speech(1));
        let mut reader = VoiceReader::new(w.clone());
        assert_eq!(play(&mut reader, &w), [1], "the first words come at once");
        for _ in 0..12 {
            w.push(&[]);
            assert!(play(&mut reader, &w).is_empty());
        }
        for n in 10..17 {
            w.push(&speech(n));
            assert!(play(&mut reader, &w).is_empty(), "packet {n} waits");
        }
        w.push(&speech(17));
        assert_eq!(play(&mut reader, &w), (10..18).collect::<Vec<u8>>());
    }

    #[test]
    fn lost_messages_cost_nothing_up_to_seven() {
        let mut w = VoiceWindow::default();
        w.push(&speech(0));
        let mut reader = VoiceReader::new(w.clone());
        assert_eq!(play(&mut reader, &w), [0]);
        // Only every eighth message arrives.
        for n in 1..=8 {
            w.push(&speech(n));
        }
        assert_eq!(play(&mut reader, &w), (1..=8).collect::<Vec<u8>>());
        // Ten are lost: the two oldest are gone for good.
        for n in 9..=18 {
            w.push(&speech(n));
        }
        assert_eq!(play(&mut reader, &w), (11..=18).collect::<Vec<u8>>());
    }

    #[test]
    fn the_reader_goes_on_over_the_wrap() {
        let mut w = VoiceWindow {
            newest: u16::MAX - 1,
            ..VoiceWindow::default()
        };
        w.push(&speech(1));
        let mut reader = VoiceReader::new(w.clone());
        assert_eq!(play(&mut reader, &w), [1]);
        for n in 2..6 {
            w.push(&speech(n));
            assert_eq!(play(&mut reader, &w), [n]);
        }
        assert_eq!(w.newest, 3);
    }
}
