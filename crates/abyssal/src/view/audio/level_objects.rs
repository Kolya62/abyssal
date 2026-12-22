// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sounds of the level: level objects, whose clip is started again
//! whenever it ended while the listener is in range (out of range a playing
//! clip just runs out; never muffled), and the thunder of a level flash.
//! Rules: `docs/specs/level-objects.md` §6.2 step 6,
//! `docs/specs/level-rendering.md` §10.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_audio::VoiceId;
use abyssal_audio::spatial::Listener;

use super::bank::Decoder;
use super::out::{Output, Play};
use super::round_pitch;
use crate::view::level_objects::ObjectSound;

/// The voices by object and sound number.
#[derive(Debug, Default)]
pub struct LevelObjectVoices {
    voices: HashMap<(u32, u32), VoiceId>,
    /// A flash sound that has not been decoded yet.
    flash: Option<PathBuf>,
}

impl LevelObjectVoices {
    /// A flash began: its sound plays everywhere at full gain, as soon as
    /// it is decoded (the first flash comes with the first tick).
    pub fn flash(&mut self, path: &Path) {
        self.flash = Some(path.to_path_buf());
    }

    /// Plays the waiting flash sound.
    pub fn update_flash(&mut self, out: &mut dyn Output, decoder: &mut Decoder) {
        if let Some(data) = self.flash.as_ref().and_then(|p| decoder.get(p)) {
            self.flash = None;
            out.play(Play {
                position: None,
                ..Play::at(data, [0.0; 2], 0.0, 1.0)
            });
        }
    }

    /// One tick: `sounds` are the running sounds of the visible objects.
    pub fn update(
        &mut self,
        sounds: &[ObjectSound<'_>],
        listener: &Listener,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        self.voices.retain(|_, v| out.playing(*v));
        for s in sounds {
            if !s.on {
                // Its trigger went off.
                if let Some(v) = self.voices.remove(&s.key) {
                    out.fade_out(v);
                }
                continue;
            }
            if listener.distance_2d(s.position) >= s.sound.range {
                continue;
            }
            if let Some(&v) = self.voices.get(&s.key) {
                out.set_position(v, s.position);
                continue;
            }
            let Some(data) = decoder.get(&s.sound.path) else {
                continue;
            };
            let voice = out.play(Play {
                pitch: round_pitch(s.sound, rng),
                mute_music: s.sound.mute_background_music,
                ..Play::at(data, s.position, s.sound.range, s.sound.volume)
            });
            if let Some(v) = voice {
                self.voices.insert(s.key, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::out::FakeOut;
    use super::*;
    use abyssal_content::round_sound::RoundSound;

    #[test]
    fn plays_in_range_and_starts_again_when_it_ended() {
        let sound = RoundSound {
            file: "hum.ogg".into(),
            path: "hum.ogg".into(),
            stream: false,
            range: 500.0,
            volume: 0.7,
            dont_muffle: false,
            mute_background_music: false,
            volume_property: None,
            target_item_component: None,
            pitch: [1.0, 1.0],
        };
        let at = |x: f32| ObjectSound {
            key: (3, 0),
            sound: &sound,
            position: [x, 0.0],
            on: true,
        };
        let mut decoder = Decoder::default();
        decoder.insert(
            &sound.path,
            abyssal_audio::SoundData {
                channels: 1,
                rate: 44_100,
                samples: vec![0.0; 16],
            },
        );
        let mut rng = fastrand::Rng::with_seed(1);
        let mut out = FakeOut::default();
        let mut voices = LevelObjectVoices::default();
        let listener = Listener::default();
        let mut tick = |out: &mut FakeOut, sounds: &[ObjectSound<'_>]| {
            voices.update(sounds, &listener, out, &mut decoder, &mut rng);
        };
        tick(&mut out, &[at(500.0)]);
        assert!(out.started.is_empty(), "exactly at the range is out");
        tick(&mut out, &[at(400.0)]);
        tick(&mut out, &[at(300.0)]);
        assert_eq!(out.started.len(), 1);
        let first = out.started[0].0;
        assert!(!out.live[&first].muffled);
        assert_eq!(out.live[&first].position, Some([300.0, 0.0]));
        // Out of range or out of sight the clip runs on.
        tick(&mut out, &[at(900.0)]);
        tick(&mut out, &[]);
        assert!(out.faded.is_empty() && out.playing(first));
        out.finish(first);
        tick(&mut out, &[at(300.0)]);
        assert_eq!(out.started.len(), 2, "started again");
        // Its trigger goes off: it fades out, and starts anew when on.
        let second = out.started[1].0;
        let off = ObjectSound {
            on: false,
            ..at(300.0)
        };
        tick(&mut out, &[off]);
        assert_eq!(out.faded, [second]);
        tick(&mut out, &[off]);
        assert_eq!(out.started.len(), 2);
        tick(&mut out, &[at(300.0)]);
        assert_eq!(out.started.len(), 3);
    }

    #[test]
    fn the_flash_sound_waits_for_its_file_and_plays_once() {
        let path = Path::new("thunder.ogg");
        let mut decoder = Decoder::default();
        let mut out = FakeOut::default();
        let mut voices = LevelObjectVoices::default();
        voices.flash(path);
        voices.update_flash(&mut out, &mut decoder);
        assert!(out.started.is_empty(), "still decoding");
        let data = abyssal_audio::SoundData {
            channels: 1,
            rate: 44_100,
            samples: vec![0.0; 16],
        };
        decoder.insert(path, data);
        voices.update_flash(&mut out, &mut decoder);
        voices.update_flash(&mut out, &mut decoder);
        assert_eq!(out.started.len(), 1);
        assert_eq!(out.live[&out.started[0].0].position, None);
    }
}
