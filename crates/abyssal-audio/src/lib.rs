// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Audio output for Abyssal: `cpal` output stream on its own thread, an own
//! mixer (categories, fades, looping, resampling), OGG Vorbis decoding
//! (`docs/ARCHITECTURE.md` §11, `docs/specs/audio.md`) and voice chat ([`voice`]).

mod capture;
mod decode;
mod engine;
mod mixer;
pub mod spatial;
pub mod voice;

pub use capture::{Capture, SILENCE_DB, peak_db};
pub use decode::{
    DecodeError, SoundData, decode_ogg, ogg_file_length, ogg_length_frames, spawn_stream,
};
pub use engine::{
    AudioEngine, AudioError, PlayOptions, device_matches, input_devices, output_devices,
};
pub use mixer::{
    Category, DISPOSE_FADE_PER_SECOND, MAX_PER_SOUND, Mixer, PITCH_RANGE, PlayRequest, Source,
    Spatial, StreamSource, VOICE_CHAT_SOURCES, VoiceId,
};
