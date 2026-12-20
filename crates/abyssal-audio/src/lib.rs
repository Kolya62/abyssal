// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Audio output for Abyssal: `cpal` output stream on its own thread, an own
//! mixer (categories, fades, looping, resampling) and OGG Vorbis decoding
//! (`docs/ARCHITECTURE.md` §11, `docs/specs/audio.md`).

mod capture;
mod decode;
mod engine;
mod mixer;

pub use capture::{Capture, SILENCE_DB, peak_db};
pub use decode::{DecodeError, SoundData, decode_ogg, ogg_length_frames, spawn_stream};
pub use engine::{AudioEngine, AudioError, device_matches, input_devices, output_devices};
pub use mixer::{Category, MAX_PER_SOUND, Mixer, PlayRequest, Source, StreamSource, VoiceId};
