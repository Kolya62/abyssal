// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character sounds: the per-character sound gate (interval, min gap,
//! factor, tag subsets), footsteps with the water rule, ladder steps and
//! the per-character splash interval.
//! Rules: `docs/specs/world-audio.md` §8.2–§8.5.

use abyssal_core::collections::HashMap;

use abyssal_audio::VoiceId;
use abyssal_content::round_sound::{CharacterSoundState, CharacterSounds};

use super::Cx;
use super::bank::{Decoder, WorldSounds};
use super::out::{Output, Play};

/// Minimum time between a foot's ladder sounds (§8.4).
// Matches original behaviour: 0.4 s per foot on ladders.
pub const LADDER_INTERVAL: f64 = 0.4;
/// Minimum time between a character's splash sounds (§8.5).
// Matches original behaviour: 0.5 s per character.
pub const SPLASH_INTERVAL: f64 = 0.5;
/// Time between two impact sounds of one item (§6.8).
// Matches original behaviour: 0.2 s per item.
const IMPACT_INTERVAL: f64 = 0.2;
/// Hull water depth above which footsteps may be water footsteps (§8.4).
// Matches original behaviour: more than 5 px of water.
pub const STEP_WATER_DEPTH: f32 = 5.0;

/// One character's sound channel and timer (§8.2).
#[derive(Debug)]
pub struct CharacterVoice {
    timer: f32,
    interval: f32,
    voice: Option<VoiceId>,
}

impl CharacterVoice {
    /// A new character: the timer starts at uniform(0, interval).
    pub fn new(interval: f32, rng: &mut fastrand::Rng) -> Self {
        Self::with_timer(interval, rng.f32() * interval)
    }

    /// A character with a given timer (tests).
    pub fn with_timer(interval: f32, timer: f32) -> Self {
        Self {
            timer,
            interval,
            voice: None,
        }
    }

    /// The timer.
    #[cfg(test)]
    pub fn timer(&self) -> f32 {
        self.timer
    }

    /// The per-update countdown (§8.3): true when the timer has run out
    /// (an idle/attack attempt is due; it is retried every update while
    /// refused).
    pub fn count_down(&mut self, dt: f32) -> bool {
        if self.timer > 0.0 {
            self.timer -= dt;
            false
        } else {
            true
        }
    }

    /// Plays a state (§8.2) at the character's position; true if a sound
    /// started. `tags` = the head preset's tags (lower case); `None` for a
    /// character without info (only tag-less sounds).
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &mut self,
        state: CharacterSoundState,
        factor: f32,
        min_gap: f32,
        sounds: &CharacterSounds,
        tags: Option<&[String]>,
        position: [f32; 2],
        hull: Option<usize>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) -> bool {
        if sounds.sounds.is_empty() || self.voice.is_some_and(|v| out.playing(v)) {
            return false;
        }
        if self.timer > self.interval * factor || self.interval - self.timer < min_gap {
            return false;
        }
        let candidates: Vec<_> = sounds
            .sounds
            .iter()
            .filter(|s| s.state == state)
            .filter(|s| {
                s.tags.is_empty()
                    || tags.is_some_and(|have| s.tags.iter().all(|t| have.contains(t)))
            })
            .collect();
        if candidates.is_empty() {
            return false;
        }
        let s = &candidates[rng.usize(..candidates.len())].sound;
        self.timer = self.interval;
        if cx.listener.distance_2d(position) > s.range {
            return true;
        }
        let Some(data) = decoder.get(&s.path) else {
            return true;
        };
        // Pitch 1 and no music muting for characters (§5.3).
        self.voice = out.play(Play {
            muffled: !s.dont_muffle && cx.muffled(position, s.range, hull),
            ..Play::at(data, position, s.range, s.volume)
        });
        true
    }
}

/// Whether a stepping limb counts as in water (§8.4): in water itself, or
/// the character's hull holds more than 5 px of water and the limb's
/// bottom is within its extent above the floor.
pub fn step_in_water(
    limb_in_water: bool,
    hull_floor_and_surface: Option<(f32, f32)>,
    limb_y: f32,
    extent: f32,
) -> bool {
    limb_in_water
        || hull_floor_and_surface.is_some_and(|(floor, surface)| {
            surface > floor + STEP_WATER_DEPTH && limb_y < floor + extent
        })
}

