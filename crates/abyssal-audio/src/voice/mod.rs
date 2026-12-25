// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat: from the microphone to Opus packets, and from the packets of other players to
//! streams for the mixer. Where the packets go to and come from is not known here.
//!
//! Rules: `docs/specs/net-voice.md` §1, §3, §6.
//!
//! Each direction has a thread of its own: [`Microphone`] records, converts and encodes,
//! [`VoicePlayer`] decodes and filters. The audio callback only copies finished blocks.

mod codec;
mod filter;
mod microphone;
mod playback;
mod resample;
mod talk;

pub use codec::{VoiceDecoder, VoiceEncoder};
pub use filter::BandPass;
pub use microphone::{Microphone, MicrophoneState};
pub use playback::{Packets, Treatment, VoicePlayer, VoiceStream};
pub use resample::Resampler;
pub use talk::{Spoken, Talk, TalkControl, Talker};

/// Samples per second.
pub const RATE: u32 = 48_000;
/// Samples of one packet: 20 ms, one channel.
pub const FRAME: usize = 960;
/// Bits per second of the voice we send.
pub const BITRATE: i32 = 16_000;
/// The most bytes of a packet we make.
pub const MAX_PACKET: usize = 40;