/// Per-character timing of footsteps and splashes.
#[derive(Debug, Default)]
pub struct StepTimes {
    /// Last impact sound time per limb (s).
    pub limb: HashMap<usize, f64>,
    /// Last splash time (s).
    pub splash: Option<f64>,
}

/// When each item's impact sound played last (§6.8).
#[derive(Debug, Default)]
pub struct ImpactTimes(HashMap<abyssal_sim::EntityId, f64>);

impl ImpactTimes {
    /// More than 0.2 s passed since the item's last sound; notes this one.
    pub fn due(&mut self, item: abyssal_sim::EntityId, now: f64) -> bool {
        self.0.retain(|_, t| now - *t <= IMPACT_INTERVAL);
        if self.0.contains_key(&item) {
            return false;
        }
        self.0.insert(item, now);
        true
    }
}

impl StepTimes {
    /// The ladder rule (§8.4): true (and the time stored) when at least
    /// 0.4 s passed since the foot's last impact sound.
    pub fn ladder_due(&mut self, limb: usize, now: f64) -> bool {
        if self
            .limb
            .get(&limb)
            .is_some_and(|t| now - *t < LADDER_INTERVAL)
        {
            return false;
        }
        self.limb.insert(limb, now);
        true
    }

    /// The splash interval (§8.5).
    pub fn splash_due(&mut self, now: f64) -> bool {
        if self.splash.is_some_and(|t| now - t < SPLASH_INTERVAL) {
            return false;
        }
        self.splash = Some(now);
        true
    }
}

/// Plays a limb hit sound (§8.4 steps 2–3): `footstep_water` in water,
/// else the limb's own tag, at the limb with the limb sound's volume.
#[allow(clippy::too_many_arguments)]
pub fn limb_hit_sound(
    tag: &str,
    volume: f32,
    in_water: bool,
    position: [f32; 2],
    hull: Option<usize>,
    cx: &Cx<'_>,
    sounds: &WorldSounds,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) {
    let tag = if in_water { "footstep_water" } else { tag };
    super::play_tag(
        tag,
        position,
        Some(volume),
        None,
        hull,
        cx,
        sounds,
        out,
        decoder,
        rng,
    );
}

#[cfg(test)]
mod tests {
    use super::super::muffle::HullGraph;
    use super::super::out::FakeOut;
    use super::*;
    use abyssal_audio::SoundData;
    use abyssal_audio::spatial::Listener;
    use abyssal_content::round_sound::{CharacterSound, RoundSound};
    use std::path::PathBuf;

    /// Min gap of the `Damage` state (§8.3).
    const DAMAGE_MIN_GAP: f32 = 2.0;

    fn sound(file: &str, state: CharacterSoundState, tags: &[&str]) -> CharacterSound {
        CharacterSound {
            sound: RoundSound {
                file: file.to_owned(),
                path: PathBuf::from(file),
                stream: false,
                range: 1000.0,
                volume: 1.0,
                dont_muffle: false,
                mute_background_music: false,
                volume_property: None,
                target_item_component: None,
                pitch: [2.0, 2.0],
            },
            state,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        }
    }

    fn setup() -> (CharacterSounds, Decoder, HullGraph) {
        let sounds = CharacterSounds {
            sounds: vec![
                sound("idle.ogg", CharacterSoundState::Idle, &[]),
                sound("hurt.ogg", CharacterSoundState::Damage, &[]),
                sound("male.ogg", CharacterSoundState::Attack, &["male"]),
            ],
            interval: 10.0,
        };
        let mut dec = Decoder::default();
        for f in ["idle.ogg", "hurt.ogg", "male.ogg"] {
            dec.insert(
                std::path::Path::new(f),
                SoundData {
                    channels: 1,
                    rate: 44100,
                    samples: vec![0.0; 4],
                },
            );
        }
        (sounds, dec, HullGraph::default())
    }

    /// An item that rattles along the floor is heard five times a second at
    /// most, each item for itself.
    #[test]
    fn impacts_are_spaced_per_item() {
        use abyssal_sim::EntityId;
        let mut t = ImpactTimes::default();
        assert!(t.due(EntityId(1), 1.0));
        assert!(!t.due(EntityId(1), 1.1));
        assert!(t.due(EntityId(2), 1.1));
        assert!(t.due(EntityId(1), 1.25));
    }

    #[test]
    fn worked_example_9_character_idle_and_damage() {
        let (sounds, mut dec, graph) = setup();
        let cx = Cx {
            listener: Listener::new([0.0, 0.0], 1.0),
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: 0.1,
        };
        let mut out = FakeOut::default();
        let mut rng = fastrand::Rng::with_seed(1);
        let mut v = CharacterVoice::with_timer(10.0, 6.3);
        // Counting down to the first idle attempt at 6.3 s.
        let mut t = 0.0;
        while !v.count_down(0.1) {
            t += 0.1;
        }
        assert!((t - 6.3_f32).abs() < 0.11, "{t}");
        let play = |v: &mut CharacterVoice,
                    out: &mut FakeOut,
                    dec: &mut Decoder,
                    rng: &mut fastrand::Rng| {
            v.play(
                CharacterSoundState::Idle,
                1.0,
                0.0,
                &sounds,
                None,
                [0.0; 2],
                None,
                &cx,
                out,
                dec,
                rng,
            )
        };
        assert!(play(&mut v, &mut out, &mut dec, &mut rng));
        assert_eq!(v.timer(), 10.0);
        assert_eq!(out.started[0].1.pitch, 1.0);
        let idle = out.started[0].0;
        // A hit while the clip plays: nothing.
        v.count_down(0.7);
        let damage = |v: &mut CharacterVoice,
                      out: &mut FakeOut,
                      dec: &mut Decoder,
                      rng: &mut fastrand::Rng| {
            v.play(
                CharacterSoundState::Damage,
                1.0,
                DAMAGE_MIN_GAP,
                &sounds,
                None,
                [0.0; 2],
                None,
                &cx,
                out,
                dec,
                rng,
            )
        };
        assert!(!damage(&mut v, &mut out, &mut dec, &mut rng));
        // At 9.5 s the clip is over; 10 − 6.8 = 3.2 ≥ 2 → plays.
        out.finish(idle);
        let mut v = CharacterVoice::with_timer(10.0, 6.8);
        assert!(damage(&mut v, &mut out, &mut dec, &mut rng));
        assert_eq!(v.timer(), 10.0);
        // Less than 2 s since the last sound: refused, timer unchanged.
        out.finish(out.started.last().unwrap().0);
        let mut v = CharacterVoice::with_timer(10.0, 9.0);
        assert!(!damage(&mut v, &mut out, &mut dec, &mut rng));
        assert_eq!(v.timer(), 9.0);
        // Tagged sounds need the tags; characters without info get none.
        let mut v = CharacterVoice::with_timer(10.0, 0.0);
        let attack = |v: &mut CharacterVoice,
                      tags: Option<&[String]>,
                      out: &mut FakeOut,
                      dec: &mut Decoder,
                      rng: &mut fastrand::Rng| {
            v.play(
                CharacterSoundState::Attack,
                1.0,
                3.0,
                &sounds,
                tags,
                [0.0; 2],
                None,
                &cx,
                out,
                dec,
                rng,
            )
        };
        assert!(!attack(&mut v, None, &mut out, &mut dec, &mut rng));
        assert_eq!(v.timer(), 0.0);
        let male = ["male".to_owned()];
        assert!(attack(&mut v, Some(&male), &mut out, &mut dec, &mut rng));
        // Factor: timer above interval × factor refuses.
        out.finish(out.started.last().unwrap().0);
        let mut v = CharacterVoice::with_timer(10.0, 6.0);
        assert!(!v.play(
            CharacterSoundState::Idle,
            0.5,
            0.0,
            &sounds,
            None,
            [0.0; 2],
            None,
            &cx,
            &mut out,
            &mut dec,
            &mut rng
        ));
    }

    #[test]
    fn water_footsteps_and_intervals() {
        assert!(step_in_water(true, None, 0.0, 10.0));
        // 20 px of water, foot 5 px above the floor (extent 10).
        assert!(step_in_water(false, Some((0.0, 20.0)), 5.0, 10.0));
        assert!(!step_in_water(false, Some((0.0, 4.0)), 5.0, 10.0));
        assert!(!step_in_water(false, Some((0.0, 20.0)), 30.0, 10.0));
        let mut t = StepTimes::default();
        assert!(t.ladder_due(3, 1.0));
        assert!(!t.ladder_due(3, 1.3));
        assert!(t.ladder_due(4, 1.3));
        assert!(t.ladder_due(3, 1.41));
        assert!(t.splash_due(0.0));
        assert!(!t.splash_due(0.4));
        assert!(t.splash_due(0.6));
    }
}
